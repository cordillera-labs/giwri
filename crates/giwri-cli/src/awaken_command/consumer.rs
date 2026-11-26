//! `giwri awaken` for a consumer-declared (0.6) Ritual.
//!
//! The 0.5.1 producer-routed traversal is untouched; this path is taken only
//! for a document that declares `giwri_schema = "0.6.0"`. It admits the run
//! root exactly as 0.5.1 does (project Capture first, then the
//! `GraphInstance`, root continuation and invocation values in one
//! transaction), then drives [`ConsumerScheduler`] to quiescence: each step's
//! decisions are recorded atomically before anything they admit is launched,
//! so the projection the next step reads is always a projection of durable
//! facts.

use super::{
    AnySandbox, admit_graph_instance, graph_instance_admission_error,
    graph_instance_admission_result, graph_instance_source, json_file_projection,
    resolve_invocation_arguments, secret_source, select_sandbox,
};
use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{
    ActivationId, CanonicalJson, ClockQuality, DigestDomain, Disposition, ExecutionContinuationId,
    ExecutorInstanceId, ObservationTimestamp, RecordId, RecordKind,
};
use giwri_engine::consumer_admission::{
    AdmissionProjection, ConsumerDecision, ConsumerScheduler, PinnedInput, PlannedAdmission,
    SettledResult, VisitPath, cohort_result,
};
use giwri_engine::{
    ActivationFate, ActivationOutcome, ActivationPlan, ActivationRecord, AdmissionKind,
    AdmissionParts, AdmissionRecord, AdmissionRecordKey, AdmittedCondition, AdmittedEvidence,
    AdmittedInput, ConsumerAdmissionWrite, ConsumerFactWrite, EffectiveConfigurationSnapshot,
    ExecutionContinuationRecord, Executor, ExhaustionRecord, GraphInstanceRecord,
    GroupResultRecord, GroupStopKey, GroupStopRecord, ImmutableValue, InputGuardProof,
    InvocationValues, InvocationValuesRecord, LoopVisitRecord, MaterializationCache,
    OutcomeContract, PredecessorValue, ProjectAnchor, RoutedInput, record_consumer_admission,
    record_consumer_fact, resolve_inputs,
};
use giwri_grammar::{
    AdmissionValueSource, ConsumerInputSource, ConsumerRitual, ConsumerRitualDocument,
    ConsumerSummon, InputDelivery, InputValueSource, Name, ProjectConfig, SlotKind, TypedInput,
    ValueSource as SemanticValueSource, VisitValue,
};
use giwri_protocol::MachineWarning;
use giwri_ritual::{ConsumerDocumentIdentity, ConsumerExecutionPlan, ValidatedConsumerRitual};
use giwri_sandbox::Sandbox as _;
use giwri_store::{ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

use super::report::{
    AwakenPayload, AwakenVisit, OutcomeFrontier, OutcomeReport, disposition_keyword,
};

/// Everything one 0.6 invocation needs from the shared preflight.
pub(super) struct ConsumerInvocation<'a> {
    pub anchored: &'a ProjectAnchor,
    pub ritual_path: &'a Path,
    pub text: String,
    pub entry: &'a [String],
    pub argument_selections: &'a [String],
    pub unsandboxed: bool,
    pub secret: &'a [String],
    pub observation: DurabilityObservation,
    pub workspace_root: &'a Path,
    pub config: &'a ProjectConfig,
    pub policy: &'a crate::local_config::PolicyProvenance,
    pub unmapped: giwri_grammar::UnmappedPolicy,
    pub association: crate::history_association::AssociationRequest,
    pub max_in_flight: usize,
}

fn unsupported(location: &str, what: impl Into<String>) -> GiwriError {
    GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::UnsupportedExecution(what.into()),
    ))
}

fn engine_error(location: &str, error: impl std::fmt::Display) -> GiwriError {
    GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::InputResolution(error.to_string()),
    ))
}

/// The three ways a lower layer's error leaves this module: as a failure at
/// a location, as a refusal at a location, or as text for a caller that
/// names its own location.
trait Located<T> {
    fn at(self, location: &str) -> Result<T, GiwriError>;
    fn refused_at(self, location: &str) -> Result<T, GiwriError>;
    fn text(self) -> Result<T, String>;
    fn admitted_at(self, path: &Path) -> Result<T, GiwriError>;
}

impl<T, E: std::fmt::Display> Located<T> for Result<T, E> {
    fn at(self, location: &str) -> Result<T, GiwriError> {
        self.map_err(|error| engine_error(location, error))
    }

    fn refused_at(self, location: &str) -> Result<T, GiwriError> {
        self.map_err(|error| unsupported(location, error.to_string()))
    }

    fn text(self) -> Result<T, String> {
        self.map_err(|error| error.to_string())
    }

    fn admitted_at(self, path: &Path) -> Result<T, GiwriError> {
        self.map_err(|error| graph_instance_admission_error(path, error.to_string()))
    }
}

/// The refusals this runtime makes before anything durable is written.
fn refuse_unsupported(
    ritual: &ConsumerRitual,
    invocation: &ConsumerInvocation<'_>,
) -> Result<(), GiwriError> {
    if !invocation.entry.is_empty() {
        return Err(unsupported("--entry", "entry selection for a 0.6 Ritual"));
    }
    if !matches!(
        invocation.association,
        crate::history_association::AssociationRequest::Unlinked
    ) {
        return Err(unsupported(
            "--unlinked",
            "history association of a 0.6 Ritual; pass --unlinked",
        ));
    }
    for (name, summon) in &ritual.summons {
        let location = format!("ritual.summon.{name}");
        if summon.boundary.is_some() {
            return Err(unsupported(
                &location,
                "Capture and Publish Summons on the 0.6 surface",
            ));
        }
        if summon.reuse == Some(giwri_grammar::ReusePolicy::Exact) {
            return Err(unsupported(
                &location,
                "exact reuse on the 0.6 surface, whose key does not yet bind the outcome contract",
            ));
        }
        if summon.control.stdin.is_some() {
            return Err(unsupported(&location, "stdin delivery on the 0.6 surface"));
        }
    }
    Ok(())
}

