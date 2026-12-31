//! The Waking lifecycle: the one place a GIWRI process is allowed to start.
//!
//! `docs/control-execution-semantics.md` states the central law and the exact
//! ordering that follows from it:
//!
//! > **Record authority before action; preserve content before recording
//! > references.**
//!
//! ```text
//! resolve Activation inputs
//!         |
//!         +-- ResolvedInputSet (targets disjoint by validation)
//!                     |
//!              select the pinned Runtime definition
//!                     |
//!              obtain a successful RuntimeResolutionResult      <- R2/R3
//!                     |     (provider refusal stops here, before any Waking)
//!                     |
//!              compute the exact-reuse key and plan reuse
//!                     |
//!                     +-- hit -> ActivationResolution by substitution, no Waking
//!                     |
//!              reuse miss / physical execution required
//!                     |
//!              prepare and materialize private execution view
//!                     |
//!              record Waking, referencing that result           <- R6, §9.1
//!                     |
//!                     v
//!              resolve payload secrets under Waking authority   <- R5, §8.2
//!                     |
//!              construct the effective process environment      <- R4
//!                     |
//!              user process may be spawned
//!                     |
//!              observe, harvest, record terminal facts
//! ```
//!
//! > **No user process may be spawned before its Waking is durably
//! > authoritative.**
//!
//! [`execute`] implements that literally, and its shape is what enforces it
//! rather than its comments: the sandbox is not reached until
//! [`crate::record_waking`] has returned, and `record_waking` is handed nothing
//! it could start a process with. An engine-staging failure before that point
//! is not a half-created Waking — it is [`ExecutionFailure::Staging`], with no
//! Waking anywhere.
//!
//! # The window this deliberately does not close
//!
//! Between the durable Waking and the operating system creating a process there
//! is a crash window nothing transactional can close, because the far side of
//! it is not GIWRI's. The recorded state that results is *valid*:
//!
//! > **A recorded Waking without a `WakingResult` is potentially executed.**
//!
//! Nothing here ever converts that state into a known failure. When the engine
//! cannot observe the attempt — the view cannot be walked, a value cannot be
//! preserved — [`execute`] returns [`ExecutionFailure::Unobserved`], carrying
//! the [`WakingId`] whose outcome is now ambiguous, and records no terminal
//! fact. Synthesizing an `execution_failed` to make ordinary retry policy
//! applicable is exactly what the effect-ambiguity conformance forbids.
//!
//! It may, however, record a *diagnostic* one. Those error paths hold whatever
//! the stream readers drained, and dropping it would throw away the only thing
//! an operator has to look at. So a [`crate::StdioFragment`] is written beside
//! the absent terminal fact: annotation, never control, under an identity of
//! its own family that references the Waking rather than reusing its
//! identity. Nothing about ambiguity changes — recovery does not read it, and a
//! history without it resumes identically. A Waking lost to the engine's own
//! death records nothing at all, because there is nothing left to write with.
//!
//! # No Waking without a realization to run it in
//!
//! `docs/runtime-environment-and-secret-semantics.md` §9.1 requires every
//! Waking to record "the successful `RuntimeResolutionResult` whose local
//! realization it used". [`crate::Waking::new`] therefore *takes* that identity
//! rather than accepting an absence, so the refusal is structural: there is no
//! way to construct a Waking without one, on any path, and the provider step
//! below runs before anything is staged rather than only for the bootstrap
//! realization.
//!
//! # Two known ways not to launch
//!
//! Between the durable Waking and the payload there is now a second step that
//! can fail while the engine is watching: §8.2 puts payload-secret resolution
//! after Waking authorization and before launch. Both failures are **known** —
//! the engine observed that no payload started — so both record an ordinary
//! `WakingResult`, carrying [`AttemptOutcome::NeverLaunched`] with the
//! [`crate::PreLaunchFailure`] that says which one it was. `ambiguous_retry` is
//! not consulted for either: it governs a Waking with *no* result.
//!
//! # Why the executor, not the sandbox, owns the specification
//!
//! `giwri-sandbox` knows about namespaces and knows nothing about Wakings,
//! views, or records. Turning an assembled [`ExecutionView`] into a
//! [`SandboxSpec`] is therefore this module's work: it is where the binding
//! algebra's answer about writability, the Summon's declared capabilities, and
//! the effective ceiling all already are.

use crate::SettlementBinding;
use crate::activation::{ActivationPlan, ReuseOutcome, plan_reuse};
use crate::cache_mount::{CacheClaim, CacheOutcome, CacheReport, CacheStore};
use crate::exec_records::{
    ActivationFate, ActivationResolution, CaptureRetention, CleanupOutcome, EnvelopeSummary,
    EvidenceRetention, ExecutionRecordError, HarvestEvidenceError, HarvestedValue,
    ObtainedRuntimeReference, StdioFacts, StreamFact, UnpublishedCache, Waking, WakingAdmissions,
    WakingResult, harvest_evidence, publish_staged_result, publish_staged_terminal,
    record_terminal, record_waking, stage_terminal,
};
use crate::execution_view::{ExecutionView, ResolvedScope};
use crate::hermetic_provider::select_provider;
use crate::input_resolution::ResolvedInputSet;
use crate::materialization_cache::MaterializationCache;
use crate::member_arbitration::{SettlementArbitration, WakingAdmission};
use crate::process_environment::EffectiveEnvironment;
use crate::provider_history::ProviderHistory;
use crate::reuse_decision::{ReuseAnswer, ReuseDecision, SubstitutionError, record_substitution};
use crate::reuse_key::{KeyedInput, ReuseKeyBody};
use crate::reuse_lookup::{LookupFailure, Substitution, find_substitution};
use crate::runtime_realization::{RealizationIdentity, RuntimeRealization};
use crate::runtime_resolution::{
    ObtainedRuntime, ResolutionRequest, RuntimeResolutionError, resolve_runtime,
};
use crate::scratch_watchdog::{ScratchDirectory, ScratchVerdict, sweep};
use crate::secret_placement::{
    EphemeralCaptureDirectory, EphemeralSecretDirectory, PlacementBoundary, PlacementError,
};
use crate::secret_resolution::{
    DeliveryRefusal, InvocationSecretSource, ResolvedSecrets, SecretAuthority,
    SecretDeliveryProvenance, SecretProvenance, SecretResolutionFailure, SecretSource,
    deliver_secrets, deliver_secrets_into_sandbox, resolve_runtime_secrets,
};
use crate::settlement_staging::SettlementStaging;
use crate::slot_observation::SlotCandidate;
use crate::slot_observation::{
    SlotObservation, SlotObservationError, observe_slots, observe_stream_slot,
};
use crate::stdio_fragment::{StdioFragment, record_stdio_fragment};
use crate::terminal::{
    AttemptOutcome, DispositionDetail, PreLaunchFailure, SecretUnavailable,
    SecretUnavailableFromFailure, TerminalClassification, classify,
};
use crate::terminal_disposition::TerminalDisposition;
use crate::view_assembly::{AssemblyError, assemble, composed_envelope_scopes};
use giwri_domain::{
    CanonicalJson, ClockQuality, DigestDomain, ExecutorInstanceId, ObservationDuration,
    ObservationTimestamp, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{Disposition, Name, StreamName};
use giwri_ritual::EffectiveRuntime;
use giwri_sandbox::{
    CacheFallback, CacheMount, CaptureEndpoint, CaptureMode, CaptureRouting, CapturedBytes,
    DeliveredSecret, DrainedStreams, InputRouting, NetworkAuthority, OutputRouting,
    RuntimeProjection, Sandbox, SandboxHandle, SandboxKind, SandboxSpec, ScopeGrant,
    SecretDelivery as SandboxSecretDelivery, StopRequest, StreamCapture, Writability,
};
use giwri_store::{ContentStore, Finalized, PhysicalObjectStore, RecordRegistry};
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The grant an assembled view's resolved scope earns inside the sandbox.
///
/// The authority is read from the binding kind through `giwri-sandbox`'s own
/// [`Writability::of_binding`], which is the same algebra view assembly already
/// applied as permission bits. Two answers to *may this scope be written* would
/// be two answers too many.
#[must_use]
pub fn scope_grant(scope: &ResolvedScope) -> ScopeGrant {
    ScopeGrant::new(
        scope.view_path().clone(),
        scope.host_path().to_path_buf(),
        Writability::of_binding(scope.kind()),
    )
}

/// The per-scope companion variables this attempt's payload is told —
/// [`crate::process_environment::scope_path_variable`] per declared scope,
/// valued with the absolute path that scope has in the payload's own world —
/// or the ambiguity that makes them untellable.
///
/// Two authored view paths that mangle to one variable name would leave the
/// payload's anchor for one of them silently pointing at the other, so the
/// collision is a refusal naming both paths rather than an arbitrary winner.
fn scope_path_variables(
    view: &ExecutionView,
    sandboxed: bool,
) -> Result<Vec<(String, String)>, giwri_sandbox::SandboxError> {
    let mut named: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut variables = Vec::new();
    // A cache is told the same way a scope is: unsandboxed, its anchor is the
    // empty mount-point directory the payload writes into instead.
    let anchors = view
        .scopes()
        .iter()
        .map(|scope| (scope.view_path(), scope.host_path()))
        .chain(
            view.caches()
                .iter()
                .map(|cache| (cache.view_path(), cache.host_path())),
        );
    for (view_path, host_path) in anchors {
        let authored = view_path.to_authored();
        let variable = crate::process_environment::scope_path_variable(&authored);
        if let Some(earlier) = named.insert(variable.clone(), authored.clone()) {
            return Err(giwri_sandbox::SandboxError::Refused(format!(
                "scopes '{earlier}' and '{authored}' would share one companion variable \
                 '{variable}'; rename one so each scope keeps its own anchor",
            )));
        }
        let effective = if sandboxed {
            authored.clone()
        } else {
            host_path.display().to_string()
        };
        variables.push((authored, effective));
    }
    Ok(variables)
}

/// One cache binding's claim, or the cache's name and why it could not be
/// claimed.
type Claimed = Result<CacheClaim, (giwri_grammar::CacheName, String)>;

/// What a sandbox mounts at a Waking's cache paths: an overlay per claimed
/// cache, and the bare empty mount point for each cache that could not be.
#[derive(Debug, Default)]
struct CacheMounts {
    overlays: Vec<CacheMount>,
    unclaimed: Vec<ScopeGrant>,
}

/// Why an unsandboxed Waking's caches run empty and unpublished.
const UNSANDBOXED_CACHE: &str =
    "unsandboxed: no overlay can be mounted without a sandbox, so the cache ran empty";

/// What each of `claims` came to once its Waking ended with `outcome`, the
/// helper having reported `fallbacks`.
///
/// Only a Waking that exited — whatever its status — publishes: a status is
/// the tool's own verdict, and the tool owns its cache's validity. A timeout,
/// a signal, and a sandbox that never ran the payload all discard.
fn settle_caches(
    claims: Vec<Claimed>,
    outcome: &AttemptOutcome,
    fallbacks: &[CacheFallback],
) -> Vec<CacheReport> {
    claims
        .into_iter()
        .map(|claimed| {
            let claim = match claimed {
                Ok(claim) => claim,
                Err((name, reason)) => {
                    return CacheReport::new(name, None, CacheOutcome::Fallback(reason));
                }
            };
            let name = claim.name().clone();
            if let Some(fallback) = fallbacks.iter().find(|fallback| fallback.cache() == &name) {
                return CacheReport::new(name, None, claim.fall_back(fallback.reason()));
            }
            let mounted = Some(claim.generation());
            let settled = match outcome {
                AttemptOutcome::Ended(giwri_sandbox::TerminalOutcome::Exited { .. }) => {
                    claim.publish()
                }
                AttemptOutcome::Ended(ended) => claim.discard(&format!("the Waking {ended}")),
                AttemptOutcome::NeverLaunched(failure) => {
                    claim.discard(&format!("the payload never ran: {failure}"))
                }
            };
            CacheReport::new(name, mounted, settled)
        })
        .collect()
}

/// Every region of the resolved realization's userspace, as the sandbox
/// projects it.
///
/// This is the whole of the translation, and its shortness is the point: a
/// provider states where it is holding its userspace and where the realized
/// process sees it, and the sandbox decides what a mount namespace has to do
/// about that. Nothing here knows what a layer, a rootfs, or a store path is,
/// which is what keeps the boundary M2.3 has to cross with Nix from being
/// quietly rootfs-shaped.
///
/// A realization that projects nothing — the bootstrap one, whose userspace is
/// the ambient host — yields nothing, and the specification is exactly the one
/// the sandbox has always been given.
#[must_use]
pub fn runtime_projections(realization: &dyn RuntimeRealization) -> Vec<RuntimeProjection> {
    realization
        .userspace()
        .iter()
        .map(|projection| {
            RuntimeProjection::new(
                projection.source().to_path_buf(),
                projection.target().to_path_buf(),
            )
        })
        .collect()
}

/// The sandbox specification one attempt runs under.
///
/// `sandbox_root` is the directory the private tmpfs is mounted over for a real
/// sandbox. It is deliberately not the view's own root there — the tmpfs would
/// hide the very content the binds are sourced from — but under
/// [`SandboxKind::Unsandboxed`] no tmpfs is mounted, no scope is bound, and the
/// payload simply starts in the directory it is given, so [`execute`] hands it
/// the view root and the payload sees the view it was assembled.
///
/// `environment` is the effective non-secret process environment (R4): the
/// selected Runtime's authored `env`, composed with the realization's own
/// provider-default contribution, plus the companion variables naming where
/// file-delivered secrets were placed. Nothing here reads this engine process's
/// own environment — a payload inherits nothing ambient, and an engine
/// operational variable cannot leak into it merely because the engine
/// received it.
///
/// `secrets` is the ephemeral delivery, held apart from `environment` all the
/// way down: §8.3 forbids retaining plaintext values that carry a credential,
/// and `environment` is the map the Waking body explains and the engine
/// retains.
#[must_use]
#[expect(
    clippy::too_many_arguments,
    reason = "a specification is exactly these authorizations, and the backend kind decides \
              two of the ceilings it carries; a struct holding them would name the same \
              obligation twice"
)]
pub fn sandbox_spec(
    view: &ExecutionView,
    plan: &ActivationPlan,
    sandbox: SandboxKind,
    sandbox_root: PathBuf,
    projections: Vec<RuntimeProjection>,
    environment: &EffectiveEnvironment,
    secrets: SandboxSecretDelivery,
    streams: &StreamRouting,
) -> SandboxSpec {
    // The same resolution the Waking's envelope was built from — one
    // implementation, called twice — so the specification a backend is given
    // and the contract the record states can never be two different things.
    let ceilings = plan.effective_ceilings(sandbox);
    let specification =
        SandboxSpec::new(sandbox_root, plan.command().to_vec(), ceilings.wall_clock());
    let specification = match ceilings.shared_memory() {
        Some(shared_memory) => specification.sharing_memory(shared_memory.bound()),
        None => specification,
    };
    specification
        .bounded_by(ceilings.backend_ceilings())
        .projecting(projections)
        .granting(view.scopes().iter().map(scope_grant).collect())
        .reaching(NetworkAuthority::of_capabilities(plan.capabilities()))
        .resolving_names_through(plan.name_service())
        .told(environment.as_process_environment())
        .delivering(secrets)
        .routing(streams.stdout.clone(), streams.stderr.clone())
        .reading(streams.stdin.clone())
        .identifying_payload_as(plan.payload_identity())
}

/// Where one specification routes the payload's three streams.
///
/// A plain value rather than the transport itself, because a specification is a
/// *description*: the fixtures that only validate one have no endpoints to
/// build, and threading a live transport through them would make an
/// engine-owned FIFO a precondition of asking whether a set of scopes is
/// realizable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamRouting {
    /// Where the payload reads its standard input from.
    pub stdin: InputRouting,
    /// Where its standard output goes.
    pub stdout: OutputRouting,
    /// Where its standard error goes.
    pub stderr: OutputRouting,
}

/// One attempt's engine-side stream transport: the private directory it lives
/// in, the two endpoints the payload writes through, and what each is read for.
///
/// Established *before* the launch, because a ceiling enforced by a transport
/// created afterwards would be a ceiling measured after the fact. A transport
/// that cannot be established is a refusal before the payload rather than a
/// weakened claim after it — `docs/waking-resource-ceiling-semantics.md` §9.
#[derive(Debug)]
pub struct CaptureTransport {
    directory: EphemeralCaptureDirectory,
    stdout: (CaptureEndpoint, CaptureMode),
    stderr: (CaptureEndpoint, CaptureMode),
    stdin: Option<PathBuf>,
}

impl CaptureTransport {
    /// Creates the transport one attempt of `plan` runs through, beneath
    /// `directory`.
    ///
    /// # Errors
    ///
    /// Returns the filesystem error a FIFO could not be created with. Nothing
    /// has been launched, and the caller refuses the attempt on it.
    fn create(
        directory: EphemeralCaptureDirectory,
        plan: &ActivationPlan,
        stdin: Option<&[u8]>,
    ) -> io::Result<Self> {
        let stdin = match stdin {
            Some(bytes) => Some(directory.place("stdin", bytes)?),
            None => None,
        };
        let stdout = (
            CaptureEndpoint::create(directory.at("stdout"))?,
            plan.capture_mode(StreamName::Stdout),
        );
        let stderr = (
            CaptureEndpoint::create(directory.at("stderr"))?,
            plan.capture_mode(StreamName::Stderr),
        );
        Ok(Self {
            directory,
            stdout,
            stderr,
            stdin,
        })
    }

    /// How a specification routes the payload's streams through this
    /// transport.
    ///
    /// Both output streams are always a pipe, whatever the retention policy: an
    /// unclaimed stream is drained either way, and `discard` means the reader
    /// drops what it read rather than that the payload wrote to `/dev/null`.
    /// That is what keeps the process-visible contract identical across the two
    /// — see `docs/state-transition-and-dataflow-semantics.md` §3.1.
    fn bound(&self) -> StreamRouting {
        StreamRouting {
            stdin: self
                .stdin
                .clone()
                .map_or(InputRouting::Null, InputRouting::File),
            stdout: OutputRouting::Pipe(self.stdout.0.path().to_path_buf()),
            stderr: OutputRouting::Pipe(self.stderr.0.path().to_path_buf()),
        }
    }

    /// The routing the sandbox drains this transport under, consuming it.
    fn draining(self) -> (CaptureRouting, EphemeralCaptureDirectory) {
        let routing = CaptureRouting::none()
            .draining(StreamName::Stdout, self.stdout.0, self.stdout.1)
            .draining(StreamName::Stderr, self.stderr.0, self.stderr.1);
        (routing, self.directory)
    }
}

/// Everything one executor instance needs to run attempts, and nothing about
/// any particular one.
pub struct Executor<'engine, P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> {
    content: &'engine ContentStore<P>,
    registry: &'engine R,
    sandbox: &'engine S,
    cache: &'engine MaterializationCache,
    /// Holds one directory per Waking, named by it.
    workspace: PathBuf,
    /// Named `instance` rather than `executor` because the struct already says
    /// what it is; the recorded member is still `executor`.
    instance: ExecutorInstanceId,
    retention: EvidenceRetention,
    clock: ClockQuality,
    secrets: Option<&'engine dyn SecretSource>,
    ephemeral_root: Option<PathBuf>,
    capture_root: Option<PathBuf>,
    /// Explicit invocation-local debugging choice; false for ordinary and resumed execution.
    retain_scratch_on_limit: bool,
    /// What this executor admitted, so that recording a terminal fact does not
    /// re-read the project's whole `Waking` history to find an authorization it
    /// wrote itself. See [`WakingAdmissions`].
    admissions: WakingAdmissions,
    /// Whether this executor has swept the scratch directories dead Wakings
    /// left, which it does once, before its first sandboxed Waking makes one.
    scratch_swept: std::sync::Once,
}

impl<'engine, P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> Executor<'engine, P, R, S> {
    /// The executor that preserves into `content`, records into `registry`,
    /// runs through `sandbox`, materializes through `cache`, and builds its
    /// private execution state beneath `workspace`.
    ///
    /// `workspace` must be engine-private. Nothing an execution view assembles
    /// may alias into it, and [`crate::assemble`] refuses a view that does.
    pub fn new(
        content: &'engine ContentStore<P>,
        registry: &'engine R,
        sandbox: &'engine S,
        cache: &'engine MaterializationCache,
        workspace: impl Into<PathBuf>,
        executor: ExecutorInstanceId,
    ) -> Self {
        Self {
            content,
            registry,
            sandbox,
            cache,
            workspace: workspace.into(),
            instance: executor,
            retention: EvidenceRetention::default(),
            clock: ClockQuality::Unknown,
            secrets: None,
            ephemeral_root: None,
            capture_root: None,
            retain_scratch_on_limit: false,
            admissions: WakingAdmissions::new(),
            scratch_swept: std::sync::Once::new(),
        }
    }

    /// Preserve scratch only when its watchdog reports a limit failure.
    #[must_use]
    pub const fn retaining_scratch_on_limit(mut self) -> Self {
        self.retain_scratch_on_limit = true;
        self
    }

    /// The same executor, creating the bootstrap realization's ephemeral secret
    /// directories beneath `parent` rather than beneath the host's temporary
    /// directory.
    ///
    /// §8.0 fixes where such a directory may *not* be — inside a declared
    /// scope, the project, or an engine-private root — and leaves where it *is*
    /// to the deployment, which is what this is: a host whose `/tmp` is a disk
    /// rather than a tmpfs is a host where an operator may reasonably want them
    /// somewhere else. The law is unchanged either way, because the placement
    /// boundary is checked after creation regardless of which parent was used.
    #[must_use]
    pub fn placing_ephemeral_captures_in(mut self, parent: impl Into<PathBuf>) -> Self {
        self.capture_root = Some(parent.into());
        self
    }

    /// The same executor, creating capture transports beneath `parent` rather
    /// than beneath the host's temporary directory.
    ///
    /// Separate from the secret parent above, and deliberately: the two
    /// directories answer to the same placement law and to different
    /// deployment concerns. A secret directory is sized by a credential and an
    /// operator may want it on a tmpfs for that reason; a capture directory
    /// holds a FIFO and, for a large semantic capture, a spill file that can be
    /// the size of the ceiling. Tying them to one setting would make either
    /// choice decide the other.
    #[must_use]
    pub fn placing_ephemeral_secrets_in(mut self, parent: impl Into<PathBuf>) -> Self {
        self.ephemeral_root = Some(parent.into());
        self
    }

    /// The same executor, resolving declared payload secrets through `source`.
    ///
    /// An executor without one is not an executor that guesses: a Runtime that
    /// declares a requirement and an engine that holds no source for it produce
    /// a known [`crate::DetailCode::SecretUnresolved`] result, exactly as an
    /// unconfigured reference does. A Runtime that declares none never reaches
    /// a source at all.
    #[must_use]
    pub const fn resolving_secrets(mut self, source: &'engine dyn SecretSource) -> Self {
        self.secrets = Some(source);
        self
    }

    /// The same executor, retaining eligible state by `retention`.
    #[must_use]
    pub const fn retaining(mut self, retention: EvidenceRetention) -> Self {
        self.retention = retention;
        self
    }

    /// The same executor, reporting `clock` as the quality of its wall clock.
    #[must_use]
    pub const fn clocked(mut self, clock: ClockQuality) -> Self {
        self.clock = clock;
        self
    }

    /// This executor's pseudonymous installation identity, recorded on every
    /// Waking it authorizes.
    #[must_use]
    pub const fn instance(&self) -> ExecutorInstanceId {
        self.instance
    }

    /// Runs one attempt at `plan`, in the frozen order.
    ///
    /// `runtime` is the exact pinned Runtime definition this Summon resolved
    /// to (R0/R1). Every attempt — sandboxed or not — obtains a
    /// `RuntimeResolutionResult` through the provider boundary before its
    /// Waking is authorized, and the Waking records exactly the successful
    /// result it used. Which provider that is depends only on `runtime`'s own
    /// declared source (Milestone 2.2 O1): a Runtime with no declared source
    /// still routes to the deliberately weak bootstrap provider (R3), whose
    /// realization is ambient host userspace and which
    /// [`crate::BootstrapProvider::available`] never offers for reuse, so
    /// every Waking under it names a fresh honest observation rather than one
    /// result reused as if the host were immutable (§6). A Runtime that
    /// declares a source routes to that provider's adapter instead — this
    /// generic method never learns which one, or whether it succeeded for a
    /// reason other than "the pinned definition asked for it".
    ///
    /// # Errors
    ///
    /// Returns [`ExecutionFailure::RuntimeUnavailable`] when no successful
    /// `RuntimeResolutionResult` could be obtained, [`ExecutionFailure::Staging`]
    /// or [`ExecutionFailure::Authorization`] when the attempt was never
    /// authorized and no Waking exists, and [`ExecutionFailure::Unobserved`]
    /// when a Waking was authorized and the engine could not observe what
    /// became of it — a state left ambiguous on purpose rather than resolved
    /// by invention.
    ///
    /// A payload secret that cannot be resolved after the Waking is
    /// authoritative is **not** an error here: it is a known terminal fact, and
    /// this returns the [`Attempt`] that records it.
    ///
    /// # Panics
    ///
    /// Never: only a gated attempt can be cancelled by a group stop.
    pub fn execute(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
    ) -> Result<ActivationOutcome, ExecutionFailure> {
        // The provider operation comes first, before anything is staged: it is
        // externally observable work under its own durable authority, and a
        // refusal here must stop before a Waking exists rather than after an
        // execution view has been built for one that will not happen.
        //
        // It also comes before the reuse decision, and that ordering is forced
        // rather than chosen: the exact-reuse key names the provider's own
        // strong identity for the userspace, so it cannot exist until the
        // provider has answered. A hit therefore still pays for realization
        // and still records honest `RuntimeResolution` facts, and a store
        // holding a perfectly good prior result cannot substitute while the
        // provider is unreachable. The frozen ordering law is untouched: the
        // decision still precedes any staged view.
        self.execute_gated(plan, runtime, None).map(|outcome| {
            outcome
                .settled()
                .expect("an attempt no group gates is never cancelled by a group stop")
        })
    }

    /// Runs one attempt at a fail-fast group member's `plan`, as
    /// [`Self::execute`] does, answering to `gate` (plan §4.8):
    ///
    /// - its Waking is admitted only through [`SettlementGate::admit_waking`],
    ///   so no Waking is admitted after its member was stopped;
    /// - it runs through [`Sandbox::launch_stoppable`], ended for real when
    ///   the gate's stop request is delivered;
    /// - everything its terminal path would have preserved is preserved into
    ///   the member's private [`SettlementStaging`] instead, and its terminal
    ///   group is staged rather than recorded;
    /// - the staged group is published into the CAS and admitted only once
    ///   [`SettlementGate::claim_settlement`] has won. A lost claim discards
    ///   the staging, and nothing the member made reaches the CAS;
    /// - a result that leaves the member open to another attempt is published
    ///   alone, through [`SettlementGate::record_open`].
    ///
    /// # Errors
    ///
    /// As [`Self::execute`]. An attempt whose staging, claim or publication
    /// fails is [`ExecutionFailure::Unobserved`]; a settlement claim admitted
    /// before such a failure stays authoritative and is finished by recovery.
    pub fn execute_staged(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        gate: &dyn SettlementGate,
    ) -> Result<StagedOutcome, ExecutionFailure> {
        self.execute_gated(plan, runtime, Some(gate))
    }

    /// The provider operation, then the attempt, answering to `gate` when
    /// one is given: the one body of [`Self::execute`] and
    /// [`Self::execute_staged`].
    fn execute_gated(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        gate: Option<&dyn SettlementGate>,
    ) -> Result<StagedOutcome, ExecutionFailure> {
        let request = ResolutionRequest::new(runtime, plan.continuation(), self.instance);
        let provider = select_provider(
            runtime.definition(),
            &crate::runtime_cache_reclamation::provider_cache_beneath(self.cache.engine_root()),
            self.cache.project_root(),
            ProviderHistory::of(self.content, self.registry),
        );
        let obtained =
            resolve_runtime(self.content, self.registry, &provider, &request, self.clock)
                .map_err(|error| ExecutionFailure::RuntimeUnavailable(Box::new(error)))?;
        self.realized_gated(plan, runtime, &obtained, gate)
    }

    /// [`Self::realized_gated`] for an attempt no group gates, which tests
    /// drive with a realization of their own.
    #[cfg(test)]
    fn realized<Z: RuntimeRealization>(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        obtained: &ObtainedRuntime<Z>,
    ) -> Result<ActivationOutcome, ExecutionFailure> {
        self.realized_gated(plan, runtime, obtained, None)
            .map(|outcome| {
                outcome
                    .settled()
                    .expect("an attempt no group gates is never cancelled by a group stop")
            })
    }

