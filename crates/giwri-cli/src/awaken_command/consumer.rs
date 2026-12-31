//! `giwri invoke`: the one traversal of a Ritual.
//!
//! It admits the run root (project Capture first, then the `GraphInstance`,
//! root continuation and invocation values in one transaction), then drives
//! [`ConsumerScheduler`] to quiescence: each step's decisions are recorded
//! atomically before anything they admit is launched, so the projection the
//! next step reads is always a projection of durable facts.

use super::{
    AnySandbox, admit_graph_instance, graph_instance_admission_error,
    graph_instance_admission_result, graph_instance_source, json_file_projection,
    recorded_run_error, resolve_invocation_arguments, secret_source, select_sandbox,
};
use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{
    ActivationId, CanonicalJson, ClockQuality, ContentDigest, Disposition, ExecutionContinuationId,
    ExecutorInstanceId, ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_engine::consumer_admission::{
    AdmissionProjection, ConsumerDecision, ConsumerFact, ConsumerScheduler, FactFamily,
    PinnedInput, PlannedAdmission, SettledResult, VisitPath, cohort_fact, cohort_result,
};
use giwri_engine::{
    ActivationOutcome, ActivationPlan, ActivationRecord, AdmissionKind, AdmissionParts,
    AdmissionRecord, AdmissionRecordKey, AdmittedCondition, AdmittedEvidence, AdmittedInput,
    AttemptAuthority, AttemptCoordinates, BoundInput, BoundaryCrossing, CleanupOutcome,
    ConsumerAdmissionWrite, ConsumerFactWrite, EffectiveConfigurationSnapshot,
    ExecutionContinuationRecord, Executor, ExhaustionRecord, GraphInstanceRecord,
    GroupResultRecord, GroupStopKey, GroupStopRecord, ImmutableValue, InputGuardProof,
    InvocationValues, InvocationValuesRecord, LoopVisitRecord, MaterializationCache,
    OutcomeContract, PredecessorValue, ProjectAnchor, record_consumer_admission,
    record_consumer_fact, resolve_inputs,
};
use giwri_grammar::{
    AdmissionValueSource, BoundarySummon, ConsumerInputSource, ConsumerRitual, ConsumerSummon,
    InputDelivery, InputValueSource, Name, ProjectConfig, SlotKind, TypedInput,
    ValueSource as SemanticValueSource, VisitValue,
};
use giwri_protocol::MachineWarning;
use giwri_ritual::{
    ConsumerExecutionPlan, DocumentIdentity, PlanNodeKind, ValidatedConsumerRitual,
};
use giwri_sandbox::Sandbox as _;
use giwri_store::{ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use super::report::{AwakenPayload, AwakenVisit, OutcomeReport, disposition_keyword};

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
    pub choose_association:
        &'a mut dyn FnMut(
            &crate::history_association::AssociationQuestion,
        ) -> Result<crate::history_association::AssociationAnswer, String>,
    pub max_in_flight: usize,
    pub retain_scratch_on_limit: bool,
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

/// The run's end when the engine itself panicked while running a step.
fn crashed(location: &str, panic: &(dyn std::any::Any + Send)) -> GiwriError {
    let said = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("it gave no reason");
    GiwriError::from(ExecError::new(
        location,
        ExecErrorKind::EngineCrashed(said.to_owned()),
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
    fn recorded_at(self, path: &Path) -> Result<T, GiwriError>;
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

    fn recorded_at(self, path: &Path) -> Result<T, GiwriError> {
        self.map_err(|error| recorded_run_error(path, error.to_string()))
    }
}

/// The refusals this runtime makes before anything durable is written.
fn refuse_unsupported(ritual: &ConsumerRitual) -> Result<(), GiwriError> {
    let fail_fast_members: std::collections::BTreeSet<&Name> = ritual
        .groups
        .values()
        .filter(|group| group.fail_fast.is_some())
        .flat_map(|group| &group.members)
        // A group over an expansion governs its template's members.
        .map(|member| {
            ritual
                .expansions
                .get(member)
                .map_or(member, |site| &site.template)
        })
        .collect();
    for (name, summon) in &ritual.summons {
        let location = format!("ritual.summon.{name}");
        // A fail-fast member answers to its occurrence's settlement
        // arbitration, which an engine-side crossing and an exact
        // substitution (neither of which has a Waking to stage or stop) do
        // not take part in.
        if fail_fast_members.contains(name)
            && (summon.boundary.is_some()
                || summon.reuse == Some(giwri_grammar::ReusePolicy::Exact))
        {
            return Err(unsupported(
                &location,
                "a boundary or exact-reuse Summon as a fail-fast group member",
            ));
        }
        if summon
            .control
            .inputs
            .iter()
            .any(|input| match &input.source {
                ConsumerInputSource::Evidence(reference) => {
                    input.delivery.materialized().is_none()
                        || ritual.summons[&reference.producer].slots[&reference.slot].kind
                            == SlotKind::Collection
                }
                ConsumerInputSource::Semantic(_) => false,
            })
        {
            return Err(unsupported(
                &location,
                "retained evidence delivered by environment, or of a collection slot",
            ));
        }
    }
    Ok(())
}

/// Run one consumer-declared Ritual.
#[expect(
    clippy::too_many_lines,
    reason = "the root admission keeps its ordered refusal and durability boundaries visible in one place"
)]
pub(super) fn run(
    invocation: ConsumerInvocation<'_>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let location = invocation.ritual_path.display().to_string();
    // The canonical loader, so a document that does not parse or validate
    // is refused with its own definition or graph code, before anything is
    // captured.
    let loaded = crate::document_loading::load_live_text(
        invocation.text.clone(),
        invocation.ritual_path,
        Some(crate::document_loading::LiveProject {
            root: invocation.anchored.path(),
            config: invocation.config,
        }),
    )?;
    let fills = loaded.fill_texts();
    let crate::document_loading::Loaded {
        ritual: validated,
        identity,
        ..
    } = &loaded;
    let ritual = validated.ritual();
    let plan = validated.execution_plan();
    refuse_unsupported(ritual)?;
    let selected = super::parse_entry_selection(invocation.entry)?;
    let declared: BTreeSet<Name> = ritual.entries.iter().cloned().collect();
    let entries = giwri_engine::resolve_entry_selection(&declared, &selected)
        .map_err(super::entry_selection_error)?;
    let invocation_values =
        resolve_invocation_arguments(&ritual.arguments, invocation.argument_selections)?;
    let scheduler = ConsumerScheduler::new(plan, budgets(plan, ritual, &invocation_values))
        .refused_at(&location)?
        .without_entries(unselected_entries(plan, ritual, &entries));
    let secrets = secret_source(invocation.secret)?;
    // Before Capture or any execution state (`history_association`), with
    // the 0.6 normalized-definition identity: a revision matches only when
    // it was recorded from a semantically identical 0.6 document.
    let ritual_revision = crate::history_association::resolve(
        invocation.anchored.path(),
        invocation.ritual_path,
        invocation.config,
        identity,
        invocation.association,
        invocation.choose_association,
    )?;

    let executor_instance = ExecutorInstanceId::generate();
    let workspace = tempfile::Builder::new()
        .prefix(&format!("giwri-awaken-{executor_instance}-"))
        .tempdir_in(invocation.workspace_root)
        .map_err(|error| {
            crate::content_substrate::storage_error(invocation.workspace_root, &error)
        })?;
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
    let executor = if invocation.retain_scratch_on_limit {
        executor.retaining_scratch_on_limit()
    } else {
        executor
    };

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
    let entries: Vec<Name> = entries.into_iter().collect();
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &entries,
        if selected.is_empty() {
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry
        } else {
            giwri_engine::EntrySelectionSource::Explicit
        },
        &invocation_values,
        loaded.pinned_composition(),
    );
    let source = graph_instance_source(
        invocation.ritual_path,
        invocation.anchored,
        admission.tree,
        invocation.text.as_bytes(),
        content.as_ref(),
    );
    let source = graph_instance_admission_result(invocation.ritual_path, source)?;
    let instance = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        identity.definition_text(),
        identity.normalized_definition(),
        identity.normalized_fault_overlay(),
        identity.normalized_run_metadata(),
        configuration.digest(),
        admission.observation,
        admission.tree,
        source,
        started_at,
        sandbox_kind.keyword(),
        env!("CARGO_PKG_VERSION"),
        ritual_revision,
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
        &fills,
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
        scope: continuation_record.id(),
        facts: AdmissionProjection::default(),
        visits: HashMap::new(),
        fates: HashMap::new(),
        node_of: HashMap::new(),
        queue: VecDeque::new(),
        waiting: Vec::new(),
        told: HashMap::new(),
        visits_report: Vec::new(),
        stops: HashMap::new(),
        attempts: HashMap::new(),
        invocation: &invocation_values,
        invocation_record: invocation_record.id(),
        capture: (admission.observation, admission.tree),
        captured: HashMap::new(),
        populations: mapped::Populations::default(),
        started: HashSet::new(),
        crossings: super::Crossings {
            anchor: invocation.anchored,
            config: invocation.config,
            content: content.as_ref(),
            registry: &registry,
            cache: &cache,
            project_root: invocation.anchored.path(),
            admitted: admission.tree,
            continuation,
            executor_instance,
        },
    };
    driver.run(&executor, invocation.max_in_flight)?;
    #[cfg(test)]
    tests::observe_projection(&driver.facts);
    let outcome = driver.outcome();
    let retained_scratch = retained_scratch(invocation.anchored.path(), &driver.attempts);
    let payload = AwakenPayload {
        graph_instance: instance.id().to_string(),
        entries: entries.iter().map(ToString::to_string).collect(),
        sandbox: sandbox_kind.keyword().to_owned(),
        visits: driver.visits_report,
        retained_scratch,
        outcome,
        resume: None,
    };
    let sound = super::report::is_sound(&payload);
    drop(workspace);
    Ok((payload, sound))
}

/// Each loop's budget: its entry's literal `max_visits`, its invocation
/// argument, or one visit.
fn budgets(
    plan: &ConsumerExecutionPlan,
    ritual: &ConsumerRitual,
    values: &InvocationValues,
) -> Vec<u32> {
    plan.loops()
        .iter()
        .map(|item| {
            let entry = &plan.nodes()[item.entry].name;
            let declaration = ritual
                .summons
                .get(entry)
                .and_then(|summon| summon.control.max_visits.as_ref())
                .expect("validation requires max_visits of every loop entry");
            values
                .get(&declaration.argument)
                .and_then(|value| CanonicalJson::parse(value.canonical_bytes()).ok())
                .and_then(|value| value.integral())
                .and_then(|value| u32::try_from(value).ok())
                .expect(
                    "validation constrains every visit budget to an integer argument in 1..=100",
                )
        })
        .collect()
}

/// The plan nodes of the declared entries `selected` leaves out.
fn unselected_entries(
    plan: &ConsumerExecutionPlan,
    ritual: &ConsumerRitual,
    selected: &BTreeSet<Name>,
) -> Vec<usize> {
    ritual
        .entries
        .iter()
        .filter(|entry| !selected.contains(*entry))
        .map(|entry| {
            plan.node_named(entry)
                .expect("validation proves every entry is a declared Summon")
        })
        .collect()
}

/// A group occurrence: the group node, its scope and its anchors.
type Occurrence = (usize, VisitPath, Vec<RecordId>);

/// What a resolved Activation's readers take from its resolution: its
/// record, its outcome set under an outcome contract, and its slot values.
/// One shape for a resolution just recorded and one recovered from history.
#[derive(Debug, Clone)]
struct ResolvedValues {
    id: RecordId,
    /// The resolution these were substituted from, when no attempt made them.
    source: Option<RecordId>,
    outcomes: Option<BTreeSet<Name>>,
    slots: Vec<(Name, ContentDigest)>,
}

impl ResolvedValues {
    fn of(resolution: &giwri_engine::ActivationResolution) -> Self {
        Self {
            id: resolution.id(),
            source: resolution.basis().source(),
            outcomes: resolution.outcomes().cloned(),
            slots: resolution
                .slots()
                .iter()
                .map(|slot| (slot.slot().clone(), slot.value()))
                .collect(),
        }
    }

    const fn id(&self) -> RecordId {
        self.id
    }

