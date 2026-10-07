//! `giwri awaken <file> [--entry <name>]...`: parse, graph-validate, and
//! execute a Ritual root document's declared entries against the project's
//! shared engine substrate.
//!
//! This is the first real caller that composes [`giwri_engine::traverse`],
//! [`giwri_engine::resolve_inputs`], and the Waking [`giwri_engine::Executor`]
//! end to end. Composing those into one Activation-by-Activation
//! [`giwri_engine::ActivationDecider`] is exactly what this module does, and
//! nothing here duplicates any rule those crates already enforce: entry
//! selection (one declared entry auto-selects, several require `--entry`,
//! an unknown name is refused) is [`giwri_engine::traverse`]'s own settled
//! behavior, reached by passing the selected set straight through.
//!
//! # Deliberately not resolved by this slice
//!
//! Two declared-input shapes are refused with a located, stably-coded
//! diagnosis rather than silently mishandled:
//!
//! - `evidence-from` inputs — recovery dataflow from retained failure
//!   evidence is real S13 machinery, but wiring it through this CLI's
//!   traversal is future work (`why` execution questions and richer
//!   recovery composition are S16b);
//! - `collection` slots routed into a downstream input — `ImmutableValue`
//!   names only file/tree nodes, and collection dataflow needs its own
//!   adapter;
//!
//! A Ritual whose *executed* entries never route through one of these two
//! shapes runs exactly as declared; one that does gets a clear refusal
//! naming the unsupported edge, never a wrong answer.
//!
//! # `GraphInstance` admission
//!
//! Before any entry Activation becomes eligible, this composition performs
//! the instance-admission Capture `docs/boundary-summon-semantics.md` §2
//! requires: exactly one Capture of the mutable project root under
//! `giwri.toml`'s `[capture]` envelope, pinned as `project.capture` for every
//! consumer in the instance. It is not triggered by the first consumer and
//! its timing cannot vary with scheduler order, because it happens before the
//! traversal that decides any order at all. If it cannot be completed and
//! recorded, graph execution does not begin — an instance-admission failure,
//! not a failed hidden Activation and not a Waking outcome.

use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::sandbox_warning_report::shadowed_helper_warning;
use giwri_domain::{
    ActivationId, CanonicalJson, ClockQuality, ContentDigest, DigestDomain,
    ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp, RecordId, RecordKind,
    TreeEntryKind,
};
use giwri_engine::{
    ActivationDecider, ActivationFate, ActivationPlan, ActivationRecord, ActivationResolution,
    ArgumentDeclaration, BoundScope, BoundaryCrossing, BoundaryFailure, DispositionDetail,
    EdgeBindingReference, EdgeObligationOrigin, EdgeObligationRecord,
    EffectiveConfigurationSnapshot, EvaluatedRouteFact, ExecutionContinuationRecord,
    ExecutionFailure, Executor, GraphInstanceRecord, GraphInstanceSource, ImmutableValue,
    InvocationValues, InvocationValuesRecord, JoinDecisionOutcome, JoinDecisionRecord,
    JoinRequiredBranch, LoopCarryOrigin, LoopCarryValueOrigin, LoopCarryValueReference,
    LoopVisitRecord, MaterializationCache, MaterializationSource, PredecessorValue, ProjectAnchor,
    PublishFailure, Resolution, ResolvedStdin, RouteDecisionMatch, RouteDecisionRecord,
    RouteDetailEvidenceMember, RouteFactInputs, RouteTargetSelection, RouteValueSelector,
    RoutedInput, SuccessfulJsonOutput, TerminalClassification, TerminalDisposition,
    TerminalOccurrenceCategory, TerminalOccurrenceCause, TerminalOccurrencePath,
    TerminalOccurrenceRecord, TraversalError, ViewSpec, WakingResultRoutingFacts, evaluate_route,
    record_activation, record_boundary_terminal, record_input_conflict, record_loop_visit,
    record_resolved_inputs, record_route_admission_with_outcome, record_terminal_disposition,
    resolve_entry_selection, resolve_inputs, safe_publish_disposition, traverse_bounded_routed,
    traverse_routed, unsupported_execution_bounded_routed,
};
use giwri_grammar::{
    BoundarySummon, CapturePattern, CaptureSummon, ClassifiedTest, Disposition, Name,
    ProjectConfig, PublishSummon, ReservedPaths, RouteDetailEvidence, RouteWhen, SlotKind, SlotRef,
    ValueSource as SemanticValueSource,
};
use giwri_protocol::MachineWarning;
use giwri_ritual::{ValidatedRitual, ValueSource};
use giwri_sandbox::{
    HelperResolutionError, InstalledHelper, LinuxNamespaceSandbox, Sandbox, SandboxError,
    SandboxHandle, SandboxKind, SandboxSpec, Unsandboxed, installed_helper, probe,
};
use giwri_store::{
    ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore,
    PhysicalObjectStore, StoreResult,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};

#[cfg(test)]
use giwri_engine::traverse;

mod report;
mod resume;

#[allow(unused_imports)]
pub use report::AwakenVisit;
#[cfg(test)]
use report::disposition_keyword;
pub(crate) use report::render_graph_instance_outcome;
pub use report::{AwakenPayload, GraphInstanceOutcomeReport, LeafOutcomeReport, ResumeReport};
#[allow(unused_imports)]
pub use report::{CycleProgress, OutcomeFrontier, OutcomeReport};
use report::{EventFact, is_sound, outcome_report, payload, summary_line, write_event};
#[cfg(test)]
use resume::{
    BranchResumeFacts, ResumeProjection, ResumeProjectionContext, branch_record_body,
    continuation_record_id, load_pinned_ritual, load_pinned_selection, preflight_resume,
    restore_frontier_state, run_resume_anchored_impl_with_observation,
};

#[cfg(test)]
pub(crate) fn run_resume_anchored(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_with_pool(anchored, continuation, secret, 2, events_out, warnings)
}

/// Resumes a branch using an explicit local worker limit.
///
/// # Errors
///
/// Returns the same reconstruction, admission, and execution failures as the
/// `resume` command.
pub fn run_resume_anchored_with_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    policy: AwakeningExecutionPolicy,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_with_pool(
        anchored,
        continuation,
        secret,
        policy.max_in_flight(),
        events_out,
        warnings,
    )
}

pub(crate) fn run_resume_anchored_with_pool(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    max_in_flight: usize,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    resume::run_resume_anchored_impl_with_policy(
        anchored,
        continuation,
        secret,
        max_in_flight,
        events_out,
        warnings,
    )
}

/// Turns a helper that could not be named into this CLI's located refusal.
///
/// A stated-but-wrong `GIWRI_SANDBOX_HELPER` is attributed to that variable
/// rather than to `--unsandboxed`: the operator's mistake is in the
/// configuration they wrote, and pointing them at the flag that skips isolation
/// would answer a question they did not ask.
fn unresolvable_helper(error: &HelperResolutionError) -> GiwriError {
    let locus = match error {
        HelperResolutionError::OverrideRelative(_) | HelperResolutionError::OverrideAbsent(_) => {
            giwri_sandbox::HELPER_PATH_VARIABLE
        }
        HelperResolutionError::NotInstalled(_) => "--unsandboxed",
    };
    GiwriError::from(ExecError::new(
        locus,
        ExecErrorKind::SandboxUnavailable(format!("{error}. {}", error.guidance())),
    ))
}

/// Either kind of sandbox this CLI may select, behind one [`Sandbox`]
/// implementation.
///
/// [`Executor`] is generic over its sandbox rather than `dyn`-dispatched, so
/// one execution needs one concrete type whichever kind `--unsandboxed`
/// selects. This is that one type: a thin, exhaustive delegation, not a
/// third sandbox mechanism.
#[derive(Debug)]
enum AnySandbox {
    Real(LinuxNamespaceSandbox),
    None(Unsandboxed),
}

impl Sandbox for AnySandbox {
    fn kind(&self) -> SandboxKind {
        match self {
            Self::Real(sandbox) => sandbox.kind(),
            Self::None(sandbox) => sandbox.kind(),
        }
    }

    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
        match self {
            Self::Real(sandbox) => sandbox.launch(spec),
            Self::None(sandbox) => sandbox.launch(spec),
        }
    }
}

/// Selects the sandbox this invocation runs under, refusing with a located
/// diagnosis when the real sandbox is unavailable and `--unsandboxed` was
/// not given.
///
/// Appends a warning to `warnings` when the chosen helper shadowed a
/// development build — never when `--unsandboxed` selected no helper at all.
fn select_sandbox(
    unsandboxed: bool,
    workspace: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<AnySandbox, GiwriError> {
    if unsandboxed {
        return Ok(AnySandbox::None(Unsandboxed::new()));
    }
    // Where the helper is, is `giwri-sandbox`'s own resolution — an override,
    // the packaged path a profile can attach to, then the build layout — and
    // not a constant this CLI keeps a second copy of.
    select_resolved_sandbox(installed_helper(), workspace, warnings)
}

/// [`select_sandbox`]'s default path, taking the helper resolution rather than
/// performing it.
///
/// Split out because the failures this path can produce are different facts an
/// operator acts on differently — no helper could be *named*, a named helper
/// the host would not *confine*, a named helper the host would not *run* — and
/// only some of them are reachable in a given environment. Handing the
/// resolution in makes all of them directly testable without the test
/// depending on whether a helper binary happens to have been built beside the
/// test that is asserting about it.
fn select_resolved_sandbox(
    resolved: Result<InstalledHelper, HelperResolutionError>,
    workspace: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<AnySandbox, GiwriError> {
    let installed = resolved.map_err(|error| unresolvable_helper(&error))?;
    if let Some(shadow) = installed.shadowed() {
        warnings.push(shadowed_helper_warning(shadow));
    }
    // Before the probe: a helper the host will not confine cannot be trusted
    // to isolate a payload, and a successful probe of one proves only that it
    // can emit the expected report, not that it built the kernel boundary.
    // The inspection is `LinuxNamespaceSandbox::confined`'s own — the library
    // constructor is the enforcement point, not a policy this function keeps
    // a second copy of — and what remains here is what each refusal means for
    // this invocation.
    //
    // A helper the host will not confine ends the default path, whatever its
    // origin, because `docs/execution-sandbox-isolation.md` admits no third,
    // degraded sandbox kind: launching through such a helper would record
    // `SandboxKind::LinuxNamespaces` for an attempt that never had the
    // boundary that kind names, and evidence that says the wrong thing is
    // worse than no run. What the origin decides is which *fact* the operator
    // is told, because the two are acted on differently. A packaged helper
    // that fails the same inspection is a tamper indicator — that path is
    // supposed to be root-owned and unwritable, so something is wrong with the
    // installation — and it is located at the helper. An override or a
    // development build failing it is not tamper and must not be dressed up as
    // it: no profile attaches to either path, so this is the ordinary,
    // expected state of a helper outside a package. Its refusal is located at
    // `--unsandboxed`, because that is the operator's actual remedy short of
    // installing the package: an explicitly chosen run, recorded under
    // `SandboxKind::Unsandboxed`, which is the truth about what it was. This
    // deliberately costs the from-source workflow an extra flag on any host
    // that will not confine a build-tree helper; the alternative was running
    // payloads outside the boundary while claiming otherwise.
    //
    // A helper that is simply *not there* is neither case — it is
    // unavailability, which the probe reports truthfully — so absence, like
    // every other reason, proceeds to the probe with no trust verdict at all.
    let real = match LinuxNamespaceSandbox::confined(&installed) {
        Ok(real) => real,
        Err(refusal) => {
            if refusal.reason() == giwri_sandbox::UnavailableReason::HelperUnconfined {
                return Err(GiwriError::from(
                    if installed.origin() == giwri_sandbox::HelperOrigin::Packaged {
                        ExecError::new(
                            "sandbox-helper",
                            ExecErrorKind::SandboxHelperUnauthenticated(
                                refusal.diagnosis().to_owned(),
                            ),
                        )
                    } else {
                        ExecError::new(
                            "--unsandboxed",
                            ExecErrorKind::SandboxHelperUnconfined {
                                origin: installed.origin().keyword().to_owned(),
                                path: installed.path().display().to_string(),
                                diagnosis: refusal.diagnosis().to_owned(),
                            },
                        )
                    },
                ));
            }
            LinuxNamespaceSandbox::unconfined_at(installed.path())
        }
    };
    let availability = probe(&real, workspace.join("sandbox-probe"));
    select_real_sandbox(real, &availability)
}

/// The pure decision half of [`select_sandbox`]'s default (non-`--unsandboxed`)
/// path, taking an already-established [`Availability`] rather than probing
/// one itself. Separated out so this module's own choice — select the real
/// sandbox when available, otherwise a located refusal naming
/// `--unsandboxed` — is directly testable against both outcomes without
/// this crate having to stand up a real, installed sandbox helper: whether a
/// live probe actually reports available on a given host is
/// `giwri-sandbox`'s own tested boundary, not this one's.
fn select_real_sandbox(
    real: LinuxNamespaceSandbox,
    availability: &giwri_sandbox::Availability,
) -> Result<AnySandbox, GiwriError> {
    if availability.is_available() {
        Ok(AnySandbox::Real(real))
    } else {
        Err(GiwriError::from(ExecError::new(
            "--unsandboxed",
            ExecErrorKind::SandboxUnavailable(availability.to_string()),
        )))
    }
}

/// The `GraphInstance`'s pinned instance-initial project state.
///
/// One value and the observation that established it, taken once at admission
/// and handed to every consumer of `project.capture` in the instance. It is a
/// value rather than a lookup precisely so that no consumer can re-observe the
/// mutable root and see a different project than its sibling did.
#[derive(Debug)]
struct AdmissionCapture {
    observation: RecordId,
    tree: giwri_domain::ContentDigest,
    warnings: Vec<MachineWarning>,
}

/// Performs the one Capture that admits this `GraphInstance`, before any entry
/// Activation exists.
///
/// The project's `[capture]` envelope is the maximum authority to import
/// project filesystem state, and `config` is the one reading of it this
/// invocation took. It is passed in rather than read again here: a second read
/// would be a second `giwri.toml`, free to differ from the one the invocation
/// already pre-flighted and warned about, and admission is precisely the moment
/// at which the authority has to be the one the invocation established.
///
/// `policy` arrives resolved for the same reason. The returned value carries
/// the host observations made by the admission walk alongside its durable IDs.
fn admit_graph_instance(
    anchored: &ProjectAnchor,
    config: &ProjectConfig,
    policy: &crate::local_config::PolicyProvenance,
    unmapped: giwri_grammar::UnmappedPolicy,
    executor_instance: ExecutorInstanceId,
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
) -> Result<AdmissionCapture, GiwriError> {
    let admission = |message: String| {
        GiwriError::from(ExecError::new(
            anchored.path().display().to_string(),
            ExecErrorKind::GraphInstanceAdmission(message),
        ))
    };

    // The held root, not the pathname it was opened by. The configuration this
    // admission enforces was read *through* this anchor, and the substrate the
    // observation lands in was opened with it confirmed on both sides, so
    // walking a freshly resolved pathname here would put the one stage that
    // decides what the instance's pinned project state *is* on a different
    // directory than the authority that permitted it.
    let outcome = giwri_engine::capture_at(
        anchored,
        config,
        unmapped,
        crate::provenance::instance_admission_authority(executor_instance, config.project.id),
        content,
        registry,
    )
    // The refusal is matched explicitly rather than folded into the admission
    // message: an admission that could not complete and one an operator's own
    // policy refused are different things to be told, and only the second
    // names a file to edit. The other five stay exactly where they were.
    .map_err(|error| match error {
        giwri_engine::AdmissionCaptureFailure::Capture(error) => admission(error.to_string()),
        refused @ giwri_engine::AdmissionCaptureFailure::UnmappedRefused { .. } => {
            crate::project_resolution::capture_failure(anchored.path(), refused, policy)
        }
    })?;

    Ok(AdmissionCapture {
        observation: outcome.record().id(),
        tree: outcome.tree(),
        warnings: crate::capture_warning_report::host_warnings(outcome.host_warnings()),
    })
}

/// Pins where the loaded Ritual came from and, for a project-relative file,
/// whether the just-completed admission Capture holds the same bytes there.
fn graph_instance_source(
    ritual_path: &Path,
    anchored: &ProjectAnchor,
    admission_tree: ContentDigest,
    source_text: &[u8],
    content: &ContentStore<LocalObjectStore>,
) -> Result<GraphInstanceSource, String> {
    let project_root = std::fs::canonicalize(anchored.path()).map_err(|error| {
        format!("cannot resolve the held project root for source attribution: {error}")
    })?;
    let loaded_path = std::fs::canonicalize(ritual_path).map_err(|error| {
        format!("cannot resolve the loaded Ritual path for source attribution: {error}")
    })?;
    let Ok(relative) = loaded_path.strip_prefix(&project_root) else {
        return Ok(GraphInstanceSource::ExternalLocalPath(
            ritual_path.to_path_buf(),
        ));
    };
    let relative = relative.to_str().ok_or_else(|| {
        "project-relative Ritual path is not UTF-8 and cannot be a portable LogicalPath".to_owned()
    })?;
    let path = giwri_domain::LogicalPath::new(relative).map_err(|error| {
        format!("project-relative Ritual path is not a valid LogicalPath: {error}")
    })?;

    let captured = content
        .resolve_path(&admission_tree, &path)
        .map_err(|error| error.to_string())?;
    let (captured_kind, captured_value, matches_loaded_text) = match captured {
        Some(entry) => {
            let kind = entry.kind();
            let matches = if matches!(kind, TreeEntryKind::File | TreeEntryKind::ExecutableFile) {
                let bytes = content
                    .load(entry.child())
                    .map_err(|error| error.to_string())?;
                Some(bytes == source_text)
            } else {
                None
            };
            (Some(kind), Some(*entry.child()), matches)
        }
        None => (None, None, None),
    };
    Ok(GraphInstanceSource::ProjectRelative {
        path,
        captured_kind,
        captured_value,
        matches_loaded_text,
    })
}

/// A consumer activated for a value its producer never produced.
///
/// One spelling for both source classes, because they are one fact: routing
/// activated this consumer for a producer that reached a disposition producing
/// nothing, and the difference between "did not resolve" and "did not complete
/// its Capture" is which map was empty rather than which kind of trouble it is.
fn unavailable(location: &str, producer: &Name, slot: &Name, instead: &'static str) -> ExecError {
    ExecError::new(
        location.to_owned(),
        ExecErrorKind::UnavailableSourceValue {
            producer: producer.as_str().to_owned(),
            slot: slot.as_str().to_owned(),
            instead: instead.to_owned(),
        },
    )
}

/// One boundary Capture Activation's completed observation, as the decider
/// supplies it to a consumer.
///
/// This is a second producer map beside [`Engine::resolutions`] rather than a
/// second kind of resolution: a boundary Activation mints no
/// [`ActivationResolution`], because that record's `basis` names the Waking
/// that produced the values and a boundary Activation has none. The recorded
/// Capture observation *is* the fact that resolved the slot, and it is what
/// dataflow routes by.
#[derive(Debug, Clone)]
struct BoundaryCapture {
    observation: RecordId,
    record: giwri_engine::CaptureRecord,
    tree: ContentDigest,
}

/// Composes the settled dataflow, reuse, and Waking machinery into one
/// [`ActivationDecider`] over a validated graph.
struct Engine<'engine, 'ev, S: Sandbox> {
    graph: &'engine ValidatedRitual,
    executor: std::sync::Arc<Executor<'engine, LocalObjectStore, DurableRecordRegistry, S>>,
    continuation: ExecutionContinuationId,
    continuation_record: &'engine ExecutionContinuationRecord,
    invocation_values: &'engine InvocationValues,
    invocation_record: Option<&'engine InvocationValuesRecord>,
    graph_instance: RecordId,
    graph_instance_record: &'engine GraphInstanceRecord,
    /// Original Activation records already admitted on the selected lineage.
    /// They retain their identities/origins but are not re-admitted under the
    /// new child continuation.
    prior_activations: std::collections::BTreeSet<ActivationId>,
    /// The authoritative input set used by the selected branch's latest
    /// observed attempt of each unresolved Activation.
    prior_inputs: BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
    /// Retry coordinates immediately following the latest branch-local
    /// Waking, when the unresolved Activation has a retryable attempt.
    retry_coordinates: BTreeMap<ActivationId, giwri_engine::AttemptCoordinates>,
    /// Legacy name projection retained for acyclic resume/report composition.
    resolutions: BTreeMap<Name, ActivationResolution>,
    /// Authoritative fresh output values, keyed by the Activation that
    /// produced them so repeated Summons cannot borrow another visit's data.
    activation_resolutions: BTreeMap<ActivationId, ActivationResolution>,
    activation_by_summon_scope: BTreeMap<(Name, Option<[u8; 16]>), ActivationId>,
    scoped_prior_activations: BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    recorded_loop_visits: Vec<LoopVisitRecord>,
    prior_next_loop_visits: BTreeMap<ActivationId, LoopVisitRecord>,
    activation_records: BTreeMap<ActivationId, ActivationRecord>,
    activation_visits: BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    activation_fork_roots: HashMap<ActivationId, Option<RecordId>>,
    route_sources: BTreeMap<ActivationId, RouteSourceFacts>,
    /// Finalized decisions inherited from the selected parent branch.
    prior_route_targets: BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
    route_decisions_by_activation: BTreeMap<ActivationId, RouteDecisionRecord>,
    obligations_by_source_and_target: BTreeMap<(ActivationId, Name), RecordId>,
    obligation_cohorts: HashMap<RecordId, Option<RecordId>>,
    /// The fork-created obligation that identifies this branch, even as
    /// single-edge decisions replace the immediate obligation along its path.
    obligation_fork_roots: HashMap<RecordId, Option<RecordId>>,
    /// What each completed boundary Capture Activation observed, by Summon.
    captures: BTreeMap<Name, BoundaryCapture>,
    content: &'engine ContentStore<LocalObjectStore>,
    registry: &'engine DurableRecordRegistry,
    /// The mutable project root every boundary crossing is anchored at.
    ///
    /// Holding it here is the executor-bound law of
    /// `docs/boundary-summon-semantics.md` §5 in its strongest available form:
    /// a boundary Summon's source and destination are project-relative
    /// `CapturePattern`s, which cannot name anything outside this root, so a
    /// boundary Activation is not merely *stamped* with an executor identity —
    /// it has no expressible target other than the filesystem this engine
    /// process is running on.
    project_root: &'engine Path,
    /// The one held resolution of [`Engine::project_root`], opened before the
    /// configuration was read and kept for the whole run.
    ///
    /// Every boundary crossing in this instance is anchored to *this*
    /// descriptor rather than to a pathname each crossing resolves for itself.
    /// A run is a sequence of observations that are only one project's history
    /// if they all describe one project, and the admission Capture, the
    /// configuration that authorized it, and every explicit Capture that comes
    /// later are bound together by holding the root open across all of them.
    anchor: &'engine ProjectAnchor,
    /// The project's `[capture]` grant, read once at admission. An explicit
    /// Capture Summon refines it and can never widen it.
    config: &'engine ProjectConfig,
    /// The expansion tier a Publish reads its source bytes through. It sits
    /// beneath the *source* project's engine-private root, never beneath a
    /// destination.
    cache: &'engine MaterializationCache,
    /// The execution environment that physically performs every boundary
    /// crossing of this run.
    executor_instance: ExecutorInstanceId,
    /// The instance-initial project state, pinned once at admission.
    admission: AdmissionCapture,
    events: Option<&'ev mut dyn Write>,
    /// Bound on physical Awakening operations in one coordinator batch.
    max_in_flight: usize,
    completion_sender: Sender<WorkerCompletion>,
    completion_receiver: Receiver<WorkerCompletion>,
    pending_workers: usize,
    /// The live never-launched reason per Summon, kept for the operator
    /// report. See [`AwakenVisit::diagnostic`] — annotation, never authority.
    diagnostics: BTreeMap<Name, String>,
    /// What each boundary Activation did at the mutable filesystem, kept for
    /// the operator report. The recorded crossing is the authority; this is
    /// what the run still held when it finished.
    boundaries: BTreeMap<Name, BoundaryProgress>,
}

/// The exact settled facts a route decision may inspect for one Activation.
#[derive(Clone)]
struct RouteSourceFacts {
    fate: ActivationFate,
    disposition: Disposition,
    classification: Option<TerminalClassification>,
    waking_result: Option<WakingResultRoutingFacts>,
    input_conflict: Option<RecordId>,
}

struct PreparedRouteFacts {
    semantic_values: BTreeMap<SemanticValueSource, CanonicalJson>,
    evaluated_facts: std::collections::BTreeSet<EvaluatedRouteFact>,
    uses_waking_result: bool,
    uses_own_output: bool,
}

fn route_fact_inputs<'a>(
    source: &'a RouteSourceFacts,
    own_output: Option<&'a SuccessfulJsonOutput>,
    semantic_values: &'a BTreeMap<SemanticValueSource, CanonicalJson>,
) -> RouteFactInputs<'a> {
    source.classification.as_ref().map_or_else(
        || {
            RouteFactInputs::from_disposition(
                source.disposition,
                source.waking_result.as_ref(),
                own_output,
                semantic_values,
            )
        },
        |classification| {
            RouteFactInputs::new(
                classification,
                source.waking_result.as_ref(),
                own_output,
                semantic_values,
            )
        },
    )
}

