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
    ActivationId, ClockQuality, ContentDigest, ExecutionContinuationId, ExecutorInstanceId,
    ObservationTimestamp, RecordId, RecordKind, TreeEntryKind,
};
use giwri_engine::{
    ActivationDecider, ActivationPlan, ActivationRecord, ActivationResolution, BoundScope,
    BoundaryCrossing, BoundaryFailure, EffectiveConfigurationSnapshot, ExecutionContinuationRecord,
    ExecutionFailure, Executor, GraphInstanceRecord, GraphInstanceSource, ImmutableValue,
    MaterializationCache, MaterializationSource, PredecessorValue, ProjectAnchor, PublishFailure,
    Resolution, ResolvedStdin, RoutedInput, TerminalDisposition, Traversal, TraversalError,
    ViewSpec, admit_execution_root, record_activation, record_boundary_terminal,
    record_input_conflict, record_resolved_inputs, resolve_entry_selection, resolve_inputs,
    safe_publish_disposition, traverse,
};
use giwri_grammar::{
    BoundarySummon, CapturePattern, CaptureSummon, Disposition, Name, ProjectConfig, PublishSummon,
    ReservedPaths, SlotKind, SlotRef,
};
use giwri_protocol::{EventEnvelope, MachineWarning};
use giwri_ritual::{ValidatedRitual, ValueSource};
use giwri_sandbox::{
    HelperResolutionError, InstalledHelper, LinuxNamespaceSandbox, Sandbox, SandboxError,
    SandboxHandle, SandboxKind, SandboxSpec, Unsandboxed, installed_helper, probe,
};
use giwri_store::{ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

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

/// One Activation's outcome, as reported to `--json`/`--events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenVisit {
    pub summon: String,
    pub disposition: String,
    pub attempted: bool,
    /// The live reason a known-never-launched attempt gave, rendered for the
    /// operator. An annotation, not a recorded fact: the durable `WakingResult`
    /// carries the registered detail code, and this carries the prose the
    /// engine still held when the attempt was decided — a refused sandbox
    /// specification, an unstartable image, an undeliverable secret — which
    /// would otherwise be invisible until someone re-derived it. Absent for
    /// every attempt whose payload actually ran.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub diagnostic: Option<String>,
    /// How many destination paths an engine-side boundary crossing brought
    /// into existence. Absent for every ordinary command Activation, which
    /// creates nothing outside its own private view — so a reader never has to
    /// tell "created nothing" from "is not a boundary crossing".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub created: Option<usize>,
}

fn disposition_keyword(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Resolved => "resolved",
        Disposition::ExecutionFailed => "execution_failed",
        Disposition::ContractFailed => "contract_failed",
        Disposition::InputConflicted => "input_conflicted",
        Disposition::Abandoned => "abandoned",
        Disposition::Skipped => "skipped",
        Disposition::PublishAmbiguous => "publish_ambiguous",
    }
}

/// The `--json`/`--events`-terminal payload of an `awaken` invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenPayload {
    pub entries: Vec<String>,
    pub sandbox: String,
    pub visits: Vec<AwakenVisit>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub resume: Option<ResumeReport>,
}

/// The selected branch and child created by `resume`. `child` is absent only
/// when the branch had no resumable work, in which case no continuation is
/// admitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeReport {
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub child: Option<String>,
    pub no_work: bool,
}

fn payload(
    entries: &[String],
    sandbox: SandboxKind,
    traversal: &Traversal,
    diagnostics: &BTreeMap<Name, String>,
    boundaries: &BTreeMap<Name, BoundaryProgress>,
) -> AwakenPayload {
    AwakenPayload {
        entries: entries.to_vec(),
        sandbox: sandbox.keyword().to_owned(),
        visits: traversal
            .visits()
            .iter()
            .map(|visit| AwakenVisit {
                summon: visit.summon().as_str().to_owned(),
                disposition: disposition_keyword(visit.disposition()).to_owned(),
                attempted: visit.attempted(),
                diagnostic: diagnostics.get(visit.summon()).cloned(),
                created: boundaries
                    .get(visit.summon())
                    .map(|progress| progress.created),
            })
            .collect(),
        resume: None,
    }
}

/// Whether every attempted Activation resolved. A visit the AND-join itself
/// skipped is not a failure; a visit that was attempted and did not resolve
/// is.
fn is_sound(payload: &AwakenPayload) -> bool {
    payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .all(|visit| visit.disposition == "resolved")
}

fn summary_line(payload: &AwakenPayload) -> String {
    if let Some(resume) = &payload.resume {
        if resume.no_work {
            return format!("resume: no work remains in continuation {}", resume.parent);
        }
        let child = resume
            .child
            .as_deref()
            .expect("a resumed traversal admits exactly one child continuation");
        return format!(
            "resumed {} as {}; {}",
            resume.parent,
            child,
            summary_line_for_visits(payload)
        );
    }
    summary_line_for_visits(payload)
}

fn summary_line_for_visits(payload: &AwakenPayload) -> String {
    let attempted = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .count();
    let resolved = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted && visit.disposition == "resolved")
        .count();
    if is_sound(payload) {
        format!("awakened: {resolved}/{attempted} summon(s) resolved")
    } else {
        let failing: Vec<String> = payload
            .visits
            .iter()
            .filter(|visit| visit.attempted && visit.disposition != "resolved")
            .map(|visit| {
                let mut rendered = match &visit.diagnostic {
                    Some(diagnostic) => {
                        format!("{} ({}: {diagnostic})", visit.summon, visit.disposition)
                    }
                    None => format!("{} ({})", visit.summon, visit.disposition),
                };
                // An ambiguous Publish is the one disposition whose meaning an
                // operator cannot act on without being told what it implies:
                // the destination moved, and nothing may replay it.
                if visit.disposition == disposition_keyword(Disposition::PublishAmbiguous) {
                    rendered.push_str(
                        " [the destination may have changed; no automatic replay — route \
                         diagnosis, Capture, notification, or review]",
                    );
                }
                rendered
            })
            .collect();
        format!(
            "awakened: {resolved}/{attempted} summon(s) resolved; not resolved: {}",
            failing.join(", ")
        )
    }
}

/// One authoritative fact this decider reports, before it becomes an
/// [`EventEnvelope`] line.
struct EventFact {
    kind: &'static str,
    summon: String,
    activation: ActivationId,
    disposition: Disposition,
    /// The attempt this fact reports, absent when the Activation was
    /// terminalized before any Waking existed (an input conflict, or a skip).
    ///
    /// A conservative, additive anchor rather than a duplication of `why
    /// waking`'s whole rendering into every NDJSON line: the full Runtime
    /// realization, payload-secret status, and weak-enforcement warning for
    /// this attempt are one `giwri why waking <id>` call away.
    waking: Option<giwri_domain::WakingId>,
    /// What a boundary Activation did at the mutable filesystem. Absent for
    /// every ordinary Waking terminal and every skip.
    boundary: Option<BoundaryProgress>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct EventDetail {
    summon: String,
    activation: String,
    disposition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waking: Option<String>,
    /// How many destination paths a boundary Publish brought into existence.
    /// Absent for every fact that is not a boundary terminal, so the lines the
    /// stream already emitted are byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<usize>,
    /// Whether the destination may now differ from both its prior state and
    /// the complete intended state. Carried rather than derived, so a consumer
    /// never has to know which disposition keyword means that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ambiguous: Option<bool>,
}

/// Writes one event line, whose failure is the caller's to report: the
/// `--events` stream is a machine contract, and a consumer must be able to
/// distinguish a complete stream from one truncated by a broken pipe.
fn write_event(out: &mut dyn Write, fact: &EventFact) -> Result<(), ExecError> {
    let detail = EventDetail {
        summon: fact.summon.clone(),
        activation: fact.activation.to_string(),
        disposition: disposition_keyword(fact.disposition).to_owned(),
        waking: fact.waking.map(|waking| waking.to_string()),
        created: fact.boundary.map(|progress| progress.created),
        ambiguous: fact.boundary.map(|progress| progress.ambiguous),
    };
    let envelope = EventEnvelope::new(fact.kind, detail);
    let rendered = serde_json::to_string(&envelope).expect("an event envelope always serializes");
    writeln!(out, "{rendered}").map_err(|error| {
        ExecError::new(
            "--events",
            crate::exec_error::ExecErrorKind::EventStream(error.to_string()),
        )
    })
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
#[derive(Debug, Clone, Copy)]
struct BoundaryCapture {
    observation: RecordId,
    tree: ContentDigest,
}

/// Composes the settled dataflow, reuse, and Waking machinery into one
/// [`ActivationDecider`] over a validated graph.
struct Engine<'engine, 'ev, S: Sandbox> {
    graph: &'engine ValidatedRitual,
    executor: Executor<'engine, LocalObjectStore, DurableRecordRegistry, S>,
    continuation: ExecutionContinuationId,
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
    resolutions: BTreeMap<Name, ActivationResolution>,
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
    /// The live never-launched reason per Summon, kept for the operator
    /// report. See [`AwakenVisit::diagnostic`] — annotation, never authority.
    diagnostics: BTreeMap<Name, String>,
    /// What each boundary Activation did at the mutable filesystem, kept for
    /// the operator report. The recorded crossing is the authority; this is
    /// what the run still held when it finished.
    boundaries: BTreeMap<Name, BoundaryProgress>,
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

/// One immutable value a declared slot reference resolved to.
#[derive(Debug)]
struct Supplied {
    source: ValueSource,
    provenance: RecordId,
    value: ImmutableValue,
}

impl<S: Sandbox> Engine<'_, '_, S> {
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
        name: &Name,
        summon: &giwri_grammar::Summon,
    ) -> Result<Vec<RoutedInput>, ExecError> {
        summon
            .inputs
            .iter()
            .map(|input| self.route_one_input(name, input))
            .collect()
    }

    /// Resolves a Summon's `stdin` declaration, when it makes one.
    ///
    /// On the same path an ordinary `from` takes, because the source *is* an
    /// ordinary resolved value: a stdin declaration differs from an input entry
    /// in what it does with the value, not in how it finds one.
    fn routed_stdin(
        &self,
        name: &Name,
        summon: &giwri_grammar::Summon,
    ) -> Result<Option<ResolvedStdin>, ExecError> {
        let Some(reference) = &summon.stdin else {
            return Ok(None);
        };
        let supplied = self.produced_value(name, reference)?;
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
        let supplied = self.produced_value(name, reference)?;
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
    fn produced_value(&self, consumer: &Name, reference: &SlotRef) -> Result<Supplied, ExecError> {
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
            .resolutions
            .get(producer)
            .ok_or_else(|| unavailable(&location, producer, slot, "did not resolve"))?;
        let digest = resolution.value(slot).expect(
            "a Resolved disposition's classification already proved every declared slot has a \
             satisfied candidate",
        );
        // `slot_kind == SlotKind::Collection` already returned above, so only
        // the two file-system-backed kinds remain here; a boolean choice
        // between them needs no arm for the case already ruled out.
        let value = if slot_kind == SlotKind::Tree {
            ImmutableValue::tree(digest)
        } else {
            ImmutableValue::file(digest)
        }
        .expect("slot observation already proved this digest's domain matches its declared kind");

        Ok(Supplied {
            source: ValueSource::Resolution,
            provenance: resolution.id(),
            value,
        })
    }

    fn view_spec(
        summon: &giwri_grammar::Summon,
        resolved: &giwri_engine::ResolvedInputSet,
    ) -> ViewSpec {
        let mut scopes = Vec::new();
        for input in resolved.inputs() {
            // This module builds every `ImmutableValue` it resolves itself,
            // through `ImmutableValue::tree`/`ImmutableValue::file` alone
            // (see `route_one_input`), so only `Directory`/`File` are ever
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
        for binding in &summon.bindings {
            scopes.push(BoundScope::fresh(binding.kind, binding.path.clone()));
        }
        ViewSpec::new(scopes)
    }

    /// What this Activation reached, and what stood behind it.
    fn decide_inner(
        &mut self,
        name: &Name,
        activation: ActivationId,
    ) -> Result<Decided, ExecError> {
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
            return self.decide_boundary(name, activation, &boundary);
        }

        let resolved_set = if let Some(prior) = self.prior_inputs.get(&activation) {
            prior.clone()
        } else {
            let routed = self.routed_inputs(name, summon)?;
            let stdin = self.routed_stdin(name, summon)?;
            let resolution = resolve_inputs(self.content, activation, &routed, stdin)
                .map_err(|error| map_input_resolution_error(name, &error))?;
            match resolution {
                Resolution::Coherent(set) => {
                    // The Waking about to be authorized names this set, and
                    // §4.1 requires the inputs it names to be durably
                    // reconstructable rather than rediscovered later — so the
                    // set becomes authoritative before that attempt.
                    let set = set.in_continuation(self.continuation);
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
                    return Ok(Decided {
                        disposition: Disposition::InputConflicted,
                        waking: None,
                        boundary: None,
                    });
                }
            }
        };

        let runtime = giwri_ritual::effective_runtime(self.graph, name)
            .expect("every declared Summon resolves to one Runtime");
        let view = Self::view_spec(summon, &resolved_set);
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
        );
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

        let outcome = self
            .executor
            .execute(&plan, runtime)
            .map_err(|error| map_execution_failure(name, &error))?;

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
        }
        Ok(Decided {
            disposition: outcome.disposition(),
            waking: outcome.waking(),
            boundary: None,
        })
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
        if !matches!(
            (boundary, disposition),
            (BoundarySummon::Capture(_), Disposition::Resolved)
        ) {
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
        }

        self.boundaries.insert(name.clone(), progress);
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
        let source = match self.produced_value(name, &publish.from) {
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

    fn visit(&mut self, context: &giwri_engine::ActivationContext) -> Result<(), Self::Error> {
        if self.prior_activations.contains(&context.activation()) {
            return Ok(());
        }
        let record = ActivationRecord::new(context, self.continuation);
        record_activation(self.content, self.registry, &record).map_err(|error| {
            ExecError::new(
                context.summon().to_string(),
                ExecErrorKind::ExecutionProvenance(error.to_string()),
            )
        })?;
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

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        let decided = self.decide_inner(summon, activation)?;
        if let Some(out) = self.events.as_deref_mut() {
            write_event(
                out,
                &EventFact {
                    // A boundary Activation reports under its own kind because
                    // it is not a Waking terminal: there is no attempt behind
                    // it, and a consumer that read it as one would be told an
                    // attempt id was merely absent rather than impossible.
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
        Ok(decided.disposition)
    }

    fn skip(&mut self, summon: &Name, activation: ActivationId) -> Result<(), Self::Error> {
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_anchored_with_association(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    unsandboxed: bool,
    secret: &[String],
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
        unsandboxed,
        secret,
        events_out,
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        warnings,
        &search,
        request,
        choose,
    )
}

/// Resumes one verified leaf continuation using only its `GraphInstance` pins
/// and the branch-scoped records reconstructed from a single registry
/// snapshot. The current project root is reopened and verified, but its live
/// Capture grant never replaces the grant recorded at instance admission.
pub(crate) fn run_resume_anchored(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let project_root = anchored.path();
    let current_config = crate::project_resolution::read_anchored_project(anchored)?;
    let secrets = secret_source(secret)?;

    crate::project_resolution::still_anchored(anchored)?;
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate_anchored(anchored, &observation)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        continuation,
        &giwri_store::Promised::nothing(),
    )
    .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let parent = continuation_record_id(continuation);
    let prepared = prepare_resume(
        content.as_ref(),
        branch,
        &current_config,
        project_root,
        warnings,
    )?;
    if !prepared.has_work {
        return Ok(resume_no_work(&prepared, parent));
    }
    execute_resumed_branch(
        ResumeEnvironment {
            anchored,
            project_root,
            content: content.as_ref(),
            registry: &registry,
            parent,
            secrets: &secrets,
        },
        prepared,
        events_out,
        warnings,
    )
}

struct PreparedResume {
    branch: giwri_engine::BranchRecovery,
    loaded: crate::document_loading::Loaded,
    effective: EffectiveConfigurationSnapshot,
    selected: std::collections::BTreeSet<Name>,
    config: ProjectConfig,
    projection: ResumeProjection,
    sandbox_kind: SandboxKind,
    has_work: bool,
}

#[derive(Clone, Copy)]
struct ResumeEnvironment<'a> {
    anchored: &'a ProjectAnchor,
    project_root: &'a Path,
    content: &'a ContentStore<LocalObjectStore>,
    registry: &'a DurableRecordRegistry,
    parent: RecordId,
    secrets: &'a giwri_engine::InvocationSecretSource,
}

fn prepare_resume(
    content: &ContentStore<LocalObjectStore>,
    branch: giwri_engine::BranchRecovery,
    current_config: &ProjectConfig,
    project_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<PreparedResume, GiwriError> {
    let instance = branch.graph_instance_record();
    let config = resume_capture_config(content, &branch, current_config, project_root, warnings)?;
    let loaded = load_pinned_ritual(content, instance, project_root)?;
    let (effective, selected) =
        load_pinned_selection(content, instance, &loaded.graph, project_root)?;
    let (projection, has_work) =
        project_resumable_branch(&branch, content, &loaded.graph, &selected, project_root)?;
    let sandbox_kind = SandboxKind::from_keyword(instance.executor_profile()).ok_or_else(|| {
        graph_instance_admission_error(
            project_root,
            format!(
                "the pinned executor profile '{}' is unsupported by this build",
                instance.executor_profile()
            ),
        )
    })?;
    Ok(PreparedResume {
        branch,
        loaded,
        effective,
        selected,
        config,
        projection,
        sandbox_kind,
        has_work,
    })
}

fn resume_capture_config(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    current_config: &ProjectConfig,
    project_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<ProjectConfig, GiwriError> {
    let instance = branch.graph_instance_record();
    let admission_capture = branch.admission_capture_record();
    if admission_capture.tree() != instance.admission_tree()
        || !matches!(
            admission_capture.authority().invocation(),
            giwri_domain::InvocationCause::InstanceAdmission { .. }
        )
    {
        return Err(graph_instance_admission_error(
            project_root,
            "the GraphInstance does not link to a valid instance-admission Capture".to_owned(),
        ));
    }
    validate_content_ref(content, admission_capture.tree())
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    if admission_capture.authority().project() != current_config.project.id {
        return Err(graph_instance_admission_error(
            project_root,
            "the current project id does not match the GraphInstance's admission Capture"
                .to_owned(),
        ));
    }
    let config = capture_config_with_pinned_grant(
        current_config,
        admission_capture.source().include(),
        admission_capture.source().exclude(),
        admission_capture.source().reserved(),
    )
    .map_err(|error| graph_instance_admission_error(project_root, error))?;
    warnings.extend(crate::capture_warning_report::capture_warnings(&config));
    Ok(config)
}

fn load_pinned_ritual(
    content: &ContentStore<LocalObjectStore>,
    instance: &GraphInstanceRecord,
    project_root: &Path,
) -> Result<crate::document_loading::Loaded, GiwriError> {
    let source_bytes = content
        .load(&instance.definition_text())
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let source_text = String::from_utf8(source_bytes).map_err(|error| {
        graph_instance_admission_error(
            project_root,
            format!("the pinned DefinitionText is not UTF-8: {error}"),
        )
    })?;
    let loaded = crate::document_loading::load_text(source_text)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    if loaded.identity.definition_text() != instance.definition_text()
        || loaded.identity.normalized_definition() != instance.normalized_ritual()
        || loaded.identity.normalized_fault_overlay() != instance.normalized_fault_overlay()
        || loaded.identity.normalized_run_metadata() != instance.normalized_run_metadata()
        || giwri_ritual::elaborated_graph_digest(&loaded.graph) != instance.elaborated_graph()
    {
        return Err(graph_instance_admission_error(
            project_root,
            "the pinned DefinitionText does not reproduce the GraphInstance's recorded identity"
                .to_owned(),
        ));
    }
    Ok(loaded)
}

fn load_pinned_selection(
    content: &ContentStore<LocalObjectStore>,
    instance: &GraphInstanceRecord,
    graph: &ValidatedRitual,
    project_root: &Path,
) -> Result<
    (
        EffectiveConfigurationSnapshot,
        std::collections::BTreeSet<Name>,
    ),
    GiwriError,
> {
    let effective_bytes = content
        .load(&instance.effective_configuration())
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let effective = EffectiveConfigurationSnapshot::decode(&effective_bytes)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    if effective.digest() != instance.effective_configuration() {
        return Err(graph_instance_admission_error(
            project_root,
            "the pinned effective-configuration digest does not match the GraphInstance".to_owned(),
        ));
    }
    let mut selected = std::collections::BTreeSet::new();
    if effective.selection_source() == giwri_engine::EntrySelectionSource::Explicit {
        selected.extend(effective.entries().iter().cloned());
    }
    let resolved_entries = resolve_entry_selection(graph, &selected).map_err(|error| {
        let detail = match error {
            giwri_engine::EntrySelectionError::UndeclaredEntry(name) => {
                format!("pinned entry '{name}' is not declared by the pinned Ritual")
            }
            giwri_engine::EntrySelectionError::NoEntrySelected(entries) => format!(
                "pinned automatic selection requires one entry; the Ritual declares {}",
                entries
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        graph_instance_admission_error(project_root, detail)
    })?;
    let effective_names: std::collections::BTreeSet<Name> =
        effective.entries().iter().cloned().collect();
    if resolved_entries != effective_names {
        return Err(graph_instance_admission_error(
            project_root,
            "the pinned entry selection does not reproduce the selected entries".to_owned(),
        ));
    }
    Ok((effective, selected))
}

fn project_resumable_branch(
    branch: &giwri_engine::BranchRecovery,
    content: &ContentStore<LocalObjectStore>,
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
    project_root: &Path,
) -> Result<(ResumeProjection, bool), GiwriError> {
    if let Some(blocked) = branch.frontier().blocked().next() {
        return Err(graph_instance_admission_error(
            project_root,
            format!("{}; no child continuation was admitted", blocked.state()),
        ));
    }
    if let Some(publish) = unresolved_publish_activation(branch, graph) {
        return Err(graph_instance_admission_error(
            project_root,
            format!(
                "unresolved Publish Activation {} may have changed the project before its outcome was recorded; explicit reconciliation is required and no child continuation was admitted",
                publish.activation()
            ),
        ));
    }
    let prior = prior_branch_activations(content, branch, graph)
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    let has_work = preflight_resume(
        graph,
        selected,
        &prior.activations,
        &prior.last_reported_dispositions,
        true,
    )
    .map_err(|error| graph_instance_admission_error(project_root, error))?;
    if !has_work {
        // Policy replay found no eligible undecided Activation. No settled
        // output is needed to report a terminal branch, and Collection-valued
        // results remain valid history even though this slice cannot route
        // collection inputs into new work.
        return Ok((ResumeProjection::default(), false));
    }
    let projection = project_branch_state(content, branch, graph, prior.activations)
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    Ok((projection, has_work))
}

fn unresolved_publish_activation<'a>(
    branch: &'a giwri_engine::BranchRecovery,
    graph: &ValidatedRitual,
) -> Option<&'a giwri_engine::ActivationFrontier> {
    branch.frontier().unresolved().find(|frontier| {
        branch
            .activation_records()
            .iter()
            .find(|record| record.activation_id() == frontier.activation())
            .and_then(|record| graph.ritual().summons.get(record.summon()))
            .is_some_and(|summon| {
                summon
                    .boundary()
                    .is_some_and(|boundary| matches!(boundary, BoundarySummon::Publish(_)))
            })
    })
}

fn resume_no_work(prepared: &PreparedResume, parent: RecordId) -> (AwakenPayload, bool) {
    let result = AwakenPayload {
        entries: prepared
            .effective
            .entries()
            .iter()
            .map(ToString::to_string)
            .collect(),
        sandbox: prepared.sandbox_kind.keyword().to_owned(),
        visits: Vec::new(),
        resume: Some(ResumeReport {
            parent: parent.to_string(),
            child: None,
            no_work: true,
        }),
    };
    (result, true)
}

#[expect(
    clippy::too_many_lines,
    reason = "the resumed execution must establish its sandbox, admit the child before traversal, and report that child as one ordered lifecycle"
)]
fn execute_resumed_branch(
    environment: ResumeEnvironment<'_>,
    prepared: PreparedResume,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let ResumeEnvironment {
        anchored,
        project_root,
        content,
        registry,
        parent,
        secrets,
    } = environment;
    let PreparedResume {
        branch,
        loaded,
        effective,
        selected,
        config,
        projection,
        sandbox_kind,
        has_work: _,
    } = prepared;
    let launches_payload = launches_a_payload(&loaded.graph, &selected);
    let executor_instance = ExecutorInstanceId::generate();
    let invocation = tempfile::Builder::new()
        .prefix(&format!("giwri-resume-{executor_instance}-"))
        .tempdir()
        .map_err(|error| {
            graph_instance_admission_error(
                project_root,
                format!("cannot create workspace: {error}"),
            )
        })?;
    let workspace = invocation.path().to_path_buf();
    let sandbox = match (sandbox_kind, launches_payload) {
        (SandboxKind::LinuxNamespaces, true) => select_sandbox(false, &workspace, warnings)?,
        (SandboxKind::Unsandboxed, _) | (SandboxKind::LinuxNamespaces, false) => {
            AnySandbox::None(Unsandboxed::new())
        }
    };
    let cache = MaterializationCache::under_anchored(anchored);
    crate::project_resolution::still_anchored(anchored)?;
    let executor = Executor::new(
        content,
        registry,
        &sandbox,
        &cache,
        workspace.join("attempts"),
        executor_instance,
    )
    .resolving_secrets(secrets);

    let child_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let child = ExecutionContinuationRecord::child(
        child_id,
        branch.graph_instance(),
        parent,
        branch
            .segments()
            .last()
            .map_or_else(Vec::new, |segment| segment.record_ids().to_vec()),
    )
    .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    giwri_engine::admit_execution_continuation(content, registry, &child)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let child_id = ExecutionContinuationId::from_uuid(child_id.as_uuid())
        .expect("a continuation RecordId contains a UUIDv7 identity");

    let admission_capture = branch.admission_capture_record();
    let admission = AdmissionCapture {
        observation: admission_capture.id(),
        tree: admission_capture.tree(),
        warnings: Vec::new(),
    };
    let mut engine = Engine {
        graph: &loaded.graph,
        executor,
        continuation: child_id,
        prior_activations: projection.prior_activations,
        prior_inputs: projection.prior_inputs,
        retry_coordinates: projection.retry_coordinates,
        resolutions: projection.resolutions,
        captures: projection.captures,
        content,
        registry,
        project_root,
        anchor: anchored,
        config: &config,
        cache: &cache,
        executor_instance,
        admission,
        events: events_out,
        diagnostics: BTreeMap::new(),
        boundaries: BTreeMap::new(),
    };
    let traversal =
        giwri_engine::traverse_resuming(&loaded.graph, &selected, &projection.prior, &mut engine)
            .map_err(traversal_error_to_giwri)?;
    let mut result = payload(
        &effective
            .entries()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        sandbox_kind,
        &traversal,
        &engine.diagnostics,
        &engine.boundaries,
    );
    result.resume = Some(ResumeReport {
        parent: parent.to_string(),
        child: Some(continuation_record_id(child_id).to_string()),
        no_work: false,
    });
    let sound = is_sound(&result);
    drop(invocation);
    Ok((result, sound))
}

/// The engine state needed to replay one selected branch without rediscovering
/// settled values or the exact inputs of a retry.
#[derive(Default)]
struct ResumeProjection {
    prior: BTreeMap<Name, giwri_engine::ResumedActivation>,
    prior_activations: std::collections::BTreeSet<ActivationId>,
    prior_inputs: BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
    retry_coordinates: BTreeMap<ActivationId, giwri_engine::AttemptCoordinates>,
    resolutions: BTreeMap<Name, ActivationResolution>,
    captures: BTreeMap<Name, BoundaryCapture>,
}

/// Loads a selected-lineage record by its already-verified registry admission.
/// It never consults the mutable registry again.
fn branch_record_body(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    id: RecordId,
) -> Result<Vec<u8>, String> {
    let admitted = branch
        .selected_records()
        .iter()
        .find(|record| record.id() == id)
        .ok_or_else(|| format!("selected branch is missing required record {id}"))?;
    content
        .load(&admitted.digest())
        .map_err(|error| format!("cannot load selected record {id}: {error}"))
}

/// Rehydrates the scheduler and Engine inputs from the immutable branch
/// projection returned by recovery.
fn project_branch_state(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    graph: &ValidatedRitual,
    prior: BTreeMap<Name, giwri_engine::ResumedActivation>,
) -> Result<ResumeProjection, String> {
    let facts = BranchResumeFacts::read(content, branch)?;
    let projection_context = ResumeProjectionContext {
        content,
        branch,
        graph,
        facts: &facts,
    };
    let prior_activations = prior
        .values()
        .map(giwri_engine::ResumedActivation::activation)
        .collect();
    let mut projection = ResumeProjection {
        prior,
        prior_activations,
        ..ResumeProjection::default()
    };
    for activation in branch.activation_records() {
        let summon_name = activation.summon();
        let summon = graph.ritual().summons.get(summon_name).ok_or_else(|| {
            format!(
                "Activation {} names unknown Summon '{summon_name}'",
                activation.activation_id()
            )
        })?;
        let state = branch.frontier().of(activation.activation_id());
        restore_frontier_state(
            &projection_context,
            activation.activation_id(),
            summon_name,
            summon,
            state,
            &mut projection,
        )?;
    }
    Ok(projection)
}

/// Scheduler facts needed to replay routing without loading resolved slot
/// values. `last_reported_dispositions` lets an unresolved retry route against
/// its latest known attempt result; an attempt with no reported result must
/// not guess which successors its policy authorized.
struct PriorBranchActivations {
    activations: BTreeMap<Name, giwri_engine::ResumedActivation>,
    last_reported_dispositions: BTreeMap<Name, Disposition>,
}

fn prior_branch_activations(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    graph: &ValidatedRitual,
) -> Result<PriorBranchActivations, String> {
    use giwri_engine::FrontierState;

    let wakings = read_branch_wakings(content, branch)?;
    let mut latest_results: BTreeMap<ActivationId, (u32, Disposition)> = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::WakingResult)
    {
        let bytes = branch_record_body(content, branch, registered.id())?;
        let result = giwri_engine::WakingResultFacts::validated(&bytes)
            .map_err(|error| format!("cannot decode WakingResult {}: {error}", registered.id()))?;
        if result.id() != registered.id() {
            return Err(format!(
                "WakingResult {} has a conflicting identity",
                registered.id()
            ));
        }
        let waking = wakings.get(&result.waking()).ok_or_else(|| {
            format!(
                "WakingResult {} names missing selected Waking {}",
                result.id(),
                result.waking()
            )
        })?;
        let ordinal = waking.coordinates().ordinal();
        match latest_results.entry(result.activation()) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((ordinal, result.disposition()));
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let (latest_ordinal, _) = *entry.get();
                if ordinal == latest_ordinal {
                    return Err(format!(
                        "Activation {} has multiple selected WakingResults at attempt {ordinal}",
                        result.activation()
                    ));
                }
                if ordinal > latest_ordinal {
                    entry.insert((ordinal, result.disposition()));
                }
            }
        }
    }

    let mut prior_activations = BTreeMap::new();
    let mut last_reported_dispositions = BTreeMap::new();
    let mut seen_activations = std::collections::BTreeSet::new();
    for record in branch.activation_records() {
        let activation = record.activation_id();
        let summon = record.summon();
        if !seen_activations.insert(activation) {
            return Err(format!("Activation {activation} has multiple origins"));
        }
        if !graph.ritual().summons.contains_key(summon) {
            return Err(format!(
                "Activation {activation} names unknown Summon '{summon}'"
            ));
        }
        let state = branch.frontier().of(activation);
        let disposition = match state {
            FrontierState::InputConflicted { .. } => Some(Disposition::InputConflicted),
            FrontierState::Resolved { .. }
            | FrontierState::SubstitutionResolved { .. }
            | FrontierState::BoundaryResolved { .. } => Some(Disposition::Resolved),
            FrontierState::TerminalWithoutValue { disposition } => Some(*disposition),
            FrontierState::NoAttemptAuthorized
            | FrontierState::Ambiguous(_)
            | FrontierState::AttemptObserved { .. } => None,
        };
        let last_reported = match state {
            FrontierState::AttemptObserved { disposition, .. } => Some(*disposition),
            FrontierState::Ambiguous(_) => latest_results
                .get(&activation)
                .map(|(_, disposition)| *disposition),
            _ => None,
        };
        if let Some(disposition) = last_reported {
            last_reported_dispositions.insert(summon.clone(), disposition);
        }
        if prior_activations
            .insert(
                summon.clone(),
                giwri_engine::ResumedActivation::new(
                    activation,
                    record.origin().clone(),
                    disposition,
                ),
            )
            .is_some()
        {
            return Err(format!(
                "the selected branch has multiple Activations for Summon '{summon}'"
            ));
        }
    }
    Ok(PriorBranchActivations {
        activations: prior_activations,
        last_reported_dispositions,
    })
}

struct BranchResumeFacts {
    wakings: BTreeMap<giwri_domain::WakingId, giwri_engine::Waking>,
    resolutions: BTreeMap<ActivationId, (giwri_engine::ActivationResolutionFacts, Vec<u8>)>,
    input_sets: BTreeMap<ActivationId, Vec<giwri_engine::ResolvedInputSet>>,
}

impl BranchResumeFacts {
    fn read(
        content: &ContentStore<LocalObjectStore>,
        branch: &giwri_engine::BranchRecovery,
    ) -> Result<Self, String> {
        Ok(Self {
            wakings: read_branch_wakings(content, branch)?,
            resolutions: read_branch_resolutions(content, branch)?,
            input_sets: read_branch_input_sets(content, branch)?,
        })
    }
}

fn read_branch_wakings(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<giwri_domain::WakingId, giwri_engine::Waking>, String> {
    let mut wakings = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::Waking)
    {
        let bytes = content
            .load(&registered.digest())
            .map_err(|error| format!("cannot load Waking {}: {error}", registered.id()))?;
        let waking = giwri_engine::Waking::decode(&bytes)
            .map_err(|error| format!("cannot decode Waking {}: {error}", registered.id()))?;
        if waking.id() != registered.id() {
            return Err(format!(
                "Waking {} has a conflicting identity",
                registered.id()
            ));
        }
        if wakings.insert(waking.waking(), waking).is_some() {
            return Err("the selected branch repeats a Waking identity".to_owned());
        }
    }
    Ok(wakings)
}

fn read_branch_resolutions(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, (giwri_engine::ActivationResolutionFacts, Vec<u8>)>, String> {
    let mut resolutions = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ActivationResolution)
    {
        let bytes = content.load(&registered.digest()).map_err(|error| {
            format!(
                "cannot load ActivationResolution {}: {error}",
                registered.id()
            )
        })?;
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).map_err(|error| {
            format!(
                "cannot decode ActivationResolution {}: {error}",
                registered.id()
            )
        })?;
        if facts.id() != registered.id() {
            return Err(format!(
                "ActivationResolution {} has a conflicting identity",
                registered.id()
            ));
        }
        if resolutions
            .insert(facts.activation(), (facts, bytes))
            .is_some()
        {
            return Err(format!(
                "Activation {} has multiple selected resolutions",
                facts.activation()
            ));
        }
    }
    Ok(resolutions)
}

fn read_branch_input_sets(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, Vec<giwri_engine::ResolvedInputSet>>, String> {
    let mut input_sets = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ResolvedInputSet)
    {
        let bytes = content.load(&registered.digest()).map_err(|error| {
            format!("cannot load ResolvedInputSet {}: {error}", registered.id())
        })?;
        let input_set = giwri_engine::ResolvedInputSet::decode(&bytes).map_err(|error| {
            format!(
                "cannot decode ResolvedInputSet {}: {error}",
                registered.id()
            )
        })?;
        if input_set.id() != registered.id() {
            return Err(format!(
                "ResolvedInputSet {} has a conflicting identity",
                registered.id()
            ));
        }
        input_sets
            .entry(input_set.activation())
            .or_insert_with(Vec::new)
            .push(input_set);
    }
    Ok(input_sets)
}

struct ResumeProjectionContext<'a> {
    content: &'a ContentStore<LocalObjectStore>,
    branch: &'a giwri_engine::BranchRecovery,
    graph: &'a ValidatedRitual,
    facts: &'a BranchResumeFacts,
}