    const fn outcomes(&self) -> Option<&BTreeSet<Name>> {
        self.outcomes.as_ref()
    }

    fn value(&self, slot: &Name) -> Option<ContentDigest> {
        self.slots
            .iter()
            .find(|(name, _)| name == slot)
            .map(|(_, value)| *value)
    }
}

/// Each settled Activation's fate record and, when it resolved, its values.
type Fates = HashMap<RecordId, (RecordId, Option<ResolvedValues>)>;

/// The pins one Activation's inputs are delivered from: its node and scope,
/// and every position the scheduler pinned (or the admission recorded).
struct Pinned<'a> {
    node: usize,
    scope: &'a VisitPath,
    inputs: &'a [PinnedInput],
    states: &'a [PinnedInput],
    /// The `MappedOccurrence` a member of an expansion runs.
    occurrence: Option<RecordId>,
}

impl<'a> Pinned<'a> {
    const fn of(admission: &'a PlannedAdmission) -> Self {
        Self {
            node: admission.node,
            scope: &admission.scope,
            inputs: admission.inputs.as_slice(),
            states: admission.states.as_slice(),
            occurrence: admission.occurrence,
        }
    }
}

struct Job<'r> {
    fact: RecordId,
    work: Work<'r>,
}

/// What one admitted Activation does.
enum Work<'r> {
    /// A Waking, attempted (or substituted) by the executor.
    Waking {
        plan: Box<ActivationPlan>,
        runtime: giwri_ritual::EffectiveRuntime<'r>,
    },
    /// An explicit Capture, crossed here by the engine.
    Capture(&'r giwri_grammar::CaptureSummon),
    /// A safe Publish of its pinned source value, crossed here by the engine.
    Publish(&'r giwri_grammar::PublishSummon, ImmutableValue),
}

/// The next attempt of an Activation whose last one failed as its Summon's
/// `retry` names. It holds no worker slot until it is launched, and its
/// failure is already recorded, so a run that ends here loses only the wait.
struct Retry<'r> {
    due: Instant,
    job: Job<'r>,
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
    /// The scope continuation (plan §5.5): the lineage's first, which every
    /// causal key names, retained across resume.
    scope: RecordId,
    facts: AdmissionProjection,
    visits: HashMap<VisitPath, LoopVisitRecord>,
    fates: Fates,
    node_of: HashMap<RecordId, usize>,
    /// Admitted and never attempted.
    queue: VecDeque<Job<'r>>,
    /// Between two attempts, in this run or since one it resumes.
    waiting: Vec<Retry<'r>>,
    /// What the engine said of each open Activation's earlier attempts.
    told: HashMap<RecordId, Told>,
    visits_report: Vec<AwakenVisit>,
    /// Each stopped group occurrence's `GroupStop`.
    stops: HashMap<Occurrence, RecordId>,
    /// The governing `WakingResult` of each attempted Activation.
    attempts: HashMap<RecordId, Governing>,
    /// The invocation values the root pinned, and their record.
    invocation: &'e InvocationValues,
    invocation_record: RecordId,
    /// The admission Capture's observation and tree: `project.capture`.
    capture: (RecordId, ContentDigest),
    /// Each resolved boundary Capture Activation's observation and tree.
    captured: HashMap<RecordId, (RecordId, ContentDigest)>,
    /// Every recorded expansion's membership, and every Gather's delivery.
    populations: mapped::Populations,
    /// Every cancelled Activation whose Waking had begun.
    started: HashSet<RecordId>,
    /// This run's engine-side boundary crossings.
    crossings: super::Crossings<'e>,
}

