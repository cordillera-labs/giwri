//! Two physically unlike fake runtimes, and the one fake provider that hands
//! out either.
//!
//! The point of the pair is the boundary, not the fakes. One is shaped the way
//! an image-derived environment is — a single tree projected at the process
//! root. The other is shaped the way a store-derived dependency graph is — many
//! independent immutable paths and nothing at the root at all. Neither shape
//! appears in [`crate::runtime_realization`]'s vocabulary, and both satisfy it
//! without qualification, which is the whole claim R2 makes about the
//! provider-neutral boundary.
//!
//! Nothing here is a provider. A real provider resolves, fetches, builds, and
//! materializes; these answer from a queue, so a test can state exactly what
//! the provider would have said and exactly when it would have stopped being
//! able to say it.

use crate::runtime_realization::{
    EnvironmentContribution, EnvironmentText, ProviderAuthority, ProviderFacts, ProviderRefusal,
    ProviderText, RealizationIdentity, RuntimeProvider, RuntimeRealization, UserspaceProjection,
};
use giwri_domain::ContentDigest;
use giwri_grammar::{ConsumerRitualDocument, Name};
use giwri_ritual::{EffectiveRuntime, ValidatedConsumerRitual, effective_runtime};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::OnceLock;

/// A minimal graph whose one Summon, `only`, resolves to one Runtime, kept
/// alive for the lifetime of the test binary.
///
/// Many call sites across this crate's test modules need *some*
/// [`EffectiveRuntime`] to hand `giwri_engine::waking::Executor::execute` and
/// do not care which pinned definition it names — R3 only requires that an
/// unsandboxed Waking resolves *a* bootstrap Runtime before it launches, not
/// that every fixture thread its own graph through to prove it. Tests that
/// do care what the definition says build their own graph instead.
pub(crate) fn shared_graph() -> &'static ValidatedConsumerRitual {
    static GRAPH: OnceLock<ValidatedConsumerRitual> = OnceLock::new();
    GRAPH.get_or_init(|| {
        let document = concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n"
        );
        let ritual = ConsumerRitualDocument::parse(document)
            .expect("the fixture parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(ritual).expect("the fixture validates")
    })
}

/// The Runtime any fixture Waking may be resolved under, when the test's own
/// point is elsewhere.
pub(crate) fn any_effective_runtime() -> EffectiveRuntime<'static> {
    effective_runtime(shared_graph().ritual(), &name("only"))
        .expect("the fixture declares this Summon")
}

/// The Runtime-realization reference any fixture Waking records, when the
/// test's own point is not which realization it received.
///
/// A Waking cannot be constructed without one — that is R6's structural
/// refusal — so a fixture that does not care still has to name something, and
/// naming a freshly minted result identity is the honest way to not care.
pub(crate) fn any_obtained_runtime() -> crate::exec_records::ObtainedRuntimeReference {
    crate::exec_records::ObtainedRuntimeReference::new(
        giwri_domain::RecordId::generate(giwri_domain::RecordKind::RuntimeResolutionResult),
        &crate::process_environment::EffectiveEnvironment::default(),
    )
}

/// One Activation plan over the shared graph's only Summon, for a fixture
/// whose point is not what is being run.
///
/// Several test modules need *a* plan to authorize *a* Waking against, and
/// each had been assembling the same seven arguments from the same shared
/// graph. It is stated once here so what a test reads is the claim it makes.
pub(crate) fn any_plan() -> crate::activation::ActivationPlan {
    let graph = shared_graph();
    crate::activation::ActivationPlan::of_summon(
        giwri_domain::ActivationId::generate(),
        giwri_domain::ExecutionContinuationId::generate(),
        name("only"),
        &graph.ritual().summons[&name("only")],
        graph
            .runtime(&name("only"))
            .expect("every declared Summon resolves to one Runtime"),
        None,
        giwri_domain::RecordId::generate(giwri_domain::RecordKind::ResolvedInputSet),
        crate::view_assembly::ViewSpec::new([]),
    )
}

/// A canonical name, for a fixture that has no reason to handle a refusal.
pub(crate) fn name(text: &str) -> Name {
    Name::new(text).expect("a canonical fixture name")
}

/// A provider string, for a fixture that has no reason to handle a refusal.
pub(crate) fn text(value: &str) -> ProviderText {
    ProviderText::new(value).expect("a statable fixture value")
}

/// Exercise the reverse equality implementation as well as the ordinary
/// live-text-to-provider-text direction used by realization fixtures.
#[test]
fn provider_and_live_environment_text_compare_symmetrically() {
    let provider = text("PATH");
    let live = EnvironmentText::from("PATH");
    assert_eq!(live, provider);
    assert_eq!(provider, live);
}

/// A realization whose executable userspace is one tree projected at the
/// process root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WholeTreeRuntime {
    class: Name,
    identity: RealizationIdentity,
    userspace: Vec<UserspaceProjection>,
    environment: Vec<EnvironmentContribution>,
    platform: ProviderFacts,
    provenance: ProviderFacts,
    given: Option<ContentDigest>,
}

