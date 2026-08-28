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
//!              reuse miss / physical execution required
//!                     |
//!              prepare and materialize private execution view
//!                     |
//!              record Waking
//!                     |
//!                     v
//!              user process may be spawned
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
//! # Why the executor, not the sandbox, owns the specification
//!
//! `giwri-sandbox` knows about namespaces and knows nothing about Wakings,
//! views, or records. Turning an assembled [`ExecutionView`] into a
//! [`SandboxSpec`] is therefore this module's work: it is where the binding
//! algebra's answer about writability, the Summon's declared capabilities, and
//! the effective ceiling all already are.

use crate::activation::{ActivationPlan, plan_reuse};
use crate::bootstrap_runtime::BootstrapProvider;
use crate::exec_records::{
    ActivationFate, ActivationResolution, CleanupOutcome, EnvelopeSummary, EvidenceRetention,
    ExecutionRecordError, HarvestEvidenceError, HarvestedValue, Waking, WakingResult,
    harvest_evidence, record_terminal, record_waking,
};
use crate::execution_view::{ExecutionView, ResolvedScope};
use crate::input_conflict::TerminalDisposition;
use crate::materialization_cache::MaterializationCache;
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_resolution::{ResolutionRequest, RuntimeResolutionError, resolve_runtime};
use crate::slot_observation::{SlotObservation, SlotObservationError, observe_slots};
use crate::terminal::{AttemptOutcome, TerminalClassification, classify};
use crate::view_assembly::{AssemblyError, assemble};
use giwri_core::{
    ClockQuality, ExecutorInstanceId, ObservationDuration, ObservationTimestamp, RecordKind,
    WakingId,
};
use giwri_definition::{Disposition, EffectiveRuntime};
use giwri_sandbox::{
    NetworkAuthority, Sandbox, SandboxHandle, SandboxKind, SandboxSpec, ScopeGrant,
    TerminalOutcome, Writability,
};
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry};
use std::fmt;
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