impl<'r> Driver<'r, '_> {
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
                let mut settled_here = false;
                while in_flight < max_in_flight.max(1)
                    && let Some(job) = self.next_job()
                {
                    // A boundary crossing is engine work with no Waking: it
                    // runs here, and its settlement is decided on before
                    // anything else launches.
                    let (plan, runtime) = match job.work {
                        Work::Waking { plan, runtime } => (plan, runtime),
                        Work::Capture(capture) => {
                            self.cross(job.fact, BoundaryCrossing::Capture, |driver| {
                                driver.capture(job.fact, capture)
                            })?;
                            settled_here = true;
                            continue;
                        }
                        Work::Publish(publish, source) => {
                            self.cross(job.fact, BoundaryCrossing::Publish, |driver| {
                                driver
                                    .crossings
                                    .publish(activation_of(job.fact), publish, &source)
                            })?;
                            settled_here = true;
                            continue;
                        }
                    };
                    #[cfg(test)]
                    if let Some(outcome) =
                        reuse_tests::substituted(&plan, self.content, self.registry)
                    {
                        let outcome = Ok(giwri_engine::StagedOutcome::Settled(outcome));
                        self.complete(job.fact, *plan, runtime, outcome)?;
                        settled_here = true;
                        continue;
                    }
                    let gated = self.claim_launch(job.fact)?;
                    let sender = sender.clone();
                    let (arbiter, content, registry) = (self.arbiter, self.content, self.registry);
                    let owner = self.continuation_record.id();
                    #[cfg(test)]
                    let held = retry_tests::held_report(&plan);
                    #[cfg(test)]
                    let crash = retry_tests::crashes(&plan);
                    scope.spawn(move || {
                        // A fail-fast member answers to its occurrence's
                        // arbitration; every other Activation runs as ever.
                        let execute = || {
                            #[cfg(test)]
                            retry_tests::crash(crash);
                            match gated {
                                None => executor
                                    .execute(&plan, runtime)
                                    .map(giwri_engine::StagedOutcome::Settled),
                                Some(key) => executor.execute_staged(
                                    &plan,
                                    runtime,
                                    &giwri_engine::MemberGate::new(
                                        arbiter, key, job.fact, owner, content, registry,
                                    ),
                                ),
                            }
                        };
                        // The driver waits for this worker's report, so a
                        // panic must be one: the run ends on it, and nothing
                        // the worker held is used again.
                        let outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(execute));
                        #[cfg(test)]
                        retry_tests::hold(held, registry);
                        let _ = sender.send((job.fact, plan, runtime, outcome));
                    });
                    in_flight += 1;
                }
                if settled_here {
                    continue;
                }
                if in_flight == 0 && self.waiting.is_empty() {
                    return Ok(());
                }
                // A free slot waits for a report no longer than the earliest
                // retry; with none free, no retry could start anyway.
                let due = self.waiting.iter().map(|retry| retry.due).min();
                let reported = match due.filter(|_| in_flight < max_in_flight.max(1)) {
                    Some(due) => receiver
                        .recv_timeout(due.saturating_duration_since(Instant::now()))
                        .ok(),
                    None => Some(receiver.recv().expect("a launched worker always reports")),
                };
                if let Some((fact, plan, runtime, outcome)) = reported {
                    in_flight -= 1;
                    let outcome = outcome
                        .map_err(|panic| crashed(&self.location(self.node_of[&fact]), &*panic))?;
                    self.complete(fact, *plan, runtime, outcome)?;
                }
            }
        })
    }

    /// The next job to launch: a retry that is due, or the longest queued.
    fn next_job(&mut self) -> Option<Job<'r>> {
        let now = Instant::now();
        let due = self.waiting.iter().position(|retry| retry.due <= now);
        match due {
            Some(due) => Some(self.waiting.remove(due).job),
            None => self.queue.pop_front(),
        }
    }

    /// The run's outcome: §6's derived frontier of its projection. A run
    /// ends only on a step whose decision over this same projection
    /// succeeded, and the frontier evaluates exactly the claims that step
    /// did, so it cannot fault.
    fn outcome(&self) -> OutcomeReport {
        explain::outcome(
            self.scheduler,
            self.plan,
            &self.facts,
            &HashSet::new(),
            &self.visits,
            explain::Ends {
                fates: &self.fates,
                attempts: &self.attempts,
                populations: &self.populations,
            },
        )
        .expect("the run ended on a step that decided this projection without a fault")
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
            ConsumerDecision::Expand(admission) => return self.expand(admission),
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
                    self.scope,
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
                outcomes,
            } if self.plan.nodes()[*node].kind == PlanNodeKind::Gather => {
                self.gather(*node, scope, anchors, members, outcomes)?
            }
            ConsumerDecision::Cohort {
                node,
                scope,
                anchors,
                members,
                outcomes,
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
                    outcomes.iter().cloned().collect(),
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
                    Some(cohort_result(outcomes.iter().cloned()))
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
            .insert(
                id,
                fact.expect("every decision but a stop and an expansion records its own fact"),
            )
            .at("Ritual")
    }

    fn occurrence_key(
        &self,
        group: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<GroupStopKey, GiwriError> {
        GroupStopKey::new(
            self.scope,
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
        let nodes = self.plan.nodes();
        nodes[fact.node]
            .group_of
            .filter(|group| {
                nodes[*group]
                    .cohort
                    .as_ref()
                    .is_some_and(|cohort| cohort.fail_fast.is_some())
            })
            .map(|group| (group, fact.scope.clone(), fact.anchors.clone()))
    }

    /// The key of the fail-fast occurrence `member` belongs to.
    fn member_key(&self, member: RecordId) -> Result<Option<GroupStopKey>, GiwriError> {
        stop_key_for_occurrence(
            self.fail_fast_occurrence(member),
            |group, scope, anchors| self.occurrence_key(group, &scope, &anchors),
        )
    }

    /// A fail-fast member's launch claim, recorded at its first dispatch,
    /// before it can start; answers the occurrence the member's worker
    /// answers to. A retry goes on under the claim its first attempt made.
    fn claim_launch(&self, member: RecordId) -> Result<Option<GroupStopKey>, GiwriError> {
        let Some(key) = self.member_key(member)? else {
            return Ok(None);
        };
        if self.arbiter.launched(&key, member) {
            return Ok(Some(key));
        }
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
        giwri_engine::TerminalDisposition::new(fate, activation_of(member), Disposition::Cancelled)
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
        if attempted {
            self.started.insert(member);
        }
        let node = self.node_of[&member];
        let told = self.told.remove(&member).unwrap_or_default();
        self.visits_report.push(AwakenVisit {
            summon: self.plan.nodes()[node].name.to_string(),
            member: self.mapped_key(member),
            disposition: disposition_keyword(Disposition::Cancelled).to_owned(),
            attempted,
            diagnostic: told.diagnostic(),
            created: None,
            caches: told.caches,
        });
        self.facts
            .settle(member, SettledResult::failed(Disposition::Cancelled))
            .at("Ritual")
    }

    /// Stop a group occurrence (plan §4.8): under its arbitration, one
    /// transaction admits the `GroupStop`, a stop claim for every launched
    /// member that has not won its settlement, and a cancel claim with its
    /// `cancelled` fate for every member still queued. Only then is each
    /// running member's stop request delivered; its runner reports back and
    /// is closed `cancelled` in [`Self::complete`]. Queued members never
    /// start, and a member waiting for its next attempt has no runner to
    /// report, so it is closed here.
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
        let stopped = self
            .arbiter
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
        for (member, fate) in stopped {
            let waiting = self.waiting.iter().position(|it| it.job.fact == member);
            if let Some(waiting) = waiting {
                self.waiting.remove(waiting);
                self.close_stopped(member, fate, true)?;
            }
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
                // Keyed under the lineage root, not the continuation that
                // happens to mint it: a first visit minted after a resume is
                // the same causal visit it would have been uninterrupted.
                LoopVisitRecord::first(
                    RecordId::generate(RecordKind::LoopVisit),
                    self.instance,
                    self.continuation_record,
                    self.scope,
                    node.name.clone(),
                    (!parent.is_empty()).then(|| self.visits[parent].id()),
                    self.scheduler.budget(loop_index),
                    now,
                )
            } else {
                let mut previous = admission.scope.clone();
                previous.last_mut().expect("a visit path is not empty").1 = ordinal - 1;
                LoopVisitRecord::next(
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

        let pinned = Pinned::of(admission);
        let (set, plan_values) = self.inputs(&pinned, summon, activation, visit.as_ref())?;
        let conditions = match admission.kind {
            AdmissionKind::Again => node.again[admission.alternative].conditions.as_slice(),
            // A member has no alternative: its occurrence admits it.
            AdmissionKind::Member => &[],
            _ => node.first[admission.alternative].conditions.as_slice(),
        };
        let evidence =
            admission_evidence(conditions, &admission.evidence, &self.fates, &self.attempts)
                .at(&location)?;
        let conditions: Option<Vec<AdmittedCondition>> =
            conditions.iter().map(AdmittedCondition::of).collect();
        let conditions = conditions
            .filter(|conditions| conditions.len() == admission.evidence.len())
            .expect("the scheduler admits only on the outcome, disposition and exhaustion atoms it holds evidence for");
        let record_key = AdmissionRecordKey::new(
            self.scope,
            node.name.clone(),
            self.visit_ids(key_scope),
            admission
                .occurrence
                .map_or_else(|| admission.anchors.clone(), |occurrence| vec![occurrence]),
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
        let job = self.job(
            activation_id,
            &pinned,
            &set,
            &plan_values,
            AttemptCoordinates::first(),
        );
        self.queue.push_back(job?);
        Ok(activation_id)
    }

    /// The work one admitted Activation does, from its pins and its input
    /// set: a boundary crossing, or a Waking at `coordinates`.
    fn job(
        &self,
        activation_id: RecordId,
        pinned: &Pinned<'_>,
        set: &giwri_engine::ResolvedInputSet,
        plan_values: &PlanValues,
        coordinates: AttemptCoordinates,
    ) -> Result<Job<'r>, GiwriError> {
        let node = &self.plan.nodes()[pinned.node];
        let location = self.location(pinned.node);
        let summon = &self.ritual.summons[&node.name];
        let activation = activation_of(activation_id);
        // A boundary Summon crosses in the engine, with no Runtime, view or
        // Waking (`docs/boundary-summon-semantics.md` §§4–5). A Publish's
        // source is the value its last position pinned.
        match &summon.boundary {
            Some(BoundarySummon::Capture(capture)) => {
                return Ok(Job {
                    fact: activation_id,
                    work: Work::Capture(capture),
                });
            }
            Some(BoundarySummon::Publish(publish)) => {
                // Validation lets a Publish read only another Summon's slot,
                // so its last position pins that Summon's fact.
                let source = pinned
                    .inputs
                    .last()
                    .and_then(PinnedInput::fact)
                    .expect("a Publish pins its source fact as its last position");
                let source = self.pinned_slot(&location, source, &publish.from)?;
                return Ok(Job {
                    fact: activation_id,
                    work: Work::Publish(publish, source.value()),
                });
            }
            None => {}
        }

        let runtime = giwri_ritual::effective_runtime(self.ritual, &node.name)
            .expect("consumer validation resolves every Summon's Runtime");
        let view = view_spec(summon, set, plan_values.typed.view_scopes());
        let mut plan = ActivationPlan::of_summon(
            activation,
            self.continuation,
            node.name.clone(),
            summon,
            runtime.definition(),
            self.ritual.diagnostic_capture,
            set.id(),
            view,
        )
        .with_environment_additions(plan_values.typed.environment())
        .at(coordinates)
        .authorizing(AttemptAuthority::under(summon.retry.as_ref(), coordinates));
        if let Some(stdin) = set.stdin() {
            plan = plan.reading(stdin.value().content());
        }
        if let Some(outcomes) = &summon.control.outcomes {
            plan = plan.classified_by(OutcomeContract::new(&summon.slots, outcomes.clone()));
        }
        Ok(Job {
            fact: activation_id,
            work: Work::Waking {
                plan: Box::new(plan),
                runtime,
            },
        })
    }

    /// Queue an admitted Activation the recorded facts leave unsettled, as
    /// its admission pinned it: its typed deliveries are prepared afresh
    /// from those pins (a pure function of the facts they name), and it runs
    /// against the input set its admission recorded. One that was attempted
    /// is between attempts and due at once, and a fail-fast member among them
    /// is open to a stop, under the launch claim it already has.
    fn requeue(
        &mut self,
        item: &Unsettled,
        coordinates: AttemptCoordinates,
    ) -> Result<(), GiwriError> {
        let pinned = Pinned {
            node: item.node,
            scope: &item.scope,
            inputs: &item.inputs,
            states: &item.states,
            occurrence: item.occurrence,
        };
        let summon = &self.ritual.summons[&self.plan.nodes()[item.node].name];
        let (_, plan_values) =
            self.inputs(&pinned, summon, activation_of(item.activation), None)?;
        let job = self.job(
            item.activation,
            &pinned,
            &item.set,
            &plan_values,
            coordinates,
        );
        let job = job?;
        if coordinates.previous().is_none() {
            self.queue.push_back(job);
            return Ok(());
        }
        if let Some(key) = self.member_key(item.activation)? {
            self.arbiter.dispatched(&key, item.activation);
        }
        self.waiting.push(Retry {
            due: Instant::now(),
            job,
        });
        Ok(())
    }

    /// Build the input set one admission pinned: whole slot and Capture
    /// values as ordinary inputs, every other value as its own typed
    /// delivery, stdin, and the positional admission member (the inputs in
    /// authored order, then stdin).
    fn inputs(
        &self,
        admission: &Pinned<'_>,
        summon: &ConsumerSummon,
        activation: ActivationId,
        minted: Option<&LoopVisitRecord>,
    ) -> Result<(giwri_engine::ResolvedInputSet, PlanValues), GiwriError> {
        let location = self.location(admission.node);
        // A boundary Summon has no Runtime, and no typed input to need one.
        let environment =
            giwri_ritual::effective_runtime(self.ritual, &self.plan.nodes()[admission.node].name)
                .map(|runtime| runtime.definition().env.clone());
        let positions = summon
            .control
            .inputs
            .iter()
            .map(|input| (Cow::Borrowed(&input.source), Some(&input.delivery)))
            .chain(summon.control.stdin.iter().map(|stdin| {
                (
                    Cow::Owned(ConsumerInputSource::Semantic(stdin.source.clone())),
                    None,
                )
            }));
        let mut bound = Vec::new();
        let mut stdin = None;
        let mut pins = Vec::with_capacity(admission.inputs.len());
        let mut typed = Vec::new();
        let mut targets = Vec::new();
        for ((source, delivery), pinned) in positions.zip(admission.inputs) {
            pins.push(self.pin(pinned, admission, minted));
            let Some(value) =
                self.supplied(&location, &source, pinned, delivery, admission, minted)?
            else {
                continue;
            };
            match (value, delivery) {
                (Supplied::Value(supply), None) => {
                    stdin = Some(
                        giwri_engine::ResolvedStdin::new(supply.slot().clone(), &supply)
                            .expect("the declaration and its supply name one slot"),
                    );
                }
                (Supplied::Value(supply), Some(delivery)) => {
                    let (target, access) = delivery.materialized().expect(
                        "validation delivers only a constrained JSON scalar by environment, which is typed",
                    );
                    targets.push(target.clone());
                    bound.push(
                        BoundInput::new(
                            giwri_ritual::EdgeBinding {
                                slot: supply.slot().clone(),
                                source: supply.source(),
                                target: target.clone(),
                                access,
                            },
                            supply,
                        )
                        .expect("the binding and its supply name one source and slot"),
                    );
                }
                (Supplied::Typed(value), delivery) => typed.push((
                    TypedInput {
                        source: InputValueSource::Semantic(value.source().clone()),
                        delivery: delivery
                            .expect("validation lets stdin read only a file, an ordinary input")
                            .clone(),
                    },
                    value,
                )),
            }
        }
        // Positions past the authored inputs and stdin: a Publish's source.
        let authored = pins.len();
        pins.extend(
            admission.inputs[authored..]
                .iter()
                .map(|pinned| self.pin(pinned, admission, minted)),
        );
        // Each typed value is prepared on its own: one source may supply two
        // values here (the visit ordinals of two loops, two fields of one
        // slot), and validation has already refused colliding destinations.
        let mut prepared = giwri_engine::PreparedTypedInputs::default();
        for (declaration, value) in typed {
            prepared.absorb(
                giwri_engine::prepare_typed_inputs(
                    self.content,
                    std::slice::from_ref(&declaration),
                    &[value],
                    environment
                        .as_ref()
                        .expect("a Summon with a typed input runs a process, whose Runtime validation resolves"),
                    &[],
                    &targets,
                )
                .at(&location)?,
            );
        }
        // Validation refuses overlapping input targets, so the resolver's
        // refusal of them is a fault of this caller, reported as one.
        let set = resolve_inputs(activation, &bound, stdin).at(&location)?;
        pins.extend(
            admission
                .states
                .iter()
                .map(|state| self.pin(state, admission, minted)),
        );
        let set = set
            .with_typed_deliveries(prepared.provenance().to_vec())
            .in_continuation(self.continuation)
            .with_admission(pins)
            .at(&location)?;
        Ok((set, PlanValues { typed: prepared }))
    }

    /// The durable pin of one position.
    fn pin(
        &self,
        pinned: &PinnedInput,
        admission: &Pinned<'_>,
        minted: Option<&LoopVisitRecord>,
    ) -> AdmittedInput {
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
            } => AdmittedInput::Value {
                fact: *fact,
                resolution: *resolution,
                guard: proof.as_ref().map(guard),
            },
            PinnedInput::Absent { guard: proof } => AdmittedInput::Absent {
                guard: proof.as_ref().map(guard),
            },
            PinnedInput::Given => AdmittedInput::Given,
            PinnedInput::VisitNumber { number, visit } => AdmittedInput::VisitNumber {
                number: *number,
                visit: self.visit_record(visit, admission, minted),
            },
            PinnedInput::VisitLimit(limit) => AdmittedInput::VisitLimit(*limit),
        }
    }

    /// The `LoopVisit` a visit path names: the one this admission mints, or
    /// one already recorded.
    fn visit_record(
        &self,
        visit: &[(usize, u32)],
        admission: &Pinned<'_>,
        minted: Option<&LoopVisitRecord>,
    ) -> RecordId {
        minted
            .filter(|_| visit == admission.scope.as_slice())
            .map_or_else(|| self.visits[visit].id(), LoopVisitRecord::id)
    }

    /// The value one pinned position delivers, or `None` when it is absent.
    fn supplied(
        &self,
        location: &str,
        source: &ConsumerInputSource,
        pinned: &PinnedInput,
        delivery: Option<&InputDelivery>,
        admission: &Pinned<'_>,
        minted: Option<&LoopVisitRecord>,
    ) -> Result<Option<Supplied>, GiwriError> {
        let path = match (source, pinned) {
            (ConsumerInputSource::Semantic(path), _) => path,
            (ConsumerInputSource::Evidence(reference), PinnedInput::Fact { fact, .. }) => {
                return Ok(Some(self.evidence_value(location, *fact, reference)?));
            }
            (ConsumerInputSource::Evidence(_), _) => return Ok(None),
        };
        if let AdmissionValueSource::State { entry, slot } = &path.source {
            // A state read delivers the source fact its entry selected
            // (plan §4.5: provenance names it, never the entry), so it is
            // read exactly as that source would be.
            let declared = &self.ritual.summons[entry].control.state[slot];
            let side = match pinned {
                PinnedInput::Fact { fact, .. } => {
                    let producer = &self.plan.nodes()[self
                        .facts
                        .fact(*fact)
                        .expect("a pinned fact is projected")
                        .node]
                        .name;
                    [&declared.initial, &declared.previous]
                        .into_iter()
                        .find(|side| matches!(&side.source, AdmissionValueSource::Slot(reference) if &reference.producer == producer))
                        .expect("a selected state fact is its initial or previous producer's")
                }
                _ => &declared.initial,
            };
            let substitute = ConsumerInputSource::Semantic(giwri_grammar::AdmissionValuePath {
                source: side.source.clone(),
                fields: side.fields.iter().chain(&path.fields).cloned().collect(),
            });
            return self.supplied(location, &substitute, pinned, delivery, admission, minted);
        }
        let whole = path.fields.is_empty()
            && matches!(delivery, None | Some(InputDelivery::Materialized { .. }));
        let supplied = match (pinned, &path.source) {
            (PinnedInput::Absent { .. }, _) => return Ok(None),
            (PinnedInput::Fact { fact, .. }, AdmissionValueSource::Slot(reference)) => {
                self.slot_value(location, *fact, reference, &path.fields, whole)?
            }
            // A fact pinned for any other source is a disposition read.
            (PinnedInput::Fact { fact, .. }, _) => {
                Supplied::Typed(self.disposition_value(*fact, &path.fields))
            }
            (PinnedInput::Given, AdmissionValueSource::Invocation(argument)) => {
                Supplied::Typed(self.invocation_value(argument, &path.fields))
            }
            (PinnedInput::Given, AdmissionValueSource::ExpansionItem) => Supplied::Typed(
                self.item_value(
                    admission
                        .occurrence
                        .expect("validation lets only a template read the expansion item"),
                ),
            ),
            // The other given value is the project Capture.
            (PinnedInput::Given, _) => Supplied::Value(self.admission_capture()),
            (PinnedInput::VisitNumber { number, visit }, _) => Supplied::Typed(Self::visit_value(
                VisitValue::Number,
                *number,
                self.visit_record(visit, admission, minted),
            )),
            (PinnedInput::VisitLimit(limit), _) => {
                let record = minted.map_or_else(
                    || {
                        *self
                            .visit_ids(admission.scope)
                            .last()
                            .expect("a visit limit is read inside its loop")
                    },
                    LoopVisitRecord::id,
                );
                Supplied::Typed(Self::visit_value(VisitValue::MaxVisits, *limit, record))
            }
        };
        Ok(Some(supplied))
    }

    /// `evidence-from`: the candidate the failed attempt retained for the
    /// slot, authoritative by its `WakingResult` (plan §4.1).
    fn evidence_value(
        &self,
        location: &str,
        fact: RecordId,
        reference: &giwri_grammar::SlotRef,
    ) -> Result<Supplied, GiwriError> {
        let governing = &self.attempts[&fact];
        let (kind, digest) = governing
            .candidate(&reference.slot)
            .expect("the scheduler pins evidence only of a retained candidate");
        let value = match kind {
            SlotKind::Tree => ImmutableValue::tree(digest).at(location)?,
            SlotKind::File => ImmutableValue::file(digest).at(location)?,
            // Validation refuses collection evidence before the run.
            _ => json_file_projection(self.content, digest).at(location)?,
        };
        Ok(Supplied::Value(
            PredecessorValue::new(
                giwri_ritual::ValueSource::Evidence,
                governing.conditions.id(),
                reference.slot.clone(),
                value,
            )
            .expect("retained evidence is authoritative by its WakingResult"),
        ))
    }

    fn visit_value(
        value: VisitValue,
        number: u32,
        record: RecordId,
    ) -> giwri_engine::VerifiedTypedValue {
        // A visit number and a loop's budget both lie in 1..=MAX_LOOP_VISITS.
        giwri_engine::VerifiedTypedValue::json(
            SemanticValueSource::Visit(value),
            record,
            CanonicalJson::saturating_integer(i128::from(number)),
            giwri_grammar::JsonShape::Integer {
                min: 1,
                max: i64::from(giwri_engine::MAX_LOOP_VISITS),
            },
        )
        .expect("a visit value satisfies the visit shape")
    }

    /// `project.capture`: the admission Capture's tree.
    fn admission_capture(&self) -> PredecessorValue {
        PredecessorValue::new(
            giwri_ritual::ValueSource::Capture,
            self.capture.0,
            Name::new("capture").expect("a reserved slot name is a name"),
            ImmutableValue::tree(self.capture.1)
                .expect("an admission Capture always preserves a tree"),
        )
        .expect("a Capture value is authoritative by its Capture record")
    }

    /// One resolved slot delivered whole, as a tree, a file, or a JSON file:
    /// a boundary Capture's tree by its observation, any other slot by its
    /// resolution.
    fn pinned_slot(
        &self,
        location: &str,
        fact: RecordId,
        reference: &giwri_grammar::SlotRef,
    ) -> Result<PredecessorValue, GiwriError> {
        if let Some((observation, tree)) = self.captured.get(&fact) {
            return Ok(PredecessorValue::new(
                giwri_ritual::ValueSource::Capture,
                *observation,
                reference.slot.clone(),
                ImmutableValue::tree(*tree).expect("a boundary Capture preserves a tree"),
            )
            .expect("a boundary Capture value is authoritative by its observation"));
        }
        let resolution = self.fates[&fact]
            .1
            .as_ref()
            .expect("the scheduler pins a slot only of a resolution");
        let digest = resolution
            .value(&reference.slot)
            .expect("the scheduler pins a slot only of a resolution that has it");
        // Classification preserves each slot in its declared kind's domain.
        let value = match self.ritual.summons[&reference.producer].slots[&reference.slot].kind {
            SlotKind::Tree => ImmutableValue::tree(digest).expect("a tree slot records a tree"),
            SlotKind::File => {
                ImmutableValue::file(digest).expect("a file slot records file content")
            }
            _ => json_file_projection(self.content, digest).at(location)?,
        };
        Ok(PredecessorValue::new(
            giwri_ritual::ValueSource::Resolution,
            resolution.id(),
            reference.slot.clone(),
            value,
        )
        .expect("a resolution supplies a Resolution-class value"))
    }

    /// One resolved slot: an ordinary input when it is delivered whole as a
    /// tree, file or JSON file, otherwise a typed value of the resolution.
    fn slot_value(
        &self,
        location: &str,
        fact: RecordId,
        reference: &giwri_grammar::SlotRef,
        fields: &[Name],
        whole: bool,
    ) -> Result<Supplied, GiwriError> {
        if let Some(population) = self.gathered_slot(fact, &reference.slot) {
            return Ok(Supplied::Value(population));
        }
        let declared = &self.ritual.summons[&reference.producer].slots[&reference.slot];
        if matches!(
            (declared.kind, whole),
            (SlotKind::Tree | SlotKind::File, _) | (SlotKind::Json, true)
        ) {
            return Ok(Supplied::Value(
                self.pinned_slot(location, fact, reference)?,
            ));
        }
        let resolution = self.fates[&fact]
            .1
            .as_ref()
            .expect("the scheduler pins a slot only of a resolution");
        let digest = resolution
            .value(&reference.slot)
            .expect("the scheduler pins a slot only of a resolution that has it");
        let source = SemanticValueSource::Resolution(reference.clone());
        Ok(if declared.kind == SlotKind::Json {
            // Validation projects a field, or delivers by environment,
            // only from a JSON slot whose shape declares it.
            let shape = declared
                .shape
                .as_ref()
                .and_then(|shape| shape.field(fields))
                .expect("a projected or environment-delivered JSON slot has a shape");
            Supplied::Typed(
                giwri_engine::VerifiedTypedValue::json(
                    source,
                    resolution.id(),
                    project(&self.json(location, digest)?, fields),
                    shape.clone(),
                )
                .expect("classification verified the slot against its declared shape"),
            )
        } else {
            Supplied::Typed(
                giwri_engine::VerifiedTypedValue::collection(
                    source,
                    resolution.id(),
                    self.json(location, digest)?,
                )
                .expect("classification verified the collection slot is an array"),
            )
        })
    }

    fn json(&self, location: &str, digest: ContentDigest) -> Result<CanonicalJson, GiwriError> {
        let bytes = self.content.load(&digest).at(location)?;
        CanonicalJson::parse(&bytes).at(location)
    }

    /// One invocation argument, or a field of it, as its declared shape.
    ///
    /// Infallible: the invocation was validated against the same shape when
    /// it was admitted, and its record is the value's authority.
    fn invocation_value(
        &self,
        argument: &Name,
        fields: &[Name],
    ) -> giwri_engine::VerifiedTypedValue {
        let effective = self
            .invocation
            .get(argument)
            .expect("validation proves an invocation source names a declared argument");
        let value = CanonicalJson::parse(effective.canonical_bytes())
            .expect("InvocationValues retains canonical JSON bytes");
        let value = project(&value, fields);
        let source = SemanticValueSource::Invocation(argument.clone());
        match self.ritual.arguments[argument]
            .shape
            .as_ref()
            .and_then(|shape| shape.field(fields))
        {
            Some(shape) => giwri_engine::VerifiedTypedValue::json(
                source,
                self.invocation_record,
                value,
                shape.clone(),
            ),
            None => {
                giwri_engine::VerifiedTypedValue::opaque_json(source, self.invocation_record, value)
            }
        }
        .expect("an admitted invocation value satisfies its declared shape")
    }

    /// `<producer>.disposition` (decision log, 2026-11-26): a Summon's
    /// `{ detail, disposition, outcomes, schema }`, with `detail` null when it
    /// has none and `outcomes` null unless it resolved; a cohort's
    /// `{ n, outcomes, schema }`; and an expansion site's
    /// `{ detail, disposition, n, schema }`, with `n` null when it failed. It is authoritative by the record that
    /// settled the fact.
    fn disposition_value(
        &self,
        fact: RecordId,
        fields: &[Name],
    ) -> giwri_engine::VerifiedTypedValue {
        let member = |name: &str, value| (name.to_owned(), value);
        let schema = member("schema", CanonicalJson::integer(1));
        let labels = |labels: &std::collections::BTreeSet<Name>| {
            CanonicalJson::array(
                labels
                    .iter()
                    .map(|label| CanonicalJson::string(label.as_str())),
            )
        };
        let recorded = self
            .facts
            .fact(fact)
            .expect("a pinned fact is in the projection");
        let producer = &self.plan.nodes()[recorded.node].name;
        let result = recorded
            .result
            .as_ref()
            .expect("a disposition read pins a settled fact");
        let count = |members: &[RecordId]| {
            CanonicalJson::saturating_integer(
                i128::try_from(members.len()).expect("a cohort size fits"),
            )
        };
        let detail_of = |detail: Option<&giwri_engine::DispositionDetail>| {
            detail.map_or_else(
                CanonicalJson::null,
                giwri_engine::DispositionDetail::to_canonical_value,
            )
        };
        let disposition = member(
            "disposition",
            CanonicalJson::string(result.disposition.key()),
        );
        let (value, provenance) = if recorded.family == FactFamily::Expansion {
            let failure = self.populations.failure(fact);
            let n = match failure {
                Some(_) => CanonicalJson::null(),
                None => count(&recorded.occurrences),
            };
            (
                CanonicalJson::object_of_distinct_members(vec![
                    member("detail", detail_of(failure)),
                    disposition,
                    member("n", n),
                    schema,
                ]),
                fact,
            )
        } else if matches!(recorded.family, FactFamily::Group | FactFamily::Gather) {
            (
                CanonicalJson::object_of_distinct_members(vec![
                    member("n", count(&recorded.reads)),
                    member(
                        "outcomes",
                        labels(result.labels.as_ref().expect("a cohort result has a set")),
                    ),
                    schema,
                ]),
                fact,
            )
        } else {
            let (fate, resolution) = &self.fates[&fact];
            // A resolved boundary Capture has no resolution and no labels.
            let outcomes = if result.disposition == Disposition::Resolved {
                labels(
                    &resolution
                        .as_ref()
                        .and_then(|resolution| resolution.outcomes().cloned())
                        .unwrap_or_default(),
                )
            } else {
                CanonicalJson::null()
            };
            let detail = detail_of(
                self.attempts
                    .get(&fact)
                    .and_then(|governing| governing.conditions.classification().detail()),
            );
            (
                CanonicalJson::object_of_distinct_members(vec![
                    member("detail", detail),
                    disposition,
                    member("outcomes", outcomes),
                    schema,
                ]),
                *fate,
            )
        };
        giwri_engine::VerifiedTypedValue::opaque_json(
            SemanticValueSource::Resolution(giwri_grammar::SlotRef {
                producer: producer.clone(),
                slot: Name::new("disposition").expect("a reserved slot name is a name"),
            }),
            provenance,
            project(&value, fields),
        )
        .expect("a disposition is authoritative by the record that settled it")
    }

    /// Queue the attempt that follows `failed`, whose result left its
    /// Activation open: the same plan, so the same inputs and envelope, one
    /// ordinal on and after the policy's delay.
    fn retry(
        &mut self,
        fact: RecordId,
        plan: ActivationPlan,
        runtime: giwri_ritual::EffectiveRuntime<'r>,
        failed: &giwri_engine::Waking,
    ) {
        let policy = self.ritual.summons[failed.summon()]
            .retry
            .as_ref()
            .expect("only a retry policy leaves an Activation open");
        let next = failed
            .coordinates()
            .next(failed.waking())
            .expect("a retry policy leaves an Activation open for ten attempts at most");
        let plan = plan
            .at(next)
            .authorizing(AttemptAuthority::under(Some(policy), next));
        // No run outlives the cap, and an `Instant` past it may not exist.
        let delay = policy
            .delay()
            .map_or(Duration::ZERO, giwri_grammar::AuthoredDuration::to_duration)
            .min(Duration::from_secs(u64::from(u32::MAX)));
        self.waiting.push(Retry {
            due: Instant::now() + delay,
            job: Job {
                fact,
                work: Work::Waking {
                    plan: Box::new(plan),
                    runtime,
                },
            },
        });
    }

    fn complete(
        &mut self,
        fact: RecordId,
        plan: ActivationPlan,
        runtime: giwri_ritual::EffectiveRuntime<'r>,
        outcome: Result<giwri_engine::StagedOutcome, giwri_engine::ExecutionFailure>,
    ) -> Result<(), GiwriError> {
        let node = self.node_of[&fact];
        let location = self.location(node);
        // A member whose stop claim won is `cancelled` however its attempt
        // ended — even one the engine could not finish observing.
        let stopped = self
            .member_key(fact)?
            .and_then(|key| self.arbiter.stopped_fate(&key, fact));
        let outcome = match member_end(outcome, stopped).at(&location)? {
            MemberEnd::Stopped { fate, attempted } => {
                let attempted = attempted || plan.coordinates().ordinal() > 0;
                return self.close_stopped(fact, fate, attempted);
            }
            MemberEnd::Settled(outcome) => *outcome,
        };
        if let ActivationOutcome::Attempted(attempt) = &outcome
            && attempt.left_activation_unresolved()
        {
            let tried = plan.coordinates().ordinal() + 1;
            let label = format!("try {tried}: ");
            self.told.entry(fact).or_default().of(&label, &outcome);
            self.retry(fact, plan, runtime, attempt.waking());
            return Ok(());
        }
        // Any other attempt settles its Activation with a resolution or a
        // terminal fate, and governs it; an exact substitution resolves it
        // with no attempt, and so with no governing `WakingResult` for a test
        // or evidence to read.
        let mut told = self.told.remove(&fact).unwrap_or_default();
        told.of("", &outcome);
        let (fate, resolution, disposition, governing) = match outcome {
            ActivationOutcome::Substituted { resolution, .. } => (
                resolution.id(),
                Some(resolution),
                Disposition::Resolved,
                None,
            ),
            ActivationOutcome::Attempted(attempt) => {
                let fate = attempt
                    .fate()
                    .expect("an attempt that left its Activation open is retried above");
                (
                    fate.id(),
                    fate.resolution().cloned(),
                    attempt.disposition(),
                    Some(
                        Governing::decode(&attempt.result().to_canonical_bytes())
                            .expect("a WakingResult's own canonical bytes decode"),
                    ),
                )
            }
        };
        let resolution = resolution.as_ref().map(ResolvedValues::of);
        let result = settled_result(
            self.content,
            self.ritual,
            &self.plan.nodes()[node],
            disposition,
            resolution
                .as_ref()
                .map(|resolution| (resolution.outcomes(), resolution.slots.as_slice())),
            governing.as_ref(),
        )
        .at(&location)?;
        self.fates.insert(fact, (fate, resolution));
        self.visits_report.push(AwakenVisit {
            summon: self.plan.nodes()[node].name.to_string(),
            member: self.mapped_key(fact),
            disposition: disposition_keyword(disposition).to_owned(),
            attempted: governing.is_some(),
            diagnostic: told.diagnostic(),
            created: None,
            caches: told.caches,
        });
        if let Some(governing) = governing {
            self.attempts.insert(fact, governing);
        }
        self.facts.settle(fact, result).at(&location)
    }

    /// Perform one boundary Activation's crossing, record its terminal facts,
    /// and settle it: a resolved Capture by its observation, which supplies
    /// its one tree slot, every other crossing by its `TerminalDisposition`.
    fn cross(
        &mut self,
        fact: RecordId,
        crossing: BoundaryCrossing,
        perform: impl FnOnce(&mut Self) -> super::Crossed,
    ) -> Result<(), GiwriError> {
        let node = self.node_of[&fact];
        let location = self.location(node);
        let crossed = perform(self);
        let diagnostic = crossed.diagnostic().map(str::to_owned);
        let (disposition, progress) = (crossed.disposition, crossed.progress);
        let terminal = self
            .crossings
            .record(&location, activation_of(fact), crossing, crossed)?;
        let name = &self.plan.nodes()[node].name;
        let slots: Vec<(Name, ContentDigest)> = self
            .captured
            .get(&fact)
            .map(|(_, tree)| {
                self.ritual.summons[name]
                    .slots
                    .keys()
                    .map(|slot| (slot.clone(), *tree))
                    .collect()
            })
            .unwrap_or_default();
        let fate = terminal.map_or_else(|| self.captured[&fact].0, |terminal| terminal.id());
        self.fates.insert(fact, (fate, None));
        let result = settled_result(
            self.content,
            self.ritual,
            &self.plan.nodes()[node],
            disposition,
            (disposition == Disposition::Resolved).then_some((None, slots.as_slice())),
            None,
        )
        .at(&location)?;
        self.visits_report.push(AwakenVisit {
            summon: name.to_string(),
            member: None,
            disposition: disposition_keyword(disposition).to_owned(),
            attempted: false,
            diagnostic,
            created: Some(progress.created),
            caches: Vec::new(),
        });
        self.facts.settle(fact, result).at(&location)
    }

    /// One explicit Capture, into its one declared slot.
    fn capture(
        &mut self,
        fact: RecordId,
        capture: &giwri_grammar::CaptureSummon,
    ) -> super::Crossed {
        let declared = self.ritual.summons[&self.plan.nodes()[self.node_of[&fact]].name]
            .slots
            .values()
            .next()
            .map(|slot| slot.kind)
            .expect("a Capture Summon declares exactly one slot");
        let (crossed, record) = self
            .crossings
            .capture(activation_of(fact), capture, declared);
        if let Some(record) = record {
            self.captured.insert(fact, (record.id(), record.tree()));
        }
        crossed
    }
}