/// What one boundary Activation actually did at the mutable filesystem, for
/// the operator-facing report and the `--events` stream.
///
/// `created` is a count rather than the paths themselves because the paths are
/// already exact in the recorded `PublishAttempt`; what a stream consumer needs
/// is the anchor and the magnitude. `ambiguous` is carried beside the
/// disposition rather than derived from it, so a consumer never has to know
/// which disposition keyword means "the destination may have moved".
#[derive(Debug, Clone, Copy)]
struct BoundaryProgress {
    created: usize,
    ambiguous: bool,
}

impl BoundaryProgress {
    /// The progress of a crossing that established nothing: refused before
    /// touching the filesystem, or one that produced no immutable value to
    /// route on. Named rather than written out at each of its call sites,
    /// which used to state `created: 0, ambiguous: false` as though they were
    /// three independent facts rather than one recurring one.
    const NONE: Self = Self {
        created: 0,
        ambiguous: false,
    };
}

/// What one engine-side crossing reached, and — when it did not resolve — the
/// detail that has to outlive the process for anyone to say what happened.
///
/// The disposition is what governs the frontier; `failure` is annotation
/// recorded beside it, so a crossing that resolved carries none and a history
/// written before this record family existed still resumes identically.
struct Crossed {
    disposition: Disposition,
    progress: BoundaryProgress,
    failure: Option<CrossingFailure>,
}

impl Crossed {
    /// The crossing every ordinary pre-flight refusal becomes: nothing was
    /// attempted, so nothing was established, and the disposition is
    /// `execution_failed` because there is no uncertain external mutation for
    /// it to be ambiguous about.
    ///
    /// Shared by `cross_capture`'s pre-flight refusals, the displaced-root
    /// refusal, and a Publish whose source value never came into existence —
    /// three call sites that used to write out the same `Crossed` shape by
    /// hand, which is exactly the kind of duplication that drifts.
    fn execution_failed(location: String, refusal: String) -> Self {
        Self {
            disposition: Disposition::ExecutionFailed,
            progress: BoundaryProgress::NONE,
            failure: Some(CrossingFailure {
                location,
                refusal,
                established: Vec::new(),
            }),
        }
    }
}

/// One crossing's durable failure detail, before it is given an identity and a
/// provenance envelope.
///
/// The crossing itself is not stated here: the dispatcher knows which of the
/// two it dispatched, and a crosser that restated it would be a second place
/// for the two to disagree.
struct CrossingFailure {
    /// The authored source pattern or destination path it was aimed at.
    location: String,
    /// The refusal, as it was reported to the operator.
    refusal: String,
    /// Every destination path established before the crossing stopped —
    /// `docs/boundary-summon-semantics.md` §6's progress facts, and empty for
    /// every crossing that established nothing.
    established: Vec<std::path::PathBuf>,
}

/// What one Activation's decision reached, and what stood behind it.
#[derive(Debug)]
struct Decided {
    disposition: Disposition,
    /// The Waking the Activation was attempted under — absent for an input
    /// conflict, which is decided before any Waking exists, and for every
    /// boundary Activation, which creates none at all.
    waking: Option<giwri_domain::WakingId>,
    /// Present exactly when this was a boundary Activation.
    boundary: Option<BoundaryProgress>,
}

struct WorkerCompletion {
    summon: Name,
    activation: ActivationId,
    outcome: Result<giwri_engine::ActivationOutcome, ExecError>,
}

enum PreparedDecision {
    Immediate(Decided),
    Execute {
        name: Name,
        activation: ActivationId,
        plan: Box<ActivationPlan>,
    },
}

fn bounded_parallel_map<T, O, F>(items: &[T], limit: usize, map: F) -> Result<Vec<O>, ()>
where
    T: Sync,
    O: Send,
    F: Fn(&T) -> O + Sync,
{
    let limit = limit.clamp(1, 64);
    let mut outputs = Vec::with_capacity(items.len());
    for chunk in items.chunks(limit) {
        let batch = std::thread::scope(|scope| {
            let handles = chunk
                .iter()
                .map(|item| scope.spawn(|| map(item)))
                .collect::<Vec<_>>();
            let mut outputs = Vec::with_capacity(handles.len());
            let mut panicked = false;
            for handle in handles {
                match handle.join() {
                    Ok(output) => outputs.push(output),
                    Err(_) => panicked = true,
                }
            }
            if panicked { Err(()) } else { Ok(outputs) }
        })?;
        outputs.extend(batch);
    }
    Ok(outputs)
}

/// One immutable value a declared slot reference resolved to.
#[derive(Debug)]
struct Supplied {
    source: ValueSource,
    provenance: RecordId,
    value: ImmutableValue,
}

/// A semantic JSON value has its own digest domain, but the execution view is
/// a filesystem tree. Project its already-canonical bytes into an ordinary
/// file while the source slot and its resolution record retain the typed JSON
/// identity. Repeated projections converge on the same file-content digest.
fn json_file_projection<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    digest: ContentDigest,
) -> StoreResult<ImmutableValue> {
    assert_eq!(digest.domain(), DigestDomain::JsonValue);
    let bytes = content.load(&digest)?;
    let file = content
        .preserve(DigestDomain::FileContent, &bytes)?
        .digest();
    Ok(ImmutableValue::json_file(file, digest)
        .expect("the input is a JSON digest and preserving file content returns a file digest"))
}

fn semantic_visit_route_value<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    source: &SemanticValueSource,
    visit: &giwri_engine::LoopVisitRecord,
    carries: &BTreeMap<Name, giwri_grammar::CarryDeclaration>,
) -> Result<CanonicalJson, ExecError> {
    let bytes = match source {
        SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(name)) => {
            let Some(carry) = visit.carries().iter().find(|carry| carry.name() == name) else {
                return Err(ExecError::new(
                    "ritual.route",
                    ExecErrorKind::InputResolution(format!(
                        "visit value '{source}' is unavailable"
                    )),
                ));
            };
            if carry.value().domain() != DigestDomain::JsonValue {
                return Err(ExecError::new(
                    "ritual.route",
                    ExecErrorKind::InputResolution(format!(
                        "visit carry '{name}' is not a semantic JSON value"
                    )),
                ));
            }
            content.load(&carry.value()).map_err(|error| {
                ExecError::new(
                    "ritual.route",
                    ExecErrorKind::ExecutionProvenance(error.to_string()),
                )
            })?
        }
        SemanticValueSource::Visit(giwri_grammar::VisitValue::Number) => CanonicalJson::integer(
            i32::try_from(visit.ordinal())
                .expect("bounded visit ordinals fit canonical JSON integers"),
        )
        .to_canonical_bytes(),
        SemanticValueSource::Visit(giwri_grammar::VisitValue::MaxVisits) => CanonicalJson::integer(
            i32::try_from(visit.budget())
                .expect("bounded visit budgets fit canonical JSON integers"),
        )
        .to_canonical_bytes(),
        _ => {
            return Err(ExecError::new(
                "ritual.route",
                ExecErrorKind::InputResolution(format!("'{source}' is not a visit-scoped value")),
            ));
        }
    };
    let value = CanonicalJson::parse(&bytes).map_err(|error| {
        ExecError::new(
            "ritual.route",
            ExecErrorKind::ExecutionProvenance(error.to_string()),
        )
    })?;
    if let SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(name)) = source
        && let Some(shape) = carries.get(name).and_then(|carry| carry.shape.as_ref())
    {
        shape.validate(&value).map_err(|error| {
            ExecError::new(
                "ritual.route",
                ExecErrorKind::InputResolution(format!(
                    "visit carry '{name}' violates its pinned JSON shape: {error:?}"
                )),
            )
        })?;
    }
    Ok(value)
}

impl<S: Sandbox> Engine<'_, '_, S> {
    fn activation_scope_key(&self, activation: ActivationId) -> Option<[u8; 16]> {
        self.activation_visits
            .get(&activation)
            .map(|visit| *visit.id().as_uuid().as_bytes())
    }

    fn resolution_for_source(
        &self,
        producer: &Name,
        scope: Option<[u8; 16]>,
    ) -> Option<&ActivationResolution> {
        let exact = self
            .activation_by_summon_scope
            .get(&(producer.clone(), scope));
        if let Some(activation) = exact {
            return self.activation_resolutions.get(activation).or_else(|| {
                self.prior_activations
                    .contains(activation)
                    .then(|| self.resolutions.get(producer))
                    .flatten()
            });
        }
        if scope.is_some()
            && let Some(activation) = self
                .activation_by_summon_scope
                .get(&(producer.clone(), None))
        {
            return self.activation_resolutions.get(activation).or_else(|| {
                self.prior_activations
                    .contains(activation)
                    .then(|| self.resolutions.get(producer))
                    .flatten()
            });
        }
        None
    }