/// Run one consumer-declared Ritual.
#[expect(
    clippy::too_many_lines,
    reason = "the root admission keeps its ordered refusal and durability boundaries visible in one place, as the 0.5.1 path does"
)]
pub(super) fn run(
    invocation: ConsumerInvocation<'_>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let location = invocation.ritual_path.display().to_string();
    let (identity, document) =
        ConsumerDocumentIdentity::compute(&invocation.text).admitted_at(invocation.ritual_path)?;
    let validated =
        ValidatedConsumerRitual::validate(document.ritual).admitted_at(invocation.ritual_path)?;
    let ritual = validated.ritual();
    let plan = validated.execution_plan();
    refuse_unsupported(ritual, &invocation)?;
    let invocation_values =
        resolve_invocation_arguments(&ritual.arguments, invocation.argument_selections)?;
    let budgets = budgets(plan, ritual, &invocation_values)?;
    let scheduler = ConsumerScheduler::new(plan, budgets).refused_at(&location)?;
    let secrets = secret_source(invocation.secret)?;

    let executor_instance = ExecutorInstanceId::generate();
    let workspace = tempfile::Builder::new()
        .prefix(&format!("giwri-awaken-{executor_instance}-"))
        .tempdir_in(invocation.workspace_root)
        .at(&location)?;
    crate::project_resolution::still_anchored(invocation.anchored)?;
    let (content, index) =
        open_content_substrate_anchored(invocation.anchored, &invocation.observation)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        invocation.observation,
        index.as_ref(),
    );
    let cache = MaterializationCache::under_anchored(invocation.anchored);
    crate::project_resolution::still_anchored(invocation.anchored)?;
    let sandbox: AnySandbox = select_sandbox(invocation.unsandboxed, workspace.path(), warnings)?;
    let sandbox_kind = sandbox.kind();
    let executor = Executor::new(
        content.as_ref(),
        &registry,
        &sandbox,
        &cache,
        workspace.path().join("attempts"),
        executor_instance,
    )
    .resolving_secrets(&secrets);

    let started_at = ObservationTimestamp::observe(ClockQuality::Unknown);
    let admission = admit_graph_instance(
        invocation.anchored,
        invocation.config,
        invocation.policy,
        invocation.unmapped,
        executor_instance,
        content.as_ref(),
        &registry,
    )?;
    warnings.extend(admission.warnings.iter().cloned());
    let entries: Vec<Name> = ritual.entries.clone();
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &entries,
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        &invocation_values,
    );
    let source = graph_instance_source(
        invocation.ritual_path,
        invocation.anchored,
        admission.tree,
        invocation.text.as_bytes(),
        content.as_ref(),
    );
    let source = graph_instance_admission_result(invocation.ritual_path, source)?;
    let instance = GraphInstanceRecord::consumer_declared(
        RecordId::generate(RecordKind::GraphInstance),
        identity.definition_text(),
        identity.normalized_fault_overlay(),
        identity.normalized_run_metadata(),
        configuration.digest(),
        admission.observation,
        admission.tree,
        source,
        started_at,
        sandbox_kind.keyword(),
        env!("CARGO_PKG_VERSION"),
        None,
    );
    let instance = graph_instance_admission_result(invocation.ritual_path, instance)?;
    let continuation = ExecutionContinuationId::generate();
    let continuation_id = RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("an ExecutionContinuationId is already a UUIDv7");
    let continuation_record = ExecutionContinuationRecord::root(continuation_id, instance.id())
        .and_then(|root| {
            root.with_max_in_flight(
                u8::try_from(invocation.max_in_flight)
                    .expect("the public execution policy validates its worker cap"),
            )
        });
    let continuation_record =
        graph_instance_admission_result(invocation.ritual_path, continuation_record)?;
    let invocation_record = InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &instance,
        &continuation_record,
        &configuration,
    )
    .expect("the invocation fact is built from the exact configuration pinned by its instance");
    giwri_engine::admit_execution_root_with_invocation(
        content.as_ref(),
        &registry,
        &instance,
        &continuation_record,
        invocation.text.as_bytes(),
        &configuration,
        &invocation_values,
        &invocation_record,
    )
    .admitted_at(invocation.ritual_path)?;

    let arbiter = giwri_engine::GroupArbiter::new();
    let mut driver = Driver {
        arbiter: &arbiter,
        ritual,
        plan,
        scheduler: &scheduler,
        content: content.as_ref(),
        registry: &registry,
        instance: &instance,
        continuation,
        continuation_record: &continuation_record,
        facts: AdmissionProjection::default(),
        visits: HashMap::new(),
        fates: HashMap::new(),
        node_of: HashMap::new(),
        queue: VecDeque::new(),
        visits_report: Vec::new(),
        stops: HashMap::new(),
    };
    driver.run(&executor, invocation.max_in_flight)?;
    let (successes, failures, pending) = driver.facts.leaves();
    let payload = AwakenPayload {
        entries: entries.iter().map(ToString::to_string).collect(),
        sandbox: sandbox_kind.keyword().to_owned(),
        visits: driver.visits_report,
        outcome: Some(leaf_report(successes, failures, pending)),
        resume: None,
    };
    let sound = super::report::is_sound(&payload);
    drop(workspace);
    Ok((payload, sound))
}

fn leaf_report(successes: u64, failures: u64, pending: u64) -> OutcomeReport {
    let count = |value: u64| usize::try_from(value).expect("a leaf count fits in usize");
    OutcomeReport {
        // A run returns only at quiescence and resume only resumes a
        // settled branch, so nothing is pending here.
        frontier: OutcomeFrontier::Closed,
        cycles: Vec::new(),
        successes: count(successes),
        failures: count(failures),
        ambiguous: 0,
        pending: count(pending),
        exhausted: 0,
        blocked: 0,
        success_fraction: None,
        provisional_success_fraction: None,
    }
}

/// Each loop's budget: its entry's literal `max_visits`, its invocation
/// argument, or one visit.
fn budgets(
    plan: &ConsumerExecutionPlan,
    ritual: &ConsumerRitual,
    values: &InvocationValues,
) -> Result<Vec<u32>, GiwriError> {
    plan.loops()
        .iter()
        .map(|item| {
            let entry = &plan.nodes()[item.entry].name;
            let declaration = ritual
                .summons
                .get(entry)
                .and_then(|summon| summon.control.max_visits.as_ref())
                .expect("validation requires max_visits of every loop entry");
            let value = values
                .get(&declaration.argument)
                .and_then(|value| CanonicalJson::parse(value.canonical_bytes()).ok())
                .and_then(|value| value.integral())
                .and_then(|value| u32::try_from(value).ok())
                .expect(
                    "validation constrains every visit budget to an integer argument in 1..=100",
                );
            Ok(value)
        })
        .collect()
}

struct Job<'r> {
    fact: RecordId,
    plan: ActivationPlan,
    runtime: giwri_ritual::EffectiveRuntime<'r>,
}