    /// Everything a Waking does once a provider has answered.
    ///
    /// Split from [`Self::execute`] at exactly the provider boundary, because
    /// that is where this crate's own genericity already is: nothing below
    /// this line knows which ecosystem realized the userspace, only what the
    /// realization says about itself. It is also the seam that lets the reuse
    /// decision — which reads the realization's *strong identity* — be
    /// measured against a stated realization rather than against whichever
    /// provider tooling a host happens to have.
    ///
    /// A fail-fast member's attempt answers to `gate` (see
    /// [`Self::execute_staged`]).
    #[expect(
        clippy::too_many_lines,
        reason = "the frozen order of one attempt, gated or not, reads top to bottom"
    )]
    fn realized_gated<Z: RuntimeRealization>(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        obtained: &ObtainedRuntime<Z>,
        gate: Option<&dyn SettlementGate>,
    ) -> Result<StagedOutcome, ExecutionFailure> {
        // The envelope of the *declared* contract, composed without building
        // anything: the key must be computable before a view exists, and the
        // composition it reads is the same one assembly performs.
        let envelope = Self::declared_envelope(plan, self.sandbox.kind())?;
        let key = self
            .contract(plan, &envelope, obtained.realization().identity())?
            .map(|contract| contract.key());

        let mut substitution = None;
        let answer = plan_reuse(plan.reuse(), plan.coordinates(), key, |key| {
            let (answer, found) =
                find_substitution(self.content, self.registry, key, plan.outcome_contract())?;
            substitution = found;
            Ok::<_, LookupFailure>(answer)
        })
        .map_err(unreadable_histories)?;

        // A hit from a classified source counts its witnesses over label
        // sets and selecting exits as well as values (`ReuseDecision`
        // schema 2).
        let classified = substitution
            .as_ref()
            .is_some_and(|found| found.classification().is_some());
        let decision = answer.map(|answer| build_reuse_decision(plan, key, answer, classified));
        if let Some(found) = substitution {
            let decision = decision.expect("a substitution is only found through a decision");
            return self
                .substitute(plan, &decision, &found)
                .map(StagedOutcome::Settled);
        }
        let reuse = ReuseOutcome::Miss;

        // Each Waking's own directory: what an earlier attempt of the same
        // Activation left behind, or a child it left running, never meets the
        // view of the next.
        let waking_id = plan.mint_waking();
        let attempt_root = self.workspace.join(waking_id.to_string());
        let view_root = attempt_root.join("view");
        let view = assemble(plan.view(), self.content, self.cache, &view_root)
            .map_err(|error| ExecutionFailure::Staging(Box::new(error)))?;

        // R4: composed from the realization's own contribution and the pinned
        // Runtime's authored `env`, with the authored entry winning a name
        // collision. Nothing ambient participates.
        let environment = EffectiveEnvironment::compose(
            &provider_default(obtained.realization()),
            plan.environment(),
        )
        .under_facilities(&self.sandbox.kind().facility_environment());

        let sandbox_root = self.sandbox_root(&attempt_root, &view);
        let projections = runtime_projections(obtained.realization());

        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            waking_id,
            plan,
            reuse,
            key,
            &ObtainedRuntimeReference::new(obtained.result(), &environment),
            envelope,
            self.sandbox.kind(),
            self.instance,
            ObservationTimestamp::observe(self.clock),
        );

        // The launch-authorization boundary. Everything above this line is
        // engine staging; nothing below it may happen if this does not return.
        // The `exact` miss that explains this attempt is admitted in the same
        // transaction, because a miss is only true of the attempt it
        // authorized.
        let mut admit = || {
            record_waking(
                self.content,
                self.registry,
                &self.admissions,
                &waking,
                decision.as_ref(),
            )
        };
        // A gated Waking is admitted holding its group occurrence's
        // arbitration, so no stop can be decided between the check and the
        // admission (Y3); a member stopped first never starts.
        let admission = match gate {
            None => admit().map(WakingAdmission::Admitted),
            Some(gate) => gate.admit_waking(&mut admit),
        };
        let admitted = match admission {
            Ok(WakingAdmission::Admitted(admitted)) => admitted,
            Ok(WakingAdmission::Stopped(cancelled)) => {
                drop(view.discard());
                drop(std::fs::remove_dir_all(&attempt_root));
                return Ok(StagedOutcome::Cancelled {
                    waking: None,
                    cancelled,
                });
            }
            Err(cause) => {
                drop(view.discard());
                drop(std::fs::remove_dir_all(&attempt_root));
                return Err(ExecutionFailure::Authorization(Box::new(cause)));
            }
        };

        let started = Instant::now();
        let outcome = self.attempt(
            plan,
            runtime,
            &view,
            &waking,
            &admitted,
            environment,
            sandbox_root,
            projections,
            gate.map(SettlementGate::stop_request),
        );
        let elapsed = ObservationDuration::since(started);
        let observed_at = ObservationTimestamp::observe(self.clock);
        let unobserved = |cause: ObservationFailure| ExecutionFailure::Unobserved {
            waking: waking_id,
            cause: Box::new(cause),
        };

        let Some(gate) = gate else {
            return self
                .finish(
                    self.content,
                    plan,
                    &waking,
                    &view,
                    &attempt_root,
                    outcome,
                    elapsed,
                    observed_at,
                    &mut |result, fate| {
                        record_terminal(self.content, self.registry, &self.admissions, result, fate)
                            .map(drop)
                            .map_err(ObservationFailure::from)
                    },
                    true,
                )
                .map(|attempt| {
                    StagedOutcome::Settled(ActivationOutcome::Attempted(Box::new(attempt)))
                })
                .map_err(unobserved);
        };

        // Staged: everything the member made goes to its private staging,
        // and only a won settlement claim publishes it.
        let staging = SettlementStaging::create(self.cache.engine_root(), waking_id)
            .map_err(|error| unobserved(ExecutionRecordError::Storage(error).into()))?;
        let mut arbitration = None;
        let finished = self.finish(
            staging.content(),
            plan,
            &waking,
            &view,
            &attempt_root,
            outcome,
            elapsed,
            observed_at,
            &mut |result, fate| self.settle_staged(gate, &staging, result, fate, &mut arbitration),
            false,
        );
        // A won claim whose publication failed is finished from this staging
        // by recovery, so it is kept. Otherwise — published, lost, or never
        // claimed — the staging has done its work, and a removal that fails
        // leaves residue, never authority.
        if finished.is_ok() || arbitration != Some(SettlementArbitration::Won) {
            drop(staging.discard());
        }
        let attempt = finished.map_err(unobserved)?;
        let lost = match arbitration {
            Some(SettlementArbitration::Lost(cancelled)) => Some(cancelled),
            _ => None,
        };
        Ok(match lost {
            Some(cancelled) => StagedOutcome::Cancelled {
                waking: Some(waking_id),
                cancelled,
            },
            None => StagedOutcome::Settled(ActivationOutcome::Attempted(Box::new(attempt))),
        })
    }

    /// Stages one gated attempt's terminal group, claims its settlement, and
    /// publishes it when the claim wins. A result that leaves the member open
    /// to another attempt claims nothing: it is published alone, under the
    /// same arbitration. `arbitration` says how the member fared against a
    /// stop, once that was decided.
    fn settle_staged(
        &self,
        gate: &dyn SettlementGate,
        staging: &SettlementStaging,
        result: &WakingResult,
        fate: Option<&ActivationFate>,
        arbitration: &mut Option<SettlementArbitration>,
    ) -> Result<(), ObservationFailure> {
        let (result_body, fate_body) = stage_terminal(
            self.content,
            staging.content(),
            self.registry,
            &self.admissions,
            result,
            fate,
        )?;
        let objects = staging.objects().map_err(ExecutionRecordError::Storage)?;
        let result_reference = (result.id(), result_body);
        let Some(fate) = fate.zip(fate_body).map(|(fate, body)| (fate.id(), body)) else {
            let mut record = || {
                publish_staged_result(
                    self.content,
                    staging.content(),
                    self.registry,
                    &objects,
                    result_reference,
                )
                .map(drop)
            };
            let recorded = gate
                .record_open(&mut record)
                .map_err(ExecutionRecordError::Storage)?;
            *arbitration = Some(recorded);
            return Ok(());
        };
        let binding = SettlementBinding::new(result.waking(), result_reference, fate, objects)
            .expect("both staged bodies are among the staged objects");
        let claimed = gate
            .claim_settlement(&binding)
            .map_err(ExecutionRecordError::Storage)?;
        *arbitration = Some(claimed);
        if claimed == SettlementArbitration::Won {
            publish_staged_terminal(self.content, staging.content(), self.registry, &binding)
                .map_err(ExecutionRecordError::Storage)?;
        }
        Ok(())
    }

    /// The effective envelope this Activation's *declared* contract describes,
    /// composed without staging anything.
    ///
    /// It is the same value the Waking records, built from the same composition
    /// [`crate::assemble`] performs — one implementation, called twice — so the
    /// key and the record can never describe different contracts. A composition
    /// that cannot succeed is an ordinary staging failure and mints no reuse
    /// decision: nothing was decided, because there was no coherent contract to
    /// decide about.
    fn declared_envelope(
        plan: &ActivationPlan,
        sandbox: SandboxKind,
    ) -> Result<EnvelopeSummary, ExecutionFailure> {
        let scopes = composed_envelope_scopes(plan.view())
            .map_err(|error| ExecutionFailure::Staging(Box::new(error)))?;
        let envelope = EnvelopeSummary::new(
            scopes,
            NetworkAuthority::of_capabilities(plan.capabilities()),
            plan.effective_ceilings(sandbox),
        )
        .with_caches(plan.view().caches().to_vec());
        // Only the kernel sandbox builds GIWRI's `/etc`; an unsandboxed
        // payload reads the host's own, which no choice here governs.
        Ok(match sandbox {
            SandboxKind::LinuxNamespaces => envelope
                .resolving_names_through(plan.name_service())
                .identifying_payload_as(plan.payload_identity()),
            SandboxKind::Unsandboxed => envelope,
        })
    }

    /// The process-visible execution contract of this Activation.
    ///
    /// The resolved input set is read back out of the record that states it
    /// rather than reconstructed: §4.1 makes that record the authority on what
    /// an Activation executes against, and a key computed from anything else
    /// would be a key for a program nobody planned.
    fn contract(
        &self,
        plan: &ActivationPlan,
        envelope: &EnvelopeSummary,
        identity: &RealizationIdentity,
    ) -> Result<Option<ReuseKeyBody>, ExecutionFailure> {
        // A provider that cannot say which userspace it realized has nothing
        // to compare, so there is nothing to compute. The engine never
        // strengthens a provider's claim.
        let RealizationIdentity::Strong(identity) = identity else {
            return Ok(None);
        };
        let inputs = self.resolved_inputs(plan).map_err(unreadable_histories)?;
        let body = ReuseKeyBody::new(
            plan.command().to_vec(),
            plan.environment().clone(),
            inputs
                .inputs()
                .iter()
                .map(|input| {
                    KeyedInput::new(
                        input.target().as_node(),
                        input.access(),
                        input.value().semantic_content(),
                    )
                })
                .collect(),
            inputs.typed_deliveries().to_vec(),
            plan.stdin_value(),
            plan.slots().clone(),
            plan.secrets().to_vec(),
            envelope.clone(),
            identity.as_str(),
        );
        Ok(Some(match plan.outcome_contract() {
            Some(contract) => body.classified_by(contract),
            None => body,
        }))
    }

    /// The recorded input set this attempt executes against.
    fn resolved_inputs(&self, plan: &ActivationPlan) -> Result<ResolvedInputSet, LookupFailure> {
        let record = plan.resolved_inputs();
        let registered = self
            .registry
            .lookup(record)?
            .ok_or(LookupFailure::Absent { record })?;
        let bytes = self.content.load(&registered.digest())?;
        ResolvedInputSet::decode(&bytes)
            .map_err(|cause| LookupFailure::Unreadable { record, cause })
    }

    /// Resolves this Activation by substitution, recording the whole of the
    /// substitution's history in one transaction.
    ///
    /// The slot *kinds* come from this Activation's own declared contract
    /// rather than from the source's body: a recorded resolution states each
    /// slot's value and not its kind, and key equality has already established
    /// that the source declared exactly these names and kinds.
    fn substitute(
        &self,
        plan: &ActivationPlan,
        decision: &ReuseDecision,
        found: &Substitution,
    ) -> Result<ActivationOutcome, ExecutionFailure> {
        let slots = found
            .values()
            .iter()
            .filter_map(|(name, value)| {
                plan.slots()
                    .get(name)
                    .map(|slot| SlotCandidate::new(name.clone(), slot.kind, *value))
            })
            .collect();
        let resolution = ActivationResolution::of_substitution(
            plan.mint_record(RecordKind::ActivationResolution),
            plan.activation(),
            found.source(),
            slots,
        )
        .in_continuation(plan.continuation());
        // An outcome-classified source lends its whole label set and its
        // selection evidence, which the lookup re-derived under this
        // Activation's own contract before choosing it.
        let resolution = match found.classification() {
            Some((outcomes, evidence)) => resolution.with_outcome_set(outcomes.clone(), evidence),
            None => resolution,
        };
        record_substitution(self.content, self.registry, decision, &resolution)
            .map_err(unrecorded_substitution)?;
        Ok(ActivationOutcome::Substituted {
            decision: Box::new(decision.clone()),
            resolution,
        })
    }

    /// Everything between the durable Waking and a terminal outcome: secrets,
    /// the effective environment, the launch, and the removal of whatever the
    /// delivery left behind.
    ///
    /// §8.2's ordering is the shape of this function. The
    /// [`SecretAuthority`] cannot exist before `admitted` does, so no source is
    /// reached before the Waking is durable; and a requirement that cannot be
    /// resolved or delivered returns [`AttemptOutcome::NeverLaunched`] without
    /// the sandbox ever being asked for anything.
    #[expect(
        clippy::too_many_arguments,
        reason = "the launch sequence is exactly these facts in exactly this order;                   a struct holding them would name the same obligation twice"
    )]
    fn attempt(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        view: &ExecutionView,
        waking: &Waking,
        admitted: &Finalized,
        environment: EffectiveEnvironment,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        stop: Option<&StopRequest>,
    ) -> AttemptedOutcome {
        let authority = SecretAuthority::granted(admitted, waking.id());
        let resolved = match resolve_runtime_secrets(
            &authority,
            runtime,
            plan.secrets(),
            self.secrets.unwrap_or(&NO_SECRET_SOURCE),
        ) {
            Ok(resolved) => resolved,
            Err(failure) => return AttemptedOutcome::unresolved(runtime, &failure),
        };

        // The capture transport is established here, after the Waking is
        // authoritative and before anything is spawned, for the same reason
        // §8.2 puts secret resolution here: both are engine-side preparation
        // whose failure is a *known* non-launch. A ceiling this side cannot
        // enforce is not a ceiling, so failing to build it refuses the attempt
        // rather than weakening the claim the envelope already records.
        let streams = match self.stdin_bytes(plan).and_then(|stdin| {
            let directory = self.capture_directory(view)?;
            CaptureTransport::create(directory, plan, stdin.as_deref())
        }) {
            Ok(streams) => streams,
            Err(error) => return AttemptedOutcome::unenforceable(&error),
        };

        match self.sandbox.kind() {
            SandboxKind::LinuxNamespaces => self.launch_sandboxed(
                plan,
                view,
                waking.waking(),
                environment,
                sandbox_root,
                projections,
                resolved,
                streams,
                stop,
            ),
            SandboxKind::Unsandboxed => self.launch_unsandboxed(
                plan,
                view,
                environment,
                sandbox_root,
                projections,
                resolved,
                streams,
                stop,
            ),
        }
    }

    /// The private directory this attempt's capture transport lives in.
    ///
    /// Placed under the same [`PlacementBoundary`] an ephemeral secret
    /// directory is — outside every declared scope and outside the engine's own
    /// workspace — because the reasons are the same reasons: a FIFO inside a
    /// declared scope would be visible to the payload as a node of its own
    /// view, and one inside the engine root would alias into state the view
    /// assembler refuses to overlap.
    /// The bytes the payload reads on its standard input, loaded from the
    /// value the resolved input set named.
    ///
    /// A value the store cannot produce is `capture_unenforceable` beside a
    /// FIFO it cannot create, and for the same reason: the payload would
    /// otherwise run with an empty standard input under a record saying it read
    /// a declared value.
    fn stdin_bytes(&self, plan: &ActivationPlan) -> io::Result<Option<Vec<u8>>> {
        plan.stdin_value()
            .map(|value| self.content.load(&value).map_err(unestablishable))
            .transpose()
    }

    fn capture_directory(&self, view: &ExecutionView) -> io::Result<EphemeralCaptureDirectory> {
        let boundary = self.placement_boundary(view);
        let created = match self.capture_root.as_deref() {
            Some(parent) => EphemeralCaptureDirectory::create_within(&boundary, parent),
            None => EphemeralCaptureDirectory::create(&boundary),
        };
        created.map_err(unestablishable)
    }

    /// The sandboxed realization: §8.0's private facility, written by the
    /// helper onto a `tmpfs` inside the Waking's own mount namespace.
    #[expect(
        clippy::too_many_arguments,
        reason = "the launch sequence is exactly these facts in exactly this order; \
                  a struct holding them would name the same obligation twice"
    )]
    fn launch_sandboxed(
        &self,
        plan: &ActivationPlan,
        view: &ExecutionView,
        waking: WakingId,
        environment: EffectiveEnvironment,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        resolved: ResolvedSecrets,
        streams: CaptureTransport,
        stop: Option<&StopRequest>,
    ) -> AttemptedOutcome {
        let delivered = match deliver_secrets_into_sandbox(resolved) {
            Ok(delivered) => delivered,
            Err(refusal) => return AttemptedOutcome::undelivered(&refusal),
        };
        let scope_paths = match scope_path_variables(view, true) {
            Ok(scope_paths) => scope_paths,
            Err(refusal) => {
                let (_, directory) = streams.draining();
                return AttemptedOutcome::refused(
                    refusal,
                    delivered.provenance().clone(),
                    directory,
                );
            }
        };
        let claims = self.claim_caches(view, waking);
        let environment = environment
            .telling_scope_paths(
                scope_paths
                    .iter()
                    .map(|(view_path, effective)| (view_path.as_str(), effective.clone())),
            )
            .telling_secret_paths(
                delivered
                    .paths()
                    .iter()
                    .map(|(reference, path)| (reference.as_str(), path.as_node().to_owned())),
            );
        // Swept before this executor makes its first, so a directory a dead
        // Waking left is reclaimed rather than accumulating; created after
        // every pre-launch refusal above, so none of them has one to remove.
        self.scratch_swept
            .call_once(|| sweep(self.cache.engine_root()));
        let scratch = match ScratchDirectory::create(self.cache.engine_root(), waking) {
            Ok(scratch) => scratch,
            Err(error) => {
                let (_, directory) = streams.draining();
                return AttemptedOutcome::refused(
                    giwri_sandbox::SandboxError::Refused(format!(
                        "the Waking's scratch directory could not be created: {error}"
                    )),
                    delivered.provenance().clone(),
                    directory,
                );
            }
        };
        let mut mounts = CacheMounts::default();
        for (claim, cache) in claims.iter().zip(view.caches()) {
            match claim {
                Ok(claim) => mounts.overlays.push(CacheMount::new(
                    cache.name().clone(),
                    cache.view_path().clone(),
                    claim.lower().to_path_buf(),
                    claim.upper().to_path_buf(),
                    claim.work().to_path_buf(),
                    cache.host_path().to_path_buf(),
                )),
                // No claim, no overlay: the empty mount point is bound as it
                // is, which is the same empty private cache a fallback gives.
                Err(_) => mounts.unclaimed.push(ScopeGrant::new(
                    cache.view_path().clone(),
                    cache.host_path().to_path_buf(),
                    Writability::of_binding(giwri_grammar::BindingKind::Cache),
                )),
            }
        }
        let (outcome, drained, capture_directory, verdict, fallbacks) = self.run(
            view,
            plan,
            sandbox_root,
            projections,
            &environment,
            delivered.delivery().clone(),
            streams,
            Some(&scratch),
            stop,
            mounts,
        );
        let caches = settle_caches(claims, &outcome, &fallbacks);
        AttemptedOutcome {
            outcome,
            secrets: delivered.provenance().clone(),
            streams: drained,
            capture_directory,
            scratch: verdict.clone(),
            // Removed as soon as the payload is done with it, on every path
            // that made one, and recorded beside the other removals.
            // Retention is limited to the watchdog's own terminal verdict.
            scratch_cleanup: if self.retain_scratch_on_limit && verdict.detail().is_some() {
                scratch.retain()
            } else {
                scratch.discard()
            },
            caches,
        }
    }

    /// The bootstrap realization: §8.0's owner-only host directory, whose
    /// removal is a recorded fact rather than an assumption.
    #[expect(
        clippy::too_many_arguments,
        reason = "the launch sequence is exactly these facts in exactly this order; \
                  a struct holding them would name the same obligation twice"
    )]
    fn launch_unsandboxed(
        &self,
        plan: &ActivationPlan,
        view: &ExecutionView,
        environment: EffectiveEnvironment,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        resolved: ResolvedSecrets,
        streams: CaptureTransport,
        stop: Option<&StopRequest>,
    ) -> AttemptedOutcome {
        let placement = if resolved.needs_ephemeral_directory() {
            let boundary = self.placement_boundary(view);
            let created = match self.ephemeral_root.as_deref() {
                Some(parent) => EphemeralSecretDirectory::create_within(&boundary, parent),
                None => EphemeralSecretDirectory::create(&boundary),
            };
            match created {
                Ok(placement) => Some(placement),
                Err(error) => {
                    let (_, directory) = streams.draining();
                    let mut refused = AttemptedOutcome::unplaceable(&error);
                    refused.capture_directory = Some(directory);
                    return refused;
                }
            }
        } else {
            None
        };

        let delivered = match deliver_secrets(resolved, placement.as_ref()) {
            Ok(delivered) => delivered,
            Err(refusal) => {
                let cleanup =
                    placement.map_or(CleanupOutcome::Removed, EphemeralSecretDirectory::discard);
                let (_, directory) = streams.draining();
                let mut refused = AttemptedOutcome::undelivered(&refusal);
                refused.secrets = refused.secrets.with_cleanup(cleanup);
                refused.capture_directory = Some(directory);
                return refused;
            }
        };

        let scope_paths = match scope_path_variables(view, false) {
            Ok(scope_paths) => scope_paths,
            Err(refusal) => {
                let cleanup =
                    placement.map_or(CleanupOutcome::Removed, EphemeralSecretDirectory::discard);
                let (_, directory) = streams.draining();
                return AttemptedOutcome::refused(
                    refusal,
                    delivered.provenance().clone().with_cleanup(cleanup),
                    directory,
                );
            }
        };
        let environment = environment
            .telling_scope_paths(
                scope_paths
                    .iter()
                    .map(|(view_path, effective)| (view_path.as_str(), effective.clone())),
            )
            .telling_secret_paths(
                delivered
                    .files()
                    .iter()
                    .map(|(reference, path)| (reference.as_str(), path.display().to_string())),
            );
        let secrets = SandboxSecretDelivery::none().telling(
            delivered
                .process_environment_contribution()
                .iter()
                .map(|(name, value)| (name.clone(), DeliveredSecret::new(value.as_str())))
                .collect(),
        );
        // No scratch surface: the development path binds nothing, and its
        // envelope records the footprint as not established.
        let (outcome, drained, capture_directory, _, _) = self.run(
            view,
            plan,
            sandbox_root,
            projections,
            &environment,
            secrets,
            streams,
            None,
            stop,
            CacheMounts::default(),
        );

        // Removal is part of the recorded terminal fact, and it happens as soon
        // as the payload is finished with it rather than being deferred to a
        // caller who might not perform it.
        let cleanup = placement.map_or(CleanupOutcome::Removed, EphemeralSecretDirectory::discard);
        AttemptedOutcome {
            outcome,
            secrets: delivered.provenance_after(cleanup),
            streams: drained,
            capture_directory,
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: view
                .caches()
                .iter()
                .map(|cache| {
                    CacheReport::new(
                        cache.name().clone(),
                        None,
                        CacheOutcome::Fallback(UNSANDBOXED_CACHE.to_owned()),
                    )
                })
                .collect(),
        }
    }

    /// Claims every cache `view` mounts, for `waking`, in declaration order.
    ///
    /// A cache that cannot be claimed is a miss, never a failure: it is
    /// answered with the cache's name and why, and the Waking runs against an
    /// empty private directory there that is never published.
    fn claim_caches(&self, view: &ExecutionView, waking: WakingId) -> Vec<Claimed> {
        let store = CacheStore::beneath(self.cache.engine_root());
        view.caches()
            .iter()
            .map(|cache| {
                store.claim(cache.name(), waking).map_err(|error| {
                    (
                        cache.name().clone(),
                        format!("the cache could not be claimed: {error}"),
                    )
                })
            })
            .collect()
    }

    /// Where an ephemeral secret directory may not land, for this attempt.
    ///
    /// §8.0 names three forbidden regions. Two of them this executor knows
    /// exactly: every declared scope of the assembled view, and its own
    /// engine-private workspace. The third — the project root — is above this
    /// crate, and the tempfile placement never lands inside one in practice
    /// because it is created beneath the host temporary directory; the boundary
    /// still checks what it can rather than checking nothing.
    fn placement_boundary(&self, view: &ExecutionView) -> PlacementBoundary {
        PlacementBoundary::new()
            .outside_scopes(
                view.scopes()
                    .iter()
                    .map(|scope| scope.host_path().to_path_buf()),
            )
            .outside_engine_root(&self.workspace)
    }

    /// Where the sandbox is rooted for this attempt.
    fn sandbox_root(&self, attempt_root: &Path, view: &ExecutionView) -> PathBuf {
        match self.sandbox.kind() {
            // A real sandbox mounts a private tmpfs over its root, which would
            // hide the content the binds are sourced from, so it gets an empty
            // engine-owned directory of its own.
            SandboxKind::LinuxNamespaces => attempt_root.join("sandbox"),
            // The development implementation binds nothing, so the directory it
            // starts the payload in is the only view the payload will get.
            SandboxKind::Unsandboxed => view.root().to_path_buf(),
        }
    }

    /// Starts the payload and waits for it, which is the only place in GIWRI
    /// that a process comes into being.
    ///
    /// A sandboxed attempt names its `scratch` directory, which becomes the
    /// payload's `/tmp` and home, and is watched for as long as the payload
    /// runs: the watchdog stops the payload through the same stop request a
    /// group stop is delivered through — the gate's own when one gates the
    /// attempt, a private one otherwise — so every sandboxed launch is a
    /// stoppable one.
    #[expect(
        clippy::too_many_arguments,
        reason = "the launch sequence is exactly these facts in exactly this order; \
                  a struct holding them would name the same obligation twice"
    )]
    fn run(
        &self,
        view: &ExecutionView,
        plan: &ActivationPlan,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        environment: &EffectiveEnvironment,
        secrets: SandboxSecretDelivery,
        streams: CaptureTransport,
        scratch: Option<&ScratchDirectory>,
        stop: Option<&StopRequest>,
        caches: CacheMounts,
    ) -> (
        AttemptOutcome,
        DrainedStreams,
        Option<EphemeralCaptureDirectory>,
        ScratchVerdict,
        Vec<CacheFallback>,
    ) {
        let specification = sandbox_spec(
            view,
            plan,
            self.sandbox.kind(),
            sandbox_root,
            projections,
            environment,
            secrets,
            &streams.bound(),
        );
        let specification = match scratch {
            Some(scratch) => specification.scratch_in(scratch.exported().to_path_buf()),
            None => specification,
        };
        let mut grants = specification.scopes().to_vec();
        grants.extend(caches.unclaimed);
        let specification = specification
            .granting(grants)
            .mounting_caches(caches.overlays);
        let ceilings = plan.effective_ceilings(self.sandbox.kind());
        // The readers are attached between the launch and the wait, because
        // they have to be running while the payload does: a ceiling enforced
        // by a reader that started afterwards would be a ceiling measured
        // after the fact.
        let (routing, directory) = streams.draining();
        let private = StopRequest::new();
        let stopping = stop.unwrap_or(&private);
        // One arm for every way an attempt can fail to become a terminal
        // outcome: a specification the sandbox refuses — a root it cannot
        // prepare among them — an image that cannot be started, and a sandbox
        // that ends
        // without a report are all "no process ran under this Waking", and
        // separating them here would only invite them to be handled
        // differently for no reason the record can express.
        let launched = if stop.is_some() || scratch.is_some() {
            self.sandbox.launch_stoppable(&specification, stopping)
        } else {
            self.sandbox.launch(&specification)
        };
        let (ended, verdict) = std::thread::scope(|scope| {
            let (finished, ending) = std::sync::mpsc::channel::<()>();
            // The same interval the envelope records, so the overshoot window
            // a Waking states is the one it ran under.
            let watching = scratch.map(|scratch| {
                scope.spawn(move || {
                    scratch.watch(
                        ceilings.scratch(),
                        ceilings
                            .scratch_poll()
                            .unwrap_or(crate::SCRATCH_POLL_INTERVAL),
                        stopping,
                        &ending,
                    )
                })
            });
            let ended = launched
                .map(|handle| handle.draining(routing))
                .and_then(SandboxHandle::wait_reporting);
            drop(finished);
            let verdict = watching.map_or(ScratchVerdict::Within, |watching| {
                watching
                    .join()
                    .expect("the scratch watchdog does not panic")
            });
            (ended, verdict)
        });
        // The directory is handed back rather than discarded here. A large
        // semantic capture *spilled* into it, and the terminal boundary has
        // not read that spill yet: removing it now would delete the value the
        // record is about to name. Removal is still a recorded fact, taken as
        // soon as the observation that needs it is done.
        let (outcome, streams, fallbacks) = match ended {
            Ok((outcome, streams, fallbacks)) => {
                (AttemptOutcome::Ended(outcome), streams, fallbacks)
            }
            Err(error) => (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(error)),
                DrainedStreams::default(),
                Vec::new(),
            ),
        };
        (outcome, streams, Some(directory), verdict, fallbacks)
    }

    /// Observes, classifies, harvests, cleans up, and records — in that order,
    /// because every step but the first depends on the one before it.
    #[expect(
        clippy::too_many_arguments,
        reason = "these are the terminal facts of one attempt, measured at the \
                  boundaries where they are true; passing them as a struct would \
                  only give the same list another name"
    )]
    fn finish<Q: PhysicalObjectStore>(
        &self,
        target: &ContentStore<Q>,
        plan: &ActivationPlan,
        waking: &Waking,
        view: &ExecutionView,
        attempt_root: &Path,
        attempted: AttemptedOutcome,
        elapsed: ObservationDuration,
        observed_at: ObservationTimestamp,
        record: &mut TerminalRecording<'_>,
        diagnosing: bool,
    ) -> Result<Attempt, ObservationFailure> {
        let AttemptedOutcome {
            outcome,
            secrets,
            mut streams,
            capture_directory,
            scratch,
            scratch_cleanup,
            caches,
        } = attempted;

        let scratch_stop = scratch.diagnostic();

        // The streams first, and before anything that can fail. Everything
        // below can lose the ability to observe this attempt — a view that
        // cannot be walked, a value that cannot be preserved, a terminal group
        // the store refuses — and when it does, what the readers already had is
        // the only thing left to say. It is held here so those paths have it.
        let drained = Self::observe_streams(target, plan, &mut streams)?;
        // Now that every capture has been read out of it — a spill included —
        // the transport's private directory goes. Removal is part of the
        // recorded terminal fact rather than a step a caller is trusted to
        // have taken.
        let capture_cleanup =
            capture_directory.map_or(CleanupOutcome::Removed, EphemeralCaptureDirectory::discard);

        match self.terminalize(
            target,
            plan,
            waking,
            view,
            attempt_root,
            Attempted {
                outcome,
                secrets,
                capture_cleanup: capture_cleanup.merged(scratch_cleanup),
                scratch,
                unpublished_caches: caches.iter().filter_map(CacheReport::unpublished).collect(),
            },
            &drained,
            elapsed,
            observed_at,
            record,
        ) {
            Ok(attempt) => Ok(Attempt {
                caches,
                scratch_stop,
                ..attempt
            }),
            Err(cause) => {
                // A staged attempt's streams may be a stopped member's
                // partial output, which must never reach the CAS.
                if diagnosing {
                    diagnose(self.content, self.registry, waking, &drained);
                }
                Err(cause)
            }
        }
    }

    /// Everything from the observed streams to the recorded terminal group.
    #[expect(
        clippy::too_many_arguments,
        reason = "these are the terminal facts of one attempt, measured at the \
                  boundaries where they are true; passing them as a struct would \
                  only give the same list another name"
    )]
    fn terminalize<Q: PhysicalObjectStore>(
        &self,
        target: &ContentStore<Q>,
        plan: &ActivationPlan,
        waking: &Waking,
        view: &ExecutionView,
        attempt_root: &Path,
        attempted: Attempted,
        drained: &[(StreamName, ObservedStream)],
        elapsed: ObservationDuration,
        observed_at: ObservationTimestamp,
        record: &mut TerminalRecording<'_>,
    ) -> Result<Attempt, ObservationFailure> {
        let Attempted {
            outcome,
            secrets,
            capture_cleanup,
            scratch,
            unpublished_caches,
        } = attempted;
        let path_slots = observe_slots(target, view, plan.slots())?;
        let candidates = merged_candidates(plan, &path_slots, drained);

        // A breach outranks whatever the wait saw. The group was ended for it,
        // so the recorded exit is the engine's own doing, and reporting the
        // payload's status would attribute GIWRI's decision to the command.
        let mut outcome_set = None;
        let classification = if drained.iter().any(|(_, observed)| observed.breached()) {
            TerminalClassification::detailed(DispositionDetail::stdio_capture_limit_exceeded())
        } else if let Some(breach) = scratch.detail() {
            // The same reason: the watchdog stopped the payload, so the exit
            // it ended with is the engine's doing rather than the command's.
            TerminalClassification::detailed(breach)
        } else if let Some(contract) = plan.outcome_contract() {
            let values = selector_values(target, contract, &candidates)?;
            let classified = crate::classify_outcome_set(&outcome, &candidates, contract, &values)
                .expect("merged candidates observe each declared slot once");
            outcome_set = classified
                .outcomes
                .zip(classified.selection)
                .map(|(set, selection)| (set, selection, classified.resolved_slots));
            classified.classification
        } else {
            classify(&outcome, &candidates)
        };

        let retains = self.retention.retains(classification.disposition());
        // A diagnostic fragment is failure evidence, and a Waking that resolved
        // has no failure to explain. Both conditions are asked, and they are
        // different questions: the retention policy decides whether this
        // attempt keeps evidence at all, and the disposition decides whether
        // there is anything to keep evidence *for*. Harvested writable state
        // asks only the first, because a resolved attempt's `create` scope is
        // ordinary retained state rather than a diagnosis.
        let stdio = preserve_streams(
            target,
            drained,
            retains && classification.disposition() != Disposition::Resolved,
        )?;

        let harvested = if retains {
            harvest_evidence(target, view)?
        } else {
            Vec::new()
        };

        // Cleanup is last among the observations and first among the effects:
        // nothing above may read the view afterwards, and the outcome is a
        // recorded field rather than a silently swallowed failure.
        let cleanup = discard(view, attempt_root);

        let result = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            waking.waking(),
            plan.activation(),
            classification.clone(),
            outcome,
            candidates,
            stdio,
            self.retention,
            harvested,
            cleanup.merged(capture_cleanup),
            secrets,
            observed_at,
            elapsed,
        )
        .with_unpublished_caches(unpublished_caches);

        let fate = Self::fate(plan, waking, &classification, &result).map(|fate| {
            match (fate, outcome_set) {
                (ActivationFate::Resolved(_), Some((set, evidence, slots))) => {
                    ActivationFate::Resolved(
                        ActivationResolution::new(
                            plan.mint_record(RecordKind::ActivationResolution),
                            plan.activation(),
                            crate::Basis::Waking(waking.waking()),
                            slots,
                        )
                        .with_outcome_set(set, evidence)
                        .in_continuation(plan.continuation()),
                    )
                }
                (fate, _) => fate,
            }
        });
        record(&result, fate.as_ref())?;
        Ok(Attempt {
            waking: waking.clone(),
            result,
            fate,
            caches: Vec::new(),
            scratch_stop: None,
        })
    }

    /// Takes what each reader observed, preserving a semantic capture at once
    /// because it is a candidate *value* and classification is about to ask
    /// whether the contract was satisfied.
    ///
    /// A stream whose reader could not be joined, or whose capture the engine
    /// could not keep, is an observation failure rather than a contract one:
    /// the payload did what it did, and this side failed to watch it.
    fn observe_streams<Q: PhysicalObjectStore>(
        target: &ContentStore<Q>,
        plan: &ActivationPlan,
        streams: &mut DrainedStreams,
    ) -> Result<Vec<(StreamName, ObservedStream)>, ObservationFailure> {
        let mut observed = Vec::with_capacity(2);
        for stream in StreamName::ALL {
            let Some(capture) = streams.take(stream) else {
                observed.push((stream, ObservedStream::undrained()));
                continue;
            };
            let capture = capture.map_err(ObservationFailure::Streams)?;
            // A breached capture is no value, so it is no candidate: the
            // bytes held are one past a ceiling rather than the whole of what
            // the payload said, and observing them would offer part of a
            // statement as the statement.
            // A breached capture is no value, so it is no candidate whether or
            // not a slot claimed the stream: the bytes held are one past a
            // ceiling rather than the whole of what the payload said, and
            // observing them would offer part of a statement as the statement.
            let candidate = plan
                .stream_slot(stream)
                .filter(|_| !capture.breached())
                .map(|(name, slot)| {
                    let bytes = resident(capture.head())?;
                    observe_stream_slot(target, name, slot, &bytes)
                })
                .transpose()?;
            observed.push((stream, ObservedStream::drained(capture, candidate)));
        }
        Ok(observed)
    }

    /// The Activation's semantic fate, when this attempt determines it.
    fn fate(
        plan: &ActivationPlan,
        waking: &Waking,
        classification: &TerminalClassification,
        result: &WakingResult,
    ) -> Option<ActivationFate> {
        if !classification.settles_activation(result.outcome(), plan.authority()) {
            return None;
        }
        Some(match classification.disposition() {
            Disposition::Resolved => ActivationFate::Resolved(
                ActivationResolution::of_candidates(
                    plan.mint_record(RecordKind::ActivationResolution),
                    plan.activation(),
                    waking.waking(),
                    result.candidates(),
                )
                .in_continuation(plan.continuation()),
            ),
            disposition => ActivationFate::Terminal(
                TerminalDisposition::new(
                    plan.mint_record(RecordKind::TerminalDisposition),
                    plan.activation(),
                    disposition,
                )
                .in_continuation(plan.continuation()),
            ),
        })
    }
}