    fn first_loop_budget(&self, entry: &Name) -> Result<u32, ExecError> {
        let summon = self
            .graph
            .ritual()
            .summons
            .get(entry)
            .expect("the inferred cycle entry is a declared Summon");
        let budget_argument = &summon
            .max_visits
            .as_ref()
            .expect("the inferred cycle entry declares max_visits")
            .argument;
        let budget_value = self.invocation_values.get(budget_argument).ok_or_else(|| {
            ExecError::new(
                format!("ritual.summon.{entry}.max_visits"),
                ExecErrorKind::InputResolution(format!(
                    "the admitted invocation has no value for '{budget_argument}'"
                )),
            )
        })?;
        let budget_json =
            CanonicalJson::parse(budget_value.canonical_bytes()).map_err(|error| {
                ExecError::new(
                    format!("ritual.summon.{entry}.max_visits"),
                    ExecErrorKind::ExecutionProvenance(error.to_string()),
                )
            })?;
        budget_json
            .integral()
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| {
                ExecError::new(
                    format!("ritual.summon.{entry}.max_visits"),
                    ExecErrorKind::InputResolution(
                        "the admitted recurrence budget is not a positive integer".to_owned(),
                    ),
                )
            })
    }

    fn first_loop_carries(&self, entry: &Name) -> Result<Vec<LoopCarryValueReference>, ExecError> {
        let summon = self
            .graph
            .ritual()
            .summons
            .get(entry)
            .expect("the inferred cycle entry is a declared Summon");
        let mut carries = Vec::with_capacity(summon.carry.len());
        for (carry_name, declaration) in &summon.carry {
            let (value, origin) = match &declaration.first {
                SemanticValueSource::Invocation(argument) => {
                    let value = self.invocation_values.get(argument).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{entry}.carry.{carry_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "the admitted invocation has no value for '{argument}'"
                            )),
                        )
                    })?;
                    let invocation_record = self.invocation_record.ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{entry}.carry.{carry_name}"),
                            ExecErrorKind::ExecutionProvenance(
                                "the first carry has no pinned InvocationValues record".to_owned(),
                            ),
                        )
                    })?;
                    (
                        value.digest(),
                        LoopCarryValueOrigin::InvocationArgument {
                            invocation_values: invocation_record.id(),
                            argument: argument.clone(),
                        },
                    )
                }
                SemanticValueSource::Resolution(reference)
                    if reference.producer.as_str() == "project"
                        && reference.slot.as_str() == "capture" =>
                {
                    (
                        self.admission.tree,
                        LoopCarryValueOrigin::ProjectCapture {
                            graph_instance: self.graph_instance,
                            capture: self.admission.observation,
                        },
                    )
                }
                _ => {
                    return Err(ExecError::new(
                        format!("ritual.summon.{entry}.carry.{carry_name}"),
                        ExecErrorKind::UnsupportedExecution(
                            "the first carry source is not an invocation value or project.capture"
                                .to_owned(),
                        ),
                    ));
                }
            };
            carries.push(LoopCarryValueReference::new(
                carry_name.clone(),
                value,
                LoopCarryOrigin::first(origin),
            ));
        }
        Ok(carries)
    }

    fn admit_first_loop_visit(&mut self, entry: &Name) -> Result<LoopVisitRecord, ExecError> {
        let budget = self.first_loop_budget(entry)?;
        let carries = self.first_loop_carries(entry)?;
        let visit = LoopVisitRecord::first(
            RecordId::generate(RecordKind::LoopVisit),
            self.graph_instance_record,
            self.continuation_record,
            entry.clone(),
            budget,
            carries,
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{entry}"),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        record_loop_visit(self.content, self.registry, &visit).map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{entry}"),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        Ok(visit)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "this is the complete typed projection from authored route predicates to the immutable selectors that explain their evaluation"
    )]
    fn prepare_route_facts(
        &self,
        name: &Name,
        route_source: &RouteSourceFacts,
        rules: &giwri_grammar::RouteRules,
        visit: Option<&giwri_engine::LoopVisitRecord>,
    ) -> Result<PreparedRouteFacts, ExecError> {
        let mut semantic_values = BTreeMap::new();
        let mut evaluated_facts =
            std::collections::BTreeSet::from([EvaluatedRouteFact::Disposition {
                fate: route_source.fate.id(),
            }]);
        let mut uses_waking_result = false;
        let mut uses_own_output = false;
        for rule in &rules.0 {
            match &rule.when {
                RouteWhen::Output { path, .. }
                    if route_source.disposition == Disposition::Resolved =>
                {
                    uses_own_output = true;
                    evaluated_facts.insert(EvaluatedRouteFact::Value(
                        RouteValueSelector::Resolution {
                            resolution: route_source.fate.id(),
                            slot: path.slot.clone(),
                            fields: path.fields.clone(),
                        },
                    ));
                }
                RouteWhen::Classified { disposition, test }
                    if *disposition == route_source.disposition =>
                {
                    match test {
                        ClassifiedTest::Value { source, .. } => {
                            let selector = match &source.source {
                                SemanticValueSource::Invocation(argument) => {
                                    let record = self.invocation_record.ok_or_else(|| {
                                        ExecError::new(
                                            "ritual.route",
                                            ExecErrorKind::UnsupportedExecution(
                                                "invocation route values have no durable InvocationValues record".to_owned(),
                                            ),
                                        )
                                    })?;
                                    RouteValueSelector::Invocation {
                                        invocation_values: record.id(),
                                        argument: argument.clone(),
                                        fields: source.fields.clone(),
                                    }
                                }
                                SemanticValueSource::Resolution(reference) => {
                                    let resolution = self.resolution_for_source(
                                        &reference.producer,
                                        visit.map(|visit| *visit.id().as_uuid().as_bytes()),
                                    ).ok_or_else(|| {
                                        ExecError::new(
                                            "ritual.route",
                                            ExecErrorKind::UnsupportedExecution(format!(
                                                "route source '{}' has no successful ActivationResolution",
                                                reference.producer
                                            )),
                                        )
                                    })?;
                                    RouteValueSelector::Resolution {
                                        resolution: resolution.id(),
                                        slot: reference.slot.clone(),
                                        fields: source.fields.clone(),
                                    }
                                }
                                SemanticValueSource::Visit(value) => {
                                    let visit = visit.ok_or_else(|| {
                                        ExecError::new(
                                            format!("ritual.route.{name}"),
                                            ExecErrorKind::InputResolution(format!(
                                                "route value '{}' has no bounded-cycle visit scope",
                                                source.source
                                            )),
                                        )
                                    })?;
                                    let value = match value {
                                        giwri_grammar::VisitValue::Carry(name) => {
                                            giwri_engine::VisitValueSelector::Carry(name.clone())
                                        }
                                        giwri_grammar::VisitValue::Number => {
                                            giwri_engine::VisitValueSelector::Number
                                        }
                                        giwri_grammar::VisitValue::MaxVisits => {
                                            giwri_engine::VisitValueSelector::MaxVisits
                                        }
                                    };
                                    RouteValueSelector::Visit {
                                        visit: visit.id(),
                                        value,
                                        fields: source.fields.clone(),
                                    }
                                }
                            };
                            semantic_values.insert(
                                source.source.clone(),
                                self.semantic_route_value(&source.source, visit)?,
                            );
                            evaluated_facts.insert(EvaluatedRouteFact::Value(selector));
                        }
                        ClassifiedTest::Detail(detail) => {
                            let source = if let Some(result) = &route_source.waking_result {
                                uses_waking_result = true;
                                result.id()
                            } else if let Some(conflict) = route_source.input_conflict {
                                conflict
                            } else if route_source.disposition == Disposition::Skipped {
                                route_source.fate.id()
                            } else {
                                return Err(ExecError::new(
                                    format!("ritual.summon.{name}"),
                                    ExecErrorKind::UnsupportedExecution(
                                        "the matched terminal detail has no typed source record"
                                            .to_owned(),
                                    ),
                                ));
                            };
                            let member = detail.evidence.as_ref().map(|evidence| match evidence {
                                RouteDetailEvidence::ExitCode(_) => {
                                    RouteDetailEvidenceMember::ExitCode
                                }
                                RouteDetailEvidence::Signal(_) => RouteDetailEvidenceMember::Signal,
                                RouteDetailEvidence::Slot(_) => RouteDetailEvidenceMember::Slot,
                            });
                            evaluated_facts
                                .insert(EvaluatedRouteFact::TerminalDetail { source, member });
                        }
                        ClassifiedTest::Attempt(_) => {
                            let result = route_source.waking_result.as_ref().ok_or_else(|| {
                                ExecError::new(
                                    format!("ritual.summon.{name}"),
                                    ExecErrorKind::UnsupportedExecution(
                                        "attempt routing requires a governing WakingResult"
                                            .to_owned(),
                                    ),
                                )
                            })?;
                            uses_waking_result = true;
                            evaluated_facts.insert(EvaluatedRouteFact::Attempt {
                                waking_result: result.id(),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(PreparedRouteFacts {
            semantic_values,
            evaluated_facts,
            uses_waking_result,
            uses_own_output,
        })
    }

    fn successful_route_output(
        &self,
        name: &Name,
        route_source: &RouteSourceFacts,
    ) -> Result<Option<SuccessfulJsonOutput>, ExecError> {
        let Some(resolution) = route_source.fate.resolution() else {
            return Ok(None);
        };
        let summon = &self.graph.ritual().summons[name];
        let mut slots = BTreeMap::new();
        for candidate in resolution.slots() {
            if summon
                .slots
                .get(candidate.slot())
                .is_some_and(|slot| slot.kind == SlotKind::Json)
            {
                let bytes = self.content.load(&candidate.value()).map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?;
                let value = CanonicalJson::parse(&bytes).map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?;
                slots.insert(candidate.slot().clone(), value);
            }
        }
        Ok(Some(SuccessfulJsonOutput::new(slots)))
    }

    fn activation_cohort(
        &self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Option<RecordId>, ExecError> {
        // A join consumes the distinct branch tokens it required. Its
        // successor must not continue carrying the cohort that has now been
        // closed, even though all incoming obligations name that same cohort.
        if self.activation_fork_root(summon, activation)?.is_none() {
            return Ok(None);
        }
        let record = self.activation_records.get(&activation).ok_or_else(|| {
            ExecError::new(
                format!("ritual.summon.{summon}"),
                ExecErrorKind::ExecutionProvenance(
                    "the Activation has no retained record for its incoming path scope".to_owned(),
                ),
            )
        })?;
        let mut cohort = None;
        let mut saw_obligation = false;
        for obligation in record.obligations() {
            let current = self.obligation_cohorts.get(obligation).ok_or_else(|| {
                ExecError::new(
                    format!("ritual.summon.{summon}"),
                    ExecErrorKind::ExecutionProvenance(format!(
                        "incoming EdgeObligation {obligation} has no recorded cohort projection"
                    )),
                )
            })?;
            if saw_obligation && cohort != *current {
                return Err(ExecError::new(
                    format!("ritual.summon.{summon}"),
                    ExecErrorKind::ExecutionProvenance(
                        "incoming path obligations disagree about their fork cohort".to_owned(),
                    ),
                ));
            }
            cohort = *current;
            saw_obligation = true;
        }
        Ok(cohort)
    }

    fn activation_fork_root(
        &self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Option<RecordId>, ExecError> {
        if let Some(root) = self.activation_fork_roots.get(&activation) {
            return Ok(*root);
        }
        let record = self.activation_records.get(&activation).ok_or_else(|| {
            ExecError::new(
                format!("ritual.summon.{summon}"),
                ExecErrorKind::ExecutionProvenance(
                    "the Activation has no retained record for its incoming path identity"
                        .to_owned(),
                ),
            )
        })?;
        let mut root = None;
        let mut saw_obligation = false;
        for obligation in record.obligations() {
            let current = self.obligation_fork_roots.get(obligation).ok_or_else(|| {
                ExecError::new(
                    format!("ritual.summon.{summon}"),
                    ExecErrorKind::ExecutionProvenance(format!(
                        "incoming EdgeObligation {obligation} has no recorded fork-path projection"
                    )),
                )
            })?;
            if saw_obligation && root != *current {
                // A structured join consumes all branch tokens. Its outgoing
                // path is no longer a member of the fork it just joined.
                return Ok(None);
            }
            root = *current;
            saw_obligation = true;
        }
        Ok(root)
    }

    fn project_activation_fork_root(
        &self,
        context: &giwri_engine::ActivationContext,
    ) -> Option<RecordId> {
        let giwri_engine::ActivationOrigin::IncomingEdges(edges) = context.origin() else {
            return None;
        };
        let mut roots = Vec::with_capacity(edges.len());
        for edge in edges {
            let Some(source) = edge.source_activation() else {
                roots.push(None);
                continue;
            };
            let root = if edge.activated() {
                self.obligations_by_source_and_target
                    .get(&(source, context.summon().clone()))
                    .and_then(|obligation| self.obligation_fork_roots.get(obligation))
                    .copied()
                    .flatten()
            } else {
                self.activation_fork_roots.get(&source).copied().flatten()
            };
            roots.push(root);
        }
        let first = roots.first().copied().flatten()?;
        roots
            .iter()
            .all(|root| *root == Some(first))
            .then_some(first)
    }

    fn eligible_join_decision(
        &self,
        context: &giwri_engine::ActivationContext,
        activation: &ActivationRecord,
    ) -> Result<Option<JoinDecisionRecord>, ExecError> {
        let giwri_engine::ActivationOrigin::IncomingEdges(edges) = context.origin() else {
            return Ok(None);
        };
        if edges.len() < 2 || edges.iter().any(|edge| !edge.activated()) {
            return Ok(None);
        }
        let present_obligations = edges
            .iter()
            .filter(|edge| {
                edge.source_activation().is_some_and(|source_activation| {
                    self.obligations_by_source_and_target
                        .contains_key(&(source_activation, context.summon().clone()))
                })
            })
            .count();
        if present_obligations == 0 {
            // Legacy acyclic policy traversal does not create path
            // obligations. It is not an obligation-backed structured fork,
            // and therefore has no JoinDecision in this protocol.
            return Ok(None);
        }
        if present_obligations != edges.len() {
            return Err(ExecError::new(
                format!("ritual.summon.{}", context.summon()),
                ExecErrorKind::ExecutionProvenance(
                    "an eligible structured join has a partial admitted obligation set".to_owned(),
                ),
            ));
        }
        let join_obligations: Vec<_> = edges
            .iter()
            .filter_map(|edge| {
                edge.source_activation().and_then(|source_activation| {
                    self.obligations_by_source_and_target
                        .get(&(source_activation, context.summon().clone()))
                        .copied()
                })
            })
            .collect();
        let cohorts: Vec<_> = join_obligations
            .iter()
            .map(|obligation| self.obligation_cohorts.get(obligation).copied().flatten())
            .collect();
        if cohorts.iter().all(Option::is_none) {
            // Multiple predecessors alone are not a structured fork. The
            // durable join protocol applies only when one route decision
            // explicitly opened a common cohort.
            return Ok(None);
        }
        if cohorts.iter().any(Option::is_none)
            || cohorts
                .iter()
                .flatten()
                .any(|cohort| Some(*cohort) != cohorts.first().copied().flatten())
        {
            return Err(ExecError::new(
                format!("ritual.summon.{}", context.summon()),
                ExecErrorKind::ExecutionProvenance(
                    "an eligible structured join has inconsistent fork cohorts".to_owned(),
                ),
            ));
        }

        let scope = context
            .loop_visit()
            .map(|visit| *visit.id().as_uuid().as_bytes());
        let mut cohort = None;
        let mut branches = Vec::with_capacity(edges.len());
        for edge in edges {
            let (branch_cohort, branch) = self.eligible_join_branch(context, edge, scope)?;
            if cohort.is_some_and(|cohort| cohort != branch_cohort) {
                return Err(ExecError::new(
                    format!("ritual.summon.{}", context.summon()),
                    ExecErrorKind::ExecutionProvenance(
                        "eligible join edges belong to different fork cohorts".to_owned(),
                    ),
                ));
            }
            cohort = Some(branch_cohort);
            branches.push(branch);
        }
        branches.sort_by_key(|branch| branch.fork_obligation().to_string());
        let cohort = cohort.expect("an eligible join has at least two incoming edges");
        let decision = JoinDecisionRecord::new(
            RecordId::generate(RecordKind::JoinDecision),
            self.continuation_record,
            context.summon().clone(),
            cohort,
            context.loop_visit().map(LoopVisitRecord::id),
            branches,
            JoinDecisionOutcome::Eligible {
                activation: activation.activation_id(),
            },
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{}", context.summon()),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        Ok(Some(decision))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the skipped-join record and its blocked-path closures are one causal projection"
    )]
    fn skipped_join_decision(
        &self,
        context: &giwri_engine::ActivationContext,
    ) -> Result<Option<(JoinDecisionRecord, Vec<TerminalOccurrenceRecord>)>, ExecError> {
        let giwri_engine::ActivationOrigin::IncomingEdges(edges) = context.origin() else {
            return Ok(None);
        };
        if edges.len() < 2
            || edges
                .iter()
                .all(giwri_engine::ActivationEdgeOrigin::activated)
        {
            return Ok(None);
        }
        let location = format!("ritual.summon.{}", context.summon());
        let mut projections = Vec::with_capacity(edges.len());
        let mut cohort = None;
        for edge in edges {
            let source_activation = edge.source_activation().ok_or_else(|| {
                ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "a structured join edge has no source Activation".to_owned(),
                    ),
                )
            })?;
            let root = self
                .activation_fork_roots
                .get(&source_activation)
                .copied()
                .flatten();
            let Some(root) = root else {
                if projections.is_empty()
                    && edges.iter().all(|candidate| {
                        candidate.source_activation().is_some_and(|activation| {
                            self.activation_fork_roots
                                .get(&activation)
                                .is_none_or(Option::is_none)
                        })
                    })
                {
                    return Ok(None);
                }
                return Err(ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "a skipped structured join has a branch without a fork path token"
                            .to_owned(),
                    ),
                ));
            };
            let branch_cohort = self
                .obligation_cohorts
                .get(&root)
                .copied()
                .flatten()
                .ok_or_else(|| {
                    ExecError::new(
                        &location,
                        ExecErrorKind::ExecutionProvenance(
                            "a skipped join branch root has no fork cohort".to_owned(),
                        ),
                    )
                })?;
            if cohort.is_some_and(|cohort| cohort != branch_cohort) {
                return Err(ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "a skipped join combines different fork cohorts".to_owned(),
                    ),
                ));
            }
            cohort = Some(branch_cohort);
            let join_obligation = if edge.activated() {
                let obligation = self
                    .obligations_by_source_and_target
                    .get(&(source_activation, context.summon().clone()))
                    .copied()
                    .ok_or_else(|| {
                        ExecError::new(
                            &location,
                            ExecErrorKind::ExecutionProvenance(
                                "an activated join edge has no admitted EdgeObligation".to_owned(),
                            ),
                        )
                    })?;
                if self
                    .obligation_fork_roots
                    .get(&obligation)
                    .copied()
                    .flatten()
                    != Some(root)
                {
                    return Err(ExecError::new(
                        &location,
                        ExecErrorKind::ExecutionProvenance(
                            "a join-edge obligation does not preserve its fork path token"
                                .to_owned(),
                        ),
                    ));
                }
                Some(obligation)
            } else {
                None
            };
            let closure = if edge.activated() {
                None
            } else {
                Some(self.join_branch_closure(
                    &location,
                    edge.producer(),
                    source_activation,
                    context.summon(),
                )?)
            };
            projections.push((root, edge.producer().clone(), join_obligation, closure));
        }
        let Some(closed_root) = projections
            .iter()
            .find_map(|(root, _, _, closure)| closure.map(|_| *root))
        else {
            return Ok(None);
        };
        let mut branches = Vec::with_capacity(projections.len());
        let mut blocked_paths = Vec::new();
        let mut occurrences = Vec::new();
        let decision_id = RecordId::generate(RecordKind::JoinDecision);
        for (root, expected_source, join_obligation, closure) in projections {
            if let Some(cause) = closure {
                branches.push(JoinRequiredBranch::closed(
                    root,
                    expected_source,
                    None,
                    cause,
                ));
            } else if let Some(join_obligation) = join_obligation {
                branches.push(JoinRequiredBranch::blocked(
                    root,
                    expected_source,
                    Some(join_obligation),
                    closed_root,
                ));
                blocked_paths.push(root);
                occurrences.push(
                    TerminalOccurrenceRecord::new(
                        RecordId::generate(RecordKind::TerminalOccurrence),
                        self.continuation_record,
                        TerminalOccurrencePath::Obligation {
                            obligation: join_obligation,
                        },
                        TerminalOccurrenceCause::BlockedJoin {
                            decision: decision_id,
                            blocked_path: join_obligation,
                        },
                        context.loop_visit().map(LoopVisitRecord::id),
                        cohort,
                        TerminalOccurrenceCategory::Blocked,
                    )
                    .map_err(|error| {
                        ExecError::new(
                            &location,
                            ExecErrorKind::ExecutionProvenance(error.to_string()),
                        )
                    })?,
                );
            } else {
                return Err(ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "a join branch is neither closed nor carrying an admitted edge".to_owned(),
                    ),
                ));
            }
        }
        blocked_paths.sort_by_key(ToString::to_string);
        branches.sort_by_key(|branch| branch.fork_obligation().to_string());
        let decision = JoinDecisionRecord::new(
            decision_id,
            self.continuation_record,
            context.summon().clone(),
            cohort.expect("a structured skipped join has branch cohorts"),
            context.loop_visit().map(LoopVisitRecord::id),
            branches,
            JoinDecisionOutcome::Skipped { blocked_paths },
        )
        .map_err(|error| {
            ExecError::new(
                &location,
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        Ok(Some((decision, occurrences)))
    }

    fn join_branch_closure(
        &self,
        location: &str,
        producer: &Name,
        activation: ActivationId,
        join: &Name,
    ) -> Result<giwri_engine::JoinPathClosure, ExecError> {
        if let Some(decision) = self.route_decisions_by_activation.get(&activation) {
            if decision.route_site() != producer || decision.admitted_targets().contains(join) {
                return Err(ExecError::new(
                    location,
                    ExecErrorKind::ExecutionProvenance(
                        "the closing RouteDecision contradicts the inactive join edge".to_owned(),
                    ),
                ));
            }
            return Ok(giwri_engine::JoinPathClosure::RouteDecision {
                decision: decision.id(),
            });
        }
        if let Some(RouteSourceFacts {
            fate: ActivationFate::Terminal(disposition),
            ..
        }) = self.route_sources.get(&activation)
        {
            return Ok(giwri_engine::JoinPathClosure::TerminalDisposition {
                disposition: disposition.id(),
            });
        }
        Err(ExecError::new(
            location,
            ExecErrorKind::ExecutionProvenance(
                "an inactive structured join edge has no causal closure fact".to_owned(),
            ),
        ))
    }

    fn eligible_join_branch(
        &self,
        context: &giwri_engine::ActivationContext,
        edge: &giwri_engine::ActivationEdgeOrigin,
        scope: Option<[u8; 16]>,
    ) -> Result<(RecordId, JoinRequiredBranch), ExecError> {
        let location = format!("ritual.summon.{}", context.summon());
        let source_activation = edge.source_activation().ok_or_else(|| {
            ExecError::new(
                &location,
                ExecErrorKind::ExecutionProvenance(
                    "an eligible join edge has no source Activation".to_owned(),
                ),
            )
        })?;
        let join_obligation = self
            .obligations_by_source_and_target
            .get(&(source_activation, context.summon().clone()))
            .copied()
            .ok_or_else(|| {
                ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "an eligible join edge has no admitted EdgeObligation".to_owned(),
                    ),
                )
            })?;
        let branch_cohort = self
            .obligation_cohorts
            .get(&join_obligation)
            .copied()
            .flatten()
            .ok_or_else(|| {
                ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "an eligible join edge has no fork cohort".to_owned(),
                    ),
                )
            })?;
        let fork_obligation = self
            .obligation_fork_roots
            .get(&join_obligation)
            .copied()
            .flatten()
            .ok_or_else(|| {
                ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(
                        "an eligible join edge has no originating fork obligation".to_owned(),
                    ),
                )
            })?;
        let fate = self
            .route_decisions_by_activation
            .get(&source_activation)
            .map(RouteDecisionRecord::terminal_fate)
            .or_else(|| {
                self.activation_resolutions
                    .get(&source_activation)
                    .or_else(|| self.resolution_for_source(edge.producer(), scope))
                    .map(ActivationResolution::id)
            })
            .filter(|fate| {
                matches!(
                    fate.kind(),
                    RecordKind::ActivationResolution | RecordKind::Capture
                )
            })
            .ok_or_else(|| {
                ExecError::new(
                    &location,
                    ExecErrorKind::ExecutionProvenance(format!(
                        "resolved join producer '{}' has no retained ActivationResolution or Capture fate",
                        edge.producer()
                    )),
                )
            })?;
        Ok((
            branch_cohort,
            JoinRequiredBranch::satisfied(
                fork_obligation,
                edge.producer().clone(),
                join_obligation,
                fate,
            ),
        ))
    }

    fn route_edge_obligations(
        &self,
        source_name: &Name,
        source_activation: ActivationId,
        targets: &[Name],
        decision: RecordId,
        visit: Option<RecordId>,
        inherited_cohort: Option<RecordId>,
    ) -> Result<Vec<EdgeObligationRecord>, ExecError> {
        let mut obligations = Vec::new();
        let cohort = if targets.len() > 1 {
            Some(decision)
        } else {
            inherited_cohort
        };
        for target in targets {
            let edge = self
                .graph
                .edges()
                .iter()
                .find(|edge| edge.producer == *source_name && edge.consumer == *target)
                .expect("static graph validation proves every route target is an edge");
            let target_summon = &self.graph.ritual().summons[target];
            let mut bindings: Vec<EdgeBindingReference> = Vec::new();
            for edge_binding in &edge.bindings {
                let input = target_summon
                    .inputs
                    .iter()
                    .find(|input| {
                        input.target == edge_binding.target
                            && input.access == edge_binding.access
                            && input.source.slot_ref().producer == *source_name
                            && input.source.slot_ref().slot == edge_binding.slot
                    })
                    .ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{target}"),
                            ExecErrorKind::UnsupportedExecution(
                                "the routed edge binding has no matching consumer input".to_owned(),
                            ),
                        )
                    })?;
                bindings.push(
                    self.route_one_input(
                        target,
                        input,
                        self.activation_scope_key(source_activation),
                    )
                    .and_then(|input| {
                        input.edge_binding_reference().map_err(|error| {
                            ExecError::new(
                                format!("ritual.summon.{target}"),
                                ExecErrorKind::ExecutionProvenance(error.to_string()),
                            )
                        })
                    })?,
                );
            }
            obligations.push(
                EdgeObligationRecord::new(
                    RecordId::generate(RecordKind::EdgeObligation),
                    self.continuation_record,
                    EdgeObligationOrigin::RouteDecision { decision },
                    Some(source_name.clone()),
                    target.clone(),
                    visit,
                    cohort,
                    bindings,
                )
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{target}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?,
            );
        }
        Ok(obligations)
    }

    fn semantic_route_value(
        &self,
        source: &SemanticValueSource,
        visit: Option<&giwri_engine::LoopVisitRecord>,
    ) -> Result<CanonicalJson, ExecError> {
        if matches!(source, SemanticValueSource::Visit(_)) {
            let visit = visit.ok_or_else(|| {
                ExecError::new(
                    "ritual.route",
                    ExecErrorKind::InputResolution(format!(
                        "route value '{source}' has no bounded-cycle visit scope"
                    )),
                )
            })?;
            let carries = &self
                .graph
                .ritual()
                .summons
                .get(visit.cycle_entry())
                .expect("the validated cycle entry is a declared Summon")
                .carry;
            return semantic_visit_route_value(self.content, source, visit, carries);
        }
        let bytes = match source {
            SemanticValueSource::Invocation(argument) => self
                .invocation_values
                .get(argument)
                .map(|value| value.canonical_bytes().to_vec()),
            SemanticValueSource::Resolution(reference) => self
                .resolution_for_source(
                    &reference.producer,
                    visit.map(|visit| *visit.id().as_uuid().as_bytes()),
                )
                .and_then(|resolution| resolution.value(&reference.slot))
                .map(|digest| self.content.load(&digest))
                .transpose()
                .map_err(|error| {
                    ExecError::new(
                        "ritual.route",
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?,
            SemanticValueSource::Visit(_) => unreachable!("handled before source resolution"),
        }
        .ok_or_else(|| {
            ExecError::new(
                "ritual.route",
                ExecErrorKind::UnsupportedExecution(format!(
                    "route value source '{source}' is unavailable"
                )),
            )
        })?;
        CanonicalJson::parse(&bytes).map_err(|error| {
            ExecError::new(
                "ritual.route",
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })
    }

    fn route_targets_for(
        &mut self,
        name: &Name,
        activation: ActivationId,
        route_source: &RouteSourceFacts,
    ) -> Result<RouteTargetSelection, ExecError> {
        let policy = self
            .graph
            .policy(name)
            .expect("a declared Summon has an effective policy");
        let rules = policy.route().expect("caller checks this is a route site");
        let visit = self.activation_visits.get(&activation);
        let prepared = self.prepare_route_facts(name, route_source, rules, visit)?;
        let own_output = if prepared.uses_own_output {
            self.successful_route_output(name, route_source)?
        } else {
            None
        };
        let facts = route_fact_inputs(route_source, own_output.as_ref(), &prepared.semantic_values);
        let evaluation = evaluate_route(rules, facts).map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::UnsupportedExecution(error.to_string()),
            )
        })?;
        let matching = evaluation.decision_match(rules).map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::UnsupportedExecution(error.to_string()),
            )
        })?;
        let waking_result = prepared
            .uses_waking_result
            .then(|| {
                route_source
                    .waking_result
                    .as_ref()
                    .map(giwri_engine::WakingResultRoutingFacts::id)
            })
            .flatten();
        if prepared.uses_waking_result != waking_result.is_some() {
            return Err(ExecError::new(
                format!("ritual.summon{name}"),
                ExecErrorKind::UnsupportedExecution(
                    "route facts do not identify their governing WakingResult".to_owned(),
                ),
            ));
        }
        let mut route_facts: Vec<_> = prepared.evaluated_facts.into_iter().collect();
        route_facts.sort();
        self.admit_route_selection(
            name,
            activation,
            route_source,
            matching,
            evaluation.selected_targets(),
            route_facts,
            waking_result,
        )
    }

    fn policy_targets_for(
        &mut self,
        name: &Name,
        activation: ActivationId,
        disposition: Disposition,
        targets: &BTreeSet<Name>,
        route_source: &RouteSourceFacts,
    ) -> Result<RouteTargetSelection, ExecError> {
        let matching = RouteDecisionMatch::PolicyDisposition {
            disposition,
            targets: targets.iter().cloned().collect(),
        };
        self.admit_route_selection(
            name,
            activation,
            route_source,
            matching,
            targets,
            Vec::new(),
            None,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one admission barrier receives the complete evaluated decision"
    )]
    #[expect(
        clippy::too_many_lines,
        reason = "this is the one route admission barrier that preserves decision, obligations, recurrence, and exhaustion together"
    )]
    fn admit_route_selection(
        &mut self,
        name: &Name,
        activation: ActivationId,
        route_source: &RouteSourceFacts,
        matching: RouteDecisionMatch,
        requested_set: &BTreeSet<Name>,
        route_facts: Vec<EvaluatedRouteFact>,
        waking_result: Option<RecordId>,
    ) -> Result<RouteTargetSelection, ExecError> {
        let visit = self.activation_visits.get(&activation);
        let cycle = self.graph.cycle();
        let back_edge_requested = cycle.is_some_and(|cycle| {
            cycle.back_edge.0 == *name && requested_set.contains(&cycle.entry)
        });
        let at_ceiling =
            back_edge_requested && visit.is_some_and(|visit| visit.ordinal() >= visit.budget());
        let mut admitted_set = requested_set.clone();
        if at_ceiling {
            let entry = &cycle.expect("back edge requires a cycle").entry;
            admitted_set.remove(entry);
        }
        let requested: Vec<_> = requested_set.iter().cloned().collect();
        let admitted: Vec<_> = admitted_set.iter().cloned().collect();
        let source = self.activation_records.get(&activation).ok_or_else(|| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::ExecutionProvenance(
                    "the routed Activation has no retained ActivationRecord".to_owned(),
                ),
            )
        })?;
        let inherited_cohort = self.activation_cohort(name, activation)?;
        let decision = RouteDecisionRecord::new_in_continuation(
            RecordId::generate(RecordKind::RouteDecision),
            self.continuation_record.id(),
            source,
            &route_source.fate,
            visit,
            inherited_cohort,
            waking_result,
            route_facts,
            matching,
            requested.clone(),
            admitted.clone(),
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        let next_visit = if back_edge_requested && !at_ceiling {
            let prior = visit.ok_or_else(|| {
                ExecError::new(
                    format!("ritual.summon.{name}"),
                    ExecErrorKind::ExecutionProvenance(
                        "a recurrent back edge has no source LoopVisit".to_owned(),
                    ),
                )
            })?;
            let carries =
                self.next_loop_carries(&cycle.expect("back edge requires a cycle").entry, prior)?;
            Some(
                LoopVisitRecord::next_on_continuation(
                    RecordId::generate(RecordKind::LoopVisit),
                    self.continuation_record,
                    prior,
                    decision.id(),
                    carries,
                )
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?,
            )
        } else {
            None
        };
        let terminal_occurrence = if at_ceiling {
            let visit_record = visit.expect("ceiling check requires a visit");
            Some(
                TerminalOccurrenceRecord::new(
                    RecordId::generate(RecordKind::TerminalOccurrence),
                    self.continuation_record,
                    TerminalOccurrencePath::RequestedEdge {
                        decision: decision.id(),
                        target: cycle.expect("back-edge request has a cycle").entry.clone(),
                    },
                    TerminalOccurrenceCause::ExhaustedRoute {
                        decision: decision.id(),
                    },
                    Some(visit_record.id()),
                    None,
                    TerminalOccurrenceCategory::Exhausted,
                )
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?,
            )
        } else if requested_set.is_empty() && route_source.disposition != Disposition::Skipped {
            Some(
                TerminalOccurrenceRecord::new(
                    RecordId::generate(RecordKind::TerminalOccurrence),
                    self.continuation_record,
                    TerminalOccurrencePath::ClosedRoute {
                        decision: decision.id(),
                    },
                    TerminalOccurrenceCause::ClosedRoute {
                        decision: decision.id(),
                    },
                    visit.map(giwri_engine::LoopVisitRecord::id),
                    None,
                    if route_source.disposition == Disposition::Resolved {
                        TerminalOccurrenceCategory::Success
                    } else {
                        TerminalOccurrenceCategory::Failure
                    },
                )
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?,
            )
        } else {
            None
        };
        let obligations = self.route_edge_obligations(
            name,
            activation,
            &admitted,
            decision.id(),
            visit.map(giwri_engine::LoopVisitRecord::id),
            inherited_cohort,
        )?;
        record_route_admission_with_outcome(
            self.content,
            self.registry,
            &decision,
            &obligations,
            next_visit
                .as_ref()
                .map(|next| (visit.expect("next visit has a prior"), next)),
            terminal_occurrence.as_ref(),
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        self.route_decisions_by_activation
            .insert(activation, decision.clone());
        for obligation in &obligations {
            self.obligations_by_source_and_target
                .insert((activation, obligation.target().clone()), obligation.id());
            self.obligation_cohorts
                .insert(obligation.id(), obligation.cohort());
            self.obligation_fork_roots.insert(
                obligation.id(),
                if admitted.len() > 1 {
                    Some(obligation.id())
                } else {
                    self.activation_fork_root(name, activation)?
                },
            );
        }
        Ok(match next_visit {
            Some(next) => RouteTargetSelection::with_next_visit(admitted_set, next),
            None => RouteTargetSelection::without_next_visit(admitted_set),
        })
    }

    fn next_loop_carries(
        &self,
        entry: &Name,
        prior: &LoopVisitRecord,
    ) -> Result<Vec<giwri_engine::LoopCarryValueReference>, ExecError> {
        let summon = &self.graph.ritual().summons[entry];
        let mut carries = Vec::with_capacity(summon.carry.len());
        for (name, declaration) in &summon.carry {
            let SemanticValueSource::Resolution(reference) = &declaration.next else {
                return Err(ExecError::new(
                    format!("ritual.summon.{entry}.carry.{name}"),
                    ExecErrorKind::UnsupportedExecution(
                        "the next carry source is not a resolved slot".to_owned(),
                    ),
                ));
            };
            let resolution = self
                .resolution_for_source(&reference.producer, Some(*prior.id().as_uuid().as_bytes()))
                .ok_or_else(|| {
                    ExecError::new(
                        format!("ritual.summon.{entry}.carry.{name}"),
                        ExecErrorKind::InputResolution(
                            "the prior visit's carry output has no resolved Activation".to_owned(),
                        ),
                    )
                })?;
            let value = resolution
                .slots()
                .iter()
                .find(|slot| slot.slot() == &reference.slot)
                .map(giwri_engine::SlotCandidate::value)
                .ok_or_else(|| {
                    ExecError::new(
                        format!("ritual.summon.{entry}.carry.{name}"),
                        ExecErrorKind::InputResolution(
                            "the prior visit's carry output slot is unresolved".to_owned(),
                        ),
                    )
                })?;
            carries.push(LoopCarryValueReference::new(
                name.clone(),
                value,
                LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
                    resolution: resolution.id(),
                    slot: reference.slot.clone(),
                    visit: prior.id(),
                }),
            ));
        }
        Ok(carries)
    }

    /// The authority context this engine performs one boundary Activation's
    /// filesystem crossing under.
    ///
    /// Every engine-side crossing runs under this run's own continuation and
    /// executor identity, only the Activation differing between them, so the
    /// three call sites that used to state `self.continuation` and
    /// `self.executor_instance` themselves are the same fact repeated three
    /// times rather than three different facts.
    fn boundary_authority(&self, activation: ActivationId) -> giwri_domain::AuthorityContext {
        crate::provenance::boundary_authority(
            self.continuation,
            activation,
            self.executor_instance,
            self.config.project.id,
        )
    }

    /// Builds every declared scope of `summon`'s view: one inheriting `read`
    /// scope per resolved input, and one fresh scope per declared binding.
    /// Assembly itself composes an input's `read` scope with an explicit
    /// `edit` binding at the same node; this never pre-merges them.
    fn routed_inputs(
        &self,
        activation: ActivationId,
        name: &Name,
        summon: &giwri_grammar::Summon,
    ) -> Result<Vec<RoutedInput>, ExecError> {
        summon
            .inputs
            .iter()
            .map(|input| self.route_one_input(name, input, self.activation_scope_key(activation)))
            .collect()
    }

    fn verified_visit_typed_value(
        &self,
        source: &giwri_grammar::ValueSource,
        visit: &giwri_engine::LoopVisitRecord,
        visit_source: &giwri_grammar::VisitValue,
    ) -> Result<giwri_engine::VerifiedTypedValue, giwri_engine::TypedInputDeliveryError> {
        use giwri_grammar::{JsonShape, SlotKind, VisitValue};

        let record = visit.id();
        let max_visits = i64::from(giwri_engine::MAX_LOOP_VISITS);
        match visit_source {
            VisitValue::Number | VisitValue::MaxVisits => {
                let integer = match visit_source {
                    VisitValue::Number => i128::from(visit.ordinal()),
                    VisitValue::MaxVisits => i128::from(visit.budget()),
                    VisitValue::Carry(_) => unreachable!("matched visit scalar"),
                };
                self.verified_visit_integer_value(source, record, integer, max_visits)
            }
            VisitValue::Carry(carry_name) => {
                let carry = self
                    .graph
                    .ritual()
                    .summons
                    .get(visit.cycle_entry())
                    .and_then(|entry| entry.carry.get(carry_name))
                    .ok_or_else(|| {
                        giwri_engine::TypedInputDeliveryError::IncompatibleValueKind {
                            source: source.clone(),
                            expected: "a carry declared on the recorded cycle entry",
                        }
                    })?;
                let reference = visit
                    .carries()
                    .iter()
                    .find(|reference| reference.name() == carry_name)
                    .ok_or_else(|| {
                        giwri_engine::TypedInputDeliveryError::MissingSource(source.clone())
                    })?;
                let digest = reference.value();
                match carry.kind {
                    SlotKind::File => {
                        giwri_engine::VerifiedTypedValue::file(source.clone(), record, digest)
                    }
                    SlotKind::Tree => {
                        giwri_engine::VerifiedTypedValue::tree(source.clone(), record, digest)
                    }
                    SlotKind::Collection | SlotKind::Json => {
                        let expected_domain = if carry.kind == SlotKind::Collection {
                            giwri_domain::DigestDomain::CollectionValue
                        } else {
                            giwri_domain::DigestDomain::JsonValue
                        };
                        if digest.domain() != expected_domain {
                            return Err(
                                giwri_engine::TypedInputDeliveryError::IncompatibleValueKind {
                                    source: source.clone(),
                                    expected: "content in the carry's declared semantic domain",
                                },
                            );
                        }
                        let bytes = self.content.load(&digest).map_err(|error| {
                            giwri_engine::TypedInputDeliveryError::Storage(error)
                        })?;
                        let value = CanonicalJson::parse(&bytes).map_err(|_| {
                            giwri_engine::TypedInputDeliveryError::IncompatibleValueKind {
                                source: source.clone(),
                                expected: "canonical JSON bytes from the LoopVisit carry",
                            }
                        })?;
                        if value.to_canonical_bytes() != bytes {
                            return Err(
                                giwri_engine::TypedInputDeliveryError::IncompatibleValueKind {
                                    source: source.clone(),
                                    expected: "canonical JSON bytes from the LoopVisit carry",
                                },
                            );
                        }
                        if carry.kind == SlotKind::Collection {
                            giwri_engine::VerifiedTypedValue::collection(
                                source.clone(),
                                record,
                                value,
                            )
                        } else {
                            giwri_engine::VerifiedTypedValue::json(
                                source.clone(),
                                record,
                                value,
                                carry.shape.clone().unwrap_or(JsonShape::Any),
                            )
                        }
                    }
                }
            }
        }
    }

    fn verified_visit_integer_value(
        &self,
        source: &giwri_grammar::ValueSource,
        record: RecordId,
        integer: i128,
        max_visits: i64,
    ) -> Result<giwri_engine::VerifiedTypedValue, giwri_engine::TypedInputDeliveryError> {
        let value = CanonicalJson::saturating_integer(integer);
        self.content
            .preserve(
                giwri_domain::DigestDomain::JsonValue,
                &value.to_canonical_bytes(),
            )
            .map_err(giwri_engine::TypedInputDeliveryError::Storage)?;
        giwri_engine::VerifiedTypedValue::json(
            source.clone(),
            record,
            value,
            giwri_grammar::JsonShape::Integer {
                min: 1,
                max: max_visits,
            },
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "typed invocation preflight keeps all validation before durable input admission"
    )]
    fn prepare_typed_inputs_for_activation(
        &self,
        activation: ActivationId,
        summon_name: &Name,
        summon: &giwri_grammar::Summon,
    ) -> Result<giwri_engine::PreparedTypedInputs, ExecError> {
        let declarations: Vec<_> = summon
            .typed_inputs
            .iter()
            .filter(|input| {
                matches!(
                    &input.source,
                    giwri_grammar::InputValueSource::Semantic(
                        giwri_grammar::ValueSource::Invocation(_)
                            | giwri_grammar::ValueSource::Visit(_)
                    )
                )
            })
            .cloned()
            .collect();
        let typed_stdin = summon.typed_stdin.as_ref().filter(|stdin| {
            matches!(
                stdin.source,
                giwri_grammar::ValueSource::Invocation(_) | giwri_grammar::ValueSource::Visit(_)
            )
        });
        if declarations.is_empty() && typed_stdin.is_none() {
            return Ok(giwri_engine::PreparedTypedInputs::default());
        }

        let mut sources = BTreeSet::new();
        for declaration in &declarations {
            if let giwri_grammar::InputValueSource::Semantic(source) = &declaration.source {
                sources.insert(source.clone());
            }
        }
        if let Some(stdin) = typed_stdin {
            sources.insert(stdin.source.clone());
        }
        let mut supplied = Vec::with_capacity(sources.len());
        for source in sources {
            let verified = match &source {
                giwri_grammar::ValueSource::Invocation(argument) => {
                    let effective = self.invocation_values.get(argument).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "no admitted invocation value supplies '{source}'"
                            )),
                        )
                    })?;
                    let record = self.invocation_record.ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(
                                "invocation typed input has no pinned InvocationValues fact"
                                    .to_owned(),
                            ),
                        )
                    })?;
                    if record.graph_instance() != self.graph_instance
                        || record
                            .arguments()
                            .iter()
                            .find(|recorded| recorded.name() == argument)
                            .is_none_or(|recorded| recorded.value() != effective.digest())
                    {
                        return Err(ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "the pinned InvocationValues fact does not supply '{source}' for this GraphInstance"
                            )),
                        ));
                    }
                    let value = CanonicalJson::parse(effective.canonical_bytes()).map_err(|error| {
                        ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "the pinned invocation value '{source}' is not canonical JSON: {error}"
                            )),
                        )
                    })?;
                    let authored = self.graph.ritual().arguments.get(argument).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "invocation source '{source}' has no pinned declaration"
                            )),
                        )
                    })?;
                    match authored.shape.clone() {
                        Some(shape) => giwri_engine::VerifiedTypedValue::json(
                            source.clone(), record.id(), value, shape,
                        ),
                        None => giwri_engine::VerifiedTypedValue::opaque_json(
                            source.clone(), record.id(), value,
                        ),
                    }
                }
                giwri_grammar::ValueSource::Visit(visit_source) => {
                    let visit = self.activation_visits.get(&activation).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{summon_name}"),
                            ExecErrorKind::InputResolution(format!(
                                "visit-scoped source '{source}' has no visit for this activation"
                            )),
                        )
                    })?;
                    self.verified_visit_typed_value(&source, visit, visit_source)
                }
                giwri_grammar::ValueSource::Resolution(_) => continue,
            }
            .map_err(|error| {
                ExecError::new(
                    format!("ritual.summon.{summon_name}"),
                    ExecErrorKind::InputResolution(error.to_string()),
                )
            })?;
            supplied.push(verified);
        }

        let runtime = giwri_ritual::effective_runtime(self.graph, summon_name)
            .expect("every declared Summon resolves to one Runtime");
        let secret_env: Vec<_> = runtime
            .definition()
            .secrets
            .iter()
            .filter_map(|secret| match &secret.delivery {
                giwri_grammar::SecretDelivery::Environment(name) => Some(name.clone()),
                giwri_grammar::SecretDelivery::File(_) => None,
            })
            .collect();
        let existing_targets: Vec<_> = summon
            .inputs
            .iter()
            .map(|input| input.target.clone())
            .collect();
        giwri_engine::prepare_typed_inputs(
            self.content,
            &declarations,
            typed_stdin,
            &supplied,
            &runtime.definition().env,
            &secret_env,
            &existing_targets,
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{summon_name}"),
                ExecErrorKind::InputResolution(error.to_string()),
            )
        })
    }

    /// Resolves a Summon's `stdin` declaration, when it makes one.
    ///
    /// On the same path an ordinary `from` takes, because the source *is* an
    /// ordinary resolved value: a stdin declaration differs from an input entry
    /// in what it does with the value, not in how it finds one.
    fn routed_stdin(
        &self,
        activation: ActivationId,
        name: &Name,
        summon: &giwri_grammar::Summon,
    ) -> Result<Option<ResolvedStdin>, ExecError> {
        let Some(reference) = &summon.stdin else {
            return Ok(None);
        };
        let supplied =
            self.produced_value(name, reference, self.activation_scope_key(activation))?;
        let supply = PredecessorValue::new(
            supplied.source,
            supplied.provenance,
            reference.slot.clone(),
            supplied.value,
        )
        .expect("each source class is paired with the record family it resolves against");
        Ok(Some(
            ResolvedStdin::new(reference.slot.clone(), &supply)
                .expect("the declaration and its supply name one slot"),
        ))
    }

    /// Routes one declared input, refusing the two shapes this slice does not
    /// resolve (`evidence-from` and `collection` slots) before ever reaching a
    /// stored value.
    fn route_one_input(
        &self,
        name: &Name,
        input: &giwri_grammar::InputEntry,
        scope: Option<[u8; 16]>,
    ) -> Result<RoutedInput, ExecError> {
        if input.source.is_evidence() {
            return Err(ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::UnsupportedEvidenceInput {
                    producer: input.source.slot_ref().producer.as_str().to_owned(),
                    consumer: name.as_str().to_owned(),
                },
            ));
        }

        let reference = input.source.slot_ref();
        let supplied = self.produced_value(name, reference, scope)?;
        let binding = giwri_ritual::EdgeBinding {
            slot: reference.slot.clone(),
            source: supplied.source,
            target: input.target.clone(),
            access: input.access,
        };
        let supply = PredecessorValue::new(
            supplied.source,
            supplied.provenance,
            reference.slot.clone(),
            supplied.value,
        )
        .expect("each source class is paired here with the record family it resolves against");
        Ok(RoutedInput::new(binding, supply)
            .expect("the binding and its supply were built from the same source and slot"))
    }

    /// The immutable value one declared slot reference names, together with the
    /// source class it carries and the recorded fact that made it
    /// authoritative.
    ///
    /// This is the one place a `producer.slot` becomes a value, shared by an
    /// ordinary input edge and by a Publish Summon's `from`. A Publish consumes
    /// its source "through `from` on the ordinary resolved-value dataflow path"
    /// (`docs/boundary-summon-semantics.md` §5), and this is that path rather
    /// than a second reading of it.
    ///
    /// Every `.expect()` below asserts an invariant this module's own
    /// composition already guarantees rather than something this reference
    /// could violate: static graph validation already proved every declared
    /// reference names a real producer slot compatible with the disposition
    /// that can activate it, an activated edge is only ever routed on
    /// `resolved`, and this decider records a producer's value the moment its
    /// Activation reaches it. Each names which upstream guarantee stands
    /// behind it.
    fn produced_value(
        &self,
        consumer: &Name,
        reference: &SlotRef,
        scope: Option<[u8; 16]>,
    ) -> Result<Supplied, ExecError> {
        let location = format!("ritual.summon.{consumer}");
        let producer = &reference.producer;
        let slot = &reference.slot;

        if producer.is_reserved_producer() {
            // Static validation already proved the only reserved slot is the
            // one this instance pinned at admission, so there is no second
            // reserved value to distinguish here.
            return Ok(Supplied {
                source: ValueSource::Capture,
                provenance: self.admission.observation,
                value: ImmutableValue::tree(self.admission.tree)
                    .expect("an admission Capture always preserves a tree"),
            });
        }

        let producer_summon = self
            .graph
            .ritual()
            .summons
            .get(producer)
            .expect("static validation already proved this producer is a declared Summon");

        if producer_summon
            .boundary()
            .and_then(BoundarySummon::capture)
            .is_some()
        {
            // A boundary Capture supplies its slot through the same
            // `ValueSource::Capture` seam `derive_edges` already classifies its
            // edge as, from the observation it recorded. No
            // `ActivationResolution` exists to look up, and none is minted.
            // Not an `expect`. A routing policy may activate a successor for
            // *any* disposition its producer reached — `execution_failed`,
            // `contract_failed`, `input_conflicted`, `abandoned`, `skipped` —
            // and a graph that routes a failed Capture into something that
            // wants its tree is statically valid, because `from` is checked
            // against the declared slot and not against the run. The value is
            // simply not there, and an engine that aborted the process over it
            // would turn an authored routing choice into a crash instead of the
            // recorded outcome this Activation actually had.
            let observed = self.captures.get(producer).ok_or_else(|| {
                unavailable(&location, producer, slot, "did not complete its Capture")
            })?;
            return Ok(Supplied {
                source: ValueSource::Capture,
                provenance: observed.observation,
                value: ImmutableValue::tree(observed.tree)
                    .expect("an engine-side Capture always preserves a tree"),
            });
        }

        let slot_kind = producer_summon
            .slots
            .get(slot)
            .map(|declared| declared.kind)
            .expect("static validation already proved this producer declares this slot");
        if slot_kind == SlotKind::Collection {
            return Err(ExecError::new(
                location,
                ExecErrorKind::UnsupportedCollectionInput {
                    producer: producer.as_str().to_owned(),
                    slot: slot.as_str().to_owned(),
                },
            ));
        }

        // The same runtime fact as the Capture arm above, for the same reason:
        // a resolution exists only where the producer resolved, and routing is
        // free to activate this consumer where it did not.
        let resolution = self
            .resolution_for_source(producer, scope)
            .ok_or_else(|| unavailable(&location, producer, slot, "did not resolve"))?;
        let digest = resolution.value(slot).expect(
            "a Resolved disposition's classification already proved every declared slot has a \
             satisfied candidate",
        );
        let value = match slot_kind {
            SlotKind::Tree => ImmutableValue::tree(digest)
                .expect("slot observation already proved a tree digest"),
            SlotKind::File => ImmutableValue::file(digest)
                .expect("slot observation already proved a file digest"),
            SlotKind::Json => json_file_projection(self.content, digest).map_err(|error| {
                ExecError::new(
                    &location,
                    ExecErrorKind::InputResolution(format!(
                        "could not project JSON value {producer}.{slot} into an execution file: {error}"
                    )),
                )
            })?,
            SlotKind::Collection => unreachable!("collection inputs were refused above"),
        };

        Ok(Supplied {
            source: ValueSource::Resolution,
            provenance: resolution.id(),
            value,
        })
    }

    fn view_spec(
        summon: &giwri_grammar::Summon,
        resolved: &giwri_engine::ResolvedInputSet,
        typed_scopes: &[BoundScope],
    ) -> ViewSpec {
        let mut scopes = Vec::new();
        for input in resolved.inputs() {
            // This module builds every `ImmutableValue` it resolves itself as
            // a tree or file, projecting typed JSON to canonical file bytes
            // before this point, so only `Directory`/`File` are ever
            // actually produced here; a boolean choice between them needs no
            // arm for the wider Merkle-entry kinds this module never hands
            // back.
            let source = if matches!(input.value().kind(), giwri_domain::TreeEntryKind::Directory) {
                MaterializationSource::Tree(input.value().content())
            } else {
                MaterializationSource::File {
                    content: input.value().content(),
                    executable: false,
                }
            };
            scopes.push(BoundScope::inheriting(
                giwri_grammar::BindingKind::Read,
                input.target().clone(),
                source,
            ));
        }
        scopes.extend_from_slice(typed_scopes);
        for binding in &summon.bindings {
            scopes.push(BoundScope::fresh(binding.kind, binding.path.clone()));
        }
        ViewSpec::new(scopes)
    }

    fn sorted_typed_descriptors(
        prepared: &giwri_engine::PreparedTypedInputs,
    ) -> Vec<giwri_engine::TypedDeliveryProvenance> {
        let mut descriptors = prepared.provenance().to_vec();
        descriptors.sort_by_key(giwri_engine::TypedDeliveryProvenance::canonical_bytes);
        descriptors
    }

    /// What this Activation reached, and what stood behind it.
    #[expect(
        clippy::too_many_lines,
        reason = "one Activation decision must keep its durable input and Waking sequence together"
    )]
    fn prepare_inner(
        &mut self,
        name: &Name,
        activation: ActivationId,
    ) -> Result<PreparedDecision, ExecError> {
        // `traverse` builds its visitation order from this same graph's own
        // `summons()` (minus expansion templates), so every name it ever
        // hands `decide` already names a declared Summon.
        let summon = self
            .graph
            .ritual()
            .summons
            .get(name)
            .expect("traverse only ever decides a declared Summon of the same graph");

        // Forked before input resolution and before any Runtime is consulted.
        // A boundary Summon declares no inputs and no Runtime by authored law,
        // so reaching either would be asking a question the graph forbade.
        if let Some(boundary) = summon.boundary() {
            let boundary = boundary.clone();
            return self
                .decide_boundary(name, activation, &boundary)
                .map(PreparedDecision::Immediate);
        }

        let resolved_set = if let Some(prior) = self.prior_inputs.get(&activation) {
            prior.clone()
        } else {
            let routed = self.routed_inputs(activation, name, summon)?;
            let stdin = self.routed_stdin(activation, name, summon)?;
            let resolution = resolve_inputs(self.content, activation, &routed, stdin)
                .map_err(|error| map_input_resolution_error(name, &error))?;
            match resolution {
                Resolution::Coherent(set) => {
                    let prepared =
                        self.prepare_typed_inputs_for_activation(activation, name, summon)?;
                    // The Waking about to be authorized names this set, and
                    // §4.1 requires the inputs it names to be durably
                    // reconstructable rather than rediscovered later — so the
                    // set becomes authoritative before that attempt.
                    let set = set
                        .with_typed_deliveries(prepared.provenance().to_vec())
                        .in_continuation(self.continuation);
                    record_resolved_inputs(self.content, self.registry, &set)
                        .map_err(|error| map_input_resolution_error(name, &error))?;
                    set
                }
                Resolution::Conflicted(fact) => {
                    let fact = fact.in_continuation(self.continuation);
                    let terminal = TerminalDisposition::new(
                        RecordId::generate(RecordKind::TerminalDisposition),
                        activation,
                        Disposition::InputConflicted,
                    )
                    .in_continuation(self.continuation);
                    record_input_conflict(self.content, self.registry, &fact, &terminal)
                        .map_err(|error| map_input_conflict_error(name, &error))?;
                    self.route_sources.insert(
                        activation,
                        RouteSourceFacts {
                            fate: ActivationFate::Terminal(terminal.clone()),
                            disposition: Disposition::InputConflicted,
                            classification: Some(TerminalClassification::detailed(
                                DispositionDetail::input_conflicted(Vec::new()),
                            )),
                            waking_result: None,
                            input_conflict: Some(fact.id()),
                        },
                    );
                    return Ok(PreparedDecision::Immediate(Decided {
                        disposition: Disposition::InputConflicted,
                        waking: None,
                        boundary: None,
                    }));
                }
            }
        };

        let runtime = giwri_ritual::effective_runtime(self.graph, name)
            .expect("every declared Summon resolves to one Runtime");
        let expected_typed = Self::sorted_typed_descriptors(
            &self.prepare_typed_inputs_for_activation(activation, name, summon)?,
        );
        if resolved_set.typed_deliveries() != expected_typed {
            return Err(ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::InputResolution(
                    "the resolved input set's typed descriptors do not match the pinned Summon contract"
                        .to_owned(),
                ),
            ));
        }
        for delivery in resolved_set.typed_deliveries() {
            match delivery.source() {
                giwri_grammar::ValueSource::Invocation(argument) => {
                    let effective = self.invocation_values.get(argument).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{name}"),
                            ExecErrorKind::InputResolution(format!(
                                "the resolved input set names absent invocation source '{argument}'"
                            )),
                        )
                    })?;
                    let record = self.invocation_record.ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{name}"),
                            ExecErrorKind::InputResolution(
                                "invocation typed input has no pinned InvocationValues fact"
                                    .to_owned(),
                            ),
                        )
                    })?;
                    let recorded = record
                        .arguments()
                        .iter()
                        .find(|recorded| recorded.name() == argument);
                    if record.graph_instance() != self.graph_instance
                        || delivery.record() != record.id()
                        || recorded.is_none_or(|recorded| recorded.value() != effective.digest())
                        || delivery.semantic_content() != effective.digest()
                    {
                        return Err(ExecError::new(
                            format!("ritual.summon.{name}"),
                            ExecErrorKind::InputResolution(format!(
                                "the resolved input set does not match pinned invocation source '{argument}'"
                            )),
                        ));
                    }
                }
                giwri_grammar::ValueSource::Visit(_) => {
                    let visit = self.activation_visits.get(&activation).ok_or_else(|| {
                        ExecError::new(
                            format!("ritual.summon.{name}"),
                            ExecErrorKind::InputResolution(
                                "visit-sourced typed input has no LoopVisit for this Activation"
                                    .to_owned(),
                            ),
                        )
                    })?;
                    // A resumed child Activation may deliberately inherit a
                    // LoopVisit owned by an ancestor continuation. Recovery
                    // validates that continuation ancestry, while the
                    // ActivationRecord pins the exact visit used by this
                    // Activation. Requiring the visit's owner to equal the
                    // current continuation would reject the approved
                    // cross-continuation recurrence lineage.
                    let activation_uses_visit = self
                        .activation_records
                        .get(&activation)
                        .is_some_and(|record| record.loop_visit() == Some(visit.id()));
                    let inherited_activation = self.prior_activations.contains(&activation);
                    if delivery.record() != visit.id()
                        || (!activation_uses_visit && !inherited_activation)
                    {
                        return Err(ExecError::new(
                            format!("ritual.summon.{name}"),
                            ExecErrorKind::InputResolution(
                                "the resolved input set does not match this Activation's LoopVisit"
                                    .to_owned(),
                            ),
                        ));
                    }
                }
                giwri_grammar::ValueSource::Resolution(_) => {
                    return Err(ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::InputResolution(
                            "resolved-output typed inputs are not materialized by this execution path"
                                .to_owned(),
                        ),
                    ));
                }
            }
        }
        let typed = giwri_engine::materialize_recorded_typed_inputs(
            self.content,
            resolved_set.typed_deliveries(),
        )
        .map_err(|error| {
            ExecError::new(
                format!("ritual.summon.{name}"),
                ExecErrorKind::InputResolution(error.to_string()),
            )
        })?;
        let view = Self::view_spec(summon, &resolved_set, typed.view_scopes());
        let plan = ActivationPlan::of_summon(
            activation,
            self.continuation,
            name.clone(),
            summon,
            runtime.definition(),
            // The Ritual-wide diagnostic-capture setting, which only a caller
            // holding the document can supply: the Summon knows what it
            // declared and the Runtime knows what it requires, and neither
            // knows what the whole graph said about storage.
            self.graph.ritual().diagnostic_capture,
            resolved_set.id(),
            view,
        )
        .with_environment_additions(typed.environment());
        let plan = match self.retry_coordinates.get(&activation).copied() {
            Some(coordinates) => plan.at(coordinates),
            None => plan,
        };
        // The value the set resolved, handed to the plan rather than resolved
        // again: a retry executes against the recorded set, and a second
        // resolution here could disagree with it.
        let plan = match resolved_set.stdin() {
            Some(stdin) => plan.reading(stdin.value().content()),
            None => plan,
        };

        Ok(PreparedDecision::Execute {
            name: name.clone(),
            activation,
            plan: Box::new(plan),
        })
    }

    fn decide_inner(
        &mut self,
        name: &Name,
        activation: ActivationId,
    ) -> Result<Decided, ExecError> {
        match self.prepare_inner(name, activation)? {
            PreparedDecision::Immediate(decided) => Ok(decided),
            PreparedDecision::Execute {
                name,
                activation,
                plan,
            } => {
                let runtime = giwri_ritual::effective_runtime(self.graph, &name)
                    .expect("every declared Summon resolves to one Runtime");
                let outcome = self
                    .executor
                    .execute(&plan, runtime)
                    .map_err(|error| map_execution_failure(&name, &error))?;
                self.settle_execution(&name, activation, &outcome)
            }
        }
    }

    fn settle_execution(
        &mut self,
        name: &Name,
        activation: ActivationId,
        outcome: &giwri_engine::ActivationOutcome,
    ) -> Result<Decided, ExecError> {
        // Asked rather than destructured: an Activation resolved by exact
        // substitution has no attempt, and every question below has one
        // truthful answer for both outcomes. A substituted Activation's values
        // therefore reach `self.resolutions` through exactly the path an
        // attempt's do, so no downstream consumer has to know which happened.
        if let Some(failure) = outcome.undelivered_launch() {
            // The durable record keeps the registered detail code; the prose
            // reason is live-only, and this is its last chance to reach the
            // operator instead of evaporating with this value.
            self.diagnostics.insert(name.clone(), failure);
        }
        if let Some(resolution) = outcome.resolution() {
            self.resolutions.insert(name.clone(), resolution.clone());
            self.activation_resolutions
                .insert(activation, resolution.clone());
        }
        let route_source = match &outcome {
            giwri_engine::ActivationOutcome::Attempted(attempt) => {
                if let Some(fate) = attempt.fate() {
                    let waking_result =
                        WakingResultRoutingFacts::decode(&attempt.result().to_canonical_bytes())
                            .map_err(|error| {
                                ExecError::new(
                                    format!("ritual.summon.{name}"),
                                    ExecErrorKind::ExecutionProvenance(error.to_string()),
                                )
                            })?;
                    Some(RouteSourceFacts {
                        fate: fate.clone(),
                        disposition: attempt.result().classification().disposition(),
                        classification: Some(attempt.result().classification().clone()),
                        waking_result: Some(waking_result),
                        input_conflict: None,
                    })
                } else {
                    None
                }
            }
            giwri_engine::ActivationOutcome::Substituted { resolution, .. } => {
                Some(RouteSourceFacts {
                    fate: ActivationFate::Resolved(resolution.clone()),
                    disposition: Disposition::Resolved,
                    classification: Some(TerminalClassification::resolved()),
                    waking_result: None,
                    input_conflict: None,
                })
            }
        };
        if let Some(route_source) = route_source {
            self.route_sources.insert(activation, route_source);
        }
        Ok(Decided {
            disposition: outcome.disposition(),
            waking: outcome.waking(),
            boundary: None,
        })
    }

    fn write_decided_event(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        decided: &Decided,
    ) -> Result<(), ExecError> {
        if let Some(out) = self.events.as_deref_mut() {
            write_event(
                out,
                &EventFact {
                    kind: if decided.boundary.is_some() {
                        "boundary_terminal"
                    } else {
                        "waking_terminal"
                    },
                    summon: summon.as_str().to_owned(),
                    activation,
                    disposition: decided.disposition,
                    waking: decided.waking,
                    boundary: decided.boundary,
                },
            )?;
        }
        Ok(())
    }

    /// Executes one engine-side boundary Activation: a mutable/immutable
    /// filesystem crossing performed here, in this process, under the invoking
    /// host credentials, with no Runtime, no sandbox, no Waking, no reuse
    /// substitution, no timeout, and no retry.
    ///
    /// None of that machinery is reachable from here, and deliberately so:
    /// `docs/boundary-summon-semantics.md` §§4–5 say a boundary Summon
    /// executes with none of it, and the way to keep that true is for this
    /// path not to exist beside a "just in case" branch into the Waking
    /// executor.
    fn decide_boundary(
        &mut self,
        name: &Name,
        activation: ActivationId,
        boundary: &BoundarySummon,
    ) -> Result<Decided, ExecError> {
        let (crossing, crossed) = match boundary {
            BoundarySummon::Capture(capture) => (
                BoundaryCrossing::Capture,
                self.cross_capture(name, activation, capture),
            ),
            BoundarySummon::Publish(publish) => (
                BoundaryCrossing::Publish,
                self.cross_publish(name, activation, publish),
            ),
        };
        let Crossed {
            disposition,
            progress,
            failure,
        } = crossed;

        // Every boundary disposition but a resolved Capture is recorded as an
        // ordinary `TerminalDisposition`. A resolved Capture is not: its
        // observation *is* the operation, so the recorded `CaptureRecord`
        // caused by this Activation already says it completed, and a second
        // fact saying the same thing would be a second thing to keep in
        // agreement with it.
        let terminal = if matches!(
            (boundary, disposition),
            (BoundarySummon::Capture(_), Disposition::Resolved)
        ) {
            None
        } else {
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            )
            .in_continuation(self.continuation);
            // A crossing that did not resolve records its detail beside the
            // disposition, in the one transaction: the disposition still
            // governs the frontier, and the detail is what lets `why boundary`
            // say which crossing, aimed where, refused how, having established
            // what — after the process that knew it is gone.
            let detail = failure.map(|detail| {
                BoundaryFailure::new(
                    RecordId::generate(RecordKind::BoundaryFailure),
                    activation,
                    crossing,
                    detail.location,
                    detail.refusal,
                    detail.established,
                    self.boundary_authority(activation),
                )
            });
            record_boundary_terminal(self.content, self.registry, detail.as_ref(), &terminal)
                .map_err(|error| {
                    ExecError::new(
                        format!("ritual.summon.{name}"),
                        ExecErrorKind::BoundaryTerminal(error.to_string()),
                    )
                })?;
            Some(terminal)
        };

        self.boundaries.insert(name.clone(), progress);
        let (fate, classification) = if let Some(terminal) = terminal {
            (ActivationFate::Terminal(terminal), None)
        } else {
            let record = self
                .captures
                .get(name)
                .expect("a resolved Capture retains the record it just created")
                .record
                .clone();
            (
                ActivationFate::Capture {
                    activation,
                    record: Box::new(record),
                },
                Some(TerminalClassification::resolved()),
            )
        };
        self.route_sources.insert(
            activation,
            RouteSourceFacts {
                fate,
                disposition,
                classification,
                waking_result: None,
                input_conflict: None,
            },
        );
        Ok(Decided {
            disposition,
            waking: None,
            boundary: Some(progress),
        })
    }

    /// Performs one explicit Capture Summon's observation.
    ///
    /// A fresh observation every Activation, because observing current mutable
    /// state is the operation's whole purpose; the instance-initial state is
    /// what `project.capture` is for. The selection refines the project grant
    /// and is refused at the located seam before the filesystem is touched if
    /// it would widen it.
    fn cross_capture(
        &mut self,
        name: &Name,
        activation: ActivationId,
        capture: &CaptureSummon,
    ) -> Crossed {
        let none = BoundaryProgress::NONE;
        // A Capture that did not observe established nothing: it either refused
        // before touching the filesystem or produced no immutable value, and in
        // neither case is there a path at a destination for anyone to route on.
        let failed = |engine: &mut Self, reason: String| {
            engine.diagnostics.insert(name.clone(), reason.clone());
            Crossed::execution_failed(capture.source.to_authored(), reason)
        };

        // §4: the Summon produces exactly one immutable slot "matching the
        // captured source kind". An engine-side Capture observes a subtree and
        // therefore always produces a tree, so a `file` slot names a value this
        // crossing cannot truthfully produce.
        let declared = self
            .graph
            .ritual()
            .summons
            .get(name)
            .expect("traverse only ever decides a declared Summon of the same graph")
            .slots
            .values()
            .next()
            .map(|slot| slot.kind)
            .expect("a Capture Summon declares exactly one slot");
        if declared != SlotKind::Tree {
            return failed(
                self,
                format!(
                    "the Capture of '{}' observes a subtree and produces a tree, which does not \
                     match the declared '{declared}' slot",
                    capture.source.to_authored()
                ),
            );
        }

        let authority = self.boundary_authority(activation);
        match giwri_engine::capture_within_at(
            self.anchor,
            self.config,
            capture,
            authority,
            self.content,
            self.registry,
        ) {
            Ok(outcome) => {
                self.captures.insert(
                    name.clone(),
                    BoundaryCapture {
                        observation: outcome.record().id(),
                        record: outcome.record().clone(),
                        tree: outcome.tree(),
                    },
                );
                Crossed {
                    disposition: Disposition::Resolved,
                    progress: none,
                    failure: None,
                }
            }
            Err(failure) => failed(self, failure.to_string()),
        }
    }

    /// The crossing a Publish becomes when the project root has stopped naming
    /// the directory this invocation is holding, or `None` when it still does.
    ///
    /// Stated as its own step because it is its own decision: nothing has been
    /// attempted, nothing was established, and the honest disposition is the
    /// ordinary one a graph routes on rather than any kind of ambiguity.
    fn displaced_before_crossing(&mut self, name: &Name, aimed: &str) -> Option<Crossed> {
        let displaced = self.anchor.confirm().err()?;
        let reason = displaced.to_string();
        self.diagnostics.insert(name.clone(), reason.clone());
        Some(Crossed::execution_failed(aimed.to_owned(), reason))
    }

    /// Performs one Publish Summon's safe, create-only application of an
    /// immutable value to the mutable project destination.
    fn cross_publish(
        &mut self,
        name: &Name,
        activation: ActivationId,
        publish: &PublishSummon,
    ) -> Crossed {
        let aimed = publish.destination.to_authored();
        // A Publish whose source value never came into existence is a *runtime*
        // outcome of this crossing, not a contradiction in the definition and
        // not a reason to abort the process. Static validation proves
        // `publish.from` names a declared file-or-tree slot of a declared
        // Summon; it says nothing about whether that Summon resolved, and a
        // routing policy is free to activate this Publish for a producer that
        // failed, was abandoned, or was skipped. So the missing value becomes
        // the ordinary recorded boundary failure every other refusal here
        // becomes, with nothing established, because nothing was.
        let source =
            match self.produced_value(name, &publish.from, self.activation_scope_key(activation)) {
                Ok(supplied) => supplied.value,
                Err(error) => {
                    let reason = error.to_string();
                    self.diagnostics.insert(name.clone(), reason.clone());
                    return Crossed::execution_failed(aimed, reason);
                }
            };

        // The destination is *project-relative*: the authored path names a place
        // inside the project this invocation is holding. Composing it from the
        // pathname reopens the seam the anchor closes everywhere else — a
        // component renamed here publishes an immutable value into a directory
        // that stopped being this project — so the crossing is bracketed by the
        // anchor on both sides of it.
        //
        // Confirmed rather than resolved through the held descriptor, and the
        // reason is what the destination *becomes*. A Publish records the
        // destination it acted on as durable evidence, and a `/proc/self/fd/<n>`
        // name is evidence of nothing: the descriptor it refers to belongs to a
        // process that has since exited, so an operator reading the record back
        // learns where nothing is. The recorded destination therefore stays the
        // pathname a person can look up.
        //
        // One confirmation rather than two, and the crossing itself is why. A
        // Publish resolves its destination pathname exactly once, at the start,
        // and everything after — the pre-flight, the preservation, the
        // creations, the verification and the rollback — goes through the
        // descriptor that resolution produced or one descended from it. So the
        // only unproven moment in the whole crossing is the pathname it begins
        // with, and that is the moment this states. A second confirmation
        // afterwards would be asking about an interval nothing resolves a name
        // in.
        if let Some(refused) = self.displaced_before_crossing(name, &aimed) {
            return refused;
        }
        let destination = self.project_root.join(publish.destination.path().as_str());
        let authority = self.boundary_authority(activation);
        let applied = if matches!(source.kind(), giwri_domain::TreeEntryKind::Directory) {
            giwri_engine::publish_safe(
                &source.content(),
                &destination,
                authority,
                self.content,
                self.cache,
                self.registry,
            )
        } else {
            giwri_engine::publish_safe_file(
                source.content(),
                &destination,
                authority,
                self.content,
                self.registry,
            )
        };

        // The authored destination, not the host path composed above: the
        // spelling an operator can look up in the definition is the same on
        // every machine that runs the graph.
        match applied {
            Ok(outcome) => {
                let disposition = safe_publish_disposition(outcome.outcome());
                let failure = (disposition != Disposition::Resolved).then(|| {
                    self.diagnostics
                        .insert(name.clone(), outcome.outcome().to_string());
                    CrossingFailure {
                        location: aimed,
                        refusal: outcome.outcome().to_string(),
                        // §6's progress facts: exactly what an ambiguous
                        // Publish did establish before it lost certainty.
                        established: outcome.outcome().created().to_vec(),
                    }
                });
                Crossed {
                    disposition,
                    progress: BoundaryProgress {
                        created: outcome.outcome().created().len(),
                        ambiguous: disposition == Disposition::PublishAmbiguous,
                    },
                    failure,
                }
            }
            // Almost every `PublishFailure` is decided before the destination
            // is touched — an unproducible source, a source of the wrong kind,
            // an uninspectable destination, a merge with no stated base. §6:
            // `execution_failed` is exactly the disposition for a failure with
            // no uncertain external mutation, and for those it is the truth.
            //
            // `Unrecorded` is the one that is not like the others, and reading
            // it as though it were would be the worst reading available. It
            // means the destination really was mutated and the observation of
            // that could not be made durable: the effect exists, and no record
            // of it does. Reporting it as an ordinary failure with no progress
            // would tell a recovery that nothing happened and invite a later
            // invocation to publish the same value over a destination whose
            // state nobody can state — which is precisely the replay
            // `docs/effect-ambiguity-and-retry-semantics.md` exists to
            // prevent. So it terminalizes `publish_ambiguous` and carries out
            // the facts a record would have carried: the paths the outcome
            // says were established, and, in the diagnostic, why the recording
            // failed.
            //
            // With one exception: an `Unrecorded` outcome that established
            // nothing is still an ordinary failure. There is no uncertain
            // external effect to be uncertain about, only a record that did
            // not happen, and calling that ambiguous would spend the operator's
            // attention on a destination nobody touched.
            Err(failure) => {
                let refusal = publish_failure_reason(&failure);
                self.diagnostics.insert(name.clone(), refusal.clone());
                let established = failure
                    .unrecorded()
                    .map_or_else(Vec::new, |(outcome, _)| outcome.created().to_vec());
                let ambiguous = !established.is_empty();
                Crossed {
                    disposition: if ambiguous {
                        Disposition::PublishAmbiguous
                    } else {
                        Disposition::ExecutionFailed
                    },
                    progress: BoundaryProgress {
                        created: established.len(),
                        ambiguous,
                    },
                    failure: Some(CrossingFailure {
                        location: aimed,
                        refusal,
                        established,
                    }),
                }
            }
        }
    }
}