struct Driver<'r, 'e> {
    /// Arbitration between each fail-fast occurrence's stop and its running
    /// members' settlements, shared with the workers running them.
    arbiter: &'e giwri_engine::GroupArbiter,
    ritual: &'r ConsumerRitual,
    plan: &'r ConsumerExecutionPlan,
    scheduler: &'e ConsumerScheduler<'r>,
    content: &'e ContentStore<LocalObjectStore>,
    registry: &'e DurableRecordRegistry,
    instance: &'e GraphInstanceRecord,
    continuation: ExecutionContinuationId,
    continuation_record: &'e ExecutionContinuationRecord,
    facts: AdmissionProjection,
    visits: HashMap<VisitPath, LoopVisitRecord>,
    /// Each settled Activation's fate record and, when resolved, its values.
    fates: HashMap<RecordId, (RecordId, Option<giwri_engine::ActivationResolution>)>,
    node_of: HashMap<RecordId, usize>,
    queue: VecDeque<Job<'r>>,
    visits_report: Vec<AwakenVisit>,
    /// Each stopped group occurrence's `GroupStop`.
    stops: HashMap<(usize, VisitPath, Vec<RecordId>), RecordId>,
}

impl Driver<'_, '_> {
    fn location(&self, node: usize) -> String {
        format!("ritual.summon.{}", self.plan.nodes()[node].name)
    }