/// How one attempt's checked terminal group becomes durable: recorded into
/// the CAS for an ordinary attempt, staged and claimed for a gated one.
type TerminalRecording<'a> =
    dyn FnMut(&WakingResult, Option<&ActivationFate>) -> Result<(), ObservationFailure> + 'a;

/// What a fail-fast group member's attempt answers to (plan §4.8).
///
/// The engine's arbiter implements it; the executor knows nothing of groups,
/// only that its Waking, its launch and its settlement each pass through
/// here.
pub trait SettlementGate: Sync {
    /// Runs `admit` — the Waking's admission — unless the member's stop
    /// claim came first, holding whatever makes that check atomic with a
    /// stop.
    ///
    /// # Errors
    ///
    /// Returns what `admit` refused with.
    fn admit_waking(
        &self,
        admit: &mut dyn FnMut() -> Result<Finalized, ExecutionRecordError>,
    ) -> Result<WakingAdmission<Finalized>, ExecutionRecordError>;

    /// The request that stops this member's running process.
    fn stop_request(&self) -> &StopRequest;

    /// Admits the member's settlement claim for `binding`, unless its stop
    /// claim came first.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that kept the claim from being admitted.
    fn claim_settlement(
        &self,
        binding: &SettlementBinding,
    ) -> Result<SettlementArbitration, giwri_store::StoreError>;

    /// Runs `record` — the admission of a result that leaves the member open
    /// to another attempt — unless its stop claim came first.
    ///
    /// # Errors
    ///
    /// Returns what `record` refused with.
    fn record_open(
        &self,
        record: &mut dyn FnMut() -> Result<(), giwri_store::StoreError>,
    ) -> Result<SettlementArbitration, giwri_store::StoreError>;
}

/// What a gated attempt came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StagedOutcome {
    /// Its settlement won (or nothing gated it): the outcome is recorded.
    Settled(ActivationOutcome),
    /// A stop claim won: the member closes `cancelled` with this fate, and
    /// nothing it made reached the CAS. `waking` is the attempt it had
    /// started, or `None` when it was stopped before its Waking.
    Cancelled {
        /// The Waking the stopped member had, if it had started.
        waking: Option<WakingId>,
        /// The stable `cancelled` fate its stop claim names.
        cancelled: RecordId,
    },
}

impl StagedOutcome {
    /// The recorded outcome, or `None` for a cancelled member.
    #[must_use]
    pub fn settled(self) -> Option<ActivationOutcome> {
        match self {
            Self::Settled(outcome) => Some(outcome),
            Self::Cancelled { .. } => None,
        }
    }

    /// A cancelled member's started Waking, if any, and its `cancelled`
    /// fate; `None` for a recorded outcome.
    #[must_use]
    pub const fn stopped(&self) -> Option<(Option<WakingId>, RecordId)> {
        match self {
            Self::Settled(_) => None,
            Self::Cancelled { waking, cancelled } => Some((*waking, *cancelled)),
        }
    }
}

/// What one authorized attempt came to, minus the streams the terminal path is
/// handed separately.
struct Attempted {
    outcome: AttemptOutcome,
    secrets: SecretDeliveryProvenance,
    /// Every private directory's removal, merged: the capture transport's and
    /// the scratch surface's.
    capture_cleanup: CleanupOutcome,
    scratch: ScratchVerdict,
    unpublished_caches: Vec<UnpublishedCache>,
}

/// One stream's reader answer, beside the slot observation it produced.
#[derive(Debug)]
struct ObservedStream {
    capture: Option<StreamCapture>,
    candidate: Option<SlotObservation>,
}

impl ObservedStream {
    const fn drained(capture: StreamCapture, candidate: Option<SlotObservation>) -> Self {
        Self {
            capture: Some(capture),
            candidate,
        }
    }

    /// A stream nothing drained, which is every stream of an attempt that
    /// never reached a launch.
    const fn undrained() -> Self {
        Self {
            capture: None,
            candidate: None,
        }
    }

    /// Whether a semantic capture exceeded its ceiling.
    fn breached(&self) -> bool {
        self.capture.as_ref().is_some_and(StreamCapture::breached)
    }
}

/// Records a diagnostic fragment for a Waking whose outcome the engine
/// could not observe.
///
/// Its own failure is *logged and not escalated*, which is the whole of why
/// it is separated from the terminal path: a Waking that could not be
/// diagnosed is not thereby a Waking that reached a different outcome, and
/// escalating here would convert a storage fault into a second, invented
/// story about the attempt. The named case is `ObservationFailure::Record`,
/// where the store has *just* refused the terminal group — the fragment is
/// attempted anyway, because a store that refuses one write may accept
/// another, and losing the diagnosis on the assumption it will not is
/// giving up a fact for free.
#[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
fn diagnose<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    waking: &Waking,
    drained: &[(StreamName, ObservedStream)],
) where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    // Nothing was drained, so there is nothing to say. A Waking that never
    // launched is here too, and a fragment for one would be a record of
    // silence rather than of a payload.
    if drained
        .iter()
        .all(|(_, observed)| observed.capture.is_none())
    {
        return;
    }
    let Ok(stdio) = preserve_streams(content, drained, true) else {
        return;
    };
    let fragment = StdioFragment::new(
        RecordId::generate(RecordKind::StdioFragment),
        waking.waking(),
        &stdio,
    );
    drop(record_stdio_fragment(content, registry, &fragment));
}

/// Turns what each reader observed into the durable per-stream facts,
/// keeping a fragment only when this attempt's evidence retention says to.
///
/// The mode and its ceiling come from the *capture* rather than from the
/// plan, because the capture is what actually happened: a fragment written
/// after the engine stopped watching has no plan to consult, and one read
/// against a plan a later build interpreted differently would state a
/// contract the reader never ran under.
fn preserve_streams<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    observed: &[(StreamName, ObservedStream)],
    retains: bool,
) -> Result<StdioFacts, ObservationFailure> {
    // Both streams start as the undrained fact and are overwritten by
    // whatever their reader observed. Total over the two rather than
    // assembled from whatever the loop happened to insert: every command
    // Waking has exactly two streams, and a reader of the record should
    // never have to decide what an absent entry meant.
    let mut facts = BTreeMap::from([
        (StreamName::Stdout, StreamFact::undrained()),
        (StreamName::Stderr, StreamFact::undrained()),
    ]);
    for (stream, observed) in observed {
        let Some(capture) = observed.capture.as_ref() else {
            continue;
        };
        let (retention, limit) = match capture.mode() {
            CaptureMode::Semantic { limit } => (CaptureRetention::Semantic, limit),
            // The window's own sum, so a reader can tell a fragment that
            // filled it from one that merely ended.
            CaptureMode::Diagnostic => (
                CaptureRetention::Diagnostic,
                (giwri_sandbox::DIAGNOSTIC_HEAD_BYTES + giwri_sandbox::DIAGNOSTIC_TAIL_BYTES)
                    as u64,
            ),
            CaptureMode::Discard => (CaptureRetention::Discard, 0),
        };
        let (head, tail, retained) = match (retention, observed.candidate.as_ref()) {
            // A semantic capture that satisfied its slot is a value, and
            // the candidate already holds its identity: the fact points at
            // the same content rather than preserving it a second time.
            (CaptureRetention::Semantic, Some(candidate)) => (
                candidate.candidate().map(SlotCandidate::value),
                None,
                capture.retained(),
            ),
            // A semantic capture that produced no value — breached, or
            // refused by its adapter — leaves whatever it held as *failure
            // evidence and nothing else*, under this attempt's ordinary
            // evidence retention.
            (CaptureRetention::Semantic, None) if retains && capture.retained() > 0 => (
                Some(kept(content, &resident(capture.head())?)?),
                None,
                capture.retained(),
            ),
            (CaptureRetention::Diagnostic, _) if retains && capture.retained() > 0 => {
                let tail = if capture.tail().is_empty() {
                    None
                } else {
                    Some(kept(content, capture.tail())?)
                };
                (
                    Some(kept(content, &resident(capture.head())?)?),
                    tail,
                    capture.retained(),
                )
            }
            // Nothing kept, so nothing retained. A resolved Waking's
            // diagnostic fragment, a discarded stream, an attempt whose
            // retention keeps nothing, and a stream that said nothing at
            // all all land here — and `retained_bytes` is what this record
            // holds rather than what the reader saw, so it is zero for
            // every one of them. Recording the empty file value for the
            // silent case would additionally hand a reader asking "what did
            // it say?" a digest whose answer is "nothing".
            _ => (None, None, 0),
        };
        facts.insert(
            *stream,
            StreamFact::new(
                retention,
                capture.complete(),
                capture.truncated(),
                retained,
                limit,
                head,
                tail,
            ),
        );
    }
    Ok(StdioFacts::new(
        facts[&StreamName::Stdout].clone(),
        facts[&StreamName::Stderr].clone(),
    ))
}

/// Preserves one fragment of retained stream evidence.
fn kept<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    bytes: &[u8],
) -> Result<giwri_domain::ContentDigest, ObservationFailure> {
    Ok(content
        .preserve(DigestDomain::FileContent, bytes)
        .map_err(SlotObservationError::Storage)?
        .digest())
}

fn build_reuse_decision(
    plan: &ActivationPlan,
    key: Option<crate::reuse_key::ReuseKey>,
    answer: ReuseAnswer,
    classified: bool,
) -> ReuseDecision {
    let id = plan.mint_record(RecordKind::ReuseDecision);
    match (answer, classified) {
        (ReuseAnswer::Hit { source, witnesses }, true) => {
            ReuseDecision::hit_with_outcome_witnesses(id, plan.activation(), key, source, witnesses)
        }
        (answer, _) => ReuseDecision::new(id, plan.activation(), key, answer),
    }
    .in_continuation(plan.continuation())
}

/// The one refusal for every way the recorded histories could not be read.
///
/// A named function rather than a closure at each site, and for the reason the
/// distinction matters here: reuse planning reads history in two places — the
/// input set the contract is computed from, and the `Waking` family the source
/// projection scans — and both mean the same thing. Neither is a *miss*: a
/// search that could not be performed has established nothing, and recording
/// `no_source` for it would put a fabricated search into history.
fn unreadable_histories(error: LookupFailure) -> ExecutionFailure {
    ExecutionFailure::Lookup(Box::new(error))
}

/// The refusal a substitution group the store would not accept becomes.
fn unrecorded_substitution(error: SubstitutionError) -> ExecutionFailure {
    ExecutionFailure::Substitution(Box::new(error))
}

/// One reason the capture transport could not be established, as the engine's
/// own words.
///
/// A named function rather than a closure at each call site, and not because
/// it is shared: a closure inside a method of the sandbox-generic [`Executor`]
/// is instantiated once per sandbox implementation, and only the instantiation
/// whose tests provoke the failure is ever measured. One function is one thing
/// to exercise, whatever the executor was built over.
fn unestablishable(error: impl fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// The bytes a capture holds, read back from its spill when it has one.
fn resident(head: &CapturedBytes) -> Result<Vec<u8>, SlotObservationError> {
    match head {
        CapturedBytes::Resident(bytes) => Ok(bytes.clone()),
        CapturedBytes::Spilled(path) => {
            std::fs::read(path).map_err(|source| SlotObservationError::Unreadable {
                slot: Name::new("stream").expect("'stream' is a canonical name"),
                path: path.clone(),
                source,
            })
        }
    }
}

/// The declared slots' observations, in declared order, from both adapters.
///
/// Order is the declared one rather than "paths, then streams": classification
/// reports the *first* unsatisfied slot, and a reader comparing two Wakings of
/// one Summon should not see that answer move because a slot changed adapter.
fn merged_candidates(
    plan: &ActivationPlan,
    path_slots: &[SlotObservation],
    drained: &[(StreamName, ObservedStream)],
) -> Vec<SlotObservation> {
    let mut ordered = Vec::with_capacity(plan.slots().len());
    for name in plan.slots().keys() {
        if let Some(found) = path_slots.iter().find(|observed| observed.slot() == name) {
            ordered.push(found.clone());
            continue;
        }
        if let Some(found) = drained.iter().find_map(|(_, observed)| {
            observed
                .candidate
                .as_ref()
                .filter(|candidate| candidate.slot() == name)
        }) {
            ordered.push(found.clone());
        }
    }
    ordered
}

/// What one authorized attempt came to, and what its secret delivery was.
///
/// The two travel together because they are observed together: a terminal
/// `WakingResult` records both, and an attempt that never launched because a
/// secret could not be delivered has provenance to record precisely *because*
/// it did not launch.
struct AttemptedOutcome {
    outcome: AttemptOutcome,
    secrets: SecretDeliveryProvenance,
    /// What the payload's own streams came to, empty for every attempt that
    /// never reached a launch.
    streams: DrainedStreams,
    /// The capture transport's private directory, still standing because a
    /// spilled capture is read out of it at the terminal boundary. Its removal
    /// is a recorded fact rather than an assumption, taken there.
    capture_directory: Option<EphemeralCaptureDirectory>,
    /// What the scratch watchdog concluded, `within` for every attempt that
    /// had no scratch surface to watch.
    scratch: ScratchVerdict,
    /// The scratch directory's removal, `removed` for every attempt that never
    /// made one.
    scratch_cleanup: CleanupOutcome,
    /// What each cache binding came to, empty for every attempt that never
    /// reached a launch.
    caches: Vec<CacheReport>,
}

impl AttemptedOutcome {
    /// A requirement the engine could not resolve at all.
    ///
    /// Only the failing requirement's provenance is stated. The engine knows it
    /// was not resolved; it does not know what would have become of the ones it
    /// never reached, and a record that claimed otherwise would be inventing.
    fn unresolved(runtime: EffectiveRuntime<'_>, failure: &SecretResolutionFailure) -> Self {
        let secrets = runtime
            .definition()
            .secret(failure.reference())
            .map(|requirement| {
                SecretDeliveryProvenance::of(vec![SecretProvenance::unresolved(
                    requirement,
                    "engine-private",
                )])
            })
            .unwrap_or_default();
        Self {
            outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
                reference: failure.reference().clone(),
                reason: SecretUnavailable::of_resolution(failure.reason()),
                diagnostic: None,
            }),
            secrets,
            streams: DrainedStreams::default(),
            capture_directory: None,
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: Vec::new(),
        }
    }

    /// A requirement that resolved and could not be delivered, which §8.2
    /// classifies identically: the payload did not launch.
    ///
    /// The provenance is the refusal's own, for the same reason `unresolved`
    /// reconstructs one from the definition: §8.3 retains whether delivery
    /// succeeded for every declared requirement, and a Waking that failed to
    /// deliver a credential is precisely when an operator needs to read which
    /// one. The adapter accumulated it while delivering, so nothing here has to
    /// rebuild it.
    fn undelivered(refusal: &DeliveryRefusal) -> Self {
        Self {
            outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
                reference: refusal.reference().clone(),
                reason: SecretUnavailable::of_delivery(refusal.failure()),
                // The refusal's own words are worth reading and are not worth
                // writing down: a delivery failure can render a filesystem
                // error, and a filesystem error renders a path.
                diagnostic: Some(refusal.to_string()),
            }),
            secrets: refusal.provenance().clone(),
            streams: DrainedStreams::default(),
            capture_directory: None,
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: Vec::new(),
        }
    }

    /// A launch the sandbox side refused before any payload ran: its secrets
    /// as delivered, its capture directory for the caller to discard, and no
    /// scratch directory made, so none to remove.
    fn refused(
        refusal: giwri_sandbox::SandboxError,
        secrets: SecretDeliveryProvenance,
        capture_directory: EphemeralCaptureDirectory,
    ) -> Self {
        Self {
            outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(refusal)),
            secrets,
            streams: DrainedStreams::default(),
            capture_directory: Some(capture_directory),
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: Vec::new(),
        }
    }

    /// A placement §8.0 would not admit, or that the filesystem refused.
    ///
    /// Nothing was written: [`EphemeralSecretDirectory::create`] removes a
    /// refused directory before returning, so there is no residue and the
    /// cleanup outcome is `removed` rather than a claim about a directory that
    /// never held anything.
    fn unplaceable(error: &PlacementError) -> Self {
        Self {
            outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
                reference: Name::new("ephemeral-placement")
                    .expect("'ephemeral-placement' is a canonical name"),
                reason: SecretUnavailable::of_placement(error),
                diagnostic: Some(error.to_string()),
            }),
            secrets: SecretDeliveryProvenance::default().with_cleanup(CleanupOutcome::Removed),
            streams: DrainedStreams::default(),
            capture_directory: None,
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: Vec::new(),
        }
    }

    /// A capture transport the engine could not establish.
    ///
    /// No payload ran, and — this is the whole reason the code exists — the
    /// engine could not have enforced the ceiling it was about to record. A
    /// ceiling this side cannot enforce is not a ceiling, so the refusal
    /// happens before the launch rather than the claim being weakened after it.
    fn unenforceable(detail: &io::Error) -> Self {
        Self {
            outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::CaptureUnenforceable {
                detail: detail.to_string(),
            }),
            secrets: SecretDeliveryProvenance::default(),
            streams: DrainedStreams::default(),
            capture_directory: None,
            scratch: ScratchVerdict::Within,
            scratch_cleanup: CleanupOutcome::Removed,
            caches: Vec::new(),
        }
    }
}

/// The source an executor that was given none resolves through.
///
/// It answers [`crate::SecretUnresolved::Unconfigured`] for everything, which
/// is the truthful answer: an engine holding no configured selection has not
/// failed to find a credential, it was never told where to look. A Runtime that
/// declares no requirement never reaches it.
static NO_SECRET_SOURCE: InvocationSecretSource = InvocationSecretSource::empty();

/// The non-secret environment one realization contributes, as a map.
///
/// Takes a trait object rather than `impl RuntimeRealization`: this is a
/// small, non-perf-critical helper called from exactly one seam (below), and
/// a generic here would monomorphize separately per calling crate for the
/// concrete realization type each one routes through, which is a known
/// source-coverage instrumentation gap for cross-crate generics rather than
/// a difference in what actually runs.
// clone-accepted: the least-authority conformance module recomputes this map as its oracle on purpose; making this pub(crate) for it would have the test check the seam against itself
fn provider_default(realization: &dyn RuntimeRealization) -> BTreeMap<String, String> {
    realization
        .environment()
        .iter()
        .map(|contribution| {
            (
                contribution.name().as_str().to_owned(),
                contribution.value().as_str().to_owned(),
            )
        })
        .collect()
}

/// Removes the private execution state, reporting what happened either way.
fn discard(view: &ExecutionView, attempt_root: &Path) -> CleanupOutcome {
    // Scratch needs no separate pass: it lives inside the view, and removing
    // the view removes it. It was already excluded from the candidate set by
    // structure rather than by a filter, so there is nothing here that could
    // retain it by mistake.
    if let Err(error) = view.discard() {
        return CleanupOutcome::Failed(format!("{}: {error}", view.root().display()));
    }
    match std::fs::remove_dir_all(attempt_root) {
        Ok(()) => CleanupOutcome::Removed,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => CleanupOutcome::Removed,
        Err(error) => CleanupOutcome::Failed(format!("{}: {error}", attempt_root.display())),
    }
}

/// One completed attempt, and everything it made authoritative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    waking: Waking,
    result: WakingResult,
    fate: Option<ActivationFate>,
    caches: Vec<CacheReport>,
    scratch_stop: Option<String>,
}

impl Attempt {
    /// The authorization this attempt ran under.
    #[must_use]
    pub const fn waking(&self) -> &Waking {
        &self.waking
    }

    /// The terminal fact of the attempt.
    #[must_use]
    pub const fn result(&self) -> &WakingResult {
        &self.result
    }

    /// The Activation's semantic fate, absent when this attempt left the
    /// Activation unresolved.
    #[must_use]
    pub const fn fate(&self) -> Option<&ActivationFate> {
        self.fate.as_ref()
    }

    /// The disposition this attempt was classified as.
    #[must_use]
    pub fn disposition(&self) -> Disposition {
        self.result.classification().disposition()
    }

    /// What each of the Waking's cache bindings came to, in declaration
    /// order; none for a Waking that never reached a launch.
    #[must_use]
    pub fn cache_reports(&self) -> &[CacheReport] {
        &self.caches
    }

    /// Whether this attempt left the Activation open to another one.
    #[must_use]
    pub const fn left_activation_unresolved(&self) -> bool {
        self.fate.is_none()
    }
}

/// What planning an Activation came to.
///
/// `execute` used to answer with an [`Attempt`], which holds a non-optional
/// `Waking` and `WakingResult` — neither of which exists when the Activation is
/// resolved by substitution. Widening `Attempt` with optionals would have made
/// every reader of an ordinary attempt handle an absence that cannot occur, so
/// the two answers are two rows instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationOutcome {
    /// A physical attempt was authorized and observed.
    ///
    /// Boxed so callers of the common outcome do not pay for an entire
    /// Waking/result pair when the attempt branch is the rarer, larger shape.
    Attempted(Box<Attempt>),
    /// An eligible prior resolution was substituted. No process ran, no Waking
    /// exists, and no fault decision was evaluated.
    Substituted {
        /// The decision that reached the substitution, boxed to bound enum size.
        decision: Box<ReuseDecision>,
        /// The current-run resolution it produced.
        resolution: ActivationResolution,
    },
}

impl ActivationOutcome {
    /// The Activation's semantic fate, when this outcome settled it.
    #[must_use]
    pub fn resolution(&self) -> Option<&ActivationResolution> {
        match self {
            Self::Attempted(attempt) => attempt.fate().and_then(ActivationFate::resolution),
            Self::Substituted { resolution, .. } => Some(resolution),
        }
    }

    /// The decision that reached a substitution, absent for an attempt.
    ///
    /// An attempt's *own* reuse decision, when it had one, is recorded beside
    /// the Waking it authorized rather than carried here: this answers only
    /// "was this outcome a substitution, and which one".
    #[must_use]
    pub fn decision(&self) -> Option<&ReuseDecision> {
        match self {
            Self::Substituted { decision, .. } => Some(decision.as_ref()),
            Self::Attempted(_) => None,
        }
    }

    /// The disposition this outcome reached.
    ///
    /// A substitution is `resolved` by construction: the whole of what a hit
    /// decides is that this Activation's values are a prior resolution's, and
    /// there is no other class it could have reached.
    #[must_use]
    pub fn disposition(&self) -> Disposition {
        match self {
            Self::Attempted(attempt) => attempt.disposition(),
            Self::Substituted { .. } => Disposition::Resolved,
        }
    }

    /// The attempt this outcome authorized, absent for a substitution.
    ///
    /// Asked rather than matched on, so a caller that only needs to *name* the
    /// attempt does not have to know there is a second row at all.
    #[must_use]
    pub fn waking(&self) -> Option<WakingId> {
        match self {
            Self::Attempted(attempt) => Some(attempt.waking().waking()),
            Self::Substituted { .. } => None,
        }
    }

    /// The engine's own account of an end it brought about itself: a *known*
    /// non-launch, or a stop by the scratch watchdog.
    ///
    /// The durable record keeps the registered detail code; this prose is
    /// live-only, and a caller wanting to show an operator the reason has
    /// this one chance at it. A substitution has none: nothing was launched
    /// and nothing failed to launch either.
    #[must_use]
    pub fn engine_diagnostic(&self) -> Option<String> {
        match self {
            Self::Attempted(attempt) => match attempt.result().outcome() {
                AttemptOutcome::NeverLaunched(failure) => Some(failure.to_string()),
                AttemptOutcome::Ended(_) => attempt.scratch_stop.clone(),
            },
            Self::Substituted { .. } => None,
        }
    }

    /// The physical attempt this outcome is.
    ///
    /// # Panics
    ///
    /// Panics when the Activation was substituted. Deliberately a panic rather
    /// than an accessor answering `None`: a caller that arranged a physical
    /// attempt and was handed a substitution has had its premise falsified, and
    /// quietly answering an absence would let it go on asserting about nothing.
    /// Production code matches on the outcome instead — the substituted arm is
    /// a resolution to push downstream, not an error.
    #[must_use]
    pub fn expect_attempted(self) -> Attempt {
        match self {
            Self::Attempted(attempt) => *attempt,
            Self::Substituted { .. } => {
                panic!("this Activation was resolved by substitution, not attempted")
            }
        }
    }
}

/// The engine could not observe what became of an authorized attempt.
#[derive(Debug)]
enum ObservationFailure {
    Slots(SlotObservationError),
    /// A stream's own reader could not be joined, or could not keep what it
    /// read. The payload did what it did; this side failed to watch it.
    Streams(io::Error),
    Harvest(HarvestEvidenceError),
    Record(ExecutionRecordError),
}

impl From<SlotObservationError> for ObservationFailure {
    fn from(value: SlotObservationError) -> Self {
        Self::Slots(value)
    }
}

impl From<HarvestEvidenceError> for ObservationFailure {
    fn from(value: HarvestEvidenceError) -> Self {
        Self::Harvest(value)
    }
}

impl From<ExecutionRecordError> for ObservationFailure {
    fn from(value: ExecutionRecordError) -> Self {
        Self::Record(value)
    }
}

impl fmt::Display for ObservationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Slots(error) => error.fmt(f),
            Self::Streams(error) => write!(f, "a payload stream could not be observed: {error}"),
            Self::Harvest(error) => error.fmt(f),
            Self::Record(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ObservationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Slots(error) => Some(error),
            Self::Streams(error) => Some(error),
            Self::Harvest(error) => Some(error),
            Self::Record(error) => Some(error),
        }
    }
}

/// Why one attempt did not produce an ordinary terminal record.
///
/// None of these is a workflow outcome. Two of them mean no Waking exists at
/// all; the third means one does and its outcome is unknown, which is a
/// recorded state rather than a failure class.
#[derive(Debug)]
pub enum ExecutionFailure {
    /// The private execution view could not be staged. No Waking exists, and
    /// this is an infrastructure/staging failure rather than a declared input
    /// the workflow did not provide.
    Staging(Box<AssemblyError>),
    /// The provider selected for this attempt's pinned Runtime — the
    /// bootstrap provider (R3) when it declares no source, or a hermetic
    /// provider such as OCI's (Milestone 2.2 O1) when it does — could not
    /// durably resolve a realization. No Waking exists: this is checked
    /// before authorization, exactly as a staging failure is.
    RuntimeUnavailable(Box<RuntimeResolutionError>),
    /// The recorded histories this store holds could not be read, so reuse
    /// planning reached no answer. Deliberately not a miss: a search that could
    /// not be performed has not established that no source exists, and
    /// recording `no_source` for it would put a fabricated search into history.
    /// No Waking exists.
    Lookup(Box<LookupFailure>),
    /// The Waking could not be made authoritative. No process was started,
    /// because nothing authorized one.
    Authorization(Box<ExecutionRecordError>),
    /// The substitution group could not be made authoritative. Nothing ran and
    /// nothing was recorded: the Activation is exactly as unresolved as it was.
    Substitution(Box<SubstitutionError>),
    /// A Waking is authoritative and the engine could not observe what became
    /// of it. The attempt **may have executed**; no terminal fact is recorded,
    /// and none may be inferred.
    Unobserved {
        /// The attempt whose outcome is now ambiguous.
        waking: WakingId,
        /// What prevented observation.
        cause: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl ExecutionFailure {
    /// The authorized attempt this failure left ambiguous, when there is one.
    ///
    /// `None` means no Waking was ever recorded, so nothing was authorized and
    /// nothing can have run.
    #[must_use]
    pub const fn ambiguous_waking(&self) -> Option<WakingId> {
        match self {
            Self::Staging(_)
            | Self::RuntimeUnavailable(_)
            | Self::Lookup(_)
            | Self::Authorization(_)
            | Self::Substitution(_) => None,
            Self::Unobserved { waking, .. } => Some(*waking),
        }
    }

    /// Whether a Waking was authorized before this failure, and therefore
    /// whether a process may have run.
    #[must_use]
    pub const fn may_have_executed(&self) -> bool {
        self.ambiguous_waking().is_some()
    }
}

impl fmt::Display for ExecutionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Staging(error) => write!(
                f,
                "the private execution view could not be staged, so no Waking was authorized: \
                 {error}"
            ),
            Self::RuntimeUnavailable(error) => write!(
                f,
                "the Runtime could not be durably resolved, so no Waking was \
                 authorized: {error}"
            ),
            Self::Lookup(error) => write!(
                f,
                "the recorded histories could not be read, so reuse planning reached no answer \
                 and no Waking was authorized: {error}"
            ),
            Self::Authorization(error) => write!(
                f,
                "the Waking could not be made authoritative, so no process was started: {error}"
            ),
            Self::Substitution(error) => write!(
                f,
                "the substitution could not be made authoritative, so the Activation is \
                 unresolved: {error}"
            ),
            Self::Unobserved { waking, cause } => write!(
                f,
                "{waking} is authoritative and may have executed; the engine could not observe \
                 what became of it: {cause}"
            ),
        }
    }
}