/// What the engine said of one Activation's attempts, for its report: why it
/// ended one itself, and each cache binding that published nothing.
#[derive(Default)]
struct Told {
    ends: Vec<String>,
    caches: Vec<String>,
}

impl Told {
    /// Adds what `outcome` says, each line after `label`.
    fn of(&mut self, label: &str, outcome: &ActivationOutcome) {
        let labelled = |line: String| format!("{label}{line}");
        self.ends.extend(outcome.engine_diagnostic().map(labelled));
        if let ActivationOutcome::Attempted(attempt) = outcome {
            // As the attempt's `WakingResult` records them, so `report` says
            // the same of them later.
            let unpublished = attempt
                .cache_reports()
                .iter()
                .filter_map(giwri_engine::CacheReport::unpublished);
            self.caches
                .extend(unpublished.map(|cache| labelled(cache.to_string())));
        }
    }

    fn diagnostic(&self) -> Option<String> {
        (!self.ends.is_empty()).then(|| self.ends.join("; "))
    }
}

struct PlanValues {
    typed: giwri_engine::PreparedTypedInputs,
}

/// What one settled Activation's governing `WakingResult` states, read from
/// its recorded body the same way live and on recovery.
struct Governing {
    conditions: giwri_engine::WakingResultConditionFacts,
    evidence: giwri_engine::WakingResultEvidence,
}