    fn run<S: giwri_sandbox::Sandbox + Sync>(
        &mut self,
        executor: &Executor<'_, LocalObjectStore, DurableRecordRegistry, S>,
        max_in_flight: usize,
    ) -> Result<(), GiwriError> {
        std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            let mut in_flight = 0;
            loop {
                self.step()?;
                while in_flight < max_in_flight.max(1)
                    && let Some(job) = self.queue.pop_front()
                {
                    let gated = self.claim_launch(job.fact)?;
                    let sender = sender.clone();
                    let (arbiter, content, registry) = (self.arbiter, self.content, self.registry);
                    let owner = self.continuation_record.id();
                    scope.spawn(move || {
                        // A fail-fast member answers to its occurrence's
                        // arbitration; every other Activation runs as ever.
                        let outcome = match gated {
                            None => executor
                                .execute(&job.plan, job.runtime)
                                .map(giwri_engine::StagedOutcome::Settled),
                            Some(key) => executor.execute_staged(
                                &job.plan,
                                job.runtime,
                                &giwri_engine::MemberGate::new(
                                    arbiter, key, job.fact, owner, content, registry,
                                ),
                            ),
                        };
                        let _ = sender.send((job.fact, outcome));
                    });
                    in_flight += 1;
                }
                if in_flight == 0 {
                    return Ok(());
                }
                let (fact, outcome) = receiver.recv().expect("a launched worker always reports");
                in_flight -= 1;
                self.complete(fact, outcome)?;
            }
        })
    }

    /// Decide and record to a fixpoint.
    fn step(&mut self) -> Result<(), GiwriError> {
        loop {
            let decisions = self.scheduler.decide(&self.facts).refused_at("Ritual")?;
            if decisions.is_empty() {
                return Ok(());
            }
            for decision in &decisions {
                self.record(decision)?;
            }
        }
    }

    fn visit_ids(&self, path: &[(usize, u32)]) -> Vec<RecordId> {
        (1..=path.len())
            .map(|length| self.visits[&path[..length]].id())
            .collect()
    }

    fn record(&mut self, decision: &ConsumerDecision) -> Result<(), GiwriError> {
        let fact = decision.fact(self.plan);
        let id = match decision {
            ConsumerDecision::Admit(admission) => self.admit(admission)?,
            ConsumerDecision::Exhaust {
                loop_index,
                scope,
                anchors,
                ..
            } => {
                let entry = &self.plan.nodes()[self.plan.loops()[*loop_index].entry].name;
                let record = ExhaustionRecord::new(
                    RecordId::generate(RecordKind::Exhaustion),
                    self.continuation_record.id(),
                    self.continuation_record.id(),
                    entry.clone(),
                    self.visits[scope.as_slice()].id(),
                )
                .and_then(|record| record.with_decision_point(anchors.clone()))
                .at("Ritual")?;
                record_consumer_fact(
                    self.content,
                    self.registry,
                    ConsumerFactWrite::Exhaustion(&record),
                )
                .at("Ritual")?;
                record.id()
            }
            ConsumerDecision::Cohort {
                node,
                scope,
                anchors,
                members,
                outcome,
            } => {
                let key = self.occurrence_key(*node, scope, anchors)?;
                let stop = self
                    .stops
                    .get(&(*node, scope.clone(), anchors.clone()))
                    .copied();
                let record = GroupResultRecord::new(
                    RecordId::generate(RecordKind::GroupResult),
                    self.continuation_record.id(),
                    key,
                    members.clone(),
                    outcome.clone(),
                    stop,
                )
                .at("Ritual")?;
                record_consumer_fact(
                    self.content,
                    self.registry,
                    ConsumerFactWrite::Result(&record),
                )
                .at("Ritual")?;
                debug_assert_eq!(
                    fact.as_ref().and_then(|fact| fact.result.clone()),
                    Some(cohort_result(outcome.as_ref()))
                );
                record.id()
            }
            ConsumerDecision::Stop {
                node,
                scope,
                anchors,
            } => return self.stop(*node, scope, anchors),
        };
        self.facts
            .insert(id, fact.expect("every decision but a stop records a fact"))
            .at("Ritual")
    }

    fn occurrence_key(
        &self,
        group: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<GroupStopKey, GiwriError> {
        GroupStopKey::new(
            self.continuation_record.id(),
            self.plan.nodes()[group].name.clone(),
            self.visit_ids(scope),
            anchors.to_vec(),
        )
        .at("Ritual")
    }

    /// The fail-fast group occurrence `member` belongs to: a member shares
    /// its occurrence's scope and anchors.
    fn fail_fast_occurrence(&self, member: RecordId) -> Option<(usize, VisitPath, Vec<RecordId>)> {
        let fact = self
            .facts
            .fact(member)
            .expect("a queued member is admitted");
        self.plan
            .nodes()
            .iter()
            .position(|group| {
                group.cohort.as_ref().is_some_and(|cohort| {
                    cohort.fail_fast.is_some() && cohort.members.contains(&fact.node)
                })
            })
            .map(|group| (group, fact.scope.clone(), fact.anchors.clone()))
    }

    /// A fail-fast member's launch claim, recorded at dispatch, before it
    /// can start; answers the occurrence the member's worker answers to.
    fn claim_launch(&self, member: RecordId) -> Result<Option<GroupStopKey>, GiwriError> {
        let Some((group, scope, anchors)) = self.fail_fast_occurrence(member) else {
            return Ok(None);
        };
        let key = self.occurrence_key(group, &scope, &anchors)?;
        let claim = giwri_engine::MemberClaimRecord::new(
            RecordId::generate(RecordKind::MemberClaim),
            self.continuation_record.id(),
            key.clone(),
            member,
            giwri_engine::MemberClaim::Launch,
        )
        .at("Ritual")?;
        record_consumer_fact(
            self.content,
            self.registry,
            ConsumerFactWrite::Claim(&claim),
        )
        .at("Ritual")?;
        self.arbiter.dispatched(&key, member);
        Ok(Some(key))
    }

    /// The `cancelled` fate a member closes with, written as `TerminalDisposition`.
    fn cancelled(&self, member: RecordId, fate: RecordId) -> giwri_engine::TerminalDisposition {
        giwri_engine::TerminalDisposition::new(
            fate,
            ActivationId::from_uuid(member.as_uuid()).expect("an Activation id is an ActivationId"),
            Disposition::Cancelled,
        )
        .in_continuation(self.continuation)
    }

    /// Settle `member` `cancelled` in the projection and the report.
    fn settle_cancelled(
        &mut self,
        member: RecordId,
        fate: RecordId,
        attempted: bool,
    ) -> Result<(), GiwriError> {
        self.fates.insert(member, (fate, None));
        let node = self.node_of[&member];
        self.visits_report.push(AwakenVisit {
            summon: self.plan.nodes()[node].name.to_string(),
            disposition: disposition_keyword(Disposition::Cancelled).to_owned(),
            attempted,
            diagnostic: None,
            created: None,
        });
        self.facts
            .settle(
                member,
                SettledResult {
                    disposition: Disposition::Cancelled,
                    labels: None,
                    slots: std::collections::BTreeSet::new(),
                },
            )
            .at("Ritual")
    }

    /// Stop a group occurrence (plan §4.8): under its arbitration, one
    /// transaction admits the `GroupStop`, a stop claim for every launched
    /// member that has not won its settlement, and a cancel claim with its
    /// `cancelled` fate for every member still queued. Only then is each
    /// running member's stop request delivered; its runner reports back and
    /// is closed `cancelled` in [`Self::complete`]. Queued members never
    /// start.
    fn stop(
        &mut self,
        group: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<(), GiwriError> {
        let key = self.occurrence_key(group, scope, anchors)?;
        let owner = self.continuation_record.id();
        let record = GroupStopRecord::new(
            RecordId::generate(RecordKind::GroupStop),
            owner,
            key.clone(),
        )
        .at("Ritual")?;
        let occurrence = Some((group, scope.to_vec(), anchors.to_vec()));
        let (queued, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue)
            .into_iter()
            .partition(|job| self.fail_fast_occurrence(job.fact) == occurrence);
        self.queue = kept.into();
        let queued: Vec<RecordId> = queued.into_iter().map(|job| job.fact).collect();
        let queued_fates: Vec<_> = queued
            .iter()
            .map(|member| {
                self.cancelled(*member, RecordId::generate(RecordKind::TerminalDisposition))
            })
            .collect();
        let claim = |member: RecordId, kind: Option<RecordId>| {
            let id = RecordId::generate(RecordKind::MemberClaim);
            match kind {
                Some(fate) => {
                    giwri_engine::MemberClaimRecord::stop(id, owner, key.clone(), member, fate)
                }
                None => giwri_engine::MemberClaimRecord::new(
                    id,
                    owner,
                    key.clone(),
                    member,
                    giwri_engine::MemberClaim::Cancel,
                ),
            }
            .expect("a stop's claims are of their families")
        };
        let (content, registry) = (self.content, self.registry);
        self.arbiter
            .stop(&key, |open| {
                let fates: Vec<RecordId> = open
                    .iter()
                    .map(|_| RecordId::generate(RecordKind::TerminalDisposition))
                    .collect();
                let claims: Vec<_> = open
                    .iter()
                    .zip(&fates)
                    .map(|(member, fate)| claim(*member, Some(*fate)))
                    .chain(queued.iter().map(|member| claim(*member, None)))
                    .collect();
                record_consumer_fact(
                    content,
                    registry,
                    ConsumerFactWrite::Stopping {
                        stop: &record,
                        claims: &claims,
                        cancelled: &queued_fates,
                    },
                )
                .map(|_| fates)
            })
            .at("Ritual")?;
        self.facts
            .record_stop(group, scope.to_vec(), anchors.to_vec());
        self.stops
            .insert((group, scope.to_vec(), anchors.to_vec()), record.id());
        for (member, fate) in queued.into_iter().zip(queued_fates) {
            self.settle_cancelled(member, fate.id(), false)?;
        }
        Ok(())
    }

    /// Close a launched member whose stop claim won: its `cancelled` fate,
    /// the stable identity the claim named, in the one body recovery would
    /// also write for it.
    fn close_stopped(
        &mut self,
        member: RecordId,
        fate: RecordId,
        attempted: bool,
    ) -> Result<(), GiwriError> {
        let terminal = giwri_engine::stopped_member_fate(fate, member, self.continuation);
        record_consumer_fact(
            self.content,
            self.registry,
            ConsumerFactWrite::Closure(&terminal),
        )
        .at("Ritual")?;
        self.settle_cancelled(member, fate, attempted)
    }

    fn evidence(&self, fact: RecordId) -> Result<AdmittedEvidence, GiwriError> {
        let made = match fact.kind() {
            RecordKind::Activation => AdmittedEvidence::settled(fact, self.fates[&fact].0),
            _ => AdmittedEvidence::recorded(fact),
        };
        made.at("Ritual")
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one admission's records are built and admitted together, in the freeze document's order"
    )]
    fn admit(&mut self, admission: &PlannedAdmission) -> Result<RecordId, GiwriError> {
        let node = &self.plan.nodes()[admission.node];
        let location = self.location(admission.node);
        let summon = &self.ritual.summons[&node.name];
        let now = ObservationTimestamp::observe(ClockQuality::Unknown);
        let activation = ActivationId::generate();
        let activation_id = RecordId::new(RecordKind::Activation, activation.as_uuid())
            .expect("an ActivationId is a UUIDv7");
        let decision_id = RecordId::generate(RecordKind::AdmissionDecision);

        let visit = if let Some(loop_index) = node.entry_of {
            let ordinal = admission
                .scope
                .last()
                .expect("a loop entry is admitted into a visit")
                .1;
            let parent = &admission.scope[..admission.scope.len() - 1];
            let record = if ordinal == 1 {
                LoopVisitRecord::first_at_with_parent(
                    RecordId::generate(RecordKind::LoopVisit),
                    self.instance,
                    self.continuation_record,
                    node.name.clone(),
                    (!parent.is_empty()).then(|| self.visits[parent].id()),
                    self.scheduler.budget(loop_index),
                    Vec::new(),
                    now,
                )
            } else {
                let mut previous = admission.scope.clone();
                previous.last_mut().expect("a visit path is not empty").1 = ordinal - 1;
                LoopVisitRecord::next_admitted(
                    RecordId::generate(RecordKind::LoopVisit),
                    self.continuation_record.id(),
                    &self.visits[&previous],
                    decision_id,
                    now,
                )
            }
            .at(&location)?;
            Some(record)
        } else {
            None
        };
        let key_scope = if visit.is_some() {
            &admission.scope[..admission.scope.len() - 1]
        } else {
            admission.scope.as_slice()
        };

        let (set, plan_values) = self.inputs(admission, summon, activation, visit.as_ref())?;
        let alternative = if admission.kind == AdmissionKind::Again {
            &node.again[admission.alternative]
        } else {
            &node.first[admission.alternative]
        };
        let conditions: Option<Vec<AdmittedCondition>> = alternative
            .conditions
            .iter()
            .map(AdmittedCondition::of)
            .collect();
        let conditions = conditions
            .filter(|conditions| conditions.len() == admission.evidence.len())
            .expect("the scheduler admits only on the outcome, disposition and exhaustion atoms it holds evidence for");
        let evidence = admission
            .evidence
            .iter()
            .map(|fact| self.evidence(*fact))
            .collect::<Result<Vec<_>, _>>()?;
        let record_key = AdmissionRecordKey::new(
            self.continuation_record.id(),
            node.name.clone(),
            self.visit_ids(key_scope),
            admission.anchors.clone(),
        )
        .at(&location)?;
        let decision = AdmissionRecord::new(
            decision_id,
            AdmissionParts {
                owner: self.continuation_record.id(),
                key: record_key,
                kind: admission.kind,
                alternative: conditions,
                evidence,
                activation: activation_id,
                resolved_inputs: set.id(),
                visit: visit.as_ref().map(LoopVisitRecord::id),
            },
        )
        .at(&location)?;
        let loop_visit = visit
            .as_ref()
            .map(LoopVisitRecord::id)
            .or_else(|| self.visit_ids(&admission.scope).last().copied());
        let record = ActivationRecord::admitted(
            activation_id,
            self.continuation_record.id(),
            node.name.clone(),
            decision_id,
            loop_visit,
            now,
        )
        .at(&location)?;
        record_consumer_admission(
            self.content,
            self.registry,
            &ConsumerAdmissionWrite {
                decision: &decision,
                activation: &record,
                inputs: &set,
                visit: visit.as_ref(),
            },
        )
        .at(&location)?;
        if let Some(visit) = visit {
            self.visits.insert(admission.scope.clone(), visit);
        }
        self.node_of.insert(activation_id, admission.node);

        let runtime = giwri_ritual::consumer_effective_runtime(self.ritual, &node.name)
            .expect("consumer validation resolves every Summon's Runtime");
        let legacy = routed_summon(summon, plan_values.typed_declarations);
        let view = super::Engine::<'_, '_, super::AnySandbox>::view_spec(
            &legacy,
            &set,
            plan_values.typed.view_scopes(),
        );
        let mut plan = ActivationPlan::of_summon(
            activation,
            self.continuation,
            node.name.clone(),
            &legacy,
            runtime.definition(),
            self.ritual.diagnostic_capture,
            set.id(),
            view,
        )
        .with_environment_additions(plan_values.typed.environment());
        if let Some(outcomes) = &summon.control.outcomes {
            plan = plan.classified_by(
                OutcomeContract::new(&summon.slots, outcomes.clone()).refused_at(&location)?,
            );
        }
        self.queue.push_back(Job {
            fact: activation_id,
            plan,
            runtime,
        });
        Ok(activation_id)
    }

    /// Build the input set one admission pinned: ordinary values from
    /// producers' resolutions, typed deliveries for visit and invocation
    /// values, and the positional admission member.
    #[expect(
        clippy::too_many_lines,
        reason = "every pinned position kind becomes its input value and its durable pin together"
    )]
    fn inputs(
        &self,
        admission: &PlannedAdmission,
        summon: &ConsumerSummon,
        activation: ActivationId,
        minted: Option<&LoopVisitRecord>,
    ) -> Result<(giwri_engine::ResolvedInputSet, PlanValues), GiwriError> {
        let location = self.location(admission.node);
        let mut routed = Vec::new();
        let mut pins = Vec::new();
        let mut typed_declarations = Vec::new();
        let mut supplied = Vec::new();
        let mut read: Vec<(SemanticValueSource, u32, RecordId)> = Vec::new();
        let mut targets = Vec::new();
        for (input, pinned) in summon.control.inputs.iter().zip(&admission.inputs) {
            let guard = |proof: &giwri_engine::consumer_admission::GuardProof| InputGuardProof {
                classifier: proof.classifier,
                classification: self.fates[&proof.classifier].0,
                label: proof.label.clone(),
                selected: proof.selected,
            };
            match pinned {
                PinnedInput::Fact {
                    fact,
                    resolution,
                    guard: proof,
                } => {
                    // Evidence inputs never get here: the scheduler refuses
                    // them when it is built.
                    let (
                        ConsumerInputSource::Semantic(giwri_grammar::AdmissionValuePath {
                            source: AdmissionValueSource::Slot(reference),
                            ..
                        }),
                        InputDelivery::Materialized { target, access },
                    ) = (&input.source, &input.delivery)
                    else {
                        return Err(unsupported(
                            &location,
                            "a disposition read or an environment-delivered slot",
                        ));
                    };
                    targets.push(target.clone());
                    routed.push(self.routed(&location, *fact, reference, target, *access)?);
                    pins.push(AdmittedInput::Value {
                        fact: *fact,
                        resolution: *resolution,
                        guard: proof.as_ref().map(guard),
                    });
                }
                PinnedInput::Absent { guard: proof } => pins.push(AdmittedInput::Absent {
                    guard: proof.as_ref().map(guard),
                }),
                PinnedInput::Given
                | PinnedInput::VisitNumber { .. }
                | PinnedInput::VisitLimit(_) => {
                    let (source, value, record) = match pinned {
                        PinnedInput::VisitNumber { number, visit } => {
                            let record = minted
                                .filter(|_| *visit == admission.scope)
                                .map_or_else(|| self.visits[visit].id(), LoopVisitRecord::id);
                            pins.push(AdmittedInput::VisitNumber {
                                number: *number,
                                visit: record,
                            });
                            (
                                SemanticValueSource::Visit(VisitValue::Number),
                                *number,
                                record,
                            )
                        }
                        PinnedInput::VisitLimit(limit) => {
                            pins.push(AdmittedInput::VisitLimit(*limit));
                            let record = minted.map_or_else(
                                || {
                                    *self
                                        .visit_ids(&admission.scope)
                                        .last()
                                        .expect("a visit limit is read inside its loop")
                                },
                                LoopVisitRecord::id,
                            );
                            (
                                SemanticValueSource::Visit(VisitValue::MaxVisits),
                                *limit,
                                record,
                            )
                        }
                        _ => {
                            return Err(unsupported(
                                &location,
                                "invocation and project values as 0.6 inputs",
                            ));
                        }
                    };
                    typed_declarations.push(TypedInput {
                        source: InputValueSource::Semantic(source.clone()),
                        delivery: input.delivery.clone(),
                    });
                    // The typed-delivery layer names a visit value without
                    // its loop, so one Summon reads each value once.
                    if let Some(seen) = read.iter().find(|seen| seen.0 == source) {
                        if *seen != (source, value, record) {
                            return Err(unsupported(
                                &location,
                                "visit values of two different loops in one Summon",
                            ));
                        }
                        continue;
                    }
                    read.push((source.clone(), value, record));
                    let value = CanonicalJson::saturating_integer(i128::from(value));
                    self.content
                        .preserve(DigestDomain::JsonValue, &value.to_canonical_bytes())
                        .at(&location)?;
                    supplied.push(
                        giwri_engine::VerifiedTypedValue::json(
                            source.clone(),
                            record,
                            value,
                            giwri_grammar::JsonShape::Integer {
                                min: 1,
                                max: i64::from(giwri_engine::MAX_LOOP_VISITS),
                            },
                        )
                        .at(&location)?,
                    );
                }
            }
        }
        let runtime = giwri_ritual::consumer_effective_runtime(
            self.ritual,
            &self.plan.nodes()[admission.node].name,
        )
        .expect("consumer validation resolves every Summon's Runtime");
        let typed = giwri_engine::prepare_typed_inputs(
            self.content,
            &typed_declarations,
            None,
            &supplied,
            &runtime.definition().env,
            &[],
            &targets,
        )
        .at(&location)?;
        let set = resolve_inputs(self.content, activation, &routed, None)
            .at(&location)?
            .coherent()
            .expect("validation refuses inputs whose targets overlap, so none can contradict");
        let set = set
            .with_typed_deliveries(typed.provenance().to_vec())
            .in_continuation(self.continuation)
            .with_admission(pins)
            .at(&location)?;
        Ok((
            set,
            PlanValues {
                typed,
                typed_declarations,
            },
        ))
    }

    fn routed(
        &self,
        location: &str,
        fact: RecordId,
        reference: &giwri_grammar::SlotRef,
        target: &giwri_grammar::ViewPath,
        access: giwri_grammar::AccessMode,
    ) -> Result<RoutedInput, GiwriError> {
        let (_, resolution) = &self.fates[&fact];
        let digest = resolution
            .as_ref()
            .and_then(|resolution| resolution.value(&reference.slot))
            .expect("the scheduler pins a slot only of a resolution that has it");
        let resolution = resolution.as_ref().expect("checked above");
        let producer = &self.ritual.summons[&reference.producer];
        let value = match producer.slots[&reference.slot].kind {
            SlotKind::Tree => ImmutableValue::tree(digest).at(location)?,
            SlotKind::File => ImmutableValue::file(digest).at(location)?,
            SlotKind::Json => json_file_projection(self.content, digest).at(location)?,
            SlotKind::Collection => return Err(unsupported(location, "collection inputs")),
        };
        let supply = PredecessorValue::new(
            giwri_ritual::ValueSource::Resolution,
            resolution.id(),
            reference.slot.clone(),
            value,
        )
        .expect("a resolution supplies a Resolution-class value");
        RoutedInput::new(
            giwri_ritual::EdgeBinding {
                slot: reference.slot.clone(),
                source: giwri_ritual::ValueSource::Resolution,
                target: target.clone(),
                access,
            },
            supply,
        )
        .at(location)
    }

    fn complete(
        &mut self,
        fact: RecordId,
        outcome: Result<giwri_engine::StagedOutcome, giwri_engine::ExecutionFailure>,
    ) -> Result<(), GiwriError> {
        let node = self.node_of[&fact];
        let location = self.location(node);
        // A member whose stop claim won is `cancelled` however its attempt
        // ended — even one the engine could not finish observing.
        let stopped = self
            .fail_fast_occurrence(fact)
            .map(|(group, scope, anchors)| self.occurrence_key(group, &scope, &anchors))
            .transpose()?
            .and_then(|key| self.arbiter.stopped_fate(&key, fact));
        let outcome = match member_end(outcome, stopped).at(&location)? {
            MemberEnd::Stopped { fate, attempted } => {
                return self.close_stopped(fact, fate, attempted);
            }
            MemberEnd::Settled(outcome) => *outcome,
        };
        // The routed Summon declares neither reuse nor a boundary, and its
        // plan keeps final authority, so every attempt is physical and
        // settles its Activation with a resolution or a terminal fate.
        let ActivationOutcome::Attempted(attempt) = &outcome else {
            unreachable!("the routed Summon declares no reuse, so nothing is substituted");
        };
        let fate = attempt
            .fate()
            .expect("a final attempt settles its Activation");
        let disposition = attempt.disposition();
        let result = match fate {
            ActivationFate::Resolved(resolution) => {
                self.fates
                    .insert(fact, (resolution.id(), Some(resolution.clone())));
                SettledResult {
                    disposition: Disposition::Resolved,
                    labels: if self.ritual.summons[&self.plan.nodes()[node].name]
                        .control
                        .outcomes
                        .is_some()
                    {
                        Some(resolution.outcomes().cloned().unwrap_or_default())
                    } else {
                        None
                    },
                    slots: resolution
                        .slots()
                        .iter()
                        .map(|slot| slot.slot().clone())
                        .collect(),
                }
            }
            ActivationFate::Terminal(terminal) => {
                self.fates.insert(fact, (terminal.id(), None));
                SettledResult {
                    disposition,
                    labels: None,
                    slots: std::collections::BTreeSet::new(),
                }
            }
            ActivationFate::Capture { .. } => {
                unreachable!("the routed Summon declares no boundary, so nothing is captured")
            }
        };
        self.visits_report.push(AwakenVisit {
            summon: self.plan.nodes()[node].name.to_string(),
            disposition: disposition_keyword(disposition).to_owned(),
            attempted: true,
            diagnostic: outcome.undelivered_launch(),
            created: None,
        });
        self.facts.settle(fact, result).at(&location)
    }
}