/// The operator-facing reason one Publish never reached an outcome.
fn publish_failure_reason(failure: &PublishFailure) -> String {
    format!("the Publish did not reach the destination: {failure}")
}

impl<S: Sandbox> ActivationDecider for Engine<'_, '_, S> {
    type Error = ExecError;

    fn supports_bounded_cycles(&self) -> bool {
        true
    }

    fn supports_bounded_cycle_resume(&self) -> bool {
        true
    }

    fn first_loop_visit(&mut self, entry: &Name) -> Result<Option<LoopVisitRecord>, Self::Error> {
        if let Some(first) = self
            .recorded_loop_visits
            .iter()
            .find(|visit| visit.cycle_entry() == entry && visit.ordinal() == 1)
        {
            return Ok(Some(first.clone()));
        }
        self.admit_first_loop_visit(entry).map(Some)
    }

    fn resumed_activation_in_visit(
        &mut self,
        summon: &Name,
        visit: &LoopVisitRecord,
    ) -> Option<giwri_engine::ResumedActivation> {
        self.scoped_prior_activations
            .get(&(summon.clone(), *visit.id().as_uuid().as_bytes()))
            .cloned()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the Activation claim and optional join decision share one atomic admission boundary"
    )]
    fn visit(&mut self, context: &giwri_engine::ActivationContext) -> Result<(), Self::Error> {
        let scope = context
            .loop_visit()
            .map(|visit| *visit.id().as_uuid().as_bytes());
        if self
            .activation_by_summon_scope
            .insert((context.summon().clone(), scope), context.activation())
            .is_some_and(|prior| prior != context.activation())
        {
            return Err(ExecError::new(
                context.summon().to_string(),
                ExecErrorKind::ExecutionProvenance(
                    "one Summon and LoopVisit scope were assigned competing Activations".to_owned(),
                ),
            ));
        }
        if let Some(visit) = context.loop_visit()
            && self
                .activation_visits
                .insert(context.activation(), visit.clone())
                .is_some_and(|prior| prior != *visit)
        {
            return Err(ExecError::new(
                context.summon().to_string(),
                ExecErrorKind::ExecutionProvenance(
                    "one Activation was assigned competing LoopVisit scopes".to_owned(),
                ),
            ));
        }
        let fork_root = self.project_activation_fork_root(context);
        if self
            .activation_fork_roots
            .insert(context.activation(), fork_root)
            .is_some_and(|prior| prior != fork_root)
        {
            return Err(ExecError::new(
                context.summon().to_string(),
                ExecErrorKind::ExecutionProvenance(
                    "one Activation was assigned competing fork-path identities".to_owned(),
                ),
            ));
        }
        if self.prior_activations.contains(&context.activation()) {
            return Ok(());
        }
        let obligation_ids: Vec<_> = match context.origin() {
            giwri_engine::ActivationOrigin::Entry { .. } => Vec::new(),
            giwri_engine::ActivationOrigin::IncomingEdges(edges) => edges
                .iter()
                .filter(|edge| edge.activated())
                .filter_map(|edge| {
                    edge.source_activation().and_then(|source_activation| {
                        self.obligations_by_source_and_target
                            .get(&(source_activation, context.summon().clone()))
                            .copied()
                    })
                })
                .collect(),
        };
        let context = if obligation_ids.is_empty() {
            context.clone()
        } else {
            context
                .clone()
                .with_obligations(obligation_ids)
                .map_err(|error| {
                    ExecError::new(
                        context.summon().to_string(),
                        ExecErrorKind::ExecutionProvenance(error.to_string()),
                    )
                })?
        };
        let record = ActivationRecord::new(&context, self.continuation);
        let join_decision = self.eligible_join_decision(&context, &record)?;
        let skipped_join = if join_decision.is_none() {
            self.skipped_join_decision(&context)?
        } else {
            None
        };
        let admitted = if let Some(decision) = join_decision.as_ref() {
            giwri_engine::record_join_activation(self.content, self.registry, &record, decision)
        } else if let Some((decision, occurrences)) = skipped_join.as_ref() {
            giwri_engine::record_skipped_join_activation(
                self.content,
                self.registry,
                &record,
                decision,
                occurrences,
            )
        } else if record.obligations().is_empty() {
            record_activation(self.content, self.registry, &record)
        } else {
            giwri_engine::record_obligation_activation(self.content, self.registry, &record)
        };
        admitted.map_err(|error| {
            ExecError::new(
                context.summon().to_string(),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
        self.activation_records.insert(context.activation(), record);
        Ok(())
    }

    fn replay(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<(), Self::Error> {
        // All authoritative outputs for settled Activations were recovered
        // from their typed records before the child was admitted. Replaying
        // never crosses a filesystem boundary or writes a replacement fact.
        Ok(())
    }

    fn route_targets(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<Option<std::collections::BTreeSet<Name>>, Self::Error> {
        let Some(route_source) = self.route_sources.get(&activation).cloned() else {
            if let Some(targets) = self.prior_route_targets.get(&(summon.clone(), activation)) {
                return Ok(Some(targets.clone()));
            }
            // A resumed settled source is never reevaluated when its pinned
            // decision is missing from the selected branch.
            return Ok(None);
        };
        self.route_targets_for(summon, activation, &route_source)
            .map(|selection| Some(selection.targets().clone()))
    }

    fn route_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
        _visit: &LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        let Some(route_source) = self.route_sources.get(&activation).cloned() else {
            let Some(targets) = self
                .prior_route_targets
                .get(&(summon.clone(), activation))
                .cloned()
            else {
                return Ok(None);
            };
            let selection = match self.prior_next_loop_visits.get(&activation) {
                Some(next) => RouteTargetSelection::with_next_visit(targets, next.clone()),
                None => RouteTargetSelection::without_next_visit(targets),
            };
            return Ok(Some(selection));
        };
        self.route_targets_for(summon, activation, &route_source)
            .map(Some)
    }

    fn policy_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
        targets: BTreeSet<Name>,
        _visit: &LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        let Some(route_source) = self.route_sources.get(&activation).cloned() else {
            let Some(targets) = self
                .prior_route_targets
                .get(&(summon.clone(), activation))
                .cloned()
            else {
                return Ok(None);
            };
            let selection = match self.prior_next_loop_visits.get(&activation) {
                Some(next) => RouteTargetSelection::with_next_visit(targets, next.clone()),
                None => RouteTargetSelection::without_next_visit(targets),
            };
            return Ok(Some(selection));
        };
        self.policy_targets_for(summon, activation, disposition, &targets, &route_source)
            .map(Some)
    }

    fn policy_targets(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
        targets: BTreeSet<Name>,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        let Some(route_source) = self.route_sources.get(&activation).cloned() else {
            let Some(targets) = self
                .prior_route_targets
                .get(&(summon.clone(), activation))
                .cloned()
            else {
                return Ok(None);
            };
            return Ok(Some(RouteTargetSelection::without_next_visit(targets)));
        };
        self.policy_targets_for(summon, activation, disposition, &targets, &route_source)
            .map(Some)
    }

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        let decided = self.decide_inner(summon, activation)?;
        self.write_decided_event(summon, activation, &decided)?;
        Ok(decided.disposition)
    }

    fn decide_batch(
        &mut self,
        activations: &[(Name, ActivationId)],
    ) -> Result<Vec<Disposition>, Self::Error> {
        let mut decided = std::iter::repeat_with(|| None)
            .take(activations.len())
            .collect::<Vec<Option<Decided>>>();
        let mut executable = Vec::new();

        // Admission, input resolution, and every mutable coordinator map stay
        // serialized. Only the prepared physical executor calls are sent to
        // worker threads.
        for (index, (name, activation)) in activations.iter().enumerate() {
            match self.prepare_inner(name, *activation)? {
                PreparedDecision::Immediate(result) => decided[index] = Some(result),
                PreparedDecision::Execute {
                    name,
                    activation,
                    plan,
                } => {
                    let runtime = giwri_ritual::effective_runtime(self.graph, &name)
                        .expect("every declared Summon resolves to one Runtime");
                    executable.push((index, name, activation, plan, runtime));
                }
            }
        }

        let limit = self.max_in_flight.clamp(1, 64);
        let executor = &self.executor;
        let outcomes = bounded_parallel_map(
            &executable,
            limit,
            |(index, name, activation, plan, runtime)| {
                (
                    *index,
                    name.clone(),
                    *activation,
                    executor.execute(plan, *runtime),
                )
            },
        )
        .map_err(|()| {
            ExecError::new(
                "scheduler",
                ExecErrorKind::ExecutionProvenance(
                    "an Awakening worker panicked before returning its outcome".to_owned(),
                ),
            )
        })?;
        for (index, name, activation, outcome) in outcomes {
            let outcome = outcome.map_err(|error| map_execution_failure(&name, &error))?;
            decided[index] = Some(self.settle_execution(&name, activation, &outcome)?);
        }

        let mut dispositions = Vec::with_capacity(activations.len());
        for ((name, activation), result) in activations.iter().zip(decided) {
            let result = result.expect("every Activation receives one batch outcome");
            self.write_decided_event(name, *activation, &result)?;
            dispositions.push(result.disposition);
        }
        Ok(dispositions)
    }

    fn dispatch<'scope>(
        &mut self,
        scope: &'scope std::thread::Scope<'scope, '_>,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<giwri_engine::DecisionDispatch, Self::Error>
    where
        Self: 'scope,
    {
        match self.prepare_inner(summon, activation)? {
            PreparedDecision::Immediate(decided) => {
                self.write_decided_event(summon, activation, &decided)?;
                Ok(giwri_engine::DecisionDispatch::Settled(decided.disposition))
            }
            PreparedDecision::Execute {
                name,
                activation,
                plan,
            } => {
                let runtime = giwri_ritual::effective_runtime(self.graph, &name)
                    .expect("every declared Summon resolves to one Runtime");
                let executor = std::sync::Arc::clone(&self.executor);
                let sender = self.completion_sender.clone();
                scope.spawn(move || {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        executor.execute(&plan, runtime)
                    }))
                    .map_err(|_| {
                        ExecError::new(
                            "scheduler",
                            ExecErrorKind::ExecutionProvenance(
                                "an Awakening worker panicked before returning its outcome"
                                    .to_owned(),
                            ),
                        )
                    })
                    .and_then(|result| {
                        result.map_err(|error| map_execution_failure(&name, &error))
                    });
                    let _ = sender.send(WorkerCompletion {
                        summon: name,
                        activation,
                        outcome,
                    });
                });
                self.pending_workers += 1;
                Ok(giwri_engine::DecisionDispatch::Pending)
            }
        }
    }

    fn receive_completion(
        &mut self,
    ) -> Result<Option<(Name, ActivationId, Disposition)>, Self::Error> {
        if self.pending_workers == 0 {
            return Ok(None);
        }
        let WorkerCompletion {
            summon,
            activation,
            outcome,
        } = self.completion_receiver.recv().map_err(|error| {
            ExecError::new(
                "scheduler",
                ExecErrorKind::ExecutionProvenance(format!(
                    "the worker completion channel closed unexpectedly: {error}"
                )),
            )
        })?;
        self.pending_workers -= 1;
        let outcome = outcome?;
        let decided = self.settle_execution(&summon, activation, &outcome)?;
        self.write_decided_event(&summon, activation, &decided)?;
        Ok(Some((summon, activation, decided.disposition)))
    }

    fn max_in_flight(&self) -> usize {
        self.max_in_flight
    }

    fn skip(&mut self, summon: &Name, activation: ActivationId) -> Result<(), Self::Error> {
        let belongs_to_authored_route = self
            .graph
            .policy(summon)
            .is_some_and(|policy| policy.route().is_some());
        if !belongs_to_authored_route && self.activation_fork_root(summon, activation)?.is_none() {
            if let Some(out) = self.events.as_deref_mut() {
                write_event(
                    out,
                    &EventFact {
                        kind: "activation_skipped",
                        summon: summon.as_str().to_owned(),
                        activation,
                        disposition: Disposition::Skipped,
                        waking: None,
                        boundary: None,
                    },
                )?;
            }
            return Ok(());
        }
        let disposition = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation,
            Disposition::Skipped,
        )
        .in_continuation(self.continuation);
        record_terminal_disposition(self.content, self.registry, &disposition).map_err(
            |error| {
                ExecError::new(
                    format!("ritual.summon.{summon}"),
                    ExecErrorKind::ExecutionProvenance(error.to_string()),
                )
            },
        )?;
        self.route_sources.insert(
            activation,
            RouteSourceFacts {
                fate: ActivationFate::Terminal(disposition),
                disposition: Disposition::Skipped,
                classification: Some(TerminalClassification::detailed(
                    DispositionDetail::upstream_not_activated(),
                )),
                waking_result: None,
                input_conflict: None,
            },
        );
        if let Some(out) = self.events.as_deref_mut() {
            write_event(
                out,
                &EventFact {
                    kind: "activation_skipped",
                    summon: summon.as_str().to_owned(),
                    activation,
                    disposition: Disposition::Skipped,
                    waking: None,
                    boundary: None,
                },
            )?;
        }
        Ok(())
    }
}