/// Every scratch directory a lineage's attempts kept for debugging. Only an
/// attempt the scratch watchdog stopped keeps one, and no `retry` policy
/// follows such an end, so it is always the governing attempt.
fn retained_scratch(project_root: &Path, attempts: &HashMap<RecordId, Governing>) -> Vec<String> {
    attempts
        .values()
        .filter_map(|attempt| {
            retained_scratch_path(
                project_root,
                attempt.evidence.cleanup(),
                attempt.evidence.waking(),
            )
        })
        .collect()
}

fn retained_scratch_path(
    project_root: &Path,
    cleanup: &CleanupOutcome,
    waking: WakingId,
) -> Option<String> {
    (*cleanup == CleanupOutcome::Retained).then(|| {
        project_root
            .join(".giwri/scratch")
            .join(waking.to_string())
            .display()
            .to_string()
    })
}

impl Governing {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self {
            conditions: giwri_engine::WakingResultConditionFacts::decode(bytes).text()?,
            evidence: giwri_engine::WakingResultEvidence::decode(bytes).text()?,
        })
    }

    /// The candidate the attempt retained for `slot`.
    fn candidate(&self, slot: &Name) -> Option<(SlotKind, ContentDigest)> {
        self.evidence
            .candidates()
            .iter()
            .find_map(|candidate| match candidate {
                giwri_engine::RecordedSlot::Satisfied {
                    slot: retained,
                    kind,
                    value,
                } if retained == slot => Some((*kind, *value)),
                _ => None,
            })
    }
}

/// A resolution's recorded outcome set (when under an outcome contract)
/// and its slot values.
type Resolved<'r> = (
    Option<&'r std::collections::BTreeSet<Name>>,
    &'r [(Name, ContentDigest)],
);