struct PlanValues {
    typed: giwri_engine::PreparedTypedInputs,
    typed_declarations: Vec<TypedInput>,
}

/// The producer-routed `Summon` the executor plans from: the same command,
/// Runtime, bindings, slots and typed deliveries, with no routing. The
/// consumer's ordinary inputs reach the view through its `ResolvedInputSet`.
fn routed_summon(summon: &ConsumerSummon, typed_inputs: Vec<TypedInput>) -> giwri_grammar::Summon {
    giwri_grammar::Summon {
        command: summon.command.clone(),
        boundary: None,
        reuse: None,
        ambiguous_retry: summon.ambiguous_retry,
        runtime: summon.runtime.clone(),
        timeout: summon.timeout,
        stdin: None,
        diagnostic_capture: summon.diagnostic_capture,
        typed_inputs,
        typed_stdin: None,
        inputs: Vec::new(),
        bindings: summon.bindings.clone(),
        slots: summon.slots.clone(),
        policy: None,
        route: None,
        max_visits: None,
        carry: std::collections::BTreeMap::new(),
        after: Vec::new(),
    }
}

/// Whether `text` declares the consumer surface, which only `awaken` (and
/// what it needs) executes.
pub(super) fn declares_consumer_surface(text: &str) -> bool {
    ConsumerRitualDocument::is_declared_by(text)
}