impl WholeTreeRuntime {
    /// The same realization, its provenance stating exactly `facts`.
    pub(crate) fn stating(mut self, facts: &[(&str, &str)]) -> Self {
        self.provenance =
            ProviderFacts::stating(facts.iter().map(|(fact, value)| (name(fact), text(value))));
        self
    }

    /// The same realization, stating that its provider was handed the
    /// preserved input `digest`.
    pub(crate) const fn given(mut self, digest: ContentDigest) -> Self {
        self.given = Some(digest);
        self
    }

    /// The same realization, restated in one real provider's own class and
    /// authored source.
    ///
    /// Reclamation compares a recorded class and identity against a cache
    /// directory's contents, so a test of it needs a realization wearing a
    /// real provider's class rather than a fixture's own. Everything else
    /// about the fixture is unchanged, because nothing else about it is what
    /// such a test turns on.
    pub(crate) fn stated_by(mut self, class: &str, source: &str) -> Self {
        self.class = name(class);
        self.provenance = ProviderFacts::stating([(name("source"), text(source))]);
        self
    }

    /// A realization identified exactly as `identity`, projected from the
    /// executor-local directory `from`.
    pub(crate) fn exactly(identity: &str, from: &str) -> Self {
        Self {
            class: name("whole-tree"),
            identity: RealizationIdentity::Strong(text(identity)),
            userspace: vec![
                UserspaceProjection::new(PathBuf::from(from), PathBuf::from("/"))
                    .expect("an absolute target"),
            ],
            environment: vec![EnvironmentContribution::new(
                text("PATH"),
                text("/usr/bin:/bin"),
            )],
            platform: ProviderFacts::stating([
                (name("os"), text("linux")),
                (name("architecture"), text("x86_64")),
            ]),
            provenance: ProviderFacts::stating([(name("source"), text("example.test/base:3"))]),
            given: None,
        }
    }
}

// clone-accepted: mirrors hermetic_provider.rs::OciRealization's RuntimeRealization impl; a fixture realization stays literal so a test reads the whole trait surface it exercises
impl RuntimeRealization for WholeTreeRuntime {
    fn provider_input(&self) -> Option<ContentDigest> {
        self.given
    }

    fn class(&self) -> &Name {
        &self.class
    }

    fn identity(&self) -> &RealizationIdentity {
        &self.identity
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        &self.userspace
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        &self.environment
    }

    fn platform(&self) -> &ProviderFacts {
        &self.platform
    }

    fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }
}

/// A realization assembled from many independent immutable paths, with no
/// single tree at the process root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScatteredPathsRuntime {
    class: Name,
    identity: RealizationIdentity,
    userspace: Vec<UserspaceProjection>,
    environment: Vec<EnvironmentContribution>,
    platform: ProviderFacts,
    provenance: ProviderFacts,
}

impl ScatteredPathsRuntime {
    /// A realization the provider can only describe coarsely, projected from
    /// `roots`.
    pub(crate) fn weakly_from(roots: &[&str]) -> Self {
        Self {
            class: name("scattered-paths"),
            identity: RealizationIdentity::Weak,
            userspace: roots
                .iter()
                .map(|root| {
                    UserspaceProjection::new(
                        PathBuf::from(format!("/executor/local{root}")),
                        PathBuf::from(*root),
                    )
                    .expect("an absolute target")
                })
                .collect(),
            environment: Vec::new(),
            platform: ProviderFacts::none(),
            provenance: ProviderFacts::stating([(name("host"), text("the executor's own"))]),
        }
    }
}

// clone-accepted: mirrors hermetic_provider.rs::OciRealization's RuntimeRealization impl; kept literal beside WholeTreeRuntime so the weak-identity fixture is read whole
impl RuntimeRealization for ScatteredPathsRuntime {
    fn class(&self) -> &Name {
        &self.class
    }

    fn identity(&self) -> &RealizationIdentity {
        &self.identity
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        &self.userspace
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        &self.environment
    }

    fn platform(&self) -> &ProviderFacts {
        &self.platform
    }

    fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }
}

/// A provider that answers from a queue and remembers being asked.
///
/// The queue is what makes the reuse law testable: a provider that must
/// truthfully return a *different* realization on re-resolution is one whose
/// second answer differs from its first, and a provider whose source is
/// immutable is one whose second answer is a refusal.
pub(crate) struct QueuedProvider<Z> {
    provider: Name,
    asked: Cell<usize>,
    available: Cell<bool>,
    answers: RefCell<VecDeque<Result<Z, ProviderRefusal>>>,
}