fn restore_frontier_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    state: &giwri_engine::FrontierState,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    use giwri_engine::FrontierState;

    match state {
        FrontierState::Resolved { basis } => restore_resolution_state(
            context,
            activation,
            summon_name,
            summon,
            giwri_engine::Basis::Waking(*basis),
            projection,
        ),
        FrontierState::SubstitutionResolved { source } => restore_resolution_state(
            context,
            activation,
            summon_name,
            summon,
            giwri_engine::Basis::Substitution(*source),
            projection,
        ),
        FrontierState::BoundaryResolved { observation } => restore_boundary_capture(
            context,
            activation,
            summon_name,
            summon,
            *observation,
            projection,
        ),
        FrontierState::AttemptObserved { waking, .. } => {
            restore_retry_state(context, activation, summon_name, *waking, None, projection)
        }
        FrontierState::Ambiguous(decision) => {
            let coordinates = decision.fencing().ok_or_else(|| {
                format!("ambiguous Activation {activation} is not safe to replay")
            })?;
            restore_retry_state(
                context,
                activation,
                summon_name,
                decision.ambiguous().waking(),
                Some(coordinates),
                projection,
            )
        }
        FrontierState::NoAttemptAuthorized => {
            if let Some(input_sets) = context.facts.input_sets.get(&activation) {
                restore_pre_waking_inputs(
                    context.content,
                    context.branch,
                    activation,
                    input_sets,
                    &mut projection.prior_inputs,
                )?;
            }
            Ok(())
        }
        FrontierState::InputConflicted { .. } | FrontierState::TerminalWithoutValue { .. } => {
            Ok(())
        }
    }
}

fn restore_resolution_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    expected_basis: giwri_engine::Basis,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    if summon.boundary().is_some() {
        return Err(format!(
            "boundary Activation {activation} has an ordinary Waking or substitution resolution"
        ));
    }
    let (facts, bytes) =
        context.facts.resolutions.get(&activation).ok_or_else(|| {
            format!("resolved Activation {activation} has no selected resolution")
        })?;
    if facts.basis() != expected_basis {
        return Err(format!(
            "ActivationResolution {} does not match the frontier basis {expected_basis:?}",
            facts.id()
        ));
    }
    projection.resolutions.insert(
        summon_name.clone(),
        restore_activation_resolution(context.content, context.graph, summon_name, *facts, bytes)?,
    );
    Ok(())
}

fn restore_boundary_capture(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    observation: RecordId,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    if !summon
        .boundary()
        .is_some_and(|boundary| matches!(boundary, BoundarySummon::Capture(_)))
    {
        return Err(format!(
            "non-Capture Activation {activation} has a boundary-Capture frontier"
        ));
    }
    let bytes = branch_record_body(context.content, context.branch, observation)?;
    let capture = giwri_engine::CaptureRecord::decode(&bytes)
        .map_err(|error| format!("cannot decode Capture {observation}: {error}"))?;
    if capture.id() != observation
        || !matches!(
            capture.authority().invocation(),
            giwri_domain::InvocationCause::Boundary {
                activation: caused,
                ..
            } if *caused == activation
        )
    {
        return Err(format!(
            "Capture {observation} does not belong to boundary Activation {activation}"
        ));
    }
    validate_content_ref(context.content, capture.tree())?;
    projection.captures.insert(
        summon_name.clone(),
        BoundaryCapture {
            observation,
            tree: capture.tree(),
        },
    );
    Ok(())
}

fn restore_retry_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon: &Name,
    waking: giwri_domain::WakingId,
    coordinates: Option<giwri_engine::AttemptCoordinates>,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    let attempt =
        context.facts.wakings.get(&waking).ok_or_else(|| {
            format!("unresolved Activation {activation} is missing Waking {waking}")
        })?;
    if attempt.activation() != activation || attempt.summon() != summon {
        return Err(format!(
            "Waking {waking} does not match Activation {activation}"
        ));
    }
    let coordinates = if let Some(coordinates) = coordinates {
        coordinates
    } else {
        let next = attempt
            .coordinates()
            .ordinal()
            .checked_add(1)
            .ok_or_else(|| format!("retry ordinal exhausted for Activation {activation}"))?;
        giwri_engine::AttemptCoordinates::after(next, waking)
    };
    projection.retry_coordinates.insert(activation, coordinates);
    restore_attempt_inputs(
        context.content,
        context.branch,
        attempt,
        &mut projection.prior_inputs,
    )
}

/// A Runtime/provider refusal can happen after the immutable input set is
/// admitted but before the first Waking. Reuse the deepest selected-lineage
/// set for that Activation rather than routing and preserving another copy.
fn restore_pre_waking_inputs(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    activation: ActivationId,
    candidates: &[giwri_engine::ResolvedInputSet],
    prior_inputs: &mut BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
) -> Result<(), String> {
    let root = branch.root_continuation_record().id();
    let mut ranked = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let owner = candidate.continuation().map_or(root, |continuation| {
            RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
                .expect("an ExecutionContinuationId is a typed record identity")
        });
        let depth = branch
            .segments()
            .iter()
            .position(|segment| {
                RecordId::new(
                    RecordKind::ExecutionContinuation,
                    segment.continuation().as_uuid(),
                )
                .expect("an ExecutionContinuationId is a typed record identity")
                    == owner
            })
            .ok_or_else(|| {
                format!(
                    "ResolvedInputSet {} is owned outside the selected continuation lineage",
                    candidate.id()
                )
            })?;
        ranked.push((depth, candidate));
    }
    let deepest = ranked
        .iter()
        .map(|(depth, _)| *depth)
        .max()
        .expect("the caller supplies at least one input set");
    let latest: Vec<_> = ranked
        .into_iter()
        .filter_map(|(depth, candidate)| (depth == deepest).then_some(candidate))
        .collect();
    let [selected] = latest.as_slice() else {
        return Err(format!(
            "Activation {activation} has multiple selected ResolvedInputSets at its latest continuation"
        ));
    };
    if candidates.iter().any(|candidate| {
        candidate.inputs() != selected.inputs() || candidate.stdin() != selected.stdin()
    }) {
        return Err(format!(
            "Activation {activation} has contradictory pre-Waking ResolvedInputSets"
        ));
    }
    for input in selected.inputs() {
        validate_content_ref(content, input.value().content())?;
    }
    if let Some(stdin) = selected.stdin() {
        validate_content_ref(content, stdin.value().content())?;
    }
    if prior_inputs
        .insert(activation, (*selected).clone())
        .is_some()
    {
        return Err(format!(
            "Activation {activation} has more than one restored input set"
        ));
    }
    Ok(())
}

fn restore_attempt_inputs(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    waking: &giwri_engine::Waking,
    prior_inputs: &mut BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
) -> Result<(), String> {
    let bytes = branch_record_body(content, branch, waking.resolved_input_set())?;
    let inputs = giwri_engine::ResolvedInputSet::decode(&bytes).map_err(|error| {
        format!(
            "cannot decode ResolvedInputSet {} for Waking {}: {error}",
            waking.resolved_input_set(),
            waking.waking()
        )
    })?;
    if inputs.id() != waking.resolved_input_set() || inputs.activation() != waking.activation() {
        return Err(format!(
            "Waking {} disagrees with its resolved-input set {}",
            waking.waking(),
            waking.resolved_input_set()
        ));
    }
    for input in inputs.inputs() {
        validate_content_ref(content, input.value().content())?;
    }
    if let Some(stdin) = inputs.stdin() {
        validate_content_ref(content, stdin.value().content())?;
    }
    if prior_inputs.insert(waking.activation(), inputs).is_some() {
        return Err(format!(
            "unresolved Activation {} has multiple selected input sets",
            waking.activation()
        ));
    }
    Ok(())
}

fn restore_activation_resolution(
    content: &ContentStore<LocalObjectStore>,
    graph: &ValidatedRitual,
    summon_name: &Name,
    facts: giwri_engine::ActivationResolutionFacts,
    bytes: &[u8],
) -> Result<ActivationResolution, String> {
    let summon = graph
        .ritual()
        .summons
        .get(summon_name)
        .ok_or_else(|| format!("unknown resolved Summon '{summon_name}'"))?;
    let values = giwri_engine::recorded_slot_values(bytes)
        .map_err(|error| format!("cannot decode resolution values {}: {error}", facts.id()))?;
    let mut slots = Vec::with_capacity(values.len());
    for (name, value) in values {
        let declared = summon.slots.get(&name).ok_or_else(|| {
            format!(
                "ActivationResolution {} names undeclared slot '{name}'",
                facts.id()
            )
        })?;
        let expected = match declared.kind {
            SlotKind::File => giwri_domain::DigestDomain::FileContent,
            SlotKind::Tree => giwri_domain::DigestDomain::Tree,
            // Collection inputs are deliberately outside this resume slice,
            // but an unrelated settled collection output is still valid
            // branch state. Preserve and verify it just like other values;
            // preflight conservatively refuses when pending work exists in a
            // selected graph that structurally reaches a Collection input.
            SlotKind::Collection => giwri_domain::DigestDomain::CollectionValue,
        };
        if value.domain() != expected {
            return Err(format!(
                "ActivationResolution {} gives slot '{name}' a {} value, expected {expected}",
                facts.id(),
                value.domain()
            ));
        }
        validate_content_ref(content, value)?;
        slots.push(giwri_engine::SlotCandidate::new(name, declared.kind, value));
    }
    if slots.len() != summon.slots.len() {
        return Err(format!(
            "ActivationResolution {} has {} values for Summon '{summon_name}''s {} declared slots",
            facts.id(),
            slots.len(),
            summon.slots.len()
        ));
    }
    let resolution =
        ActivationResolution::new(facts.id(), facts.activation(), facts.basis(), slots);
    Ok(match facts.continuation() {
        Some(continuation) => resolution.in_continuation(continuation),
        None => resolution,
    })
}

/// Verifies a file/tree value and recursively checks every child a materializer
/// could need before a child continuation is admitted.
fn validate_content_ref(
    content: &ContentStore<LocalObjectStore>,
    root: ContentDigest,
) -> Result<(), String> {
    let mut pending = vec![(root, 0_usize)];
    let mut seen = std::collections::HashSet::new();
    while let Some((digest, depth)) = pending.pop() {
        if !seen.insert(digest) {
            continue;
        }
        match digest.domain() {
            giwri_domain::DigestDomain::FileContent => {
                content.load(&digest).map_err(|error| {
                    format!("required immutable value {digest} is unavailable: {error}")
                })?;
            }
            giwri_domain::DigestDomain::CollectionValue => {
                content.load(&digest).map_err(|error| {
                    format!("required collection value {digest} is unavailable: {error}")
                })?;
            }
            giwri_domain::DigestDomain::Tree => {
                let tree = content
                    .load_tree(&digest)
                    .map_err(|error| format!("required tree {digest} is unavailable: {error}"))?;
                for entry in tree.entries() {
                    let child_depth = if entry.kind() == giwri_domain::TreeEntryKind::Directory {
                        let child_depth = depth.saturating_add(1);
                        if child_depth > giwri_domain::TreeRecord::RESOLVE_DEPTH_LIMIT {
                            return Err(format!(
                                "required tree {root} exceeds the supported verification depth"
                            ));
                        }
                        child_depth
                    } else {
                        depth
                    };
                    pending.push((*entry.child(), child_depth));
                }
            }
            other => {
                return Err(format!(
                    "required value {digest} has unsupported digest domain {other}"
                ));
            }
        }
    }
    Ok(())
}

/// A no-effect decider used to replay recorded origins/fates and discover
/// policy-authorized work before a child continuation is admitted. Missing
/// ineligible visits call `skip` rather than `decide`; they are not execution
/// work and do not prevent a no-work answer. When an eligible unresolved
/// Activation has no prior reported outcome, its placeholder disposition is
/// never used to route successors.
struct ResumePreflight<'a> {
    has_work: bool,
    graph: &'a ValidatedRitual,
    prior: &'a BTreeMap<Name, giwri_engine::ResumedActivation>,
    last_reported_dispositions: BTreeMap<Name, Disposition>,
    routing_after_decision: Option<(Name, ActivationId, Option<Disposition>)>,
}

impl ActivationDecider for ResumePreflight<'_> {
    type Error = String;

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        if self.last_reported_dispositions.contains_key(summon) {
            refuse_unresolved_route_rewrites(self.graph, self.prior, summon, activation)?;
        }
        self.has_work = true;
        self.routing_after_decision = Some((
            summon.clone(),
            activation,
            self.last_reported_dispositions.get(summon).copied(),
        ));
        Ok(Disposition::ExecutionFailed)
    }

    fn disposition_for_routing(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
    ) -> Option<Disposition> {
        match self.routing_after_decision.take() {
            Some((pending_summon, pending_activation, recorded))
                if pending_summon == *summon && pending_activation == activation =>
            {
                recorded
            }
            Some(_) => None,
            None => Some(disposition),
        }
    }

    fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn preflight_resume(
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
    prior: &BTreeMap<Name, giwri_engine::ResumedActivation>,
    last_reported_dispositions: &BTreeMap<Name, Disposition>,
    check_shapes: bool,
) -> Result<bool, String> {
    let mut preflight = ResumePreflight {
        has_work: false,
        graph,
        prior,
        last_reported_dispositions: last_reported_dispositions.clone(),
        routing_after_decision: None,
    };
    let _traversal = giwri_engine::traverse_resuming(graph, selected, prior, &mut preflight)
        .map_err(|error| error.to_string())?;
    if check_shapes && preflight.has_work {
        let reached = giwri_engine::reachable_from(graph, selected);
        for name in reached {
            let Some(summon) = graph.ritual().summons.get(name) else {
                continue;
            };
            if summon.inputs.iter().any(|input| input.source.is_evidence()) {
                return Err(format!(
                    "selected graph reaches unsupported evidence-from inputs at Summon '{name}'; no child continuation was admitted"
                ));
            }
            for input in &summon.inputs {
                let source = input.source.slot_ref();
                let collection = graph
                    .ritual()
                    .summons
                    .get(&source.producer)
                    .and_then(|producer| producer.slots.get(&source.slot))
                    .is_some_and(|slot| slot.kind == SlotKind::Collection);
                if collection {
                    return Err(format!(
                        "selected graph reaches unsupported collection input {}.{} at Summon '{name}'; no child continuation was admitted",
                        source.producer, source.slot
                    ));
                }
            }
        }
    }
    Ok(preflight.has_work)
}

/// A resumed retry can produce a different disposition from the one that
/// originally admitted its successors. Existing Activation origins are
/// immutable, so do not start that retry when it could change the policy bit
/// recorded by an already-admitted direct successor. If no successor
/// Activation exists yet (the producer-result / successor-admission crash
/// window), the real traversal can safely route the retry's actual result.
fn refuse_unresolved_route_rewrites(
    graph: &ValidatedRitual,
    prior: &BTreeMap<Name, giwri_engine::ResumedActivation>,
    producer: &Name,
    activation_id: ActivationId,
) -> Result<(), String> {
    let Some(activation) = prior.get(producer) else {
        return Ok(());
    };
    if activation.activation() != activation_id || activation.disposition().is_some() {
        return Ok(());
    }
    let Some(policy) = graph.policy(producer) else {
        return Ok(());
    };
    for edge in graph
        .edges()
        .iter()
        .filter(|edge| &edge.producer == producer)
    {
        let Some(successor) = prior.get(&edge.consumer) else {
            continue;
        };
        let Some(origin) = (match successor.origin() {
            giwri_engine::ActivationOrigin::IncomingEdges(origins) => {
                origins.iter().find(|origin| origin.producer() == producer)
            }
            giwri_engine::ActivationOrigin::Entry { .. } => None,
        }) else {
            return Err(format!(
                "selected branch has no recorded origin for edge '{producer}' -> '{}'; no child continuation was admitted",
                edge.consumer
            ));
        };
        if origin.source_activation() != Some(activation.activation()) {
            return Err(format!(
                "selected branch has a conflicting source Activation for edge '{producer}' -> '{}'; no child continuation was admitted",
                edge.consumer
            ));
        }
        let recorded = origin.activated();
        // `decide` is reached only for eligible work, never scheduler skips;
        // and a prior WakingResult means the same Activation already has its
        // exact inputs, so it cannot become input-conflicted on this retry.
        // Executor attempts can resolve, fail execution, or fail their output
        // contract. Synthetic recovery fates and Publish ambiguity are not
        // results a retried Waking can produce.
        let can_change = [
            Disposition::Resolved,
            Disposition::ExecutionFailed,
            Disposition::ContractFailed,
        ]
        .into_iter()
        .any(|disposition| policy.successors(disposition).contains(&edge.consumer) != recorded);
        if can_change {
            return Err(format!(
                "cannot resume unresolved Activation '{producer}' because a later result could change whether already-admitted successor '{}' is authorized; explicit reconciliation is required and no child continuation was admitted",
                edge.consumer
            ));
        }
    }
    Ok(())
}

