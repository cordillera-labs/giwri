//! `giwri invoke <file> [--entry <name>]...`: parse, validate, and execute
//! a Ritual root document's declared entries against the project's shared
//! engine substrate.
//!
//! The consumer-declared driver (`consumer`) admits each Activation by the
//! consumer's own declared conditions over settled facts; this module holds
//! what that driver shares with `resume`: sandbox selection, invocation
//! arguments and secrets, and `GraphInstance` admission.
//!
//! # `GraphInstance` admission
//!
//! Before any entry Activation becomes eligible, this composition performs
//! the instance-admission Capture `docs/boundary-summon-semantics.md` §2
//! requires: exactly one Capture of the mutable project root under
//! `giwri.toml`'s `[capture]` envelope, pinned as `project.capture` for every
//! consumer in the instance. It is not triggered by the first consumer and
//! its timing cannot vary with scheduler order, because it happens before
//! any admission. If it cannot be completed and recorded, graph execution
//! does not begin — an instance-admission failure, not a failed hidden
//! Activation and not a Waking outcome.

use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::sandbox_warning_report::shadowed_helper_warning;
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    RecordId, RecordKind, TreeEntryKind,
};
use giwri_engine::{
    ArgumentDeclaration, EffectiveConfigurationSnapshot, ExecutionContinuationRecord,
    GraphInstanceRecord, GraphInstanceSource, ImmutableValue, InvocationValues, ProjectAnchor,
};
use giwri_grammar::{CapturePattern, Name, ProjectConfig, ReservedPaths};
use giwri_protocol::MachineWarning;
use giwri_sandbox::{
    HelperResolutionError, InstalledHelper, LinuxNamespaceSandbox, Sandbox, SandboxError,
    SandboxHandle, SandboxKind, SandboxSpec, Unsandboxed, installed_helper, probe,
};
use giwri_store::{
    ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore,
    PhysicalObjectStore, StoreResult,
};
use std::collections::BTreeMap;
use std::path::Path;

mod boundary_crossing;
mod report;
mod resume;

use boundary_crossing::{Crossed, Crossings};
mod consumer;

pub(crate) use consumer::consumer_branch_outcome;
pub(crate) use consumer::{
    PinnedRun, consumer_branch_overlay, path_key, pinned_definition, pinned_document,
};
#[allow(unused_imports)]
pub use report::AwakenVisit;
#[cfg(test)]
use report::disposition_keyword;
pub(crate) use report::render_graph_instance_outcome;
use report::summary_line;
pub use report::{AwakenPayload, GraphInstanceOutcomeReport, LeafOutcomeReport};
#[allow(unused_imports)]
pub use report::{
    ClaimantMiss, ClaimantReport, CycleProgress, LeafReport, OutcomeFrontier, OutcomeReport,
};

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
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_with_pool(
        anchored,
        continuation,
        secret,
        policy.max_in_flight(),
        warnings,
    )
}

pub(crate) fn run_resume_anchored_with_pool(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    max_in_flight: usize,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_with_scratch_policy(
        anchored,
        continuation,
        secret,
        max_in_flight,
        false,
        warnings,
    )
}

pub(crate) fn run_resume_anchored_with_scratch_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    max_in_flight: usize,
    retain_scratch_on_limit: bool,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    resume::run_resume_anchored_impl_with_policy(
        anchored,
        continuation,
        secret,
        max_in_flight,
        retain_scratch_on_limit,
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
    #[cfg(test)]
    PanicsOnLaunch,
}