/// The pinned plan's visit path of one recorded `LoopVisit`, outermost first.
fn visit_path(
    visits: &HashMap<RecordId, &LoopVisitRecord>,
    plan: &ConsumerExecutionPlan,
    mut visit: RecordId,
) -> Result<VisitPath, String> {
    let mut path = Vec::new();
    loop {
        let record = visits
            .get(&visit)
            .ok_or_else(|| format!("missing LoopVisit {visit}"))?;
        let loop_index = plan
            .node_named(record.cycle_entry())
            .and_then(|node| plan.nodes()[node].entry_of)
            .ok_or_else(|| format!("LoopVisit {visit} names no loop of the pinned plan"))?;
        path.push((loop_index, record.ordinal()));
        match record.parent() {
            giwri_engine::LoopVisitParent::Visit(parent) => visit = parent,
            _ => break,
        }
    }
    path.reverse();
    Ok(path)
}

// clone-accepted: the recovered reads are derived from the durable `AdmittedInput` vocabulary while the live projection derives them from the scheduler's `PinnedInput`; the two vocabularies differ, and the revenance conformance run proves they agree.
/// The projection a recovered consumer-declared branch states, rebuilt from
/// its records alone: what every Activation, exhaustion and cohort result
/// was admitted on and read, and how each settled.
#[expect(
    clippy::too_many_lines,
    reason = "one pass reads each consumer family of the selected lineage cut"
)]
fn recovered_projection(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    plan: &ConsumerExecutionPlan,
    ritual: &ConsumerRitual,
) -> Result<(AdmissionProjection, Vec<u32>), String> {
    let load = |kind: RecordKind| -> Result<Vec<Vec<u8>>, String> {
        branch
            .selected_records()
            .iter()
            .filter(|record| record.kind() == kind)
            .map(|record| content.load(&record.digest()).text())
            .collect()
    };
    let visits: HashMap<RecordId, &LoopVisitRecord> = branch
        .loop_visits()
        .iter()
        .map(|visit| (visit.id(), visit))
        .collect();
    let path_of = |visit: RecordId| visit_path(&visits, plan, visit);
    let scope_of = |ids: &[RecordId]| {
        ids.last()
            .map_or_else(|| Ok(Vec::new()), |last| path_of(*last))
    };
    let mut budgets = vec![1; plan.loops().len()];
    for visit in branch.loop_visits() {
        let path = path_of(visit.id())?;
        budgets[path.last().expect("a visit path ends with its own visit").0] = visit.budget();
    }

    let mut results: HashMap<RecordId, SettledResult> = HashMap::new();
    for bytes in load(RecordKind::ActivationResolution)? {
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).text()?;
        let slots = giwri_engine::recorded_slot_values(&bytes).text()?;
        let activation = RecordId::new(RecordKind::Activation, facts.activation().as_uuid())
            .expect("an ActivationId is a UUIDv7");
        results.insert(
            activation,
            SettledResult {
                disposition: Disposition::Resolved,
                labels: facts.outcomes().cloned(),
                slots: slots.into_iter().map(|(slot, _)| slot).collect(),
            },
        );
    }
    for bytes in load(RecordKind::TerminalDisposition)? {
        let terminal = giwri_engine::TerminalDisposition::decode(&bytes).text()?;
        let activation = RecordId::new(RecordKind::Activation, terminal.activation().as_uuid())
            .expect("an ActivationId is a UUIDv7");
        results.insert(
            activation,
            SettledResult {
                disposition: terminal.disposition(),
                labels: None,
                slots: std::collections::BTreeSet::new(),
            },
        );
    }
    let mut pins: HashMap<RecordId, Vec<RecordId>> = HashMap::new();
    for bytes in load(RecordKind::ResolvedInputSet)? {
        let set = giwri_engine::ResolvedInputSet::decode(&bytes).text()?;
        let mut reads = Vec::new();
        for pin in set.admission().unwrap_or_default() {
            let (fact, guard) = match pin {
                AdmittedInput::Value { fact, guard, .. } => (Some(*fact), guard.as_ref()),
                AdmittedInput::Absent { guard } => (None, guard.as_ref()),
                _ => (None, None),
            };
            for id in fact.into_iter().chain(guard.map(|proof| proof.classifier)) {
                if !reads.contains(&id) {
                    reads.push(id);
                }
            }
        }
        pins.insert(set.id(), reads);
    }

    let mut pending: Vec<(RecordId, giwri_engine::consumer_admission::ConsumerFact)> = Vec::new();
    for bytes in load(RecordKind::AdmissionDecision)? {
        let decision = AdmissionRecord::decode(&bytes).text()?;
        let node = pinned_node(plan, decision.key().consumer(), decision.id())?;
        let mut scope = scope_of(decision.key().scope_path())?;
        if let Some(visit) = decision.visit() {
            scope = path_of(visit)?;
        }
        pending.push((
            decision.activation(),
            giwri_engine::consumer_admission::ConsumerFact {
                family: giwri_engine::consumer_admission::FactFamily::Activation,
                node,
                scope,
                anchors: decision.key().anchors().to_vec(),
                reads: pins
                    .get(&decision.resolved_inputs())
                    .cloned()
                    .unwrap_or_default(),
                result: results
                    .get(&decision.activation())
                    .cloned()
                    .map(|mut result| {
                        if ritual.summons[decision.key().consumer()]
                            .control
                            .outcomes
                            .is_some()
                            && result.disposition == Disposition::Resolved
                        {
                            result
                                .labels
                                .get_or_insert_with(std::collections::BTreeSet::new);
                        } else {
                            result.labels = None;
                        }
                        result
                    }),
            },
        ));
    }
    for bytes in load(RecordKind::Exhaustion)? {
        let record = ExhaustionRecord::decode(&bytes).text()?;
        let scope = path_of(record.final_visit())?;
        let loop_index = scope.last().expect("a final visit is a visit").0;
        pending.push((
            record.id(),
            giwri_engine::consumer_admission::ConsumerFact {
                family: giwri_engine::consumer_admission::FactFamily::Exhaustion,
                node: plan.loops()[loop_index].exhaustion,
                scope,
                anchors: record.anchors().to_vec(),
                reads: Vec::new(),
                result: Some(SettledResult {
                    disposition: Disposition::Resolved,
                    labels: None,
                    slots: std::collections::BTreeSet::new(),
                }),
            },
        ));
    }
    for bytes in load(RecordKind::GroupResult)? {
        let record = GroupResultRecord::decode(&bytes).text()?;
        let node = pinned_node(plan, record.key().group(), record.id())?;
        pending.push((
            record.id(),
            giwri_engine::consumer_admission::ConsumerFact {
                family: giwri_engine::consumer_admission::FactFamily::Group,
                node,
                scope: scope_of(record.key().scope_path())?,
                anchors: record.key().anchors().to_vec(),
                reads: record.members().to_vec(),
                result: Some(cohort_result(record.outcome())),
            },
        ));
    }
    let mut projection = AdmissionProjection::default();
    for stop in branch.group_stops() {
        let node = pinned_node(plan, stop.key().group(), stop.id())?;
        projection.record_stop(
            node,
            scope_of(stop.key().scope_path())?,
            stop.key().anchors().to_vec(),
        );
    }
    join_in_causal_order(&mut projection, pending)?;
    Ok((projection, budgets))
}