fn continuation_record_id(continuation: ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("a continuation identity is a valid typed record id")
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
        unsandboxed,
        secret,
        events_out,
        observation,
        workspace_root,
        warnings,
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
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
    let effective_configuration =
        EffectiveConfigurationSnapshot::new(&effective_names, selection_source);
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
        ExecutionContinuationRecord::root(continuation_record_id, instance.id());
    let continuation_record = graph_instance_admission_result(ritual_path, continuation_result)?;
    match admit_execution_root(
        content.as_ref(),
        &registry,
        &instance,
        &continuation_record,
        loaded.source_text.as_bytes(),
        &effective_configuration,
    ) {
        Ok(_) => {}
        Err(error) => {
            return Err(graph_instance_admission_error(
                ritual_path,
                error.to_string(),
            ));
        }
    }

    let mut engine = Engine {
        graph: &loaded.graph,
        executor,
        continuation,
        prior_activations: std::collections::BTreeSet::new(),
        prior_inputs: BTreeMap::new(),
        retry_coordinates: BTreeMap::new(),
        resolutions: BTreeMap::new(),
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
        diagnostics: BTreeMap::new(),
        boundaries: BTreeMap::new(),
    };

    let traversal =
        traverse(&loaded.graph, &selected, &mut engine).map_err(traversal_error_to_giwri)?;

    let entries = effective_entries(&loaded.graph, &selected);
    let rendered_payload = payload(
        &entries,
        sandbox_kind,
        &traversal,
        &engine.diagnostics,
        &engine.boundaries,
    );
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
mod tests {
    use super::*;
    use crate::content_substrate::open_content_substrate;

    /// The project root, opened and held, for the tests that call the anchored
    /// entry points directly.
    ///
    /// Production opens this once at project resolution and threads it; a test
    /// that starts from a fixture directory has to do the same thing, and does
    /// it here rather than fifteen times.
    fn held(root: &Path) -> ProjectAnchor {
        ProjectAnchor::open(root).expect("a fixture project root opens")
    }
    use giwri_store::{
        ContentIndex, Continue, DurabilityObserver, DurableRecordRegistry, RecordRegistry,
        RecordingDurability, RegistryFailPoint,
    };
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tempfile::TempDir;

    /// A file with the packaged helper's trust shape — a regular, non-symlink
    /// file owned by root and writable by neither group nor other — that every
    /// Linux host has by construction. procfs creates this entry root:root
    /// 0444 and it can never be a symlink, so it stands in for a helper the
    /// host will confine without this suite needing to create a root-owned
    /// file. A distribution binary such as `/bin/true` does not: its ownership
    /// and symlink-ness follow the host's filesystem layout, which made these
    /// tests pass locally and fail on hosts laid out differently.
    const TRUSTED_FILE: &str = "/proc/version";

    #[test]
    fn resumed_capture_uses_the_admission_grant_not_the_live_manifest_grant() {
        let current = ProjectConfig::parse(
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\nexclude = [\"old-private\"]\nunmapped = \"refuse\"\n",
        )
        .unwrap();
        let pinned = capture_config_with_pinned_grant(
            &current,
            Some(&["src/".to_owned()]),
            &["src/generated/".to_owned()],
            Some(&["giwri.toml".to_owned()]),
        )
        .unwrap();

        assert_eq!(
            pinned
                .capture
                .include
                .iter()
                .map(CapturePattern::to_authored)
                .collect::<Vec<_>>(),
            ["src/"]
        );
        assert_eq!(
            pinned
                .capture
                .exclude
                .iter()
                .map(CapturePattern::to_authored)
                .collect::<Vec<_>>(),
            ["src/generated/"]
        );
        assert_eq!(
            pinned.capture.unmapped,
            giwri_grammar::UnmappedPolicy::Refuse
        );
    }

    #[test]
    fn resumed_capture_refuses_incomplete_or_unrecognized_admission_grants() {
        let current = ProjectConfig::parse(
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\n",
        )
        .unwrap();

        assert!(capture_config_with_pinned_grant(&current, None, &[], Some(&[])).is_err());
        assert!(capture_config_with_pinned_grant(&current, Some(&[]), &[], None).is_err());
        assert!(
            capture_config_with_pinned_grant(
                &current,
                Some(&["/outside".to_owned()]),
                &[],
                Some(&["giwri.toml".to_owned()]),
            )
            .is_err()
        );
        assert!(
            capture_config_with_pinned_grant(
                &current,
                Some(&["src".to_owned()]),
                &[],
                Some(&[".giwri/".to_owned()]),
            )
            .is_err()
        );
    }

    /// Aborts the registry transaction the `n`th time it reaches `point`,
    /// letting every earlier occurrence proceed. This is how the two ways
    /// [`Executor::execute`] can fail *after* a Waking has been authorized —
    /// authorization itself failing, versus its terminal group failing once
    /// the Waking already exists — are told apart in a test: the Waking's
    /// own admission is one registry transaction, and the terminal group's is
    /// the next.
    pub(super) struct StopAtNthTransaction {
        point: RegistryFailPoint,
        remaining: AtomicU32,
    }

    impl StopAtNthTransaction {
        pub(super) fn new(point: RegistryFailPoint, n: u32) -> Self {
            Self {
                point,
                remaining: AtomicU32::new(n),
            }
        }
    }

    impl DurabilityObserver for StopAtNthTransaction {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point == self.point && self.remaining.fetch_sub(1, Ordering::SeqCst) == 1 {
                Continue::Abort
            } else {
                Continue::Proceed
            }
        }
    }

    pub(super) const LINEAR: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        // Unsandboxed sets the payload's working directory to the view
        // root but does not remap `/`, so `/dist` here would be the real
        // host root — the command therefore addresses the view through a
        // path relative to that cwd, exactly as `dist/`.
        "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.resolved = [\"report\"]\n\n",
        "[ritual.summon.report]\n",
        "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]\n",
        "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    );

    pub(super) const STDIN_RITUAL: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"stdin\"\nentries = [\"produce\"]\n\n",
        "[ritual.summon.produce]\n",
        "command = [\"sh\", \"-c\", \"printf 'the declared value'\"]\n",
        "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"sh\", \"-c\", \"cat\"]\n",
        "ambiguous_retry = \"safe\"\n",
        "stdin = { from = \"produce.said\" }\n",
        "slots.echoed = { stream = \"stdout\", kind = \"file\" }\n",
    );

    const TWO_ENTRIES: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\ncommand = [\"true\"]\n\n",
        "[ritual.summon.b]\ncommand = [\"true\"]\n",
    );

    /// A project directory that disposes of what a Waking sealed inside it.
    ///
    /// An executed Waking assembles a read-only execution view under this
    /// root, and a read-only directory refuses the removal of its own
    /// children — so a bare `TempDir` cannot delete one, and reports nothing
    /// when it fails to. The disposal is `giwri_engine::discard_tree`, the same
    /// primitive the engine discards a view with: write authority is restored
    /// first so read scopes cannot refuse their own disposal.
    pub(super) struct Project(TempDir);

    impl Project {
        pub(super) fn path(&self) -> &Path {
            self.0.path()
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            // Relaxed, not removed: `TempDir` still owns the removal, and a
            // failure here is not worth a panic while a test is unwinding.
            drop(giwri_engine::discard_tree(self.0.path()));
        }
    }

    /// An initialized project: the `giwri.toml` every real project root
    /// carries, because admission Capture reads the `[capture]` envelope from
    /// it before any entry runs.
    pub(super) fn project() -> Project {
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("giwri.toml"),
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();
        Project(directory)
    }

    fn source_test_store(root: &Path) -> ContentStore<LocalObjectStore> {
        ContentStore::new(LocalObjectStore::create(root).expect("the fixture store opens"))
    }

    fn source_test_tree(
        content: &ContentStore<LocalObjectStore>,
        entries: Vec<giwri_domain::TreeEntry>,
        children: &[giwri_store::Preserved],
    ) -> ContentDigest {
        let tree = giwri_domain::TreeRecord::new(entries).expect("the fixture tree is ordered");
        content
            .preserve_tree(&tree, children)
            .expect("the fixture tree is preserved")
            .digest()
    }

    #[test]
    fn graph_instance_source_distinguishes_portable_and_external_paths_and_capture_state() {
        let project = project();
        let ritual_path = write_ritual(project.path(), "source text");
        let anchored = held(project.path());
        let content = source_test_store(project.path());

        let external_directory = TempDir::new().unwrap();
        let external_path = external_directory.path().join("external.toml");
        fs::write(&external_path, "external source").unwrap();
        let external = graph_instance_source(
            &external_path,
            &anchored,
            ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"unused"),
            b"external source",
            &content,
        )
        .unwrap();
        assert_eq!(
            external,
            GraphInstanceSource::ExternalLocalPath(external_path)
        );

        let empty_tree = source_test_tree(&content, Vec::new(), &[]);
        let missing = graph_instance_source(
            &ritual_path,
            &anchored,
            empty_tree,
            b"source text",
            &content,
        )
        .unwrap();
        assert!(matches!(
            missing,
            GraphInstanceSource::ProjectRelative {
                captured_kind: None,
                captured_value: None,
                matches_loaded_text: None,
                ..
            }
        ));

        let bytes = content
            .preserve(giwri_domain::DigestDomain::FileContent, b"source text")
            .unwrap();
        let entry =
            giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, bytes.digest()).unwrap();
        let same_tree =
            source_test_tree(&content, vec![entry.clone()], std::slice::from_ref(&bytes));
        let same =
            graph_instance_source(&ritual_path, &anchored, same_tree, b"source text", &content)
                .unwrap();
        assert!(matches!(
            same,
            GraphInstanceSource::ProjectRelative {
                captured_kind: Some(TreeEntryKind::File),
                matches_loaded_text: Some(true),
                ..
            }
        ));

        let different = graph_instance_source(
            &ritual_path,
            &anchored,
            same_tree,
            b"different loaded source",
            &content,
        )
        .unwrap();
        assert!(matches!(
            different,
            GraphInstanceSource::ProjectRelative {
                matches_loaded_text: Some(false),
                ..
            }
        ));

        let directory = content
            .preserve_tree(&giwri_domain::TreeRecord::new(Vec::new()).unwrap(), &[])
            .unwrap();
        let directory_entry =
            giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::Directory, directory.digest())
                .unwrap();
        let directory_tree = source_test_tree(
            &content,
            vec![directory_entry],
            std::slice::from_ref(&directory),
        );
        let captured_directory = graph_instance_source(
            &ritual_path,
            &anchored,
            directory_tree,
            b"source text",
            &content,
        )
        .unwrap();
        assert!(matches!(
            captured_directory,
            GraphInstanceSource::ProjectRelative {
                captured_kind: Some(TreeEntryKind::Directory),
                matches_loaded_text: None,
                ..
            }
        ));
    }

    #[test]
    fn graph_instance_source_refuses_unresolvable_or_nonportable_paths_and_missing_children() {
        let project = project();
        let ritual_path = write_ritual(project.path(), "source text");
        let anchored = held(project.path());
        let content = source_test_store(project.path());
        let tree = source_test_tree(&content, Vec::new(), &[]);

        let missing = project.path().join("missing.toml");
        assert!(graph_instance_source(&missing, &anchored, tree, b"", &content).is_err());

        let missing_tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"not stored");
        assert!(
            graph_instance_source(&ritual_path, &anchored, missing_tree, b"", &content).is_err()
        );

        let nonportable_path = project.path().join("bad\\logical-name.toml");
        fs::write(&nonportable_path, "not portable").unwrap();
        let error =
            graph_instance_source(&nonportable_path, &anchored, tree, b"", &content).unwrap_err();
        assert!(error.contains("valid LogicalPath"));

        let moved = project.path().with_extension("held");
        fs::rename(project.path(), &moved).unwrap();
        let error =
            graph_instance_source(&ritual_path, &anchored, tree, b"", &content).unwrap_err();
        assert!(error.contains("held project root"));
        fs::rename(moved, project.path()).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            let invalid_path = project
                .path()
                .join(std::ffi::OsString::from_vec(vec![b'n', 0xff, b'm']));
            fs::write(&invalid_path, "not portable").unwrap();
            let error =
                graph_instance_source(&invalid_path, &anchored, tree, b"", &content).unwrap_err();
            assert!(error.contains("not UTF-8"));
        }

        let missing_child =
            ContentDigest::compute(giwri_domain::DigestDomain::FileContent, b"absent");
        let broken_entry =
            giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, missing_child).unwrap();
        let broken_record = giwri_domain::TreeRecord::new(vec![broken_entry]).unwrap();
        let broken_tree = content
            .preserve(giwri_domain::DigestDomain::Tree, &broken_record.encode())
            .unwrap()
            .digest();
        let error =
            graph_instance_source(&ritual_path, &anchored, broken_tree, b"", &content).unwrap_err();
        assert!(!error.is_empty());
    }

    pub(super) fn write_ritual(project: &Path, text: &str) -> std::path::PathBuf {
        let path = project.join("r.toml");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn an_unreadable_machine_config_stops_awaken_before_loading_the_ritual() {
        let project = project();
        let missing = project.path().join("missing-local-config.toml");
        let search = crate::local_config::LocalConfigSearch::new(Some(missing.clone()), None, None);
        let error = run_observed_with_local_config(
            &held(project.path()),
            &project.path().join("not-read.r.toml"),
            &[],
            true,
            &[],
            None,
            DurabilityObservation::unobserved(),
            &default_workspace_root(),
            &mut Vec::new(),
            &search,
            crate::history_association::AssociationRequest::Unlinked,
            &mut super::unlinked_association_answer,
        )
        .expect_err("an explicitly named but absent machine config is a refusal");

        assert_eq!(crate::error_code::code(&error), "unreadable_file");
        assert_eq!(error.location(), missing.display().to_string());
        assert_eq!(
            super::unlinked_association_answer(
                &crate::history_association::AssociationQuestion::NoBinding
            )
            .unwrap(),
            crate::history_association::AssociationAnswer::Unlinked
        );
        let admission_error =
            super::graph_instance_admission_error(&missing, "fixture refusal".to_owned());
        assert_eq!(
            crate::error_code::code(&admission_error),
            "graph_instance_admission"
        );
        assert!(admission_error.to_string().contains("fixture refusal"));
    }

    #[test]
    fn a_linear_ritual_resolves_every_summon_unsandboxed() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(sound, "{payload:?}");
        assert_eq!(payload.sandbox, "unsandboxed");
        assert_eq!(payload.visits.len(), 2);
        assert!(
            payload
                .visits
                .iter()
                .all(|visit| visit.disposition == "resolved")
        );
        assert!(render_summary(&payload).starts_with("awakened: 2/2"));
    }

    /// A producer whose declared value the consumer reads on its standard
    /// input, and whose own captured output is a declared value in turn.
    ///
    /// Both directions of the one-way boundary in one traversal: a `stream`
    /// slot finalizing what a payload wrote, and a `stdin` declaration
    /// materializing that value as the next payload's standard input.
    const READS_STANDARD_INPUT: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"produce\"]\n\n",
        "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"printf 'the declared value'\"]\n",
        "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"sh\", \"-c\", \"cat\"]\n",
        "stdin = { from = \"produce.said\" }\n",
        "slots.echoed = { stream = \"stdout\", kind = \"file\" }\n",
    );

    /// The value crosses the boundary twice and arrives byte for byte, and the
    /// resolved input set records where it came from without claiming it
    /// landed anywhere in the view.
    #[test]
    fn a_declared_value_reaches_the_next_payloads_standard_input() {
        let project = project();
        let path = write_ritual(project.path(), READS_STANDARD_INPUT);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();

        assert!(sound, "{payload:?}");
        assert_eq!(payload.visits.len(), 2);
        assert!(
            payload
                .visits
                .iter()
                .all(|visit| visit.disposition == "resolved"),
            "{payload:?}"
        );
    }

    /// One Runtime declaring a payload-secret requirement, delivered through
    /// the companion path variable rather than a plaintext environment merge.
    const DECLARES_A_SECRET: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\ndefault-runtime = \"agent\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.runtime.agent]\ncapabilities = []\n",
        "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
    );

    /// `--secret` resolves a declared requirement from the named invocation
    /// variable. `CARGO_PKG_NAME` is real and always set for a test binary,
    /// so this is a real read of the real invoking environment rather than a
    /// value the test fabricated — the same fixture discipline `giwri-engine`'s
    /// own secret tests use.
    #[test]
    fn a_declared_secret_resolves_through_the_secret_flag() {
        let project = project();
        let path = write_ritual(project.path(), DECLARES_A_SECRET);
        let (payload, sound) = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=CARGO_PKG_NAME".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound, "{payload:?}");
    }

    /// A Runtime that declares a secret and receives no `--secret` selection
    /// for it is truthfully `unconfigured`, never silently ambient.
    #[test]
    fn an_unconfigured_declared_secret_never_launches() {
        let project = project();
        let path = write_ritual(project.path(), DECLARES_A_SECRET);
        let (payload, sound) = run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .expect("the attempt itself is authorized and its known outcome is reported");
        assert!(!sound, "{payload:?}");
        assert_eq!(payload.visits[0].disposition, "execution_failed");

        // The registered detail code is all the durable record keeps; the
        // live reason must reach the operator instead of evaporating.
        let diagnostic = payload.visits[0]
            .diagnostic
            .as_deref()
            .expect("a known never-launched attempt explains itself");
        assert!(
            diagnostic.contains("could not be delivered"),
            "the diagnostic carries the live prose reason: {diagnostic}"
        );
        assert!(
            render_summary(&payload).contains(diagnostic),
            "and the human summary repeats it beside the disposition"
        );
        assert!(
            payload
                .visits
                .iter()
                .all(|visit| visit.disposition != "resolved" || visit.diagnostic.is_none()),
            "an attempt whose payload ran carries no diagnostic"
        );
    }

    /// `--secret` must be `<reference>=<VARIABLE>`, and a malformed selection
    /// is refused before any Waking is even authorized.
    #[test]
    fn a_malformed_secret_selection_is_a_located_refusal() {
        let project = project();
        let path = write_ritual(project.path(), DECLARES_A_SECRET);

        let no_equals = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&no_equals),
            "malformed_secret_selection"
        );
        assert_eq!(no_equals.location(), "--secret");

        let empty_variable = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&empty_variable),
            "malformed_secret_selection"
        );

        let bad_reference = run(
            project.path(),
            &path,
            &[],
            true,
            &["not a name=CARGO_PKG_NAME".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&bad_reference),
            "malformed_secret_selection"
        );

        // A second `=` in the suffix used to be silently folded into the
        // variable name instead of being refused here, deferring the failure
        // into later secret resolution.
        let extra_equals = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=API=KEY".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&extra_equals),
            "malformed_secret_selection"
        );
        assert_eq!(extra_equals.location(), "--secret");

        let leading_digit = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=1BAD".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&leading_digit),
            "malformed_secret_selection"
        );

        let non_portable_character = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=BAD-NAME".to_owned()],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&non_portable_character),
            "malformed_secret_selection"
        );
    }

    /// A variable name using only the portable set — ASCII letters, digits,
    /// and `_`, not starting with a digit — is accepted at `--secret`
    /// parsing, the same shape `giwri-grammar`'s
    /// [`giwri_grammar::EnvironmentVariableName`] already requires for an
    /// authored secret delivery. `a_declared_secret_resolves_through_the_secret_flag`
    /// already exercises this end to end with `CARGO_PKG_NAME`; this asserts
    /// the same acceptance for an underscore-bearing name that is not itself
    /// set in the invoking environment, so the run itself still succeeds and
    /// only the later resolution is `unconfigured` — parsing never refuses
    /// it as `malformed_secret_selection`.
    #[test]
    fn an_underscore_bearing_variable_name_is_accepted_by_selection_parsing() {
        let project = project();
        let path = write_ritual(project.path(), DECLARES_A_SECRET);
        let (payload, sound) = run(
            project.path(),
            &path,
            &[],
            true,
            &["agent-api=GIWRI_R4_TEST_VARIABLE_THAT_IS_NEVER_SET".to_owned()],
            None,
            &mut Vec::new(),
        )
        .expect("selection parsing accepts the portable name; only resolution can fail");
        assert!(!sound, "{payload:?}");
        assert_eq!(payload.visits[0].disposition, "execution_failed");
    }

    /// Every invocation stages a private workspace, and every invocation must
    /// take it away again. Before this was a drop guard, a test suite left
    /// thousands of `/tmp/giwri-awaken/<uuid>` directories behind, one per
    /// `awaken`, because only the ordinary path ever removed anything.
    ///
    /// Both directions are asserted from the same seam: a run that resolves
    /// everything, and a run that fails after the workspace already exists —
    /// the project root becomes unwritable, which the content store refuses,
    /// which is several steps past the creation this test is about.
    #[test]
    fn an_invocation_removes_its_workspace_whichever_way_it_ends() {
        use std::os::unix::fs::PermissionsExt as _;

        fn left_behind(root: &Path) -> usize {
            fs::read_dir(root).unwrap().count()
        }

        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        // Never the shared system temporary directory: a test in this suite
        // must not put anything into a place it does not own.
        let workspace_root = TempDir::new().unwrap();

        let (_, sound) = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::unobserved(),
            workspace_root.path(),
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound);
        assert_eq!(
            left_behind(workspace_root.path()),
            0,
            "a completed invocation leaves nothing beneath the temporary root"
        );

        // A project of its own, because the engine-private root the first run
        // already created beneath the first project would be writable whatever
        // the project directory's own mode says.
        let refusing = TempDir::new().unwrap();
        // The invocation establishes what it may observe before it opens any
        // substrate, so the refused project still needs the configuration that
        // says so — the refusal under test is the unwritable substrate, not a
        // missing envelope.
        fs::write(
            refusing.path().join("giwri.toml"),
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();
        let refused_path = write_ritual(refusing.path(), LINEAR);
        let mut permissions = fs::metadata(refusing.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(refusing.path(), permissions.clone()).unwrap();
        let error = run_observed(
            &held(refusing.path()),
            &refused_path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::unobserved(),
            workspace_root.path(),
            &mut Vec::new(),
        )
        .unwrap_err();
        permissions.set_mode(0o755);
        fs::set_permissions(refusing.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
        assert_eq!(
            left_behind(workspace_root.path()),
            0,
            "and a failing one leaves nothing either"
        );
    }

    /// `report`'s `file`-kind slot is produced but never consumed by
    /// [`LINEAR`]; a third Summon reading it downstream is the only way to
    /// reach the `file`-kind branch of `view_spec` rather than only its
    /// `tree`-kind sibling.
    #[test]
    fn a_downstream_summon_may_read_a_file_kind_slot() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"produce\"]\n\n",
            "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"echo hi > work/out.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/work/\" }]\n",
            "slots.report = { path = \"/work/out.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"cat\", \"in.txt\"]\n",
            "input = [{ from = \"produce.report\", target = \"/in.txt\", access = \"read\" }]\n",
        );
        let path = write_ritual(project.path(), text);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(sound, "{payload:?}");
        assert!(
            payload
                .visits
                .iter()
                .all(|visit| visit.disposition == "resolved")
        );
    }

    /// Two entries whose Summons disagree at one shared target contradict:
    /// the consumer's Activation is `input_conflicted`, recorded rather than
    /// returned as an error, and its own downstream successor is skipped by
    /// the ordinary AND-join rather than by a second rule.
    #[test]
    fn contradicting_inputs_at_one_target_are_input_conflicted_not_an_error() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
            "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"true\"]\n",
            "input = [\n",
            "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "]\n",
        );
        let path = write_ritual(project.path(), text);
        let (payload, sound) = run(
            project.path(),
            &path,
            &["a".to_owned(), "b".to_owned()],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert!(!sound);
        let consume = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "consume")
            .unwrap();
        assert_eq!(consume.disposition, "input_conflicted");
        assert!(consume.attempted);
    }

    /// As above, but the record of the witnessed conflict itself never
    /// becomes durable: a genuine infrastructure failure in
    /// `record_input_conflict`, reported as `input_conflicted` in the
    /// *error* sense rather than recorded as the ordinary terminal
    /// disposition.
    #[test]
    fn a_conflict_record_that_never_becomes_durable_is_a_located_infrastructure_error() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
            "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"true\"]\n",
            "input = [\n",
            "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "]\n",
        );
        let path = write_ritual(project.path(), text);
        // The admission Capture and pinned graph-root pair are the first two
        // crossings. `a` and `b` each then cross six times (their Activation,
        // resolved input set, the bootstrap Runtime's `RuntimeResolution`
        // and `RuntimeResolutionResult` (R3), their Waking, then their
        // terminal group); `consume`'s Activation is crossing fifteen and its
        // conflict record is crossing sixteen, which this observer aborts.
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            16,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &["a".to_owned(), "b".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "input_conflicted");
    }

    /// Locks CAS objects immediately after a chosen transaction has become
    /// durable. This lets the test reach consumer input resolution only after
    /// its Activation provenance is safely recorded.
    struct LockObjectsAfterTransaction {
        objects_directory: std::path::PathBuf,
        remaining: AtomicU32,
    }

    impl DurabilityObserver for LockObjectsAfterTransaction {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            use std::os::unix::fs::PermissionsExt as _;

            if point == RegistryFailPoint::AfterFinalizationBarrier
                && self.remaining.fetch_sub(1, Ordering::SeqCst) == 1
            {
                let mut permissions = fs::metadata(&self.objects_directory)
                    .expect("the fixture object store remains present")
                    .permissions();
                permissions.set_mode(0o000);
                fs::set_permissions(&self.objects_directory, permissions)
                    .expect("the fixture object directory can be sealed");
            }
            Continue::Proceed
        }
    }

    /// As the conflict-recording infrastructure failure above, but for
    /// `resolve_inputs` itself: two independent Summons each resolve a real
    /// `tree` slot, a downstream consumer declares one input nested inside
    /// the other (a genuine `Contains` overlap, which composing requires
    /// actually reading the broader tree's content to check), and the
    /// project's object store is made unreadable the instant both producers
    /// have finished — before the consumer is ever decided.
    #[test]
    fn resolve_inputs_failing_inside_a_real_run_is_a_located_infrastructure_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
            "[ritual.summon.a]\n",
            "command = [\"sh\", \"-c\", \"mkdir -p dist/dir && echo hi > dist/dir/f.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.b]\n",
            "command = [\"sh\", \"-c\", \"mkdir -p dist/dir && echo hi > dist/dir/f.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"true\"]\n",
            "input = [\n",
            "  { from = \"a.artifacts\", target = \"/x/\", access = \"read\" },\n",
            "  { from = \"b.artifacts\", target = \"/x/dir/\", access = \"read\" },\n",
            "]\n",
        );
        let path = write_ritual(project.path(), text);
        let objects_directory = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store")
            .join("objects");
        // Capture + graph root (2), then two complete producer Activations
        // (6 transactions each), then the consumer's Activation (15).
        let observer = Arc::new(LockObjectsAfterTransaction {
            objects_directory: objects_directory.clone(),
            remaining: AtomicU32::new(15),
        });

        let error = run_observed(
            &held(project.path()),
            &path,
            &["a".to_owned(), "b".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        let mut permissions = fs::metadata(&objects_directory).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&objects_directory, permissions).unwrap();

        assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
    }

    #[test]
    fn several_entries_require_explicit_selection() {
        let project = project();
        let path = write_ritual(project.path(), TWO_ENTRIES);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "no_entry_selected");

        let error = run(
            project.path(),
            &path,
            &["nope".to_owned()],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "undeclared_entry");

        let (payload, sound) = run(
            project.path(),
            &path,
            &["a".to_owned(), "b".to_owned()],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound);
        assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn an_invalid_entry_name_is_a_located_error() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let error = run(
            project.path(),
            &path,
            &["not a name".to_owned()],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "invalid_entry_name");
    }

    #[test]
    fn a_workspace_root_the_engine_cannot_create_beneath_reports_a_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let path = write_ritual(project.path(), LINEAR);

        // A dedicated, per-test workspace root (never the shared system
        // temporary directory every concurrently running test and every
        // real `awaken` invocation also uses), locked down before the
        // executor's own per-invocation subdirectory can be created beneath
        // it.
        let workspace_parent = TempDir::new().unwrap();
        let mut permissions = fs::metadata(workspace_parent.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(workspace_parent.path(), permissions.clone()).unwrap();

        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::unobserved(),
            workspace_parent.path(),
            &mut Vec::new(),
        )
        .unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(workspace_parent.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn a_project_root_the_engine_cannot_write_beneath_reports_a_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let mut permissions = fs::metadata(project.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(project.path(), permissions.clone()).unwrap();

        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(project.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn a_registry_the_engine_cannot_create_reports_its_own_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        LocalObjectStore::observed_by(project.path(), DurabilityObservation::unobserved()).unwrap();

        let store_directory = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        let mut permissions = fs::metadata(&store_directory).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(&store_directory, permissions.clone()).unwrap();

        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(&store_directory, permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    /// The object store is the second substrate component to open: the
    /// shared metadata file's content-index role creates fine beneath a
    /// writable `store`, and then the object store's own layout is refused
    /// because a file squats where its directories belong.
    #[test]
    fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);

        let store_directory = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        fs::create_dir_all(&store_directory).unwrap();
        fs::write(store_directory.join("objects"), b"a file, not a directory").unwrap();

        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn a_broken_document_fails_before_any_execution() {
        let project = project();
        let path = write_ritual(project.path(), "giwri_schema = ");
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "syntax");
    }

    /// An `edit` binding with no corresponding declared input has no base to
    /// edit. Static graph validation reasons about scope refinement and
    /// overlap, never about assembly-time source availability, so this
    /// Ritual is a legitimate authored document that only fails once
    /// `awaken` actually tries to stage it — a genuine infrastructure/
    /// declaration failure this slice reports as `execution_staging_failed`,
    /// never a silent success.
    #[test]
    fn an_edit_binding_with_no_base_fails_staging_rather_than_execution() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"broken\"]\n\n",
            "[ritual.summon.broken]\ncommand = [\"true\"]\n",
            "binding = [{ kind = \"edit\", path = \"/foo/\" }]\n",
        );
        let path = write_ritual(project.path(), text);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "execution_staging_failed");
    }

    /// Without the flag, the run is sandboxed or it does not happen. Which of
    /// those two a host produces is a property of the host — a machine with the
    /// package installed and its profile loaded provides isolation, a build
    /// host or CI runner does not — so this asserts the law rather than either
    /// outcome: no invocation without `--unsandboxed` ever runs unsandboxed.
    #[test]
    fn without_unsandboxed_a_run_is_either_isolated_or_refused() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        // Asserted without branching on the host's answer, so that both hosts
        // exercise the same statement: the outcome is rendered and the one
        // thing it must never say is looked for. A refusal names
        // `--unsandboxed` as its locus, so the field is matched rather than
        // the word.
        let outcome = format!(
            "{:?}",
            run(
                project.path(),
                &path,
                &[],
                false,
                &[],
                None,
                &mut Vec::new()
            )
        );
        assert!(
            !outcome.contains("sandbox: \"unsandboxed\""),
            "without the flag a run is isolated or refused, never degraded: {outcome}"
        );

        // BSIE-S1 strengthens the same law one step further, and states the
        // stronger half deterministically rather than leaving it to whatever
        // this host happens to provide: "isolated" now means a helper the host
        // will actually confine, so *no* origin admits one it will not. The
        // helper below is a file this test created, which is therefore owned by
        // the test user rather than root — the honest state of any helper
        // outside a package — and every origin in the resolution order is
        // asked about it, so a future fourth origin that quietly warned and ran
        // would fail here rather than pass unnoticed.
        let dir = TempDir::new().unwrap();
        let helper = dir.path().join("giwri-sandbox-helper");
        std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
        for origin in giwri_sandbox::HelperOrigin::ALL {
            let installed = InstalledHelper::new(&helper, origin);
            assert!(
                select_resolved_sandbox(Ok(installed), project.path(), &mut Vec::new()).is_err(),
                "a {origin} helper this host will not confine must never run a payload by default"
            );
        }
    }

    #[test]
    fn a_failing_command_is_reported_as_a_terminal_disposition_not_an_error() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"false\"]\n",
        );
        let path = write_ritual(project.path(), text);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(!sound);
        assert_eq!(payload.visits[0].disposition, "execution_failed");
        assert!(render_summary(&payload).contains("not resolved"));
    }

    /// A two-Summon Ritual whose producer fails, so its downstream consumer
    /// is skipped by the ordinary AND-join.
    const PRODUCER_FAILS: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
        "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    );

    /// A failed producer's default policy activates nothing, so its
    /// `from`-consuming downstream Summon is `skipped` by the ordinary
    /// AND-join — reported as `attempted: false`, and (under `--events`) as
    /// its own `activation_skipped` event, never `decide`d at all.
    #[test]
    fn a_downstream_consumer_of_a_failed_producer_is_skipped_not_attempted() {
        let project = project();
        let path = write_ritual(project.path(), PRODUCER_FAILS);
        let mut events = Vec::new();
        let (payload, sound) = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut events),
            &mut Vec::new(),
        )
        .unwrap();
        assert!(!sound);
        let report = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "report")
            .unwrap();
        assert_eq!(report.disposition, "skipped");
        assert!(!report.attempted);

        let rendered = String::from_utf8(events).unwrap();
        assert!(
            rendered.contains("\"kind\":\"activation_skipped\""),
            "{rendered}"
        );
        assert!(rendered.contains("\"summon\":\"report\""), "{rendered}");
    }

    /// A `Write` sink that refuses every write: the broken end of an
    /// `--events` pipe, observed on the very first event.
    struct RefuseEveryWrite;

    impl std::io::Write for RefuseEveryWrite {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("the event sink is closed"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// An invocation that promised to stream every authoritative fact and
    /// cannot deliver even the first one must fail, never report success
    /// over a truncated stream.
    #[test]
    fn a_sink_that_refuses_the_first_event_fails_the_invocation() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let mut sink = RefuseEveryWrite;
        std::io::Write::flush(&mut sink).expect("refusal is per write; flush buffers nothing");
        let error = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut sink),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "event_stream_unwritable");
    }

    /// A `Write` sink that accepts every event until the stream carries an
    /// `activation_skipped` event, then refuses. `write_event`'s `writeln!`
    /// may split one NDJSON line across several `write` calls (the formatted
    /// content, then the newline), so this matches on the accumulated bytes
    /// rather than on any single call or call count.
    struct FailOnSkip {
        buffered: String,
    }

    impl std::io::Write for FailOnSkip {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.buffered.push_str(&String::from_utf8_lossy(buf));
            if self.buffered.contains("activation_skipped") {
                return Err(std::io::Error::other("the event sink closed at the skip"));
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The skip notification is as much a promised fact as a terminal
    /// disposition: a sink that swallows the run's Waking events but refuses
    /// the `activation_skipped` line still fails the invocation.
    #[test]
    fn a_sink_that_refuses_the_skip_event_fails_the_invocation() {
        let project = project();
        let path = write_ritual(project.path(), PRODUCER_FAILS);
        let mut sink = FailOnSkip {
            buffered: String::new(),
        };
        std::io::Write::flush(&mut sink).expect("refusal is per write; flush buffers nothing");
        let error = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut sink),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "event_stream_unwritable");
    }

    /// The same skip with no `--events` sink at all: the notification has
    /// nowhere to go and the invocation still completes and reports the skip
    /// in its terminal payload.
    #[test]
    fn a_skip_with_no_event_sink_completes_without_a_stream() {
        let project = project();
        let path = write_ritual(project.path(), PRODUCER_FAILS);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(!sound);
        let report = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "report")
            .unwrap();
        assert_eq!(report.disposition, "skipped");
        assert!(!report.attempted);
    }

    /// With no `--entry` given, a single-entry Ritual auto-selects its sole
    /// entry — and the terminal payload reports that effective selection, not
    /// the empty argv it was derived from.
    #[test]
    fn a_sole_declared_entry_is_reported_even_when_none_was_selected() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let (payload, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(sound);
        assert_eq!(payload.entries, vec!["build".to_owned()]);
    }

    /// A repeated `--entry` flag selects its entry once, and the terminal
    /// payload reports the deduplicated selection the traversal actually
    /// received, in canonical name order.
    #[test]
    fn duplicate_entry_flags_are_reported_once_in_canonical_order() {
        let project = project();
        let path = write_ritual(project.path(), TWO_ENTRIES);
        let (payload, sound) = run(
            project.path(),
            &path,
            &["b".to_owned(), "a".to_owned(), "a".to_owned()],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound);
        assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn an_evidence_from_input_is_a_located_refusal() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"false\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            "input = [{ evidence-from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
        );
        let path = write_ritual(project.path(), text);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unsupported_evidence_input"
        );
    }

    /// The instance-initial project state is a real pinned value, not a
    /// refusal: an entry that binds `project.capture` reads what the admission
    /// Capture observed, and reads it from the Capture observation rather than
    /// from an Activation resolution no boundary transition ever produced.
    #[test]
    fn project_capture_is_pinned_at_admission_and_bound_by_its_consumers() {
        let project = project();
        fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/seen.txt\"]\n",
            "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.seen = { path = \"/out/seen.txt\", kind = \"file\" }\n",
        );
        let path = write_ritual(project.path(), text);
        let (rendered, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(sound, "the admitted project state resolves the entry");
        assert_eq!(rendered.visits.len(), 1);
        assert_eq!(rendered.visits[0].disposition, "resolved");
    }

    /// Exactly one Capture admits the instance, however many consumers bind
    /// `project.capture` and wherever in the graph they sit. Two consumers at
    /// two different ranks are the shape that would expose a lazily scheduled
    /// hidden Capture: each would observe on first reference, and the count
    /// would follow the traversal.
    #[test]
    fn one_capture_admits_the_instance_however_many_consumers_bind_it() {
        let project = project();
        fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"first\"]\n\n",
            "[ritual.summon.first]\n",
            "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/one.txt\"]\n",
            "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.one = { path = \"/out/one.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"second\"]\n\n",
            "[ritual.summon.second]\n",
            "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/two.txt\"]\n",
            "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.two = { path = \"/out/two.txt\", kind = \"file\" }\n",
        );
        let path = write_ritual(project.path(), text);
        let (rendered, sound) =
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
        assert!(sound);
        assert_eq!(rendered.visits.len(), 2);

        let observation = DurabilityObservation::unobserved();
        let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            observation,
            index.as_ref(),
        );
        let captures = registry
            .enumerate(Some(giwri_domain::RecordKind::Capture))
            .unwrap();
        assert_eq!(
            captures.len(),
            1,
            "admission Capture happens once per GraphInstance, not once per consumer"
        );
    }

    /// What an invocation may observe is established before anything else it
    /// does: a project whose `[capture]` envelope cannot be read never opens a
    /// substrate, never admits an instance, and never reaches a traversal, so
    /// no entry runs and no Waking is attempted.
    ///
    /// The refusal is the ordinary unreadable-file one every command gives for
    /// the same file, because it is the same reading — taken once, here, and
    /// carried to admission rather than taken again there.
    #[test]
    fn an_unreadable_capture_envelope_never_begins_execution() {
        let project = project();
        let configuration = project.path().join("giwri.toml");
        fs::remove_file(&configuration).unwrap();
        let path = write_ritual(project.path(), LINEAR);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "unreadable_file");
        assert_eq!(error.location(), configuration.display().to_string());
    }

    /// An envelope that reads fine but a Capture that cannot be made durable
    /// is the same admission failure: the instance-initial fact was never
    /// recorded, so there is nothing for `project.capture` to name.
    #[test]
    fn an_unrecordable_admission_capture_stops_the_instance() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            1,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &std::env::temp_dir(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    }

    /// A malformed `giwri.toml` stops the invocation for the same reason and in
    /// the same place: what it is allowed to observe has not been established,
    /// so nothing observes anything.
    #[test]
    fn an_unparseable_capture_envelope_never_begins_execution() {
        let project = project();
        fs::write(project.path().join("giwri.toml"), "giwri_schema = ").unwrap();
        let path = write_ritual(project.path(), LINEAR);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_ne!(
            crate::error_code::code(&error),
            "graph_instance_admission",
            "the envelope is refused where it is read, before an instance is admitted"
        );
        assert!(!error.to_string().is_empty());
    }

    /// A useless authored narrowing is a warning on an admission that
    /// succeeded, and it reaches the caller as soon as the envelope parses.
    /// A project whose own scope demands `refuse` never reaches an Activation:
    /// admission refuses first, with its own code rather than the generic
    /// admission failure.
    #[test]
    fn an_unmapped_node_under_refuse_stops_the_instance_before_any_activation() {
        let project = project();
        fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"r.toml\"]\nunmapped = \"refuse\"\n"
            ),
        )
        .unwrap();
        fs::write(project.path().join("unspoken.txt"), "nobody said\n").unwrap();
        let path = write_ritual(project.path(), TWO_ENTRIES);

        let mut warnings = Vec::new();
        let refused = run(
            project.path(),
            &path,
            &["a".to_owned()],
            true,
            &[],
            None,
            &mut warnings,
        )
        .expect_err("the project's own scope demands the refusal");

        assert_eq!(
            crate::error_code::code(&refused),
            "capture_unmapped_refused",
            "not folded into graph_instance_admission: {refused}"
        );
        assert_eq!(refused.location(), project.path().display().to_string());
        assert!(
            refused.to_string().contains("unspoken.txt"),
            "the refusal names the node: {refused}"
        );
        assert!(
            warnings.is_empty(),
            "a refused admission reports no host warning, because it recorded nothing"
        );
        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the substrate opens");
        assert!(
            index.enumerate().unwrap().is_empty(),
            "refusal leaves no CAS objects"
        );
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        for kind in [
            RecordKind::Capture,
            RecordKind::GraphInstance,
            RecordKind::ExecutionContinuation,
            RecordKind::Activation,
        ] {
            assert!(registry.enumerate(Some(kind)).unwrap().is_empty());
        }
        let source_digest = ContentDigest::compute(
            giwri_domain::DigestDomain::DefinitionText,
            &fs::read(path).expect("the loaded definition remains on disk"),
        );
        assert!(
            !content.contains(&source_digest).unwrap(),
            "refusal happens before the source DefinitionText is preserved"
        );
    }

    #[test]
    fn a_useless_admission_narrowing_warns_without_stopping_the_instance() {
        let project = project();
        fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src\"]\nexclude = [\"docs/api\", \"docs\"]\n"
            ),
        )
        .unwrap();
        let path = write_ritual(project.path(), TWO_ENTRIES);
        let mut warnings = Vec::new();
        let (_, sound) = run(
            project.path(),
            &path,
            &["a".to_owned()],
            true,
            &[],
            None,
            &mut warnings,
        )
        .unwrap();
        assert!(sound);
        // Both families reach the operator on this path: the authored
        // narrowing, seeded from the configuration before anything ran, and the
        // admission walk's own observation that the grant never spoke for the
        // Ritual document sitting beside it.
        assert_eq!(
            warnings
                .iter()
                .map(|warning| (warning.code.as_str(), warning.location.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("exclude_covered_by_exclude", "capture.exclude[0]"),
                ("capture_unmapped", "r.toml"),
            ]
        );

        // And the same warning survives an invocation that never gets as far as
        // admitting anything. The warning belongs to the configuration, which
        // is read first; a stage that fails after it — a document that will not
        // load, a sandbox helper the host will not provide — has nothing to say
        // about whether the narrowing was useless.
        let mut warnings = Vec::new();
        run(
            project.path(),
            &project.path().join("absent.toml"),
            &["a".to_owned()],
            true,
            &[],
            None,
            &mut warnings,
        )
        .expect_err("there is no such Ritual document");
        assert_eq!(
            warnings.len(),
            1,
            "the configuration's warning outlives the refusal that followed it"
        );
        assert_eq!(warnings[0].code, "exclude_covered_by_exclude");
    }

    #[test]
    fn capture_warnings_survive_a_malformed_secret_selection() {
        let project = project();
        fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n"
            ),
        )
        .unwrap();
        let mut warnings = Vec::new();

        let error = run(
            project.path(),
            &project.path().join("not-loaded.toml"),
            &[],
            true,
            &["malformed".to_owned()],
            None,
            &mut warnings,
        )
        .expect_err("the malformed selection is refused");

        assert_eq!(
            crate::error_code::code(&error),
            "malformed_secret_selection"
        );
        assert_eq!(
            warnings
                .iter()
                .map(|warning| warning.code.as_str())
                .collect::<Vec<_>>(),
            ["exclude_covered_by_exclude"],
            "the config warning is seeded before parsing --secret"
        );
    }

    #[test]
    fn a_collection_input_is_a_located_refusal() {
        let project = project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"list\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"sh\", \"-c\", \"echo '[]' > out/manifest.json\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.items = { path = \"/out/manifest.json\", kind = \"collection\" }\n",
            "policy.resolved = [\"use-items\"]\n\n",
            "[ritual.summon.use-items]\ncommand = [\"true\"]\n",
            "input = [{ from = \"list.items\", target = \"/in/\", access = \"read\" }]\n",
        );
        let path = write_ritual(project.path(), text);
        let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "unsupported_collection_input"
        );
    }

    /// A `Write` adapter that snapshots how many durability boundaries a
    /// shared [`RecordingDurability`] had already reached immediately before
    /// each fragment of an NDJSON line is written.
    struct Ordered<'a> {
        buffer: &'a mut Vec<u8>,
        recorder: Arc<RecordingDurability>,
        snapshots: Vec<usize>,
    }

    impl std::io::Write for Ordered<'_> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.snapshots.push(self.recorder.points().len());
            self.buffer.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Activation provenance and the run-root records precede input
    /// resolution. Losing the resolved-input record still stops the attempt
    /// before any authority exists to run it, and is a dataflow-infrastructure
    /// failure rather than an authorization failure.
    #[test]
    fn an_unrecordable_resolved_input_set_stops_the_activation_before_authorization() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            4,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
    }

    /// R3: when the bootstrap Runtime's own `RuntimeResolution` cannot be
    /// made durable, `awaken` reports it distinctly from an authorization
    /// failure — no Waking is even attempted, because no provider work was
    /// ever authorized.
    #[test]
    fn a_bootstrap_runtime_resolution_failure_is_reported_distinctly() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        // The fifth crossing is `build`'s own `RuntimeResolution` admission:
        // Capture, root, Activation, and the resolved empty input set precede
        // it.
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            5,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "execution_runtime_unavailable"
        );
    }

    #[test]
    fn an_authorization_failure_stops_the_waking_before_it_ever_runs() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        // Capture, the graph root, Activation, resolved inputs, and both
        // bootstrap Runtime records precede `build`'s Waking.
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            7,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(
            crate::error_code::code(&error),
            "execution_authorization_failed"
        );
    }

    #[test]
    fn an_unobserved_terminal_group_is_distinguished_from_an_authorization_failure() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        // One crossing beyond the authorization-failure case: its Waking
        // finalizes, and its terminal group is stopped instead.
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            8,
        ));
        let error = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert_eq!(crate::error_code::code(&error), "execution_unobserved");
    }

    /// This crate links its own compiled copy of `giwri_engine`'s generic
    /// `Executor` and the `Attempt`/`ExecutionFailure` surface it returns.
    /// The production code above only ever pattern-matches
    /// `ExecutionFailure`'s variants and reads `Attempt::disposition()`/
    /// `fate()`; it never calls the other accessors those types expose. This
    /// test calls `giwri_engine::Executor` the same direct way `giwri_engine`'s
    /// own tests do, and exercises the rest of that surface, so this crate's
    /// separately linked copy of it is exercised too.
    #[test]
    fn the_attempt_and_execution_failure_surface_this_crate_never_calls_directly_still_works() {
        let first_project = project();
        let path = write_ritual(first_project.path(), LINEAR);
        let document = fs::read_to_string(&path).unwrap();
        let ritual = giwri_grammar::RitualDocument::parse(&document)
            .unwrap()
            .ritual;
        let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
        let summon_name = Name::new("build").unwrap();
        let summon = graph.ritual().summons[&summon_name].clone();
        let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
            .expect("the fixture declares this Summon");

        let objects = LocalObjectStore::create(first_project.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry =
            DurableRecordRegistry::create(first_project.path(), content.clone()).unwrap();
        let cache = MaterializationCache::under(first_project.path());
        // The same concrete `Sandbox` wrapper `select_sandbox` hands the
        // production `Engine`, rather than `Unsandboxed` directly: a
        // different concrete `Sandbox` type parameter is a distinct
        // monomorphization of `Executor::execute` with its own separate
        // coverage, and this test's point is to exercise the copy this
        // crate's production code and its other tests already share.
        let sandbox = AnySandbox::None(Unsandboxed::new());

        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            summon_name.clone(),
            &summon,
            runtime.definition(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                giwri_grammar::BindingKind::Create,
                giwri_grammar::ViewPath::new("/dist").unwrap(),
            )]),
        );
        let executor = Executor::new(
            &content,
            &registry,
            &sandbox,
            &cache,
            first_project.path().join("work"),
            ExecutorInstanceId::generate(),
        );
        let attempt = executor
            .execute(&plan, runtime)
            .expect("the attempt completed")
            .expect_attempted();

        assert_eq!(attempt.disposition(), Disposition::Resolved);
        assert!(!attempt.left_activation_unresolved());
        assert_eq!(attempt.waking().waking().as_uuid().get_version_num(), 7);
        assert!(registry.lookup(attempt.result().id()).unwrap().is_some());
        assert_eq!(giwri_engine::observed_slots(&attempt).len(), 1);
        let _ = giwri_engine::retained_evidence(&attempt);

        // A second attempt, whose own registry transaction (the third
        // crossing, after the bootstrap Runtime's two admissions) is
        // interrupted, distinctly from that success.
        let second_project = project();
        let second_objects = LocalObjectStore::create(second_project.path()).unwrap();
        let second_content = Arc::new(ContentStore::new(second_objects));
        let second_registry = DurableRecordRegistry::observed_by(
            second_project.path(),
            second_content.clone(),
            DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                3,
            ))),
        )
        .unwrap();
        let second_executor = Executor::new(
            &second_content,
            &second_registry,
            &sandbox,
            &cache,
            second_project.path().join("work"),
            ExecutorInstanceId::generate(),
        );
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            summon_name,
            &summon,
            runtime.definition(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                giwri_grammar::BindingKind::Create,
                giwri_grammar::ViewPath::new("/dist").unwrap(),
            )]),
        );
        let failure = second_executor
            .execute(&plan, runtime)
            .expect_err("the Waking's own transaction was interrupted");

        assert!(matches!(failure, ExecutionFailure::Authorization(_)));
        assert_eq!(failure.ambiguous_waking(), None);
        assert!(!failure.may_have_executed());
        assert!(
            failure
                .to_string()
                .contains("the Waking could not be made authoritative")
        );
    }

    /// `giwri-cli` links its own compiled copy of the private
    /// `ObservationFailure` conversion path `giwri_engine::waking::Executor`
    /// reports a genuinely unreadable slot through. This drives a real
    /// process — through this crate's own linked `Executor::execute` — that
    /// really exits `0` and really leaves its declared slot unreadable, so
    /// that copy is exercised by an actual failure rather than only by
    /// pattern-matching `ExecutionFailure`'s already-known variants, which is
    /// all the production mapping above ever does.
    #[test]
    fn an_unreadable_slot_after_a_real_process_is_reported_as_unobserved() {
        let project = project();
        let document = concat!(
            "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
            "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"/bin/sh\", \"-c\", ",
            "\"printf x > dist/report.txt && chmod 000 dist/report.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        );
        let ritual = giwri_grammar::RitualDocument::parse(document)
            .unwrap()
            .ritual;
        let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
        let summon_name = Name::new("build").unwrap();
        let summon = graph.ritual().summons[&summon_name].clone();
        let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
            .expect("the fixture declares this Summon");

        let objects = LocalObjectStore::create(project.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
        let cache = MaterializationCache::under(project.path());
        let sandbox = AnySandbox::None(Unsandboxed::new());

        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            summon_name,
            &summon,
            runtime.definition(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                giwri_grammar::BindingKind::Create,
                giwri_grammar::ViewPath::new("/dist").unwrap(),
            )]),
        );
        let executor = Executor::new(
            &content,
            &registry,
            &sandbox,
            &cache,
            project.path().join("work"),
            ExecutorInstanceId::generate(),
        );

        let failure = executor
            .execute(&plan, runtime)
            .expect_err("the process exited 0 but its declared slot could not be read back");

        assert!(
            matches!(failure, ExecutionFailure::Unobserved { .. }),
            "a permission-denied slot read is an observation failure: {failure}"
        );
        assert!(failure.may_have_executed());
        assert!(failure.to_string().contains("may have executed"));
        assert!(
            failure.ambiguous_waking().is_some(),
            "the process really ran under an authoritative Waking"
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .unwrap()
                .is_empty(),
            "a permission-denied read invents no terminal outcome"
        );
        let source = std::error::Error::source(&failure)
            .expect("the boxed cause chains to the permission-denied read that caused it");
        assert!(
            std::error::Error::source(source).is_some(),
            "the private ObservationFailure this crate never names chains to the read error too"
        );
    }

    /// The sibling of the slot-observation case above: the declared slot is
    /// perfectly readable, but a second, undeclared file the same `create`
    /// binding also produced is not, so the failure surfaces during harvest
    /// rather than during slot observation — a genuinely different arm of
    /// the same private `ObservationFailure` conversion path, driven the
    /// same direct way through this crate's own linked `Executor::execute`.
    #[test]
    fn an_unreadable_harvest_candidate_after_a_real_process_is_reported_as_unobserved() {
        let project = project();
        let document = concat!(
            "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
            "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"/bin/sh\", \"-c\", ",
            "\"printf x > dist/report.txt && printf y > dist/other.txt \
              && chmod 000 dist/other.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        );
        let ritual = giwri_grammar::RitualDocument::parse(document)
            .unwrap()
            .ritual;
        let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
        let summon_name = Name::new("build").unwrap();
        let summon = graph.ritual().summons[&summon_name].clone();
        let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
            .expect("the fixture declares this Summon");

        let objects = LocalObjectStore::create(project.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
        let cache = MaterializationCache::under(project.path());
        let sandbox = AnySandbox::None(Unsandboxed::new());

        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            summon_name,
            &summon,
            runtime.definition(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                giwri_grammar::BindingKind::Create,
                giwri_grammar::ViewPath::new("/dist").unwrap(),
            )]),
        );
        let executor = Executor::new(
            &content,
            &registry,
            &sandbox,
            &cache,
            project.path().join("work"),
            ExecutorInstanceId::generate(),
        );

        let failure = executor.execute(&plan, runtime).expect_err(
            "the declared slot could be read but an undeclared sibling in the same scope \
             could not be harvested",
        );

        assert!(
            matches!(failure, ExecutionFailure::Unobserved { .. }),
            "a permission-denied harvest read is an observation failure: {failure}"
        );
        assert!(failure.may_have_executed());
        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .unwrap()
                .is_empty(),
            "a permission-denied read invents no terminal outcome"
        );
        let source = std::error::Error::source(&failure)
            .expect("the boxed cause chains to the permission-denied read that caused it");
        assert!(
            std::error::Error::source(source).is_some(),
            "the private ObservationFailure this crate never names chains to the read error too"
        );
    }

    /// The third arm of the same private `ObservationFailure` conversion
    /// path: the process really runs and every observation of it succeeds,
    /// but the terminal group's own registry transaction cannot be made
    /// durable, so the boxed cause this crate's linked `Executor::execute`
    /// hands back is an `ExecutionRecordError` rather than a filesystem one.
    #[test]
    fn a_terminal_group_that_cannot_be_recorded_is_reported_as_unobserved() {
        let project = project();
        let document = concat!(
            "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
            "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n",
        );
        let ritual = giwri_grammar::RitualDocument::parse(document)
            .unwrap()
            .ritual;
        let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
        let summon_name = Name::new("build").unwrap();
        let summon = graph.ritual().summons[&summon_name].clone();
        let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
            .expect("the fixture declares this Summon");

        let objects = LocalObjectStore::create(project.path()).unwrap();
        let content = Arc::new(ContentStore::new(objects));
        // The bootstrap Runtime's two admissions and the Waking's own
        // transaction are the first three crossings; the terminal group's is
        // the fourth, which this observer stops.
        let registry = DurableRecordRegistry::observed_by(
            project.path(),
            content.clone(),
            DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                4,
            ))),
        )
        .unwrap();
        let cache = MaterializationCache::under(project.path());
        let sandbox = AnySandbox::None(Unsandboxed::new());

        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            summon_name,
            &summon,
            runtime.definition(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        );
        let executor = Executor::new(
            &content,
            &registry,
            &sandbox,
            &cache,
            project.path().join("work"),
            ExecutorInstanceId::generate(),
        );

        let failure = executor
            .execute(&plan, runtime)
            .expect_err("the terminal group's own transaction was interrupted");

        assert!(
            matches!(failure, ExecutionFailure::Unobserved { .. }),
            "an unrecordable terminal group is an observation failure: {failure}"
        );
        assert!(failure.may_have_executed());
        let source = std::error::Error::source(&failure)
            .expect("the boxed cause chains to the storage failure that caused it");
        assert!(
            std::error::Error::source(source).is_some(),
            "the private ObservationFailure this crate never names chains to the storage \
             failure too"
        );
    }

    #[test]
    fn select_real_sandbox_chooses_by_availability_alone() {
        let selected = select_real_sandbox(
            LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"),
            &giwri_sandbox::Availability::Available,
        )
        .unwrap();
        assert_eq!(selected.kind(), SandboxKind::LinuxNamespaces);

        // A representative diagnosis, produced by a real probe of a helper that
        // is definitely not there. Probing the packaged path would make this
        // assertion a property of the machine running the suite rather than of
        // the composition: a host with the package installed answers
        // `Available`.
        let scratch = TempDir::new().unwrap();
        let absent = scratch.path().join("giwri-sandbox-helper");
        let unavailable = probe(
            &LinuxNamespaceSandbox::unconfined_at(&absent),
            scratch.path().join("sandbox-probe"),
        );
        assert!(!unavailable.is_available());
        assert!(
            unavailable
                .to_string()
                .contains(&absent.display().to_string()),
            "the refusal names the helper that was probed: {unavailable}"
        );

        let refused =
            select_real_sandbox(LinuxNamespaceSandbox::unconfined_at(&absent), &unavailable)
                .unwrap_err();
        assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
    }

    /// The trusted path constructs through `confined`: /bin/true is root-owned
    /// and unwritable — the trust shape of a packaged install — so selection
    /// reaches the probe with no warning, and the probe then refuses a binary
    /// that speaks no sandbox protocol.
    #[test]
    fn a_helper_the_host_confines_is_selected_without_a_trust_warning() {
        let scratch = TempDir::new().unwrap();
        let mut warnings = Vec::new();
        let installed = InstalledHelper::new(TRUSTED_FILE, giwri_sandbox::HelperOrigin::Packaged);
        let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
            .expect_err("a trusted file that is not a helper answers no report");
        assert_eq!(
            crate::error_code::code(&refused),
            "sandbox_unavailable",
            "{refused:?}"
        );
        assert!(
            warnings.is_empty(),
            "a helper the host confines warns about nothing: {warnings:?}"
        );
    }

    /// Absence is unavailability, not an operator's insecure choice: no
    /// warning, no tamper refusal, and the probe names what is missing.
    #[test]
    fn an_absent_helper_is_unavailability_with_no_trust_verdict() {
        let scratch = TempDir::new().unwrap();
        let mut warnings = Vec::new();
        let installed = InstalledHelper::new(
            scratch.path().join("absent-helper"),
            giwri_sandbox::HelperOrigin::Override,
        );
        let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
            .expect_err("nothing is installed to select");
        assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
        assert!(
            warnings.is_empty(),
            "absence is not an insecure choice to warn about: {warnings:?}"
        );
    }

    /// Every way the helper can fail to resolve is a refusal, attributed to
    /// whichever of the two things the operator got wrong.
    #[test]
    fn an_unresolvable_helper_is_refused_and_located_where_the_fault_is() {
        let stated = unresolvable_helper(&HelperResolutionError::OverrideRelative(
            "target/debug/giwri-sandbox-helper".into(),
        ));
        assert_eq!(crate::error_code::code(&stated), "sandbox_unavailable");
        let rendered = stated.to_string();
        assert!(
            rendered.contains(giwri_sandbox::HELPER_PATH_VARIABLE),
            "a bad override is located at the variable, not the flag: {rendered}"
        );
        assert!(rendered.contains("absolute path"), "{rendered}");

        let absent = unresolvable_helper(&HelperResolutionError::OverrideAbsent(
            "/nowhere/giwri-sandbox-helper".into(),
        ));
        assert!(
            absent
                .to_string()
                .contains(giwri_sandbox::HELPER_PATH_VARIABLE)
        );

        let uninstalled = unresolvable_helper(&HelperResolutionError::NotInstalled(vec![
            giwri_sandbox::PACKAGED_HELPER_PATH.into(),
        ]));
        let rendered = uninstalled.to_string();
        assert_eq!(crate::error_code::code(&uninstalled), "sandbox_unavailable");
        assert!(
            rendered.contains("--unsandboxed"),
            "nothing installed is the flag's question, not the variable's: {rendered}"
        );
        assert!(rendered.contains(giwri_sandbox::PACKAGED_HELPER_PATH));
    }

    /// Both ways the default path can refuse, and the one way it does not.
    /// Neither refusal depends on what happens to be installed: the resolution
    /// is handed in.
    #[test]
    fn the_default_path_refuses_whether_the_helper_cannot_be_named_or_cannot_be_run() {
        let scratch = TempDir::new().unwrap();

        let mut warnings = Vec::new();
        let unnamed = select_resolved_sandbox(
            Err(HelperResolutionError::NotInstalled(vec![
                giwri_sandbox::PACKAGED_HELPER_PATH.into(),
            ])),
            scratch.path(),
            &mut warnings,
        )
        .expect_err("a helper that cannot be named cannot be probed");
        assert_eq!(crate::error_code::code(&unnamed), "sandbox_unavailable");
        assert!(
            warnings.is_empty(),
            "an unresolvable helper shadows nothing"
        );

        // A helper that *is* named and is not there: this reaches the real
        // probe, which is the composition under test. The path is one this test
        // owns and has not created, so the probe refuses on every host —
        // naming the packaged path here would instead assert that the machine
        // running the suite has no giwri package installed.
        let missing = scratch.path().join("giwri-sandbox-helper");
        let named = select_resolved_sandbox(
            Ok(InstalledHelper::new(
                &missing,
                giwri_sandbox::HelperOrigin::Packaged,
            )),
            scratch.path(),
            &mut warnings,
        )
        .expect_err("a helper that is not there cannot provide isolation");
        assert_eq!(crate::error_code::code(&named), "sandbox_unavailable");
        assert!(
            named.to_string().contains(&missing.display().to_string()),
            "the refusal names the helper that was probed: {named}"
        );
        assert!(
            warnings.is_empty(),
            "a resolution that named nothing to shadow warns about nothing"
        );
    }

    /// BSIE-S1: a helper the host will not confine never runs a payload on the
    /// default path, whatever its origin. A packaged one is a tamper indicator
    /// and refuses as `sandbox_helper_unauthenticated`; an override or
    /// development one is not tamper but is equally unconfinable, and refuses
    /// as `sandbox_helper_unconfined` located at the flag that is the
    /// operator's actual remedy.
    #[test]
    fn an_unconfinable_helper_is_refused_whatever_its_origin() {
        // A file this test can create is owned by the test user, not root, so
        // it fails authentication — the honest state of any helper on a dev
        // host, which is exactly what the policy must decide on.
        let dir = TempDir::new().unwrap();
        let helper = dir.path().join("giwri-sandbox-helper");
        std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
        let scratch = TempDir::new().unwrap();

        // Packaged and unauthenticated: refused as a tamper indicator, before
        // any probe, with the stable machine code.
        let packaged = InstalledHelper::new(helper.clone(), giwri_sandbox::HelperOrigin::Packaged);
        let mut warnings = Vec::new();
        let refused = select_resolved_sandbox(Ok(packaged), scratch.path(), &mut warnings)
            .expect_err("an unauthenticated packaged helper is refused");
        assert_eq!(
            crate::error_code::code(&refused),
            "sandbox_helper_unauthenticated"
        );
        assert!(refused.to_string().contains("will confine"));

        // Override and development: also refused, and refused before the probe,
        // because whether this host could otherwise establish namespaces is not
        // the question — the helper it would establish them through is one no
        // profile can attach to. The refusal is a different fact from the
        // packaged one and says so, and it is located at `--unsandboxed`
        // because that flag is the remedy: an explicitly chosen run whose
        // recorded sandbox kind is the truth about it.
        for origin in [
            giwri_sandbox::HelperOrigin::Override,
            giwri_sandbox::HelperOrigin::Development,
        ] {
            let installed = InstalledHelper::new(helper.clone(), origin);
            let mut warnings = Vec::new();
            let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
                .expect_err("an unconfinable helper never runs a payload by default");
            assert_eq!(
                crate::error_code::code(&refused),
                "sandbox_helper_unconfined",
                "{origin} is unconfinable but is not the tamper case"
            );
            let rendered = refused.to_string();
            assert!(
                rendered.contains("--unsandboxed"),
                "the refusal is located at the operator's remedy: {rendered}"
            );
            assert!(
                rendered.contains(origin.keyword()),
                "the refusal names the origin it decided on: {rendered}"
            );
            assert!(
                rendered.contains(&helper.display().to_string()),
                "the refusal names the helper it inspected: {rendered}"
            );
            assert!(
                rendered.contains("not root"),
                "the refusal carries the library's own diagnosis: {rendered}"
            );
            assert!(
                warnings.is_empty(),
                "an unconfinable helper is refused, not warned about and used: {warnings:?}"
            );
        }
    }

    /// The one case that does warn: the packaged helper was chosen while a
    /// development-layout helper also existed. The warning is appended
    /// before the probe ever runs, so it survives even when the probe itself
    /// goes on to refuse.
    #[test]
    fn a_shadowed_development_helper_appends_a_warning_before_probing() {
        let scratch = TempDir::new().unwrap();
        let installed = InstalledHelper::new(
            giwri_sandbox::PACKAGED_HELPER_PATH,
            giwri_sandbox::HelperOrigin::Packaged,
        )
        .with_shadowed(Some(giwri_sandbox::ShadowedHelper::new(
            giwri_sandbox::PACKAGED_HELPER_PATH,
            "/build/target/debug/giwri-sandbox-helper",
        )));
        let mut warnings = Vec::new();
        let _ = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "sandbox_helper_shadowed");
        assert!(
            warnings[0]
                .message
                .contains(giwri_sandbox::PACKAGED_HELPER_PATH)
        );
        assert!(
            warnings[0]
                .message
                .contains("/build/target/debug/giwri-sandbox-helper")
        );
    }

    /// The flag is the only thing that selects an unsandboxed run, and the
    /// default composes the resolution with the probe rather than assuming a
    /// path.
    #[test]
    fn only_the_flag_selects_an_unsandboxed_run() {
        let scratch = TempDir::new().unwrap();
        let mut warnings = Vec::new();
        assert_eq!(
            select_sandbox(true, scratch.path(), &mut warnings)
                .unwrap()
                .kind(),
            SandboxKind::Unsandboxed
        );
        assert!(warnings.is_empty(), "an unsandboxed run selects no helper");

        // Without the flag, this composes the helper resolution with a real
        // probe, and what that answers is a property of the host: a machine
        // with the package installed and its profile loaded resolves and probes
        // a working helper, and one without resolves nothing runnable. The law
        // holds either way, and it is the law that is asserted — no path
        // through this function but the flag yields an unsandboxed run.
        //
        // Asserted without branching on which answer this host gives: a
        // refusal has no kind at all, and a selection's kind is the real one.
        let selected = select_sandbox(false, scratch.path(), &mut warnings);
        assert_ne!(
            selected.as_ref().ok().map(AnySandbox::kind),
            Some(SandboxKind::Unsandboxed),
            "no path through this function but the flag yields an unsandboxed run"
        );
    }

    #[test]
    fn any_sandbox_delegates_kind_and_launch_to_the_selected_implementation() {
        let real = AnySandbox::Real(LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"));
        assert_eq!(real.kind(), SandboxKind::LinuxNamespaces);
        let scratch = TempDir::new().unwrap();
        assert!(
            real.launch(
                &SandboxSpec::new(
                    scratch.path().to_path_buf(),
                    vec!["true".to_owned()],
                    std::time::Duration::from_secs(1),
                )
                // Stated so the refusal under test is the missing helper
                // rather than the specification: an unbounded scratch surface
                // is refused before the helper is looked for.
                .scratch_bounded_by(giwri_sandbox::ScratchBound::new(1024 * 1024, 64)),
            )
            .is_err(),
            "no helper is installed at this path"
        );

        let none = AnySandbox::None(Unsandboxed::new());
        assert_eq!(none.kind(), SandboxKind::Unsandboxed);
    }

    #[test]
    fn every_disposition_keyword_is_stable() {
        assert_eq!(disposition_keyword(Disposition::Resolved), "resolved");
        assert_eq!(
            disposition_keyword(Disposition::ExecutionFailed),
            "execution_failed"
        );
        assert_eq!(
            disposition_keyword(Disposition::ContractFailed),
            "contract_failed"
        );
        assert_eq!(
            disposition_keyword(Disposition::InputConflicted),
            "input_conflicted"
        );
        assert_eq!(disposition_keyword(Disposition::Abandoned), "abandoned");
        assert_eq!(disposition_keyword(Disposition::Skipped), "skipped");
        assert_eq!(
            disposition_keyword(Disposition::PublishAmbiguous),
            "publish_ambiguous",
            "uncertain partial publication is its own terminal outcome, never a Waking's ambiguity"
        );
        assert_eq!(
            Disposition::ALL.map(disposition_keyword).len(),
            Disposition::ALL.len(),
            "every declared disposition has a keyword rather than a panicking arm"
        );
    }

    #[test]
    fn traversal_errors_the_engine_itself_cannot_reach_still_map_to_stable_codes() {
        let undeclared = traversal_error_to_giwri(TraversalError::UndeclaredEntry(
            giwri_grammar::Name::new("missing").unwrap(),
        ));
        assert_eq!(crate::error_code::code(&undeclared), "undeclared_entry");

        let unselected = traversal_error_to_giwri(TraversalError::NoEntrySelected(
            [giwri_grammar::Name::new("one").unwrap()].into(),
        ));
        assert_eq!(crate::error_code::code(&unselected), "no_entry_selected");

        let undecidable = traversal_error_to_giwri(TraversalError::UndecidableProducer(
            giwri_grammar::Name::new("gather").unwrap(),
        ));
        assert_eq!(
            crate::error_code::code(&undecidable),
            "undecidable_producer"
        );

        let unorderable = traversal_error_to_giwri(TraversalError::Unorderable(
            [giwri_grammar::Name::new("a").unwrap()].into(),
        ));
        assert_eq!(crate::error_code::code(&unorderable), "graph_unorderable");

        let resume_name = giwri_grammar::Name::new("report").unwrap();
        for (error, expected) in [
            (
                TraversalError::ResumeOriginMismatch(resume_name.clone()),
                "origin",
            ),
            (
                TraversalError::ResumeDispositionMismatch(resume_name.clone()),
                "fate",
            ),
            (
                TraversalError::UnknownPriorActivation(resume_name),
                "unknown or unvisited",
            ),
        ] {
            let mapped = traversal_error_to_giwri(error);
            assert_eq!(crate::error_code::code(&mapped), "graph_instance_admission");
            assert_eq!(mapped.location(), "resume");
            assert!(mapped.to_string().contains(expected));
        }
    }

    #[test]
    fn resume_preflight_refuses_reachable_evidence_and_collection_inputs() {
        let evidence = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"evidence\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"false\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            "input = [{ evidence-from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
        );
        let evidence_graph = crate::document_loading::load_text(evidence.to_owned())
            .expect("the evidence Ritual parses")
            .graph;
        let evidence_error = preflight_resume(
            &evidence_graph,
            &std::collections::BTreeSet::from([Name::new("build").unwrap()]),
            &BTreeMap::new(),
            &BTreeMap::new(),
            true,
        )
        .expect_err("resume cannot faithfully restore evidence-from inputs");
        assert!(evidence_error.contains("unsupported evidence-from inputs"));
        assert!(evidence_error.contains("diagnose"));

        let collection = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"collection\"\nentries = [\"list\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"true\"]\n",
            "slots.items = { path = \"/manifest.json\", kind = \"collection\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"true\"]\n",
            "input = [{ from = \"list.items\", target = \"/in/\", access = \"read\" }]\n",
        );
        let collection_graph = crate::document_loading::load_text(collection.to_owned())
            .expect("the collection Ritual parses")
            .graph;
        let collection_error = preflight_resume(
            &collection_graph,
            &std::collections::BTreeSet::from([Name::new("list").unwrap()]),
            &BTreeMap::new(),
            &BTreeMap::new(),
            true,
        )
        .expect_err("resume cannot faithfully restore collection inputs");
        assert!(collection_error.contains("unsupported collection input"));
        assert!(collection_error.contains("consume"));

        preflight_resume(
            &collection_graph,
            &std::collections::BTreeSet::from([Name::new("list").unwrap()]),
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        )
        .expect("a no-work projection does not inspect unreachable input shapes");
    }

    #[derive(Default)]
    struct ScheduledOrigins {
        failure: Option<Name>,
        contexts: BTreeMap<Name, giwri_engine::ActivationContext>,
    }

    impl giwri_engine::ActivationDecider for ScheduledOrigins {
        type Error = std::convert::Infallible;

        fn visit(&mut self, context: &giwri_engine::ActivationContext) -> Result<(), Self::Error> {
            self.contexts
                .insert(context.summon().clone(), context.clone());
            Ok(())
        }

        fn decide(&mut self, summon: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
            Ok(if self.failure.as_ref() == Some(summon) {
                Disposition::ExecutionFailed
            } else {
                Disposition::Resolved
            })
        }

        fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn resume_preflight_refuses_a_retry_that_could_rewrite_an_admitted_route() {
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"retry-route\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "policy.execution_failed = [\"diagnose\"]\n",
            "policy.resolved = [\"finish\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            "after = [\"build\"]\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            "after = [\"build\"]\n",
        );
        let graph = crate::document_loading::load_text(text.to_owned())
            .expect("the retry-routing Ritual parses")
            .graph;

        let mut origins = ScheduledOrigins {
            failure: Some(Name::new("build").unwrap()),
            ..ScheduledOrigins::default()
        };
        let prior_traversal =
            giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
                .expect("the initial failure routes diagnosis and skips finish");
        let prior: BTreeMap<_, _> = prior_traversal
            .visits()
            .iter()
            .map(|visit| {
                let disposition = match visit.summon().as_str() {
                    "build" | "diagnose" => None,
                    "finish" => Some(Disposition::Skipped),
                    other => panic!("unexpected fixture Summon {other}"),
                };
                (
                    visit.summon().clone(),
                    giwri_engine::ResumedActivation::new(
                        visit.activation(),
                        origins.contexts[visit.summon()].origin().clone(),
                        disposition,
                    ),
                )
            })
            .collect();
        let last_reported =
            BTreeMap::from([(Name::new("build").unwrap(), Disposition::ExecutionFailed)]);

        let error = preflight_resume(
            &graph,
            &std::collections::BTreeSet::new(),
            &prior,
            &last_reported,
            true,
        )
        .expect_err("the retry could invalidate an already-admitted successor origin");
        assert!(error.contains("unresolved Activation 'build'"), "{error}");
        assert!(
            error.contains("already-admitted successor 'diagnose'"),
            "{error}"
        );
        assert!(
            error.contains("no child continuation was admitted"),
            "{error}"
        );
    }

    #[test]
    fn resume_preflight_ignores_skip_only_policy_routes_for_eligible_retries() {
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"skip-policy\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "policy.execution_failed = []\n",
            "policy.resolved = []\n",
            "policy.contract_failed = []\n",
            "policy.skipped = [\"finish\"]\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            "after = [\"build\"]\n",
        );
        let graph = crate::document_loading::load_text(text.to_owned())
            .expect("the skip-policy Ritual parses")
            .graph;
        let mut origins = ScheduledOrigins {
            failure: Some(Name::new("build").unwrap()),
            ..ScheduledOrigins::default()
        };
        let traversal =
            giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
                .expect("the failure does not route finish");
        let prior: BTreeMap<_, _> = traversal
            .visits()
            .iter()
            .map(|visit| {
                let disposition = match visit.summon().as_str() {
                    "build" => None,
                    "finish" => Some(Disposition::Skipped),
                    other => panic!("unexpected fixture Summon {other}"),
                };
                (
                    visit.summon().clone(),
                    giwri_engine::ResumedActivation::new(
                        visit.activation(),
                        origins.contexts[visit.summon()].origin().clone(),
                        disposition,
                    ),
                )
            })
            .collect();
        let last_reported =
            BTreeMap::from([(Name::new("build").unwrap(), Disposition::ExecutionFailed)]);

        assert!(
            preflight_resume(
                &graph,
                &std::collections::BTreeSet::new(),
                &prior,
                &last_reported,
                true,
            )
            .expect("Skipped is not a possible result from an eligible retry"),
            "the unresolved build is eligible execution work"
        );
    }

    #[test]
    fn no_work_does_not_refuse_an_ineligible_activation_for_a_possible_future_route() {
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"skip-route\"\nentries = [\"gate\"]\n\n",
            "[ritual.summon.gate]\ncommand = [\"true\"]\n",
            "policy.execution_failed = []\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "after = [\"gate\"]\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            "after = [\"build\"]\n",
        );
        let graph = crate::document_loading::load_text(text.to_owned())
            .expect("the skip-only Ritual parses")
            .graph;
        let mut origins = ScheduledOrigins {
            failure: Some(Name::new("gate").unwrap()),
            ..ScheduledOrigins::default()
        };
        let traversal =
            giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
                .expect("the gate failure leaves build and finish ineligible");
        let prior: BTreeMap<_, _> = traversal
            .visits()
            .iter()
            .map(|visit| {
                let disposition = match visit.summon().as_str() {
                    "gate" => Some(Disposition::ExecutionFailed),
                    "build" | "finish" => None,
                    other => panic!("unexpected fixture Summon {other}"),
                };
                (
                    visit.summon().clone(),
                    giwri_engine::ResumedActivation::new(
                        visit.activation(),
                        origins.contexts[visit.summon()].origin().clone(),
                        disposition,
                    ),
                )
            })
            .collect();

        assert!(
            !preflight_resume(
                &graph,
                &std::collections::BTreeSet::new(),
                &prior,
                &BTreeMap::new(),
                true,
            )
            .expect("ineligible skip-only visits are not a retry or execution work"),
            "the composed branch has no work"
        );
    }

    #[test]
    fn graph_instance_admission_construction_errors_keep_the_source_location() {
        let error = graph_instance_admission_result::<(), _>(
            Path::new("ritual.toml"),
            Err("fixture construction failure"),
        )
        .unwrap_err();

        assert_eq!(error.location(), "ritual.toml");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(error.to_string().contains("fixture construction failure"));
    }

    #[test]
    fn input_resolution_and_conflict_infrastructure_failures_map_to_stable_codes() {
        let name = giwri_grammar::Name::new("build").unwrap();

        let resolution_error = map_input_resolution_error(
            &name,
            &giwri_engine::InputResolutionError::Storage(giwri_store::StoreError::new(
                "somewhere",
                giwri_store::StoreErrorKind::MissingContent,
            )),
        );
        assert_eq!(
            crate::error_code::code(&GiwriError::from(resolution_error)),
            "input_resolution_failed"
        );

        let conflict_error = map_input_conflict_error(
            &name,
            &giwri_engine::ConflictGroupOutcome::Resolution(
                giwri_engine::InputResolutionError::Storage(giwri_store::StoreError::new(
                    "somewhere",
                    giwri_store::StoreErrorKind::MissingContent,
                )),
            ),
        );
        assert_eq!(
            crate::error_code::code(&GiwriError::from(conflict_error)),
            "input_conflicted"
        );
    }

    /// Proves `resolve_inputs` itself — not just this module's mapping of
    /// its error — genuinely fails when composing two declared inputs needs
    /// to read a tree that was never preserved: two inputs overlap in a
    /// `Contains` relation, and the broader one's tree digest is real in
    /// shape but never written to this content store, so descending into it
    /// to check the narrower one hits an honest `MissingContent` failure.
    #[test]
    fn resolve_inputs_itself_fails_when_a_broader_overlapping_tree_is_unavailable() {
        let content = ContentStore::new(giwri_store::MemoryObjectStore::new());
        let never_preserved = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::Tree,
            b"never preserved",
        );

        let broad_value = ImmutableValue::tree(never_preserved).unwrap();
        let narrow_value = ImmutableValue::tree(never_preserved).unwrap();
        let provenance =
            giwri_domain::RecordId::generate(giwri_domain::RecordKind::ActivationResolution);

        let broad = RoutedInput::new(
            giwri_ritual::EdgeBinding {
                slot: giwri_grammar::Name::new("out").unwrap(),
                source: giwri_ritual::ValueSource::Resolution,
                target: giwri_grammar::ViewPath::new("/a/").unwrap(),
                access: giwri_grammar::AccessMode::Read,
            },
            PredecessorValue::new(
                giwri_ritual::ValueSource::Resolution,
                provenance,
                giwri_grammar::Name::new("out").unwrap(),
                broad_value,
            )
            .unwrap(),
        )
        .unwrap();
        let narrow = RoutedInput::new(
            giwri_ritual::EdgeBinding {
                slot: giwri_grammar::Name::new("out").unwrap(),
                source: giwri_ritual::ValueSource::Resolution,
                target: giwri_grammar::ViewPath::new("/a/b").unwrap(),
                access: giwri_grammar::AccessMode::Read,
            },
            PredecessorValue::new(
                giwri_ritual::ValueSource::Resolution,
                provenance,
                giwri_grammar::Name::new("out").unwrap(),
                narrow_value,
            )
            .unwrap(),
        )
        .unwrap();

        let error = resolve_inputs(&content, ActivationId::generate(), &[broad, narrow], None)
            .expect_err("the broader tree was never preserved in this content store");
        let mapped =
            map_input_resolution_error(&giwri_grammar::Name::new("consume").unwrap(), &error);
        assert_eq!(
            crate::error_code::code(&GiwriError::from(mapped)),
            "input_resolution_failed"
        );
    }

    /// Proves the ordering the NDJSON contract requires by interleaving a
    /// real [`RecordingDurability`] with the exact substrate `awaken` writes
    /// through: every fragment of every event line is written only after the
    /// durability observer has already reached at least one boundary, and
    /// the count of reached boundaries never goes backwards across the
    /// stream. A version of this module that emitted an event before
    /// `Executor::execute` finished recording the Waking and its terminal
    /// group would write its first fragment at snapshot `0`, which this test
    /// would catch.
    /// The `--events` contract: a consumer must be able to distinguish a
    /// complete stream from one truncated by output failure, so a stream
    /// write that fails must fail the command rather than let traversal
    /// continue to a successful exit over a partial stream.
    #[test]
    fn a_failed_event_stream_write_fails_the_command() {
        struct RefusingStream;
        impl std::io::Write for RefusingStream {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "the consumer went away",
                ))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        /// Succeeds for a budget of complete lines, then refuses: the shape a
        /// consumer disappearing mid-stream leaves behind.
        // Fails only on the write that carries the `activation_skipped` event,
        // so the `skip` path's propagation is exercised deterministically —
        // independent of the order in which the terminal and skip events reach
        // the stream, which is not a stable property to count writes against.
        struct FailOnSkip;
        impl std::io::Write for FailOnSkip {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if buf
                    .windows(b"activation_skipped".len())
                    .any(|w| w == b"activation_skipped")
                {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "the consumer went away before the skip event",
                    ));
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        // The machine code is unique to `ExecErrorKind::EventStream`, so it
        // pins the variant; the rendered text pins the operator-facing
        // explanation.
        let expect_event_stream_refusal = |refused: &GiwriError| {
            assert_eq!(crate::error_code::code(refused), "event_stream_unwritable");
            let rendered = refused.to_string();
            assert!(
                rendered.contains("not the complete event stream"),
                "expected the event-stream refusal rendering, got: {rendered}"
            );
        };

        // A stream that fails on the very first event: the `decide` path.
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let mut sink = RefusingStream;
        assert!(std::io::Write::flush(&mut sink).is_ok());

        let refused = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut sink),
            &mut Vec::new(),
        )
        .expect_err("a truncated event stream must not become a successful exit");
        expect_event_stream_refusal(&refused);

        // A stream that dies after the first event: the failing Summon's
        // terminal event is written, and the skip event for its dependent is
        // where the stream refuses — the `skip` path.
        let project = self::project();
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"false\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n\n",
            "[ritual.summon.report]\ncommand = [\"true\"]\n",
            "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
        );
        let path = write_ritual(project.path(), text);
        let mut sink = FailOnSkip;
        assert!(std::io::Write::flush(&mut sink).is_ok());

        let refused = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut sink),
            &mut Vec::new(),
        )
        .expect_err("a skip event lost to the stream must not become a successful exit");
        expect_event_stream_refusal(&refused);
    }

    #[test]
    fn events_are_emitted_only_after_their_records_finalize() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let recorder = Arc::new(RecordingDurability::watching());
        let observation = DurabilityObservation::by(recorder.clone());
        let mut buffer = Vec::new();
        let mut sink = Ordered {
            buffer: &mut buffer,
            recorder: recorder.clone(),
            snapshots: Vec::new(),
        };

        let (payload, sound) = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            Some(&mut sink),
            observation,
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .unwrap();
        assert!(sound);
        std::io::Write::flush(&mut sink).unwrap();

        let snapshots = sink.snapshots.clone();
        drop(sink);
        assert!(!snapshots.is_empty(), "no event fragments were written");
        assert!(
            snapshots.iter().all(|&reached| reached > 0),
            "an event fragment was written before any durability boundary was reached: \
             {snapshots:?}"
        );
        assert!(
            snapshots.windows(2).all(|pair| pair[0] <= pair[1]),
            "durability boundaries reached went backwards across the event stream: {snapshots:?}"
        );
        assert!(
            (recorder.points().len()) >= snapshots.last().copied().unwrap_or(0),
            "the observer reached fewer boundaries after the run than an event line witnessed"
        );

        let rendered = String::from_utf8(buffer).unwrap();
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), payload.visits.len());
        for (line, visit) in lines.iter().zip(&payload.visits) {
            let value: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["protocol_version"], 1);
            assert_eq!(value["kind"], "waking_terminal");
            assert_eq!(value["detail"]["summon"], visit.summon);
            assert_eq!(value["detail"]["disposition"], visit.disposition);
        }
    }
}