/// What a settled Activation offers the scheduler (plan §3): its
/// disposition, its outcome set when it resolved under an outcome
/// contract, its resolved slots, the value, detail and attempt tests of its
/// node it satisfies, and the slots whose candidates a failure retained.
/// One function, so a recovered projection is the live one.
fn settled_result(
    content: &ContentStore<LocalObjectStore>,
    ritual: &ConsumerRitual,
    node: &giwri_ritual::PlanNode,
    disposition: Disposition,
    resolution: Option<Resolved<'_>>,
    governing: Option<&Governing>,
) -> Result<SettledResult, String> {
    let summon = &ritual.summons[&node.name];
    let mut result = SettledResult::failed(disposition);
    let mut outputs = std::collections::BTreeMap::new();
    if let Some((outcomes, slots)) = resolution {
        result.labels = summon
            .control
            .outcomes
            .is_some()
            .then(|| outcomes.cloned().unwrap_or_default());
        result.slots = slots.iter().map(|(slot, _)| slot.clone()).collect();
        for (slot, digest) in slots {
            if !node.tests.is_empty() && summon.slots[slot].kind == SlotKind::Json {
                let bytes = content.load(digest).text()?;
                outputs.insert(slot.clone(), CanonicalJson::parse(&bytes).text()?);
            }
        }
    }
    let output = resolution.is_some().then_some(&outputs);
    let conditions = governing.map(|governing| &governing.conditions);
    result.tests = (0..node.tests.len())
        .filter(|test| {
            giwri_engine::observed_condition_holds(
                &node.tests[*test],
                disposition,
                output,
                conditions.and_then(|conditions| conditions.classification().detail()),
                conditions.map(giwri_engine::WakingResultConditionFacts::attempt),
            )
        })
        .collect();
    if matches!(
        disposition,
        Disposition::ExecutionFailed | Disposition::ContractFailed
    ) {
        result.evidence = governing
            .map(|governing| {
                governing
                    .evidence
                    .candidates()
                    .iter()
                    .filter_map(|candidate| match candidate {
                        giwri_engine::RecordedSlot::Satisfied { slot, .. } => Some(slot.clone()),
                        giwri_engine::RecordedSlot::Unsatisfied { .. } => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    Ok(result)
}

/// How one present input reaches the Waking.
enum Supplied {
    /// A whole tree, file or JSON file, or the project Capture: an ordinary
    /// input (or stdin) of the set, materialized at its target.
    Value(PredecessorValue),
    /// Anything else: a typed delivery, by view or environment.
    Typed(giwri_engine::VerifiedTypedValue),
}

/// The value at `fields` of a value its declared shape (or the engine's own
/// disposition layout) proves has every one of them.
fn project(value: &CanonicalJson, fields: &[Name]) -> CanonicalJson {
    fields.iter().fold(value.clone(), |value, field| {
        value
            .members()
            .and_then(|members| {
                members
                    .iter()
                    .find(|(name, _)| name == field.as_str())
                    .map(|(_, value)| value.clone())
            })
            .expect("validation projects only fields the value's contract requires")
    })
}

/// The Activation identity of an `Activation` record.
fn activation_of(fact: RecordId) -> ActivationId {
    ActivationId::from_uuid(fact.as_uuid()).expect("an Activation id is an ActivationId")
}

/// The view one Waking runs in: each ordinary input materialized read-only
/// at its target, the typed deliveries' scopes, and a fresh scope per
/// declared binding.
fn view_spec(
    summon: &ConsumerSummon,
    resolved: &giwri_engine::ResolvedInputSet,
    typed_scopes: &[giwri_engine::BoundScope],
) -> giwri_engine::ViewSpec {
    let mut scopes = Vec::new();
    for input in resolved.inputs() {
        // Every resolved value is a tree or a file: typed JSON is projected
        // to canonical file bytes before it reaches an input set.
        let source = if matches!(input.value().kind(), giwri_domain::TreeEntryKind::Directory) {
            giwri_engine::MaterializationSource::Tree(input.value().content())
        } else {
            giwri_engine::MaterializationSource::File {
                content: input.value().content(),
                executable: false,
            }
        };
        scopes.push(giwri_engine::BoundScope::inheriting(
            giwri_grammar::BindingKind::Read,
            input.target().clone(),
            source,
        ));
    }
    scopes.extend_from_slice(typed_scopes);
    let mut caches = Vec::new();
    for binding in &summon.bindings {
        // A cache binding is mounted over the view rather than assembled
        // into it; the parser gives every one its name.
        match &binding.cache {
            Some(cache) => caches.push(giwri_engine::CacheBinding::new(
                cache.clone(),
                binding.path.clone(),
            )),
            None => scopes.push(giwri_engine::BoundScope::fresh(
                binding.kind,
                binding.path.clone(),
            )),
        }
    }
    giwri_engine::ViewSpec::new(scopes).with_caches(caches)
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
            giwri_engine::LoopVisitParent::Root => break,
        }
    }
    path.reverse();
    Ok(path)
}

/// A recovered consumer-declared branch, as a resumed driver starts from it.
struct Recovered {
    facts: AdmissionProjection,
    fates: Fates,
    attempts: HashMap<RecordId, Governing>,
    captured: HashMap<RecordId, (RecordId, ContentDigest)>,
    visits: HashMap<VisitPath, LoopVisitRecord>,
    node_of: HashMap<RecordId, usize>,
    stops: HashMap<Occurrence, RecordId>,
    /// Every recorded membership and Gather.
    populations: mapped::Populations,
    /// Each attempted Activation's Wakings, in attempt order.
    wakings: HashMap<RecordId, Vec<giwri_engine::Waking>>,
    /// Every admitted Activation with no fate yet, in admission order.
    unsettled: Vec<Unsettled>,
}

/// One admitted Activation the recorded facts leave without a fate: what
/// its admission pinned, and the input set that admission recorded.
struct Unsettled {
    activation: RecordId,
    node: usize,
    scope: VisitPath,
    inputs: Vec<PinnedInput>,
    states: Vec<PinnedInput>,
    /// The `MappedOccurrence` it runs, when it is a member of an expansion.
    occurrence: Option<RecordId>,
    set: giwri_engine::ResolvedInputSet,
}

/// The scheduler's pin of one recorded position: the same position, with a
/// visit named by its path in the pinned plan rather than by its record.
fn pinned_input(
    recorded: &AdmittedInput,
    path_of: &impl Fn(RecordId) -> Result<VisitPath, String>,
) -> Result<PinnedInput, String> {
    let guard = |proof: &InputGuardProof| giwri_engine::consumer_admission::GuardProof {
        classifier: proof.classifier,
        label: proof.label.clone(),
        selected: proof.selected,
    };
    Ok(match recorded {
        AdmittedInput::Value {
            fact,
            resolution,
            guard: proof,
        } => PinnedInput::Fact {
            fact: *fact,
            resolution: *resolution,
            guard: proof.as_ref().map(guard),
        },
        AdmittedInput::Absent { guard: proof } => PinnedInput::Absent {
            guard: proof.as_ref().map(guard),
        },
        AdmittedInput::Given => PinnedInput::Given,
        AdmittedInput::VisitNumber { number, visit } => PinnedInput::VisitNumber {
            number: *number,
            visit: path_of(*visit)?,
        },
        AdmittedInput::VisitLimit(limit) => PinnedInput::VisitLimit(*limit),
    })
}

fn pinned_inputs(
    recorded: &[AdmittedInput],
    path_of: &impl Fn(RecordId) -> Result<VisitPath, String>,
) -> Result<Vec<PinnedInput>, String> {
    recorded
        .iter()
        .map(|pin| pinned_input(pin, path_of))
        .collect()
}

/// The evidence each condition was evaluated on: the fact, its settling fate,
/// and for a detail or attempt test the governing `WakingResult` it read
/// (which such a test needs in order to hold).
fn admission_evidence(
    conditions: &[giwri_ritual::AdmissionCondition],
    facts: &[RecordId],
    fates: &Fates,
    attempts: &HashMap<RecordId, Governing>,
) -> Result<Vec<AdmittedEvidence>, giwri_engine::RecordDecodeError> {
    conditions
        .iter()
        .zip(facts)
        .map(|(condition, fact)| {
            let observed = matches!(
                condition,
                giwri_ritual::AdmissionCondition::Disposition { detail, attempt, .. }
                    if detail.is_some() || attempt.is_some()
            );
            match (fact.kind(), observed) {
                (RecordKind::Activation, true) => {
                    AdmittedEvidence::observed(*fact, fates[fact].0, attempts[fact].conditions.id())
                }
                (RecordKind::Activation, false) => AdmittedEvidence::settled(*fact, fates[fact].0),
                _ => AdmittedEvidence::recorded(*fact),
            }
        })
        .collect()
}

/// Resolve the stop key only when the member belongs to a fail-fast
/// occurrence. Keeping the fallible optional mapping explicit makes a
/// malformed occurrence scope a normal recovery error.
fn stop_key_for_occurrence(
    occurrence: Option<(usize, VisitPath, Vec<RecordId>)>,
    key: impl FnOnce(usize, VisitPath, Vec<RecordId>) -> Result<GroupStopKey, GiwriError>,
) -> Result<Option<GroupStopKey>, GiwriError> {
    occurrence
        .map(|(group, scope, anchors)| key(group, scope, anchors))
        .transpose()
}

/// The projection a recovered consumer-declared branch states, rebuilt from
/// its records alone: what every Activation, exhaustion and cohort result
/// was admitted on and read, and how each settled — and, for a resumed
/// driver, every fate, attempt, Capture, visit and stop those facts name.
#[expect(
    clippy::too_many_lines,
    reason = "one pass reads each consumer family of the selected lineage cut"
)]
fn recovered_projection(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    plan: &ConsumerExecutionPlan,
    ritual: &ConsumerRitual,
) -> Result<Recovered, String> {
    let load = |kind: RecordKind| -> Result<Vec<Vec<u8>>, String> {
        branch
            .selected_records()
            .iter()
            .filter(|record| record.kind() == kind)
            .map(|record| content.load(&record.digest()).text())
            .collect()
    };
    let by_id: HashMap<RecordId, &LoopVisitRecord> = branch
        .loop_visits()
        .iter()
        .map(|visit| (visit.id(), visit))
        .collect();
    let path_of = |visit: RecordId| visit_path(&by_id, plan, visit);
    let scope_of = |ids: &[RecordId]| {
        ids.last()
            .map_or_else(|| Ok(Vec::new()), |last| path_of(*last))
    };
    let mut visits = HashMap::new();
    for visit in branch.loop_visits() {
        visits.insert(path_of(visit.id())?, visit.clone());
    }

    let mut decisions: Vec<AdmissionRecord> = Vec::new();
    for bytes in load(RecordKind::AdmissionDecision)? {
        decisions.push(AdmissionRecord::decode(&bytes).text()?);
    }
    let mut wakings: HashMap<RecordId, Vec<giwri_engine::Waking>> = HashMap::new();
    for bytes in load(RecordKind::Waking)? {
        let waking = giwri_engine::Waking::decode(&bytes).text()?;
        let activation = RecordId::new(RecordKind::Activation, waking.activation().as_uuid())
            .expect("an ActivationId is a UUIDv7");
        wakings.entry(activation).or_default().push(waking);
    }
    for attempts in wakings.values_mut() {
        attempts.sort_by_key(|waking| waking.coordinates().ordinal());
    }
    let mut attempts: HashMap<RecordId, Governing> = HashMap::new();
    for bytes in load(RecordKind::WakingResult)? {
        let read = Governing::decode(&bytes)?;
        let activation = RecordId::new(
            RecordKind::Activation,
            read.conditions.activation().as_uuid(),
        )
        .expect("an ActivationId is a UUIDv7");
        // The last attempt's result governs, by the recorded order.
        let last = wakings.get(&activation).and_then(|wakings| wakings.last());
        if last.is_some_and(|last| last.waking() == read.evidence.waking()) {
            attempts.insert(activation, read);
        }
    }
    // Each settled Activation's fate, read beside its admission below.
    let mut resolutions: HashMap<RecordId, ResolvedValues> = HashMap::new();
    for bytes in load(RecordKind::ActivationResolution)? {
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).text()?;
        let slots = giwri_engine::recorded_slot_values(&bytes).text()?;
        let activation = RecordId::new(RecordKind::Activation, facts.activation().as_uuid())
            .expect("an ActivationId is a UUIDv7");
        resolutions.insert(
            activation,
            ResolvedValues {
                id: facts.id(),
                source: facts.basis().source(),
                outcomes: facts.outcomes().cloned(),
                slots,
            },
        );
    }
    let mut terminals: HashMap<RecordId, (RecordId, Disposition)> = HashMap::new();
    for bytes in load(RecordKind::TerminalDisposition)? {
        let terminal = giwri_engine::TerminalDisposition::decode(&bytes).text()?;
        let activation = RecordId::new(RecordKind::Activation, terminal.activation().as_uuid())
            .expect("an ActivationId is a UUIDv7");
        terminals.insert(activation, (terminal.id(), terminal.disposition()));
    }
    // Every Capture observation's tree, for the boundary Captures the
    // frontier says each resolved.
    let mut observed: HashMap<RecordId, ContentDigest> = HashMap::new();
    for bytes in load(RecordKind::Capture)? {
        let record = giwri_engine::CaptureRecord::decode(&bytes).text()?;
        observed.insert(record.id(), record.tree());
    }
    let mut sets: HashMap<RecordId, giwri_engine::ResolvedInputSet> = HashMap::new();
    for bytes in load(RecordKind::ResolvedInputSet)? {
        let set = giwri_engine::ResolvedInputSet::decode(&bytes).text()?;
        sets.insert(set.id(), set);
    }

    let mut fates = HashMap::new();
    let mut captured = HashMap::new();
    let mut node_of = HashMap::new();
    let mut unsettled = Vec::new();
    let (populations, mut pending) = mapped::recover(&load, plan, &scope_of)?;
    for decision in &decisions {
        let node = pinned_node(plan, decision.key().consumer(), decision.id())?;
        let mut scope = scope_of(decision.key().scope_path())?;
        if let Some(visit) = decision.visit() {
            scope = path_of(visit)?;
        }
        let set = sets.get(&decision.resolved_inputs()).expect(
            "an AdmissionDecision is admitted in one transaction with the ResolvedInputSet it names, under one owner",
        );
        // The positions are the inputs, stdin, then a loop entry's states.
        let positions = pinned_inputs(set.admission().unwrap_or_default(), &path_of)?;
        let declared = plan.nodes()[node].states.len();
        let split = positions.len().saturating_sub(declared);
        let states = positions[split..].iter().map(PinnedInput::fact).collect();
        let reads = giwri_engine::consumer_admission::admission_reads(&positions);
        let member = mapped::member_anchor(&populations, decision)?;
        let anchors = match member {
            Some((expansion, _)) => vec![expansion],
            None => decision.key().anchors().to_vec(),
        };
        let occurrence = member.map(|(_, occurrence)| occurrence);
        let activation = decision.activation();
        node_of.insert(activation, node);
        if let giwri_engine::FrontierState::BoundaryResolved { observation } =
            branch.frontier().of(activation_of(activation))
        {
            captured.insert(activation, (*observation, observed[observation]));
        }
        let capture_slots: Option<Vec<(Name, ContentDigest)>> =
            captured.get(&activation).map(|(_, tree)| {
                ritual.summons[&plan.nodes()[node].name]
                    .slots
                    .keys()
                    .map(|slot| (slot.clone(), *tree))
                    .collect()
            });
        let resolution = resolutions.remove(&activation);
        let settled = if let Some(resolution) = &resolution {
            Some((
                resolution.id,
                Disposition::Resolved,
                Some((resolution.outcomes(), resolution.slots.as_slice())),
            ))
        } else if let Some(slots) = &capture_slots {
            Some((
                captured[&activation].0,
                Disposition::Resolved,
                Some((None, slots.as_slice())),
            ))
        } else {
            terminals
                .get(&activation)
                .map(|(fate, disposition)| (*fate, *disposition, None))
        };
        // An attempt governs the Activation it settled: not one still open to
        // another, nor one a stop cancelled after it.
        if settled.is_none_or(|(_, disposition, _)| disposition == Disposition::Cancelled) {
            attempts.remove(&activation);
        }
        let result = settled
            .map(|(_, disposition, resolved)| {
                settled_result(
                    content,
                    ritual,
                    &plan.nodes()[node],
                    disposition,
                    resolved,
                    attempts.get(&activation),
                )
            })
            .transpose()?;
        if let Some((fate, ..)) = settled {
            fates.insert(activation, (fate, resolution));
        } else {
            let (inputs, states) = positions.split_at(split);
            unsettled.push(Unsettled {
                activation,
                node,
                scope: scope.clone(),
                inputs: inputs.to_vec(),
                states: states.to_vec(),
                occurrence,
                set: set.clone(),
            });
        }
        pending.push((
            activation,
            ConsumerFact {
                family: FactFamily::Activation,
                node,
                scope,
                anchors,
                reads,
                result,
                states,
                occurrences: occurrence.into_iter().collect(),
            },
        ));
    }
    for bytes in load(RecordKind::Exhaustion)? {
        let record = ExhaustionRecord::decode(&bytes).text()?;
        let scope = path_of(record.final_visit())?;
        let loop_index = scope.last().expect("a final visit is a visit").0;
        pending.push((
            record.id(),
            ConsumerFact {
                family: FactFamily::Exhaustion,
                node: plan.loops()[loop_index].exhaustion,
                scope,
                anchors: record.anchors().to_vec(),
                reads: Vec::new(),
                result: Some(SettledResult::recorded(None)),
                states: Vec::new(),
                occurrences: Vec::new(),
            },
        ));
    }
    for bytes in load(RecordKind::GroupResult)? {
        let record = GroupResultRecord::decode(&bytes).text()?;
        let node = pinned_node(plan, record.key().group(), record.id())?;
        pending.push((
            record.id(),
            cohort_fact(
                &plan.nodes()[node],
                node,
                scope_of(record.key().scope_path())?,
                record.key().anchors().to_vec(),
                record.members().to_vec(),
                record.outcomes().iter().cloned(),
            ),
        ));
    }
    let mut facts = AdmissionProjection::default();
    let mut stops = HashMap::new();
    for stop in branch.group_stops() {
        let node = pinned_node(plan, stop.key().group(), stop.id())?;
        let scope = scope_of(stop.key().scope_path())?;
        facts.record_stop(node, scope.clone(), stop.key().anchors().to_vec());
        stops.insert((node, scope, stop.key().anchors().to_vec()), stop.id());
    }
    join_in_causal_order(&mut facts, pending)?;
    // In the order they were admitted, so a resumed run relaunches them as
    // the interrupted one queued them.
    unsettled.sort_by_key(|item| facts.ids().iter().position(|id| *id == item.activation));
    Ok(Recovered {
        facts,
        fates,
        attempts,
        captured,
        visits,
        node_of,
        stops,
        populations,
        wakings,
        unsettled,
    })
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
    mut pending: Vec<(RecordId, ConsumerFact)>,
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
/// observing, or whose recorded failure left it open to another attempt when
/// the stop came — since the stop claim is authoritative.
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
        (outcome, Some(fate)) => Ok(MemberEnd::Stopped {
            fate,
            attempted: outcome
                .err()
                .is_none_or(|failure| failure.ambiguous_waking().is_some()),
        }),
        (Ok(giwri_engine::StagedOutcome::Settled(outcome)), None) => {
            Ok(MemberEnd::Settled(Box::new(outcome)))
        }
        (Err(failure), None) => Err(failure),
    }
}