/// The plan node a recorded fact names.
fn pinned_node(
    plan: &ConsumerExecutionPlan,
    name: &Name,
    record: RecordId,
) -> Result<usize, String> {
    plan.node_named(name)
        .ok_or_else(|| format!("{record} names '{name}', which the pinned plan does not declare"))
}

/// Join recorded facts in causal order: each once everything it names has.
fn join_in_causal_order(
    projection: &mut AdmissionProjection,
    mut pending: Vec<(RecordId, giwri_engine::consumer_admission::ConsumerFact)>,
) -> Result<(), String> {
    while !pending.is_empty() {
        let before = pending.len();
        let mut waiting = Vec::new();
        for (id, fact) in pending {
            let ready = fact
                .anchors
                .iter()
                .chain(&fact.reads)
                .all(|other| projection.fact(*other).is_some());
            if ready {
                projection.insert(id, fact).text()?;
            } else {
                waiting.push((id, fact));
            }
        }
        if waiting.len() == before {
            let (id, fact) = &waiting[0];
            let missing = fact
                .anchors
                .iter()
                .chain(&fact.reads)
                .find(|other| projection.fact(**other).is_none())
                .expect("a waiting fact names a fact not yet joined");
            return Err(format!(
                "recorded fact {id} names {missing}, which is outside the selected lineage"
            ));
        }
        pending = waiting;
    }
    Ok(())
}