/// The located refusal one execution failure is, in this surface's vocabulary.
///
/// None of these is a workflow outcome: two of them mean no Waking exists,
/// one means one does and its outcome is unknown, and two more mean the
/// reuse decision never reached an answer or its group never became durable.
/// Every one wraps the executor's own already-located rendering, so this adds
/// only which Summon it happened at.
fn map_execution_failure(name: &Name, error: &ExecutionFailure) -> ExecError {
    let kind = match error {
        ExecutionFailure::Staging(error) => ExecErrorKind::ExecutionStaging(error.to_string()),
        ExecutionFailure::RuntimeUnavailable(error) => {
            ExecErrorKind::ExecutionRuntimeUnavailable(error.to_string())
        }
        ExecutionFailure::Lookup(error) => ExecErrorKind::ExecutionReuseLookup(error.to_string()),
        ExecutionFailure::Authorization(error) => {
            ExecErrorKind::ExecutionAuthorization(error.to_string())
        }
        ExecutionFailure::Substitution(error) => {
            ExecErrorKind::ExecutionSubstitution(error.to_string())
        }
        ExecutionFailure::Unobserved { cause, .. } => {
            ExecErrorKind::ExecutionUnobserved(cause.to_string())
        }
    };
    ExecError::new(format!("ritual.summon.{name}"), kind)
}