/// The sandbox specification one attempt runs under.
///
/// `sandbox_root` is the directory the private tmpfs is mounted over for a real
/// sandbox. It is deliberately not the view's own root there — the tmpfs would
/// hide the very content the binds are sourced from — but under
/// [`SandboxKind::Unsandboxed`] no tmpfs is mounted, no scope is bound, and the
/// payload simply starts in the directory it is given, so [`execute`] hands it
/// the view root and the payload sees the view it was assembled.
///
/// The payload's process environment is exactly [`plan`]'s effective
/// environment (R4): the selected Runtime's authored `env`, composed with the
/// (currently empty, pending R2/R3) provider-default contribution through
/// [`EffectiveEnvironment::compose`]. Nothing here reads this engine process's
/// own environment — a payload inherits nothing ambient, and an engine
/// operational variable cannot leak into it merely because the engine
/// received it.
#[must_use]
pub fn sandbox_spec(
    view: &ExecutionView,
    plan: &ActivationPlan,
    sandbox_root: PathBuf,
) -> SandboxSpec {
    // R2/R3 have not landed a provider yet, so the provider-default
    // contribution is the empty map this seam is defined to accept; a
    // provider fills it later without this call site changing shape.
    let provider_default = std::collections::BTreeMap::new();
    let environment = EffectiveEnvironment::compose(&provider_default, plan.environment())
        .as_process_environment();

    SandboxSpec::new(
        sandbox_root,
        plan.command().to_vec(),
        plan.effective_ceiling(),
    )
    .granting(view.scopes().iter().map(scope_grant).collect())
    .reaching(NetworkAuthority::of_capabilities(plan.capabilities()))
    .told(environment)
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
        }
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
    /// to (R0/R1). When this executor's sandbox is
    /// [`SandboxKind::Unsandboxed`], every attempt obtains a fresh weak
    /// bootstrap Runtime realization (R3) before its Waking is authorized —
    /// see [`crate::bootstrap_runtime`] — and the operation is recorded
    /// durably whether or not the attempt beyond it ever runs. A sandboxed
    /// executor does not yet consult `runtime` at all: sandboxed provider
    /// realization is a later milestone, and this parameter exists now so a
    /// caller need not be revised twice.
    ///
    /// # Errors
    ///
    /// Returns [`ExecutionFailure::RuntimeUnavailable`] when the bootstrap
    /// Runtime could not be durably resolved, [`ExecutionFailure::Staging`]
    /// or [`ExecutionFailure::Authorization`] when the attempt was never
    /// authorized and no Waking exists, and [`ExecutionFailure::Unobserved`]
    /// when a Waking was authorized and the engine could not observe what
    /// became of it — a state left ambiguous on purpose rather than resolved
    /// by invention.
    pub fn execute(
        &self,
        plan: &ActivationPlan,
        runtime: EffectiveRuntime<'_>,
    ) -> Result<Attempt, ExecutionFailure> {
        // Reuse planning, before anything is staged: a cache decision must
        // never be reached after a view has been built for it to invalidate.
        let reuse = plan_reuse(plan.reuse());

        let attempt_root = self.workspace.join(plan.activation().to_string());
        let view_root = attempt_root.join("view");
        let view = assemble(plan.view(), self.content, self.cache, &view_root)
            .map_err(|error| ExecutionFailure::Staging(Box::new(error)))?;

        // R3: an unsandboxed Waking's launch flows through the bootstrap
        // Runtime realization boundary — a durable, authorized, honestly
        // weak RuntimeResolution/RuntimeResolutionResult, obtained fresh for
        // every attempt (§6) and admitted before this Waking is — rather
        // than starting a process against ambient host state with no
        // retained authority for having done so. R6 links the Waking body
        // to this result and refuses authorization without one; this seam
        // only obtains and records it.
        if self.sandbox.kind() == SandboxKind::Unsandboxed {
            let request = ResolutionRequest::new(runtime, plan.continuation(), self.instance);
            if let Err(error) = resolve_runtime(
                self.content,
                self.registry,
                &BootstrapProvider::new(),
                &request,
                self.clock,
            ) {
                drop(view.discard());
                drop(std::fs::remove_dir_all(&attempt_root));
                return Err(ExecutionFailure::RuntimeUnavailable(Box::new(error)));
            }
        }

        let sandbox_root = self.sandbox_root(&attempt_root, &view);
        let envelope = EnvelopeSummary::of_view(
            &view,
            NetworkAuthority::of_capabilities(plan.capabilities()),
            plan.effective_ceiling(),
        );

        let waking_id = plan.mint_waking();
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            waking_id,
            plan,
            reuse,
            envelope,
            self.sandbox.kind(),
            self.instance,
            ObservationTimestamp::observe(self.clock),
        );

        // The launch-authorization boundary. Everything above this line is
        // engine staging; nothing below it may happen if this does not return.
        if let Err(cause) = record_waking(self.content, self.registry, &waking) {
            drop(view.discard());
            drop(std::fs::remove_dir_all(&attempt_root));
            return Err(ExecutionFailure::Authorization(Box::new(cause)));
        }

        let started = Instant::now();
        let outcome = self.run(&view, plan, sandbox_root);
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
        .map_err(|cause| ExecutionFailure::Unobserved {
            waking: waking_id,
            cause: Box::new(cause),
        })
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
    fn run(
        &self,
        view: &ExecutionView,
        plan: &ActivationPlan,
        sandbox_root: PathBuf,
    ) -> AttemptOutcome {
        // One arm for every way an attempt can fail to become a terminal
        // outcome: a specification the sandbox refuses — a root it cannot
        // prepare among them — an image that cannot be started, and a sandbox
        // that ends
        // without a report are all "no process ran under this Waking", and
        // separating them here would only invite them to be handled
        // differently for no reason the record can express.
        match self
            .started(view, plan, sandbox_root)
            .and_then(Self::waited)
        {
            Ok(outcome) => AttemptOutcome::Ended(outcome),
            Err(error) => AttemptOutcome::NeverRan(error),
        }
    }

    /// Starts the payload under the specification this attempt authorizes.
    ///
    /// Making the sandbox root exist is not done here. It belongs to
    /// [`SandboxSpec::prepare_root`], called from the implementation that
    /// realizes a specification, so that the executor and the availability
    /// probe — the two producers of a specification — cannot disagree about
    /// whose directory it was.
    fn started(
        &self,
        view: &ExecutionView,
        plan: &ActivationPlan,
        sandbox_root: PathBuf,
    ) -> Result<SandboxHandle, giwri_sandbox::SandboxError> {
        self.sandbox.launch(&sandbox_spec(view, plan, sandbox_root))
    }

    /// Waits for a started sandbox to end.
    fn waited(handle: SandboxHandle) -> Result<TerminalOutcome, giwri_sandbox::SandboxError> {
        handle.wait()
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
        outcome: AttemptOutcome,
        elapsed: ObservationDuration,
        observed_at: ObservationTimestamp,
    ) -> Result<Attempt, ObservationFailure> {
        let candidates = observe_slots(self.content, view, plan.slots())?;
        let classification = classify(&outcome, &candidates);

        let harvested = if self.retention.retains(classification.disposition()) {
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
            self.retention,
            harvested,
            cleanup,
            observed_at,
            elapsed,
        );

        let fate = Self::fate(plan, waking, &classification, &result);
        record_terminal(self.content, self.registry, &result, fate.as_ref())?;
        Ok(Attempt {
            waking: waking.clone(),
            result,
            fate,
        })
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
            Disposition::Resolved => ActivationFate::Resolved(ActivationResolution::of_candidates(
                plan.mint_record(RecordKind::ActivationResolution),
                plan.activation(),
                waking.waking(),
                result.candidates(),
            )),
            disposition => ActivationFate::Terminal(TerminalDisposition::new(
                plan.mint_record(RecordKind::TerminalDisposition),
                plan.activation(),
                disposition,
            )),
        })
    }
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

