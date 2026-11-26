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
    AdmittedInput, BoundScope, ConsumerAdmissionWrite, ConsumerFactWrite,
    EffectiveConfigurationSnapshot, ExecutionContinuationRecord, Executor, ExhaustionRecord,
    GraphInstanceRecord, GroupResultRecord, GroupStopKey, GroupStopRecord, ImmutableValue,
    InputGuardProof, InvocationValues, InvocationValuesRecord, LoopVisitRecord,
    MaterializationCache, MaterializationSource, OutcomeContract, PredecessorValue, ProjectAnchor,
    Resolution, RoutedInput, ViewSpec, record_consumer_admission, record_consumer_fact,
    resolve_inputs,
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
        if summon.reuse.is_some() {
            return Err(unsupported(
                &location,
                "exact reuse on the 0.6 surface, whose key does not yet bind the outcome contract",
            ));
        }
        if summon.control.stdin.is_some() {
            return Err(unsupported(&location, "stdin delivery on the 0.6 surface"));
        }
        let visit_inputs = summon
            .control
            .inputs
            .iter()
            .filter(|input| {
                matches!(
                    &input.source,
                    ConsumerInputSource::Semantic(path)
                        if matches!(path.source, AdmissionValueSource::Iteration { .. })
                )
            })
            .count();
        if visit_inputs > 2 {
            return Err(unsupported(
                &location,
                "more than one visit number and limit read",
            ));
        }
    }
    for (name, group) in &ritual.groups {
        if group.fail_fast.is_some() {
            return Err(unsupported(
                &format!("ritual.group.{name}"),
                "fail-fast groups (member stop and settlement claims are not yet executed)",
            ));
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
        ConsumerDocumentIdentity::compute(&invocation.text).map_err(|error| {
            graph_instance_admission_error(invocation.ritual_path, error.to_string())
        })?;
    let validated = ValidatedConsumerRitual::validate(document.ritual).map_err(|error| {
        graph_instance_admission_error(invocation.ritual_path, error.to_string())
    })?;
    let ritual = validated.ritual();
    let plan = validated.execution_plan();
    refuse_unsupported(ritual, &invocation)?;
    let invocation_values =
        resolve_invocation_arguments(&ritual.arguments, invocation.argument_selections)?;
    let budgets = budgets(plan, ritual, &invocation_values)?;
    let scheduler = ConsumerScheduler::new(plan, budgets)
        .map_err(|error| unsupported(&location, error.to_string()))?;
    let secrets = secret_source(invocation.secret)?;

    let executor_instance = ExecutorInstanceId::generate();
    let workspace = tempfile::Builder::new()
        .prefix(&format!("giwri-awaken-{executor_instance}-"))
        .tempdir_in(invocation.workspace_root)
        .map_err(|error| engine_error(&location, error))?;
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
    let source = graph_instance_admission_result(
        invocation.ritual_path,
        graph_instance_source(
            invocation.ritual_path,
            invocation.anchored,
            admission.tree,
            invocation.text.as_bytes(),
            content.as_ref(),
        ),
    )?;
    let instance = graph_instance_admission_result(
        invocation.ritual_path,
        GraphInstanceRecord::consumer_declared(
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
        ),
    )?;
    let continuation = ExecutionContinuationId::generate();
    let continuation_id = RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("an ExecutionContinuationId is already a UUIDv7");
    let continuation_record = graph_instance_admission_result(
        invocation.ritual_path,
        ExecutionContinuationRecord::root(continuation_id, instance.id()).and_then(|root| {
            root.with_max_in_flight(
                u8::try_from(invocation.max_in_flight)
                    .expect("the public execution policy validates its worker cap"),
            )
        }),
    )?;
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
    .map_err(|error| graph_instance_admission_error(invocation.ritual_path, error.to_string()))?;

    let mut driver = Driver {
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
        frontier: if pending == 0 {
            OutcomeFrontier::Closed
        } else {
            OutcomeFrontier::Open
        },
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
            let Some(declaration) = ritual
                .summons
                .get(entry)
                .and_then(|summon| summon.control.max_visits.as_ref())
            else {
                return Ok(1);
            };
            values
                .get(&declaration.argument)
                .and_then(|value| CanonicalJson::parse(value.canonical_bytes()).ok())
                .and_then(|value| value.integral())
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| {
                    unsupported(
                        &format!("ritual.summon.{entry}.max_visits"),
                        "a visit budget that is not a positive integer argument",
                    )
                })
        })
        .collect()
}