/// Maps a failure to compose one Activation's declared inputs into one
/// coherent execution view, or to make the resulting set authoritative — a
/// genuine infrastructure fault (a store that cannot answer while a
/// projection is being walked, or cannot make the resolved set durable), not
/// a shape this module's own input construction can provoke by declaring
/// something wrong.
fn map_input_resolution_error(
    name: &Name,
    error: &giwri_engine::InputResolutionError,
) -> ExecError {
    ExecError::new(
        format!("ritual.summon.{name}"),
        ExecErrorKind::InputResolution(error.to_string()),
    )
}

/// Maps a failure to record a witnessed input conflict as the Activation's
/// terminal disposition — a genuine infrastructure fault in the record path
/// itself, distinct from the conflict being recorded.
fn map_input_conflict_error(name: &Name, error: &giwri_engine::ConflictGroupOutcome) -> ExecError {
    ExecError::new(
        format!("ritual.summon.{name}"),
        ExecErrorKind::InputConflicted(error.to_string()),
    )
}

fn traversal_error_to_giwri(error: TraversalError<ExecError>) -> GiwriError {
    let exec_error = match error {
        TraversalError::UndeclaredEntry(name) => {
            ExecError::new("--entry", ExecErrorKind::UndeclaredEntry(name.to_string()))
        }
        TraversalError::NoEntrySelected(declared) => ExecError::new(
            "--entry",
            ExecErrorKind::NoEntrySelected(
                declared
                    .iter()
                    .map(Name::as_str)
                    .map(str::to_owned)
                    .collect(),
            ),
        ),
        TraversalError::UndecidableProducer(name) => ExecError::new(
            "ritual",
            ExecErrorKind::UndecidableProducer(name.to_string()),
        ),
        TraversalError::UnsupportedExecution(unsupported) => ExecError::new(
            "ritual",
            ExecErrorKind::UnsupportedExecution(unsupported.to_string()),
        ),
        route @ (TraversalError::RouteDecisionUnavailable(_)
        | TraversalError::LoopVisitUnavailable(_)
        | TraversalError::DecisionCountMismatch { .. }
        | TraversalError::InvalidRouteTargets { .. }) => ExecError::new(
            "ritual",
            ExecErrorKind::UnsupportedExecution(route.to_string()),
        ),
        TraversalError::Unorderable(remaining) => ExecError::new(
            "ritual",
            ExecErrorKind::GraphUnorderable(
                remaining
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ),
        resume @ (TraversalError::ResumeOriginMismatch(_)
        | TraversalError::ResumeDispositionMismatch(_)
        | TraversalError::UnknownPriorActivation(_)) => ExecError::new(
            "resume",
            ExecErrorKind::GraphInstanceAdmission(resume.to_string()),
        ),
        TraversalError::Decision(error) => error,
        failure @ (TraversalError::DecisionCompletionUnavailable
        | TraversalError::UnexpectedDecisionCompletion(_)) => ExecError::new(
            "scheduler",
            ExecErrorKind::ExecutionProvenance(failure.to_string()),
        ),
    };
    GiwriError::from(exec_error)
}

/// Runs `giwri awaken <path> [--entry ...]` and returns the rendered report
/// plus whether every attempted Activation resolved.
///
/// NDJSON events, when `out` is given, are written as each fact finalizes:
/// [`Executor::execute`] has already recorded the Waking and its terminal
/// group synchronously before this function ever writes a line, so nothing
/// here can emit an event ahead of the record it reports.
///
/// `warnings` is appended to, never replaced, so a caller can seed it with
/// warnings collected before this call (a `--project` Capture narrowing, for
/// instance) and still see everything in one place afterward. The one
/// warning this function itself can add is the sandbox helper resolution
/// naming a development build it shadowed; it is appended as soon as the
/// sandbox is selected, before the document is even traversed, so it is
/// there whether or not this call goes on to return `Err`.
///
/// # Errors
///
/// Returns [`GiwriError`] when the document does not parse/validate, the
/// entry selection is not one this Ritual offers, the sandbox this
/// invocation would run under is unavailable, an NDJSON event cannot be
/// written to the requested stream, or the engine infrastructure itself
/// fails.
///
/// # The pathname form, and why it is a test seam
///
/// The command surface no longer calls this. A project is resolved *and held*
/// once, at dispatch, and the anchor is what every stage receives — so a second
/// entry point taking a pathname would be a second resolution of the name the
/// anchor exists to settle. What it is still good for is a test that starts
/// from a fixture directory rather than from a parsed command line: it opens
/// the anchor the same way dispatch does and delegates, so the behaviour under
/// test is the behaviour that ships.
#[cfg(test)]
pub fn run(
    project_root: &Path,
    ritual_path: &Path,
    entry: &[String],
    unsandboxed: bool,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_anchored(
        &crate::project_resolution::anchor_project(project_root)?,
        ritual_path,
        entry,
        unsandboxed,
        secret,
        events_out,
        warnings,
    )
}

/// The same invocation, against a project the caller already holds.
///
/// This is what the command dispatch calls, so the root that passed the
/// marker check is the root the engine runs against. See
/// [`crate::project_resolution::resolve_anchored_project`].
///
/// # Errors
///
/// As [`run`].
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) fn run_anchored(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    unsandboxed: bool,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let mut choose = unlinked_association_answer;
    run_anchored_with_association(
        anchored,
        ritual_path,
        entry,
        &[],
        unsandboxed,
        secret,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        events_out,
        warnings,
    )
}