/// Whether `summon` is a Publish boundary Summon.
fn is_publish(ritual: &ConsumerRitual, summon: &Name) -> bool {
    matches!(
        ritual
            .summons
            .get(summon)
            .and_then(|summon| summon.boundary.as_ref()),
        Some(BoundarySummon::Publish(_))
    )
}

/// The validated Ritual a run pinned: its root text, which the store holds
/// under `digest`, a `DefinitionText` digest, composed with the fill texts
/// `composition` pins (schema 3), or with none for a plain or standalone run.
/// The store verifies the bytes against their digests, so the texts are the
/// ones that were pinned, whatever the project's files now say.
/// `project_root` locates a refusal.
pub(crate) fn pinned_definition(
    content: &ContentStore<LocalObjectStore>,
    digest: ContentDigest,
    composition: Option<&giwri_engine::PinnedComposition>,
    project_root: &Path,
) -> Result<crate::document_loading::Loaded, GiwriError> {
    use crate::document_loading::PinnedLoadError;
    crate::document_loading::load_pinned(content, digest, composition).map_err(
        |error| match error {
            PinnedLoadError::Refused(refused) if refused.file().is_some() => refused,
            PinnedLoadError::Refused(refused) => {
                recorded_run_error(project_root, refused.to_string())
            }
            PinnedLoadError::Text(detail) => recorded_run_error(project_root, detail),
        },
    )
}

/// The consumer-declared document whose exact text the store holds under
/// `digest`, with its identities, before graph validation; the reason as
/// text when the bytes are missing, damaged, or not such a document.
pub(crate) fn pinned_document(
    content: &ContentStore<LocalObjectStore>,
    digest: ContentDigest,
) -> Result<(DocumentIdentity, giwri_grammar::ConsumerRitualDocument), String> {
    let bytes = content.load(&digest).text()?;
    let text = String::from_utf8(bytes).text()?;
    DocumentIdentity::compute(&text).text()
}

/// What a recorded consumer-declared run pinned: its validated Ritual,
/// read from the instance's `DefinitionText` and never the current file,
/// its invocation values, and its entry selection. Resume continues under
/// it and `report` derives the frontier under it.
pub(crate) struct PinnedRun {
    validated: ValidatedConsumerRitual,
    /// The definition digest of the pinned text (schema-scoped).
    normalized_definition: ContentDigest,
    /// Whether the run pinned fills: its static document, keyed by the
    /// parent's definition alone, cannot name it yet.
    composed: bool,
    invocation_values: InvocationValues,
    invocation_record: InvocationValuesRecord,
    selected: BTreeSet<Name>,
}

impl PinnedRun {
    /// The slots the pinned definition declares for `summon`.
    pub(crate) fn slots_of(&self, summon: &str) -> impl Iterator<Item = &str> {
        self.validated
            .ritual()
            .summons
            .iter()
            .filter(move |(name, _)| name.as_str() == summon)
            .flat_map(|(_, summon)| summon.slots.keys().map(Name::as_str))
    }

    /// The pinned run of a recovered branch. `project_root` locates a
    /// refusal.
    pub(crate) fn load(
        content: &ContentStore<LocalObjectStore>,
        branch: &giwri_engine::BranchRecovery,
        project_root: &Path,
    ) -> Result<Self, GiwriError> {
        let refuse = |detail: String| recorded_run_error(project_root, detail);
        let instance = branch.graph_instance_record();
        // The pinned configuration: its digest is the instance's, verified
        // by the load, and its decoder re-derives it.
        let effective = content
            .load(&instance.effective_configuration())
            .text()
            .and_then(|bytes| EffectiveConfigurationSnapshot::decode(&bytes).text())
            .map_err(refuse)?;
        let (text, pins) = (instance.definition_text(), effective.composition());
        let loaded = pinned_definition(content, text, pins, project_root)?;
        let composed = loaded.composed.is_some();
        let (identity, validated) = (loaded.identity, loaded.ritual);
        if identity.normalized_definition() != instance.normalized_ritual()
            || identity.normalized_fault_overlay() != instance.normalized_fault_overlay()
            || identity.normalized_run_metadata() != instance.normalized_run_metadata()
        {
            return Err(refuse(
                "the pinned DefinitionText does not reproduce the GraphInstance's recorded identity"
                    .to_owned(),
            ));
        }
        let pinned = super::resume::load_pinned_invocation_facts(
            content,
            branch.invocation_values_record(),
            &effective,
            &validated.ritual().arguments,
            project_root,
        );
        let (invocation_values, invocation_record) = pinned?;
        Ok(Self {
            normalized_definition: identity.normalized_definition(),
            composed,
            validated,
            invocation_values,
            invocation_record,
            selected: effective.entries().iter().cloned().collect(),
        })
    }

    /// The validated Ritual the run pinned.
    pub(crate) const fn validated(&self) -> &ValidatedConsumerRitual {
        &self.validated
    }

    /// Whether the run pinned a composition (schema 3).
    pub(crate) const fn is_composed(&self) -> bool {
        self.composed
    }

    /// The scheduler of the pinned plan, budgets and entry selection.
    fn scheduler(&self) -> Result<ConsumerScheduler<'_>, String> {
        let plan = self.validated.execution_plan();
        let ritual = self.validated.ritual();
        Ok(
            ConsumerScheduler::new(plan, budgets(plan, ritual, &self.invocation_values))
                .text()?
                .without_entries(unselected_entries(plan, ritual, &self.selected)),
        )
    }
}

/// What a 0.6 resume needs beyond the recovered branch.
#[derive(Clone, Copy)]
pub(super) struct ConsumerResume<'a> {
    pub content: &'a ContentStore<LocalObjectStore>,
    pub registry: &'a DurableRecordRegistry,
    pub anchored: &'a ProjectAnchor,
    pub parent: RecordId,
    pub current_config: &'a ProjectConfig,
    pub secrets: &'a giwri_engine::InvocationSecretSource,
    pub max_in_flight: usize,
    pub retain_scratch_on_limit: bool,
}