/// `giwri resume` of a consumer-declared run. A settled branch — nothing
/// pending and nothing the pinned plan would still admit — resumes as no
/// work; anything else is refused rather than guessed at.
/// How one finished attempt closes its Activation.
#[derive(Debug)]
enum MemberEnd {
    /// Its outcome is recorded.
    Settled(Box<ActivationOutcome>),
    /// Its stop claim won: it closes `cancelled` with `fate`, `attempted`
    /// when its Waking had started.
    Stopped { fate: RecordId, attempted: bool },
}

/// A member whose stop claim won (`stopped` names its fate) is `cancelled`
/// however its attempt ended — even one the engine could not finish
/// observing, since the stop claim is authoritative.
fn member_end(
    outcome: Result<giwri_engine::StagedOutcome, giwri_engine::ExecutionFailure>,
    stopped: Option<RecordId>,
) -> Result<MemberEnd, giwri_engine::ExecutionFailure> {
    match (outcome, stopped) {
        (Ok(giwri_engine::StagedOutcome::Cancelled { waking, cancelled }), _) => {
            Ok(MemberEnd::Stopped {
                fate: cancelled,
                attempted: waking.is_some(),
            })
        }
        (Err(failure), Some(fate)) => Ok(MemberEnd::Stopped {
            fate,
            attempted: failure.ambiguous_waking().is_some(),
        }),
        (Ok(giwri_engine::StagedOutcome::Settled(outcome)), _) => {
            Ok(MemberEnd::Settled(Box::new(outcome)))
        }
        (Err(failure), None) => Err(failure),
    }
}

pub(super) fn resume_settled(
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
    branch: giwri_engine::BranchRecovery,
    anchored: &ProjectAnchor,
    parent: RecordId,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let project_root = anchored.path();
    let refuse = |detail: String| graph_instance_admission_error(project_root, detail);
    // Finish whatever a crash left of the branch's fail-fast arbitration
    // first (plan §4.8): a won settlement is published from its staging, a
    // stop-won member gets the fate its claim named, and contradictory
    // claims refuse the resume. What it wrote is then selected afresh.
    let cache = MaterializationCache::under_anchored(anchored);
    let recovered = giwri_engine::recover_group_members(
        content,
        registry,
        cache.engine_root(),
        branch.selected_records(),
    )
    .text()
    .map_err(&refuse)?;
    let branch = if recovered.wrote() {
        giwri_engine::reconstruct_branch(
            content,
            registry,
            branch.continuation(),
            &giwri_store::Promised::nothing(),
        )
        .text()
        .map_err(&refuse)?
    } else {
        branch
    };
    let branch = &branch;
    let instance = branch.graph_instance_record();
    let bytes = content
        .load(&instance.definition_text())
        .text()
        .map_err(&refuse)?;
    let text = String::from_utf8(bytes).text().map_err(&refuse)?;
    let (identity, document) = ConsumerDocumentIdentity::compute(&text)
        .text()
        .map_err(&refuse)?;
    if identity.definition_text() != instance.definition_text()
        || identity.normalized_fault_overlay() != instance.normalized_fault_overlay()
        || identity.normalized_run_metadata() != instance.normalized_run_metadata()
    {
        return Err(refuse(
            "the pinned DefinitionText does not reproduce the GraphInstance's recorded identity"
                .to_owned(),
        ));
    }
    let validated = ValidatedConsumerRitual::validate(document.ritual)
        .text()
        .map_err(&refuse)?;
    let plan = validated.execution_plan();
    let (facts, budgets) =
        recovered_projection(content, branch, plan, validated.ritual()).map_err(refuse)?;
    let scheduler = ConsumerScheduler::new(plan, budgets)
        .text()
        .map_err(&refuse)?;
    let decisions = scheduler.decide(&facts).text().map_err(&refuse)?;
    let (successes, failures, pending) = facts.leaves();
    if !decisions.is_empty() || pending != 0 {
        return Err(unsupported(
            "resume",
            "resuming unfinished work of a 0.6 run; only a settled branch resumes, as no work",
        ));
    }
    let payload = AwakenPayload {
        entries: validated
            .ritual()
            .entries
            .iter()
            .map(ToString::to_string)
            .collect(),
        sandbox: instance.executor_profile().to_owned(),
        visits: Vec::new(),
        outcome: Some(leaf_report(successes, failures, pending)),
        resume: Some(super::report::ResumeReport {
            parent: parent.to_string(),
            child: None,
            no_work: true,
        }),
    };
    let sound = super::report::is_sound(&payload);
    Ok((payload, sound))
}

#[cfg(test)]
mod tests;