#[cfg(test)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "this test adapter implements the fallible history chooser contract"
)]
fn unlinked_association_answer(
    _: &crate::history_association::AssociationQuestion,
) -> Result<crate::history_association::AssociationAnswer, String> {
    Ok(crate::history_association::AssociationAnswer::Unlinked)
}

/// Production entry point carrying an explicit or interactive `RitualRevision`
/// association decision into the pre-Capture admission stage.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_anchored_with_association(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    arguments: &[String],
    unsandboxed: bool,
    secret: &[String],
    request: crate::history_association::AssociationRequest,
    choose: &mut dyn FnMut(
        &crate::history_association::AssociationQuestion,
    ) -> Result<crate::history_association::AssociationAnswer, String>,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_anchored_with_association_and_pool(
        anchored,
        ritual_path,
        entry,
        arguments,
        unsandboxed,
        secret,
        2,
        request,
        choose,
        events_out,
        warnings,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_anchored_with_association_and_pool(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    arguments: &[String],
    unsandboxed: bool,
    secret: &[String],
    max_in_flight: usize,
    request: crate::history_association::AssociationRequest,
    choose: &mut dyn FnMut(
        &crate::history_association::AssociationQuestion,
    ) -> Result<crate::history_association::AssociationAnswer, String>,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    run_observed_with_local_config(
        anchored,
        ritual_path,
        entry,
        arguments,
        unsandboxed,
        secret,
        events_out,
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        warnings,
        &search,
        request,
        choose,
        max_in_flight,
    )
}

/// Runs `awaken` against an already-held project root with repeatable named
/// JSON argument selections. This public library entry point is the
/// zero-interaction form: it records the execution as unlinked to definition
/// history, just as `--unlinked` does on the command line.
///
/// Values are parsed and resolved against the pinned Ritual declarations
/// before Capture or durable writes. Independent prepared Awakenings use the
/// default local concurrency policy of two workers.
///
/// # Errors
///
/// Returns the same errors as the command path, including malformed,
/// duplicate, unknown, missing, and out-of-shape arguments.
#[allow(clippy::too_many_arguments)]
pub fn run_anchored_with_arguments(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    arguments: &BTreeMap<Name, CanonicalJson>,
    unsandboxed: bool,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_anchored_with_arguments_and_policy(
        anchored,
        ritual_path,
        entry,
        arguments,
        unsandboxed,
        secret,
        AwakeningExecutionPolicy::default(),
        events_out,
        warnings,
    )
}

/// Local execution policy for one Awakening invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AwakeningExecutionPolicy {
    max_in_flight: usize,
}

impl AwakeningExecutionPolicy {
    /// Builds a policy with a bounded local worker count.
    ///
    /// # Errors
    ///
    /// Returns a located error unless `max_in_flight` is between 1 and 64.
    pub fn new(max_in_flight: usize) -> Result<Self, GiwriError> {
        if !(1..=64).contains(&max_in_flight) {
            return Err(GiwriError::from(ExecError::new(
                "max_in_flight",
                ExecErrorKind::InvocationArgument(
                    "the local Awakening limit must be between 1 and 64".to_owned(),
                ),
            )));
        }
        Ok(Self { max_in_flight })
    }

    /// The maximum number of simultaneous local Awakenings.
    #[must_use]
    pub const fn max_in_flight(self) -> usize {
        self.max_in_flight
    }
}

impl Default for AwakeningExecutionPolicy {
    fn default() -> Self {
        Self { max_in_flight: 2 }
    }
}

/// Public library entry point with an explicit bounded local-worker policy.
///
/// # Errors
///
/// Returns the same execution and admission failures as
/// [`run_anchored_with_arguments`].
#[allow(clippy::too_many_arguments)]
pub fn run_anchored_with_arguments_and_policy(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    arguments: &BTreeMap<Name, CanonicalJson>,
    unsandboxed: bool,
    secret: &[String],
    policy: AwakeningExecutionPolicy,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let selections = arguments
        .iter()
        .map(|(name, value)| {
            let json = String::from_utf8_lossy(&value.to_canonical_bytes()).into_owned();
            format!("{}={json}", name.as_str())
        })
        .collect::<Vec<_>>();
    let mut choose = |_: &crate::history_association::AssociationQuestion| {
        Ok(crate::history_association::AssociationAnswer::Unlinked)
    };
    run_anchored_with_association_and_pool(
        anchored,
        ritual_path,
        entry,
        &selections,
        unsandboxed,
        secret,
        policy.max_in_flight(),
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        events_out,
        warnings,
    )
}

/// Parses one `--secret` selection into the declared reference it configures
/// and the invocation-environment variable it reads from.
///
/// # Errors
///
/// Returns [`GiwriError`] when `value` is not `<reference>=<VARIABLE>`, or
/// names a reference that is not a valid authored name.
fn parse_secret_selection(
    value: &str,
) -> Result<
    (
        giwri_grammar::Name,
        giwri_engine::InvocationEnvironmentSelection,
    ),
    GiwriError,
> {
    let (reference, variable) = value.split_once('=').ok_or_else(|| {
        GiwriError::from(ExecError::new(
            "--secret",
            ExecErrorKind::MalformedSecretSelection(value.to_owned()),
        ))
    })?;
    // A second `=` in the suffix is not a variable name with an odd
    // character — it is `<reference>=<VARIABLE>=<...>`, one field too many.
    // Folding it into the variable name would defer this refusal into later
    // secret resolution instead of locating it here at `--secret`.
    if variable.is_empty() || variable.contains('=') {
        return Err(GiwriError::from(ExecError::new(
            "--secret",
            ExecErrorKind::MalformedSecretSelection(value.to_owned()),
        )));
    }
    let reference = giwri_grammar::Name::new(reference).map_err(|_| {
        GiwriError::from(ExecError::new(
            "--secret",
            ExecErrorKind::MalformedSecretSelection(value.to_owned()),
        ))
    })?;
    giwri_grammar::EnvironmentVariableName::new(variable).map_err(|_| {
        GiwriError::from(ExecError::new(
            "--secret",
            ExecErrorKind::MalformedSecretSelection(value.to_owned()),
        ))
    })?;
    Ok((
        reference,
        giwri_engine::InvocationEnvironmentSelection::named(variable),
    ))
}

/// The engine-private secret source `--secret` configures: an explicit,
/// per-reference selection of one variable of the invocation environment
/// `giwri` itself was run with, and nothing ambient.
///
/// # Errors
///
/// Returns [`GiwriError`] naming the first malformed selection.
fn secret_source(
    selections: &[String],
) -> Result<giwri_engine::InvocationSecretSource, GiwriError> {
    let mut source = giwri_engine::InvocationSecretSource::new();
    for value in selections {
        let (reference, selection) = parse_secret_selection(value)?;
        source = source.selecting(reference, selection);
    }
    Ok(source)
}