/// The engine could not observe what became of an authorized attempt.
#[derive(Debug)]
enum ObservationFailure {
    Slots(SlotObservationError),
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
            Self::Harvest(error) => error.fmt(f),
            Self::Record(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ObservationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Slots(error) => Some(error),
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
    /// The bootstrap Runtime this unsandboxed attempt would run under could
    /// not be durably resolved (R3). No Waking exists: this is checked
    /// before authorization, exactly as a staging failure is.
    RuntimeUnavailable(Box<RuntimeResolutionError>),
    /// The Waking could not be made authoritative. No process was started,
    /// because nothing authorized one.
    Authorization(Box<ExecutionRecordError>),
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
            Self::Staging(_) | Self::RuntimeUnavailable(_) | Self::Authorization(_) => None,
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
                "the bootstrap Runtime could not be durably resolved, so no Waking was \
                 authorized: {error}"
            ),
            Self::Authorization(error) => write!(
                f,
                "the Waking could not be made authoritative, so no process was started: {error}"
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
            Self::Authorization(error) => Some(error),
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
mod tests {
    use super::*;
    use crate::activation::{AttemptCoordinates, DEFAULT_CEILING};
    use crate::materialization_cache::CopyMechanism;
    use crate::runtime_fixture::any_effective_runtime;
    use crate::scheduler::{ActivationDecider, traverse};
    use crate::terminal::{AttemptAuthority, DetailCode, DispositionDetail};
    use crate::view_assembly::{BoundScope, ViewSpec};
    use giwri_core::{
        ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, RecordId, RecordKind,
    };
    use giwri_definition::{
        BindingKind, Name, RitualDocument, RuntimeDefinition, Summon, ValidatedRitual, ViewPath,
    };
    use giwri_sandbox::{SandboxError, SandboxHandle, SandboxSpec, Unsandboxed};
    use giwri_store::{
        Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore,
        MemoryRecordRegistry, RegistryFailPoint,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::{Arc, Mutex};

    type Store = ContentStore<MemoryObjectStore>;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical name")
    }

    fn view_path(value: &str) -> ViewPath {
        ViewPath::new(value).expect("an absolute view path")
    }

    /// One engine, complete enough to run attempts against real processes.
    struct Engine {
        _scratch: tempfile::TempDir,
        root: PathBuf,
        store: Store,
        cache: MaterializationCache,
    }

    fn engine() -> Engine {
        let scratch = tempfile::tempdir().expect("a scratch directory");
        let root = scratch.path().to_path_buf();
        let cache = MaterializationCache::with_mechanism(&root, CopyMechanism::Copying);
        Engine {
            _scratch: scratch,
            root,
            store: ContentStore::new(MemoryObjectStore::new()),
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

    /// Writes every registry boundary it crosses into the timeline, and may
    /// stop the first transaction it sees.
    #[derive(Debug)]
    struct Watching {
        timeline: Timeline,
        stop_at: Option<RegistryFailPoint>,
        armed: Mutex<bool>,
    }

    impl Watching {
        fn recording(timeline: &Timeline) -> Arc<Self> {
            Arc::new(Self {
                timeline: Arc::clone(timeline),
                stop_at: None,
                armed: Mutex::new(false),
            })
        }

        fn stopping(timeline: &Timeline, point: RegistryFailPoint) -> Arc<Self> {
            Arc::new(Self {
                timeline: Arc::clone(timeline),
                stop_at: Some(point),
                armed: Mutex::new(true),
            })
        }
    }

    impl DurabilityObserver for Watching {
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
    }

    impl Watched {
        fn running(timeline: &Timeline) -> Self {
            Self {
                timeline: Arc::clone(timeline),
                behaviour: Behaviour::Run,
                kind: SandboxKind::Unsandboxed,
                inner: Unsandboxed::new(),
            }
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
            match self.behaviour {
                Behaviour::Run => self.inner.launch(spec),
                Behaviour::Refuse => Err(SandboxError::Refused(
                    "this sandbox exists to record that it was reached".to_owned(),
                )),
            }
        }
    }

    fn fixture(body: &str) -> ValidatedRitual {
        let document = format!(
            "giwri_schema = \"0.2.2\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\n{body}"
        );
        let ritual = RitualDocument::parse(&document)
            .expect("the document parses")
            .ritual;
        ValidatedRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> Summon {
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

    /// A plan running `script` under `/bin/sh`, writing into a `create` scope
    /// at `/dist` with a `scratch` subspace inside it.
    fn plan_of(body: &str) -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(body),
            &runtime_of(body),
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
                .contains("the bootstrap Runtime could not be durably resolved")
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
        reached
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed");
        assert!(
            entries(&timeline)
                .iter()
                .any(|entry| entry.starts_with("launch:")),
            "the same sandbox is reached the moment authorization finalizes"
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
        assert!(
            registry
                .enumerate(Some(RecordKind::Waking))
                .unwrap()
                .is_empty()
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

        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the attempt completed");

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

        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the attempt completed");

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
        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the second attempt completed");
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
    fn a_sandboxed_attempt_never_performs_bootstrap_runtime_resolution() {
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
            .expect("a refused launch is still a known, recorded outcome");
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        assert!(
            registry
                .enumerate(Some(RecordKind::RuntimeResolution))
                .unwrap()
                .is_empty(),
            "a sandboxed request never routes through the bootstrap provider"
        );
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
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(BindingKind::Read, view_path("/input"))]),
        );

        let failure = executor
            .execute(&plan, any_effective_runtime())
            .expect_err("the view is unassemblable");
        assert!(matches!(failure, ExecutionFailure::Staging(_)));
        assert!(!failure.may_have_executed());
        assert!(
            registry.is_empty(),
            "a staging failure is not a half-created Waking"
        );
        assert!(entries(&timeline).is_empty());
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
                .expect("the attempt completed");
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
            .expect("the attempt completed");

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
            .expect("the attempt completed");
        assert_eq!(whole.disposition(), Disposition::Resolved);
        let resolution = whole
            .fate()
            .and_then(ActivationFate::resolution)
            .expect("a resolved attempt resolves its Activation");
        assert_eq!(resolution.slots().len(), 2);
        assert_eq!(resolution.basis(), whole.waking().waking());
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
            "giwri_schema = \"0.2.2\"\n\n[ritual]\n",
            "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
            "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"/bin/sh\", \"-c\", ",
            "\"printf '%s|%s' $GREETING $CARGO_PKG_NAME > dist/report.txt\"]\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        );
        let ritual = RitualDocument::parse(document)
            .expect("the document parses")
            .ritual;
        let graph = ValidatedRitual::validate(ritual).expect("the fixture is a valid graph");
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
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/dist")),
                BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
            ]),
        );

        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed");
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
            .expect("the attempt completed");

        assert_eq!(first.disposition(), Disposition::ExecutionFailed);
        assert!(first.left_activation_unresolved());
        assert_eq!(first.fate(), None);
        assert!(registry.lookup(first.result().id()).unwrap().is_some());
        assert!(
            registry
                .enumerate(Some(RecordKind::ActivationResolution))
                .unwrap()
                .is_empty()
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
            .expect("the retry completed");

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
            .expect("the attempt completed");

        assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
        assert!(
            !engine
                .workspace()
                .join(plan.activation().to_string())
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
        assert!(!retained_evidence(&attempt).is_empty());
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
            .expect("the attempt completed");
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
            .expect("the attempt completed");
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
        assert!(
            registry
                .enumerate(Some(RecordKind::TerminalDisposition))
                .unwrap()
                .is_empty()
        );
        assert!(
            entries(&timeline)
                .iter()
                .any(|entry| entry.starts_with("launch:"))
        );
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
        assert!(
            entries(&timeline)
                .iter()
                .any(|entry| entry.starts_with("launch:")),
            "the payload really was launched"
        );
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
            .expect("the attempt completed");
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
            giwri_definition::AmbiguousRetry::Unsafe,
            "a network capability makes replay of an unreported attempt unsafe by default"
        );
        assert_eq!(
            waking.envelope().ceiling(),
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

        let spec = sandbox_spec(&view, &plan, engine.root.join("sandbox"));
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

    /// The specification is told exactly the selected Runtime's authored
    /// `env`, composed through [`EffectiveEnvironment::compose`] with the
    /// (currently empty) provider-default contribution.
    #[test]
    fn the_specification_is_told_the_selected_runtimes_authored_environment() {
        let engine = engine();
        let document = concat!(
            "giwri_schema = \"0.2.2\"\n\n[ritual]\n",
            "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
            "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"/bin/true\"]\n",
        );
        let ritual = RitualDocument::parse(document)
            .expect("the document parses")
            .ritual;
        let graph = ValidatedRitual::validate(ritual).expect("the fixture is a valid graph");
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

        let spec = sandbox_spec(&view, &plan, engine.root.join("sandbox"));
        assert_eq!(
            spec.environment(),
            &BTreeMap::from([("GREETING".to_owned(), "hi".to_owned())])
        );
        drop(view.discard());
    }

    /// A decider that runs each Summon's Activation through the executor, so
    /// the traversal and the lifecycle are exercised as one.
    struct Running<'engine, P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> {
        executor: &'engine Executor<'engine, P, R, S>,
        graph: &'engine ValidatedRitual,
        continuation: ExecutionContinuationId,
        attempts: Vec<Attempt>,
        skipped: Vec<Name>,
    }

    impl<P: PhysicalObjectStore, R: RecordRegistry, S: Sandbox> ActivationDecider
        for Running<'_, P, R, S>
    {
        type Error = String;

        fn decide(
            &mut self,
            summon: &Name,
            activation: ActivationId,
        ) -> Result<Disposition, Self::Error> {
            let declared = self
                .graph
                .ritual()
                .summons
                .get(summon)
                .expect("the traversal only ever decides Summons the graph declares");
            let scopes: Vec<BoundScope> = declared
                .bindings
                .iter()
                .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone()))
                .collect();
            let plan = ActivationPlan::of_summon(
                activation,
                self.continuation,
                summon.clone(),
                declared,
                self.graph
                    .runtime(summon)
                    .expect("every declared Summon resolves to one Runtime"),
                RecordId::generate(RecordKind::ResolvedInputSet),
                ViewSpec::new(scopes),
            );
            let runtime = giwri_definition::effective_runtime(self.graph, summon)
                .expect("every declared Summon resolves to one Runtime");
            let attempt = self
                .executor
                .execute(&plan, runtime)
                .map_err(|failure| failure.to_string())?;
            let disposition = attempt.disposition();
            self.attempts.push(attempt);
            Ok(disposition)
        }

        fn skip(&mut self, summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
            self.skipped.push(summon.clone());
            Ok(())
        }
    }

    /// End to end: a two-Summon graph runs real shell commands through the
    /// scheduler and leaves verifiable records. No network, no fixture beyond
    /// `/bin/sh`, and nothing that needs a terminal.
    #[test]
    fn a_two_summon_graph_executes_through_the_scheduler_into_verifiable_records() {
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

        let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.2.2\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"pipeline\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\n",
                "command = [\"/bin/sh\", \"-c\", \"printf hello > dist/report.txt\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
                "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n\n",
                "[ritual.summon.check]\n",
                "command = [\"/bin/sh\", \"-c\", \"printf '[1]' > out/items.json\"]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.items = { path = \"/out/items.json\", kind = \"collection\" }\n",
                "input = [{ from = \"build.report\", target = \"/in\", access = \"read\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

        let mut runner = Running {
            executor: &executor,
            graph: &graph,
            continuation: ExecutionContinuationId::generate(),
            attempts: Vec::new(),
            skipped: Vec::new(),
        };
        let traversal = traverse(&graph, &BTreeSet::new(), &mut runner).expect("the graph runs");

        assert_eq!(
            traversal
                .visits()
                .iter()
                .map(|visit| (visit.summon().as_str(), visit.disposition()))
                .collect::<Vec<_>>(),
            [
                ("build", Disposition::Resolved),
                ("check", Disposition::Resolved)
            ]
        );
        assert!(runner.skipped.is_empty());
        assert_eq!(runner.attempts.len(), 2);

        // Every record the two attempts produced is authoritative, and every
        // value they named is in the store the records point at.
        for attempt in &runner.attempts {
            assert!(registry.lookup(attempt.waking().id()).unwrap().is_some());
            assert!(registry.lookup(attempt.result().id()).unwrap().is_some());
            let fate = attempt
                .fate()
                .expect("a resolved attempt settles its Activation");
            assert!(registry.lookup(fate.id()).unwrap().is_some());
            for value in attempt.result().referenced_values() {
                assert!(engine.store.contains(&value).unwrap());
            }
            assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
        }

        // The values the processes actually wrote are the values the records
        // name.
        let report = ContentDigest::compute(DigestDomain::FileContent, b"hello");
        let items = ContentDigest::compute(DigestDomain::CollectionValue, b"[1]");
        let resolved: BTreeMap<&str, ContentDigest> = runner
            .attempts
            .iter()
            .filter_map(|attempt| attempt.fate().and_then(ActivationFate::resolution))
            .flat_map(ActivationResolution::slots)
            .map(|candidate| (candidate.slot().as_str(), candidate.value()))
            .collect();
        assert_eq!(resolved["report"], report);
        assert_eq!(resolved["items"], items);
        assert!(engine.store.contains(&report).unwrap());
        assert!(engine.store.contains(&items).unwrap());

        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
            2,
            "one Waking per Activation, run one at a time"
        );
    }

    /// A failure upstream skips downstream, and a skipped Activation has no
    /// Waking to have failed.
    #[test]
    fn a_failed_producer_leaves_its_consumer_skipped_with_no_waking_of_its_own() {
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

        let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.2.2\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"pipeline\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"/bin/sh\", \"-c\", \"exit 4\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
                "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n\n",
                "[ritual.summon.check]\ncommand = [\"/bin/true\"]\n",
                "input = [{ from = \"build.report\", target = \"/in\", access = \"read\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

        let mut runner = Running {
            executor: &executor,
            graph: &graph,
            continuation: ExecutionContinuationId::generate(),
            attempts: Vec::new(),
            skipped: Vec::new(),
        };
        let traversal = traverse(&graph, &BTreeSet::new(), &mut runner).expect("the graph runs");

        assert_eq!(
            traversal.disposition(&name("build")),
            Some(Disposition::ExecutionFailed)
        );
        assert_eq!(
            traversal.disposition(&name("check")),
            Some(Disposition::Skipped)
        );
        assert_eq!(runner.skipped, [name("check")]);
        assert_eq!(
            registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
            1,
            "a skipped Activation never had a Waking to skip"
        );
        assert_eq!(runner.attempts.len(), 1);
        assert_eq!(
            runner.attempts[0]
                .result()
                .classification()
                .detail()
                .map(DispositionDetail::code),
            Some(DetailCode::NonzeroExit)
        );
    }

    /// A decider whose executor refuses stops the traversal rather than
    /// inventing a disposition for an Activation nothing decided.
    #[test]
    fn an_execution_failure_stops_the_traversal_rather_than_becoming_a_disposition() {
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

        let graph = ValidatedRitual::validate(
            RitualDocument::parse(concat!(
                "giwri_schema = \"0.2.2\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"one\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"/bin/true\"]\n",
                "binding = [{ kind = \"create\", path = \"/dist\" }]\n",
            ))
            .expect("the document parses")
            .ritual,
        )
        .expect("the graph validates");

        let mut runner = Running {
            executor: &executor,
            graph: &graph,
            continuation: ExecutionContinuationId::generate(),
            attempts: Vec::new(),
            skipped: Vec::new(),
        };
        let stopped = traverse(&graph, &BTreeSet::new(), &mut runner)
            .expect_err("the view aliases engine-private storage");
        assert!(matches!(
            stopped,
            crate::scheduler::TraversalError::Decision(_)
        ));
        assert!(runner.attempts.is_empty());
        assert!(registry.is_empty());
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
            assert!(!failure.to_string().is_empty());
            assert!(std::error::Error::source(&failure).is_some());
            assert!(format!("{failure:?}").len() > 2);
        }
    }
}
