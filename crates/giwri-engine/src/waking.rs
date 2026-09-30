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
//!         +-- input conflict -> record input_conflicted terminal fact, stop before Waking
//!         |
//!         +-- coherent ResolvedInputSet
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

use crate::activation::{ActivationPlan, ReuseOutcome, plan_reuse};
use crate::exec_records::{
    ActivationFate, ActivationResolution, CaptureRetention, CleanupOutcome, EnvelopeSummary,
    EvidenceRetention, ExecutionRecordError, HarvestEvidenceError, HarvestedValue,
    ObtainedRuntimeReference, StdioFacts, StreamFact, Waking, WakingAdmissions, WakingResult,
    harvest_evidence, record_terminal, record_waking,
};
use crate::execution_view::{ExecutionView, ResolvedScope};
use crate::hermetic_provider::select_provider;
use crate::input_conflict::TerminalDisposition;
use crate::input_resolution::ResolvedInputSet;
use crate::materialization_cache::MaterializationCache;
use crate::process_environment::EffectiveEnvironment;
use crate::reuse_decision::{ReuseDecision, SubstitutionError, record_substitution};
use crate::reuse_key::{KeyedInput, ReuseKeyBody};
use crate::reuse_lookup::{LookupFailure, Substitution, find_substitution};
use crate::runtime_realization::{RealizationIdentity, RuntimeRealization};
use crate::runtime_resolution::{
    ObtainedRuntime, ResolutionRequest, RuntimeResolutionError, resolve_runtime,
};
use crate::secret_placement::{
    EphemeralCaptureDirectory, EphemeralSecretDirectory, PlacementBoundary, PlacementError,
};
use crate::secret_resolution::{
    DeliveryRefusal, InvocationSecretSource, ResolvedSecrets, SecretAuthority,
    SecretDeliveryProvenance, SecretProvenance, SecretResolutionFailure, SecretSource,
    deliver_secrets, deliver_secrets_into_sandbox, resolve_runtime_secrets,
};
use crate::slot_observation::SlotCandidate;
use crate::slot_observation::{
    SlotObservation, SlotObservationError, observe_slots, observe_stream,
};
use crate::stdio_fragment::{StdioFragment, record_stdio_fragment};
use crate::terminal::{
    AttemptOutcome, DispositionDetail, PreLaunchFailure, SecretUnavailable, TerminalClassification,
    classify,
};
use crate::view_assembly::{AssemblyError, assemble, composed_envelope_scopes};
use giwri_domain::{
    ClockQuality, DigestDomain, ExecutorInstanceId, ObservationDuration, ObservationTimestamp,
    RecordId, RecordKind, WakingId,
};
use giwri_grammar::{Disposition, Name, StreamName};
use giwri_ritual::EffectiveRuntime;
use giwri_sandbox::{
    CaptureEndpoint, CaptureMode, CaptureRouting, CapturedBytes, DeliveredSecret, DrainedStreams,
    InputRouting, NetworkAuthority, OutputRouting, RuntimeProjection, Sandbox, SandboxHandle,
    SandboxKind, SandboxSpec, ScopeGrant, SecretDelivery as SandboxSecretDelivery, StreamCapture,
    Writability,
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
    let mut named: std::collections::BTreeMap<String, &ResolvedScope> =
        std::collections::BTreeMap::new();
    let mut variables = Vec::new();
    for scope in view.scopes() {
        let variable =
            crate::process_environment::scope_path_variable(&scope.view_path().to_authored());
        if let Some(earlier) = named.insert(variable, scope) {
            return Err(giwri_sandbox::SandboxError::Refused(format!(
                "scopes '{}' and '{}' would share one companion variable '{}'; rename one so \
                 each scope keeps its own anchor",
                earlier.view_path(),
                scope.view_path(),
                crate::process_environment::scope_path_variable(&scope.view_path().to_authored()),
            )));
        }
        let effective = if sandboxed {
            scope.view_path().to_authored()
        } else {
            scope.host_path().display().to_string()
        };
        variables.push((scope.view_path().to_authored(), effective));
    }
    Ok(variables)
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
    SandboxSpec::new(sandbox_root, plan.command().to_vec(), ceilings.wall_clock())
        .bounded_by(ceilings.backend_ceilings())
        .scratch_bounded_by(ceilings.scratch())
        .projecting(projections)
        .granting(view.scopes().iter().map(scope_grant).collect())
        .reaching(NetworkAuthority::of_capabilities(plan.capabilities()))
        .told(environment.as_process_environment())
        .delivering(secrets)
        .routing(streams.stdout.clone(), streams.stderr.clone())
        .reading(streams.stdin.clone())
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
    fn routed(&self) -> StreamRouting {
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
    workspace: PathBuf,
    /// Named `instance` rather than `executor` because the struct already says
    /// what it is; the recorded member is still `executor`.
    instance: ExecutorInstanceId,
    retention: EvidenceRetention,
    clock: ClockQuality,
    secrets: Option<&'engine dyn SecretSource>,
    ephemeral_root: Option<PathBuf>,
    capture_root: Option<PathBuf>,
    /// What this executor admitted, so that recording a terminal fact does not
    /// re-read the project's whole `Waking` history to find an authorization it
    /// wrote itself. See [`WakingAdmissions`].
    admissions: WakingAdmissions,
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
            admissions: WakingAdmissions::new(),
        }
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
        let request = ResolutionRequest::new(runtime, plan.continuation(), self.instance);
        let provider = select_provider(
            runtime.definition(),
            &crate::runtime_cache_reclamation::provider_cache_beneath(self.cache.engine_root()),
        );
        let obtained =
            resolve_runtime(self.content, self.registry, &provider, &request, self.clock)
                .map_err(|error| ExecutionFailure::RuntimeUnavailable(Box::new(error)))?;
        self.realized(plan, runtime, &obtained)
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
    fn realized<Z: RuntimeRealization>(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
        obtained: &ObtainedRuntime<Z>,
    ) -> Result<ActivationOutcome, ExecutionFailure> {
        // The envelope of the *declared* contract, composed without building
        // anything: the key must be computable before a view exists, and the
        // composition it reads is the same one assembly performs.
        let envelope = Self::declared_envelope(plan, self.sandbox.kind())?;
        let key = self
            .contract(plan, &envelope, obtained.realization().identity())?
            .map(|contract| contract.key());

        let mut substitution = None;
        let answer = plan_reuse(plan.reuse(), plan.coordinates(), key, |key| {
            let (answer, found) = find_substitution(self.content, self.registry, key)?;
            substitution = found;
            Ok::<_, LookupFailure>(answer)
        })
        .map_err(unreadable_histories)?;

        let decision = answer.map(|answer| {
            ReuseDecision::new(
                plan.mint_record(RecordKind::ReuseDecision),
                plan.activation(),
                key,
                answer,
            )
            .in_continuation(plan.continuation())
        });
        if let Some(found) = substitution {
            let decision = decision.expect("a substitution is only found through a decision");
            return self.substitute(plan, &decision, &found);
        }
        let reuse = ReuseOutcome::Miss;

        let attempt_root = self.workspace.join(plan.activation().to_string());
        let view_root = attempt_root.join("view");
        let view = assemble(plan.view(), self.content, self.cache, &view_root)
            .map_err(|error| ExecutionFailure::Staging(Box::new(error)))?;

        // R4: composed from the realization's own contribution and the pinned
        // Runtime's authored `env`, with the authored entry winning a name
        // collision. Nothing ambient participates.
        let environment = EffectiveEnvironment::compose(
            &provider_default(obtained.realization()),
            plan.environment(),
        );

        let sandbox_root = self.sandbox_root(&attempt_root, &view);
        let projections = runtime_projections(obtained.realization());

        let waking_id = plan.mint_waking();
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
        let admitted = match record_waking(
            self.content,
            self.registry,
            &self.admissions,
            &waking,
            decision.as_ref(),
        ) {
            Ok(admitted) => admitted,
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
        );
        let elapsed = ObservationDuration::since(started);
        let observed_at = ObservationTimestamp::observe(self.clock);

        self.finish(
            plan,
            &waking,
            &view,
            &attempt_root,
            outcome,
            elapsed,
            observed_at,
        )
        .map(|attempt| ActivationOutcome::Attempted(Box::new(attempt)))
        .map_err(|cause| ExecutionFailure::Unobserved {
            waking: waking_id,
            cause: Box::new(cause),
        })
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
        Ok(EnvelopeSummary::new(
            scopes,
            NetworkAuthority::of_capabilities(plan.capabilities()),
            plan.effective_ceilings(sandbox),
        ))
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
        Ok(Some(ReuseKeyBody::new(
            plan.command().to_vec(),
            plan.environment().clone(),
            inputs
                .inputs()
                .iter()
                .map(|input| {
                    KeyedInput::new(
                        input.target().as_node(),
                        input.access(),
                        input.value().content(),
                    )
                })
                .collect(),
            plan.stdin_value(),
            plan.slots().clone(),
            plan.secrets().to_vec(),
            envelope.clone(),
            identity.as_str(),
        )))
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
        record_substitution(self.content, self.registry, decision, &resolution)
            .map_err(unrecorded_substitution)?;
        Ok(ActivationOutcome::Substituted {
            decision: decision.clone(),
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
                environment,
                sandbox_root,
                projections,
                resolved,
                streams,
            ),
            SandboxKind::Unsandboxed => self.launch_unsandboxed(
                plan,
                view,
                environment,
                sandbox_root,
                projections,
                resolved,
                streams,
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
    // clone-accepted: the NeverLaunched return on a scope-path refusal and the telling_scope_paths environment composition also appear in launch_unsandboxed; the two launches differ in secret delivery and in cleanup on every failure exit, so a shared pre-launch step would have to thread the placement/cleanup difference through it
    fn launch_sandboxed(
        &self,
        plan: &ActivationPlan,
        view: &ExecutionView,
        environment: EffectiveEnvironment,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        resolved: ResolvedSecrets,
        streams: CaptureTransport,
    ) -> AttemptedOutcome {
        let delivered = match deliver_secrets_into_sandbox(resolved) {
            Ok(delivered) => delivered,
            Err(refusal) => return AttemptedOutcome::undelivered(&refusal),
        };
        let scope_paths = match scope_path_variables(view, true) {
            Ok(scope_paths) => scope_paths,
            Err(refusal) => {
                let (_, directory) = streams.draining();
                return AttemptedOutcome {
                    outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(refusal)),
                    secrets: delivered.provenance().clone(),
                    streams: DrainedStreams::default(),
                    capture_directory: Some(directory),
                };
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
                    .paths()
                    .iter()
                    .map(|(reference, path)| (reference.as_str(), path.as_node().to_owned())),
            );
        let (outcome, drained, capture_directory) = self.run(
            view,
            plan,
            sandbox_root,
            projections,
            &environment,
            delivered.delivery().clone(),
            streams,
        );
        AttemptedOutcome {
            outcome,
            secrets: delivered.provenance().clone(),
            streams: drained,
            capture_directory,
        }
    }

    /// The bootstrap realization: §8.0's owner-only host directory, whose
    /// removal is a recorded fact rather than an assumption.
    #[expect(
        clippy::too_many_arguments,
        reason = "the launch sequence is exactly these facts in exactly this order; \
                  a struct holding them would name the same obligation twice"
    )]
    // clone-accepted: the scope-path refusal exit and environment composition mirror launch_sandboxed, with the ephemeral-directory cleanup this path alone owes on each exit; kept in line so every early return shows its cleanup
    fn launch_unsandboxed(
        &self,
        plan: &ActivationPlan,
        view: &ExecutionView,
        environment: EffectiveEnvironment,
        sandbox_root: PathBuf,
        projections: Vec<RuntimeProjection>,
        resolved: ResolvedSecrets,
        streams: CaptureTransport,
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
                return AttemptedOutcome {
                    outcome: AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(refusal)),
                    secrets: delivered.provenance().clone().with_cleanup(cleanup),
                    streams: DrainedStreams::default(),
                    capture_directory: Some(directory),
                };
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
        let (outcome, drained, capture_directory) = self.run(
            view,
            plan,
            sandbox_root,
            projections,
            &environment,
            secrets,
            streams,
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
        }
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
    ) -> (
        AttemptOutcome,
        DrainedStreams,
        Option<EphemeralCaptureDirectory>,
    ) {
        let specification = sandbox_spec(
            view,
            plan,
            self.sandbox.kind(),
            sandbox_root,
            projections,
            environment,
            secrets,
            &streams.routed(),
        );
        // The readers are attached between the launch and the wait, because
        // they have to be running while the payload does: a ceiling enforced
        // by a reader that started afterwards would be a ceiling measured
        // after the fact.
        let (routing, directory) = streams.draining();
        // One arm for every way an attempt can fail to become a terminal
        // outcome: a specification the sandbox refuses — a root it cannot
        // prepare among them — an image that cannot be started, and a sandbox
        // that ends
        // without a report are all "no process ran under this Waking", and
        // separating them here would only invite them to be handled
        // differently for no reason the record can express.
        let ended = self
            .sandbox
            .launch(&specification)
            .map(|handle| handle.draining(routing))
            .and_then(SandboxHandle::wait_draining);
        // The directory is handed back rather than discarded here. A large
        // semantic capture *spilled* into it, and the terminal boundary has
        // not read that spill yet: removing it now would delete the value the
        // record is about to name. Removal is still a recorded fact, taken as
        // soon as the observation that needs it is done.
        let (outcome, streams) = match ended {
            Ok((outcome, streams)) => (AttemptOutcome::Ended(outcome), streams),
            Err(error) => (
                AttemptOutcome::NeverLaunched(PreLaunchFailure::Sandbox(error)),
                DrainedStreams::default(),
            ),
        };
        (outcome, streams, Some(directory))
    }

    /// Observes, classifies, harvests, cleans up, and records — in that order,
    /// because every step but the first depends on the one before it.
    #[expect(
        clippy::too_many_arguments,
        reason = "these are the terminal facts of one attempt, measured at the \
                  boundaries where they are true; passing them as a struct would \
                  only give the same list another name"
    )]
    fn finish(
        &self,
        plan: &ActivationPlan,
        waking: &Waking,
        view: &ExecutionView,
        attempt_root: &Path,
        attempted: AttemptedOutcome,
        elapsed: ObservationDuration,
        observed_at: ObservationTimestamp,
    ) -> Result<Attempt, ObservationFailure> {
        let AttemptedOutcome {
            outcome,
            secrets,
            mut streams,
            capture_directory,
        } = attempted;

        // The streams first, and before anything that can fail. Everything
        // below can lose the ability to observe this attempt — a view that
        // cannot be walked, a value that cannot be preserved, a terminal group
        // the store refuses — and when it does, what the readers already had is
        // the only thing left to say. It is held here so those paths have it.
        let drained = self.observe_streams(plan, &mut streams)?;
        // Now that every capture has been read out of it — a spill included —
        // the transport's private directory goes. Removal is part of the
        // recorded terminal fact rather than a step a caller is trusted to
        // have taken.
        let capture_cleanup =
            capture_directory.map_or(CleanupOutcome::Removed, EphemeralCaptureDirectory::discard);

        match self.terminalize(
            plan,
            waking,
            view,
            attempt_root,
            Attempted {
                outcome,
                secrets,
                capture_cleanup,
            },
            &drained,
            elapsed,
            observed_at,
        ) {
            Ok(attempt) => Ok(attempt),
            Err(cause) => {
                diagnose(self.content, self.registry, waking, &drained);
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
    fn terminalize(
        &self,
        plan: &ActivationPlan,
        waking: &Waking,
        view: &ExecutionView,
        attempt_root: &Path,
        attempted: Attempted,
        drained: &[(StreamName, ObservedStream)],
        elapsed: ObservationDuration,
        observed_at: ObservationTimestamp,
    ) -> Result<Attempt, ObservationFailure> {
        let Attempted {
            outcome,
            secrets,
            capture_cleanup,
        } = attempted;
        let path_slots = observe_slots(self.content, view, plan.slots())?;
        let candidates = merged_candidates(plan, &path_slots, drained);

        // A breach outranks whatever the wait saw. The group was ended for it,
        // so the recorded exit is the engine's own doing, and reporting the
        // payload's status would attribute GIWRI's decision to the command.
        let classification = if drained.iter().any(|(_, observed)| observed.breached()) {
            TerminalClassification::detailed(DispositionDetail::stdio_capture_limit_exceeded())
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
            self.content,
            drained,
            retains && classification.disposition() != Disposition::Resolved,
        )?;

        let harvested = if retains {
            harvest_evidence(self.content, view)?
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
        );

        let fate = Self::fate(plan, waking, &classification, &result);
        record_terminal(
            self.content,
            self.registry,
            &self.admissions,
            &result,
            fate.as_ref(),
        )?;
        Ok(Attempt {
            waking: waking.clone(),
            result,
            fate,
        })
    }

    /// Takes what each reader observed, preserving a semantic capture at once
    /// because it is a candidate *value* and classification is about to ask
    /// whether the contract was satisfied.
    ///
    /// A stream whose reader could not be joined, or whose capture the engine
    /// could not keep, is an observation failure rather than a contract one:
    /// the payload did what it did, and this side failed to watch it.
    fn observe_streams(
        &self,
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
                    observe_stream(self.content, name, slot.kind, &bytes)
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
        if !classification.settles_activation(plan.authority()) {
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

/// What one authorized attempt came to, minus the streams the terminal path is
/// handed separately.
struct Attempted {
    outcome: AttemptOutcome,
    secrets: SecretDeliveryProvenance,
    capture_cleanup: CleanupOutcome,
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
    /// Boxed: an [`Attempt`] carries a whole `Waking` and a whole
    /// `WakingResult`, and a substitution carries two much smaller records, so
    /// an unboxed pair would make every caller of the common answer pay for
    /// the rarer one.
    Attempted(Box<Attempt>),
    /// An eligible prior resolution was substituted. No process ran, no Waking
    /// exists, and no fault decision was evaluated.
    Substituted {
        /// The decision that reached the substitution.
        decision: ReuseDecision,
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
    pub const fn decision(&self) -> Option<&ReuseDecision> {
        match self {
            Self::Substituted { decision, .. } => Some(decision),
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

    /// The engine's own account of a *known* non-launch, when that is what
    /// happened.
    ///
    /// The durable record keeps the registered detail code; this prose is
    /// live-only, and a caller wanting to show an operator why nothing ran has
    /// this one chance at it. A substitution has none: nothing was launched
    /// and nothing failed to launch either.
    #[must_use]
    pub fn undelivered_launch(&self) -> Option<String> {
        match self {
            Self::Attempted(attempt) => match attempt.result().outcome() {
                AttemptOutcome::NeverLaunched(failure) => Some(failure.to_string()),
                AttemptOutcome::Ended(_) => None,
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

#[cfg(test)]
#[path = "waking/tests.rs"]
mod tests;