/// Resolves the command's repeatable `<NAME>=<JSON>` operands against the
/// Ritual's declarations. This is deliberately pure and runs before any
/// Capture or content/registry write.
fn resolve_invocation_arguments(
    graph: &ValidatedRitual,
    selections: &[String],
) -> Result<InvocationValues, GiwriError> {
    let mut provided = BTreeMap::new();
    for selection in selections {
        let (name, json) = selection.split_once('=').ok_or_else(|| {
            GiwriError::from(ExecError::new(
                "--argument",
                ExecErrorKind::InvocationArgument(format!(
                    "expected '<name>=<json>', got '{selection}'"
                )),
            ))
        })?;
        let name = Name::new(name).map_err(|error| {
            GiwriError::from(ExecError::new(
                "--argument",
                ExecErrorKind::InvocationArgument(format!(
                    "invalid argument name in '{selection}': {error}"
                )),
            ))
        })?;
        let value = CanonicalJson::parse(json.as_bytes()).map_err(|error| {
            GiwriError::from(ExecError::new(
                "--argument",
                ExecErrorKind::InvocationArgument(format!(
                    "argument '{name}' is not valid JSON: {error}"
                )),
            ))
        })?;
        if provided.insert(name.clone(), value).is_some() {
            return Err(GiwriError::from(ExecError::new(
                "--argument",
                ExecErrorKind::InvocationArgument(format!(
                    "argument '{name}' was provided more than once"
                )),
            )));
        }
    }

    let mut declarations = BTreeMap::new();
    for (name, definition) in &graph.ritual().arguments {
        let declaration = ArgumentDeclaration::try_from(definition).map_err(|error| {
            GiwriError::from(ExecError::new(
                "Ritual",
                ExecErrorKind::InvocationArgument(format!(
                    "argument '{name}' has an invalid declaration: {error:?}"
                )),
            ))
        })?;
        declarations.insert(name.clone(), declaration);
    }
    let values = InvocationValues::resolve(&declarations, &provided).map_err(|error| {
        GiwriError::from(ExecError::new(
            "--argument",
            ExecErrorKind::InvocationArgument(error.to_string()),
        ))
    })?;
    Ok(values)
}

/// Where [`run`] puts the executor's own private, ephemeral workspace: the
/// system temporary root, beneath which [`run_observed`] creates one fresh
/// directory per invocation, named for no project the engine tracks, so it is
/// never captured as ordinary project content and never aliases the project's
/// own `.giwri` engine-private root (see [`run_observed`]'s workspace
/// comment).
///
/// There is deliberately no intermediate `giwri-awaken` directory. An engine
/// that creates a stable parent has to decide who removes it, and every
/// answer to that is either a leak or a race between concurrent invocations;
/// the invocation directory alone is enough to be unique, and it is owned by
/// something that removes it.
fn default_workspace_root() -> std::path::PathBuf {
    std::env::temp_dir()
}

/// As [`run`], additionally interleaving `observation` with every physical
/// insertion and registry transaction this invocation performs, and rooting
/// the executor's private workspace beneath `workspace_root` rather than the
/// default system temporary location. Both are seams a test uses: the first
/// to prove NDJSON event ordering against the store's own durability
/// boundaries rather than a second, parallel notion of "recorded"; the
/// second to exercise a workspace the engine cannot create, without
/// disturbing the shared system temporary directory every other test (and
/// every concurrently running `awaken` invocation) also uses.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn run_observed(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    unsandboxed: bool,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    observation: DurabilityObservation,
    workspace_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    run_observed_with_local_config(
        anchored,
        ritual_path,
        entry,
        &[],
        unsandboxed,
        secret,
        events_out,
        observation,
        workspace_root,
        warnings,
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        1,
    )
}

/// The same run with the local configuration search supplied by the caller.
///
/// This is a value seam, not a second environment reader: production passes
/// the process search above, while a test can state a file without mutating
/// process-wide environment.
#[allow(clippy::too_many_arguments)]
#[expect(
    clippy::too_many_lines,
    reason = "this is the linear preflight-to-Capture-to-root-to-traversal state machine; +              keeping its ordered refusal and durability boundaries visible in one place +              makes it harder to accidentally preserve or execute before authority"
)]
fn run_observed_with_local_config(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    argument_selections: &[String],
    unsandboxed: bool,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    observation: DurabilityObservation,
    workspace_root: &Path,
    warnings: &mut Vec<MachineWarning>,
    local_config_search: &crate::local_config::LocalConfigSearch,
    association_request: crate::history_association::AssociationRequest,
    choose_association: &mut dyn FnMut(
        &crate::history_association::AssociationQuestion,
    ) -> Result<
        crate::history_association::AssociationAnswer,
        String,
    >,
    max_in_flight: usize,
) -> Result<(AwakenPayload, bool), GiwriError> {
    // The project configuration is read exactly once, here, and the value is
    // carried to every stage that needs it.
    //
    // It is read first because it is the invocation's own authority: the
    // `[capture]` envelope is the maximum this run may import from the mutable
    // root, and an invocation that cannot establish that has not established
    // what it is allowed to do. Reading it twice — once to pre-flight and again
    // to admit — would be two reads of a file that can change between them, so
    // the pre-flight could pass on one configuration while admission ran on
    // another; one read makes that impossible to spell.
    //
    // The authored-narrowing warnings are seeded from it immediately, before
    // any stage that can fail. They belong to the configuration rather than to
    // whatever happens next, so they must survive a sandbox that cannot be
    // selected, a document that will not load, and every refusal below.
    //
    // It is read *through the held root* rather than by pathname, and the root
    // is opened first, before anything else this function does. The whole run
    // is a sequence of stages that would each otherwise resolve `project_root`
    // for themselves — the configuration here, the content substrate and
    // materialization cache below, the admission Capture, and every explicit
    // boundary Capture the traversal reaches — and a component of that pathname
    // renamed or replaced between any two of them lets the grant come from one
    // directory and the content from another. The anchor is the single
    // resolution they all share, and it is held for the lifetime of the engine.
    let project_root = anchored.path();
    let config = crate::project_resolution::read_anchored_project(anchored)?;
    warnings.extend(crate::capture_warning_report::capture_warnings(&config));
    let secrets = secret_source(secret)?;
    // Read once per invocation, beside the configuration it is combined with.
    let local = crate::local_config::LocalConfig::read(local_config_search)?;
    let (unmapped, policy) = crate::local_config::resolve_unmapped_policy(&config, &local);
    let loaded = crate::document_loading::load(ritual_path)?;

    let mut selected = std::collections::BTreeSet::new();
    for name in entry {
        let parsed = giwri_grammar::Name::new(name).map_err(|error| {
            GiwriError::from(ExecError::new(
                "--entry",
                ExecErrorKind::InvalidEntryName(error.to_string()),
            ))
        })?;
        selected.insert(parsed);
    }
    let resolved_entries = resolve_entry_selection(&loaded.graph, &selected).map_err(|error| {
        let kind = match error {
            giwri_engine::EntrySelectionError::UndeclaredEntry(name) => {
                ExecErrorKind::UndeclaredEntry(name.to_string())
            }
            giwri_engine::EntrySelectionError::NoEntrySelected(entries) => {
                ExecErrorKind::NoEntrySelected(entries.iter().map(ToString::to_string).collect())
            }
        };
        GiwriError::from(ExecError::new("--entry", kind))
    })?;
    // Resolve and validate every declared JSON argument before opening the
    // content substrate or taking the admission Capture. Root admission pins
    // this effective set; the visit-aware decider later binds invocation and
    // visit sources into each Activation's recorded typed input set. The
    // scheduler preflight below refuses only typed shapes this execution path
    // does not yet support, before any durable instance state is admitted.
    let invocation_values = resolve_invocation_arguments(&loaded.graph, argument_selections)?;
    if let Some(unsupported) =
        unsupported_execution_bounded_routed(&loaded.graph, &resolved_entries)
    {
        return Err(GiwriError::from(ExecError::new(
            "Ritual",
            ExecErrorKind::UnsupportedExecution(unsupported.to_string()),
        )));
    }
    let ritual_revision = crate::history_association::resolve(
        project_root,
        ritual_path,
        &config,
        &loaded.identity,
        association_request,
        choose_association,
    )?;

    // Assembly refuses any view that resolves into the project's
    // engine-private root (the same `.giwri` the CAS and registry live
    // beneath), so the executor's own private workspace — where attempt
    // views are actually assembled — must sit *outside* it, not nested
    // inside it. It is equally not ordinary project content: an ephemeral,
    // per-invocation directory beneath the system temporary root, named for
    // this invocation's own executor identity, is neither.
    //
    // It is a `TempDir` rather than a directory this function creates and
    // hopes to remove, because the removal has to happen on every exit path:
    // this function returns early for a document that will not load, an entry
    // that is not offered, a sandbox the host will not provide, and every
    // infrastructure failure below. A drop guard is the only construction
    // that covers all of them, and the boring one already exists. Nothing
    // survives an invocation deliberately: durable content, records and
    // evidence all live beneath the project's own engine root, and the
    // executor's attempt views are staged here precisely because they must
    // not.
    let executor_instance = ExecutorInstanceId::generate();
    let invocation = tempfile::Builder::new()
        .prefix(&format!("giwri-awaken-{executor_instance}-"))
        .tempdir_in(workspace_root)
        .map_err(|error| {
            GiwriError::from(ExecError::new(
                workspace_root.display().to_string(),
                ExecErrorKind::Storage(error.to_string()),
            ))
        })?;
    let workspace = invocation.path().to_path_buf();

    // The substrate and the expansion tier both open their own files under a
    // pathname, so the anchor is stated on both sides of them — the same
    // bracket `giwri capture` puts around its own substrate opening, and for
    // the same reason: engine-private state written beneath a directory that
    // stopped being this project is state written into somebody else's project.
    crate::project_resolution::still_anchored(anchored)?;
    let (content, index) = open_content_substrate_anchored(anchored, &observation)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let cache = MaterializationCache::under_anchored(anchored);
    crate::project_resolution::still_anchored(anchored)?;
    let sandbox = if launches_a_payload(&loaded.graph, &selected) {
        select_sandbox(unsandboxed, &workspace, warnings)?
    } else {
        AnySandbox::None(Unsandboxed::new())
    };
    let sandbox_kind = sandbox.kind();

    let executor = Executor::new(
        content.as_ref(),
        &registry,
        &sandbox,
        &cache,
        workspace.join("attempts"),
        executor_instance,
    )
    .resolving_secrets(&secrets);

    let instance_started_at = ObservationTimestamp::observe(ClockQuality::Unknown);
    // Admission precedes the traversal that decides any order at all, so the
    // pinned project state cannot depend on which entry, branch, or consumer
    // happened to reach it first.
    let admission = admit_graph_instance(
        anchored,
        &config,
        &policy,
        unmapped,
        executor_instance,
        content.as_ref(),
        &registry,
    )?;
    warnings.extend(admission.warnings.iter().cloned());

    // No source/configuration bytes are preserved until the project Capture
    // has completed and become authoritative. The two root records then join
    // that Capture and each other in one registry transaction.
    let selection_source = if selected.is_empty() {
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry
    } else {
        giwri_engine::EntrySelectionSource::Explicit
    };
    let effective_names: Vec<Name> = resolved_entries.iter().cloned().collect();
    let effective_configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &effective_names,
        selection_source,
        &invocation_values,
    );
    let source_result = graph_instance_source(
        ritual_path,
        anchored,
        admission.tree,
        loaded.source_text.as_bytes(),
        content.as_ref(),
    );
    let source = graph_instance_admission_result(ritual_path, source_result)?;
    let instance_id = RecordId::generate(RecordKind::GraphInstance);
    let continuation = ExecutionContinuationId::generate();
    let continuation_record_id =
        RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
            .expect("an ExecutionContinuationId is already a UUIDv7");
    let instance_result = GraphInstanceRecord::new(
        instance_id,
        loaded.identity.definition_text(),
        loaded.identity.normalized_definition(),
        loaded.identity.normalized_fault_overlay(),
        loaded.identity.normalized_run_metadata(),
        giwri_ritual::elaborated_graph_digest(&loaded.graph),
        effective_configuration.digest(),
        admission.observation,
        admission.tree,
        source,
        instance_started_at,
        sandbox_kind.keyword(),
        env!("CARGO_PKG_VERSION"),
        ritual_revision,
    );
    let instance = graph_instance_admission_result(ritual_path, instance_result)?;
    let continuation_result =
        ExecutionContinuationRecord::root(continuation_record_id, instance.id()).and_then(
            |continuation| {
                continuation.with_max_in_flight(
                    u8::try_from(max_in_flight)
                        .expect("the public execution policy validates its worker cap"),
                )
            },
        );
    let continuation_record = graph_instance_admission_result(ritual_path, continuation_result)?;
    let invocation_id = RecordId::generate(RecordKind::InvocationValues);
    let invocation = InvocationValuesRecord::new(
        invocation_id,
        &instance,
        &continuation_record,
        &effective_configuration,
    )
    .map_err(|error| graph_instance_admission_error(ritual_path, error.to_string()))?;
    let admission_result = giwri_engine::admit_execution_root_with_invocation(
        content.as_ref(),
        &registry,
        &instance,
        &continuation_record,
        loaded.source_text.as_bytes(),
        &effective_configuration,
        &invocation_values,
        &invocation,
    );
    match admission_result {
        Ok(_) => {}
        Err(error) => {
            return Err(graph_instance_admission_error(
                ritual_path,
                error.to_string(),
            ));
        }
    }

    let (completion_sender, completion_receiver) = std::sync::mpsc::channel();
    let mut engine = Engine {
        graph: &loaded.graph,
        executor: std::sync::Arc::new(executor),
        continuation,
        continuation_record: &continuation_record,
        invocation_values: &invocation_values,
        invocation_record: Some(&invocation),
        graph_instance: instance.id(),
        graph_instance_record: &instance,
        prior_activations: std::collections::BTreeSet::new(),
        prior_inputs: BTreeMap::new(),
        retry_coordinates: BTreeMap::new(),
        resolutions: BTreeMap::new(),
        activation_resolutions: BTreeMap::new(),
        activation_by_summon_scope: BTreeMap::new(),
        scoped_prior_activations: BTreeMap::new(),
        recorded_loop_visits: Vec::new(),
        prior_next_loop_visits: BTreeMap::new(),
        activation_records: BTreeMap::new(),
        activation_visits: BTreeMap::new(),
        activation_fork_roots: HashMap::new(),
        route_sources: BTreeMap::new(),
        prior_route_targets: BTreeMap::new(),
        route_decisions_by_activation: BTreeMap::new(),
        obligations_by_source_and_target: BTreeMap::new(),
        obligation_cohorts: HashMap::new(),
        obligation_fork_roots: HashMap::new(),
        captures: BTreeMap::new(),
        content: content.as_ref(),
        registry: &registry,
        project_root,
        anchor: anchored,
        config: &config,
        cache: &cache,
        executor_instance,
        admission,
        events: events_out,
        max_in_flight,
        completion_sender,
        completion_receiver,
        pending_workers: 0,
        diagnostics: BTreeMap::new(),
        boundaries: BTreeMap::new(),
    };

    let traversal_result = if loaded.graph.cycle().is_some() {
        traverse_bounded_routed(&loaded.graph, &selected, &mut engine)
    } else {
        traverse_routed(&loaded.graph, &selected, &mut engine)
    };
    let traversal = traversal_result.map_err(traversal_error_to_giwri)?;

    let entries = effective_entries(&loaded.graph, &selected);
    let mut rendered_payload = payload(
        &entries,
        sandbox_kind,
        &traversal,
        &engine.diagnostics,
        &engine.boundaries,
    );
    let recovered = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        continuation,
        &giwri_store::Promised::nothing(),
    )
    .map_err(|error| graph_instance_admission_error(ritual_path, error.to_string()))?;
    rendered_payload.outcome = Some(outcome_report(&recovered));
    let sound = is_sound(&rendered_payload);
    // The completed path, stated rather than implied. Every early return above
    // removes the same directory through the same guard.
    drop(invocation);
    Ok((rendered_payload, sound))
}

fn graph_instance_admission_error(location: &Path, detail: String) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.display().to_string(),
        ExecErrorKind::GraphInstanceAdmission(detail),
    ))
}

fn graph_instance_admission_result<T, E: std::fmt::Display>(
    location: &Path,
    result: Result<T, E>,
) -> Result<T, GiwriError> {
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(graph_instance_admission_error(location, error.to_string())),
    }
}

/// Whether this invocation can put an ordinary command in front of the engine,
/// and therefore needs a sandbox to run it in.
///
/// Boundary Summons never dispatch a payload: a Capture observes the mutable
/// root and a Publish applies an immutable value, both inside the engine and
/// neither through a Runtime. So an invocation that reaches no ordinary command
/// must not resolve — or probe — a sandbox helper merely to construct an
/// executor it will never ask to launch anything.
///
/// The question is asked of the Summons this invocation can *reach*, not of
/// every Summon the Ritual declares. A Ritual holding a boundary entry beside
/// an unrelated build entry is an ordinary shape, and an invocation selecting
/// only the boundary entry launches nothing — so deciding from every declared
/// Summon would let the unselected branch's requirements fail a crossing that
/// never had any, on a host with no helper at all. The reach comes from
/// [`giwri_engine::reachable_from`], which resolves the selection by the
/// traversal's own rule, so this asks about exactly the Summons the traversal
/// is about to walk.
fn launches_a_payload(
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
) -> bool {
    let reachable = giwri_engine::reachable_from(graph, selected);
    graph
        .ritual()
        .summons
        .iter()
        .any(|(name, summon)| summon.boundary.is_none() && reachable.contains(name))
}

/// The effective entry selection a completed traversal ran with, in
/// canonical name order: the deduplicated selected set when one was given,
/// and otherwise the declared set — which a traversal that has already
/// succeeded without a selection guarantees is the sole, auto-selected
/// entry, by `giwri-engine`'s own selection rule. The terminal payload
/// reports this rather than echoing the raw `--entry` argv, so an implicit
/// selection and a repeated flag both read as what actually executed.
fn effective_entries(
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
) -> Vec<String> {
    let effective = if selected.is_empty() {
        graph.entries()
    } else {
        selected
    };
    effective
        .iter()
        .map(|name| name.as_str().to_owned())
        .collect()
}

/// Rebuilds only the project Capture grant pinned by a `GraphInstance`'s
/// admission evidence, while retaining the current project configuration's
/// non-authority fields. The historic absolute source root is intentionally
/// not accepted here: all accesses remain anchored at the current verified
/// project root.
///
/// # Errors
///
/// Refuses legacy evidence missing its allowlist or reserved set, disagreement
/// with this build's mandatory reserved paths, or a malformed recorded
/// pattern. No live manifest grant is used as a fallback.
fn capture_config_with_pinned_grant(
    current: &ProjectConfig,
    include: Option<&[String]>,
    exclude: &[String],
    reserved: Option<&[String]>,
) -> Result<ProjectConfig, String> {
    let include = include.ok_or_else(|| {
        "the GraphInstance admission Capture predates recorded include authority; resume refuses \
         to infer a grant from the current giwri.toml"
            .to_owned()
    })?;
    let reserved = reserved.ok_or_else(|| {
        "the GraphInstance admission Capture predates recorded reserved paths; resume refuses \
         to infer them from the current giwri.toml"
            .to_owned()
    })?;
    let expected_reserved = ReservedPaths::from(current).to_authored();
    if reserved != expected_reserved {
        return Err(format!(
            "the admission Capture's reserved paths ({}) do not match this build's mandatory \
             reserved set ({})",
            reserved.join(", "),
            expected_reserved.join(", ")
        ));
    }
    let parse_patterns = |patterns: &[String], member: &str| {
        patterns
            .iter()
            .map(|pattern| {
                CapturePattern::new(pattern).map_err(|error| {
                    format!("recorded [capture].{member} entry '{pattern}': {error}")
                })
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let mut pinned = current.clone();
    pinned.capture.include = parse_patterns(include, "include")?;
    pinned.capture.exclude = parse_patterns(exclude, "exclude")?;
    Ok(pinned)
}

/// The human-readable summary of a completed `awaken` report.
#[must_use]
pub fn render_summary(payload: &AwakenPayload) -> String {
    summary_line(payload)
}

#[cfg(test)]
#[path = "awaken_command/tests.rs"]
mod tests;

/// The engine-side boundary crossings: an explicit Capture Summon that observes
/// mutable project state at a causal point, and a safe Publish Summon that
/// applies an immutable value to a mutable project destination. Both execute
/// here, in this process, with no Waking anywhere.
#[cfg(test)]
#[path = "awaken_command/boundary_tests.rs"]
mod boundary_tests;
