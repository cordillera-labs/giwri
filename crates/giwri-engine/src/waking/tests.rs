use super::*;
use crate::activation::AttemptCoordinates;
use crate::activation::ReuseOutcome;
use crate::materialization_cache::CopyMechanism;
use crate::resource_ceilings::{DEFAULT_CEILING, EffectiveResourceCeilings};
use crate::reuse_decision::{MissReason, ReuseAnswer};
use crate::runtime_fixture::any_effective_runtime;
use crate::scheduler::{ActivationDecider, traverse};
use crate::terminal::{AttemptAuthority, DetailCode, DispositionDetail};
use crate::view_assembly::{BoundScope, ViewSpec};
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, RecordId, RecordKind,
};
use giwri_grammar::{
    AmbiguousRetry, BindingKind, Name, RitualDocument, RuntimeDefinition, Summon, ViewPath,
};
use giwri_ritual::ValidatedRitual;
use giwri_sandbox::{SandboxError, SandboxSpec, Unsandboxed};
use giwri_store::AssumedDurable;
use giwri_store::RecordTransaction as _;
use giwri_store::{
    Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore, MemoryRecordRegistry,
    RegistryFailPoint,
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
            Behaviour::Run => self.inner.launch(spec),
            Behaviour::Refuse => Err(SandboxError::Refused(
                "this sandbox exists to record that it was reached".to_owned(),
            )),
        }
    }
}

/// The one variable the fixture secret source reads.
///
/// Cargo sets it for every test binary it runs, so this is a real read of
/// the real invoking environment rather than a value a test fabricated.
const FIXTURE_VARIABLE: &str = "CARGO_PKG_NAME";

/// A graph whose Runtime declares `secrets`, and whose one Summon runs
/// `script`.
fn secret_fixture(secrets: &str, script: &str) -> ValidatedRitual {
    let document = format!(
        "giwri_schema = \"0.5.0\"\n[ritual]\ndefault-runtime = \"agent\"\n\
             name = \"r\"\nentries = [\"build\"]\n[ritual.runtime.agent]\n{secrets}\
             [ritual.summon.build]\ncommand = [\"/bin/sh\", \"-c\", \"{script}\"]\n\
             ambiguous_retry = \"unsafe\"\n"
    );
    let ritual = RitualDocument::parse(&document)
        .expect("the document parses")
        .ritual;
    ValidatedRitual::validate(ritual).expect("the fixture is a valid graph")
}

/// The plan and the pinned Runtime one secret fixture produces, which have
/// to be built together because the plan borrows the graph's own Runtime.
fn secret_plan(graph: &ValidatedRitual) -> ActivationPlan {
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
                crate::process_environment::InvocationEnvironmentSelection::named(FIXTURE_VARIABLE),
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

fn fixture(body: &str) -> ValidatedRitual {
    let document = format!(
        "giwri_schema = \"0.5.0\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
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

#[path = "tests/exact_reuse.rs"]
mod exact_reuse;
#[path = "tests/lifecycle.rs"]
mod lifecycle;
#[path = "tests/runtime_secrets.rs"]
mod runtime_secrets;
#[path = "tests/scheduler_and_graph.rs"]
mod scheduler_and_graph;
#[path = "tests/stream_evidence.rs"]
mod stream_evidence;