struct Job<'r> {
    fact: RecordId,
    plan: ActivationPlan,
    runtime: giwri_ritual::EffectiveRuntime<'r>,
}

struct Driver<'r, 'e> {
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
                    let sender = sender.clone();
                    scope.spawn(move || {
                        let outcome = executor.execute(&job.plan, job.runtime);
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
            let decisions = self
                .scheduler
                .decide(&self.facts)
                .map_err(|error| unsupported("Ritual", error.to_string()))?;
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
                .map_err(|error| engine_error("Ritual", error))?;
                record_consumer_fact(
                    self.content,
                    self.registry,
                    ConsumerFactWrite::Exhaustion(&record),
                )
                .map_err(|error| engine_error("Ritual", error))?;
                record.id()
            }
            ConsumerDecision::Cohort {
                node,
                scope,
                anchors,
                members,
                outcome,
            } => {
                let key = GroupStopKey::new(
                    self.continuation_record.id(),
                    self.plan.nodes()[*node].name.clone(),
                    self.visit_ids(scope),
                    anchors.clone(),
                )
                .map_err(|error| engine_error("Ritual", error))?;
                let record = GroupResultRecord::new(
                    RecordId::generate(RecordKind::GroupResult),
                    self.continuation_record.id(),
                    key,
                    members.clone(),
                    outcome.clone(),
                    None,
                )
                .map_err(|error| engine_error("Ritual", error))?;
                record_consumer_fact(
                    self.content,
                    self.registry,
                    ConsumerFactWrite::Result(&record),
                )
                .map_err(|error| engine_error("Ritual", error))?;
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
            } => {
                // Fail-fast groups are refused before the run starts, so a
                // stop is recorded only for a recovered occurrence.
                let key = GroupStopKey::new(
                    self.continuation_record.id(),
                    self.plan.nodes()[*node].name.clone(),
                    self.visit_ids(scope),
                    anchors.clone(),
                )
                .map_err(|error| engine_error("Ritual", error))?;
                let record = GroupStopRecord::new(
                    RecordId::generate(RecordKind::GroupStop),
                    self.continuation_record.id(),
                    key,
                )
                .map_err(|error| engine_error("Ritual", error))?;
                record_consumer_fact(
                    self.content,
                    self.registry,
                    ConsumerFactWrite::Stop(&record),
                )
                .map_err(|error| engine_error("Ritual", error))?;
                self.facts
                    .record_stop(*node, scope.clone(), anchors.clone());
                return Ok(());
            }
        };
        self.facts
            .insert(id, fact.expect("every decision but a stop records a fact"))
            .map_err(|error| engine_error("Ritual", error))
    }

    fn evidence(&self, fact: RecordId) -> Result<AdmittedEvidence, GiwriError> {
        let made = match fact.kind() {
            RecordKind::Activation => AdmittedEvidence::settled(fact, self.fates[&fact].0),
            _ => AdmittedEvidence::recorded(fact),
        };
        made.map_err(|error| engine_error("Ritual", error))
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
            .map_err(|error| engine_error(&location, error))?;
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
            .ok_or_else(|| {
                unsupported(
                    &location,
                    "an alternative whose conditions do not align with its atoms",
                )
            })?;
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
        .map_err(|error| engine_error(&location, error))?;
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
        .map_err(|error| engine_error(&location, error))?;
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
        .map_err(|error| engine_error(&location, error))?;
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
        .map_err(|error| engine_error(&location, error))?;
        if let Some(visit) = visit {
            self.visits.insert(admission.scope.clone(), visit);
        }
        self.node_of.insert(activation_id, admission.node);

        let runtime = giwri_ritual::consumer_effective_runtime(self.ritual, &node.name)
            .expect("consumer validation resolves every Summon's Runtime");
        let legacy = routed_summon(summon, plan_values.typed_declarations);
        let mut scopes: Vec<BoundScope> = set
            .inputs()
            .iter()
            .map(|input| {
                let source =
                    if matches!(input.value().kind(), giwri_domain::TreeEntryKind::Directory) {
                        MaterializationSource::Tree(input.value().content())
                    } else {
                        MaterializationSource::File {
                            content: input.value().content(),
                            executable: false,
                        }
                    };
                BoundScope::inheriting(
                    giwri_grammar::BindingKind::Read,
                    input.target().clone(),
                    source,
                )
            })
            .collect();
        scopes.extend_from_slice(plan_values.typed.view_scopes());
        scopes.extend(
            summon
                .bindings
                .iter()
                .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone())),
        );
        let mut plan = ActivationPlan::of_summon(
            activation,
            self.continuation,
            node.name.clone(),
            &legacy,
            runtime.definition(),
            self.ritual.diagnostic_capture,
            set.id(),
            ViewSpec::new(scopes),
        )
        .with_environment_additions(plan_values.typed.environment());
        if let Some(outcomes) = &summon.control.outcomes {
            plan = plan.classified_by(
                OutcomeContract::new(&summon.slots, outcomes.clone())
                    .map_err(|error| unsupported(&location, error.to_string()))?,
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
                    let ConsumerInputSource::Semantic(path) = &input.source else {
                        return Err(unsupported(&location, "evidence inputs"));
                    };
                    let (
                        AdmissionValueSource::Slot(reference),
                        InputDelivery::Materialized { target, access },
                    ) = (&path.source, &input.delivery)
                    else {
                        return Err(unsupported(
                            &location,
                            "a disposition read or an environment-delivered slot",
                        ));
                    };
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
                    let value = CanonicalJson::saturating_integer(i128::from(value));
                    self.content
                        .preserve(DigestDomain::JsonValue, &value.to_canonical_bytes())
                        .map_err(|error| engine_error(&location, error))?;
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
                        .map_err(|error| engine_error(&location, error))?,
                    );
                    typed_declarations.push(TypedInput {
                        source: InputValueSource::Semantic(source),
                        delivery: input.delivery.clone(),
                    });
                }
            }
        }
        let runtime = giwri_ritual::consumer_effective_runtime(
            self.ritual,
            &self.plan.nodes()[admission.node].name,
        )
        .expect("consumer validation resolves every Summon's Runtime");
        let targets: Vec<_> = summon
            .control
            .inputs
            .iter()
            .filter_map(|input| match &input.delivery {
                InputDelivery::Materialized { target, .. } => Some(target.clone()),
                InputDelivery::Environment(_) => None,
            })
            .collect();
        let typed = giwri_engine::prepare_typed_inputs(
            self.content,
            &typed_declarations,
            None,
            &supplied,
            &runtime.definition().env,
            &[],
            &targets,
        )
        .map_err(|error| engine_error(&location, error))?;
        let set = match resolve_inputs(self.content, activation, &routed, None)
            .map_err(|error| engine_error(&location, error))?
        {
            Resolution::Coherent(set) => set,
            Resolution::Conflicted(_) => {
                return Err(unsupported(
                    &location,
                    "overlapping input values on the 0.6 surface",
                ));
            }
        };
        let set = set
            .with_typed_deliveries(typed.provenance().to_vec())
            .in_continuation(self.continuation)
            .with_admission(pins)
            .map_err(|error| engine_error(&location, error))?;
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
        let resolution = resolution.as_ref().ok_or_else(|| {
            engine_error(location, format!("{} did not resolve", reference.producer))
        })?;
        let digest = resolution.value(&reference.slot).ok_or_else(|| {
            engine_error(
                location,
                format!("{} has no slot {}", reference.producer, reference.slot),
            )
        })?;
        let producer = &self.ritual.summons[&reference.producer];
        let value = match producer.slots[&reference.slot].kind {
            SlotKind::Tree => {
                ImmutableValue::tree(digest).map_err(|error| engine_error(location, error))?
            }
            SlotKind::File => {
                ImmutableValue::file(digest).map_err(|error| engine_error(location, error))?
            }
            SlotKind::Json => json_file_projection(self.content, digest)
                .map_err(|error| engine_error(location, error))?,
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
        .map_err(|error| engine_error(location, error))
    }

    fn complete(
        &mut self,
        fact: RecordId,
        outcome: Result<ActivationOutcome, giwri_engine::ExecutionFailure>,
    ) -> Result<(), GiwriError> {
        let node = self.node_of[&fact];
        let location = self.location(node);
        let outcome = outcome.map_err(|error| engine_error(&location, error))?;
        let ActivationOutcome::Attempted(attempt) = &outcome else {
            return Err(unsupported(
                &location,
                "reuse substitution on the 0.6 surface",
            ));
        };
        let fate = attempt.fate().ok_or_else(|| {
            engine_error(&location, "a final attempt left its Activation unsettled")
        })?;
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
            ActivationFate::Capture { .. } => {
                return Err(unsupported(&location, "a Capture fate on the 0.6 surface"));
            }
            ActivationFate::Terminal(terminal) => {
                self.fates.insert(fact, (terminal.id(), None));
                SettledResult {
                    disposition,
                    labels: None,
                    slots: std::collections::BTreeSet::new(),
                }
            }
        };
        self.visits_report.push(AwakenVisit {
            summon: self.plan.nodes()[node].name.to_string(),
            disposition: disposition_keyword(disposition).to_owned(),
            attempted: true,
            diagnostic: outcome.undelivered_launch(),
            created: None,
        });
        self.facts
            .settle(fact, result)
            .map_err(|error| engine_error(&location, error))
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
            .map(|record| {
                content
                    .load(&record.digest())
                    .map_err(|error| error.to_string())
            })
            .collect()
    };
    let decoded = |kind, error: &str| -> Result<Vec<Vec<u8>>, String> {
        load(kind).map_err(|cause| format!("{error}: {cause}"))
    };
    let visits: HashMap<RecordId, &LoopVisitRecord> = branch
        .loop_visits()
        .iter()
        .map(|visit| (visit.id(), visit))
        .collect();
    let path_of = |mut visit: RecordId| -> Result<VisitPath, String> {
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
    };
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
    for bytes in decoded(RecordKind::ActivationResolution, "an ActivationResolution")? {
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes)
            .map_err(|error| error.to_string())?;
        let slots =
            giwri_engine::recorded_slot_values(&bytes).map_err(|error| error.to_string())?;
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
    for bytes in decoded(RecordKind::TerminalDisposition, "a TerminalDisposition")? {
        let terminal =
            giwri_engine::TerminalDisposition::decode(&bytes).map_err(|error| error.to_string())?;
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
    for bytes in decoded(RecordKind::ResolvedInputSet, "a ResolvedInputSet")? {
        let set =
            giwri_engine::ResolvedInputSet::decode(&bytes).map_err(|error| error.to_string())?;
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
    for bytes in decoded(RecordKind::AdmissionDecision, "an AdmissionDecision")? {
        let decision = AdmissionRecord::decode(&bytes).map_err(|error| error.to_string())?;
        let node = plan.node_named(decision.key().consumer()).ok_or_else(|| {
            format!(
                "AdmissionDecision {} names no node of the pinned plan",
                decision.id()
            )
        })?;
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
    for bytes in decoded(RecordKind::Exhaustion, "an Exhaustion")? {
        let record = ExhaustionRecord::decode(&bytes).map_err(|error| error.to_string())?;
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
    for bytes in decoded(RecordKind::GroupResult, "a GroupResult")? {
        let record = GroupResultRecord::decode(&bytes).map_err(|error| error.to_string())?;
        let node = plan.node_named(record.key().group()).ok_or_else(|| {
            format!(
                "GroupResult {} names no group of the pinned plan",
                record.id()
            )
        })?;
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
    // Facts arrive in causal order: each joins once everything it names has.
    let mut projection = AdmissionProjection::default();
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
                projection
                    .insert(id, fact)
                    .map_err(|error| error.to_string())?;
            } else {
                waiting.push((id, fact));
            }
        }
        if waiting.len() == before {
            return Err("the recorded facts name facts outside the selected lineage".to_owned());
        }
        pending = waiting;
    }
    Ok((projection, budgets))
}

/// `giwri resume` of a consumer-declared run. A settled branch — nothing
/// pending and nothing the pinned plan would still admit — resumes as no
/// work; anything else is refused rather than guessed at.
pub(super) fn resume_settled(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    project_root: &Path,
    parent: RecordId,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let refuse = |detail: String| graph_instance_admission_error(project_root, detail);
    let instance = branch.graph_instance_record();
    let bytes = content
        .load(&instance.definition_text())
        .map_err(|error| refuse(error.to_string()))?;
    let text = String::from_utf8(bytes).map_err(|error| refuse(error.to_string()))?;
    let (identity, document) =
        ConsumerDocumentIdentity::compute(&text).map_err(|error| refuse(error.to_string()))?;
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
        .map_err(|error| refuse(error.to_string()))?;
    let plan = validated.execution_plan();
    let (facts, budgets) =
        recovered_projection(content, branch, plan, validated.ritual()).map_err(refuse)?;
    let scheduler =
        ConsumerScheduler::new(plan, budgets).map_err(|error| refuse(error.to_string()))?;
    let decisions = scheduler
        .decide(&facts)
        .map_err(|error| refuse(error.to_string()))?;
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
