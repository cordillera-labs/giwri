//! One real project, one real executor, and the small vocabulary the
//! execution-conformance suites in this crate drive them with.
//!
//! Every helper here runs the *landed* path: a real object layout, a real
//! registry file, a real `/bin/sh` process, and a recovery that reopens the
//! project rather than reading anything the executor still held. A fixture that
//! fabricated a Waking, a result, or a frontier row directly would let a suite
//! pass without the engine ever having agreed to it.
//!
//! It exists because three suites need the same specimen for different claims:
//! [`crate::instance_recovery`] classifies the states an interruption leaves,
//! [`crate::launch_taxonomy_conformance`] separates the four launch-phase
//! states, and [`crate::observation_authority_conformance`] shows that observed
//! bytes acquire no standing on their own. Keeping one specimen is what makes
//! those three answers comparable.
//!
//! Linux-gated for the same reason [`crate::waking`] is: the module under test
//! is portable, but the one place a GIWRI process comes into being is not.

use crate::activation::ActivationPlan;
use crate::execution_view::Scratch;
use crate::instance_recovery::{ExecutionFrontier, RecoveryFailure, reconstruct};
use crate::materialization_cache::{CopyMechanism, MaterializationCache};
use crate::view_assembly::{BoundScope, ViewSpec};
use crate::waking::{Attempt, ExecutionFailure, Executor};
use giwri_domain::{
    ActivationId, ClockQuality, ExecutionContinuationId, ExecutorInstanceId, RecordId, RecordKind,
    WakingId,
};
use giwri_grammar::{
    BindingKind, ConsumerRitualDocument, ConsumerSummon, Name, RuntimeDefinition, ViewPath,
};
use giwri_ritual::ValidatedConsumerRitual;
use giwri_sandbox::Unsandboxed;
use giwri_store::{
    CrashProject, DurabilityObservation, DurabilityPoint, InterruptedAt, OpenProject, Promised,
    RegistryFailPoint,
};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) fn name(value: &str) -> Name {
    Name::new(value).expect("a canonical name")
}

/// One project on disk: a real object layout, a real registry file, and the
/// materialization cache an executor needs.
pub(crate) struct Project {
    scratch: Scratch,
    crash: CrashProject,
    cache: MaterializationCache,
}

impl Project {
    pub(crate) fn new() -> Self {
        let scratch = Scratch::new();
        let root = scratch.path().join("project");
        std::fs::create_dir_all(&root).expect("the project root is created");
        let cache = MaterializationCache::with_mechanism(scratch.path(), CopyMechanism::Copying);
        Self {
            crash: CrashProject::at(&root),
            cache,
            scratch,
        }
    }

    /// The scratch root this project stands in, for a suite that needs a real
    /// host path beside the project rather than inside it.
    pub(crate) fn scratch(&self) -> &std::path::Path {
        self.scratch.path()
    }

    pub(crate) fn workspace(&self) -> PathBuf {
        self.scratch.path().join("work")
    }

    /// Runs one attempt with `observation` watching every durability boundary,
    /// and closes the project again afterwards.
    pub(crate) fn attempt(
        &self,
        plan: &ActivationPlan,
        observation: &DurabilityObservation,
    ) -> Result<Attempt, ExecutionFailure> {
        let open = self.crash.open(observation).expect("the project opens");
        let sandbox = Unsandboxed::new();
        Executor::new(
            open.content(),
            open.registry(),
            &sandbox,
            &self.cache,
            self.workspace(),
            ExecutorInstanceId::generate(),
        )
        .clocked(ClockQuality::Synchronized)
        .execute(plan, crate::runtime_fixture::any_effective_runtime())
        .map(crate::waking::ActivationOutcome::expect_attempted)
    }

    /// Runs one attempt with nobody watching.
    pub(crate) fn run(&self, plan: &ActivationPlan) -> Result<Attempt, ExecutionFailure> {
        self.attempt(plan, &DurabilityObservation::unobserved())
    }

    /// Runs one attempt stopped the `occurrence`-th time it reaches `point`.
    pub(crate) fn interrupted(
        &self,
        plan: &ActivationPlan,
        point: DurabilityPoint,
        occurrence: usize,
    ) -> Result<Attempt, ExecutionFailure> {
        self.attempt(
            plan,
            &DurabilityObservation::by(Arc::new(InterruptedAt::arrival(point, occurrence))),
        )
    }

    /// Does something to the reopened project that only an engine operation may
    /// do.
    pub(crate) fn with<T>(&self, act: impl FnOnce(&OpenProject) -> T) -> T {
        let open = self.crash.opened().expect("the project reopens");
        act(&open)
    }

    /// Reopens the project and reconstructs its frontier, promising nothing —
    /// an ordinary restart remembers nothing.
    pub(crate) fn frontier(&self) -> ExecutionFrontier {
        self.recovered(&Promised::nothing())
            .expect("the recovered state is valid")
    }

    pub(crate) fn recovered(
        &self,
        promised: &Promised,
    ) -> Result<ExecutionFrontier, RecoveryFailure> {
        let open = self.crash.opened().expect("the project reopens");
        reconstruct(open.content(), open.registry(), promised)
    }
}

pub(crate) fn ritual(body: &str) -> ValidatedConsumerRitual {
    let document = format!(
        "giwri_schema = \"{giwri_schema_version}\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
         [ritual.summon.build]\n{body}",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    );
    let parsed = ConsumerRitualDocument::parse(&document)
        .expect("the document parses")
        .into_plain()
        .unwrap();
    ValidatedConsumerRitual::validate(parsed).expect("the fixture is a valid graph")
}

/// The Summon this fixture declares.
pub(crate) fn summon(body: &str) -> ConsumerSummon {
    ritual(body).ritual().summons[&name("build")].clone()
}

/// The Runtime that Summon selects, resolved by the same graph rule execution
/// uses rather than by a second copy of it.
pub(crate) fn runtime_of(body: &str) -> RuntimeDefinition {
    ritual(body)
        .runtime(&name("build"))
        .expect("every declared Summon resolves to one Runtime")
        .clone()
}

/// A plan running `script` under `/bin/sh` into a `create` scope.
pub(crate) fn shell(script: &str, extra: &str) -> ActivationPlan {
    let body = format!("command = [\"/bin/sh\", \"-c\", \"{script}\"]\n{extra}");
    ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(&body),
        &runtime_of(&body),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            BindingKind::Create,
            ViewPath::new("/dist").expect("an absolute view path"),
        )]),
    )
}

/// The boundary the terminal group's transaction crosses. Every attempt against
/// `Unsandboxed` performs two authoritative admissions before the Waking's own:
/// the bootstrap `RuntimeResolution`, then its `RuntimeResolutionResult`. So the
/// fourth crossing is the terminal group's: the first is the resolution, the
/// second its result, the third the Waking itself, and the fourth the terminal
/// group — stopping there leaves a durable Waking and no result.
pub(crate) const FINALIZATION: DurabilityPoint =
    DurabilityPoint::Registry(RegistryFailPoint::BeforeFinalizationBarrier);

/// Runs `plan` and loses observation of it after its Waking is authoritative,
/// which is the one state `ambiguous_retry` governs.
pub(crate) fn ambiguously(project: &Project, plan: &ActivationPlan) -> WakingId {
    let failure = project
        .interrupted(plan, FINALIZATION, 4)
        .expect_err("the terminal group could not be recorded");
    failure
        .ambiguous_waking()
        .expect("a Waking was authorized before observation was lost")
}