impl std::error::Error for ExecutionFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Staging(error) => Some(error),
            Self::RuntimeUnavailable(error) => Some(error),
            Self::Lookup(error) => Some(error),
            Self::Authorization(error) => Some(error),
            Self::Substitution(error) => Some(error),
            Self::Unobserved { cause, .. } => Some(cause.as_ref()),
        }
    }
}

/// The harvested evidence of one attempt, for a caller that wants it without
/// reaching through the record body.
#[must_use]
pub fn retained_evidence(attempt: &Attempt) -> &[HarvestedValue] {
    attempt.result().harvested()
}

/// Every declared slot's observation from one attempt.
#[must_use]
pub fn observed_slots(attempt: &Attempt) -> &[SlotObservation] {
    attempt.result().candidates()
}

/// The canonical JSON of each satisfied selector source of `contract`,
/// loaded through the store that just preserved it, for classification.
///
/// A source that is not satisfied is left out: it is a common slot, so the
/// classifier reports its own unsatisfied detail. A load that fails is this
/// side failing to observe the attempt, never a contract failure.
fn selector_values<Q: PhysicalObjectStore>(
    target: &ContentStore<Q>,
    contract: &crate::OutcomeContract,
    candidates: &[SlotObservation],
) -> Result<BTreeMap<Name, CanonicalJson>, ObservationFailure> {
    let sources = contract.selector_sources();
    let mut values = BTreeMap::new();
    for candidate in candidates
        .iter()
        .filter(|observed| sources.contains(observed.slot()))
        .filter_map(SlotObservation::candidate)
    {
        let bytes = target
            .load(&candidate.value())
            .map_err(SlotObservationError::Storage)?;
        let value =
            CanonicalJson::parse(&bytes).expect("the JSON adapter preserves only canonical JSON");
        values.insert(candidate.slot().clone(), value);
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::AttemptCoordinates;
    use crate::activation::ReuseOutcome;
    use crate::materialization_cache::CopyMechanism;
    use crate::resource_ceilings::{DEFAULT_CEILING, EffectiveResourceCeilings};
    use crate::reuse_decision::{MissReason, ReuseAnswer};
    use crate::runtime_fixture::any_effective_runtime;
    use crate::terminal::{AttemptAuthority, DetailCode, DispositionDetail};
    use crate::view_assembly::{BoundScope, ViewSpec};
    use giwri_domain::{
        ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, RecordId, RecordKind,
    };
    use giwri_grammar::{
        AmbiguousRetry, BindingKind, ConsumerRitualDocument, ConsumerSummon, Name, NameService,
        RuntimeDefinition, ViewPath,
    };
    use giwri_ritual::ValidatedConsumerRitual;
    use giwri_sandbox::{SandboxError, SandboxSpec, Unsandboxed};
    use giwri_store::AssumedDurable;
    use giwri_store::RecordTransaction as _;
    use giwri_store::{
        Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore,
        MemoryRecordRegistry, RegistryFailPoint,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical name")
    }

    fn view_path(value: &str) -> ViewPath {
        ViewPath::new(value).expect("an absolute view path")
    }

    /// One engine, complete enough to run attempts against real processes.
    struct Engine {
        _scratch: crate::execution_view::Scratch,
        root: PathBuf,
        store: Store,
        cache: MaterializationCache,
    }

    fn engine() -> Engine {
        let scratch = crate::execution_view::Scratch::new();
        let root = scratch.path().to_path_buf();
        let cache = MaterializationCache::with_mechanism(&root, CopyMechanism::Copying);
        Engine {
            _scratch: scratch,
            root,
            store: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
            cache,
        }
    }

    impl Engine {
        fn workspace(&self) -> PathBuf {
            self.root.join("work")
        }
    }

    /// A shared, ordered log of everything that happened, so an ordering
    /// invariant can be asserted as an ordering rather than as an outcome.
    type Timeline = Arc<Mutex<Vec<String>>>;

    fn note(timeline: &Timeline, entry: impl Into<String>) {
        timeline
            .lock()
            .expect("the timeline is not poisoned")
            .push(entry.into());
    }

    fn entries(timeline: &Timeline) -> Vec<String> {
        timeline
            .lock()
            .expect("the timeline is not poisoned")
            .clone()
    }

    /// Whether the timeline records that a payload was launched.
    ///
    /// One named helper rather than the same closure written at every site:
    /// the question is one invariant, asked the same way whether it is being
    /// asserted or denied, and a closure spelled once per assertion is one
    /// uncovered function for every test whose timeline holds no launch to
    /// run it against.
    fn launched(timeline: &Timeline) -> bool {
        entries(timeline)
            .iter()
            .any(|entry| entry.starts_with("launch:"))
    }

    /// Writes every registry boundary it crosses into the timeline, and may
    /// stop the first transaction it sees.
    #[derive(Debug)]
    struct Watching {
        timeline: Timeline,
        stop_at: Option<RegistryFailPoint>,
        armed: Mutex<bool>,
        /// When set, every *physical* insertion is refused once this is
        /// raised. It is raised at launch, so the Waking that authorized the
        /// attempt becomes durable and everything the terminal boundary tries
        /// to preserve afterwards does not.
        refusing_after: Option<Arc<AtomicBool>>,
    }

    impl Watching {
        fn recording(timeline: &Timeline) -> Arc<Self> {
            Arc::new(Self {
                timeline: Arc::clone(timeline),
                stop_at: None,
                armed: Mutex::new(false),
                refusing_after: None,
            })
        }

        fn stopping(timeline: &Timeline, point: RegistryFailPoint) -> Arc<Self> {
            Arc::new(Self {
                timeline: Arc::clone(timeline),
                stop_at: Some(point),
                armed: Mutex::new(true),
                refusing_after: None,
            })
        }

        /// An observer that refuses every physical insertion once `arm` is
        /// raised.
        fn refusing_after(timeline: &Timeline, arm: &Arc<AtomicBool>) -> Arc<Self> {
            Arc::new(Self {
                timeline: Arc::clone(timeline),
                stop_at: None,
                armed: Mutex::new(false),
                refusing_after: Some(Arc::clone(arm)),
            })
        }
    }

    impl DurabilityObserver for Watching {
        fn reach(&self, point: giwri_store::FailPoint) -> Continue {
            note(&self.timeline, format!("content:{point:?}"));
            match &self.refusing_after {
                Some(arm) if arm.load(Ordering::SeqCst) => Continue::Abort,
                Some(_) | None => Continue::Proceed,
            }
        }

        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            note(&self.timeline, format!("registry:{}", point.as_str()));
            let mut armed = self.armed.lock().expect("the arming is not poisoned");
            if self.stop_at == Some(point) && *armed {
                *armed = false;
                return Continue::Abort;
            }
            Continue::Proceed
        }
    }

    /// What a test sandbox does once it has been reached.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Behaviour {
        /// Run the payload through the development implementation.
        Run,
        /// Refuse, so a test can prove a launch *was* reached without one.
        Refuse,
        /// Close a directory inside the Waking's scratch to its own owner, so
        /// the watchdog cannot measure it, and run until stopped.
        CloseScratch,
    }

    /// The one sandbox every test uses, with every launch written into the
    /// timeline before it happens.
    ///
    /// This is what makes "no user process before its Waking is authoritative"
    /// an assertion about a process rather than about a return value: if the
    /// engine ever reached a launch, this recorded it.
    ///
    /// It is one type rather than three because [`Executor`] is generic over
    /// its sandbox and a generic function's coverage is measured per
    /// instantiation: three near-identical doubles would each leave the others'
    /// paths unmeasured while proving nothing extra.
    #[derive(Debug)]
    struct Watched {
        timeline: Timeline,
        behaviour: Behaviour,
        kind: SandboxKind,
        inner: Unsandboxed,
        /// Raised the moment a payload is launched, so a durability observer
        /// can refuse everything the *terminal boundary* preserves without
        /// refusing the Waking that authorized it.
        arm: Option<Arc<AtomicBool>>,
        /// The last specification this sandbox was asked to realize, so a test
        /// can assert what the payload would have been given without having to
        /// run one on a host that cannot sandbox.
        last: Mutex<Option<SandboxSpec>>,
    }

    impl Watched {
        fn running(timeline: &Timeline) -> Self {
            Self {
                timeline: Arc::clone(timeline),
                behaviour: Behaviour::Run,
                kind: SandboxKind::Unsandboxed,
                inner: Unsandboxed::new(),
                arm: None,
                last: Mutex::new(None),
            }
        }

        /// The same sandbox, raising `arm` when it launches.
        fn arming(timeline: &Timeline, arm: &Arc<AtomicBool>) -> Self {
            Self {
                arm: Some(Arc::clone(arm)),
                ..Self::running(timeline)
            }
        }

        /// The specification the last launch carried.
        fn last(&self) -> SandboxSpec {
            self.last
                .lock()
                .expect("the capture is not poisoned")
                .clone()
                .expect("a launch was reached")
        }

        fn refusing(timeline: &Timeline) -> Self {
            Self {
                behaviour: Behaviour::Refuse,
                ..Self::running(timeline)
            }
        }

        /// Claims kernel-enforced isolation without providing it, so the
        /// sandbox-root choice can be asserted on a host that cannot sandbox.
        fn claiming_isolation(timeline: &Timeline) -> Self {
            Self {
                kind: SandboxKind::LinuxNamespaces,
                ..Self::refusing(timeline)
            }
        }
    }

    impl Sandbox for Watched {
        fn kind(&self) -> SandboxKind {
            self.kind
        }

        fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
            note(&self.timeline, format!("launch:{}", spec.argv().join(" ")));
            *self.last.lock().expect("the capture is not poisoned") = Some(spec.clone());
            if let Some(arm) = &self.arm {
                arm.store(true, Ordering::SeqCst);
            }
            match self.behaviour {
                Behaviour::Run | Behaviour::CloseScratch => self.inner.launch(spec),
                Behaviour::Refuse => Err(SandboxError::Refused(
                    "this sandbox exists to record that it was reached".to_owned(),
                )),
            }
        }

        /// Every sandboxed launch is a stoppable one, because the scratch
        /// watchdog stops through it; recorded exactly as a plain launch is.
        fn launch_stoppable(
            &self,
            spec: &SandboxSpec,
            stop: &StopRequest,
        ) -> Result<SandboxHandle, SandboxError> {
            let Behaviour::CloseScratch = self.behaviour else {
                return self.launch(spec);
            };
            note(&self.timeline, "launch:closing its scratch");
            let directory = spec
                .scratch_directory()
                .expect("a sandboxed spec names one");
            let closed = directory.join("closed");
            std::fs::create_dir(&closed).expect("the scratch takes a directory");
            std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000))
                .expect("closed to its owner");
            // Started in the scratch itself: the root is the helper's to make,
            // and this stand-in has no helper.
            let payload = SandboxSpec::new(
                directory.to_path_buf(),
                vec![
                    "/bin/sh".to_owned(),
                    "-c".to_owned(),
                    "trap 'exit 75' TERM; while :; do sleep 1; done".to_owned(),
                ],
                spec.timeout(),
            )
            .scratch_in(directory.to_path_buf());
            self.inner.launch_stoppable(&payload, stop)
        }
    }

    /// The one variable the fixture secret source reads.
    ///
    /// Cargo sets it for every test binary it runs, so this is a real read of
    /// the real invoking environment rather than a value a test fabricated.
    const FIXTURE_VARIABLE: &str = "CARGO_PKG_NAME";

    /// A graph whose Runtime declares `secrets`, and whose one Summon runs
    /// `script`.
    fn secret_fixture(secrets: &str, script: &str) -> ValidatedConsumerRitual {
        let document = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\ndefault-runtime = \"agent\"\n\
             name = \"r\"\nentries = [\"build\"]\n[ritual.runtime.agent]\n{secrets}\
             [ritual.summon.build]\ncommand = [\"/bin/sh\", \"-c\", \"{script}\"]\n\
             ambiguous_retry = \"unsafe\"\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        let ritual = ConsumerRitualDocument::parse(&document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The plan and the pinned Runtime one secret fixture produces, which have
    /// to be built together because the plan borrows the graph's own Runtime.
    fn secret_plan(graph: &ValidatedConsumerRitual) -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &graph.ritual().summons[&name("build")],
            graph.runtime(&name("build")).expect("one pinned Runtime"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        )
    }

    /// A secret source that writes every reference it is asked for into the
    /// timeline before answering, so the ordering law can be asserted as an
    /// ordering rather than as an outcome.
    #[derive(Debug)]
    struct WatchedSecrets {
        timeline: Timeline,
        inner: InvocationSecretSource,
    }

    impl WatchedSecrets {
        fn configured(timeline: &Timeline, references: &[&str]) -> Self {
            let mut inner = InvocationSecretSource::new();
            for reference in references {
                inner = inner.selecting(
                    name(reference),
                    crate::process_environment::InvocationEnvironmentSelection::named(
                        FIXTURE_VARIABLE,
                    ),
                );
            }
            Self {
                timeline: Arc::clone(timeline),
                inner,
            }
        }
    }

    impl SecretSource for WatchedSecrets {
        fn class(&self) -> &'static str {
            self.inner.class()
        }

        fn resolve(
            &self,
            authority: &SecretAuthority,
            reference: &Name,
        ) -> Result<crate::secret_resolution::SecretValue, crate::SecretUnresolved> {
            note(&self.timeline, format!("secret:{reference}"));
            self.inner.resolve(authority, reference)
        }
    }

    fn fixture(body: &str) -> ValidatedConsumerRitual {
        let document = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\n{body}",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        let ritual = ConsumerRitualDocument::parse(&document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> ConsumerSummon {
        fixture(body).ritual().summons[&name("build")].clone()
    }

    /// The Runtime that Summon selects, resolved by the same graph rule
    /// execution uses rather than by a second copy of it.
    fn runtime_of(body: &str) -> RuntimeDefinition {
        fixture(body)
            .runtime(&name("build"))
            .expect("every declared Summon resolves to one Runtime")
            .clone()
    }

    /// The effective environment a plan composes against a provider that
    /// contributes nothing, which is what the bootstrap realization does.
    fn composed(plan: &ActivationPlan) -> EffectiveEnvironment {
        EffectiveEnvironment::compose(&BTreeMap::new(), plan.environment())
    }

    /// A plan running `script` under `/bin/sh`, writing into a `create` scope
    /// at `/dist` with a `scratch` subspace inside it.
    fn plan_of(body: &str) -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(body),
            &runtime_of(body),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
            ]),
        )
    }

    fn shell(script: &str, extra: &str) -> ActivationPlan {
        plan_of(&format!(
            "command = [\"/bin/sh\", \"-c\", \"{script}\"]\n{extra}"
        ))
    }

    /// **The load-bearing invariant.** The registry cannot finalize the
    /// bootstrap `RuntimeResolution` a fresh unsandboxed attempt now obtains
    /// first (R3), so no Waking follows it either, and the sandbox — which
    /// records every launch it is asked for — was never reached.
    #[test]
    fn no_user_process_is_started_when_the_waking_cannot_be_made_authoritative() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            Watching::stopping(&timeline, RegistryFailPoint::MidTransaction),
        ));
        let sandbox = Watched::refusing(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan = shell("printf ran > /dev/null", "");
        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the bootstrap Runtime could not be made authoritative");

        assert!(matches!(failure, ExecutionFailure::RuntimeUnavailable(_)));
        let observed = entries(&timeline);
        assert!(
            !observed.iter().any(|entry| entry.starts_with("launch")),
            "a process was started without a durable Waking: {observed:?}"
        );
        assert_eq!(
            failure.ambiguous_waking(),
            None,
            "nothing was authorized, so nothing can have run"
        );
        assert!(!failure.may_have_executed());
        assert!(registry.is_empty(), "and nothing became authoritative");
        assert!(
            failure
                .to_string()
                .contains("the Runtime could not be durably resolved")
        );
        assert!(std::error::Error::source(&failure).is_some());

        // The same sandbox is reached the moment authorization does finalize,
        // so the assertion above is about the ordering rather than about a
        // sandbox that never works.
        let open = MemoryRecordRegistry::new();
        let reached = Executor::new(
            &engine.store,
            &open,
            &sandbox,
            &engine.cache,
            engine.workspace().join("second"),
            ExecutorInstanceId::generate(),
        );
        drop(
            reached
                .execute(&plan, any_effective_runtime())
                .expect("the attempt completed")
                .expect_attempted(),
        );
        assert!(
            launched(&timeline),
            "the same sandbox is reached the moment authorization finalizes"
        );
    }

    /// A Runtime declaring a provider source (Milestone 2.2 O1) routes to
    /// that provider's adapter rather than silently executing against host
    /// userspace. The one landed adapter is a truthful skeleton that always
    /// refuses today, so this attempt yields exactly the same shape of
    /// failure R3's bootstrap unavailability does —
    /// `ExecutionFailure::RuntimeUnavailable`, no Waking, and the sandbox
    /// never reached — proving the zero-Waking law holds for a
    /// provider-routed Runtime and not only for the bootstrap one.
    #[test]
    fn a_runtime_declaring_a_provider_source_routes_away_from_the_host_and_yields_zero_wakings() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::refusing(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let document = concat!(
            giwri_grammar::schema_line!(),
            "\n[ritual]\n",
            "runtime.hermetic = { source = { oci = \"example.test/base:v1\" } }\n",
            "default-runtime = \"hermetic\"\nname = \"r\"\nentries = [\"only\"]\n\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
        );
        let ritual = ConsumerRitualDocument::parse(document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        let graph =
            ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph");
        let runtime = giwri_ritual::effective_runtime(graph.ritual(), &name("only"))
            .expect("the fixture declares this Summon");

        let plan = shell("printf ran > /dev/null", "");
        let failure = executor
            .execute(&plan, runtime)
            .expect_err("the OCI adapter is a truthful skeleton that always refuses today");

        assert!(matches!(failure, ExecutionFailure::RuntimeUnavailable(_)));
        assert!(
            entries(&timeline).is_empty(),
            "the refusal happens before the sandbox is ever reached, so nothing is logged to it"
        );
        assert_eq!(
            failure.ambiguous_waking(),
            None,
            "nothing was authorized, so nothing can have run"
        );
        assert!(!failure.may_have_executed());
        assert!(
            failure
                .to_string()
                .contains("the Runtime could not be durably resolved")
        );
    }

    /// The bootstrap Runtime's two admissions finalize durably, and the
    /// Waking's own transaction — the third crossing — is the one that is
    /// interrupted: `ExecutionFailure::Authorization` distinctly from R3's
    /// `RuntimeUnavailable`, with no process ever reached.
    #[test]
    fn a_waking_that_cannot_be_made_authoritative_is_distinguished_from_a_runtime_failure() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(
            giwri_store::InterruptedAt::arrival(
                giwri_store::DurabilityPoint::Registry(
                    RegistryFailPoint::BeforeFinalizationBarrier,
                ),
                3,
            ),
        )));
        let sandbox = Watched::refusing(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let failure = executor
            .execute(
                &shell("printf ran > /dev/null", ""),
                any_effective_runtime(),
            )
            .expect_err("the Waking's own transaction was interrupted");

        assert!(matches!(failure, ExecutionFailure::Authorization(_)));
        assert!(
            failure
                .to_string()
                .contains("the Waking could not be made authoritative")
        );
        assert!(std::error::Error::source(&failure).is_some());
        assert_eq!(failure.ambiguous_waking(), None);
        assert!(!failure.may_have_executed());
        assert!(
            entries(&timeline).is_empty(),
            "no process was started without a durable Waking: the sandbox records only a \
             launch, and nothing here reached one"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolution))
                .unwrap()
                .len(),
            1,
            "the bootstrap Runtime's two admissions became durable before the interruption"
        );
        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    /// The ordering, read off the timeline: the Waking's transaction finalizes
    /// and only then does a process exist.
    #[test]
    fn the_waking_finalizes_before_the_launch_and_the_result_finalizes_after_it() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            Watching::recording(&timeline),
        ));
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        drop(
            executor
                .execute(&shell("exit 0", ""), any_effective_runtime())
                .expect("the attempt completed")
                .expect_attempted(),
        );

        let observed = entries(&timeline);
        let launch = observed
            .iter()
            .position(|entry| entry.starts_with("launch:"))
            .expect("a process was started");
        let authorized = observed
            .iter()
            .position(|entry| entry == "registry:after_finalization_barrier")
            .expect("the Waking's transaction crossed its barrier");
        let terminal = observed
            .iter()
            .rposition(|entry| entry == "registry:after_finalization_barrier")
            .expect("the terminal group crossed its barrier");

        assert!(
            authorized < launch,
            "the Waking must be durable before the process exists: {observed:?}"
        );
        assert!(
            launch < terminal,
            "the terminal group is recorded after the attempt, not before: {observed:?}"
        );
        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
            1
        );
    }

    /// R3: an unsandboxed attempt obtains a durable, weak bootstrap
    /// `RuntimeResolution`/`RuntimeResolutionResult` before its Waking, and a
    /// second, independent attempt performs its own fresh operation rather
    /// than reusing the first — §6's "no reuse across Wakings" law, observed
    /// through the executor rather than through the provider directly.
    #[test]
    fn an_unsandboxed_waking_resolves_a_fresh_weak_bootstrap_runtime_before_authorization() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        drop(
            executor
                .execute(&shell("exit 0", ""), any_effective_runtime())
                .expect("the attempt completed")
                .expect_attempted(),
        );

        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolution))
                .unwrap()
                .len(),
            1,
            "one authoritative RuntimeResolution precedes the one Waking"
        );
        let results = registry
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .unwrap();
        assert_eq!(results.len(), 1);
        let bytes = engine.store.load(&results[0].digest()).unwrap();
        let result = crate::runtime_resolution::RuntimeResolutionResult::decode(&bytes)
            .expect("a body it wrote");
        let realization = result
            .realization()
            .expect("the bootstrap provider never refuses");
        assert_eq!(
            realization.identity().strength(),
            crate::runtime_realization::RealizationStrength::Weak,
            "the bootstrap realization never claims a comparable identity"
        );
        assert!(
            !realization.provenance().is_empty(),
            "coarse non-secret provenance is still stated"
        );

        // A second, independent attempt (a fresh Activation, as every call to
        // `shell` mints) performs its own operation: the first's weak
        // realization is never treated as available for another Waking.
        drop(
            executor
                .execute(&shell("exit 0", ""), any_effective_runtime())
                .expect("the second attempt completed")
                .expect_attempted(),
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolution))
                .unwrap()
                .len(),
            2,
            "the second attempt performed its own authoritative operation rather than reusing \
             the first's weak realization"
        );
        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
            2
        );
    }

    /// The bootstrap Runtime resolution seam is gated strictly on
    /// [`SandboxKind::Unsandboxed`]: an executor whose sandbox claims
    /// kernel-enforced isolation never performs — or falls back to — the
    /// bootstrap path merely because that sandbox happens to refuse the
    /// launch. Sandbox unavailability stays a refusal recorded upstream of
    /// this executor (see `giwri_sandbox::probe`); it is never silently
    /// downgraded into an unsandboxed attempt here.
    #[test]
    fn every_attempt_names_the_runtime_resolution_result_it_actually_used() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::claiming_isolation(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let attempt = executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("a refused launch is still a known, recorded outcome")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);

        // R6 makes the provider step every path's, not the bootstrap path's:
        // §9.1 requires *every* Waking to name the successful result whose
        // realization it used, and the sandbox kind does not change that.
        let results = registry
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(
            attempt.waking().runtime_resolution_result(),
            results[0].id(),
            "the Waking names the result it ran under, not some other one"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolution))
                .unwrap()
                .len(),
            1,
            "and the durable authority for that provider work exists too"
        );
    }

    /// A scratch the watchdog still cannot measure after several polls is
    /// stopped, because whatever it holds would otherwise go uncounted; the Waking's exit is the engine's doing, so it is recorded
    /// under the watchdog's own detail rather than the payload's status. A
    /// directory the watchdog cannot enter is stopped, while cleanup restores
    /// owner permissions and removes the execution tree.
    #[test]
    fn a_scratch_the_watchdog_cannot_measure_is_stopped_and_says_why() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched {
            behaviour: Behaviour::CloseScratch,
            kind: SandboxKind::LinuxNamespaces,
            ..Watched::running(&timeline)
        };
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan =
            shell("exit 75", "").authorizing(retrying("{ kind = \"exited\", exit_code = 75 }"));
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("a stopped Waking is a known, recorded outcome");
        let told = attempt.engine_diagnostic().expect("the stop is explained");
        assert!(told.ends_with("'closed' in it cannot be read"), "{told}");
        let attempt = attempt.expect_attempted();
        let classification = attempt.result().classification();
        assert_eq!(classification.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            classification.detail().map(DispositionDetail::code),
            Some(DetailCode::ScratchUnmeasurable)
        );
        assert!(
            !attempt.left_activation_unresolved(),
            "a policy never retries what the watchdog stopped, however it exited"
        );
        assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
        // Reopened so the test's own directory can be removed.
        let scratch = engine
            .cache
            .engine_root()
            .join(crate::scratch_watchdog::SCRATCH_DIRECTORY);
        for waking in std::fs::read_dir(&scratch).unwrap().flatten() {
            drop(std::fs::set_permissions(
                waking.path().join("closed"),
                std::fs::Permissions::from_mode(0o755),
            ));
        }
    }

    #[test]
    fn explicit_debug_retention_keeps_only_scratch_stopped_by_the_watchdog() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched {
            behaviour: Behaviour::CloseScratch,
            kind: SandboxKind::LinuxNamespaces,
            ..Watched::running(&timeline)
        };
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .retaining_scratch_on_limit();
        let attempt = executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("execution observed")
            .expect_attempted();
        assert_eq!(
            attempt
                .result()
                .classification()
                .detail()
                .map(DispositionDetail::code),
            Some(DetailCode::ScratchUnmeasurable)
        );
        assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Retained);
        let path = engine
            .root
            .join(".giwri")
            .join(crate::scratch_watchdog::SCRATCH_DIRECTORY)
            .join(attempt.waking().waking().as_uuid().to_string());
        assert!(path.join("closed").exists(), "scratch remains inspectable");
        std::fs::set_permissions(path.join("closed"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn debug_retention_still_cleans_non_limit_terminal_outcomes() {
        let shell = std::env::split_paths(&std::env::var_os("PATH").expect("test PATH"))
            .map(|directory| directory.join("sh"))
            .find(|candidate| candidate.is_file())
            .expect("a POSIX shell is available on PATH");
        let shell = serde_json::to_string(&shell.display().to_string()).unwrap();
        let cases = [
            (
                format!("command = [{shell}, \"-c\", \"exit 0\"]\n"),
                Disposition::Resolved,
            ),
            (
                format!("command = [{shell}, \"-c\", \"exit 7\"]\n"),
                Disposition::ExecutionFailed,
            ),
        ];
        for (body, disposition) in cases {
            let engine = engine();
            let registry = MemoryRecordRegistry::new();
            let plan = resolving(&engine.store, &registry, &body);
            let timeline: Timeline = Arc::default();
            // This test exercises cleanup policy, not namespace isolation;
            // use the direct launcher so it runs on hosts without the helper.
            let sandbox = Watched::running(&timeline);
            let executor = Executor::new(
                &engine.store,
                &registry,
                &sandbox,
                &engine.cache,
                engine.workspace(),
                ExecutorInstanceId::generate(),
            )
            .retaining_scratch_on_limit();
            let attempt = executor
                .execute(&plan, any_effective_runtime())
                .expect("execution observed")
                .expect_attempted();
            assert_ne!(
                attempt
                    .result()
                    .classification()
                    .detail()
                    .map(DispositionDetail::code),
                Some(DetailCode::ScratchLimitExceeded)
            );
            assert_eq!(attempt.disposition(), disposition, "{attempt:?}");
            assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
            assert!(
                sandbox.last().scratch_directory().is_none(),
                "the direct unsandboxed launcher has no mounted scratch directory"
            );
        }
    }

    /// A sandboxed attempt whose scratch directory cannot be created is
    /// refused before the launch, saying why, and the sandbox is never asked
    /// for anything: a payload whose `/tmp` the engine could not make, and so
    /// could not watch, does not run.
    #[test]
    fn a_scratch_directory_that_cannot_be_created_refuses_before_the_launch() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::claiming_isolation(&timeline);
        std::fs::create_dir_all(engine.cache.engine_root()).unwrap();
        std::fs::write(
            engine
                .cache
                .engine_root()
                .join(crate::scratch_watchdog::SCRATCH_DIRECTORY),
            b"not a directory",
        )
        .unwrap();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let attempt = executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("a refused launch is still a known, recorded outcome")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert!(
            attempt
                .result()
                .outcome()
                .to_string()
                .contains("scratch directory could not be created")
        );
        assert_eq!(
            *timeline.lock().unwrap(),
            Vec::<String>::new(),
            "the sandbox was never reached"
        );
    }

    /// A kernel-sandboxed payload is told its home, recorded as the facility's
    /// default, and is given GIWRI's generated name service unless its Runtime
    /// chose the realization's own; the choice reaches the sandbox, is recorded
    /// on the Waking's envelope, and is part of the exact-reuse key. The
    /// unsandboxed path builds no `/etc`, names no home, and records no choice.
    #[test]
    fn a_sandboxed_waking_is_told_its_home_and_records_its_name_service_source() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::claiming_isolation(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let body = "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\nruntime = \"net\"";
        let mut own_runtime = runtime_of(body);
        own_runtime.name_service = NameService::Realization;
        let own = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(body),
            &own_runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        );
        assert_eq!(own.name_service(), NameService::Realization);

        let generated = executor
            .execute(&plan_of(body), any_effective_runtime())
            .expect("a refused launch is still a recorded outcome")
            .expect_attempted();
        let spec = sandbox.last();
        assert_eq!(
            spec.environment().get("HOME").map(String::as_str),
            Some("/home/giwri")
        );
        assert_eq!(
            generated.waking().environment().get("HOME"),
            Some(&crate::EnvironmentVariableSource::FacilityDefault)
        );
        assert_eq!(spec.name_service(), NameService::Generated);
        assert_eq!(
            generated.waking().envelope().name_service(),
            Some(NameService::Generated)
        );

        let realization = executor
            .execute(&own, any_effective_runtime())
            .expect("a refused launch is still a recorded outcome")
            .expect_attempted();
        assert_eq!(sandbox.last().name_service(), NameService::Realization);
        assert_eq!(
            realization.waking().envelope().name_service(),
            Some(NameService::Realization)
        );
        assert_ne!(
            generated.waking().envelope().to_canonical_value(),
            realization.waking().envelope().to_canonical_value(),
            "the key is computed over this value, so the two choices never share a key"
        );

        let unsandboxed = Watched::refusing(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &unsandboxed,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let bare = executor
            .execute(&plan_of(body), any_effective_runtime())
            .expect("a refused launch is still a recorded outcome")
            .expect_attempted();
        assert_eq!(unsandboxed.last().environment().get("HOME"), None);
        assert_eq!(bare.waking().envelope().name_service(), None);
    }

    /// A staging failure is infrastructure and produces no Waking at all, so
    /// there is nothing for recovery to treat as potentially executed.
    #[test]
    fn a_view_that_cannot_be_staged_produces_no_waking_and_no_process() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::refusing(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        // A `read` scope with no resolved value cannot be assembled.
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon("command = [\"/bin/true\"]\n"),
            &runtime_of("command = [\"/bin/true\"]\n"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Read, view_path("/input"))]),
        );

        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the view is unassemblable");
        assert!(matches!(failure, ExecutionFailure::Staging(_)));
        assert!(!failure.may_have_executed());
        assert!(
            registry
                .enumerate(Some(RecordKind::Waking))
                .unwrap()
                .is_empty(),
            "a staging failure is not a half-created Waking"
        );
        assert!(
            !registry
                .enumerate(Some(RecordKind::RuntimeResolutionResult))
                .unwrap()
                .is_empty(),
            "the provider operation preceding it is nonetheless durable: it happened, \
             and a record of externally observable work is not withdrawn because a \
             later step failed"
        );
        assert_eq!(entries(&timeline), [] as [std::string::String; 0]);
        assert!(failure.to_string().contains("no Waking was authorized"));
        assert!(std::error::Error::source(&failure).is_some());
    }

    /// One per terminal class, through real processes, with the exit status
    /// deliberately never deciding success on its own.
    #[test]
    fn every_terminal_class_is_reached_through_a_real_process() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
        let cases = [
            // A zero exit whose declared contract is satisfied.
            (
                shell("printf done > dist/report.txt", slot),
                Disposition::Resolved,
                None,
            ),
            // A zero exit whose declared contract is not.
            (
                shell("exit 0", slot),
                Disposition::ContractFailed,
                Some(DetailCode::SlotMissing),
            ),
            // A non-zero exit, whatever the contract says.
            (
                shell("printf done > dist/report.txt; exit 3", slot),
                Disposition::ExecutionFailed,
                Some(DetailCode::NonzeroExit),
            ),
            // A signal is not an exit status.
            (
                shell("kill -9 $$", slot),
                Disposition::ExecutionFailed,
                Some(DetailCode::Signalled),
            ),
            // The wall-clock ceiling.
            (
                shell("sleep 30", &format!("{slot}timeout = \"1s\"\n")),
                Disposition::ExecutionFailed,
                Some(DetailCode::Timeout),
            ),
            // An image that is not there: isolation was fine, the payload was
            // not, and no process ever ran under the authorized Waking.
            (
                plan_of("command = [\"/nonexistent/payload\"]\n"),
                Disposition::ExecutionFailed,
                Some(DetailCode::SpawnFailed),
            ),
        ];

        for (plan, disposition, code) in cases {
            let ran = format!("{:?}", plan.command());
            let attempt = executor
                .execute(&plan, any_effective_runtime())
                .expect("the attempt completed")
                .expect_attempted();
            assert_eq!(attempt.disposition(), disposition, "for {ran}");
            assert_eq!(
                attempt
                    .result()
                    .classification()
                    .detail()
                    .map(DispositionDetail::code),
                code,
                "for {ran}"
            );
            assert!(
                registry.lookup(attempt.result().id()).unwrap().is_some(),
                "a normal node failure still records its terminal attempt fact"
            );
            assert_eq!(
                attempt.result().outcome().ran(),
                code != Some(DetailCode::SpawnFailed),
                "for {ran}"
            );
        }
    }

    /// Exit status alone is never success, stated as the pair of runs it
    /// separates.
    #[test]
    fn a_zero_exit_with_an_unsatisfied_slot_is_not_a_resolved_activation() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let slots = concat!(
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
            "slots.items = { path = \"/dist/items.json\", kind = \"collection\" }\n",
        );

        // The process succeeds, writes one slot, and writes the other as
        // something the collection adapter refuses.
        let partial = executor
            .execute(
                &shell(
                    "printf done > dist/report.txt; printf 'not json' > dist/items.json",
                    slots,
                ),
                any_effective_runtime(),
            )
            .expect("the attempt completed")
            .expect_attempted();

        assert_eq!(partial.disposition(), Disposition::ContractFailed);
        assert_eq!(
            partial
                .result()
                .classification()
                .detail()
                .map(DispositionDetail::code),
            Some(DetailCode::SlotAdapterFailed)
        );
        assert!(
            partial.fate().is_some(),
            "a contract failure still settles an Activation with no further attempt authorized"
        );
        assert!(matches!(partial.fate(), Some(ActivationFate::Terminal(_))));

        // Per-slot independence: the other slot still yielded a candidate,
        // which is what an `evidence-from` binding would ask for.
        let report = observed_slots(&partial)
            .iter()
            .find(|observation| observation.slot() == &name("report"))
            .expect("the report slot was observed");
        let value = report
            .candidate()
            .expect("a satisfied slot beside an unsatisfied one")
            .value();
        assert!(engine.store.contains(&value).unwrap());

        // And the same graph with both slots satisfied resolves, so the
        // assertion above is about the contract rather than about the run.
        let whole = executor
            .execute(
                &shell(
                    "printf done > dist/report.txt; printf '[1,2]' > dist/items.json",
                    slots,
                ),
                any_effective_runtime(),
            )
            .expect("the attempt completed")
            .expect_attempted();
        assert_eq!(whole.disposition(), Disposition::Resolved);
        let resolution = whole
            .fate()
            .and_then(ActivationFate::resolution)
            .expect("a resolved attempt resolves its Activation");
        assert_eq!(resolution.slots().len(), 2);
        assert_eq!(
            resolution.basis(),
            crate::exec_records::Basis::Waking(whole.waking().waking())
        );
    }

    /// R4: the payload's process environment is exactly the selected
    /// Runtime's authored `env`, and nothing ambient crosses into it — not
    /// even a variable this very test process carries, which stands in for
    /// an engine-operational variable such as `GIWRI_SANDBOX_HELPER` that
    /// must never leak merely because the engine process received it.
    #[test]
    fn the_effective_environment_reaches_the_payload_and_nothing_ambient_does() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        // Reading (never setting — `std::env::set_var` is `unsafe` and this
        // workspace forbids `unsafe` outright) proves `CARGO_PKG_NAME` really
        // is set in this process, so its absence from the payload below is
        // evidence of exclusion rather than of a value that was never there
        // to leak.
        assert!(std::env::var_os("CARGO_PKG_NAME").is_some());

        let document = concat!(
            giwri_grammar::schema_line!(),
            "\n[ritual]\n",
            "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
            "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"/bin/sh\", \"-c\", ",
            "\"printf '%s|%s' $GREETING $CARGO_PKG_NAME > dist/report.txt; ",
            "cd / && printf anchored > \\\"$GIWRI_SCOPE_DIST/anchor.txt\\\"\"]\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
            "slots.anchor = { path = \"/dist/anchor.txt\", kind = \"file\" }\n",
        );
        let ritual = ConsumerRitualDocument::parse(document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        let graph =
            ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph");
        let summon = graph.ritual().summons[&name("build")].clone();
        let runtime = graph
            .runtime(&name("build"))
            .expect("the Summon resolves to the declared Runtime")
            .clone();

        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon,
            &runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
            ]),
        );

        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::Resolved);

        let report = observed_slots(&attempt)
            .iter()
            .find(|observation| observation.slot() == &name("report"))
            .expect("the report slot was observed");
        let value = report.candidate().expect("the slot is satisfied").value();
        let written = String::from_utf8(engine.store.load(&value).unwrap()).unwrap();
        let fields: Vec<&str> = written.split('|').collect();
        assert_eq!(
            fields[0], "hi",
            "the Runtime's authored env variable reached the payload"
        );
        assert_eq!(
            fields[1], "",
            "nothing ambient -- not even a variable this test process itself carries -- \
             crossed into the payload"
        );

        // The scope anchor survives a payload that changed directory: the
        // companion variable names the scope's absolute location in the
        // payload's own world, under this realization the assembled host path.
        let anchor = observed_slots(&attempt)
            .iter()
            .find(|observation| observation.slot() == &name("anchor"))
            .expect("the anchor slot was observed");
        let value = anchor.candidate().expect("the slot is satisfied").value();
        assert_eq!(engine.store.load(&value).unwrap(), b"anchored");
    }

    /// Under a kernel-sandboxed realization the same companion variables name
    /// the view paths themselves: one authored command is portable across
    /// realizations because its anchors move with the world it runs in.
    #[test]
    fn sandboxed_scope_anchors_are_the_view_paths_themselves() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::claiming_isolation(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan = shell(
            "true",
            "slots.out = { path = \"/dist\", kind = \"tree\" }\n",
        );
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the refusal is a recorded attempt")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);

        let told = sandbox.last();
        let environment = told.environment();
        assert_eq!(
            environment["GIWRI_SCOPE_DIST"], "/dist",
            "inside the namespace the scope is exactly its authored view path"
        );
        assert_eq!(
            environment["GIWRI_SCOPE_DIST_TMP"], "/dist/tmp",
            "and a nested scratch scope is anchored the same way"
        );
    }

    /// Two authored paths that mangle to one companion variable would leave
    /// one scope's anchor silently pointing at the other, so the attempt is a
    /// known non-launch naming both paths — under either realization.
    #[test]
    fn colliding_scope_anchors_are_a_known_non_launch_naming_both_paths() {
        for sandboxed in [false, true] {
            let engine = engine();
            let registry = MemoryRecordRegistry::new();
            let timeline: Timeline = Arc::default();
            let sandbox = if sandboxed {
                Watched::claiming_isolation(&timeline)
            } else {
                Watched::running(&timeline)
            };
            let executor = Executor::new(
                &engine.store,
                &registry,
                &sandbox,
                &engine.cache,
                engine.workspace(),
                ExecutorInstanceId::generate(),
            );

            let graph = fixture(
                "command = [\"/bin/sh\", \"-c\", \"true\"]\n\
                 binding = [\n\
                   { kind = \"create\", path = \"/a-b\" },\n\
                   { kind = \"create\", path = \"/a_b\" },\n\
                 ]\n",
            );
            let summon = graph.ritual().summons[&name("build")].clone();
            let runtime = graph
                .runtime(&name("build"))
                .expect("the Summon resolves to the declared Runtime")
                .clone();
            let plan = ActivationPlan::of_summon(
                ActivationId::generate(),
                ExecutionContinuationId::generate(),
                name("build"),
                &summon,
                &runtime,
                None,
                RecordId::generate(RecordKind::ResolvedInputSet),
                ViewSpec::new([
                    BoundScope::fresh(BindingKind::Create, view_path("/a-b")),
                    BoundScope::fresh(BindingKind::Create, view_path("/a_b")),
                ]),
            );

            let attempt = executor
                .execute(&plan, any_effective_runtime())
                .expect("the refusal is a recorded attempt")
                .expect_attempted();
            assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
            // A debug-rendered discriminant rather than `matches!`: the
            // macro's untaken arm is an untaken branch this always-matching
            // fixture could never cover, and the rendering carries the same
            // fact.
            let rendered = format!("{:?}", attempt.result().outcome());
            assert!(
                rendered.starts_with("NeverLaunched(Sandbox(Refused("),
                "a colliding anchor is a refusal: {rendered}"
            );
            assert!(
                rendered.contains("/a-b") && rendered.contains("/a_b"),
                "the refusal names both colliding paths: {rendered}"
            );
        }
    }

    /// A retryable failure records its terminal attempt fact and nothing else,
    /// which is the recorded state meaning another Waking may still be allowed.
    #[test]
    fn a_retryable_failure_records_alone_and_leaves_the_activation_unresolved() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan = shell("exit 1", "").authorizing(AttemptAuthority::AnotherPermitted);
        let first = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();

        assert_eq!(first.disposition(), Disposition::ExecutionFailed);
        assert!(first.left_activation_unresolved());
        assert_eq!(first.fate(), None);
        assert!(registry.lookup(first.result().id()).unwrap().is_some());
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::ActivationResolution))
                .unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::TerminalDisposition))
                .unwrap()
                .is_empty(),
            "an Activation another attempt may still settle is not terminal"
        );

        // A second Waking of the same Activation, which settles it.
        let retry = shell("exit 1", "")
            .at(AttemptCoordinates::after(1, first.waking().waking()))
            .authorizing(AttemptAuthority::Final);
        let second = executor
            .execute(&retry, any_effective_runtime())
            .expect("the retry completed")
            .expect_attempted();

        assert!(!second.left_activation_unresolved());
        assert!(matches!(second.fate(), Some(ActivationFate::Terminal(_))));
        assert_eq!(
            second.waking().coordinates().previous(),
            Some(first.waking().waking()),
            "the attempt relationship is recorded rather than derived from a clock"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .unwrap()
                .len(),
            2,
            "each attempt has its own terminal fact"
        );
    }

    /// Private execution state is removed and the outcome is a recorded field
    /// rather than a silence.
    #[test]
    fn private_execution_state_is_removed_and_the_outcome_recorded() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan = shell(
            "printf keep > dist/report.txt; printf junk > dist/tmp/scratch.bin",
            "",
        );
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();

        assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
        assert!(
            !engine
                .workspace()
                .join(attempt.waking().waking().to_string())
                .exists(),
            "the private execution state is gone"
        );
        assert!(
            attempt
                .result()
                .to_canonical_bytes()
                .windows(9)
                .any(|window| window == b"\"cleanup\""),
            "and the record says so"
        );

        // The scratch bytes were never preserved, whatever the outcome was.
        let scratch_value = ContentDigest::compute(DigestDomain::FileContent, b"junk");
        assert!(!engine.store.contains(&scratch_value).unwrap());
        assert!(
            retained_evidence(&attempt)
                .iter()
                .all(|value| !value.path().as_node().starts_with("/dist/tmp")),
            "scratch is not eligible state and never enters the retained set"
        );
        assert_ne!(retained_evidence(&attempt), []);
    }

    /// The retention seam: §13's second question, asked of the same eligible
    /// state. Under `only_when_resolved` a failed attempt keeps none of it, and
    /// the same attempt under the default keeps all of it.
    #[test]
    fn retention_decides_whether_a_failed_attempt_keeps_its_eligible_state() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let script = "printf partial > dist/report.txt; exit 5";

        let frugal = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace().join("frugal"),
            ExecutorInstanceId::generate(),
        )
        .retaining(EvidenceRetention::OnlyWhenResolved);
        let discarded = frugal
            .execute(&shell(script, ""), any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();
        assert_eq!(discarded.disposition(), Disposition::ExecutionFailed);
        assert!(
            retained_evidence(&discarded).is_empty(),
            "a policy that retains nothing from a failure retains nothing"
        );

        let keeping = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace().join("keeping"),
            ExecutorInstanceId::generate(),
        )
        .retaining(EvidenceRetention::Always);
        let kept = keeping
            .execute(&shell(script, ""), any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();
        assert_eq!(kept.disposition(), Disposition::ExecutionFailed);
        assert!(
            !retained_evidence(&kept).is_empty(),
            "and the default keeps what an evidence-from binding would ask for"
        );
        assert!(
            engine
                .store
                .contains(&ContentDigest::compute(
                    DigestDomain::FileContent,
                    b"partial"
                ))
                .unwrap()
        );
    }

    /// The state the ordering law deliberately leaves open. The engine cannot
    /// observe, so no terminal fact is recorded, and the Waking stays
    /// *potentially executed* rather than being renamed a known failure.
    #[test]
    fn a_waking_the_engine_cannot_observe_is_left_ambiguous_rather_than_failed() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        // The bootstrap Runtime's two admissions and the Waking's own
        // transaction finalize; the terminal group's is stopped, so a Waking
        // exists and no result ever will.
        let observer = Arc::new(StopSecond {
            seen: Mutex::new(0),
        });
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let plan = shell("exit 0", "");
        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the terminal group could not be recorded");

        let waking = failure
            .ambiguous_waking()
            .expect("a Waking was authorized before the failure");
        assert!(failure.may_have_executed());
        assert!(failure.to_string().contains("may have executed"));

        let wakings = registry.enumerate(Some(RecordKind::Waking)).unwrap();
        assert_eq!(wakings.len(), 1, "the Waking is authoritative");
        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .unwrap()
                .is_empty(),
            "and no terminal fact was synthesized to make retry policy applicable"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::TerminalDisposition))
                .unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
        assert!(launched(&timeline));
        assert_eq!(waking.as_uuid().get_version_num(), 7);
    }

    /// The engine's own ambiguity vocabulary is a recorded convenience, not
    /// the only way to reach [`ExecutionFailure::Unobserved`]. Here nothing
    /// interrupts a single registry transaction: the payload really spawns,
    /// really exits `0`, and really leaves its declared slot unreadable — a
    /// genuine `SlotObservationError::Unreadable`, converted through the
    /// private `ObservationFailure` seam `finish` returns through, which no
    /// other test in the workspace drives end to end (every other test
    /// reaching that conversion constructs `ObservationFailure` directly).
    /// A permission-denied read is infrastructure the engine could not
    /// perform, not a workflow outcome, so it is `Unobserved` rather than a
    /// terminal `WakingResult` inventing either a resolved or a failed slot.
    #[test]
    fn a_real_unreadable_slot_after_a_real_process_is_unobserved_not_invented() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
        let plan = shell(
            "printf x > dist/report.txt && chmod 000 dist/report.txt",
            slot,
        );

        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the process exited 0 but its declared slot could not be read back");

        assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
        assert!(failure.may_have_executed());
        assert!(failure.to_string().contains("may have executed"));
        assert!(
            std::error::Error::source(&failure).is_some(),
            "the cause that left the attempt unobserved is reachable as the source"
        );
        let waking = failure
            .ambiguous_waking()
            .expect("the process really ran under an authoritative Waking");
        assert_eq!(waking.as_uuid().get_version_num(), 7);

        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
            1,
            "the Waking is authoritative: a process really was spawned under it"
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .unwrap()
                .is_empty(),
            "a permission-denied read invents neither a resolved nor a failed slot"
        );
        assert!(launched(&timeline), "the payload really was launched");
    }

    /// The sibling of the real slot-observation failure above: the declared
    /// slot is perfectly readable, but a second, undeclared file the same
    /// `create` binding also produced is not, so `finish` reaches the
    /// genuinely different `HarvestEvidenceError` arm of the same private
    /// `ObservationFailure` conversion instead of the `SlotObservationError`
    /// one — a real process, through this exact `Executor` instantiation,
    /// rather than a unit-constructed value.
    #[test]
    fn a_real_unreadable_harvest_candidate_after_a_real_process_is_unobserved_not_invented() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
        let plan = shell(
            "printf x > dist/report.txt && printf y > dist/other.txt \
             && chmod 000 dist/other.txt",
            slot,
        );

        let failure = executor.execute(&plan, any_effective_runtime()).expect_err(
            "the declared slot could be read but an undeclared sibling in the same scope \
             could not be harvested",
        );

        assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
        assert!(failure.may_have_executed());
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
    }

    /// Lets the bootstrap Runtime's two admissions and the Waking's own
    /// transaction through (R3 now performs three registry transactions
    /// before a Waking exists: the `RuntimeResolution`, its
    /// `RuntimeResolutionResult`, and the Waking itself) and stops the next
    /// one — the terminal group's.
    #[derive(Debug)]
    struct StopSecond {
        seen: Mutex<u32>,
    }

    impl DurabilityObserver for StopSecond {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point != RegistryFailPoint::BeforeTransaction {
                return Continue::Proceed;
            }
            let mut seen = self.seen.lock().expect("the count is not poisoned");
            *seen += 1;
            if *seen >= 4 {
                return Continue::Abort;
            }
            Continue::Proceed
        }
    }

    /// The Waking records the envelope, the policy, the kind of isolation, and
    /// the executor that ran it — everything an analysis needs to know what it
    /// is comparing.
    #[test]
    fn a_waking_records_the_envelope_the_policy_the_isolation_and_the_executor() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let instance = ExecutorInstanceId::generate();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            instance,
        )
        .clocked(ClockQuality::Synchronized);
        assert_eq!(executor.instance(), instance);

        let plan = shell("exit 0", "runtime = \"net\"\ntimeout = \"2m\"\n");
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();
        let waking = attempt.waking();

        assert_eq!(waking.activation(), plan.activation());
        assert_eq!(waking.continuation(), plan.continuation());
        assert_eq!(waking.executor(), instance);
        assert_eq!(
            waking.sandbox(),
            SandboxKind::Unsandboxed,
            "sandbox-less execution is a different envelope and says so"
        );
        assert!(!waking.sandbox().is_kernel_enforced());
        assert_eq!(
            waking.ambiguous_retry(),
            giwri_grammar::AmbiguousRetry::Unsafe,
            "a network capability makes replay of an unreported attempt unsafe by default"
        );
        assert_eq!(
            waking.envelope().ceilings().wall_clock(),
            std::time::Duration::from_secs(120)
        );
        assert_eq!(waking.envelope().network(), NetworkAuthority::Granted);
        assert_eq!(waking.coordinates(), AttemptCoordinates::first());
        assert!(
            waking
                .envelope()
                .scopes()
                .iter()
                .any(|scope| scope.kind() == BindingKind::Scratch),
            "the envelope states every scope the process could see"
        );
        assert!(attempt.result().elapsed().elapsed_ms() < 60_000);
    }

    /// The sandbox specification is built from the view and the plan, and from
    /// nothing ambient.
    #[test]
    fn the_specification_grants_each_scope_the_authority_its_binding_kind_carries() {
        let engine = engine();
        let plan = shell("exit 0", "runtime = \"net\"\n");
        let view = assemble(
            plan.view(),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();

        let spec = sandbox_spec(
            &view,
            &plan,
            giwri_sandbox::SandboxKind::LinuxNamespaces,
            engine.root.join("sandbox"),
            Vec::new(),
            &composed(&plan),
            SandboxSecretDelivery::none(),
            &StreamRouting::default(),
        );
        let grants: Vec<(&str, Writability)> = spec
            .scopes()
            .iter()
            .map(|grant| (grant.view_path().as_node(), grant.writability()))
            .collect();
        assert_eq!(
            grants,
            [
                ("/dist", Writability::Writable),
                ("/dist/tmp", Writability::Writable)
            ]
        );
        assert_eq!(spec.network(), NetworkAuthority::Granted);
        assert_eq!(spec.timeout(), DEFAULT_CEILING);
        assert_eq!(spec.argv(), plan.command());
        assert!(
            spec.environment().is_empty(),
            "the selected Runtime declares no env, so the specification is told none"
        );
        spec.validate().expect("the specification is realizable");

        let one = scope_grant(&view.scopes()[0]);
        assert_eq!(one.writability(), Writability::Writable);
        assert_eq!(one.host_path(), view.scopes()[0].host_path());
        drop(view.discard());
    }

    /// The specification carries the ceilings the envelope records, and carries
    /// them the way each mechanism takes them: the one admitted `setrlimit`
    /// slot as an rlimit, the writable-scratch footprint as the mount bound it
    /// is.
    ///
    /// Both are read from the same resolution the record is built from — one
    /// implementation, called twice — so a backend can never be given a
    /// contract the Waking did not state.
    #[test]
    fn the_specification_carries_exactly_the_ceilings_the_envelope_records() {
        let engine = engine();
        let plan = shell(
            "exit 0",
            "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        );
        let view = assemble(
            plan.view(),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();

        for sandbox in [SandboxKind::LinuxNamespaces, SandboxKind::Unsandboxed] {
            let ceilings = plan.effective_ceilings(sandbox);
            let spec = sandbox_spec(
                &view,
                &plan,
                sandbox,
                engine.root.join("sandbox"),
                Vec::new(),
                &composed(&plan),
                SandboxSecretDelivery::none(),
                &StreamRouting::default(),
            );
            assert_eq!(spec.timeout(), ceilings.wall_clock());
            assert_eq!(spec.ceilings(), &ceilings.backend_ceilings());
            assert_eq!(
                spec.ceilings(),
                &std::collections::BTreeMap::from([(
                    giwri_sandbox::ResourceCeiling::CoreFileBytes,
                    0
                )]),
                "this plan populates the one admitted slot and none of the five R0 measured \
                 and did not admit"
            );
            assert_eq!(
                spec.scratch_directory(),
                None,
                "the scratch bound is the engine's watchdog's, never the sandbox's; the \
                 directory is named only once a Waking has made one"
            );
            assert_eq!(
                ceilings.stdout_bytes(),
                Some(4_096),
                "the authored stream ceiling survives into the resolved set on both backends"
            );
        }

        // The two differ in exactly one thing, and it is the thing the
        // unsandboxed backend cannot do rather than a number it was given.
        let confined = plan.effective_ceilings(SandboxKind::LinuxNamespaces);
        let weak = plan.effective_ceilings(SandboxKind::Unsandboxed);
        assert_eq!(weak.wall_clock(), confined.wall_clock());
        assert_eq!(weak.stdout_bytes(), confined.stdout_bytes());
        assert_eq!(weak.scratch(), confined.scratch());
        assert_eq!(
            weak.core_file_status(),
            crate::resource_ceilings::EnforcementStatus::NotEstablished
        );
        assert_eq!(
            weak.scratch_status(),
            crate::resource_ceilings::EnforcementStatus::NotEstablished
        );
        assert_ne!(weak, confined);
        drop(view.discard());
    }

    /// The specification is told exactly the selected Runtime's authored
    /// `env`, composed through [`EffectiveEnvironment::compose`] with the
    /// (currently empty) provider-default contribution.
    #[test]
    fn the_specification_is_told_the_selected_runtimes_authored_environment() {
        let engine = engine();
        let document = concat!(
            giwri_grammar::schema_line!(),
            "\n[ritual]\n",
            "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
            "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"/bin/true\"]\n",
        );
        let ritual = ConsumerRitualDocument::parse(document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        let graph =
            ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph");
        let summon = graph.ritual().summons[&name("build")].clone();
        let runtime = graph
            .runtime(&name("build"))
            .expect("the Summon resolves to the declared Runtime")
            .clone();
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon,
            &runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        );
        let view = assemble(
            plan.view(),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();

        let spec = sandbox_spec(
            &view,
            &plan,
            giwri_sandbox::SandboxKind::LinuxNamespaces,
            engine.root.join("sandbox"),
            Vec::new(),
            &composed(&plan),
            SandboxSecretDelivery::none(),
            &StreamRouting::default(),
        );
        assert_eq!(
            spec.environment(),
            &BTreeMap::from([("GREETING".to_owned(), "hi".to_owned())])
        );
        drop(view.discard());
    }

    /// An executor that refuses to stage a view returns the failure rather
    /// than inventing a disposition for an Activation nothing decided.
    #[test]
    fn an_execution_failure_is_returned_rather_than_becoming_a_disposition() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            // A cache whose engine root the view would alias is refused, which
            // is a staging failure the decider surfaces rather than absorbs.
            &engine.cache,
            engine.cache.engine_root().join("inside"),
            ExecutorInstanceId::generate(),
        );

        assert!(
            executor
                .execute(&plan_of("command = [\"true\"]\n"), any_effective_runtime())
                .is_err(),
            "the view aliases engine-private storage"
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::Waking))
                .unwrap()
                .is_empty(),
            "an aliasing view is refused before any Waking exists"
        );
    }

    /// A real sandbox is rooted in an engine-owned directory of its own; the
    /// development one starts the payload in the view, because binding nothing
    /// is the only view it can give.
    #[test]
    fn the_sandbox_root_follows_the_kind_of_isolation_that_will_be_applied() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let attempt_root = engine.root.join("attempt");
        let view = assemble(
            &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();

        let timeline: Timeline = Arc::default();
        let unsandboxed = Watched::running(&timeline);
        let development = Executor::new(
            &engine.store,
            &registry,
            &unsandboxed,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        assert_eq!(
            development.sandbox_root(&attempt_root, &view),
            view.root(),
            "binding nothing means the directory the payload starts in is the whole view"
        );

        let isolating = Watched::claiming_isolation(&timeline);
        let isolated = Executor::new(
            &engine.store,
            &registry,
            &isolating,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        assert_eq!(
            isolated.sandbox_root(&attempt_root, &view),
            attempt_root.join("sandbox"),
            "a tmpfs over the view root would hide the content the binds are sourced from"
        );
        drop(view.discard());
    }

    /// Cleanup that cannot complete is recorded as the failure it was rather
    /// than swallowed.
    #[test]
    fn a_cleanup_that_cannot_complete_is_recorded_rather_than_swallowed() {
        let engine = engine();
        let view = assemble(
            &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();

        assert_eq!(
            discard(&view, &engine.root.join("attempt")),
            CleanupOutcome::Removed
        );
        assert_eq!(
            discard(&view, &engine.root.join("attempt")),
            CleanupOutcome::Removed,
            "an attempt directory that is already gone is removed, not a failure"
        );

        // A view whose parent denies removal cannot be discarded, and the
        // outcome says which path refused.
        let held = engine.root.join("held");
        std::fs::create_dir_all(held.join("view/dist")).unwrap();
        std::fs::write(held.join("view/dist/one"), b"x").unwrap();
        let stubborn = ExecutionView::new(
            held.join("view"),
            vec![ResolvedScope::new(
                view_path("/dist"),
                BindingKind::Create,
                held.join("view/dist"),
            )],
            Vec::new(),
        );
        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(
            std::fs::remove_dir_all(held.join("view")).is_err(),
            "this test requires a runner that cannot remove from a read-only directory"
        );

        let outcome = discard(&stubborn, &held.join("attempt"));
        let detail = outcome
            .failure()
            .expect("a refused removal is a recorded failure, not a silence");
        assert!(detail.contains("view"));
        assert_eq!(CleanupOutcome::Removed.failure(), None);
        assert_eq!(CleanupOutcome::Retained.failure(), None);

        // A view that goes but an attempt directory that stays is the other
        // half of the same fact, and is recorded rather than rounded to
        // success.
        let stuck = engine.root.join("stuck");
        std::fs::create_dir_all(stuck.join("attempt")).unwrap();
        std::fs::create_dir_all(engine.root.join("free/dist")).unwrap();
        let removable = ExecutionView::new(
            engine.root.join("free"),
            vec![ResolvedScope::new(
                view_path("/dist"),
                BindingKind::Create,
                engine.root.join("free/dist"),
            )],
            Vec::new(),
        );
        std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = discard(&removable, &stuck.join("attempt"));
        assert!(
            refused
                .failure()
                .is_some_and(|detail| detail.contains("attempt")),
            "the attempt directory refused removal and the outcome says which: {refused}"
        );
        std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o700)).unwrap();

        std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn an_observation_failure_renders_and_carries_what_prevented_it() {
        let slots = ObservationFailure::from(SlotObservationError::Storage(
            giwri_store::StoreError::new("id", giwri_store::StoreErrorKind::MissingContent),
        ));
        let harvest = ObservationFailure::from(HarvestEvidenceError::Unreadable {
            path: view_path("/dist/one"),
            source: std::io::Error::other("gone"),
        });
        let record = ObservationFailure::from(ExecutionRecordError::Storage(
            giwri_store::StoreError::new("id", giwri_store::StoreErrorKind::MissingContent),
        ));

        for failure in [slots, harvest, record] {
            assert_ne!(failure.to_string(), "");
            assert!(std::error::Error::source(&failure).is_some());
            assert!(format!("{failure:?}").len() > 2);
        }
    }

    // -----------------------------------------------------------------------
    // M2.1 R6 — the required ordering, and the two known ways not to launch
    // -----------------------------------------------------------------------

    /// **The R6 ordering law**, asserted as an order rather than as a set of
    /// outcomes: the provider operation becomes durable, then the Waking, then
    /// a secret source is reached, and only then is a process started.
    ///
    /// Each step's authority precedes the action it authorizes. The secret
    /// source cannot be reached earlier even by mistake, because
    /// [`SecretAuthority`] cannot be constructed before `record_waking`
    /// returns — but a type that makes an order impossible is worth checking
    /// against the order actually observed.
    #[test]
    fn the_full_ordering_runs_provider_then_waking_then_secret_then_launch() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            Watching::recording(&timeline),
        ));
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["agent-api"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        let graph = secret_fixture(
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("the attempt ran")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::Resolved);

        let observed = entries(&timeline);
        let secret = observed
            .iter()
            .position(|entry| entry == "secret:agent-api")
            .expect("the source was reached");
        let launch = observed
            .iter()
            .position(|entry| entry.starts_with("launch:"))
            .expect("a process was started");
        let registry_crossings: Vec<usize> = observed
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.starts_with("registry:"))
            .map(|(index, _)| index)
            .collect();

        assert!(
            registry_crossings
                .first()
                .is_some_and(|first| *first < secret),
            "provider and Waking authority precede any secret access: {observed:?}"
        );
        assert!(
            secret < launch,
            "a secret is resolved before the payload starts: {observed:?}"
        );
        assert!(
            registry_crossings
                .iter()
                .filter(|crossing| **crossing < secret)
                .count()
                >= 3,
            "the two provider records and the Waking are all durable first: {observed:?}"
        );

        // The Waking names the result, and the WakingResult explains the
        // secret without carrying it.
        let results = registry
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .unwrap();
        assert_eq!(
            attempt.waking().runtime_resolution_result(),
            results[0].id()
        );
        let provenance = attempt.result().secrets();
        assert_eq!(provenance.secrets().len(), 1);
        assert_eq!(provenance.secrets()[0].reference().as_str(), "agent-api");
        assert!(provenance.secrets()[0].resolved());
        assert_eq!(provenance.cleanup(), Some(&CleanupOutcome::Removed));
    }

    /// §8.2: a required secret that cannot be resolved after the Waking is
    /// authoritative is a **known** result. The payload never launched, so the
    /// record carries no exit status, no signal, and no fabricated sandbox
    /// refusal — and it reaches its own registered code rather than
    /// `spawn_failed`, which would assert a spawn was attempted.
    #[test]
    fn an_unresolvable_secret_is_a_known_never_launched_result_with_no_invented_evidence() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        // Configured for nothing: an engine that was never told where to look
        // has not failed to find a credential.
        let secrets = WatchedSecrets::configured(&timeline, &[]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        let graph = secret_fixture(
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known non-launch is a recorded outcome, not an error")
            .expect_attempted();

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SecretUnresolved
        );
        let outcome = attempt.result().outcome();
        assert!(!outcome.ran());
        assert_eq!(
            outcome,
            &AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
                reference: name("agent-api"),
                reason: SecretUnavailable::Unconfigured,
                diagnostic: None,
            }),
            "the record names the requirement and the non-secret reason, and \
             spells neither as a sandbox refusal nor as an exit status"
        );
        assert!(!launched(&timeline), "the sandbox was never reached");

        // §8.3: the record explains the requirement and carries nothing of it.
        let provenance = attempt.result().secrets();
        assert_eq!(provenance.secrets().len(), 1);
        assert!(!provenance.secrets()[0].resolved());
        assert_eq!(provenance.secrets()[0].delivery(), "env");

        // And it is a Waking with a result, so ambiguity recovery never sees it.
        assert_ne!(
            registry.enumerate(Some(RecordKind::WakingResult)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    /// §8.2's retry law: a known secret failure follows *ordinary* retry
    /// policy, and `ambiguous_retry` is not consulted even when it is `unsafe`.
    /// `ambiguous_retry` governs a Waking with no result; this Waking has one.
    #[test]
    fn a_known_secret_failure_follows_ordinary_retry_policy_even_under_unsafe() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &[]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        let graph = secret_fixture(
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
            "exit 0",
        );
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        // Another attempt is authorized: the failure records alone and leaves
        // the Activation open, exactly as any other known failure would.
        let permitted = secret_plan(&graph).authorizing(AttemptAuthority::AnotherPermitted);
        let attempt = executor
            .execute(&permitted, runtime)
            .expect("a known outcome")
            .expect_attempted();
        assert_eq!(attempt.waking().ambiguous_retry(), AmbiguousRetry::Unsafe);
        assert!(
            attempt.left_activation_unresolved(),
            "ordinary retry policy decides, and it permitted another attempt"
        );

        // No further attempt is authorized: this one settles the Activation as
        // an execution failure — not as `abandoned/ambiguous_retry_unsafe`,
        // which is what consulting `ambiguous_retry` would have produced.
        let final_attempt = executor
            .execute(&secret_plan(&graph), runtime)
            .expect("a known outcome")
            .expect_attempted();
        let fate = final_attempt
            .fate()
            .expect("a final known failure settles the Activation");
        assert_eq!(fate.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::TerminalDisposition))
                .unwrap()
                .len(),
            1
        );
    }

    /// The whole §8 path on the bootstrap realization: both adapters reach the
    /// payload, the file lands owner-only outside every declared scope, the
    /// payload is told where it is by the companion variable, and the removal
    /// of the ephemeral state is a recorded fact rather than an assumption.
    #[test]
    fn a_delivered_secret_reaches_the_payload_and_its_removal_is_recorded() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["agent-api", "github"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets)
        .retaining(EvidenceRetention::Always);

        let expected = std::env::var(FIXTURE_VARIABLE).expect("cargo sets this");
        let graph = secret_fixture(
            "secrets = [\n  { ref = \"agent-api\", env = \"AGENT_API_KEY\" },\n  \
             { ref = \"github\", file = \"github-token\" },\n]\n",
            // Writes what it received into the one create scope, so the claim is
            // about what the payload actually got rather than about the plan.
            "printf '%s|%s|%s' $AGENT_API_KEY $(cat $GIWRI_SECRET_FILE_GITHUB) \
             $GIWRI_SECRET_FILE_GITHUB > dist/received",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("the attempt ran")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::Resolved);

        let received = retained_evidence(&attempt)
            .iter()
            .find(|value| value.path().as_node() == "/dist/received")
            .and_then(|value| value.change().value())
            .and_then(|digest| engine.store.load(&digest).ok())
            .expect("the payload's own record of what it received");
        let received = String::from_utf8(received).expect("text");
        let fields: Vec<&str> = received.split('|').collect();
        assert_eq!(fields[0], expected, "the environment adapter delivered");
        assert_eq!(fields[1], expected, "the file adapter delivered");
        assert!(
            !fields[2].is_empty() && std::path::Path::new(fields[2]).is_absolute(),
            "the companion variable named an absolute path: {received}"
        );

        // §8.0's law about where that path was, and that it is gone.
        let placed = std::path::Path::new(fields[2]);
        assert!(!placed.exists(), "the ephemeral directory was removed");
        assert!(
            !placed.starts_with(&engine.root),
            "and it was never inside the engine's own workspace"
        );
        assert_eq!(
            attempt.result().secrets().cleanup(),
            Some(&CleanupOutcome::Removed),
            "removal is a recorded fact, not an assumption"
        );

        // §8.3: nothing durable carries the value.
        for record in registry.enumerate(None).unwrap() {
            let body = engine
                .store
                .load(&record.digest())
                .expect("a preserved body");
            assert!(!String::from_utf8_lossy(&body).contains(&expected));
        }
    }

    /// §9.1's per-Waking provenance, and the reason there is deliberately no
    /// graph-wide binding: two Wakings of one `GraphInstance` may name different
    /// results, each strong, when the provider genuinely re-resolved between
    /// them. GIWRI records the variation rather than manufacturing an
    /// equivalence claim over it.
    #[test]
    fn two_wakings_of_one_instance_may_name_different_strong_realization_results() {
        use crate::runtime_fixture::{QueuedProvider, WholeTreeRuntime};
        use crate::runtime_resolution::{HeldRuntimes, RuntimeAcquisition};

        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let continuation = ExecutionContinuationId::generate();
        let executor_id = ExecutorInstanceId::generate();
        let runtime = any_effective_runtime();

        // A mutable provider: two strong realizations, genuinely different,
        // because the source it resolves from moved between the two operations.
        let provider = QueuedProvider::answering(
            "mutable",
            vec![
                Ok(WholeTreeRuntime::exactly("sha256:aaaa", "/held/one")),
                Ok(WholeTreeRuntime::exactly("sha256:bbbb", "/held/two")),
            ],
        );

        let mut held = HeldRuntimes::new();
        let request = ResolutionRequest::new(runtime, continuation, executor_id);
        let mut wakings = Vec::new();
        for attempt in 0..2 {
            // The first realization stops being available, so the executor
            // performs a second authoritative operation rather than reusing it.
            provider.holding(false);
            let result = {
                let (acquisition, obtained) = held
                    .obtain(
                        &engine.store,
                        &registry,
                        &provider,
                        &request,
                        ClockQuality::Unknown,
                    )
                    .expect("the provider realized");
                assert_eq!(acquisition, RuntimeAcquisition::Resolved, "{attempt}");
                obtained.result()
            };
            let body = "command = [\"/bin/true\"]\n";
            let plan = ActivationPlan::of_summon(
                ActivationId::generate(),
                continuation,
                name("build"),
                &summon(body),
                &runtime_of(body),
                None,
                RecordId::generate(RecordKind::ResolvedInputSet),
                ViewSpec::new(Vec::new()),
            );
            wakings.push(Waking::new(
                plan.mint_record(RecordKind::Waking),
                plan.mint_waking(),
                &plan,
                ReuseOutcome::Miss,
                None,
                &ObtainedRuntimeReference::new(result, &EffectiveEnvironment::default()),
                EnvelopeSummary::new(
                    Vec::new(),
                    NetworkAuthority::Denied,
                    EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING),
                ),
                SandboxKind::Unsandboxed,
                executor_id,
                ObservationTimestamp::observe(ClockQuality::Unknown),
            ));
        }

        assert_eq!(provider.asked(), 2, "the provider really re-resolved");
        assert_ne!(
            wakings[0].runtime_resolution_result(),
            wakings[1].runtime_resolution_result(),
            "each Waking names the operation that actually supplied it, and no \
             graph-wide binding claims they were the same environment"
        );
        // Both results are strong, and both are durable: the divergence is
        // recorded rather than reconciled.
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolutionResult))
                .unwrap()
                .len(),
            2
        );
    }

    /// The sandboxed realization's whole §8.0 path, above the kernel: both
    /// adapters become part of the specification, the facility is the one
    /// GIWRI names, the payload is told where the file will be, and none of it
    /// is merged into the composed environment the engine retains.
    #[test]
    fn a_sandboxed_attempt_delivers_its_secrets_through_the_private_facility() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        // Claims kernel enforcement and refuses the launch, which is what lets
        // the delivery be asserted on a host that cannot sandbox.
        let sandbox = Watched::claiming_isolation(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["agent-api", "github"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        let expected = std::env::var(FIXTURE_VARIABLE).expect("cargo sets this");
        let graph = secret_fixture(
            "secrets = [\n  { ref = \"agent-api\", env = \"AGENT_API_KEY\" },\n  \
             { ref = \"github\", file = \"github-token\" },\n]\n",
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known outcome")
            .expect_attempted();
        let spec = sandbox.last();

        assert_eq!(
            spec.secrets()
                .facility()
                .map(giwri_grammar::ViewPath::as_node),
            Some("/run/giwri-secrets")
        );
        assert_eq!(
            spec.secrets().files()["github-token"].expose_for_delivery(),
            expected
        );
        assert_eq!(
            spec.secrets().environment()["AGENT_API_KEY"].expose_for_delivery(),
            expected
        );
        assert_eq!(
            spec.environment()["GIWRI_SECRET_FILE_GITHUB"],
            "/run/giwri-secrets/github-token",
            "the payload is told where GIWRI put it, because it could not have authored it"
        );
        assert!(!spec.environment().contains_key("AGENT_API_KEY"));

        // The facility dies with the mount namespace, so removal is complete
        // without a step that could fail to run.
        assert_eq!(
            attempt.result().secrets().cleanup(),
            Some(&CleanupOutcome::Removed)
        );
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SpawnFailed,
            "the sandbox refused the launch, which is a spawn that was attempted"
        );
    }

    /// A resolved secret that cannot be *delivered* is the same known
    /// non-launch as one that could not be resolved: the payload did not start,
    /// and §8.2 requires the record to say so rather than invent a failure.
    #[test]
    fn a_secret_that_resolves_and_cannot_be_delivered_is_the_same_known_non_launch() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::claiming_isolation(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["github"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        // A file name a secret requirement admits and an execution view path
        // does not: the backslash is the one such case.
        let graph = secret_fixture(
            "secrets = [{ ref = \"github\", file = \"a\\\\b\" }]\n",
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known outcome")
            .expect_attempted();
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SecretUnresolved
        );
        assert!(!attempt.result().outcome().ran());
        assert!(!launched(&timeline));
    }

    /// §8.0's placement law is checked against the directory that was actually
    /// created, so a configured placement parent inside an engine-private root
    /// is refused — and nothing is written, so the recorded removal outcome is
    /// not a claim about a directory that ever held a value.
    #[test]
    fn an_ephemeral_placement_the_law_refuses_never_launches_the_payload() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["github"]);
        std::fs::create_dir_all(engine.workspace()).expect("an engine-private workspace");
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets)
        // The engine's own workspace: exactly where §8.0 forbids one.
        .placing_ephemeral_secrets_in(engine.workspace());

        let graph = secret_fixture(
            "secrets = [{ ref = \"github\", file = \"github-token\" }]\n",
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known outcome")
            .expect_attempted();
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SecretUnresolved
        );
        assert_eq!(
            attempt.result().secrets().cleanup(),
            Some(&CleanupOutcome::Removed),
            "a refused placement is removed before the refusal, so nothing remains"
        );
        assert!(!launched(&timeline));
    }

    /// The provider-default half of R4's composition: a realization that
    /// contributes an environment supplies it, and the authored `env` still
    /// wins a name collision.
    #[test]
    fn a_realizations_own_environment_contribution_composes_beneath_the_authored_one() {
        use crate::runtime_fixture::WholeTreeRuntime;

        let realization = WholeTreeRuntime::exactly("sha256:aaaa", "/held/one");
        let contributed = provider_default(&realization);
        assert_eq!(contributed["PATH"], "/usr/bin:/bin");

        let composed = EffectiveEnvironment::compose(
            &contributed,
            &BTreeMap::from([("PATH".to_owned(), "/opt/bin".to_owned())]),
        );
        assert_eq!(composed.as_process_environment()["PATH"], "/opt/bin");
        assert_eq!(
            composed.source_of("PATH"),
            Some(crate::EnvironmentVariableSource::Authored)
        );
    }

    /// §9's law, at the seam this crate owns: what a sandboxed Waking sees as
    /// base userspace is exactly what its resolved realization projects, and
    /// the translation adds nothing, drops nothing, and reorders nothing.
    #[test]
    fn a_specification_projects_exactly_the_userspace_its_realization_states() {
        use crate::runtime_fixture::{ScatteredPathsRuntime, WholeTreeRuntime};

        let whole = runtime_projections(&WholeTreeRuntime::exactly("sha256:aaaa", "/held/one"));
        assert_eq!(
            whole,
            [giwri_sandbox::RuntimeProjection::new(
                PathBuf::from("/held/one"),
                PathBuf::from("/"),
            )],
            "a rootfs-shaped provider states one tree at the process root"
        );
        assert!(whole[0].is_whole_tree());

        let scattered = runtime_projections(&ScatteredPathsRuntime::weakly_from(&[
            "/nix/store",
            "/etc/static",
        ]));
        assert_eq!(
            scattered
                .iter()
                .map(|projection| projection.target().display().to_string())
                .collect::<Vec<_>>(),
            ["/nix/store", "/etc/static"],
            "a provider that is not rootfs-shaped is carried across unchanged and in order"
        );
        assert_eq!(
            scattered[0].source(),
            Path::new("/executor/local/nix/store")
        );

        let engine = engine();
        let plan = shell("exit 0", "");
        let view = assemble(
            plan.view(),
            &engine.store,
            &engine.cache,
            &engine.root.join("view"),
        )
        .unwrap();
        let spec = sandbox_spec(
            &view,
            &plan,
            giwri_sandbox::SandboxKind::LinuxNamespaces,
            engine.root.join("sandbox"),
            whole.clone(),
            &composed(&plan),
            SandboxSecretDelivery::none(),
            &StreamRouting::default(),
        );
        assert_eq!(spec.runtime(), whole.as_slice());
        drop(view.discard());
    }

    /// The bootstrap realization's delivery is a real write to a real
    /// filesystem, and a write can be refused. A declared file name longer than
    /// any filesystem component is the reproducible way: the requirement is
    /// well formed on the authored surface and unwritable on this host, nothing
    /// was launched, and the directory is still removed — with the removal
    /// recorded, because §8.0 makes that a fact the record carries.
    #[test]
    fn an_ephemeral_file_the_filesystem_refuses_never_launches_and_is_still_removed() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["one"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&secrets);

        let graph = secret_fixture(
            &format!(
                "secrets = [{{ ref = \"one\", file = \"{}\" }}]\n",
                "t".repeat(300)
            ),
            "exit 0",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");

        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known outcome")
            .expect_attempted();
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SecretUnresolved
        );
        assert_eq!(
            attempt.result().secrets().cleanup(),
            Some(&CleanupOutcome::Removed),
            "what had already been written is gone, and the record says so"
        );
        assert!(!launched(&timeline), "the payload never started");
    }

    // -----------------------------------------------------------------------
    // The one-way STDIO boundary
    // -----------------------------------------------------------------------

    /// Runs `plan` to a terminal fact through a real unsandboxed payload.
    fn attempted(engine: &Engine, plan: &ActivationPlan) -> Attempt {
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .retaining(EvidenceRetention::Always)
        .execute(plan, any_effective_runtime())
        .expect("a known outcome")
        .expect_attempted()
    }

    /// What one recorded stream fact's content actually is.
    fn kept(engine: &Engine, digest: Option<giwri_domain::ContentDigest>) -> Option<Vec<u8>> {
        digest.map(|digest| {
            engine
                .store
                .load(&digest)
                .expect("the engine preserved what it recorded")
        })
    }

    /// A stream a slot claims is a semantic value, observed exactly as a path
    /// slot's value is — and the stream nothing claims is a diagnostic
    /// fragment that a *resolved* Waking drops, because it exists to explain a
    /// failure and there is none to explain.
    #[test]
    fn a_claimed_stream_resolves_to_a_value_and_an_unclaimed_one_is_dropped_on_success() {
        let engine = engine();
        let plan = shell(
            "printf 'the value' ; printf 'chatter' >&2",
            "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::Resolved);
        let said = attempt.result().stdio().stdout();
        assert_eq!(said.mode(), CaptureRetention::Semantic);
        assert!(said.complete() && !said.truncated());
        assert_eq!(said.retained_bytes(), 9);
        assert_eq!(
            kept(&engine, said.head()).as_deref(),
            Some(b"the value".as_slice())
        );
        assert_eq!(said.tail(), None, "a semantic capture has no tail");

        let candidate = attempt
            .result()
            .candidates()
            .iter()
            .find(|observed| observed.slot() == &name("said"))
            .and_then(SlotObservation::candidate)
            .expect("the claimed stream is a candidate value");
        assert_eq!(candidate.value(), said.head().unwrap());

        let complained = attempt.result().stdio().stderr();
        assert_eq!(complained.mode(), CaptureRetention::Diagnostic);
        assert!(complained.complete());
        assert_eq!(
            (
                complained.head(),
                complained.tail(),
                complained.retained_bytes()
            ),
            (None, None, 0),
            "a resolved Waking's diagnostic fragment is dropped rather than kept"
        );
    }

    /// A failed Waking keeps the fragment, which is what the mode is for.
    #[test]
    fn a_failed_waking_retains_its_unclaimed_streams_as_evidence() {
        let engine = engine();
        let plan = shell("printf 'why it failed' >&2 ; exit 3", "");
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        let complained = attempt.result().stdio().stderr();
        assert_eq!(complained.mode(), CaptureRetention::Diagnostic);
        assert_eq!(
            kept(&engine, complained.head()).as_deref(),
            Some(b"why it failed".as_slice())
        );
        assert_eq!(
            complained.tail(),
            None,
            "nothing was dropped, so there is no gap"
        );
        assert!(!complained.truncated());
        assert_eq!(
            complained.limit_bytes(),
            (giwri_sandbox::DIAGNOSTIC_HEAD_BYTES + giwri_sandbox::DIAGNOSTIC_TAIL_BYTES) as u64,
            "the recorded ceiling is the window's own sum"
        );

        let said = attempt.result().stdio().stdout();
        assert_eq!(said.retained_bytes(), 0, "nothing was written to it");
        assert_eq!(said.head(), None);
    }

    /// A declared `discard` keeps nothing whatever the outcome — and the
    /// stream is still drained, which is what makes it a retention decision
    /// rather than an execution one.
    #[test]
    fn a_discarding_waking_drains_its_streams_and_keeps_nothing() {
        let engine = engine();
        let plan = shell(
            "printf 'a credential' >&2 ; exit 3",
            "diagnostic_capture = \"discard\"\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        let complained = attempt.result().stdio().stderr();
        assert_eq!(complained.mode(), CaptureRetention::Discard);
        assert!(
            complained.complete(),
            "the stream was read to its end: `discard` decides only what is kept"
        );
        assert_eq!(
            (
                complained.head(),
                complained.tail(),
                complained.retained_bytes()
            ),
            (None, None, 0)
        );
        assert!(
            !engine
                .store
                .contains(&giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"a credential"
                ))
                .expect("the store answers"),
            "and the bytes reached no content-addressed storage at all"
        );
    }

    /// A Runtime that declares a secret derives that refusal without anything
    /// being authored, which is the whole of §8.4's durable-fragment
    /// consequence.
    #[test]
    fn a_secret_declaring_runtime_derives_the_refusal_to_keep_its_streams() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let secrets = WatchedSecrets::configured(&timeline, &["agent-api"]);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .retaining(EvidenceRetention::Always)
        .resolving_secrets(&secrets);

        let graph = secret_fixture(
            "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
            "printf leaked >&2 ; exit 3",
        );
        let plan = secret_plan(&graph);
        let runtime =
            giwri_ritual::effective_runtime(graph.ritual(), &name("build")).expect("one Runtime");
        let attempt = executor
            .execute(&plan, runtime)
            .expect("a known outcome")
            .expect_attempted();

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            attempt.result().stdio().stderr().mode(),
            CaptureRetention::Discard,
            "declared secret authority derives the refusal with nothing authored"
        );
        assert!(
            !engine
                .store
                .contains(&giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"leaked"
                ))
                .expect("the store answers")
        );
    }

    /// A semantic capture is exact or failed, and a breach outranks whatever
    /// the wait saw: the group was ended for it, so the payload's own status is
    /// not what gets recorded.
    #[test]
    fn a_semantic_capture_past_its_ceiling_fails_the_waking_and_outranks_the_exit() {
        let engine = engine();
        let plan = shell(
            "head -c 200000 /dev/zero | tr '\\\\0' x ; exit 0",
            "slots.said = { stream = \"stdout\", limit = \"16B\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::StdioCaptureLimitExceeded
        );
        let said = attempt.result().stdio().stdout();
        assert!(!said.complete() && said.truncated());
        assert_eq!(said.retained_bytes(), 17, "one byte past the ceiling");
        assert_eq!(said.limit_bytes(), 16);
        assert!(
            attempt.result().candidates().is_empty(),
            "a breached capture is no value, so it is no candidate"
        );
    }

    /// The breach is the fact of the stream that exceeded its ceiling and of
    /// no other. The group is ended for it, and every stream of the attempt
    /// ends with the group — but a stream that stayed under its own ceiling is
    /// recorded as exactly what it said, not as one more byte than it said.
    #[test]
    fn a_breach_on_one_stream_is_not_recorded_against_the_other() {
        let engine = engine();
        let plan = shell(
            "printf fine >&2 ; head -c 200000 /dev/zero | tr '\\\\0' x ; exit 0",
            "slots.said = { stream = \"stdout\", limit = \"16B\", kind = \"file\" }\n\
             slots.complained = { stream = \"stderr\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::StdioCaptureLimitExceeded
        );
        let said = attempt.result().stdio().stdout();
        assert!(!said.complete() && said.truncated());
        let complained = attempt.result().stdio().stderr();
        assert!(
            !complained.truncated(),
            "the neighbour stayed under its ceiling: nothing of it is missing"
        );
        assert_eq!(complained.retained_bytes(), 4, "and it holds all it said");
    }

    /// Two Wakings of one Activation carry byte-identical
    /// `EffectiveResourceCeilings`, and history can reconstruct them without
    /// consulting this binary's constants.
    ///
    /// `docs/waking-resource-ceiling-semantics.md` §5: a retry is another
    /// physical Waking of the *same* Activation and therefore retains the exact
    /// effective ceilings of that Activation's attempt contract. A retry that
    /// quietly received a longer ceiling would not be a faithful retry. The
    /// assertion is an explicit equality rather than an inference from
    /// provenance retention (`docs/architecture-test-contract-assessment.md`
    /// §6.3), and it is made over the canonical bytes, because equality of two
    /// values is not the property history depends on — equality of what they
    /// encode to is.
    #[test]
    fn two_wakings_of_one_activation_carry_byte_identical_effective_ceilings() {
        let engine = engine();
        let plan = shell(
            "exit 3",
            "timeout = \"90s\"\n\
             slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        );

        let first = attempted(&engine, &plan);
        let second = attempted(&engine, &plan);
        assert_eq!(
            first.disposition(),
            Disposition::ExecutionFailed,
            "a failed attempt is what a retry follows"
        );
        assert_eq!(
            first.waking().activation(),
            second.waking().activation(),
            "one Activation, two attempts"
        );
        assert_ne!(first.waking().id(), second.waking().id());

        let ceilings = |attempt: &Attempt| *attempt.waking().envelope().ceilings();
        assert_eq!(ceilings(&first), ceilings(&second));
        assert_eq!(
            body_bytes(first.waking()),
            body_bytes(second.waking()),
            "and the envelopes encode identically, which is the property a later reader has"
        );

        // Reconstruction reads the record. The authored 90s is not any
        // constant this build ships, so a reader that had re-defaulted would
        // say 3600s instead.
        let read = Waking::decode(&first.waking().to_canonical_bytes())
            .expect("a recorded Waking reads back");
        let recorded = read.envelope().ceilings();
        assert_eq!(recorded.wall_clock(), std::time::Duration::from_secs(90));
        assert_ne!(
            recorded.wall_clock(),
            crate::resource_ceilings::DEFAULT_CEILING,
            "the recorded value is the authored one, not a later binary's default"
        );
        assert_eq!(recorded.stdout_bytes(), Some(4_096));
        assert_ne!(
            recorded.stdout_bytes(),
            Some(crate::resource_ceilings::DEFAULT_CAPTURE_LIMIT)
        );
        assert_eq!(*recorded, ceilings(&first));

        // And changing a ceiling is changed execution context rather than an
        // unnoticed retry mutation: it is a different contract, and the key
        // says so before anything runs.
        let longer = shell(
            "exit 3",
            "timeout = \"120s\"\n\
             slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        );
        assert_ne!(
            longer.effective_ceilings(SandboxKind::Unsandboxed),
            plan.effective_ceilings(SandboxKind::Unsandboxed)
        );
    }

    /// The canonical envelope bytes of one recorded Waking.
    fn body_bytes(waking: &Waking) -> Vec<u8> {
        let rendered = waking.to_canonical_bytes();
        let text = String::from_utf8(rendered).expect("canonical bytes are text");
        let start = text
            .find(r#""envelope":"#)
            .expect("every Waking states one");
        let end = text[start..]
            .find(r#","environment""#)
            .expect("the envelope is followed by the environment");
        text.as_bytes()[start..start + end].to_vec()
    }

    /// A configured ceiling and an observed use are two facts in two records,
    /// and the payload's own prose is neither.
    ///
    /// `docs/waking-resource-ceiling-semantics.md` §6: the configured ceiling is
    /// authoritative execution policy and lives on the Waking's envelope before
    /// the payload exists; what the payload actually used is evidence and lives
    /// on the result beside it. A command writing "out of memory" is evidence
    /// from the command, not proof that a GIWRI ceiling caused anything, and
    /// nothing here reads it.
    #[test]
    fn a_configured_ceiling_an_observed_use_and_the_payloads_prose_stay_three_things() {
        let engine = engine();
        let plan = shell(
            "printf 'fatal: out of memory' >&2 ; printf ok ; exit 0",
            "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(
            attempt.disposition(),
            Disposition::Resolved,
            "classification reads the outcome and the contract, never the payload's prose"
        );
        assert!(attempt.result().classification().detail().is_none());

        let ceilings = plan.effective_ceilings(SandboxKind::Unsandboxed);
        assert_eq!(
            ceilings.stdout_bytes(),
            Some(4_096),
            "the configured ceiling is resolved before the payload and recorded on the envelope"
        );
        let said = attempt.result().stdio().stdout();
        assert_eq!(said.retained_bytes(), 2, "what it used is a separate fact");
        assert!(
            said.retained_bytes() < ceilings.stdout_bytes().expect("a claimed stream"),
            "and the two are compared rather than conflated"
        );
        assert!(said.complete() && !said.truncated());
    }

    /// An empty stream is a value in both kinds, and for `collection` it is the
    /// empty collection rather than a refused adapter.
    #[test]
    fn an_empty_stream_resolves_to_the_empty_value_of_its_declared_kind() {
        let engine = engine();
        for (kind, expected) in [("file", b"".as_slice()), ("collection", b"[]".as_slice())] {
            let plan = shell(
                "true",
                &format!("slots.said = {{ stream = \"stdout\", kind = \"{kind}\" }}\n"),
            );
            let attempt = attempted(&engine, &plan);
            assert_eq!(
                attempt.disposition(),
                Disposition::Resolved,
                "a command that printed nothing is a command that found nothing, not a \
                 producer that wrote something wrong: {kind}"
            );
            let said = attempt.result().stdio().stdout();
            assert_eq!(said.retained_bytes(), 0);
            let candidate = attempt
                .result()
                .candidates()
                .iter()
                .find(|observed| observed.slot() == &name("said"))
                .and_then(SlotObservation::candidate)
                .expect("an empty stream is a value");
            assert_eq!(
                engine.store.load(&candidate.value()).unwrap(),
                expected,
                "for {kind}"
            );
        }
    }

    /// A stream a `collection` slot claims that is not one JSON array is the
    /// one and only slot failure a stream can produce.
    #[test]
    fn a_malformed_collection_stream_is_the_one_slot_failure_a_stream_produces() {
        let engine = engine();
        let plan = shell(
            "printf 'not an array'",
            "slots.said = { stream = \"stdout\", kind = \"collection\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ContractFailed);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::SlotAdapterFailed
        );
    }

    /// The envelope records the *process-visible* contract and nothing else:
    /// whether a slot claimed each stream and under what ceiling, never which
    /// retention policy governed an unclaimed one.
    #[test]
    fn the_envelope_records_which_streams_were_claimed_and_under_what_ceiling() {
        let claimed = shell(
            "true",
            "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
        );
        let envelope = EnvelopeSummary::of_view(
            &ExecutionView::new(PathBuf::from("/nowhere"), Vec::new(), Vec::new()),
            NetworkAuthority::Denied,
            claimed.effective_ceilings(SandboxKind::LinuxNamespaces),
        );
        assert_eq!(
            envelope.stdout(),
            crate::exec_records::StreamEnvelope::Captured
        );
        assert_eq!(
            envelope.ceilings().stdout_bytes(),
            Some(4_096),
            "the claimed stream's effective ceiling is stated once, in the ceilings"
        );
        assert_eq!(envelope.ceilings().stderr_bytes(), None);

        let unbounded = shell(
            "true",
            "slots.said = { stream = \"stderr\", kind = \"file\" }\n",
        );
        assert_eq!(
            unbounded
                .effective_ceilings(SandboxKind::LinuxNamespaces)
                .stderr_bytes(),
            Some(crate::resource_ceilings::DEFAULT_CAPTURE_LIMIT),
            "an omitted ceiling records the executor's stated default, so no later \
             binary's constants are needed to explain it"
        );

        // The retention policy is deliberately invisible here: `retain` and
        // `discard` are the same process-visible contract.
        let retained = shell("true", "diagnostic_capture = \"retain\"\n");
        let discarded = shell("true", "diagnostic_capture = \"discard\"\n");
        assert_eq!(
            retained.effective_ceilings(SandboxKind::LinuxNamespaces),
            discarded.effective_ceilings(SandboxKind::LinuxNamespaces)
        );
    }

    /// A ceiling this engine cannot enforce is not a ceiling: the transport is
    /// established before the launch, and failing to establish it refuses the
    /// attempt rather than weakening the claim the envelope already records.
    #[test]
    fn a_capture_transport_that_cannot_be_established_refuses_before_the_payload() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        // There is no such directory, so no FIFO can be created in it.
        .placing_ephemeral_captures_in(engine.root.join("no-such-directory"));

        let plan = shell("printf ran", "");
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("a known outcome")
            .expect_attempted();

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::CaptureUnenforceable,
            "not `spawn_failed`, which would assert a spawn was attempted"
        );
        assert!(
            !launched(&timeline),
            "and no payload ran, which is what the code asserts"
        );
    }

    /// The declared value reaches the payload's standard input exactly, and it
    /// reaches it as a *descriptor*: the payload is handed no path, so the
    /// ephemeral file the engine materialized is not something it can name.
    #[test]
    fn a_declared_value_reaches_the_payloads_standard_input_exactly() {
        let engine = engine();
        let value = engine
            .store
            .preserve(
                giwri_domain::DigestDomain::FileContent,
                b"the declared value",
            )
            .expect("the value is preserved");
        let plan = shell(
            "cat",
            "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
        )
        .reading(value.digest());
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::Resolved);
        assert_eq!(
            kept(&engine, attempt.result().stdio().stdout().head()).as_deref(),
            Some(b"the declared value".as_slice()),
            "what the payload read is exactly what was declared"
        );
    }

    /// A payload that declares no standard input reads an empty one, not the
    /// engine's own.
    #[test]
    fn a_payload_declaring_no_standard_input_reads_an_empty_one() {
        let engine = engine();
        let plan = shell(
            "wc -c",
            "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::Resolved);
        let said = kept(&engine, attempt.result().stdio().stdout().head())
            .expect("the claimed stream is a value");
        assert_eq!(String::from_utf8(said).unwrap().trim(), "0");
    }

    /// A declared value the store cannot produce refuses before the launch,
    /// beside a FIFO that cannot be created and for the same reason: the
    /// payload would otherwise run with an empty standard input under a record
    /// saying it read a declared value.
    #[test]
    fn a_standard_input_value_the_store_cannot_produce_refuses_before_the_payload() {
        let engine = engine();
        let timeline: Timeline = Arc::default();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        // A content identity nothing was ever preserved under.
        let absent = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"never preserved",
        );
        let plan = shell("cat", "").reading(absent);
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("a known outcome")
            .expect_attempted();

        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::CaptureUnenforceable
        );
        assert!(!launched(&timeline));
    }

    /// A Waking whose outcome the engine could not observe records a
    /// diagnostic fragment: the bytes its readers already had, under an
    /// identity of their own that references the Waking.
    ///
    /// The ambiguity is unchanged by it. No terminal fact appears, the failure
    /// is still `Unobserved`, and nothing about replay is decided differently —
    /// the fragment is annotation, and this measures that it is written *and*
    /// that it changes nothing.
    #[test]
    fn a_waking_that_loses_observation_records_what_its_streams_had_said() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        // The same unreadable-slot fault the specimen above drives, with a
        // payload that said something first.
        let plan = shell(
            "printf 'what it managed to say' >&2 ; \
             printf x > dist/report.txt && chmod 000 dist/report.txt",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        );
        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the declared slot could not be read back");

        let waking = failure
            .ambiguous_waking()
            .expect("the payload really ran under an authoritative Waking");
        assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));

        let fragment = registry
            .enumerate(Some(RecordKind::StdioFragment))
            .expect("the registry answers");
        assert_eq!(fragment.len(), 1, "exactly one fragment, for this Waking");
        let decoded = StdioFragment::decode(
            &engine
                .store
                .load(&fragment[0].digest())
                .expect("the body is preserved"),
        )
        .expect("a fragment this build wrote reads back");

        assert_eq!(decoded.waking(), waking);
        assert_ne!(
            decoded.id().to_string(),
            waking.to_string(),
            "a fragment never carries the Waking's own identity"
        );
        assert_eq!(
            kept(&engine, decoded.stdio().stderr().head()).as_deref(),
            Some(b"what it managed to say".as_slice())
        );
        assert!(
            !decoded.stdio().stderr().complete(),
            "the engine stopped watching, so it saw no stream reach its end"
        );

        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .expect("the registry answers")
                .is_empty(),
            "and the ambiguity is untouched: no terminal fact was invented"
        );
    }

    /// A Waking that never launched leaves no fragment. There is nothing to
    /// say, and a record of silence would be a record of a payload that never
    /// existed.
    #[test]
    fn an_attempt_that_never_launched_records_no_fragment() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .placing_ephemeral_captures_in(engine.root.join("no-such-directory"));

        let attempt = executor
            .execute(&shell("printf ran", ""), any_effective_runtime())
            .expect("a known outcome")
            .expect_attempted();
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::CaptureUnenforceable
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::StdioFragment))
                .expect("the registry answers"),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    /// A capture larger than the resident budget spills, and the terminal
    /// boundary reads it back from there — a diagnostic fragment wide enough to
    /// have dropped something keeps a head *and* a tail, separately addressed.
    #[test]
    fn a_large_capture_spills_and_a_wide_fragment_keeps_both_ends() {
        let engine = engine();
        let says = giwri_sandbox::CAPTURE_BUDGET_BYTES + 4_096;
        let plan = shell(
            &format!(
                "head -c {says} /dev/zero | tr '\\\\0' p ; \
                 head -c {says} /dev/zero | tr '\\\\0' d >&2 ; printf END >&2 ; exit 3"
            ),
            "slots.said = { stream = \"stdout\", limit = \"1GiB\", kind = \"file\" }\n",
        );
        let attempt = attempted(&engine, &plan);

        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        let said = attempt.result().stdio().stdout();
        assert_eq!(
            kept(&engine, said.head()).map(|bytes| bytes.len()),
            Some(says),
            "a spilled semantic capture is read back whole from its spill"
        );

        let complained = attempt.result().stdio().stderr();
        assert!(complained.truncated(), "the window could not hold it all");
        assert_eq!(
            kept(&engine, complained.head()).map(|bytes| bytes.len()),
            Some(giwri_sandbox::DIAGNOSTIC_HEAD_BYTES)
        );
        let tail =
            kept(&engine, complained.tail()).expect("something was dropped, so there is a tail");
        assert_eq!(tail.len(), giwri_sandbox::DIAGNOSTIC_TAIL_BYTES);
        assert!(
            tail.ends_with(b"END"),
            "the tail is the end, which is where a failure explains itself"
        );
        assert_ne!(
            complained.head(),
            complained.tail(),
            "the two ends are separate values, so the discontinuity is structural"
        );
    }

    /// The engine's own observation failures render and chain, including the
    /// one a stream reader raises.
    #[test]
    fn an_unobservable_stream_renders_as_the_engine_side_fault_it_is() {
        let failure = ObservationFailure::Streams(io::Error::other("the reader came apart"));
        assert!(
            failure
                .to_string()
                .contains("a payload stream could not be observed"),
            "{failure}"
        );
        assert!(std::error::Error::source(&failure).is_some());
        assert!(format!("{failure:?}").contains("Streams"));
    }

    /// A Waking that lost observation and had nothing drained records nothing.
    /// A record of silence would be a record of a payload that never existed.
    #[test]
    fn a_lost_attempt_with_nothing_drained_writes_no_fragment() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = Watched::running(&timeline);
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("true", "");
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            plan.mint_waking(),
            &plan,
            crate::activation::ReuseOutcome::Miss,
            None,
            &ObtainedRuntimeReference::new(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                &composed(&plan),
            ),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                plan.effective_ceilings(SandboxKind::Unsandboxed),
            ),
            SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::observe(ClockQuality::Synchronized),
        );

        drop(executor);
        diagnose(&engine.store, &registry, &waking, &[]);
        diagnose(
            &engine.store,
            &registry,
            &waking,
            &[(StreamName::Stdout, ObservedStream::undrained())],
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::StdioFragment))
                .expect("the registry answers")
                .is_empty(),
            "nothing was drained, so there is nothing to say"
        );
    }

    /// A capture the engine cannot keep is the engine failing to observe, not
    /// the payload failing: no terminal fact is invented, and the diagnostic
    /// write that would have explained it is attempted and its own failure
    /// swallowed rather than escalated.
    #[test]
    fn a_capture_the_store_will_not_keep_leaves_the_attempt_unobserved() {
        let engine = engine();
        let armed = Arc::new(AtomicBool::new(false));
        let timeline: Timeline = Arc::default();
        // Refusing everything preserved *after* the launch: the Waking that
        // authorized the attempt is durable, and the terminal boundary's own
        // writes are not.
        let store = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(Watching::refusing_after(&timeline, &armed)),
        );
        let cache = MaterializationCache::with_mechanism(&engine.root, CopyMechanism::Copying);
        let registry = MemoryRecordRegistry::new();
        let sandbox = Watched::arming(&timeline, &armed);
        let executor = Executor::new(
            &store,
            &registry,
            &sandbox,
            &cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .retaining(EvidenceRetention::Always);

        let plan = shell("printf 'why it failed' >&2 ; exit 3", "");
        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the engine could not keep what it observed");

        assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
        assert!(failure.may_have_executed());
        assert!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .expect("the registry answers")
                .is_empty(),
            "no terminal fact is invented for an attempt the engine could not observe"
        );
        assert!(
            registry
                .enumerate(Some(RecordKind::StdioFragment))
                .expect("the registry answers")
                .is_empty(),
            "and the fragment that would have explained it could not be kept either, \
             which is logged rather than escalated: the ambiguity is unchanged"
        );
    }

    /// A spilled capture the engine cannot read back is an engine-side fault
    /// located at the spill, rather than a value quietly reported as empty.
    #[test]
    fn a_spill_that_cannot_be_read_back_is_the_engine_failing_to_observe() {
        let scratch = tempfile::tempdir().expect("a scratch directory");
        let absent = scratch.path().join("no-such-spill");

        assert_eq!(
            resident(&CapturedBytes::Resident(b"held".to_vec())).unwrap(),
            b"held",
            "a resident capture is already in hand"
        );

        let refused = resident(&CapturedBytes::Spilled(absent.clone()))
            .expect_err("there is no spill to read");
        assert!(
            matches!(&refused, SlotObservationError::Unreadable { path, .. } if path == &absent),
            "{refused}"
        );
    }

    #[test]
    fn a_claimed_stream_that_cannot_be_preserved_is_an_observation_failure() {
        let engine = engine();
        let plan = shell(
            "printf captured",
            "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
        );
        let endpoint = CaptureEndpoint::create(engine.root.join("stdout.fifo")).unwrap();
        let spec = SandboxSpec::new(
            engine.root.clone(),
            vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                "printf captured".to_owned(),
            ],
            std::time::Duration::from_secs(5),
        )
        .routing(
            OutputRouting::Pipe(endpoint.path().to_path_buf()),
            OutputRouting::Discard,
        );
        let routing = CaptureRouting::none().draining(
            StreamName::Stdout,
            endpoint,
            plan.capture_mode(StreamName::Stdout),
        );
        let (_, mut streams) = Unsandboxed::new()
            .launch(&spec)
            .unwrap()
            .draining(routing)
            .wait_draining()
            .unwrap();
        let observer = std::sync::Arc::new(giwri_store::RecordingDurability::aborting_at(
            giwri_store::FailPoint::BeforeAcknowledgement,
        ));
        let refusing = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(observer),
        );
        let result = Executor::<AssumedDurable<MemoryObjectStore>, MemoryRecordRegistry, Unsandboxed>::observe_streams(&refusing, &plan, &mut streams);
        assert!(
            result.is_err(),
            "a failed preserve cannot become a stream candidate"
        );
    }

    // ---------------------------------------------------------------- reuse

    /// A realization the provider can identify exactly, so that the half of
    /// the lifecycle that runs *after* the provider has answered can be
    /// measured without a provider ecosystem's tooling standing behind it.
    fn realized(
        identity: &str,
    ) -> crate::runtime_resolution::ObtainedRuntime<crate::runtime_fixture::WholeTreeRuntime> {
        crate::runtime_resolution::ObtainedRuntime::obtained(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            giwri_domain::ContentDigest::compute(
                DigestDomain::RuntimeDefinition,
                b"the pinned Runtime",
            ),
            crate::runtime_fixture::WholeTreeRuntime::exactly(identity, "/executor/local/base"),
        )
    }

    /// A realization the provider cannot identify at all, which is what the
    /// bootstrap host userspace is.
    fn unidentified()
    -> crate::runtime_resolution::ObtainedRuntime<crate::runtime_fixture::ScatteredPathsRuntime>
    {
        crate::runtime_resolution::ObtainedRuntime::obtained(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            giwri_domain::ContentDigest::compute(
                DigestDomain::RuntimeDefinition,
                b"the pinned Runtime",
            ),
            crate::runtime_fixture::ScatteredPathsRuntime::weakly_from(&["/usr"]),
        )
    }

    /// The plan's own resolved input set, made durable — which §4.1 requires
    /// before the attempt that names it, and which the reuse key reads back
    /// rather than reconstructing.
    fn resolving(store: &Store, registry: &MemoryRecordRegistry, body: &str) -> ActivationPlan {
        resolving_in(
            store,
            registry,
            body,
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        )
    }

    /// As [`resolving`], assembling `view`.
    fn resolving_in(
        store: &Store,
        registry: &MemoryRecordRegistry,
        body: &str,
        view: ViewSpec,
    ) -> ActivationPlan {
        let activation = ActivationId::generate();
        // One declared input, because the contract keys each resolved input's
        // value, target and access: a set with none would leave that member
        // stated but never exercised.
        let value = crate::projection::ImmutableValue::file(
            store
                .preserve(DigestDomain::FileContent, b"the source")
                .expect("the value preserves")
                .digest(),
        )
        .expect("a file value");
        let bound = crate::dataflow_fixture::bound("out", "/in/source.txt", value);
        let set = crate::dataflow_fixture::resolved_set_at(activation, &[bound])
            .expect("one input never overlaps itself");
        crate::input_resolution::record_resolved_inputs(store, registry, &set)
            .expect("the set becomes durable");
        ActivationPlan::of_summon(
            activation,
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(body),
            &runtime_of(body),
            None,
            set.id(),
            view,
        )
    }

    /// A Summon declaring `exact` and one declared output slot, so a
    /// substituted Activation has a contract to receive the source's value
    /// into.
    const EXACT: &str = concat!(
        "command = [\"/bin/sh\", \"-c\", \"printf answer > /dist/report.txt\"]\n",
        "reuse = \"exact\"\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );

    /// One plan whose Summon declares `reuse`, with its input set durable.
    fn exact_plan(store: &Store, registry: &MemoryRecordRegistry) -> ActivationPlan {
        resolving(store, registry, EXACT)
    }

    /// The one recorded decision this history holds, when it holds one.
    fn decisions(store: &Store, registry: &MemoryRecordRegistry) -> Vec<ReuseDecision> {
        crate::instance_recovery::recorded_family(
            store,
            registry,
            RecordKind::ReuseDecision,
            ReuseDecision::decode,
        )
        .expect("recorded decisions read")
    }

    fn wakings(store: &Store, registry: &MemoryRecordRegistry) -> Vec<Waking> {
        crate::instance_recovery::recorded_family(
            store,
            registry,
            RecordKind::Waking,
            Waking::decode,
        )
        .expect("recorded attempts read")
    }

    /// A Waking that ran under kernel-enforced isolation, declared `exact`,
    /// resolved, and still has its value — the four things source eligibility
    /// asks — written straight into history because the fixture executor
    /// cannot claim confinement it does not provide.
    fn source_of(
        store: &Store,
        registry: &MemoryRecordRegistry,
        plan: &ActivationPlan,
        key: crate::reuse_key::ReuseKey,
        value: &[u8],
    ) -> RecordId {
        classified_source_of(store, registry, plan, key, value, None)
    }

    /// As [`source_of`], classified into `labels` by `exit_code` when given.
    fn classified_source_of(
        store: &Store,
        registry: &MemoryRecordRegistry,
        plan: &ActivationPlan,
        key: crate::reuse_key::ReuseKey,
        value: &[u8],
        classification: Option<(&[&str], i32)>,
    ) -> RecordId {
        let source_plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            plan.continuation(),
            plan.summon().clone(),
            &summon(EXACT),
            &runtime_of(EXACT),
            None,
            plan.resolved_inputs(),
            plan.view().clone(),
        );
        let waking = Waking::new(
            source_plan.mint_record(RecordKind::Waking),
            WakingId::generate(),
            &source_plan,
            ReuseOutcome::Miss,
            Some(key),
            &crate::runtime_fixture::any_obtained_runtime(),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                    std::time::Duration::from_secs(1),
                ),
            ),
            SandboxKind::LinuxNamespaces,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        );
        record_waking(store, registry, &WakingAdmissions::new(), &waking, None)
            .expect("the source attempt is authorized");
        let held = store
            .preserve(DigestDomain::FileContent, value)
            .expect("the value preserves")
            .digest();
        let resolution = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            source_plan.activation(),
            crate::exec_records::Basis::Waking(waking.waking()),
            vec![SlotCandidate::new(
                name("report"),
                giwri_grammar::SlotKind::File,
                held,
            )],
        );
        let resolution = match classification {
            Some((labels, exit_code)) => resolution.with_outcome_set(
                labels.iter().map(|label| name(label)).collect(),
                crate::OutcomeSelectionEvidence::Exit { exit_code },
            ),
            None => resolution,
        };
        let body = store
            .preserve(
                ActivationResolution::DOMAIN,
                &resolution.to_canonical_bytes(),
            )
            .expect("the body preserves");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(resolution.id(), body)
            .expect("the resolution admits");
        transaction.finalize().expect("the group finalizes");
        resolution.id()
    }

    /// Every attempt whose realization the provider could identify records the
    /// contract it ran under — whatever the declared policy, so a Summon later
    /// switched to `exact` is answerable from facts — and a `never` Summon
    /// mints no decision, because the resolved keyword and that absence are
    /// together the whole explanation.
    #[test]
    fn a_strong_realization_records_its_contract_and_a_never_summon_explains_itself() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let plan = resolving(
            &engine.store,
            &registry,
            "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n",
        );
        assert_eq!(plan.reuse(), giwri_grammar::ReusePolicy::Never);

        let attempt = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect("the attempt reached a known outcome")
            .expect_attempted();
        assert!(
            attempt.waking().reuse_key().is_some(),
            "a strong realization identifies the contract this attempt ran under"
        );
        assert_eq!(attempt.waking().policy(), giwri_grammar::ReusePolicy::Never);
        assert_eq!(attempt.waking().reuse(), ReuseOutcome::Miss);
        assert!(
            decisions(&engine.store, &registry).is_empty(),
            "a declared `never` is explained by the keyword and this absence"
        );
    }

    fn contracted(
        script: &str,
        extra: &str,
        outcomes: &[(&str, &[i32], &[&str])],
    ) -> ActivationPlan {
        let plan = shell(script, extra);
        let outcomes = outcomes
            .iter()
            .map(|(label, codes, slots)| {
                (
                    name(label),
                    giwri_grammar::GateOutcome {
                        selector: giwri_grammar::GateSelector::Exit(
                            codes.iter().copied().collect(),
                        ),
                        slots: (!slots.is_empty())
                            .then(|| slots.iter().map(|slot| name(slot)).collect()),
                    },
                )
            })
            .collect();
        let contract = crate::OutcomeContract::new(plan.slots(), outcomes);
        plan.classified_by(contract)
    }

    fn outcome_of(plan: &ActivationPlan) -> Attempt {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized)
        .execute(plan, any_effective_runtime())
        .expect("the attempt reached a known outcome")
        .expect_attempted()
    }

    fn outcome_set(attempt: &Attempt) -> Option<BTreeSet<Name>> {
        match attempt.fate() {
            Some(ActivationFate::Resolved(resolution)) => resolution.outcomes().cloned(),
            _ => None,
        }
    }

    /// §4.2: every matching label, the successful empty set, and a claimed
    /// nonzero exit all resolve; an unclaimed nonzero exit does not.
    #[test]
    fn an_outcome_contract_classifies_the_whole_matching_label_set() {
        let both = contracted("exit 0", "", &[("api", &[0], &[]), ("auth", &[0], &[])]);
        let attempt = outcome_of(&both);
        assert_eq!(
            outcome_set(&attempt),
            Some(BTreeSet::from([name("api"), name("auth")]))
        );
        let empty = contracted("exit 0", "", &[("fail", &[1], &[]), ("retry", &[75], &[])]);
        assert_eq!(outcome_set(&outcome_of(&empty)), Some(BTreeSet::new()));
        let claimed = contracted("exit 75", "", &[("retry", &[75], &[])]);
        let attempt = outcome_of(&claimed);
        assert_eq!(attempt.disposition(), Disposition::Resolved);
        assert_eq!(outcome_set(&attempt), Some(BTreeSet::from([name("retry")])));
        let unclaimed = contracted("exit 9", "", &[("retry", &[75], &[])]);
        let attempt = outcome_of(&unclaimed);
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert_eq!(outcome_set(&attempt), None);
    }

    /// A selected label's slot is required; an unselected label's is not.
    #[test]
    fn a_selected_label_requires_its_slot_and_an_unselected_one_does_not() {
        let slots = "slots.report = { path = \"/dist/report\", kind = \"file\" }";
        let missing = contracted(
            "exit 1",
            slots,
            &[("fail", &[1], &["report"]), ("pass", &[0], &[])],
        );
        assert_eq!(
            outcome_of(&missing).disposition(),
            Disposition::ContractFailed
        );
        let unselected = contracted(
            "exit 0",
            slots,
            &[("fail", &[1], &["report"]), ("pass", &[0], &[])],
        );
        let attempt = outcome_of(&unselected);
        assert_eq!(attempt.disposition(), Disposition::Resolved);
        assert_eq!(outcome_set(&attempt), Some(BTreeSet::from([name("pass")])));
        let selected = contracted(
            "printf r > dist/report; exit 1",
            slots,
            &[("fail", &[1], &["report"]), ("pass", &[0], &[])],
        );
        let attempt = outcome_of(&selected);
        assert_eq!(outcome_set(&attempt), Some(BTreeSet::from([name("fail")])));
        assert!(
            matches!(attempt.fate(), Some(ActivationFate::Resolved(resolution)) if resolution.slots().len() == 1),
            "the claimed exit resolves with its one slot"
        );
    }

    /// A gate whose labels come from the JSON value it wrote: `go` and
    /// `high` on the verdict's fields, `hold` also requiring `notes`.
    fn value_gated(script: &str) -> ActivationPlan {
        let plan = shell(
            script,
            concat!(
                "slots.verdict = { path = \"/dist/verdict.json\", kind = \"json\", shape = ",
                "{ type = \"object\", fields = { decision = { type = \"enum\", values = ",
                "[\"go\", \"hold\"] }, score = { type = \"integer\", min = 0, max = 100 } } } }\n",
                "slots.notes = { path = \"/dist/notes\", kind = \"file\" }\n",
            ),
        );
        let gate = |text: &str| {
            giwri_grammar::GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome")
                .unwrap()
        };
        let outcomes = BTreeMap::from([
            (name("go"), gate("value='verdict.decision'\neq='go'")),
            (
                name("hold"),
                gate("value='verdict.decision'\neq='hold'\nslots=['notes']"),
            ),
            (name("high"), gate("value='verdict.score'\nge=80")),
        ]);
        let contract = crate::OutcomeContract::new(plan.slots(), outcomes);
        plan.classified_by(contract)
    }

    /// A value-selected gate runs, and its resolution is schema 4 with its
    /// whole label set and value selection evidence, accepted by the
    /// terminal group check that recorded it. A nonzero exit records an
    /// execution failure and no resolution.
    #[test]
    fn a_value_selected_gate_records_its_label_set_with_value_evidence() {
        let plan = value_gated(
            "printf '{\\\"decision\\\":\\\"go\\\",\\\"score\\\":90}' > dist/verdict.json",
        );
        let attempt = outcome_of(&plan);
        assert_eq!(attempt.disposition(), Disposition::Resolved);
        let resolution = attempt
            .fate()
            .and_then(ActivationFate::resolution)
            .expect("a resolved gate settles with a resolution");
        let stored = crate::exec_records::ActivationResolutionFacts::decode(
            &resolution.to_canonical_bytes(),
        )
        .expect("the resolution reads back");
        assert_eq!(
            stored.outcomes(),
            Some(&BTreeSet::from([name("go"), name("high")]))
        );
        assert_eq!(
            stored.outcome_selection(),
            Some(crate::OutcomeSelectionEvidence::Value)
        );
        assert_eq!(resolution.slots().len(), 1, "only the verdict is required");

        let failed = outcome_of(&value_gated(
            "printf '{\\\"decision\\\":\\\"go\\\",\\\"score\\\":1}' > dist/verdict.json; exit 1",
        ));
        assert_eq!(failed.disposition(), Disposition::ExecutionFailed);
        assert_eq!(
            failed
                .result()
                .classification()
                .detail()
                .map(DispositionDetail::code),
            Some(DetailCode::NonzeroExit)
        );
        assert!(matches!(failed.fate(), Some(ActivationFate::Terminal(_))));
    }

    /// One accessor answers where an Activation's values are, however it
    /// reached them — so a caller pushing a resolution downstream never has to
    /// know whether a process ran.
    #[test]
    fn one_accessor_answers_where_an_activations_values_are() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let outcome = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized)
        .execute(&shell("exit 0", ""), any_effective_runtime())
        .expect("the attempt reached a known outcome");
        assert!(
            outcome.resolution().is_some(),
            "an attempt that resolved carries the values it resolved"
        );
        assert_eq!(
            outcome.expect_attempted().disposition(),
            Disposition::Resolved
        );
    }

    /// A provider that cannot say which userspace it realized has nothing to
    /// compare, so an `exact` Summon under one misses before any lookup and
    /// its attempt records no contract at all.
    #[test]
    fn a_weak_realization_yields_no_contract_and_a_named_miss() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let plan = exact_plan(&engine.store, &registry);
        let attempt = executor
            .realized(&plan, any_effective_runtime(), &unidentified())
            .expect("the attempt reached a known outcome")
            .expect_attempted();
        assert_eq!(attempt.waking().reuse_key(), None);
        assert_eq!(attempt.waking().policy(), giwri_grammar::ReusePolicy::Exact);

        let recorded = decisions(&engine.store, &registry);
        assert_eq!(recorded.len(), 1, "an exact miss says why, and once");
        assert_eq!(recorded[0].activation(), plan.activation());
        assert_eq!(recorded[0].key(), None);
        assert_eq!(
            recorded[0].answer(),
            ReuseAnswer::Miss {
                reason: MissReason::WeakRuntimeIdentity
            }
        );
    }

    /// An `exact` Activation whose contract no eligible source shares runs,
    /// and the miss becomes durable in the same transaction that authorized
    /// the attempt it explains.
    #[test]
    fn an_exact_miss_is_recorded_beside_the_attempt_it_authorized() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let plan = exact_plan(&engine.store, &registry);
        let attempt = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect("the attempt reached a known outcome")
            .expect_attempted();
        let key = attempt
            .waking()
            .reuse_key()
            .expect("a strong realization identifies the contract");

        let recorded = decisions(&engine.store, &registry);
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].key(), Some(key));
        assert_eq!(
            recorded[0].answer(),
            ReuseAnswer::Miss {
                reason: MissReason::NoSource
            }
        );
    }

    /// Two eligible attempts that differ only in what their cache held
    /// compute one key, so the second is a hit — and a hit runs nothing,
    /// mounts nothing and publishes nothing.
    #[test]
    fn cache_contents_do_not_key_and_a_reused_summon_publishes_nothing() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);
        let cache = giwri_grammar::CacheName::new("c").unwrap();
        let store = crate::cache_mount::CacheStore::beneath(engine.cache.engine_root());
        let seed = |file: &str| {
            let claim = store.claim(&cache, WakingId::generate()).unwrap();
            std::fs::write(claim.upper().join(file), b"seed").unwrap();
            assert!(matches!(
                claim.publish(),
                crate::cache_mount::CacheOutcome::Published { .. }
            ));
        };
        let cached = || {
            resolving_in(
                &engine.store,
                &registry,
                EXACT,
                ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))])
                    .with_caches(vec![crate::view_assembly::CacheBinding::new(
                        cache.clone(),
                        view_path("/cache/c"),
                    )]),
            )
        };
        let directory = engine
            .cache
            .engine_root()
            .join(crate::cache_mount::CACHE_DIRECTORY)
            .join("c");

        seed("before");
        let first = cached();
        let key = executor
            .realized(&first, any_effective_runtime(), &realized("sha256:one"))
            .expect("the first attempt reached a known outcome")
            .expect_attempted()
            .waking()
            .reuse_key()
            .expect("a strong realization identifies the contract");
        assert_ne!(
            Some(key),
            executor
                .realized(
                    &exact_plan(&engine.store, &registry),
                    any_effective_runtime(),
                    &realized("sha256:one")
                )
                .expect("an uncached attempt")
                .expect_attempted()
                .waking()
                .reuse_key(),
            "the declared cache is part of the contract"
        );
        source_of(&engine.store, &registry, &first, key, b"the prior answer");

        seed("after");
        let entries = std::fs::read_dir(&directory).unwrap().count();
        let current = std::fs::read_link(directory.join(crate::cache_mount::CURRENT)).unwrap();
        let outcome = executor
            .realized(&cached(), any_effective_runtime(), &realized("sha256:one"))
            .expect("the Activation is resolved");
        let answer = outcome.decision().map(ReuseDecision::answer);
        assert!(
            matches!(answer, Some(ReuseAnswer::Hit { .. })),
            "{outcome:?}"
        );
        assert_eq!(
            std::fs::read_dir(&directory).unwrap().count(),
            entries,
            "no generation and no Waking directory was made"
        );
        assert_eq!(
            std::fs::read_link(directory.join(crate::cache_mount::CURRENT)).unwrap(),
            current
        );
    }

    /// The `exact` plan classified by `{fail: exit 1, pass: exit 0}`.
    fn classified_exact_plan(store: &Store, registry: &MemoryRecordRegistry) -> ActivationPlan {
        let plan = exact_plan(store, registry);
        let exit = |code: i32| giwri_grammar::GateOutcome {
            selector: giwri_grammar::GateSelector::Exit(BTreeSet::from([code])),
            slots: None,
        };
        let contract = crate::OutcomeContract::new(
            plan.slots(),
            [(name("fail"), exit(1)), (name("pass"), exit(0))]
                .into_iter()
                .collect(),
        );
        plan.classified_by(contract)
    }

    /// Plan item 6.5: an outcome-classified Activation keys its selector
    /// contract, and a hit substitutes the source's whole label set and the
    /// exit that selected it, counting witnesses over both.
    #[test]
    fn a_classified_hit_substitutes_the_label_set_and_its_exit() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);
        let key_of = |plan: &ActivationPlan| {
            executor
                .realized(plan, any_effective_runtime(), &realized("sha256:one"))
                .expect("the attempt reached a known outcome")
                .expect_attempted()
                .waking()
                .reuse_key()
                .expect("a strong realization identifies the contract")
        };
        let unclassified = key_of(&exact_plan(&engine.store, &registry));
        let first = classified_exact_plan(&engine.store, &registry);
        let key = key_of(&first);
        assert_ne!(key, unclassified, "the selector contract is keyed");
        let source = classified_source_of(
            &engine.store,
            &registry,
            &first,
            key,
            b"the prior answer",
            Some((&["fail"], 1)),
        );

        let plan = classified_exact_plan(&engine.store, &registry);
        let outcome = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect("the Activation is resolved");
        let decision = outcome.decision().expect("a hit").clone();
        assert_eq!(
            decision.answer(),
            ReuseAnswer::Hit {
                source,
                witnesses: 1
            }
        );
        assert!(decision.uses_outcome_witnesses());
        let resolution = outcome.resolution().expect("a resolution").clone();
        assert_eq!(
            resolution.basis(),
            crate::exec_records::Basis::Substitution(source)
        );
        let stored = crate::exec_records::ActivationResolutionFacts::decode(
            &resolution.to_canonical_bytes(),
        )
        .expect("the substituted resolution reads back");
        assert_eq!(stored.outcomes(), Some(&BTreeSet::from([name("fail")])));
        assert_eq!(
            stored.outcome_selection(),
            Some(crate::OutcomeSelectionEvidence::Exit { exit_code: 1 })
        );
    }

    /// The whole of a hit: no Waking, no `WakingResult`, no fault decision,
    /// and a current-run resolution carrying the source's values under a basis
    /// that names where they came from.
    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one hit is checked across every record family it must and must not admit"
    )]
    fn an_eligible_source_resolves_the_activation_without_any_attempt() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        // The contract this Activation would run under, learned by running it
        // once rather than by recomputing it here.
        let first = exact_plan(&engine.store, &registry);
        let key = executor
            .realized(&first, any_effective_runtime(), &realized("sha256:one"))
            .expect("the first attempt reached a known outcome")
            .expect_attempted()
            .waking()
            .reuse_key()
            .expect("a strong realization identifies the contract");
        let source = source_of(&engine.store, &registry, &first, key, b"the prior answer");
        let attempts_before = wakings(&engine.store, &registry).len();
        let results_before = registry
            .enumerate(Some(RecordKind::WakingResult))
            .expect("an enumeration")
            .len();

        let plan = exact_plan(&engine.store, &registry);
        let outcome = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect("the Activation is resolved");
        let decision = outcome
            .decision()
            .expect("an eligible source resolves the Activation by substitution")
            .clone();
        let resolution = outcome
            .resolution()
            .expect("and hands it the values it was resolved with")
            .clone();

        assert_eq!(
            wakings(&engine.store, &registry).len(),
            attempts_before,
            "no process ran, so no attempt was authorized"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::WakingResult))
                .expect("an enumeration")
                .len(),
            results_before,
            "and there is no terminal attempt fact either"
        );
        assert_eq!(
            decision.answer(),
            ReuseAnswer::Hit {
                source,
                witnesses: 1
            }
        );
        assert_eq!(decision.key(), Some(key));
        assert!(!decision.uses_outcome_witnesses());
        let recorded_decision =
            crate::reuse_decision::ReuseDecision::decode(&decision.to_canonical_bytes())
                .expect("the outcome-witness schema reads back");
        assert!(!recorded_decision.uses_outcome_witnesses());
        assert_eq!(resolution.activation(), plan.activation());
        assert_eq!(
            resolution.basis(),
            crate::exec_records::Basis::Substitution(source)
        );
        assert_eq!(resolution.outcome(), None);
        assert_eq!(
            resolution.value(&name("report")),
            Some(giwri_domain::ContentDigest::compute(
                DigestDomain::FileContent,
                b"the prior answer"
            )),
            "the values are the resolution, so they are this Activation's now"
        );
        assert!(registry.lookup(decision.id()).expect("a lookup").is_some());
        assert!(
            registry
                .lookup(resolution.id())
                .expect("a lookup")
                .is_some()
        );
        let stored_resolution = registry
            .lookup(resolution.id())
            .expect("a lookup")
            .expect("the substituted resolution is admitted");
        let stored_bytes = engine
            .store
            .load(&stored_resolution.digest())
            .expect("the substituted resolution body loads");
        let stored_facts = crate::exec_records::ActivationResolutionFacts::decode(&stored_bytes)
            .expect("the substituted resolution reads back");
        assert_eq!(stored_facts.outcome(), None);

        // A retry never substitutes, whatever the store holds: the attempt
        // exists because the Activation is being tried again.
        let retried = plan.at(AttemptCoordinates::after(1, WakingId::generate()));
        let attempt = executor
            .realized(&retried, any_effective_runtime(), &realized("sha256:one"))
            .expect("a retry runs")
            .expect_attempted();
        assert_eq!(
            attempt.waking().reuse_key(),
            Some(key),
            "a retry still records the contract, so a later source may be one"
        );
        let retry_miss = decisions(&engine.store, &registry)
            .into_iter()
            .find(|decision| {
                decision.answer()
                    == ReuseAnswer::Miss {
                        reason: MissReason::RetryAttempt,
                    }
            })
            .expect("a retry records why it did not substitute");
        assert_eq!(retry_miss.key(), Some(key));
    }

    /// A contract that cannot compose decides nothing about reuse: no view was
    /// staged, no attempt was authorized, and no decision was minted about a
    /// program that could never have run.
    #[test]
    fn a_contract_that_cannot_compose_is_a_staging_failure_and_mints_no_decision() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let coherent = exact_plan(&engine.store, &registry);
        let plan = ActivationPlan::of_summon(
            coherent.activation(),
            coherent.continuation(),
            coherent.summon().clone(),
            &summon(EXACT),
            &runtime_of(EXACT),
            None,
            coherent.resolved_inputs(),
            ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/dist")),
            ]),
        );

        let failure = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect_err("two kinds at one node are not one contract");
        assert!(matches!(failure, ExecutionFailure::Staging(_)));
        assert!(!failure.may_have_executed());
        assert!(
            decisions(&engine.store, &registry).is_empty(),
            "nothing was decided, because there was no contract to decide about"
        );
        assert!(
            wakings(&engine.store, &registry).is_empty(),
            "and no attempt was authorized"
        );
    }

    /// The input set §4.1 makes authoritative is read back rather than
    /// reconstructed, so a history that cannot supply it stops before any
    /// decision is reached — deliberately not as a miss.
    #[test]
    fn a_contract_that_cannot_be_read_stops_before_any_decision() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        // No record states these inputs at all.
        let orphaned = plan_of(EXACT);
        let failure = executor
            .realized(&orphaned, any_effective_runtime(), &realized("sha256:one"))
            .expect_err("no admitted record states these inputs");
        assert!(matches!(failure, ExecutionFailure::Lookup(_)));
        assert!(
            failure
                .to_string()
                .contains("reuse planning reached no answer")
        );
        assert!(std::error::Error::source(&failure).is_some());
        assert!(!failure.may_have_executed());
        assert_eq!(failure.ambiguous_waking(), None);

        // A record states them and this build cannot read what it says.
        let body = engine
            .store
            .preserve(crate::input_resolution::ResolvedInputSet::DOMAIN, b"{}")
            .expect("bytes preserve");
        let id = RecordId::generate(RecordKind::ResolvedInputSet);
        let mut transaction = registry.begin().expect("a transaction");
        transaction.admit(id, body).expect("it admits");
        transaction.finalize().expect("it finalizes");
        let unreadable = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(EXACT),
            &runtime_of(EXACT),
            None,
            id,
            ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        );
        let failure = executor
            .realized(
                &unreadable,
                any_effective_runtime(),
                &realized("sha256:one"),
            )
            .expect_err("that is not an input set this build can read");
        assert!(matches!(failure, ExecutionFailure::Lookup(_)));
        assert!(
            decisions(&engine.store, &registry).is_empty(),
            "a search that could not be performed is not a miss"
        );
    }

    /// A history whose own `Waking` family this build cannot read has
    /// established nothing about whether a source exists, so planning stops
    /// rather than recording a search it never performed.
    #[test]
    fn a_source_projection_that_cannot_be_read_stops_before_any_decision() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let plan = exact_plan(&engine.store, &registry);
        let body = engine
            .store
            .preserve(Waking::DOMAIN, b"{\"schema\":4}")
            .expect("bytes preserve");
        let mut transaction = registry.begin().expect("a transaction");
        transaction
            .admit(RecordId::generate(RecordKind::Waking), body)
            .expect("it admits");
        transaction.finalize().expect("it finalizes");

        let failure = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect_err("this build cannot read that attempt");
        assert!(matches!(failure, ExecutionFailure::Lookup(_)));
        assert!(
            registry
                .enumerate(Some(RecordKind::ReuseDecision))
                .expect("an enumeration")
                .is_empty(),
            "a search that could not be performed is not a miss"
        );
    }

    /// A substitution group the store will not accept leaves the Activation
    /// exactly as unresolved as it was: nothing ran, and nothing was recorded.
    #[test]
    fn a_substitution_the_store_refuses_leaves_the_activation_unresolved() {
        let engine = engine();
        let armed = Arc::new(AtomicBool::new(false));
        let timeline: Timeline = Arc::default();
        let store = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(Watching::refusing_after(&timeline, &armed)),
        );
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let first = exact_plan(&store, &registry);
        let key = executor
            .realized(&first, any_effective_runtime(), &realized("sha256:one"))
            .expect("the first attempt reached a known outcome")
            .expect_attempted()
            .waking()
            .reuse_key()
            .expect("a strong realization identifies the contract");
        source_of(&store, &registry, &first, key, b"the prior answer");

        let plan = exact_plan(&store, &registry);
        // Everything preserved from here is refused, so the substitution's own
        // bodies never become durable.
        armed.store(true, Ordering::SeqCst);
        let failure = executor
            .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
            .expect_err("the group could not be made authoritative");
        assert!(matches!(failure, ExecutionFailure::Substitution(_)));
        assert!(failure.to_string().contains("the Activation is"));
        assert!(std::error::Error::source(&failure).is_some());
        assert!(
            !failure.may_have_executed(),
            "nothing ran, so nothing can have run"
        );
        assert_eq!(failure.ambiguous_waking(), None);
        assert!(
            registry
                .enumerate(Some(RecordKind::ActivationResolution))
                .expect("an enumeration")
                .len()
                == 1,
            "only the source stands; the refused group recorded nothing"
        );
    }

    /// One outcome answers the four questions a caller has, for both rows —
    /// which is what lets a caller push a resolution downstream without
    /// knowing whether a process ran.
    #[test]
    fn an_outcome_answers_the_same_questions_however_it_was_reached() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized);

        let attempted = executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the attempt reached a known outcome");
        assert_eq!(attempted.disposition(), Disposition::Resolved);
        assert!(attempted.waking().is_some());
        assert_eq!(
            attempted.engine_diagnostic(),
            None,
            "a payload that ended has no non-launch to explain"
        );
        assert!(attempted.resolution().is_some());

        // A realization the development sandbox refuses: the Waking is
        // authorized, the engine observes that nothing started, and the prose
        // reaches the caller once.
        let refused = executor
            .realized(
                &shell("exit 0", ""),
                any_effective_runtime(),
                &unidentified(),
            )
            .expect("a known non-launch is a known outcome");
        assert_eq!(refused.disposition(), Disposition::ExecutionFailed);
        assert!(
            refused
                .engine_diagnostic()
                .is_some_and(|failure| failure.contains("private mount namespace")),
            "the engine's own account of why nothing started"
        );
        assert!(refused.resolution().is_none());

        let substituted = ActivationOutcome::Substituted {
            decision: Box::new(ReuseDecision::new(
                RecordId::generate(RecordKind::ReuseDecision),
                ActivationId::generate(),
                None,
                ReuseAnswer::Hit {
                    source: RecordId::generate(RecordKind::ActivationResolution),
                    witnesses: 1,
                },
            )),
            resolution: ActivationResolution::of_substitution(
                RecordId::generate(RecordKind::ActivationResolution),
                ActivationId::generate(),
                RecordId::generate(RecordKind::ActivationResolution),
                Vec::new(),
            ),
        };
        assert_eq!(
            substituted.disposition(),
            Disposition::Resolved,
            "a hit decides only that this Activation's values are a prior resolution's"
        );
        assert_eq!(substituted.waking(), None, "no process ran");
        assert!(substituted.decision().is_some());
        assert!(
            attempted.decision().is_none(),
            "an attempt's own decision is recorded beside the Waking it authorized"
        );
        assert_eq!(
            substituted.engine_diagnostic(),
            None,
            "nothing was launched and nothing failed to launch either"
        );
        assert!(substituted.resolution().is_some());
        assert!(format!("{substituted:?}").contains("Substituted"));
        assert_eq!(substituted, substituted.clone());
    }

    /// A caller that arranged a physical attempt and was handed a
    /// substitution has had its premise falsified, and answering an absence
    /// would let it go on asserting about nothing.
    #[test]
    #[should_panic(expected = "resolved by substitution")]
    fn expecting_an_attempt_of_a_substituted_activation_is_a_falsified_premise() {
        let decision = ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            ActivationId::generate(),
            None,
            ReuseAnswer::Hit {
                source: RecordId::generate(RecordKind::ActivationResolution),
                witnesses: 1,
            },
        );
        let resolution = ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            ActivationId::generate(),
            RecordId::generate(RecordKind::ActivationResolution),
            Vec::new(),
        );
        let substituted = ActivationOutcome::Substituted {
            decision: Box::new(decision),
            resolution,
        };
        assert!(substituted.resolution().is_some());
        drop(substituted.expect_attempted());
    }

    // -----------------------------------------------------------------------
    // Gated (fail-fast) attempts: staging, settlement and stop arbitration
    // -----------------------------------------------------------------------

    /// Aborts each listed registry transaction to begin, counting from one.
    #[derive(Debug)]
    struct AbortNth {
        nth: Vec<u32>,
        seen: Mutex<u32>,
    }

    impl DurabilityObserver for AbortNth {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point != RegistryFailPoint::BeforeTransaction {
                return Continue::Proceed;
            }
            let mut seen = self.seen.lock().expect("the count is not poisoned");
            *seen += 1;
            if self.nth.contains(&*seen) {
                Continue::Abort
            } else {
                Continue::Proceed
            }
        }
    }

    fn occurrence() -> crate::GroupStopKey {
        crate::GroupStopKey::new(
            RecordId::generate(RecordKind::ExecutionContinuation),
            name("suites"),
            Vec::new(),
            vec![RecordId::generate(RecordKind::Activation)],
        )
        .unwrap()
    }

    fn member_of(plan: &ActivationPlan) -> RecordId {
        RecordId::new(RecordKind::Activation, plan.activation().as_uuid()).unwrap()
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "it stands in for the stop's record writer, which can fail"
    )]
    fn fates(open: &[RecordId]) -> Result<Vec<RecordId>, ()> {
        Ok(open
            .iter()
            .map(|_| RecordId::generate(RecordKind::TerminalDisposition))
            .collect())
    }

    const REPORT: &str = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";

    /// Polls `ready` every 10 ms until it holds. A test's own wait has no
    /// branch of its own, so its coverage never depends on how far another
    /// thread got before the first look.
    fn wait_until(mut ready: impl FnMut() -> bool) {
        while !ready() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn wait_until_polls_until_its_condition_holds() {
        let mut looks = 0;
        wait_until(|| {
            looks += 1;
            looks == 3
        });
        assert_eq!(looks, 3);
    }

    fn staged_kinds(registry: &MemoryRecordRegistry, kind: RecordKind) -> usize {
        registry.enumerate(Some(kind)).unwrap().len()
    }

    /// A gated attempt nobody stops stages its output, wins its settlement
    /// claim, and only then publishes into the CAS; its staging is gone.
    #[test]
    fn a_gated_attempt_that_wins_its_settlement_publishes_its_staged_output() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("printf done > dist/report.txt", REPORT);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key,
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let staged = executor
            .execute_staged(&plan, any_effective_runtime(), &gate)
            .unwrap();
        assert_eq!(staged.stopped(), None);
        let outcome = staged.settled().expect("an unstopped member settles");
        let resolution = outcome.resolution().expect("it resolved");
        let value = resolution.value(&name("report")).unwrap();
        assert!(engine.store.contains(&value).unwrap(), "published");
        let claims = registry.enumerate(Some(RecordKind::MemberClaim)).unwrap();
        let claim =
            crate::MemberClaimRecord::decode(&engine.store.load(&claims[0].digest()).unwrap())
                .unwrap();
        let binding = claim.settlement_binding().expect("a settlement claim");
        assert!(binding.staged().contains(&value));
        assert_eq!(binding.result().0, outcome_result(&outcome));
        let waking = outcome.waking().unwrap();
        assert!(
            !crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking).exists()
        );
    }

    fn outcome_result(outcome: &ActivationOutcome) -> RecordId {
        outcome.clone().expect_attempted().result().id()
    }

    /// A stop claimed while the member runs ends its process tree for real
    /// and makes it `cancelled`: its partial slot never reaches the CAS, it
    /// records no result, and its staging is discarded.
    #[test]
    fn a_stop_won_while_a_gated_member_runs_cancels_it_and_publishes_nothing() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("printf partial > dist/report.txt; sleep 30", REPORT);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key.clone(),
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let started = std::time::Instant::now();
        let (outcome, stopped) = std::thread::scope(|scope| {
            let stopping = scope.spawn(|| {
                wait_until(|| staged_kinds(&registry, RecordKind::Waking) != 0);
                std::thread::sleep(std::time::Duration::from_millis(200));
                arbiter.stop(&key, fates).unwrap()
            });
            let outcome = executor
                .execute_staged(&plan, any_effective_runtime(), &gate)
                .unwrap();
            (outcome, stopping.join().unwrap())
        });
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        let (waking, cancelled) = outcome.stopped().expect("a stopped member is cancelled");
        assert_eq!(cancelled, stopped[0].1);
        let waking = waking.expect("it had started");
        let partial = ContentDigest::compute(DigestDomain::FileContent, b"partial");
        assert!(!engine.store.contains(&partial).unwrap());
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
        assert_eq!(staged_kinds(&registry, RecordKind::MemberClaim), 0);
        assert!(
            !crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking).exists()
        );
    }

    /// A member stopped before its Waking never starts.
    #[test]
    fn a_gated_member_stopped_before_its_waking_never_starts() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("printf done > dist/report.txt", REPORT);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let stopped = arbiter.stop(&key, fates).unwrap();
        let gate = crate::MemberGate::new(
            &arbiter,
            key,
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let outcome = executor
            .execute_staged(&plan, any_effective_runtime(), &gate)
            .unwrap();
        assert_eq!(
            outcome,
            StagedOutcome::Cancelled {
                waking: None,
                cancelled: stopped[0].1
            }
        );
        assert_eq!(outcome.settled(), None);
        assert_eq!(staged_kinds(&registry, RecordKind::Waking), 0);
    }

    /// The executor's own record of each crash between claim and
    /// publication: a failed claim leaves the member open and its staging
    /// gone; a won claim whose publication failed keeps its staging for
    /// recovery to finish.
    #[test]
    fn a_failed_claim_discards_staging_and_a_failed_publication_keeps_it() {
        for (nth, kept) in [(4, false), (5, true)] {
            let engine = engine();
            let registry =
                MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(AbortNth {
                    nth: vec![nth],
                    seen: Mutex::new(0),
                })));
            let sandbox = Unsandboxed::new();
            let executor = Executor::new(
                &engine.store,
                &registry,
                &sandbox,
                &engine.cache,
                engine.workspace(),
                ExecutorInstanceId::generate(),
            );
            let plan = shell("printf done > dist/report.txt", REPORT);
            let arbiter = crate::GroupArbiter::new();
            let key = occurrence();
            arbiter.dispatched(&key, member_of(&plan));
            let gate = crate::MemberGate::new(
                &arbiter,
                key,
                member_of(&plan),
                RecordId::generate(RecordKind::ExecutionContinuation),
                &engine.store,
                &registry,
            );
            let failure = executor
                .execute_staged(&plan, any_effective_runtime(), &gate)
                .unwrap_err();
            let waking = failure.ambiguous_waking().expect("the Waking was admitted");
            assert_eq!(
                crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking)
                    .exists(),
                kept,
                "transaction {nth}"
            );
            assert_eq!(
                staged_kinds(&registry, RecordKind::MemberClaim),
                usize::from(kept)
            );
            assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
        }
    }

    /// A staging that cannot be created is an observation failure of an
    /// admitted Waking, whichever sandbox would have run it.
    #[test]
    fn a_gated_attempt_needs_staging_and_a_stoppable_sandbox() {
        let engine = engine();
        std::fs::create_dir_all(engine.cache.engine_root()).unwrap();
        std::fs::write(
            engine.cache.engine_root().join(crate::STAGING_DIRECTORY),
            b"x",
        )
        .unwrap();
        let timeline: Timeline = Arc::default();
        refused_gated(&engine, &Unsandboxed::new());
        refused_gated(&engine, &Watched::running(&timeline));
    }

    fn refused_gated<S: Sandbox>(engine: &Engine, sandbox: &S) {
        let registry = MemoryRecordRegistry::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("exit 0", "");
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key,
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let failure = executor
            .execute_staged(&plan, any_effective_runtime(), &gate)
            .unwrap_err();
        assert!(failure.may_have_executed(), "{failure}");
    }

    /// A gated attempt whose settlement claim was admitted and whose
    /// publication was cut by the listed registry transactions (the fifth is
    /// its publication): the member, its Waking, and its engine.
    fn won_but_unpublished(abort: Vec<u32>) -> (Engine, MemoryRecordRegistry, RecordId, WakingId) {
        let engine = engine();
        let registry =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(AbortNth {
                nth: abort,
                seen: Mutex::new(0),
            })));
        let sandbox = Unsandboxed::new();
        let plan = shell("printf done > dist/report.txt", REPORT);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let waking = {
            let executor = Executor::new(
                &engine.store,
                &registry,
                &sandbox,
                &engine.cache,
                engine.workspace(),
                ExecutorInstanceId::generate(),
            );
            let gate = crate::MemberGate::new(
                &arbiter,
                key,
                member_of(&plan),
                RecordId::generate(RecordKind::ExecutionContinuation),
                &engine.store,
                &registry,
            );
            executor
                .execute_staged(&plan, any_effective_runtime(), &gate)
                .unwrap_err()
                .ambiguous_waking()
                .unwrap()
        };
        (engine, registry, member_of(&plan), waking)
    }

    fn recover(
        engine: &Engine,
        registry: &MemoryRecordRegistry,
    ) -> Result<crate::MemberRecovery, crate::MemberRecoveryError> {
        crate::recover_group_members(
            &engine.store,
            registry,
            engine.cache.engine_root(),
            &registry.enumerate(None).unwrap(),
        )
    }

    /// Crash after the settlement claim, before its publication was
    /// admitted: recovery publishes exactly the staged objects, discards the
    /// staging, and a second recovery has nothing left to do.
    #[test]
    fn recovery_finishes_a_won_settlement_from_its_staging_once() {
        let (engine, registry, member, waking) = won_but_unpublished(vec![5]);
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
        let recovered = recover(&engine, &registry).unwrap();
        assert_eq!(recovered.published, [member]);
        assert!(recovered.wrote());
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 1);
        assert_eq!(staged_kinds(&registry, RecordKind::ActivationResolution), 1);
        assert!(
            !crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking).exists()
        );
        let again = recover(&engine, &registry).unwrap();
        assert!(
            !again.wrote(),
            "a finished settlement is not published twice"
        );
    }

    /// Two crashes: the attempt's publication and recovery's first
    /// publication are both cut; the next recovery still converges.
    #[test]
    fn recovery_converges_across_a_second_crash() {
        let (engine, registry, member, _) = won_but_unpublished(vec![5, 6]);
        assert!(matches!(
            recover(&engine, &registry),
            Err(crate::MemberRecoveryError::HeldForRepair { member: held, .. }) if held == member
        ));
        assert_eq!(recover(&engine, &registry).unwrap().published, [member]);
    }

    /// Crash after publication, before the staging was removed: recovery
    /// publishes nothing and only removes the finished staging.
    #[test]
    fn recovery_discards_the_staging_of_a_finished_settlement() {
        let (engine, registry, member, waking) = won_but_unpublished(vec![5]);
        recover(&engine, &registry).unwrap();
        crate::SettlementStaging::create(engine.cache.engine_root(), waking).unwrap();
        let recovered = recover(&engine, &registry).unwrap();
        assert!(!recovered.published.contains(&member));
        assert!(
            !crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking).exists()
        );
    }

    /// Missing or corrupt staging holds a won settlement for repair: it is
    /// never converted into a cancellation, and nothing is admitted.
    #[test]
    fn missing_or_corrupt_staging_is_held_for_repair() {
        let (engine, registry, member, waking) = won_but_unpublished(vec![5]);
        let directory = crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking);
        let objects = walk_files(&directory);
        assert_ne!(objects.len(), 0);
        for object in &objects {
            std::fs::set_permissions(object, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::fs::write(object, b"not what was staged").unwrap();
        }
        let corrupt = recover(&engine, &registry).unwrap_err();
        assert!(
            matches!(corrupt, crate::MemberRecoveryError::HeldForRepair { member: held, .. } if held == member)
        );
        assert!(corrupt.to_string().contains("held for repair"), "{corrupt}");
        crate::SettlementStaging::discard_for(engine.cache.engine_root(), waking).unwrap();
        // A staging that cannot even be opened is held too.
        std::fs::write(&directory, b"not a staging directory").unwrap();
        let unopenable = recover(&engine, &registry).unwrap_err();
        assert!(matches!(
            unopenable,
            crate::MemberRecoveryError::HeldForRepair { .. }
        ));
        std::fs::remove_file(&directory).unwrap();
        let missing = recover(&engine, &registry).unwrap_err();
        assert!(
            missing.to_string().contains("staging is missing"),
            "{missing}"
        );
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
        assert_eq!(staged_kinds(&registry, RecordKind::TerminalDisposition), 0);
    }

    fn walk_files(directory: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut pending = vec![directory.to_path_buf()];
        while let Some(next) = pending.pop() {
            for entry in std::fs::read_dir(&next).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
        }
        files
    }

    /// A gated attempt that leaves its member open records its result alone,
    /// under the arbitration a stop answers to: no settlement claim, no
    /// staging left, and the member still open to its retry or to a stop.
    #[test]
    fn a_gated_attempt_that_leaves_its_member_open_records_alone() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("printf kept > dist/report.txt; exit 1", REPORT)
            .authorizing(AttemptAuthority::AnotherPermitted);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key.clone(),
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let attempt = executor
            .execute_staged(&plan, any_effective_runtime(), &gate)
            .unwrap()
            .settled()
            .expect("no stop came first")
            .expect_attempted();
        assert!(attempt.left_activation_unresolved());
        let recorded = registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .into_iter()
            .map(|record| record.id())
            .collect::<Vec<_>>();
        assert_eq!(recorded, [attempt.result().id()]);
        let kept = ContentDigest::compute(DigestDomain::FileContent, b"kept");
        assert!(
            engine.store.contains(&kept).unwrap(),
            "its evidence is kept"
        );
        assert_eq!(staged_kinds(&registry, RecordKind::MemberClaim), 0);
        assert!(
            !crate::SettlementStaging::directory_for(
                engine.cache.engine_root(),
                attempt.waking().waking()
            )
            .exists()
        );
        let stopped = arbiter.stop(&key, fates).unwrap();
        assert_eq!(stopped[0].0, member_of(&plan), "a stop still finds it open");
    }

    /// A stop that comes first wins over a failure another attempt could
    /// follow: the result is not recorded and the member is cancelled.
    #[test]
    fn a_stop_outranks_a_failure_that_would_have_been_retried() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("sleep 30", "").authorizing(AttemptAuthority::AnotherPermitted);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key.clone(),
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let (outcome, stopped) = std::thread::scope(|scope| {
            let stopping = scope.spawn(|| {
                wait_until(|| staged_kinds(&registry, RecordKind::Waking) != 0);
                arbiter.stop(&key, fates).unwrap()
            });
            let outcome = executor
                .execute_staged(&plan, any_effective_runtime(), &gate)
                .unwrap();
            (outcome, stopping.join().unwrap())
        });
        let (waking, cancelled) = outcome.stopped().expect("a stopped member is cancelled");
        assert!(waking.is_some());
        assert_eq!(cancelled, stopped[0].1);
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
    }

    /// A failure the gate could not record leaves the Waking unobserved, as
    /// a crash there would, and no staging behind.
    #[test]
    fn a_gated_failure_that_cannot_be_recorded_is_unobserved() {
        let engine = engine();
        let registry =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(AbortNth {
                nth: vec![4],
                seen: Mutex::new(0),
            })));
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let plan = shell("exit 1", "").authorizing(AttemptAuthority::AnotherPermitted);
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key,
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let failure = executor
            .execute_staged(&plan, any_effective_runtime(), &gate)
            .unwrap_err();
        let waking = failure.ambiguous_waking().expect("its Waking was admitted");
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
        assert!(
            !crate::SettlementStaging::directory_for(engine.cache.engine_root(), waking).exists()
        );
    }

    /// A result whose Waking this registry never admitted cannot be staged,
    /// so it is refused before anything is claimed or recorded.
    #[test]
    fn a_result_without_its_waking_is_refused_before_any_claim() {
        let engine = engine();
        let plan = shell("exit 1", "").authorizing(AttemptAuthority::AnotherPermitted);
        let attempt = attempted(&engine, &plan);
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let arbiter = crate::GroupArbiter::new();
        let key = occurrence();
        arbiter.dispatched(&key, member_of(&plan));
        let gate = crate::MemberGate::new(
            &arbiter,
            key,
            member_of(&plan),
            RecordId::generate(RecordKind::ExecutionContinuation),
            &engine.store,
            &registry,
        );
        let waking = attempt.waking().waking();
        let staging = crate::SettlementStaging::create(engine.cache.engine_root(), waking).unwrap();
        let mut arbitration = None;
        let refused =
            executor.settle_staged(&gate, &staging, attempt.result(), None, &mut arbitration);
        assert!(refused.is_err());
        assert_eq!(arbitration, None);
        assert_eq!(staged_kinds(&registry, RecordKind::MemberClaim), 0);
        assert_eq!(staged_kinds(&registry, RecordKind::WakingResult), 0);
    }

    /// Whatever an attempt leaves behind is that attempt's own: its retry
    /// gets a private view of its own, so an occupied one stops nothing.
    #[test]
    fn a_retry_never_shares_the_view_of_the_attempt_before_it() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let views = engine.cache.project_root().join("views");
        let plan = shell(&format!("pwd >> '{}'; exit 1", views.display()), "")
            .authorizing(AttemptAuthority::AnotherPermitted);
        let view_of = |attempt: usize| {
            let views = std::fs::read_to_string(&views).unwrap();
            PathBuf::from(views.lines().nth(attempt).unwrap())
        };
        let first = executor
            .execute(&plan, any_effective_runtime())
            .unwrap()
            .expect_attempted();
        std::fs::create_dir_all(view_of(0)).unwrap();
        let next = AttemptCoordinates::after(1, first.waking().waking());
        let second = executor
            .execute(&plan.at(next), any_effective_runtime())
            .expect("what the first attempt left behind is not in the way")
            .expect_attempted();
        assert_eq!(second.waking().coordinates(), next);
        assert_ne!(view_of(0), view_of(1));
    }

    /// The retry authority of `on` over a Summon's first attempt.
    fn retrying(on: &str) -> AttemptAuthority {
        let retry = format!("command = [\"true\"]\nretry = {{ on = {on}, attempts = 3 }}\n");
        AttemptAuthority::under(summon(&retry).retry.as_ref(), AttemptCoordinates::first())
    }

    /// The engine ended the payload for passing its capture ceiling, so what
    /// the process then exited with is no failure of its own to retry.
    #[test]
    fn a_capture_breach_is_final_whatever_the_policy_names() {
        let plan = shell(
            "trap 'exit 75' TERM PIPE; head -c 200000 /dev/zero | tr '\\\\0' x; exit 75",
            "slots.said = { stream = \"stdout\", limit = \"16B\", kind = \"file\" }\n",
        )
        .authorizing(retrying(
            "[{ kind = \"exited\", exit_code = 75 }, { kind = \"timed_out\" }, { kind = \"signalled\", signal = 9 }, { kind = \"signalled\", signal = 15 }]",
        ));
        let attempt = attempted(&engine(), &plan);
        assert_eq!(
            attempt.result().classification().detail().unwrap().code(),
            DetailCode::StdioCaptureLimitExceeded
        );
        assert!(!attempt.left_activation_unresolved());
    }

    /// Fail, then succeed: the first result records alone, and the success
    /// resolves the Activation with the later attempt as its basis.
    #[test]
    fn a_success_after_a_retried_failure_resolves_by_the_later_attempt() {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let sandbox = Unsandboxed::new();
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );
        let tried = engine.cache.project_root().join("tried");
        let body = format!(
            "if [ -e '{0}' ]; then exit 0; fi; : > '{0}'; exit 75",
            tried.display()
        );
        let retry = "retry = { on = { kind = \"exited\", exit_code = 75 }, attempts = 2 }\n";
        let policy = summon(&format!("command = [\"true\"]\n{retry}")).retry;
        let first_try = AttemptCoordinates::first();
        let plan =
            shell(&body, retry).authorizing(AttemptAuthority::under(policy.as_ref(), first_try));
        let attempt = |plan: &ActivationPlan| {
            executor
                .execute(plan, any_effective_runtime())
                .unwrap()
                .expect_attempted()
        };
        let first = attempt(&plan);
        assert!(first.left_activation_unresolved());
        let next = AttemptCoordinates::after(1, first.waking().waking());
        let second = attempt(
            &plan
                .clone()
                .at(next)
                .authorizing(AttemptAuthority::under(policy.as_ref(), next)),
        );
        let resolution = second.fate().and_then(ActivationFate::resolution).unwrap();
        assert_eq!(resolution.activation(), plan.activation());
        assert_eq!(
            resolution.basis(),
            crate::Basis::Waking(second.waking().waking())
        );
    }
}