/// The engine-side boundary crossings: an explicit Capture Summon that observes
/// mutable project state at a causal point, and a safe Publish Summon that
/// applies an immutable value to a mutable project destination. Both execute
/// here, in this process, with no Waking anywhere.
#[cfg(test)]
mod boundary_tests {
    use super::tests::*;
    use super::*;
    use crate::content_substrate::open_content_substrate;

    /// As the sibling module's helper: the fixture root, opened and held.
    fn held(root: &Path) -> ProjectAnchor {
        ProjectAnchor::open(root).expect("a fixture project root opens")
    }
    use giwri_domain::{InvocationCause, RecordKind};
    use giwri_engine::{CaptureRecord, PublishAttempt, recorded_family};
    use giwri_store::{
        DurabilityObservation, DurabilityPoint, DurableRecordRegistry, RecordRegistry,
        RecordingDurability, RegistryFailPoint,
    };
    use std::fs;
    use std::sync::Arc;
    use tempfile::TempDir;

    /// A Capture Summon that observes a subtree and hands it to a command.
    const CAPTURES: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"tree\" }\n",
        "policy.resolved = [\"report\"]\n\n",
        "[ritual.summon.report]\n",
        "command = [\"sh\", \"-c\", \"cat in/note.txt > out/report.txt\"]\n",
        "input = [{ from = \"observe.snapshot\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    );