/// `giwri resume` of a consumer-declared run: a derived projection of the
/// selected lineage's immutable facts, under the instance's pinned
/// `DefinitionText`, entry selection and invocation values — never the
/// current file. A settled branch (nothing pending and nothing the pinned
/// plan would still admit) resumes as no work. Otherwise a child
/// continuation relaunches exactly the unsettled frontier — each admitted
/// Activation without a fate, against the input set its admission recorded,
/// and an ambiguous Waking only as its recorded policy fences it — and
/// then admits whatever the pinned plan admits from there. The causal keys
/// keep the scope continuation, so nothing already admitted is admitted
/// again. A branch held by an `unsafe` ambiguous Waking or an unresolved
/// Publish is refused before a child is admitted (plan §6, "held").
#[expect(
    clippy::too_many_lines,
    reason = "the resumed run admits its child before anything it records, in the same order as a run's root"
)]
pub(super) fn resume(
    environment: ConsumerResume<'_>,
    branch: giwri_engine::BranchRecovery,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let ConsumerResume {
        content,
        registry,
        anchored,
        parent,
        current_config,
        secrets,
        max_in_flight,
        retain_scratch_on_limit,
    } = environment;
    let project_root = anchored.path();
    let refuse = |detail: String| recorded_run_error(project_root, detail);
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
    .map_err(refuse)?;
    let branch = if recovered.wrote() {
        giwri_engine::reconstruct_branch(
            content,
            registry,
            branch.continuation(),
            &giwri_store::Promised::nothing(),
        )
        .text()
        .map_err(refuse)?
    } else {
        branch
    };
    let branch = &branch;
    let instance = branch.graph_instance_record();
    let pinned = PinnedRun::load(content, branch, project_root)?;
    let plan = pinned.validated.execution_plan();
    let ritual = pinned.validated.ritual();
    let invocation_values = &pinned.invocation_values;
    let invocation_record = &pinned.invocation_record;
    let scheduler = pinned.scheduler().map_err(refuse)?;
    let recovered = recovered_projection(content, branch, plan, ritual).map_err(refuse)?;
    #[cfg(test)]
    tests::observe_projection(&recovered.facts);
    let decisions = scheduler.decide(&recovered.facts).text().map_err(refuse)?;
    let entries: Vec<String> = pinned.selected.iter().map(ToString::to_string).collect();
    if decisions.is_empty() && recovered.unsettled.is_empty() {
        let outcome = explain::outcome(
            &scheduler,
            plan,
            &recovered.facts,
            &HashSet::new(),
            &recovered.visits,
            explain::Ends {
                fates: &recovered.fates,
                attempts: &recovered.attempts,
                populations: &recovered.populations,
            },
        );
        let payload = AwakenPayload {
            graph_instance: instance.id().to_string(),
            entries,
            sandbox: instance.executor_profile().to_owned(),
            visits: Vec::new(),
            retained_scratch: retained_scratch(project_root, &recovered.attempts),
            outcome: outcome.expect("the resumed projection was just decided without a fault"),
            resume: Some(super::report::ResumeReport {
                parent: parent.to_string(),
                child: None,
                no_work: true,
            }),
        };
        let sound = super::report::is_sound(&payload);
        return Ok((payload, sound));
    }
    if let Some(blocked) = branch.frontier().blocked().next() {
        let summon = branch
            .activation_records()
            .iter()
            .find(|record| record.activation_id() == blocked.activation())
            .expect("a frontier Activation is one of the branch's records")
            .summon();
        return Err(refuse(format!(
            "{}; no child continuation was admitted. This run cannot go on, so start a new one; if running '{summon}' twice is safe, declare ambiguous_retry = \"safe\" on it before that",
            blocked.state()
        )));
    }
    if let Some(publish) =
        super::resume::unresolved_publish_activations(branch, |summon| is_publish(ritual, summon))
            .next()
    {
        return Err(refuse(format!(
            "unresolved Publish Activation {} may have changed the project before its outcome was recorded; explicit reconciliation is required and no child continuation was admitted",
            publish.activation()
        )));
    }

    let config = super::resume::resume_capture_config(
        content,
        branch,
        current_config,
        project_root,
        warnings,
    );
    let config = config?;
    let sandbox_kind = super::resume::pinned_sandbox_kind(instance, project_root)?;
    let executor_instance = ExecutorInstanceId::generate();
    let workspace = super::resume::create_resume_workspace(executor_instance, project_root)?;
    let sandbox = super::resume::resumed_sandbox(
        sandbox_kind,
        true,
        workspace.path(),
        warnings,
        select_sandbox,
    );
    let sandbox = sandbox?;
    crate::project_resolution::still_anchored(anchored)?;
    let executor = Executor::new(
        content,
        registry,
        &sandbox,
        &cache,
        workspace.path().join("attempts"),
        executor_instance,
    )
    .resolving_secrets(secrets);
    let executor = if retain_scratch_on_limit {
        executor.retaining_scratch_on_limit()
    } else {
        executor
    };
    let child = super::resume::admit_child_continuation(
        content,
        registry,
        branch,
        parent,
        max_in_flight,
        project_root,
    );
    let (child, continuation) = child?;
    let admission_capture = branch.admission_capture_record();
    let arbiter = giwri_engine::GroupArbiter::new();
    let Recovered {
        facts,
        fates,
        attempts,
        captured,
        visits,
        node_of,
        stops,
        mut populations,
        wakings,
        unsettled,
    } = recovered;
    populations.load_items(content).map_err(refuse)?;
    let started = wakings.keys().copied().collect();
    let mut driver = Driver {
        arbiter: &arbiter,
        ritual,
        plan,
        scheduler: &scheduler,
        content,
        registry,
        instance,
        continuation,
        continuation_record: &child,
        scope: branch.root_continuation_record().id(),
        facts,
        visits,
        fates,
        node_of,
        queue: VecDeque::new(),
        waiting: Vec::new(),
        told: HashMap::new(),
        visits_report: Vec::new(),
        stops,
        attempts,
        invocation: invocation_values,
        invocation_record: invocation_record.id(),
        capture: (admission_capture.id(), admission_capture.tree()),
        captured,
        populations,
        started,
        crossings: super::Crossings {
            anchor: anchored,
            config: &config,
            content,
            registry,
            cache: &cache,
            project_root,
            admitted: admission_capture.tree(),
            continuation,
            executor_instance,
        },
    };
    for item in &unsettled {
        // After its last recorded attempt, whose delay is not waited out
        // again, or first. That attempt either left the Activation open or is
        // ambiguous, and an ambiguity its recorded policy blocks
        // (`docs/effect-ambiguity-and-retry-semantics.md`) refused the resume
        // above.
        let next = wakings
            .get(&item.activation)
            .and_then(|attempts| attempts.last())
            .map_or_else(AttemptCoordinates::first, |last| {
                last.coordinates()
                    .next(last.waking())
                    .expect("an ambiguity that exhausted the ordinals refuses the resume")
            });
        driver.requeue(item, next)?;
    }
    driver.run(&executor, max_in_flight)?;
    let outcome = driver.outcome();
    let retained_scratch = retained_scratch(anchored.path(), &driver.attempts);
    let payload = AwakenPayload {
        graph_instance: instance.id().to_string(),
        entries,
        sandbox: sandbox_kind.keyword().to_owned(),
        visits: driver.visits_report,
        retained_scratch,
        outcome,
        resume: Some(super::report::ResumeReport {
            parent: parent.to_string(),
            child: Some(child.id().to_string()),
            no_work: false,
        }),
    };
    let sound = super::report::is_sound(&payload);
    drop(workspace);
    Ok((payload, sound))
}

mod explain;
mod mapped;

pub(crate) use explain::branch_outcome as consumer_branch_outcome;
pub(crate) use explain::{branch_overlay as consumer_branch_overlay, path_key};

#[cfg(test)]
mod boundary_tests;
#[cfg(test)]
mod condition_tests;
#[cfg(test)]
mod delivery_tests;
#[cfg(test)]
mod explain_tests;
#[cfg(test)]
mod mapped_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
mod resume_tests;
#[cfg(test)]
mod retry_tests;
#[cfg(test)]
mod reuse_tests;
#[cfg(test)]
mod revision_tests;
#[cfg(test)]
mod show_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod verdict_tests;

#[cfg(test)]
mod malformed_projection_tests {
    use super::*;
    use giwri_domain::RecordKind;
    use std::collections::BTreeSet;

    #[test]
    fn admission_evidence_rejects_a_fate_from_the_wrong_record_family() {
        let activation = RecordId::generate(RecordKind::Activation);
        let invalid_fate = RecordId::generate(RecordKind::WakingResult);
        let conditions = [giwri_ritual::AdmissionCondition::Outcome {
            producer: Name::new("producer").unwrap(),
            any_of: BTreeSet::new(),
        }];
        let fates = HashMap::from([(activation, (invalid_fate, None))]);

        let result = admission_evidence(&conditions, &[activation], &fates, &HashMap::new());

        assert!(result.is_err());
    }

    #[test]
    fn stop_key_propagates_malformed_anchor_families() {
        let continuation = RecordId::generate(RecordKind::ExecutionContinuation);
        let invalid_anchor = RecordId::generate(RecordKind::MappedOccurrence);

        let result = stop_key_for_occurrence(
            Some((0, Vec::new(), vec![invalid_anchor])),
            |_, _, anchors| {
                GroupStopKey::new(
                    continuation,
                    Name::new("review").unwrap(),
                    Vec::new(),
                    anchors,
                )
                .at("Ritual")
            },
        );

        assert!(result.is_err());
    }

    #[test]
    fn pinning_inputs_rejects_a_visit_reference_missing_from_history() {
        let missing_visit = RecordId::generate(RecordKind::LoopVisit);
        let inputs = [AdmittedInput::VisitNumber {
            number: 1,
            visit: missing_visit,
        }];

        let result = pinned_inputs(&inputs, &|visit| Err(format!("missing LoopVisit {visit}")));

        assert!(result.unwrap_err().contains("missing LoopVisit"));
    }

    #[test]
    fn pinning_inputs_preserves_guard_selection_for_values_and_absences() {
        let classifier = RecordId::generate(RecordKind::Activation);
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let proof = InputGuardProof {
            classifier,
            classification: RecordId::generate(RecordKind::ActivationResolution),
            label: Name::new("accepted").unwrap(),
            selected: true,
        };
        let inputs = [
            AdmittedInput::Value {
                fact: RecordId::generate(RecordKind::Activation),
                resolution: giwri_engine::consumer_admission::InputResolution::PreviousVisit,
                guard: Some(proof.clone()),
            },
            AdmittedInput::Absent { guard: Some(proof) },
            AdmittedInput::VisitNumber { number: 2, visit },
        ];
        let pins = pinned_inputs(&inputs, &|id| {
            assert_eq!(id, visit);
            Ok(vec![(0, 2)])
        })
        .unwrap();
        assert!(matches!(
            pins[2],
            PinnedInput::VisitNumber { number: 2, .. }
        ));
        assert!(matches!(pins[0], PinnedInput::Fact { .. }));
        assert!(matches!(pins[1], PinnedInput::Absent { .. }));
        let guards: Vec<_> = pins
            .iter()
            .filter_map(|pin| match pin {
                PinnedInput::Fact { guard, .. } | PinnedInput::Absent { guard } => guard.as_ref(),
                _ => None,
            })
            .collect();
        assert_eq!(guards.len(), 2);
        for guard in guards {
            assert_eq!(guard.classifier, classifier);
            assert_eq!(guard.label.as_str(), "accepted");
            assert!(guard.selected);
        }
    }

    #[test]
    fn pinning_inputs_projects_every_unconditional_input_form() {
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let recorded = [
            AdmittedInput::Value {
                fact: RecordId::generate(RecordKind::Activation),
                resolution: giwri_engine::consumer_admission::InputResolution::SameVisit,
                guard: None,
            },
            AdmittedInput::Absent { guard: None },
            AdmittedInput::Given,
            AdmittedInput::VisitNumber { number: 2, visit },
            AdmittedInput::VisitLimit(4),
        ];

        let pinned = pinned_inputs(&recorded, &|id| {
            assert_eq!(id, visit);
            Ok(vec![(1, 2)])
        })
        .expect("every valid historical pin projects");

        assert_eq!(pinned.len(), recorded.len());
        assert!(matches!(pinned[0], PinnedInput::Fact { .. }));
        assert!(matches!(pinned[1], PinnedInput::Absent { guard: None }));
        assert!(matches!(pinned[2], PinnedInput::Given));
        assert!(matches!(
            pinned[3],
            PinnedInput::VisitNumber { number: 2, .. }
        ));
        assert!(matches!(pinned[4], PinnedInput::VisitLimit(4)));
    }

    #[test]
    fn settled_evidence_distinguishes_activation_and_recorded_fates() {
        let activation = RecordId::generate(RecordKind::Activation);
        let resolution = RecordId::generate(RecordKind::ActivationResolution);
        let group = RecordId::generate(RecordKind::GroupResult);
        let producer = Name::new("producer").unwrap();
        let conditions = [
            giwri_ritual::AdmissionCondition::Outcome {
                producer: producer.clone(),
                any_of: BTreeSet::new(),
            },
            giwri_ritual::AdmissionCondition::Disposition {
                producer,
                disposition: Disposition::Resolved,
                detail: None,
                attempt: None,
            },
        ];
        let fates = HashMap::from([(activation, (resolution, None))]);

        let projected =
            admission_evidence(&conditions, &[activation, group], &fates, &HashMap::new())
                .expect("settled values retain their authoritative record identities");

        assert_eq!(projected.len(), 2);
    }

    #[test]
    fn absent_fail_fast_occurrence_produces_no_stop_key() {
        let continuation = RecordId::generate(RecordKind::ExecutionContinuation);
        let key = |_, _, anchors| {
            GroupStopKey::new(
                continuation,
                Name::new("review").unwrap(),
                Vec::new(),
                anchors,
            )
            .at("Ritual")
        };

        assert!(
            stop_key_for_occurrence(None, key)
                .expect("an ordinary member has no stop key")
                .is_none()
        );
        assert!(
            stop_key_for_occurrence(Some((0, Vec::new(), Vec::new())), key)
                .expect("an occurrence builds its key")
                .is_some()
        );
    }
}
#[cfg(test)]
mod understanding_tests;