impl Sandbox for AnySandbox {
    fn kind(&self) -> SandboxKind {
        match self {
            Self::Real(sandbox) => sandbox.kind(),
            Self::None(sandbox) => sandbox.kind(),
            #[cfg(test)]
            Self::PanicsOnLaunch => SandboxKind::Unsandboxed,
        }
    }

    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
        match self {
            Self::Real(sandbox) => sandbox.launch(spec),
            Self::None(sandbox) => sandbox.launch(spec),
            #[cfg(test)]
            Self::PanicsOnLaunch => panic!("simulated sandbox worker panic"),
        }
    }

    fn launch_stoppable(
        &self,
        spec: &SandboxSpec,
        stop: &giwri_sandbox::StopRequest,
    ) -> Result<SandboxHandle, SandboxError> {
        match self {
            Self::Real(sandbox) => sandbox.launch_stoppable(spec, stop),
            Self::None(sandbox) => sandbox.launch_stoppable(spec, stop),
            #[cfg(test)]
            Self::PanicsOnLaunch => self.launch(spec),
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

/// Runs `giwri invoke <path> [--entry ...]` and returns the rendered report
/// plus whether every attempted Activation resolved.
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
/// invocation would run under is unavailable, or the engine infrastructure
/// itself fails.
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
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_anchored(
        &crate::project_resolution::anchor_project(project_root)?,
        ritual_path,
        entry,
        unsandboxed,
        secret,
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
        warnings,
    )
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "this adapter implements the fallible history chooser contract"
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
        false,
        request,
        choose,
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
    retain_scratch_on_limit: bool,
    request: crate::history_association::AssociationRequest,
    choose: &mut dyn FnMut(
        &crate::history_association::AssociationQuestion,
    ) -> Result<crate::history_association::AssociationAnswer, String>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    run_observed_with_local_config_and_scratch_policy(
        anchored,
        ritual_path,
        entry,
        arguments,
        unsandboxed,
        secret,
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        warnings,
        &search,
        request,
        choose,
        max_in_flight,
        retain_scratch_on_limit,
    )
}

/// Runs `invoke` against an already-held project root with repeatable named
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
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let selections = arguments
        .iter()
        .map(|(name, value)| {
            let json = String::from_utf8_lossy(&value.to_canonical_bytes()).into_owned();
            format!("{}={json}", name.as_str())
        })
        .collect::<Vec<_>>();
    let mut choose = unlinked_association_answer;
    run_anchored_with_association_and_pool(
        anchored,
        ritual_path,
        entry,
        &selections,
        unsandboxed,
        secret,
        policy.max_in_flight(),
        false,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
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
    arguments: &BTreeMap<Name, giwri_grammar::ArgumentDefinition>,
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
    for (name, definition) in arguments {
        let declaration =
            ArgumentDeclaration::new(definition.shape.clone(), definition.default.clone())
                .expect("ValidatedRitual arguments have shape-compatible defaults");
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
/// to inject failures and crashes at the store's own durability boundaries
/// rather than at a second, parallel notion of "recorded"; the
/// second to exercise a workspace the engine cannot create, without
/// disturbing the shared system temporary directory every other test (and
/// every concurrently running `invoke` invocation) also uses.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn run_observed(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    unsandboxed: bool,
    secret: &[String],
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
        observation,
        workspace_root,
        warnings,
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        1,
    )
}

/// The `--entry` names an invocation selected, each a valid name.
fn parse_entry_selection(entry: &[String]) -> Result<std::collections::BTreeSet<Name>, GiwriError> {
    entry
        .iter()
        .map(|name| {
            giwri_grammar::Name::new(name).map_err(|error| {
                GiwriError::from(ExecError::new(
                    "--entry",
                    ExecErrorKind::InvalidEntryName(error.to_string()),
                ))
            })
        })
        .collect()
}

/// An entry selection the declared entries refuse, at `--entry`.
fn entry_selection_error(error: giwri_engine::EntrySelectionError) -> GiwriError {
    let kind = match error {
        giwri_engine::EntrySelectionError::UndeclaredEntry(name) => {
            ExecErrorKind::UndeclaredEntry(name.to_string())
        }
        giwri_engine::EntrySelectionError::NoEntrySelected(entries) => {
            ExecErrorKind::NoEntrySelected(entries.iter().map(ToString::to_string).collect())
        }
    };
    GiwriError::from(ExecError::new("--entry", kind))
}

/// The same run with the local configuration search supplied by the caller.
///
/// This is a value seam, not a second environment reader: production passes
/// the process search above, while a test can state a file without mutating
/// process-wide environment.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn run_observed_with_local_config(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    argument_selections: &[String],
    unsandboxed: bool,
    secret: &[String],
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
    run_observed_with_local_config_and_scratch_policy(
        anchored,
        ritual_path,
        entry,
        argument_selections,
        unsandboxed,
        secret,
        observation,
        workspace_root,
        warnings,
        local_config_search,
        association_request,
        choose_association,
        max_in_flight,
        false,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "This boundary explicitly carries invocation policy and the user-facing association callback through the run."
)]
fn run_observed_with_local_config_and_scratch_policy(
    anchored: &ProjectAnchor,
    ritual_path: &Path,
    entry: &[String],
    argument_selections: &[String],
    unsandboxed: bool,
    secret: &[String],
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
    retain_scratch_on_limit: bool,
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
    let config = crate::project_resolution::read_anchored_project(anchored)?;
    warnings.extend(crate::capture_warning_report::capture_warnings(&config));
    warnings.extend(crate::history_association::untracked_hint(
        anchored.path(),
        ritual_path,
        &config,
    ));
    secret_source(secret)?;
    // Read once per invocation, beside the configuration it is combined with.
    let local = crate::local_config::LocalConfig::read(local_config_search)?;
    let (unmapped, policy) = crate::local_config::resolve_unmapped_policy(&config, &local);
    let text = crate::document_loading::read_source(ritual_path)?;
    consumer::run(
        consumer::ConsumerInvocation {
            anchored,
            ritual_path,
            text,
            entry,
            argument_selections,
            unsandboxed,
            secret,
            observation,
            workspace_root,
            config: &config,
            policy: &policy,
            unmapped,
            association: association_request,
            choose_association,
            max_in_flight,
            retain_scratch_on_limit,
        },
        warnings,
    )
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

/// The human-readable summary of a completed `invoke` report.
#[must_use]
pub fn render_summary(payload: &AwakenPayload) -> String {
    summary_line(payload)
}

#[cfg(test)]
#[path = "awaken_command/test_support.rs"]
mod test_support;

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