    /// The same shape with a `file` slot, which an engine-side Capture of a
    /// subtree cannot truthfully produce.
    const CAPTURES_A_FILE: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"file\" }\n",
    );

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the crash-injection history and downstream value assertions prove Capture restoration is branch-faithful"
    )]
    fn resume_restores_the_recorded_capture_after_the_live_source_changes() {
        let mut interrupted = None;
        for nth in 1..40 {
            let project = project();
            incoming(&project, b"captured before resume\n");
            let path = write_ritual(project.path(), CAPTURES);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
            if captures.len() != 2 {
                continue;
            }
            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(observe) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "observe")
            else {
                continue;
            };
            let Some(report) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "report")
            else {
                continue;
            };
            let report_inputs: Vec<_> = recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .filter(|inputs| inputs.activation() == report.activation_id())
            .collect();
            let report_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == report.activation_id())
            .collect();
            if let ([inputs], []) = (report_inputs.as_slice(), report_wakings.as_slice()) {
                let boundary_capture = captures
                    .iter()
                    .find(|capture| {
                        matches!(
                            capture.authority().invocation(),
                            InvocationCause::Boundary { activation, .. }
                                if *activation == observe.activation_id()
                        )
                    })
                    .expect("the Capture Summon owns one boundary observation");
                assert_eq!(
                    inputs.inputs()[0].value().content(),
                    boundary_capture.tree(),
                    "the consumer's input is the immutable boundary observation"
                );
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    giwri_engine::ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted run admitted its root continuation");
                interrupted = Some((
                    project,
                    giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    report.activation_id(),
                    inputs.id(),
                    boundary_capture.tree(),
                ));
                break;
            }
        }
        let (project, root, report_activation, input_set, captured_tree) = interrupted
            .expect("a failpoint lands after Capture and consumer input admission, before Waking");

        incoming(&project, b"changed after interruption\n");
        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume uses the previously admitted Capture tree");
        assert!(sound, "{resumed:?}");

        let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
        assert_eq!(
            captures.len(),
            2,
            "resume does not Capture live inputs again"
        );
        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report_activation)
        .collect();
        assert_eq!(report_inputs.len(), 1, "the immutable input set is reused");
        assert_eq!(report_inputs[0].id(), input_set);
        assert_eq!(
            report_inputs[0].inputs()[0].value().content(),
            captured_tree
        );
        let report_waking = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .find(|waking| waking.activation() == report_activation)
        .expect("the downstream consumer is eventually authorized");
        assert_eq!(report_waking.resolved_input_set(), input_set);

        let (content, _) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the resumed project substrate opens");
        let tree = content
            .load_tree(&captured_tree)
            .expect("the original boundary tree remains available");
        let note = tree
            .entries()
            .iter()
            .find(|entry| entry.name() == "note.txt")
            .expect("the captured tree contains the original note");
        assert_eq!(
            content
                .load(note.child())
                .expect("the captured note remains available"),
            b"captured before resume\n"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one multi-entry traversal fixture checks pinned selection, AND-join origin, and skip behavior together"
    )]
    fn resume_keeps_the_pinned_multi_entry_selection_and_skips_unactivated_join() {
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"multi\"\nentries = [\"alpha\", \"beta\", \"unused\"]\n\n",
            "[ritual.summon.alpha]\n",
            "command = [\"sh\", \"-c\", \"echo alpha > dist/value.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.value = { path = \"/dist/value.txt\", kind = \"file\" }\n\n",
            "[ritual.summon.beta]\n",
            "command = [\"sh\", \"-c\", \"echo beta > dist/value.txt && false\"]\n",
            "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
            "slots.value = { path = \"/dist/value.txt\", kind = \"file\" }\n\n",
            "[ritual.summon.unused]\ncommand = [\"true\"]\n\n",
            "[ritual.summon.report]\ncommand = [\"true\"]\n",
            "input = [\n",
            "  { from = \"alpha.value\", target = \"/alpha\", access = \"read\" },\n",
            "  { from = \"beta.value\", target = \"/beta\", access = \"read\" },\n",
            "]\n",
        );
        let mut interrupted = None;
        for nth in 1..48 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &["alpha".to_owned(), "beta".to_owned()],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(beta) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "beta")
            else {
                continue;
            };
            let wakings = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            );
            let Some(beta_waking) = wakings
                .iter()
                .find(|waking| waking.activation() == beta.activation_id())
            else {
                continue;
            };
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            let alpha_settled = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "alpha")
                .is_some_and(|alpha| {
                    results
                        .iter()
                        .any(|result| result.activation() == alpha.activation_id())
                });
            if alpha_settled
                && results
                    .iter()
                    .all(|result| result.waking() != beta_waking.waking())
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    giwri_engine::ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted run admitted its root continuation");
                interrupted = Some((
                    project,
                    giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    beta.activation_id(),
                    beta_waking.resolved_input_set(),
                ));
                break;
            }
        }
        let (project, root, beta_activation, beta_inputs) = interrupted
            .expect("a failpoint lands after beta's Waking and before its terminal result");

        let mut events = Vec::new();
        let (resumed, sound) = run_resume_anchored(
            &held(project.path()),
            root,
            &[],
            Some(&mut events),
            &mut Vec::new(),
        )
        .expect("the pinned alpha/beta branch continues");
        assert!(!sound, "beta's retry still fails: {resumed:?}");
        assert_eq!(resumed.entries, ["alpha", "beta"]);
        for name in ["report", "unused"] {
            let visit = resumed
                .visits
                .iter()
                .find(|visit| visit.summon == name)
                .expect("the graph reports every visited or skipped Summon");
            assert_eq!(visit.disposition, "skipped", "{name}: {visit:?}");
            assert!(!visit.attempted, "{name} has no Activation work");
        }

        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let alpha_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.summon().as_str() == "alpha")
            .collect();
        let beta_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.summon().as_str() == "beta")
            .collect();
        assert_eq!(
            alpha_wakings.len(),
            1,
            "settled alpha is replayed, not rerun"
        );
        assert_eq!(beta_wakings.len(), 2, "beta retries under the child");
        assert!(beta_wakings.iter().all(|waking| {
            waking.activation() == beta_activation && waking.resolved_input_set() == beta_inputs
        }));
        assert!(
            wakings
                .iter()
                .all(|waking| !matches!(waking.summon().as_str(), "report" | "unused")),
            "neither skipped work nor the unselected entry is executed"
        );

        let lines: Vec<serde_json::Value> = String::from_utf8(events)
            .expect("event output is UTF-8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("each event is valid JSON"))
            .collect();
        for name in ["report", "unused"] {
            assert!(lines.iter().any(|event| {
                event["kind"] == "activation_skipped" && event["detail"]["summon"] == name
            }));
            assert!(!lines.iter().any(|event| {
                event["kind"] == "waking_terminal" && event["detail"]["summon"] == name
            }));
        }
        assert!(
            !lines.iter().any(|event| {
                event["kind"] == "waking_terminal" && event["detail"]["summon"] == "alpha"
            }),
            "replaying alpha's immutable terminal does not invent a new Waking event"
        );
    }

    #[test]
    fn resume_refuses_a_publish_with_an_unrecorded_outcome_before_admitting_a_child() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let mut interrupted = None;
        for nth in 1..40 {
            let project = project();
            let path = write_ritual(project.path(), &publishes("released/"));
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                workspace.path(),
                &mut Vec::new(),
            );
            let Err(error) = result else {
                continue;
            };
            if crate::error_code::code(&error) != "boundary_terminal_unrecorded" {
                continue;
            }

            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                giwri_engine::ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
            ));
            break;
        }
        let (project, root) = interrupted
            .expect("a failpoint lands after Publish mutation but before its terminal record");
        assert!(
            project.path().join("released/out.txt").exists(),
            "the original Publish reached its destination"
        );

        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("an unresolved Publish is never replayed automatically");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(error.to_string().contains("unresolved Publish Activation"));
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                giwri_engine::ExecutionContinuationRecord::decode,
            )
            .len(),
            1,
            "refusal happens before a child continuation is admitted"
        );
        assert!(
            project.path().join("released/out.txt").exists(),
            "resume does not repeat or roll back the external mutation"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the interrupted-success fixture proves an external Publish is retained in its root lineage and never repeated when its successor resumes"
    )]
    fn resume_does_not_replay_a_successful_publish_before_its_successor() {
        let workspace = TempDir::new().expect("a temporary invocation workspace");
        let mut interrupted = None;

        // Select the durable crash window by its admitted facts: a successful
        // PublishAttempt and its terminal exist, but the resolved successor
        // has not yet received an Activation. The transaction ordinal depends
        // on earlier root/build admissions and is intentionally not guessed.
        for nth in 1..40 {
            let project = project();
            assert!(!project.path().join("released").exists());
            let path = write_ritual(project.path(), &publishes("released/"));
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let attempt = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                workspace.path(),
                &mut Vec::new(),
            );
            if attempt.is_ok() {
                continue;
            }

            let instances = recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            );
            let continuations = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            );
            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            if instances.len() != 1
                || continuations.len() != 1
                || continuations[0].parent().is_some()
                || activations
                    .iter()
                    .any(|activation| activation.summon().as_str() == "announce")
            {
                continue;
            }
            let root = &continuations[0];
            let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
                .expect("the interrupted instance has a typed root continuation");
            let root_record = root.id();
            let instance_id = instances[0].id();
            let Some(build) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "build")
            else {
                continue;
            };
            let Some(release) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "release")
            else {
                continue;
            };
            if root.graph_instance() != instance_id
                || build.continuation() != root_record
                || release.continuation() != root_record
            {
                continue;
            }

            let build_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == build.activation_id())
            .map(|waking| waking.waking())
            .collect();
            let build_results: Vec<_> = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            )
            .into_iter()
            .filter(|result| result.activation() == build.activation_id())
            .collect();
            if build_wakings.len() != 1
                || build_results.len() != 1
                || build_results[0].waking() != build_wakings[0]
                || build_results[0].disposition() != Disposition::Resolved
            {
                continue;
            }

            let attempts: Vec<_> = recorded(
                project.path(),
                RecordKind::PublishAttempt,
                PublishAttempt::decode,
            )
            .into_iter()
            .filter(|attempt| {
                matches!(
                    attempt.authority().invocation(),
                    InvocationCause::Boundary { activation, .. }
                        if *activation == release.activation_id()
                )
            })
            .collect();
            if attempts.len() != 1 || attempts[0].outcome().keyword() != "created" {
                continue;
            }
            let authority_matches = matches!(
                attempts[0].authority().invocation(),
                InvocationCause::Boundary {
                    continuation,
                    activation,
                } if *continuation == root_id && *activation == release.activation_id()
            );
            if !authority_matches {
                continue;
            }

            let release_terminals: Vec<_> = recorded(
                project.path(),
                RecordKind::TerminalDisposition,
                TerminalDisposition::decode,
            )
            .into_iter()
            .filter(|terminal| terminal.activation() == release.activation_id())
            .collect();
            if release_terminals.len() != 1
                || release_terminals[0].disposition() != Disposition::Resolved
                || release_terminals[0].continuation() != Some(root_id)
            {
                continue;
            }

            let release_wakings = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            );
            if release_wakings
                .iter()
                .any(|waking| waking.activation() == release.activation_id())
            {
                continue;
            }
            let destination = project.path().join("released/out.txt");
            if fs::read(&destination).ok().as_deref() != Some(b"hi\n") {
                continue;
            }

            let diagnose_activation = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "diagnose")
                .map(ActivationRecord::activation_id);
            if diagnose_activation.is_some_and(|diagnose| {
                recorded(
                    project.path(),
                    RecordKind::Waking,
                    giwri_engine::Waking::decode,
                )
                .iter()
                .any(|waking| waking.activation() == diagnose)
            }) {
                continue;
            }

            interrupted = Some((
                project,
                root_id,
                root_record,
                instance_id,
                build.activation_id(),
                release.activation_id(),
                build_wakings,
                attempts[0].id(),
                release_terminals[0].id(),
            ));
            break;
        }

        let (
            project,
            root_id,
            root_record,
            instance_id,
            build_activation,
            release_activation,
            build_wakings_before,
            publish_attempt_id,
            release_terminal_id,
        ) = interrupted.expect(
            "a registry interruption leaves a successful Publish pair before announce admission",
        );
        let destination = project.path().join("released/out.txt");
        let bytes_before = fs::read(&destination).expect("the successful Publish is visible");
        assert_eq!(bytes_before, b"hi\n");

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root_id, &[], None, &mut Vec::new())
                .expect("resume follows the recorded Publish outcome without crossing again");
        assert!(sound, "the pending announce resolves: {resumed:?}");
        assert_eq!(disposition_of(&resumed, "build"), "resolved");
        assert_eq!(disposition_of(&resumed, "release"), "resolved");
        assert_eq!(disposition_of(&resumed, "announce"), "resolved");
        assert_eq!(disposition_of(&resumed, "diagnose"), "skipped");
        assert_eq!(
            resumed.resume.as_ref().map(|report| report.no_work),
            Some(false)
        );
        assert!(
            resumed
                .resume
                .as_ref()
                .and_then(|report| report.child.as_ref())
                .is_some()
        );

        assert_eq!(
            fs::read(&destination).expect("published bytes remain"),
            bytes_before
        );
        let attempts_after = recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        );
        assert_eq!(
            attempts_after.len(),
            1,
            "the external Publish is not repeated"
        );
        assert_eq!(attempts_after[0].id(), publish_attempt_id);
        let release_terminals_after: Vec<_> = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
        )
        .into_iter()
        .filter(|terminal| terminal.activation() == release_activation)
        .collect();
        assert_eq!(release_terminals_after.len(), 1);
        assert_eq!(release_terminals_after[0].id(), release_terminal_id);

        let activations_after = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let builds_after: Vec<_> = activations_after
            .iter()
            .filter(|activation| activation.summon().as_str() == "build")
            .collect();
        assert_eq!(builds_after.len(), 1, "build is not re-admitted");
        assert_eq!(builds_after[0].activation_id(), build_activation);
        let announces: Vec<_> = activations_after
            .iter()
            .filter(|activation| activation.summon().as_str() == "announce")
            .collect();
        assert_eq!(announces.len(), 1);
        let diagnoses: std::collections::BTreeSet<_> = activations_after
            .iter()
            .filter(|activation| activation.summon().as_str() == "diagnose")
            .map(ActivationRecord::activation_id)
            .collect();
        let wakings_after = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let build_wakings_after: Vec<_> = wakings_after
            .iter()
            .filter(|waking| {
                builds_after
                    .iter()
                    .any(|activation| activation.activation_id() == waking.activation())
            })
            .map(giwri_engine::Waking::waking)
            .collect();
        assert_eq!(build_wakings_after, build_wakings_before);
        assert!(wakings_after.iter().all(|waking| {
            !diagnoses.contains(&waking.activation()) && waking.activation() != release_activation
        }));
        let continuations_after = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let child = continuations_after
            .iter()
            .find(|continuation| continuation.parent() == Some(root_record))
            .expect("the resumed child descends from the selected root");
        assert_eq!(child.graph_instance(), instance_id);
        assert_eq!(announces[0].continuation(), child.id());
        let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid())
            .expect("the child has a typed continuation identity");
        let announce_wakings: Vec<_> = wakings_after
            .iter()
            .filter(|waking| waking.activation() == announces[0].activation_id())
            .collect();
        assert_eq!(announce_wakings.len(), 1);
        assert_eq!(announce_wakings[0].continuation(), child_id);

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the resumed branch substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            child_id,
            &giwri_store::Promised::nothing(),
        )
        .expect("the resumed child branch reconstructs");
        let root_segment = branch
            .segments()
            .iter()
            .find(|segment| segment.continuation() == root_id)
            .expect("the original root remains an ancestor segment");
        assert!(root_segment.record_ids().contains(&publish_attempt_id));
        assert!(root_segment.record_ids().contains(&release_terminal_id));
        let child_segment = branch
            .segments()
            .iter()
            .find(|segment| segment.continuation() == child_id)
            .expect("the admitted child is a reconstructed branch segment");
        assert!(
            child_segment
                .record_ids()
                .contains(&announce_wakings[0].id())
        );
    }

    /// A build whose artifacts are published to a project destination, with a
    /// successor routed from each disposition the crossing can reach.
    fn publishes(destination: &str) -> String {
        format!(
            concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"ci\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\n",
                "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
                "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
                "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n",
                "policy.resolved = [\"release\"]\n\n",
                "[ritual.summon.release]\n",
                "publish = {{ from = \"build.artifacts\", destination = \"{destination}\" }}\n",
                "policy.resolved = [\"announce\"]\n",
                "policy.execution_failed = [\"diagnose\"]\n",
                "policy.publish_ambiguous = [\"diagnose\"]\n\n",
                "[ritual.summon.announce]\ncommand = [\"true\"]\n\n",
                "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            ),
            destination = destination
        )
    }

    fn awaken(project: &Project, text: &str) -> (AwakenPayload, bool) {
        let path = write_ritual(project.path(), text);
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .expect("the engine infrastructure answers")
    }

    #[test]
    fn resume_of_a_settled_leaf_reports_no_work_without_admitting_a_child() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let anchor = held(project.path());
        let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
            .expect("the original GraphInstance completes");
        assert!(sound, "{original:?}");

        let roots = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let [root] = roots.as_slice() else {
            panic!("one original root continuation is admitted");
        };
        let continuation = ExecutionContinuationId::from_uuid(root.id().as_uuid()).unwrap();
        let graph_instances_before = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        )
        .len();
        let captures_before =
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();

        let (resumed, sound) =
            run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
                .expect("a settled leaf reports no work");

        assert!(sound);
        assert_eq!(
            resumed.resume,
            Some(ResumeReport {
                parent: continuation_record_id(continuation).to_string(),
                child: None,
                no_work: true,
            })
        );
        assert_eq!(
            summary_line(&resumed),
            format!(
                "resume: no work remains in continuation {}",
                continuation_record_id(continuation)
            )
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            1,
            "no-work does not admit a child"
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            )
            .len(),
            graph_instances_before,
            "resume never replaces the GraphInstance"
        );
        assert_eq!(
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode,).len(),
            captures_before,
            "resume never performs another admission Capture"
        );
    }

    #[test]
    fn resume_of_a_settled_collection_output_reports_no_work() {
        let project = project();
        let path = write_ritual(
            project.path(),
            concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"collection-output\"\nentries = [\"list\"]\n\n",
                "[ritual.summon.list]\ncommand = [\"true\"]\n",
                "slots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n",
            ),
        );
        let anchor = held(project.path());
        let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
            .expect("the collection-producing GraphInstance completes");
        assert!(sound, "{original:?}");

        let roots = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let [root] = roots.as_slice() else {
            panic!("one original root continuation is admitted");
        };
        let continuation = ExecutionContinuationId::from_uuid(root.id().as_uuid()).unwrap();

        let (resumed, sound) =
            run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
                .expect("a settled collection output needs no reconstruction to report no work");

        assert!(sound, "{resumed:?}");
        assert_eq!(
            resumed.resume,
            Some(ResumeReport {
                parent: continuation_record_id(continuation).to_string(),
                child: None,
                no_work: true,
            })
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            1,
            "no-work does not admit a child continuation"
        );
    }

    fn interrupted_collection_with_pending_report() -> (
        Project,
        ExecutionContinuationId,
        ActivationId,
        ActivationId,
        RecordId,
    ) {
        let ritual = LINEAR
            .replace("entries = [\"build\"]", "entries = [\"build\", \"list\"]")
            .replace(
                "[ritual.summon.report]\n",
                concat!(
                    "[ritual.summon.list]\ncommand = [\"true\"]\n",
                    "slots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n\n",
                    "[ritual.summon.report]\n",
                ),
            );
        let mut interrupted = None;
        for nth in 1..64 {
            let project = project();
            let path = write_ritual(project.path(), &ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &["build".to_owned(), "list".to_owned()],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(list) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "list")
            else {
                continue;
            };
            let Some(report) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "report")
            else {
                continue;
            };
            let list_resolved = recorded(
                project.path(),
                RecordKind::ActivationResolution,
                giwri_engine::ActivationResolutionFacts::decode,
            )
            .iter()
            .any(|resolution| resolution.activation() == list.activation_id());
            let report_inputs: Vec<_> = recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .filter(|inputs| inputs.activation() == report.activation_id())
            .collect();
            let report_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == report.activation_id())
            .collect();
            if list_resolved && report_inputs.len() == 1 && report_wakings.is_empty() {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted run admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    list.activation_id(),
                    report.activation_id(),
                    report_inputs[0].id(),
                ));
                break;
            }
        }
        interrupted.expect("a failpoint lands after list resolves while report is still pending")
    }

    #[test]
    fn resume_preserves_an_unrelated_collection_output_while_finishing_pending_work() {
        let (project, root, list_activation, report_activation, prior_input_set) =
            interrupted_collection_with_pending_report();

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("an unrelated Collection output does not block pending work");
        assert!(sound, "{resumed:?}");
        assert_eq!(disposition_of(&resumed, "report"), "resolved");

        let list_wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == list_activation)
        .count();
        assert_eq!(list_wakings, 1, "the settled list is not replayed");
        let report_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report_activation)
        .collect();
        assert_eq!(report_wakings.len(), 1);
        assert_eq!(
            report_wakings[0].resolved_input_set(),
            prior_input_set,
            "resume preserves the input set admitted before interruption"
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            2,
            "resume admits one child continuation"
        );
    }

    fn recorded_slot_value(
        project: &Path,
        continuation: ExecutionContinuationId,
        activation: ActivationId,
        slot: &str,
    ) -> ContentDigest {
        let (content, index) =
            open_content_substrate(project, &DurabilityObservation::unobserved())
                .expect("the interrupted project's content substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            continuation,
            &giwri_store::Promised::nothing(),
        )
        .expect("the authentic interrupted branch reconstructs");
        let resolution = branch
            .selected_records()
            .iter()
            .filter(|record| record.kind() == RecordKind::ActivationResolution)
            .find_map(|record| {
                let bytes = content.load(&record.digest()).ok()?;
                let resolution = giwri_engine::ActivationResolutionFacts::decode(&bytes).ok()?;
                (resolution.activation() == activation).then_some(resolution)
            })
            .expect("the selected Activation has a recorded resolution");
        giwri_engine::recorded_slot_values(
            &branch_record_body(content.as_ref(), &branch, resolution.id())
                .expect("the selected resolution body is available"),
        )
        .expect("the resolution contains typed slot values")
        .into_iter()
        .find_map(|(name, digest)| (name.as_str() == slot).then_some(digest))
        .expect("the selected resolution contains the requested slot")
    }

    #[test]
    fn resume_refuses_a_missing_settled_collection_value_before_admitting_a_child() {
        let (project, root, list_activation, _, _) = interrupted_collection_with_pending_report();
        let collection = recorded_slot_value(project.path(), root, list_activation, "items");
        assert_eq!(
            collection.domain(),
            giwri_domain::DigestDomain::CollectionValue
        );
        let object = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store/objects")
            .join(giwri_store::physical_identity(&collection).as_str());
        assert!(object.starts_with(project.path()));
        assert!(
            object.is_file(),
            "the pinned CollectionValue exists before damage"
        );

        let counts_before = resume_pinned_record_counts(project.path());
        fs::remove_file(&object).expect("only the settled list CollectionValue is removed");
        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("resume cannot restore a missing settled CollectionValue");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(
            error.to_string().contains("required collection value"),
            "{error}"
        );
        assert!(
            error.to_string().contains(&collection.to_string()),
            "{error}"
        );
        assert!(error.to_string().contains("unavailable"), "{error}");
        assert_eq!(
            resume_pinned_record_counts(project.path()),
            counts_before,
            "the refusal admits no child, Capture, GraphInstance, or new Waking"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the failpoint sweep locates one crash window and verifies the resumed producer/successor identities"
    )]
    fn resume_finds_a_policy_successor_absent_at_the_selected_cut() {
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"resume-successor\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "policy.resolved = [\"finish\"]\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\n",
        );
        let mut interrupted = None;
        for nth in 1..80 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeTransaction,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(build) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "build")
            else {
                continue;
            };
            if activations
                .iter()
                .any(|activation| activation.summon().as_str() == "finish")
            {
                continue;
            }
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            let build_is_terminal = results.iter().any(|result| {
                result.activation() == build.activation_id()
                    && result.disposition() == Disposition::Resolved
            });
            if !build_is_terminal {
                continue;
            }
            let Some(root) = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none()) else {
                continue;
            };
            interrupted = Some((project, build.activation_id(), root));
            break;
        }
        let (project, build_activation, root) = interrupted.expect(
            "a registry interruption lands after build resolves but before finish is admitted",
        );
        let continuation =
            ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");

        let (resumed, sound) = run_resume_anchored(
            &held(project.path()),
            continuation,
            &[],
            None,
            &mut Vec::new(),
        )
        .expect("resume discovers the policy-routed successor");

        assert!(sound, "{resumed:?}");
        assert_eq!(
            resumed.resume.as_ref().map(|resume| resume.no_work),
            Some(false),
            "an eligible successor is work even before its Activation admission"
        );
        assert_eq!(disposition_of(&resumed, "build"), "resolved");
        assert_eq!(disposition_of(&resumed, "finish"), "resolved");

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        assert_eq!(
            activations
                .iter()
                .filter(|activation| activation.activation_id() == build_activation)
                .count(),
            1,
            "the settled producer retains its original Activation"
        );
        let finish = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "finish")
            .expect("the resumed successor has one Activation");
        let child = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent() == Some(root.id()))
        .expect("the authorized work is recorded under one child continuation");
        assert_eq!(finish.continuation(), child.id());

        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(
            wakings
                .iter()
                .filter(|waking| waking.activation() == build_activation)
                .count(),
            1,
            "resume never reruns the settled producer"
        );
        assert_eq!(
            wakings
                .iter()
                .filter(|waking| waking.activation() == finish.activation_id())
                .count(),
            1,
            "resume executes the missing successor exactly once"
        );
    }

    #[test]
    fn resume_refuses_a_settled_instance_after_project_identity_changes() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let anchor = held(project.path());
        let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
            .expect("the original GraphInstance completes");
        assert!(sound, "{original:?}");

        let root = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none())
        .expect("the completed instance admitted its root continuation");
        let continuation =
            ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root id");
        let captures_before =
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();
        let continuations_before = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len();

        let manifest = project.path().join("giwri.toml");
        let original_manifest = fs::read_to_string(&manifest).expect("the project manifest reads");
        let changed_manifest = original_manifest.replace(
            "01920000-0000-7000-8000-000000000001",
            "01920000-0000-7000-8000-000000000002",
        );
        assert_ne!(
            changed_manifest, original_manifest,
            "the fixture id is present"
        );
        fs::write(&manifest, changed_manifest).expect("the changed project identity is written");

        let error = run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
            .expect_err("a settled history cannot resume under another project identity");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(error.to_string().contains("project id does not match"));
        assert_eq!(
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
            captures_before,
            "refusal does not admit another Capture"
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            continuations_before,
            "refusal does not admit a child continuation"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one crash-window scenario must show baseline boundary counting, injected interruption, resumed retry identity, and durable postconditions together"
    )]
    fn resume_replays_a_settled_producer_and_retries_its_consumer() {
        let text = LINEAR.replace(
            "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]",
            "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt && false\"]",
        );

        // Observe a complete equivalent run to locate the ordinary attempt's
        // terminal transaction. The second fixture interrupts that exact
        // transaction, after Waking admission but before WakingResult.
        let baseline = project();
        let baseline_path = write_ritual(baseline.path(), &text);
        let recorder = Arc::new(RecordingDurability::watching());
        let (baseline_payload, baseline_sound) = run_observed(
            &held(baseline.path()),
            &baseline_path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(recorder.clone()),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .expect("the baseline attempt's durable result is observed");
        assert!(!baseline_sound, "the command is a recorded failure");
        let transactions = recorder
            .points()
            .iter()
            .filter(|point| {
                **point == DurabilityPoint::Registry(RegistryFailPoint::BeforeTransaction)
            })
            .count();
        assert!(
            transactions > 0,
            "the baseline crossed registry transactions"
        );

        let project = project();
        let path = write_ritual(project.path(), &text);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeTransaction,
            u32::try_from(transactions).expect("the test transaction count fits u32"),
        ));
        let interrupted = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .expect_err("the terminal group is interrupted after its Waking");
        assert!(
            interrupted.to_string().contains("durability observer"),
            "the failure is the injected durability interruption: {interrupted}"
        );

        let roots = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let [root] = roots.as_slice() else {
            panic!("the interrupted run retains one root continuation");
        };
        let continuation =
            ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");
        let prior = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(prior.len(), 2, "producer and consumer both reached Waking");
        let producer_waking = prior
            .iter()
            .find(|waking| waking.summon().as_str() == "build")
            .expect("the producer Waking is retained");
        let prior_waking = prior
            .iter()
            .find(|waking| waking.summon().as_str() == "report")
            .expect("the interrupted consumer Waking is retained");
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        assert!(
            results
                .iter()
                .any(|result| result.waking() == producer_waking.waking()),
            "the producer has a durable result"
        );
        assert!(
            results
                .iter()
                .all(|result| result.waking() != prior_waking.waking()),
            "the interrupted consumer has no terminal result"
        );
        let activation = prior_waking.activation();
        let input_set = prior_waking.resolved_input_set();

        let anchor = held(project.path());
        let (resumed, sound) =
            run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
                .expect("the safe ambiguous attempt is retried in a child");
        assert!(!sound, "the retried command still exits unsuccessfully");
        let resume = resumed
            .resume
            .as_ref()
            .expect("the report identifies resume");
        assert!(!resume.no_work);
        let child = resume.child.as_ref().expect("pending work admits a child");
        assert!(
            summary_line(&resumed).starts_with(&format!("resumed {} as {child}; ", resume.parent)),
            "the human summary identifies the selected parent and admitted child"
        );

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(
            activations.len(),
            2,
            "resume does not rewrite either origin"
        );
        assert_eq!(wakings.len(), 3, "settled producer is not awakened twice");
        assert_eq!(
            wakings
                .iter()
                .filter(|waking| waking.summon().as_str() == "build")
                .count(),
            1
        );
        let consumer_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.summon().as_str() == "report")
            .collect();
        assert_eq!(consumer_wakings.len(), 2);
        assert!(
            consumer_wakings
                .iter()
                .all(|waking| waking.activation() == activation)
        );
        assert!(
            consumer_wakings
                .iter()
                .all(|waking| waking.resolved_input_set() == input_set)
        );
        let retry = wakings
            .iter()
            .find(|waking| {
                waking.summon().as_str() == "report"
                    && waking.continuation().to_string()
                        == child
                            .strip_prefix("execution_continuation:")
                            .expect("the report emits a typed continuation record id")
            })
            .expect("the new Waking belongs to the admitted child");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            2
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode
            )
            .len(),
            1
        );
        assert_eq!(
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
            1
        );

        // Keep the baseline's semantic result visible in this test rather than
        // letting it look like a helper-only fixture.
        assert_eq!(
            disposition_of(&baseline_payload, "report"),
            "execution_failed"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the crash fixture verifies terminal producer replay and interrupted successor retry in one selected lineage"
    )]
    fn resume_does_not_replay_a_terminal_failure_while_its_interrupted_diagnosis_resumes() {
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"diagnosis\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"exit 7\"]\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        );
        let mut interrupted = None;
        for nth in 1..40 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(build) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "build")
            else {
                continue;
            };
            let Some(diagnose) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "diagnose")
            else {
                continue;
            };
            let wakings = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            );
            let build_wakings: Vec<_> = wakings
                .iter()
                .filter(|waking| waking.activation() == build.activation_id())
                .collect();
            let diagnose_wakings: Vec<_> = wakings
                .iter()
                .filter(|waking| waking.activation() == diagnose.activation_id())
                .collect();
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            let build_failed = results.iter().any(|result| {
                result.activation() == build.activation_id()
                    && result.disposition() == Disposition::ExecutionFailed
            });
            let diagnosis_is_interrupted = matches!(diagnose_wakings.as_slice(), [waking]
                if results.iter().all(|result| result.waking() != waking.waking()));
            if build_wakings.len() == 1 && build_failed && diagnosis_is_interrupted {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    build.activation_id(),
                    diagnose.activation_id(),
                    diagnose_wakings[0].waking(),
                ));
                break;
            }
        }
        let (project, root, build_activation, diagnose_activation, prior_diagnosis_waking) =
            interrupted.expect(
                "a failpoint lands after the failed build is terminal and diagnosis Waking is admitted",
            );

        let (resumed, _) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume continues the interrupted diagnosis");
        assert_eq!(disposition_of(&resumed, "build"), "execution_failed");
        assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        assert_eq!(activations.len(), 2, "resume creates no replacement origin");
        assert!(
            activations
                .iter()
                .any(|a| a.activation_id() == build_activation)
        );
        assert!(
            activations
                .iter()
                .any(|a| a.activation_id() == diagnose_activation)
        );

        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let build_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.activation() == build_activation)
            .collect();
        assert_eq!(
            build_wakings.len(),
            1,
            "the terminal failure is not replayed"
        );
        let diagnosis_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.activation() == diagnose_activation)
            .collect();
        assert_eq!(diagnosis_wakings.len(), 2, "only diagnosis is retried");
        let retry = diagnosis_wakings
            .iter()
            .find(|waking| waking.waking() != prior_diagnosis_waking)
            .expect("resume records the diagnosis retry");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(
            retry.coordinates().previous(),
            Some(prior_diagnosis_waking),
            "the retry names the interrupted diagnosis attempt"
        );
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| result.activation() == build_activation)
                .count(),
            1,
            "resume preserves one terminal failure fact for build"
        );
        assert!(results.iter().any(|result| {
            result.activation() == build_activation
                && result.disposition() == Disposition::ExecutionFailed
        }));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the input-conflict recovery fixture ties four Wakings, two diagnoses, and one immutable terminal fate together"
    )]
    fn resume_keeps_an_input_conflict_terminal_and_resumes_only_its_diagnosis() {
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"conflict\"\nentries = [\"a\", \"b\"]\n\n",
            "[ritual.summon.a]\n",
            "command = [\"sh\", \"-c\", \"echo a > out/value.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/value.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.b]\n",
            "command = [\"sh\", \"-c\", \"echo b > out/value.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/value.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"consume\"]\n\n",
            "[ritual.summon.consume]\ncommand = [\"true\"]\n",
            "input = [\n",
            "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
            "]\npolicy.input_conflicted = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        );
        let mut interrupted = None;
        for nth in 1..64 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &["a".to_owned(), "b".to_owned()],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(consume) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "consume")
            else {
                continue;
            };
            let Some(diagnose) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "diagnose")
            else {
                continue;
            };
            let conflicts: Vec<_> = recorded(
                project.path(),
                RecordKind::InputConflict,
                giwri_engine::InputConflictFacts::decode,
            )
            .into_iter()
            .filter(|conflict| conflict.activation() == consume.activation_id())
            .collect();
            let terminals: Vec<_> = recorded(
                project.path(),
                RecordKind::TerminalDisposition,
                giwri_engine::TerminalDisposition::decode,
            )
            .into_iter()
            .filter(|terminal| {
                terminal.activation() == consume.activation_id()
                    && terminal.disposition() == Disposition::InputConflicted
            })
            .collect();
            let diagnose_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == diagnose.activation_id())
            .collect();
            let diagnose_results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            if conflicts.len() == 1
                && terminals.len() == 1
                && matches!(diagnose_wakings.as_slice(), [waking]
                    if diagnose_results.iter().all(|result| result.waking() != waking.waking()))
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    consume.activation_id(),
                    diagnose.activation_id(),
                    diagnose_wakings[0].waking(),
                ));
                break;
            }
        }
        let (project, root, consume_activation, diagnose_activation, prior_diagnosis_waking) =
            interrupted.expect(
                "a failpoint lands after the input conflict is terminal and diagnosis Waking is admitted",
            );

        let (resumed, _) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume retains the conflict and continues diagnosis");
        assert_eq!(disposition_of(&resumed, "consume"), "input_conflicted");
        assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        assert_eq!(
            activations.len(),
            4,
            "resume creates no replacement origins"
        );
        assert_eq!(
            activations
                .iter()
                .filter(|activation| activation.summon().as_str() == "consume")
                .count(),
            1,
            "the conflicted Activation is not re-created"
        );
        assert!(
            activations
                .iter()
                .any(|activation| activation.activation_id() == consume_activation)
        );
        assert!(
            activations
                .iter()
                .any(|activation| activation.activation_id() == diagnose_activation)
        );

        let conflicts: Vec<_> = recorded(
            project.path(),
            RecordKind::InputConflict,
            giwri_engine::InputConflictFacts::decode,
        )
        .into_iter()
        .filter(|conflict| conflict.activation() == consume_activation)
        .collect();
        assert_eq!(
            conflicts.len(),
            1,
            "the recorded conflict remains authoritative"
        );
        let terminals: Vec<_> = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            giwri_engine::TerminalDisposition::decode,
        )
        .into_iter()
        .filter(|terminal| terminal.activation() == consume_activation)
        .collect();
        assert_eq!(terminals.len(), 1);
        assert_eq!(terminals[0].disposition(), Disposition::InputConflicted);

        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(wakings.len(), 4, "only diagnosis gains one retry Waking");
        assert!(
            wakings
                .iter()
                .all(|waking| waking.activation() != consume_activation)
        );
        assert_eq!(
            wakings
                .iter()
                .filter(|waking| waking.activation() == diagnose_activation)
                .count(),
            2
        );
        let retry = wakings
            .iter()
            .find(|waking| {
                waking.activation() == diagnose_activation
                    && waking.waking() != prior_diagnosis_waking
            })
            .expect("resume records the diagnosis retry");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(retry.coordinates().previous(), Some(prior_diagnosis_waking));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the safe ambiguous retry test checks the original and resumed Waking coordinates and durable identities"
    )]
    fn resume_retries_a_safe_private_waking_with_its_recorded_coordinates() {
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"private\"\nentries = [\"only\"]\n\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "ambiguous_retry = \"safe\"\n",
        );
        let mut interrupted = None;
        for nth in 1..24 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let [only] = activations.as_slice() else {
                continue;
            };
            let wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == only.activation_id())
            .collect();
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            if let [waking] = wakings.as_slice()
                && results
                    .iter()
                    .all(|result| result.waking() != waking.waking())
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    only.activation_id(),
                    waking.waking(),
                ));
                break;
            }
        }
        let (project, root, activation, prior_waking) =
            interrupted.expect("a failpoint lands after the private Waking and before its result");

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("the explicitly safe private attempt is retried");
        assert!(sound, "the private command resolves on retry: {resumed:?}");
        assert_eq!(disposition_of(&resumed, "only"), "resolved");

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        assert_eq!(activations.len(), 1, "the retry keeps its Activation");
        assert_eq!(activations[0].activation_id(), activation);
        let wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == activation)
        .collect();
        assert_eq!(wakings.len(), 2);
        let original = wakings
            .iter()
            .find(|waking| waking.waking() == prior_waking)
            .expect("the ambiguous private attempt remains recorded");
        assert_eq!(original.coordinates().ordinal(), 0);
        assert_eq!(original.coordinates().previous(), None);
        let retry = wakings
            .iter()
            .find(|waking| waking.waking() != prior_waking)
            .expect("resume adds one safe retry");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(retry.coordinates().previous(), Some(prior_waking));
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the unsafe ambiguity test verifies refusal occurs before child admission and preserves the unresolved Waking"
    )]
    fn resume_refuses_an_unsafe_ambiguous_waking_before_admitting_a_child() {
        let text = LINEAR.replace(
            "[ritual.summon.report]\n",
            "[ritual.summon.report]\nambiguous_retry = \"unsafe\"\n",
        );
        let mut interrupted = None;
        for nth in 1..48 {
            let project = project();
            let path = write_ritual(project.path(), &text);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(report) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "report")
            else {
                continue;
            };
            let wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == report.activation_id())
            .collect();
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            if let [waking] = wakings.as_slice()
                && results
                    .iter()
                    .all(|result| result.waking() != waking.waking())
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root id is typed"),
                    report.activation_id(),
                ));
                break;
            }
        }
        let (project, root, report_activation) = interrupted
            .expect("a failpoint lands after the unsafe report Waking and before its result");
        let continuations_before = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len();
        let report_wakings_before = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report_activation)
        .count();
        let captures_before =
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();

        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("unsafe ambiguity requires reconciliation, not automatic replay");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(
            error
                .to_string()
                .contains("no child continuation was admitted")
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            continuations_before
        );
        assert_eq!(
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
            captures_before
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == report_activation)
            .count(),
            report_wakings_before,
            "the refused resume does not create a second Waking"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the projection fixture proves a child-owned substitution rehydrates the source value without replay"
    )]
    fn resume_projection_rehydrates_a_child_owned_substitution_frontier() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let (payload, sound) = run_anchored(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            &mut Vec::new(),
        )
        .expect("the unsandboxed fixture run resolves both Summons");
        assert!(sound, "{payload:?}");

        let root = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none())
        .expect("the fixture has one root continuation");
        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the fixture content substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            ExecutionContinuationId::from_uuid(root.id().as_uuid())
                .expect("a root continuation has a typed id"),
            &giwri_store::Promised::nothing(),
        )
        .expect("the fixture branch reconstructs");
        let loaded = crate::document_loading::load_text(LINEAR.to_owned())
            .expect("the test Ritual validates");
        let graph = loaded.graph;
        let build = branch
            .activation_records()
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
            .expect("the selected branch contains build");
        let (source_facts, source_bytes) = branch
            .selected_records()
            .iter()
            .filter(|record| record.kind() == RecordKind::ActivationResolution)
            .find_map(|record| {
                let bytes = content.load(&record.digest()).ok()?;
                let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).ok()?;
                (facts.activation() == build.activation_id()).then_some((facts, bytes))
            })
            .expect("build has one selected ActivationResolution");
        let source_values = giwri_engine::recorded_slot_values(&source_bytes)
            .expect("the source resolution carries canonical slot values");
        let summon_name = build.summon().clone();
        let summon = graph
            .ritual()
            .summons
            .get(&summon_name)
            .expect("the pinned graph contains build");
        let slots = source_values
            .into_iter()
            .map(|(slot, value)| {
                giwri_engine::SlotCandidate::new(slot.clone(), summon.slots[&slot].kind, value)
            })
            .collect();
        let resolution = giwri_engine::ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            build.activation_id(),
            source_facts.id(),
            slots,
        )
        .in_continuation(branch.continuation());
        let resolution_bytes = resolution.to_canonical_bytes();
        let resolution_facts = giwri_engine::ActivationResolutionFacts::decode(&resolution_bytes)
            .expect("the substitution fact round-trips");
        let mut resolutions = BTreeMap::new();
        resolutions.insert(build.activation_id(), (resolution_facts, resolution_bytes));
        let facts = BranchResumeFacts {
            wakings: BTreeMap::new(),
            resolutions,
            input_sets: BTreeMap::new(),
        };
        let projection_context = ResumeProjectionContext {
            content: content.as_ref(),
            branch: &branch,
            graph: &graph,
            facts: &facts,
        };
        let mut projection = ResumeProjection::default();
        restore_frontier_state(
            &projection_context,
            build.activation_id(),
            &summon_name,
            summon,
            &giwri_engine::FrontierState::SubstitutionResolved {
                source: source_facts.id(),
            },
            &mut projection,
        )
        .expect("resume dispatches the selected substitution frontier to its immutable values");
        let restored = projection
            .resolutions
            .get(&summon_name)
            .expect("the substituted build resolution is projected");
        assert_eq!(
            restored.basis(),
            giwri_engine::Basis::Substitution(source_facts.id())
        );
        assert_eq!(restored.slots(), resolution.slots());
    }

    fn interrupted_linear_before_report_waking_with(
        ritual: &str,
    ) -> (
        Project,
        ExecutionContinuationId,
        ActivationId,
        RecordId,
        ContentDigest,
    ) {
        for nth in 1..32 {
            let project = project();
            let path = write_ritual(project.path(), ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(report) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "report")
            else {
                continue;
            };
            let report_inputs: Vec<_> = recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .filter(|inputs| inputs.activation() == report.activation_id())
            .collect();
            let report_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == report.activation_id())
            .collect();
            let producer_has_result = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            )
            .iter()
            .any(|result| {
                result.activation()
                    == activations
                        .iter()
                        .find(|activation| activation.summon().as_str() == "build")
                        .expect("the producer Activation is present")
                        .activation_id()
            });
            if let ([inputs], []) = (report_inputs.as_slice(), report_wakings.as_slice())
                && producer_has_result
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted run admitted its root continuation");
                assert_eq!(inputs.inputs().len(), 1);
                return (
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    report.activation_id(),
                    inputs.id(),
                    inputs.inputs()[0].value().content(),
                );
            }
        }
        panic!("a failpoint lands after consumer inputs and before its first Waking");
    }

    fn interrupted_linear_before_report_waking() -> (
        Project,
        ExecutionContinuationId,
        ActivationId,
        RecordId,
        ContentDigest,
    ) {
        interrupted_linear_before_report_waking_with(LINEAR)
    }

    #[derive(Default)]
    struct ActivationContextProbe {
        visits: Vec<giwri_engine::ActivationContext>,
    }

    impl ActivationDecider for ActivationContextProbe {
        type Error = String;

        fn visit(&mut self, context: &giwri_engine::ActivationContext) -> Result<(), Self::Error> {
            self.visits.push(context.clone());
            Ok(())
        }

        fn decide(&mut self, _: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
            Ok(Disposition::ExecutionFailed)
        }

        fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one valid AttemptObserved history proves retry identity, input reuse, and routing from the retry's actual result"
    )]
    fn resume_retries_an_attempt_observed_by_another_permitted_executor() {
        let mut root_only = None;
        for nth in 1..40 {
            let project = project();
            let marker = project.path().join("attempt-observed.marker");
            let diagnose_marker = project.path().join("diagnose-ran.marker");
            let recover_marker = project.path().join("recover-ran.marker");
            let ritual = format!(
                concat!(
                    "giwri_schema = \"0.5.0\"\n\n",
                    "[ritual]\nruntime.local.capabilities = []\n",
                    "default-runtime = \"local\"\nname = \"attempt-observed\"\n",
                    "entries = [\"build\"]\n\n",
                    "[ritual.summon.build]\n",
                    "command = [\"sh\", \"-c\", ",
                    "\"if [ -e '{marker}' ]; then echo retried > out/report.txt; ",
                    "else touch '{marker}'; exit 7; fi\"]\n",
                    "binding = [{{ kind = \"create\", path = \"/out/\" }}]\n",
                    "slots.report = {{ path = \"/out/report.txt\", kind = \"file\" }}\n",
                    "policy.execution_failed = [\"diagnose\"]\n",
                    "policy.resolved = [\"recover\"]\n\n",
                    "[ritual.summon.diagnose]\n",
                    "command = [\"sh\", \"-c\", \"touch '{diagnose_marker}'\"]\n\n",
                    "[ritual.summon.recover]\n",
                    "command = [\"sh\", \"-c\", \"touch '{recover_marker}'\"]\n",
                ),
                marker = marker.display(),
                diagnose_marker = diagnose_marker.display(),
                recover_marker = recover_marker.display(),
            );
            let path = write_ritual(project.path(), &ritual);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let instances = recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            );
            let continuations = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            );
            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            if let ([instance], [root], []) = (
                instances.as_slice(),
                continuations.as_slice(),
                activations.as_slice(),
            ) && root.parent().is_none()
                && root.graph_instance() == instance.id()
            {
                root_only = Some((project, ritual, root.id(), instance.clone()));
                break;
            }
        }
        let (project, _ritual, root_record, instance) = root_only
            .expect("a registry failpoint leaves the pinned root before its first Activation");
        let marker = project.path().join("attempt-observed.marker");
        let diagnose_marker = project.path().join("diagnose-ran.marker");
        let recover_marker = project.path().join("recover-ran.marker");
        let continuation = ExecutionContinuationId::from_uuid(root_record.as_uuid())
            .expect("the root identity is a typed ExecutionContinuation");

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the interrupted project substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let loaded = load_pinned_ritual(&content, &instance, project.path())
            .expect("the pinned Ritual loads from the root GraphInstance");
        let (_, selected) =
            load_pinned_selection(&content, &instance, &loaded.graph, project.path())
                .expect("the pinned entry selection loads");
        let mut probe = ActivationContextProbe::default();
        traverse(&loaded.graph, &selected, &mut probe)
            .expect("the pinned graph supplies its actual scheduler context");
        let activation_context = probe
            .visits
            .into_iter()
            .find(|context| context.summon().as_str() == "build")
            .expect("the selected root entry has an Activation context");
        let activation = activation_context.activation();
        record_activation(
            &content,
            &registry,
            &ActivationRecord::new(&activation_context, continuation),
        )
        .expect("the scheduler-derived Activation is admitted under the root");

        let inputs = match resolve_inputs(&content, activation, &[], None)
            .expect("an input-free Summon resolves coherently")
        {
            Resolution::Coherent(inputs) => inputs,
            Resolution::Conflicted(_) => unreachable!("there are no inputs to conflict"),
        }
        .in_continuation(continuation);
        record_resolved_inputs(&content, &registry, &inputs)
            .expect("the empty immutable input set is admitted before the Waking");

        let summon_name = activation_context.summon().clone();
        let summon = loaded.graph.ritual().summons[&summon_name].clone();
        let runtime = giwri_ritual::effective_runtime(&loaded.graph, &summon_name)
            .expect("the selected Summon resolves its pinned Runtime");
        let view = ViewSpec::new(
            summon
                .bindings
                .iter()
                .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone())),
        );
        let plan = ActivationPlan::of_summon(
            activation,
            continuation,
            summon_name,
            &summon,
            runtime.definition(),
            loaded.graph.ritual().diagnostic_capture,
            inputs.id(),
            view,
        )
        .authorizing(giwri_engine::AttemptAuthority::AnotherPermitted);
        let sandbox = AnySandbox::None(Unsandboxed::new());
        let cache = MaterializationCache::under(project.path());
        let attempt_workspace = TempDir::new().expect("the direct Executor workspace opens");
        let executor = Executor::new(
            &content,
            &registry,
            &sandbox,
            &cache,
            attempt_workspace.path().join("attempts"),
            ExecutorInstanceId::generate(),
        );
        let observed = executor
            .execute(&plan, runtime)
            .expect("the first real execution reports its terminal outcome")
            .expect_attempted();
        assert_eq!(observed.disposition(), Disposition::ExecutionFailed);
        assert!(observed.left_activation_unresolved());
        assert!(observed.fate().is_none());
        let prior_waking = observed.waking().waking();
        let input_set = observed.waking().resolved_input_set();
        assert_eq!(input_set, inputs.id());
        drop(executor);
        drop(registry);
        drop(content);
        drop(index);
        assert!(
            recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            )
            .iter()
            .any(|result| result.waking() == prior_waking
                && result.activation() == activation
                && result.disposition() == Disposition::ExecutionFailed)
        );
        assert!(
            !recorded(
                project.path(),
                RecordKind::TerminalDisposition,
                TerminalDisposition::decode,
            )
            .iter()
            .any(|fate| fate.activation() == activation),
            "AnotherPermitted records the attempt result without settling the Activation"
        );
        assert!(
            marker.exists(),
            "the first attempted execution created the retry marker"
        );

        let (resumed, sound) = run_resume_anchored(
            &held(project.path()),
            continuation,
            &[],
            None,
            &mut Vec::new(),
        )
        .expect("resume retries the valid AttemptObserved Activation");
        assert!(
            sound,
            "the one-shot retry and its success route resolve: {resumed:?}"
        );
        assert_eq!(disposition_of(&resumed, "build"), "resolved");
        assert_eq!(disposition_of(&resumed, "recover"), "resolved");
        assert_eq!(disposition_of(&resumed, "diagnose"), "skipped");
        assert!(
            recover_marker.exists(),
            "the retry's resolved outcome routes recover"
        );
        assert!(
            !diagnose_marker.exists(),
            "the earlier failure route is not executed"
        );

        let build_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == activation)
        .collect();
        assert_eq!(build_wakings.len(), 2);
        assert!(
            build_wakings
                .iter()
                .all(|waking| waking.resolved_input_set() == input_set)
        );
        let retry = build_wakings
            .iter()
            .find(|waking| waking.waking() != prior_waking)
            .expect("resume authorizes one new Waking for the original Activation");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(retry.coordinates().previous(), Some(prior_waking));

        let diagnoses: Vec<_> = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        )
        .into_iter()
        .filter(|record| record.summon().as_str() == "diagnose")
        .collect();
        assert_eq!(diagnoses.len(), 1, "the untaken route is a skipped visit");
        assert!(
            !recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode
            )
            .iter()
            .any(|waking| waking.activation() == diagnoses[0].activation_id())
        );
    }

    #[test]
    fn resume_reuses_inputs_admitted_before_the_consumer_waking() {
        let (project, root, report_activation, input_set, _) =
            interrupted_linear_before_report_waking();

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume reuses the already durable input set");
        assert!(sound, "{resumed:?}");

        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report_activation)
        .collect();
        assert_eq!(
            report_inputs.len(),
            1,
            "resume does not resolve inputs again"
        );
        assert_eq!(report_inputs[0].id(), input_set);
        let report_waking = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .find(|waking| waking.activation() == report_activation)
        .expect("the consumer is eventually authorized");
        assert_eq!(report_waking.resolved_input_set(), input_set);
    }

    #[test]
    fn resume_refuses_to_reselect_a_parent_after_admitting_its_child() {
        let (project, root, report_activation, input_set, _) =
            interrupted_linear_before_report_waking();

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume finishes the pending consumer in a child");
        assert!(sound, "{resumed:?}");
        let resume = resumed
            .resume
            .as_ref()
            .expect("the handler reports the selected continuation");
        assert!(!resume.no_work, "the report consumer was pending");
        let child_id = resume
            .child
            .as_deref()
            .expect("pending work admits exactly one child");
        let root_record_id = continuation_record_id(root);
        assert_eq!(resume.parent, root_record_id.to_string());

        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        assert_eq!(continuations.len(), 2);
        let root_record = continuations
            .iter()
            .find(|record| record.id() == root_record_id)
            .expect("the original root remains admitted");
        let child = continuations
            .iter()
            .find(|record| record.id().to_string() == child_id)
            .expect("the report names the admitted child");
        assert_eq!(child.parent(), Some(root_record.id()));
        assert_eq!(child.graph_instance(), root_record.graph_instance());

        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report_activation)
        .collect();
        assert_eq!(report_inputs.len(), 1);
        assert_eq!(report_inputs[0].id(), input_set);
        let report_waking = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .find(|waking| waking.activation() == report_activation)
        .expect("the pending consumer ran in the child");
        assert!(
            recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            )
            .iter()
            .any(|result| result.waking() == report_waking.waking())
        );

        let admissions_before = resume_registry_snapshot(project.path());
        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("a parent with an admitted child is no longer a selectable leaf");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(error.to_string().contains("is not a leaf"), "{error}");
        assert!(error.to_string().contains("select one"), "{error}");
        assert_eq!(
            resume_registry_snapshot(project.path()),
            admissions_before,
            "non-leaf refusal leaves every record-family admission unchanged"
        );
    }

    #[test]
    fn resume_refuses_a_missing_input_value_before_admitting_a_child() {
        let (project, root, report_activation, input_set, input_tree) =
            interrupted_linear_before_report_waking();
        let object = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store/objects")
            .join(giwri_store::physical_identity(&input_tree).as_str());
        assert!(object.starts_with(project.path()));
        fs::remove_file(&object).expect("only the producer's referenced tree object is removed");

        let continuations_before = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let wakings_before = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(continuations_before.len(), 1);
        assert_eq!(wakings_before.len(), 1, "only the producer has a Waking");

        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("missing immutable input content prevents safe resume");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(error.to_string().contains("required tree"), "{error}");
        assert!(error.to_string().contains("unavailable"));

        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            continuations_before.len(),
            "the refusal happens before child continuation admission"
        );
        let wakings_after = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(
            wakings_after.len(),
            wakings_before.len(),
            "resume never authorizes the pending consumer after input verification fails"
        );
        assert!(
            wakings_after
                .iter()
                .all(|waking| waking.activation() != report_activation),
            "the pending consumer still has no Waking"
        );
        assert_eq!(
            input_set,
            recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .find(|inputs| inputs.activation() == report_activation)
            .expect("the original input set remains inspectable")
            .id()
        );
    }

    #[test]
    fn resume_refuses_a_missing_tree_leaf_before_admitting_a_child() {
        let (project, root, report_activation, _, input_tree) =
            interrupted_linear_before_report_waking();
        let content = ContentStore::new(
            LocalObjectStore::create(project.path())
                .expect("the interrupted project's object store opens"),
        );
        let tree = content
            .load_tree(&input_tree)
            .expect("the producer's recorded tree remains present");
        let [entry] = tree.entries() else {
            panic!("the producer fixture yields one file in its tree");
        };
        assert_eq!(entry.kind(), TreeEntryKind::File);
        let missing = *entry.child();
        assert_eq!(missing.domain(), giwri_domain::DigestDomain::FileContent);

        let object = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store/objects")
            .join(giwri_store::physical_identity(&missing).as_str());
        assert!(object.starts_with(project.path()));
        fs::remove_file(&object).expect("only the referenced Tree leaf is removed");
        assert!(content.load_tree(&input_tree).is_ok());
        assert!(content.load(&missing).is_err());

        let continuations_before = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let wakings_before = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(continuations_before.len(), 1);
        assert_eq!(wakings_before.len(), 1, "only the producer has a Waking");

        let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect_err("missing immutable leaf content prevents safe resume");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(
            error.to_string().contains("required immutable value"),
            "{error}"
        );
        assert!(error.to_string().contains("unavailable"));
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            continuations_before.len(),
            "the refusal happens before child continuation admission"
        );
        let wakings_after = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(
            wakings_after.len(),
            wakings_before.len(),
            "resume does not replay the producer or authorize the pending consumer"
        );
        assert!(
            wakings_after
                .iter()
                .all(|waking| waking.activation() != report_activation),
            "the pending consumer still has no Waking"
        );
    }

    #[test]
    fn resume_validates_a_shared_file_digest_once_across_distinct_tree_paths() {
        let ritual = LINEAR
            .replace(
                "echo hi > dist/out.txt",
                "echo hi > dist/out.txt && cp dist/out.txt dist/copy.txt",
            )
            .replace(
                "cat in/out.txt > out/report.txt",
                "cmp in/out.txt in/copy.txt && cat in/out.txt > out/report.txt",
            );
        let (project, root, report_activation, input_set, input_tree) =
            interrupted_linear_before_report_waking_with(&ritual);
        let content = ContentStore::new(
            LocalObjectStore::create(project.path())
                .expect("the interrupted project's object store opens"),
        );
        let tree = content
            .load_tree(&input_tree)
            .expect("the producer's recorded output tree remains present");
        let [left, right] = tree.entries() else {
            panic!("the producer's output tree has two distinct file paths");
        };
        assert_ne!(left.name(), right.name());
        assert_eq!(left.kind(), TreeEntryKind::File);
        assert_eq!(right.kind(), TreeEntryKind::File);
        assert_eq!(left.child(), right.child());
        assert_eq!(
            content
                .load(left.child())
                .expect("the shared file value is available"),
            b"hi\n"
        );

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume walks the duplicate tree content only once");
        assert!(sound, "{resumed:?}");
        assert_eq!(disposition_of(&resumed, "report"), "resolved");

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let build_activation = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
            .expect("the settled producer Activation remains recorded")
            .activation_id();
        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(
            wakings
                .iter()
                .filter(|waking| waking.activation() == build_activation)
                .count(),
            1,
            "the settled producer is not replayed"
        );
        let report_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.activation() == report_activation)
            .collect();
        assert_eq!(report_wakings.len(), 1, "the consumer runs once");
        assert_eq!(report_wakings[0].resolved_input_set(), input_set);
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            2,
            "resume admits one child continuation"
        );
    }

    fn resume_pinned_record_counts(project: &Path) -> (usize, usize, usize, usize) {
        (
            recorded(
                project,
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            )
            .len(),
            recorded(
                project,
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .len(),
            recorded(project, RecordKind::Capture, CaptureRecord::decode).len(),
            recorded(project, RecordKind::Waking, giwri_engine::Waking::decode).len(),
        )
    }

    fn resume_registry_snapshot(project: &Path) -> Vec<giwri_store::RegisteredRecord> {
        let (content, index) =
            open_content_substrate(project, &DurabilityObservation::unobserved())
                .expect("the content substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content,
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let mut admissions = registry
            .enumerate(None)
            .expect("the full admission snapshot reads");
        admissions.sort_by_key(|admission| admission.id().to_string());
        admissions
    }

    #[test]
    fn resume_refuses_missing_pinned_graph_instance_dependencies() {
        for missing_pin in [
            "admission_capture_tree",
            "definition_text",
            "effective_configuration",
        ] {
            let project = project();
            let path = write_ritual(project.path(), LINEAR);
            let (payload, sound) =
                run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
                    .expect("the initial GraphInstance completes before store damage");
            assert!(sound, "{payload:?}");
            assert_eq!(payload.visits.len(), 2);
            assert!(
                payload
                    .visits
                    .iter()
                    .all(|visit| visit.disposition == "resolved"),
                "{payload:?}"
            );

            let instances = recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            );
            let continuations = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            );
            let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
            let wakings = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            );
            assert_eq!(instances.len(), 1);
            assert_eq!(continuations.len(), 1);
            assert_eq!(wakings.len(), 2);
            let instance = &instances[0];
            let root = continuations
                .iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the completed run has its authentic root continuation");
            assert_eq!(root.graph_instance(), instance.id());
            let capture = captures
                .iter()
                .find(|capture| capture.id() == instance.admission_capture())
                .expect("the GraphInstance's admission Capture is recorded");
            assert_eq!(capture.tree(), instance.admission_tree());

            let missing = match missing_pin {
                "admission_capture_tree" => capture.tree(),
                "definition_text" => instance.definition_text(),
                "effective_configuration" => instance.effective_configuration(),
                _ => unreachable!("the test matrix lists only known pinned dependencies"),
            };
            let object = project
                .path()
                .join(
                    giwri_domain::EnginePrivateRoot::giwri_state()
                        .location()
                        .as_str(),
                )
                .join("store/objects")
                .join(giwri_store::physical_identity(&missing).as_str());
            assert!(object.starts_with(project.path()));
            assert!(
                object.is_file(),
                "the selected pinned object exists before damage"
            );

            let counts_before = resume_pinned_record_counts(project.path());
            fs::remove_file(&object).expect("only the selected pinned CAS object is removed");
            assert!(path.is_file(), "the live Ritual source remains available");
            assert!(project.path().join("giwri.toml").is_file());

            let error = run_resume_anchored(
                &held(project.path()),
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root continuation identity is typed"),
                &[],
                None,
                &mut Vec::new(),
            )
            .expect_err("resume refuses a missing immutable GraphInstance dependency");
            assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
            assert!(
                error.to_string().contains(&missing.to_string()),
                "{missing_pin} refusal identifies missing digest {missing}: {error}"
            );

            let counts_after = resume_pinned_record_counts(project.path());
            assert_eq!(
                counts_after, counts_before,
                "{missing_pin} refusal neither falls back nor admits a child or execution"
            );
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the interruption sweep verifies restored stdin identity, bytes, and resumed consumer execution together"
    )]
    fn resume_reuses_stdin_admitted_before_the_consumer_waking() {
        let mut interrupted = None;
        for nth in 1..64 {
            let project = project();
            let path = write_ritual(project.path(), STDIN_RITUAL);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(producer) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "produce")
            else {
                continue;
            };
            let Some(consumer) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "consume")
            else {
                continue;
            };
            let consumer_inputs: Vec<_> = recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .filter(|inputs| inputs.activation() == consumer.activation_id())
            .collect();
            let consumer_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == consumer.activation_id())
            .collect();
            let producer_has_result = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            )
            .iter()
            .any(|result| result.activation() == producer.activation_id());
            if let ([inputs], []) = (consumer_inputs.as_slice(), consumer_wakings.as_slice())
                && inputs.stdin().is_some()
                && producer_has_result
            {
                let stdin_value = inputs
                    .stdin()
                    .expect("the admitted consumer input set carries stdin")
                    .value()
                    .content();
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root id is typed"),
                    consumer.activation_id(),
                    inputs.id(),
                    stdin_value,
                ));
                break;
            }
        }
        let (project, root, consumer_activation, input_set, stdin_value) = interrupted
            .expect("a failpoint lands after consumer stdin admission and before its Waking");

        let (content, _) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the fixture content substrate opens");
        assert_eq!(
            content
                .load(&stdin_value)
                .expect("the admitted stdin value remains durable"),
            b"the declared value"
        );
        drop(content);

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("resume reuses the already durable stdin value");
        assert!(sound, "{resumed:?}");

        let consumer_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == consumer_activation)
        .collect();
        assert_eq!(
            consumer_inputs.len(),
            1,
            "resume does not resolve stdin again"
        );
        assert_eq!(consumer_inputs[0].id(), input_set);
        assert_eq!(
            consumer_inputs[0]
                .stdin()
                .expect("the same stdin selection remains recorded")
                .value()
                .content(),
            stdin_value
        );
        let consumer_waking = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .find(|waking| waking.activation() == consumer_activation)
        .expect("the resumed consumer is eventually authorized");
        assert_eq!(consumer_waking.resolved_input_set(), input_set);

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the resumed content substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let resolution = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ActivationResolution,
            giwri_engine::ActivationResolutionFacts::decode,
        )
        .expect("the recorded resolutions read")
        .into_iter()
        .find(|resolution| resolution.activation() == consumer_activation)
        .expect("the resumed consumer resolves");
        let admission = registry
            .lookup(resolution.id())
            .expect("the resolution identity lookup answers")
            .expect("the resolution is admitted");
        let resolution_bytes = content
            .load(&admission.digest())
            .expect("the resolution body remains durable");
        let echoed = giwri_engine::recorded_slot_values(&resolution_bytes)
            .expect("the resolution values decode")
            .into_iter()
            .find_map(|(name, digest)| (name.as_str() == "echoed").then_some(digest))
            .expect("the consumer captures its standard output");
        assert_eq!(
            content
                .load(&echoed)
                .expect("the echoed value remains durable"),
            b"the declared value",
            "the resumed payload received the exact recorded stdin bytes"
        );
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "the retried stdin fixture verifies both attempt coordinates and byte-identical recorded input"
    )]
    fn resume_retries_a_stdin_waking_with_the_same_recorded_input_set_and_bytes() {
        let mut interrupted = None;
        for nth in 1..64 {
            let project = project();
            let path = write_ritual(project.path(), STDIN_RITUAL);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let result = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                &default_workspace_root(),
                &mut Vec::new(),
            );
            if result.is_ok() {
                continue;
            }

            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            let Some(producer) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "produce")
            else {
                continue;
            };
            let Some(consumer) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "consume")
            else {
                continue;
            };
            let consumer_inputs: Vec<_> = recorded(
                project.path(),
                RecordKind::ResolvedInputSet,
                giwri_engine::ResolvedInputSet::decode,
            )
            .into_iter()
            .filter(|inputs| inputs.activation() == consumer.activation_id())
            .collect();
            let consumer_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == consumer.activation_id())
            .collect();
            let results = recorded(
                project.path(),
                RecordKind::WakingResult,
                giwri_engine::WakingResultFacts::decode,
            );
            let producer_has_result = results
                .iter()
                .any(|result| result.activation() == producer.activation_id());
            if let ([inputs], [waking]) = (consumer_inputs.as_slice(), consumer_wakings.as_slice())
                && let Some(stdin) = inputs.stdin()
                && waking.resolved_input_set() == inputs.id()
                && producer_has_result
                && results
                    .iter()
                    .all(|result| result.waking() != waking.waking())
            {
                let root = recorded(
                    project.path(),
                    RecordKind::ExecutionContinuation,
                    ExecutionContinuationRecord::decode,
                )
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
                .expect("the interrupted instance admitted its root continuation");
                interrupted = Some((
                    project,
                    ExecutionContinuationId::from_uuid(root.id().as_uuid())
                        .expect("the root identity is typed"),
                    consumer.activation_id(),
                    inputs.id(),
                    stdin.value().content(),
                    waking.waking(),
                ));
                break;
            }
        }
        let (project, root, consumer_activation, input_set, stdin_value, prior_waking) =
            interrupted.expect("a failpoint lands after the consumer Waking but before its result");

        let (content, _) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the interrupted content substrate opens");
        assert_eq!(
            content
                .load(&stdin_value)
                .expect("the recorded stdin value remains durable"),
            b"the declared value"
        );
        drop(content);

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
                .expect("the private safe Waking is retried from its recorded input set");
        assert!(sound, "the retried consumer resolves: {resumed:?}");
        assert_eq!(disposition_of(&resumed, "consume"), "resolved");

        let consumer_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == consumer_activation)
        .collect();
        assert_eq!(consumer_inputs.len(), 1, "resume does not re-resolve stdin");
        let resolved_stdin = consumer_inputs[0]
            .stdin()
            .expect("the same stdin selection remains recorded");
        assert_eq!(consumer_inputs[0].id(), input_set);
        assert_eq!(resolved_stdin.value().content(), stdin_value);

        let consumer_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == consumer_activation)
        .collect();
        assert_eq!(consumer_wakings.len(), 2);
        assert!(
            consumer_wakings
                .iter()
                .all(|waking| waking.resolved_input_set() == input_set)
        );
        let retry = consumer_wakings
            .iter()
            .find(|waking| waking.waking() != prior_waking)
            .expect("resume records the consumer retry");
        assert_eq!(retry.coordinates().ordinal(), 1);
        assert_eq!(retry.coordinates().previous(), Some(prior_waking));

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the resumed content substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let resolution = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ActivationResolution,
            giwri_engine::ActivationResolutionFacts::decode,
        )
        .expect("the recorded resolutions read")
        .into_iter()
        .find(|resolution| resolution.activation() == consumer_activation)
        .expect("the resumed consumer resolves");
        let admission = registry
            .lookup(resolution.id())
            .expect("the resolution identity lookup answers")
            .expect("the resolution is admitted");
        let resolution_bytes = content
            .load(&admission.digest())
            .expect("the resolution body remains durable");
        let echoed = giwri_engine::recorded_slot_values(&resolution_bytes)
            .expect("the resolution values decode")
            .into_iter()
            .find_map(|(name, digest)| (name.as_str() == "echoed").then_some(digest))
            .expect("the consumer captures its standard output");
        assert_eq!(
            content
                .load(&echoed)
                .expect("the retried output remains durable"),
            b"the declared value",
            "the retried consumer received the exact bytes named by its retained input set"
        );
    }

    fn disposition_of<'a>(payload: &'a AwakenPayload, summon: &str) -> &'a str {
        payload
            .visits
            .iter()
            .find(|visit| visit.summon == summon)
            .map_or("<never visited>", |visit| visit.disposition.as_str())
    }

    /// Every record of one family this project recorded, read back through the
    /// decoder that sits beside its encoder.
    fn recorded<T>(
        project: &Path,
        kind: RecordKind,
        decode: impl Fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
    ) -> Vec<T> {
        let (content, index) =
            open_content_substrate(project, &DurabilityObservation::unobserved())
                .expect("the substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        recorded_family(content.as_ref(), &registry, kind, decode).expect("the family reads")
    }

    #[test]
    fn a_successful_awaken_admits_one_pinned_graph_root_and_activation_chain() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let (payload, sound) = awaken(&project, LINEAR);
        assert!(sound, "{payload:?}");

        let instances = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        );
        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);

        assert_eq!(instances.len(), 1);
        assert_eq!(continuations.len(), 1);
        assert_eq!(activations.len(), payload.visits.len());
        let instance = &instances[0];
        let continuation = &continuations[0];
        assert_eq!(continuation.graph_instance(), instance.id());
        assert_eq!(continuation.parent(), None);
        assert_eq!(continuation.frontier(), None);
        assert_eq!(instance.admission_capture(), captures[0].id());
        assert_eq!(instance.admission_tree(), captures[0].tree());
        assert!(matches!(
            captures[0].authority().invocation(),
            giwri_domain::InvocationCause::InstanceAdmission { .. }
        ));
        assert!(matches!(
            instance.source(),
            GraphInstanceSource::ProjectRelative {
                path,
                captured_kind: Some(TreeEntryKind::File),
                captured_value: Some(_),
                matches_loaded_text: Some(true),
            } if path.as_str() == "r.toml"
        ));
        assert!(
            activations
                .iter()
                .all(|activation| activation.continuation() == continuation.id())
        );
        let mut activation_ids: Vec<_> = activations.iter().map(ActivationRecord::id).collect();
        activation_ids.sort_by_key(ToString::to_string);
        activation_ids.dedup();
        assert_eq!(activation_ids.len(), activations.len());

        let (content, _index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the substrate opens");
        assert_eq!(
            content.load(&instance.definition_text()).unwrap(),
            fs::read(path).unwrap()
        );
        let configuration = content.load(&instance.effective_configuration()).unwrap();
        assert!(
            !String::from_utf8(configuration)
                .unwrap()
                .contains(project.path().to_str().unwrap())
        );
    }

    #[test]
    fn interrupted_run_root_admission_exposes_neither_root_record() {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            2,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &std::env::temp_dir(),
            &mut Vec::new(),
        );
        assert!(result.is_err(), "the second transaction is root admission");
        assert!(
            recorded::<GraphInstanceRecord>(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            )
            .is_empty()
        );
        assert!(
            recorded::<ExecutionContinuationRecord>(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .is_empty()
        );
        assert!(
            recorded::<ActivationRecord>(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            )
            .is_empty()
        );
        assert_eq!(
            recorded::<CaptureRecord>(project.path(), RecordKind::Capture, CaptureRecord::decode)
                .len(),
            1,
            "the already-finalized admission Capture is independent of atomic root admission"
        );
    }

    /// The Activation a boundary-caused record names, and the continuation it
    /// ran under.
    fn caused_by(authority: &giwri_domain::AuthorityContext) -> Option<(String, String)> {
        match authority.invocation() {
            InvocationCause::Boundary {
                continuation,
                activation,
            } => Some((continuation.to_string(), activation.to_string())),
            InvocationCause::Direct { .. }
            | InvocationCause::InstanceAdmission { .. }
            | InvocationCause::Workflow { .. } => None,
        }
    }

    fn incoming(project: &Project, bytes: &[u8]) {
        let directory = project.path().join("incoming");
        if !directory.exists() {
            fs::create_dir(&directory).expect("the fixture directory");
        }
        fs::write(directory.join("note.txt"), bytes).expect("the fixture is written");
    }

    /// §4: a Capture Summon performs a fresh observation for every Activation,
    /// because observing current mutable state is the operation's purpose. Two
    /// Activations over a mutated project are two distinct observations of two
    /// distinct trees; over an unmutated one they are two distinct observations
    /// that converge on one content identity.
    #[test]
    fn each_capture_activation_observes_the_project_as_it_stands_now() {
        let project = project();
        incoming(&project, b"first\n");
        let (first, sound) = awaken(&project, CAPTURES);
        assert!(sound, "{first:?}");
        assert_eq!(disposition_of(&first, "observe"), "resolved");
        assert_eq!(disposition_of(&first, "report"), "resolved");

        incoming(&project, b"second\n");
        let (second, sound) = awaken(&project, CAPTURES);
        assert!(sound, "{second:?}");

        let boundary: Vec<CaptureRecord> =
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
                .into_iter()
                .filter(|record| caused_by(record.authority()).is_some())
                .collect();
        assert_eq!(boundary.len(), 2, "one fresh observation per Activation");
        assert_ne!(
            boundary[0].tree(),
            boundary[1].tree(),
            "the mutated project was observed as it stood, twice"
        );
        assert_ne!(
            boundary[0].observation(),
            boundary[1].observation(),
            "and each observation is its own historical fact"
        );

        // Unchanged bytes converge on one content identity while staying two
        // observations: an observation is not its content.
        let (third, _) = awaken(&project, CAPTURES);
        assert_eq!(disposition_of(&third, "observe"), "resolved");
        let converged: Vec<CaptureRecord> =
            recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
                .into_iter()
                .filter(|record| caused_by(record.authority()).is_some())
                .collect();
        assert_eq!(converged.len(), 3);
        assert_eq!(converged[1].tree(), converged[2].tree());
        assert_ne!(converged[1].observation(), converged[2].observation());
    }

    /// §8: the observation records the boundary Activation as its immediate
    /// cause and the executor that physically performed it — never a Waking,
    /// which no boundary Activation has.
    #[test]
    fn a_boundary_capture_records_its_activation_and_executor() {
        let project = project();
        incoming(&project, b"note\n");
        let (payload, sound) = awaken(&project, CAPTURES);
        assert!(sound, "{payload:?}");

        let records = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
        let admission: Vec<&CaptureRecord> = records
            .iter()
            .filter(|record| caused_by(record.authority()).is_none())
            .collect();
        assert_eq!(
            admission.len(),
            1,
            "one admission Capture is linked to the run root"
        );
        assert!(matches!(
            admission[0].authority().invocation(),
            giwri_domain::InvocationCause::InstanceAdmission {
                interface: giwri_domain::Interface::Cli
            }
        ));
        assert!(admission[0].authority().executor().is_some());

        let boundary: Vec<&CaptureRecord> = records
            .iter()
            .filter(|record| caused_by(record.authority()).is_some())
            .collect();
        assert_eq!(boundary.len(), 1);
        let (continuation, activation) =
            caused_by(boundary[0].authority()).expect("a boundary cause");
        assert!(!continuation.is_empty() && !activation.is_empty());
        assert!(
            boundary[0].authority().executor().is_some(),
            "the executor that performed the crossing is recorded"
        );

        // No Waking exists for a boundary Activation, and none was created.
        assert!(
            !render_summary(&payload).contains("not resolved"),
            "{payload:?}"
        );
    }

    /// §3: a selection may only ever refine the project grant. A widening
    /// `source` is refused at the located seam before the filesystem is
    /// touched at all, and the Activation terminalizes `execution_failed`.
    #[test]
    fn a_widening_capture_selection_is_refused_before_anything_is_observed() {
        let project = project();
        fs::write(
            project.path().join("giwri.toml"),
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"allowed/\"]\n",
        )
        .expect("the fixture configuration is written");
        fs::create_dir(project.path().join("allowed")).expect("the fixture directory");
        fs::write(project.path().join("allowed/kept.txt"), b"kept\n").expect("written");
        // The widening source is never even read, so it need not exist.

        let (payload, sound) = awaken(
            &project,
            &CAPTURES.replace("source = \"incoming/\"", "source = \"elsewhere/\""),
        );
        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
        assert_eq!(
            disposition_of(&payload, "report"),
            "skipped",
            "a Capture that did not resolve routes no value to its successor"
        );
        assert!(
            !project.path().join("elsewhere").exists(),
            "the refused selection touched no filesystem"
        );

        let boundary = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
            .into_iter()
            .filter(|record| caused_by(record.authority()).is_some())
            .count();
        assert_eq!(boundary, 0, "a refused Capture recorded no observation");
    }

    /// §4: the Summon produces one slot "matching the captured source kind".
    /// An engine-side Capture observes a subtree and produces a tree, so a
    /// `file` slot names a value the crossing cannot truthfully produce.
    #[test]
    fn a_capture_slot_that_does_not_match_the_observed_kind_fails_the_activation() {
        let project = project();
        incoming(&project, b"note\n");
        let (payload, sound) = awaken(&project, CAPTURES_A_FILE);
        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
        let visit = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "observe")
            .expect("the Activation was visited");
        assert!(
            visit
                .diagnostic
                .as_ref()
                .is_some_and(|reason| reason.contains("does not match the declared 'file' slot")),
            "{visit:?}"
        );
    }

    /// A sandbox is arranged for the payloads this invocation can reach, and
    /// for no others.
    ///
    /// Helper resolution can probe the host and can fail, so an invocation that
    /// launches nothing must never be made to depend on it. Boundary crossings
    /// launch nothing, and an entry the invocation did not select is not this
    /// invocation's concern however ordinary its command is.
    #[test]
    fn a_sandbox_is_arranged_only_for_the_payloads_this_invocation_can_reach() {
        let forked = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"observe\", \"build\"]\n\n",
            "[ritual.summon.observe]\n",
            "capture = { source = \"incoming/\" }\n",
            "slots.snapshot = { kind = \"tree\" }\n\n",
            "[ritual.summon.build]\ncommand = [\"make\"]\n",
            "slots.out = { path = \"/dist\", kind = \"tree\" }\n\n",
            "[ritual.summon.package]\ncommand = [\"pack\"]\n",
            "input = [{ from = \"build.out\", target = \"/dist\", access = \"read\" }]\n",
        );
        let ritual = giwri_grammar::RitualDocument::parse(forked)
            .expect("the fixture parses")
            .ritual;
        let graph = giwri_ritual::ValidatedRitual::validate(ritual).expect("it validates");
        let entry = |value: &str| {
            std::collections::BTreeSet::from([Name::new(value).expect("a canonical name")])
        };

        assert!(
            !launches_a_payload(&graph, &entry("observe")),
            "a boundary-only selection launches nothing, whatever the other branch declares"
        );
        assert!(
            launches_a_payload(&graph, &entry("build")),
            "and the branch that does declare commands still arranges one"
        );
        assert!(
            !launches_a_payload(&graph, &std::collections::BTreeSet::new()),
            "an invocation this Ritual will refuse for want of a selection reaches nothing"
        );
    }

    /// A `source` naming a symbolic link is refused by kind rather than
    /// resolved through, while a `source` naming a regular file is the
    /// single-entry tree that file selects.
    ///
    /// The authored surface accepts every spelling — a `CapturePattern` is a
    /// path scope, and refinement is lexical — so what a source names is only
    /// decided where the filesystem is actually consulted. §4 of the boundary
    /// semantics has a Capture Summon produce a tree or a file matching the
    /// source kind, so a directory and a regular file are both sources with a
    /// value, and a link has none: honouring an alias would let path spelling,
    /// rather than the project grant, decide which content leaves the project.
    #[test]
    fn a_capture_source_is_read_by_kind_and_never_through_an_alias() {
        // A symbolic link at the source, aimed at a perfectly ordinary
        // directory: it is refused for being a link, not for where it points.
        let link = project();
        fs::create_dir(link.path().join("real")).expect("the fixture directory");
        fs::write(link.path().join("real/note.txt"), b"note\n").expect("written");
        std::os::unix::fs::symlink("real", link.path().join("incoming")).expect("the fixture link");
        let (payload, sound) = awaken(&link, CAPTURES);
        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
        let visit = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "observe")
            .expect("the Activation was visited");
        assert!(
            visit.diagnostic.as_ref().is_some_and(|reason| reason
                .contains("is a symlink and an explicit Capture source names a directory")),
            "{visit:?}"
        );
        let boundary = recorded(link.path(), RecordKind::Capture, CaptureRecord::decode)
            .into_iter()
            .filter(|record| caused_by(record.authority()).is_some())
            .count();
        assert_eq!(boundary, 0, "an alias observed nothing");

        // A regular file at the source is observed as the one-entry tree it
        // selects, so the crossing resolves rather than refusing.
        let file = project();
        fs::write(file.path().join("incoming"), b"not a directory\n").expect("the fixture file");
        let (payload, _) = awaken(&file, CAPTURES);
        assert_eq!(
            disposition_of(&payload, "observe"),
            "resolved",
            "{payload:?}"
        );
    }

    /// A Publish routed from a producer that never produced anything is a
    /// recorded boundary failure, not a crash.
    ///
    /// The graph is entirely valid: `publish.from` names a declared file-or-tree
    /// slot of a declared Summon, which is the whole of what static validation
    /// can prove about it. What it cannot prove is that the producer *resolved*,
    /// and a routing policy is free to activate a successor for any disposition
    /// its producer reached — so `policy.execution_failed = ["release"]` is an
    /// ordinary authored choice that hands the Publish a slot with no value
    /// behind it. Both producer kinds reach it: a command that exits non-zero,
    /// and a Capture that refuses its source.
    const FAILED_PRODUCER_NO_VALUE_PUBLISH: &str = concat!(
        "giwri_schema = \"0.5.0\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"exit 3\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.execution_failed = [\"release\"]\n\n",
        "[ritual.summon.release]\n",
        "publish = { from = \"build.artifacts\", destination = \"released/\" }\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
    );

    #[test]
    fn a_publish_routed_from_a_producer_that_produced_nothing_records_a_boundary_failure() {
        let refusing_capture = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"observe\"]\n\n",
            "[ritual.summon.observe]\n",
            "capture = { source = \"incoming/\" }\n",
            "slots.snapshot = { kind = \"file\" }\n",
            "policy.execution_failed = [\"release\"]\n\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"observe.snapshot\", destination = \"released/\" }\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        );

        for (producer, text) in [
            ("build", FAILED_PRODUCER_NO_VALUE_PUBLISH),
            ("observe", refusing_capture),
        ] {
            let project = project();
            let (payload, sound) = awaken(&project, text);
            assert!(!sound, "{payload:?}");
            assert_eq!(disposition_of(&payload, producer), "execution_failed");
            assert_eq!(
                disposition_of(&payload, "release"),
                "execution_failed",
                "{payload:?}"
            );

            let visit = payload
                .visits
                .iter()
                .find(|visit| visit.summon == "release")
                .expect("the Publish Activation was visited");
            assert!(
                visit
                    .diagnostic
                    .as_ref()
                    .is_some_and(|reason| reason.contains("has no value to route")),
                "{visit:?}"
            );

            // The refusal is durable, not merely rendered: the crossing recorded
            // its own boundary failure detail beside the terminal disposition.
            let details = recorded(
                project.path(),
                RecordKind::BoundaryFailure,
                giwri_engine::BoundaryFailure::decode,
            );
            assert!(
                details
                    .iter()
                    .any(|detail| detail.refusal().contains("has no value to route")),
                "{details:?}"
            );
            assert!(
                !project.path().join("released").exists(),
                "a Publish with no value to publish established something"
            );
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "this interruption fixture proves BoundaryFailure ownership survives selected-branch reconstruction and does not replay either completed cause"
    )]
    fn resume_keeps_a_boundary_failure_in_its_cause_owned_root_segment() {
        let workspace = TempDir::new().expect("a temporary invocation workspace");
        let mut interrupted = None;

        // The pair is one atomic boundary terminal transaction; the next
        // registry admission is the routed `diagnose` Activation. Sweep the
        // transaction ordinal, then select the exact durable state by decoding
        // its record families rather than depending on that incidental count.
        for nth in 1..40 {
            let project = project();
            let path = write_ritual(project.path(), FAILED_PRODUCER_NO_VALUE_PUBLISH);
            let observer = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let attempt = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(observer),
                workspace.path(),
                &mut Vec::new(),
            );
            if attempt.is_ok() {
                continue;
            }

            let instances = recorded(
                project.path(),
                RecordKind::GraphInstance,
                GraphInstanceRecord::decode,
            );
            let continuations = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            );
            let activations = recorded(
                project.path(),
                RecordKind::Activation,
                ActivationRecord::decode,
            );
            if instances.len() != 1
                || continuations.len() != 1
                || continuations[0].parent().is_some()
                || activations.len() != 2
                || activations
                    .iter()
                    .any(|activation| activation.summon().as_str() == "diagnose")
            {
                continue;
            }
            let root = &continuations[0];
            let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
                .expect("the interrupted instance has a typed root continuation");
            let instance_id = instances[0].id();
            let Some(build) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "build")
            else {
                continue;
            };
            let Some(release) = activations
                .iter()
                .find(|activation| activation.summon().as_str() == "release")
            else {
                continue;
            };
            if root.graph_instance() != instance_id
                || build.continuation() != root.id()
                || release.continuation() != root.id()
            {
                continue;
            }

            let failures = recorded(
                project.path(),
                RecordKind::BoundaryFailure,
                BoundaryFailure::decode,
            );
            let Some(failure) = failures
                .iter()
                .find(|failure| failure.activation() == release.activation_id())
            else {
                continue;
            };
            if failures.len() != 1
                || failure.crossing() != BoundaryCrossing::Publish
                || !failure.refusal().contains("has no value to route")
            {
                continue;
            }
            let authority_matches = matches!(
                failure.authority().invocation(),
                InvocationCause::Boundary {
                    continuation,
                    activation,
                } if *continuation == root_id && *activation == release.activation_id()
            );
            if !authority_matches {
                continue;
            }

            let terminals = recorded(
                project.path(),
                RecordKind::TerminalDisposition,
                TerminalDisposition::decode,
            );
            let release_terminals: Vec<_> = terminals
                .iter()
                .filter(|terminal| terminal.activation() == release.activation_id())
                .collect();
            if release_terminals.len() != 1 {
                continue;
            }
            let terminal = release_terminals[0];
            if terminal.disposition() != Disposition::ExecutionFailed
                || terminal.continuation() != Some(root_id)
            {
                continue;
            }

            let build_wakings: Vec<_> = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == build.activation_id())
            .map(|waking| waking.waking())
            .collect();
            if build_wakings.len() != 1 {
                continue;
            }
            let release_wakings = recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            );
            if release_wakings
                .iter()
                .any(|waking| waking.activation() == release.activation_id())
            {
                continue;
            }

            interrupted = Some((
                project,
                root_id,
                root.id(),
                instance_id,
                build.activation_id(),
                release.activation_id(),
                build_wakings,
                failure.id(),
                terminal.id(),
            ));
            break;
        }

        let (
            project,
            root_id,
            root_record,
            instance_id,
            build_activation,
            release_activation,
            build_wakings_before,
            boundary_failure_id,
            release_terminal_id,
        ) = interrupted.expect(
            "a registry interruption leaves the boundary failure pair before diagnose admission",
        );

        let (resumed, sound) =
            run_resume_anchored(&held(project.path()), root_id, &[], None, &mut Vec::new())
                .expect("resume reconstructs the root-owned BoundaryFailure and routes diagnose");
        assert!(
            !sound,
            "the prior build and release failures remain terminal: {resumed:?}"
        );
        assert_eq!(disposition_of(&resumed, "build"), "execution_failed");
        assert_eq!(disposition_of(&resumed, "release"), "execution_failed");
        assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");
        assert_eq!(
            resumed.resume.as_ref().map(|report| report.no_work),
            Some(false),
            "the missing diagnosis is eligible work"
        );
        assert!(
            resumed
                .resume
                .as_ref()
                .and_then(|report| report.child.as_ref())
                .is_some(),
            "continuing the pending route admits a child continuation"
        );

        let build_wakings_after: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == build_activation)
        .map(|waking| waking.waking())
        .collect();
        assert_eq!(build_wakings_after, build_wakings_before);

        let failures_after = recorded(
            project.path(),
            RecordKind::BoundaryFailure,
            BoundaryFailure::decode,
        );
        assert_eq!(
            failures_after.len(),
            1,
            "the failed Publish is not crossed again"
        );
        assert_eq!(failures_after[0].id(), boundary_failure_id);
        let release_terminals_after = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
        )
        .into_iter()
        .filter(|terminal| terminal.activation() == release_activation)
        .collect::<Vec<_>>();
        assert_eq!(release_terminals_after.len(), 1);
        assert_eq!(release_terminals_after[0].id(), release_terminal_id);

        let activations_after = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let diagnoses: Vec<_> = activations_after
            .iter()
            .filter(|activation| activation.summon().as_str() == "diagnose")
            .collect();
        assert_eq!(diagnoses.len(), 1);
        let continuations_after = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let child = continuations_after
            .iter()
            .find(|continuation| continuation.parent() == Some(root_record))
            .expect("the resume child descends from the selected root");
        assert_eq!(child.graph_instance(), instance_id);
        assert_eq!(diagnoses[0].continuation(), child.id());
        let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid())
            .expect("the resumed child has a typed continuation identity");
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .into_iter()
            .filter(|waking| waking.activation() == diagnoses[0].activation_id())
            .count(),
            1,
            "diagnose executed exactly once in the child"
        );

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the resumed branch substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            child_id,
            &giwri_store::Promised::nothing(),
        )
        .expect("the resumed child branch reconstructs");
        let root_segment = branch
            .segments()
            .iter()
            .find(|segment| segment.continuation() == root_id)
            .expect("the original root remains an ancestor segment");
        assert!(root_segment.record_ids().contains(&boundary_failure_id));
        assert!(root_segment.record_ids().contains(&release_terminal_id));
    }

    /// §5: an absent destination is created safely, the attempt is recorded
    /// with the boundary Activation as its cause, and the Publish's terminal
    /// disposition routes ordinary control successors.
    #[test]
    fn a_publish_to_an_absent_destination_resolves_and_routes_its_successor() {
        let project = project();
        let (payload, sound) = awaken(&project, &publishes("released/"));
        assert!(sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "release"), "resolved");
        assert_eq!(disposition_of(&payload, "announce"), "resolved");
        assert_eq!(disposition_of(&payload, "diagnose"), "skipped");
        assert_eq!(
            fs::read(project.path().join("released/out.txt")).expect("published"),
            b"hi\n"
        );

        let attempts = recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        );
        assert_eq!(attempts.len(), 1);
        assert!(caused_by(attempts[0].authority()).is_some());
        assert!(attempts[0].authority().executor().is_some());
        assert_eq!(attempts[0].outcome().keyword(), "created");
    }

    /// §6: a collision established before any mutation is `execution_failed`
    /// with the destination unchanged — never `publish_ambiguous`, which
    /// claims uncertainty that does not exist here.
    #[test]
    fn an_established_collision_fails_the_activation_and_leaves_the_destination_alone() {
        let project = project();
        fs::create_dir(project.path().join("released")).expect("the fixture directory");
        fs::write(project.path().join("released/out.txt"), b"mine\n").expect("written");

        let (payload, sound) = awaken(&project, &publishes("released/"));
        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "release"), "execution_failed");
        assert_eq!(disposition_of(&payload, "diagnose"), "resolved");
        assert_eq!(disposition_of(&payload, "announce"), "skipped");
        assert_eq!(
            fs::read(project.path().join("released/out.txt")).expect("still there"),
            b"mine\n",
            "the destination is exactly as its owner left it"
        );

        let attempts = recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        );
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].outcome().keyword(), "refused_collision");
        assert!(attempts[0].outcome().created().is_empty());
    }

    /// §6 and invariants 20–22: an attempt refused after creation had begun is
    /// `publish_ambiguous`. Its progress is retained, its successors route, and
    /// no second Publish follows automatically — the graph layer refuses to
    /// author one at all.
    #[test]
    fn a_publish_stopped_mid_creation_is_ambiguous_and_keeps_its_progress() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let sealed = project.path().join("released");
        fs::create_dir(&sealed).expect("the fixture directory");
        // The pre-flight finds the destination free beneath a directory it
        // cannot write into, so the very first creation is refused after the
        // attempt has already begun.
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

        let (payload, sound) = awaken(&project, &publishes("released/inner/"));
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "release"), "publish_ambiguous");
        assert_eq!(
            disposition_of(&payload, "diagnose"),
            "resolved",
            "diagnosis, notification and review are ordinary successors"
        );

        let attempts = recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        );
        assert_eq!(attempts.len(), 1, "and no second Publish was attempted");
        assert_eq!(attempts[0].outcome().keyword(), "partial");
        assert!(attempts[0].outcome().refusal().is_some());
    }

    /// A Publish that never reached its destination at all — a bare-file
    /// source publishes exactly one file and synthesizes no parent — is
    /// `execution_failed`: the failure is established with no external
    /// mutation whatsoever, which is precisely the line §6 draws.
    #[test]
    fn a_publish_that_never_reached_its_destination_is_a_plain_failure() {
        let project = project();
        let ritual = concat!(
            "giwri_schema = \"0.5.0\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"echo hi > out/one.txt\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.only = { path = \"/out/one.txt\", kind = \"file\" }\n",
            "policy.resolved = [\"release\"]\n\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"build.only\", destination = \"absent/one.txt\" }\n",
        );
        let (payload, sound) = awaken(&project, ritual);
        assert!(!sound, "{payload:?}");
        assert_eq!(disposition_of(&payload, "release"), "execution_failed");
        let visit = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "release")
            .expect("the Publish was visited");
        assert!(
            visit
                .diagnostic
                .as_ref()
                .is_some_and(|reason| reason.contains("did not reach the destination")),
            "{visit:?}"
        );
        assert_eq!(
            visit.created,
            Some(0),
            "a crossing that reached nothing created nothing"
        );
        assert!(!project.path().join("absent").exists());
    }

    /// A Publish crossing composes its destination from the project root, so
    /// the root it composes from has to still be this project.
    ///
    /// The staging is the invocation's own: an earlier payload renames the
    /// project root out from under the run, exactly as a concurrent actor
    /// would, and the Publish that follows must refuse rather than create an
    /// immutable value inside whatever directory has come to stand at the name.
    /// Everything else about the invocation keeps working through the held
    /// descriptors — the terminal records of both Summons are still written
    /// beneath the project that moved — which is the point: the anchor is what
    /// lets the engine keep operating on the project it was given while
    /// refusing the one crossing that cannot be done by name.
    #[test]
    fn a_publish_whose_project_root_stopped_naming_it_is_refused_before_it_crosses() {
        let enclosing = TempDir::new().unwrap();
        let root = enclosing.path().join("live");
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("giwri.toml"),
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();

        let moved = enclosing.path().join("moved");
        let ritual = format!(
            concat!(
                "giwri_schema = \"0.5.0\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"ci\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\n",
                "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt && mv '{from}' '{to}'\"]\n",
                "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
                "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n",
                "policy.resolved = [\"release\"]\n\n",
                "[ritual.summon.release]\n",
                "publish = {{ from = \"build.artifacts\", destination = \"out/\" }}\n",
                "policy.execution_failed = [\"diagnose\"]\n\n",
                "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            ),
            from = root.display(),
            to = moved.display(),
        );
        let path = write_ritual(&root, &ritual);
        let (payload, sound) = run(&root, &path, &[], true, &[], None, &mut Vec::new())
            .expect("the engine infrastructure answers");

        assert!(!sound, "a refused crossing is not a sound invocation");
        assert_eq!(disposition_of(&payload, "build"), "resolved");
        assert_eq!(
            disposition_of(&payload, "release"),
            "execution_failed",
            "the crossing refuses rather than publishing by a name that moved: {payload:?}"
        );
        assert_eq!(
            disposition_of(&payload, "diagnose"),
            "resolved",
            "the refusal is an ordinary disposition the graph routes on"
        );
        assert!(
            !moved.join("out").exists(),
            "nothing was published into the directory the root became"
        );
        assert!(
            !enclosing.path().join("live").exists(),
            "the fixture really did move the root out from under the run"
        );
        drop(giwri_engine::discard_tree(&moved));
    }

    /// §18 and `docs/effect-ambiguity-and-retry-semantics.md`: a Publish that
    /// mutated the destination and could not record the attempt is not a
    /// failure that changed nothing. The mutation is real and no record of it
    /// exists, which is exactly the state `publish_ambiguous` names — so the
    /// crossing keeps the paths it established, says why the recording failed,
    /// and no later invocation is invited to replay it.
    #[test]
    fn a_publish_whose_attempt_cannot_be_recorded_is_ambiguous_and_keeps_its_progress() {
        let workspace = TempDir::new().expect("a temporary workspace");

        // Which registry transaction the attempt record occupies depends on
        // how many admissions the Wakings before it performed, so the fail
        // point is swept rather than guessed — each sweep against a project of
        // its own, because a destination mutated by an earlier sweep is no
        // longer the absent destination this specimen is about.
        let (project, payload, sound) = (1..40)
            .find_map(|nth| {
                let project = project();
                let path = write_ritual(project.path(), &publishes("released/"));
                let recorder = Arc::new(StopAtNthTransaction::new(
                    RegistryFailPoint::BeforeFinalizationBarrier,
                    nth,
                ));
                let (payload, sound) = run_observed(
                    &held(project.path()),
                    &path,
                    &[],
                    true,
                    &[],
                    None,
                    DurabilityObservation::by(recorder),
                    workspace.path(),
                    &mut Vec::new(),
                )
                .ok()?;
                (disposition_of(&payload, "release") == "publish_ambiguous")
                    .then_some((project, payload, sound))
            })
            .expect("an interruption reached the Publish attempt record");

        assert!(!sound, "{payload:?}");
        let visit = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "release")
            .expect("the Publish was visited");
        assert_eq!(
            visit.created,
            Some(2),
            "the paths the destination really did receive are carried out, not discarded"
        );
        assert!(
            visit
                .diagnostic
                .as_ref()
                .is_some_and(|reason| reason.contains("real and unrecorded")),
            "{visit:?}"
        );
        assert!(
            project.path().join("released/out.txt").exists(),
            "the external mutation the record could not describe still happened"
        );
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::PublishAttempt,
                PublishAttempt::decode,
            )
            .len(),
            0,
            "and nothing durable claims the attempt"
        );

        // What `why boundary` then has to work with: the durable failure
        // detail beside the terminal, naming the destination and every path
        // the crossing established before certainty was lost.
        let failures = recorded(
            project.path(),
            RecordKind::BoundaryFailure,
            BoundaryFailure::decode,
        );
        assert_eq!(failures.len(), 1);
        let failure = &failures[0];
        assert_eq!(failure.established().len(), 2, "{failure:?}");
        assert!(
            failure.refusal().contains("real and unrecorded"),
            "{failure:?}"
        );
    }

    /// The record path failing is not the disposition failing. A boundary
    /// Activation whose terminal disposition cannot be made durable is an
    /// engine fault, located at the Summon and coded for a machine.
    #[test]
    fn a_boundary_terminal_that_cannot_be_recorded_fails_the_invocation() {
        let project = project();
        let path = write_ritual(project.path(), &publishes("released/"));
        let workspace = TempDir::new().expect("a temporary workspace");

        // Two Wakings run before the Publish (`build`), each with its own
        // admissions; the terminal group of the boundary Activation is the
        // last registry transaction this run performs.
        let mut reached = None;
        for nth in 1..40 {
            let recorder = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let attempt = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(recorder),
                workspace.path(),
                &mut Vec::new(),
            );
            if let Err(error) = attempt
                && crate::error_code::code(&error) == "boundary_terminal_unrecorded"
            {
                reached = Some(error);
                break;
            }
        }
        let error = reached.expect("an interruption reached the boundary terminal group");
        assert!(
            error.to_string().contains("could not be recorded"),
            "{error}"
        );
    }

    /// The `--events` stream reports a boundary Activation under its own kind,
    /// with no Waking id and with the destination progress a consumer needs.
    /// Ordinary Waking terminals keep exactly the fields they already had.
    #[test]
    fn a_boundary_activation_reports_its_own_event_kind() {
        let project = project();
        let path = write_ritual(project.path(), &publishes("released/"));
        let mut buffer = Vec::new();
        let (payload, sound) = run(
            project.path(),
            &path,
            &[],
            true,
            &[],
            Some(&mut buffer),
            &mut Vec::new(),
        )
        .expect("the engine answers");
        assert!(sound, "{payload:?}");

        let lines: Vec<serde_json::Value> = String::from_utf8(buffer)
            .expect("UTF-8")
            .lines()
            .map(|line| serde_json::from_str(line).expect("one event per line"))
            .collect();
        let release = lines
            .iter()
            .find(|line| line["detail"]["summon"] == "release")
            .expect("the Publish reported");
        assert_eq!(release["kind"], "boundary_terminal");
        assert_eq!(release["detail"]["disposition"], "resolved");
        assert_eq!(release["detail"]["created"], 2);
        assert_eq!(release["detail"]["ambiguous"], false);
        assert!(release["detail"].get("waking").is_none());

        let build = lines
            .iter()
            .find(|line| line["detail"]["summon"] == "build")
            .expect("the command reported");
        assert_eq!(build["kind"], "waking_terminal");
        assert!(build["detail"].get("created").is_none());
        assert!(build["detail"].get("ambiguous").is_none());
    }

    /// The operator report distinguishes a boundary crossing from ordinary
    /// work: it carries the destination paths the crossing created, and an
    /// ambiguous Publish's summary says what the disposition actually means
    /// for the destination.
    #[test]
    fn the_report_renders_what_a_boundary_activation_did() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let (resolved, _) = awaken(&project, &publishes("released/"));
        let release = resolved
            .visits
            .iter()
            .find(|visit| visit.summon == "release")
            .expect("the Publish was visited");
        assert_eq!(
            release.created,
            Some(2),
            "the crossing reports what it brought into existence"
        );
        let build = resolved
            .visits
            .iter()
            .find(|visit| visit.summon == "build")
            .expect("the command was visited");
        assert_eq!(
            build.created, None,
            "ordinary work creates nothing outside its own private view"
        );
        assert!(render_summary(&resolved).starts_with("awakened: 3/3"));

        let unstable = super::tests::project();
        let sealed = unstable.path().join("released");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
        let (ambiguous, _) = awaken(&unstable, &publishes("released/inner/"));
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

        assert_eq!(disposition_of(&ambiguous, "release"), "publish_ambiguous");
        let summary = render_summary(&ambiguous);
        assert!(summary.contains("publish_ambiguous"), "{summary}");
        assert!(summary.contains("no automatic replay"), "{summary}");
        assert!(
            summary.contains("route diagnosis, Capture, notification, or review"),
            "{summary}"
        );
    }

    /// A boundary Activation mints no `ActivationResolution` — its `basis`
    /// names a Waking, and there is none — and creates no Waking of any kind.
    #[test]
    fn a_boundary_activation_creates_no_waking_and_no_activation_resolution() {
        let project = project();
        incoming(&project, b"note\n");
        let capture_only = CAPTURES
            .replace("policy.resolved = [\"report\"]\n", "")
            .split("[ritual.summon.report]")
            .next()
            .expect("the Capture half")
            .to_owned();
        let (payload, sound) = awaken(&project, &capture_only);
        assert!(sound, "{payload:?}");
        assert_eq!(payload.visits.len(), 1);

        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the substrate opens");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        for absent in [
            RecordKind::Waking,
            RecordKind::WakingResult,
            RecordKind::ActivationResolution,
        ] {
            assert!(
                registry.enumerate(Some(absent)).expect("reads").is_empty(),
                "a boundary Activation records no {absent}"
            );
        }
        assert!(
            registry
                .enumerate(Some(RecordKind::TerminalDisposition))
                .expect("reads")
                .is_empty(),
            "a resolved boundary Capture's observation is its own resolution fact"
        );
    }

    /// Every way one attempt can fail to produce an ordinary terminal record,
    /// located at the Summon it happened at. None of them is a workflow
    /// outcome, and each keeps the executor's own already-located rendering
    /// rather than paraphrasing it.
    #[test]
    fn every_execution_failure_is_located_at_the_summon_it_happened_at() {
        let name = giwri_grammar::Name::new("build").expect("a canonical name");
        // The one refusal this surface cannot construct directly is the
        // staging one, whose error type is the assembler's own; it is reached
        // through the assembler, which is where it is honest anyway.
        let staged = giwri_engine::assemble(
            &giwri_engine::ViewSpec::new([giwri_engine::BoundScope::inheriting(
                giwri_grammar::BindingKind::Read,
                giwri_grammar::ViewPath::new("/app").expect("an absolute view path"),
                giwri_engine::MaterializationSource::File {
                    content: giwri_domain::ContentDigest::compute(
                        giwri_domain::DigestDomain::FileContent,
                        b"nothing preserved this",
                    ),
                    executable: false,
                },
            )]),
            &giwri_store::ContentStore::new(
                giwri_store::LocalObjectStore::create(
                    tempfile::tempdir().expect("a temporary root").path(),
                )
                .expect("an object store"),
            ),
            &giwri_engine::MaterializationCache::under(
                tempfile::tempdir().expect("a temporary root").path(),
            ),
            &tempfile::tempdir()
                .expect("a temporary root")
                .path()
                .join("view"),
        )
        .expect_err("nothing preserved that value");
        let unreadable = giwri_engine::LookupFailure::Storage(giwri_store::StoreError::new(
            "the registry is unreachable",
            giwri_store::StoreErrorKind::UnreadableObjectStore("no such registry".to_owned()),
        ));
        let refused = giwri_engine::SubstitutionError::Group(
            giwri_engine::SubstitutionGroupError::NotASubstitution,
        );
        let cases = [
            (
                ExecutionFailure::Staging(Box::new(staged)),
                "execution_staging_failed",
            ),
            (
                ExecutionFailure::Lookup(Box::new(unreadable)),
                "execution_reuse_lookup_failed",
            ),
            (
                ExecutionFailure::Substitution(Box::new(refused)),
                "execution_substitution_failed",
            ),
            (
                ExecutionFailure::Unobserved {
                    waking: giwri_domain::WakingId::generate(),
                    cause: "the view could not be walked".into(),
                },
                "execution_unobserved",
            ),
        ];
        for (failure, code) in cases {
            let error = map_execution_failure(&name, &failure);
            assert_eq!(error.location(), "ritual.summon.build");
            assert_eq!(
                crate::error_code::code(&crate::cli_error::GiwriError::Exec(error)),
                code
            );
        }
    }
}