impl<Z> QueuedProvider<Z> {
    /// A provider named `provider` that will answer `answers`, in order.
    pub(crate) fn answering(
        provider: &str,
        answers: impl IntoIterator<Item = Result<Z, ProviderRefusal>>,
    ) -> Self {
        Self {
            provider: name(provider),
            asked: Cell::new(0),
            available: Cell::new(true),
            answers: RefCell::new(answers.into_iter().collect()),
        }
    }

    /// How many times provider work was actually performed.
    pub(crate) fn asked(&self) -> usize {
        self.asked.get()
    }

    /// States whether realizations this provider handed out are still available
    /// on this executor.
    pub(crate) fn holding(&self, available: bool) {
        self.available.set(available);
    }
}

impl<Z: RuntimeRealization> RuntimeProvider for QueuedProvider<Z> {
    type Realization = Z;

    fn provider(&self) -> &Name {
        &self.provider
    }

    fn realize(&self, authority: &ProviderAuthority<'_>) -> Result<Z, ProviderRefusal> {
        // A provider is handed the pinned definition and never a name, so this
        // restates the seam it is required to consume rather than using it.
        let _ = authority.runtime().definition();
        self.asked.set(self.asked.get() + 1);
        self.answers
            .borrow_mut()
            .pop_front()
            .expect("the fixture stated an answer for every question the test asks")
    }

    fn available(&self, realization: &Z) -> bool {
        let _ = realization;
        self.available.get()
    }
}

/// A refusal a provider states when its source cannot be realized.
pub(crate) fn refusal(code: &str) -> ProviderRefusal {
    ProviderRefusal::new(
        name(code),
        ProviderFacts::stating([(name("attempted"), text("example.test/base@sha256:..."))]),
    )
}

// ---------------------------------------------------------------------------
// The generic Waking-specification path, shared by every conformance module
// that measures a realization through it. Linux-gated because `crate::waking`
// is: a sandbox specification is a thing only a Linux build composes.
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
use crate::activation::ActivationPlan;
#[cfg(target_os = "linux")]
use crate::execution_view::ExecutionView;
#[cfg(target_os = "linux")]
use crate::process_environment::EffectiveEnvironment;
#[cfg(target_os = "linux")]
use crate::view_assembly::ViewSpec;
#[cfg(target_os = "linux")]
use crate::waking::{runtime_projections, sandbox_spec};
#[cfg(target_os = "linux")]
use giwri_domain::{ActivationId, ExecutionContinuationId, RecordId, RecordKind};
#[cfg(target_os = "linux")]
use giwri_sandbox::{SandboxSpec, SecretDelivery as SandboxSecretDelivery};
#[cfg(target_os = "linux")]
use std::collections::BTreeMap;
#[cfg(target_os = "linux")]
use std::path::Path;

/// The provider-default contribution one realization states, as the map
/// `crate::waking`'s own private composition builds from it.
#[cfg(target_os = "linux")]
pub(crate) fn provider_default(realization: &dyn RuntimeRealization) -> BTreeMap<String, String> {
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

/// The exact specification a Waking of `summon_name` would run under, over
/// `realization`, delivering nothing.
#[cfg(target_os = "linux")]
pub(crate) fn spec_for(
    graph: &ValidatedConsumerRitual,
    summon_name: &Name,
    root: &Path,
    realization: &dyn RuntimeRealization,
    environment: &EffectiveEnvironment,
) -> SandboxSpec {
    spec_delivering(
        graph,
        summon_name,
        root,
        realization,
        environment,
        SandboxSecretDelivery::none(),
    )
}

/// The same specification, delivering `secrets`.
///
/// Composed from the production functions the executor itself calls, in the
/// order it calls them, rather than from a restatement of them: this is
/// `crate::waking::sandbox_spec` over `crate::waking::runtime_projections`,
/// reached directly because a fixture provider cannot be routed to through
/// `select_provider`.
///
/// It lives here rather than beside either adapter's own conformance because
/// it is the generic path both of them are measured through, and one shared
/// spelling of it is the only way "the identical generic lifecycle" can mean
/// anything (Milestone 2.3 N5).
#[cfg(target_os = "linux")]
pub(crate) fn spec_delivering(
    graph: &ValidatedConsumerRitual,
    summon_name: &Name,
    root: &Path,
    realization: &dyn RuntimeRealization,
    environment: &EffectiveEnvironment,
    secrets: SandboxSecretDelivery,
) -> SandboxSpec {
    let summon = graph
        .ritual()
        .summons
        .get(summon_name)
        .expect("the summon is declared");
    let runtime = effective_runtime(graph.ritual(), summon_name).expect("declared Summon");
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name.clone(),
        summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(Vec::new()),
    );
    sandbox_spec(
        &ExecutionView::new(root.to_path_buf(), Vec::new(), Vec::new()),
        &plan,
        giwri_sandbox::SandboxKind::LinuxNamespaces,
        root.join("sandbox"),
        runtime_projections(realization),
        environment,
        secrets,
        &crate::waking::StreamRouting::default(),
    )
}
