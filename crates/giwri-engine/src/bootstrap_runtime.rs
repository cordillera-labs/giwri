//! The bootstrap Runtime realization (R3): execution against ambient host
//! userspace, moved beneath the `RuntimeProvider`/`RuntimeRealization`
//! boundary R2 drew, rather than kept as a permanent parallel execution
//! model.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §6 states exactly what
//! this provider may honestly claim, and what it must never claim:
//!
//! > A bootstrap Runtime realization means the payload executes against
//! > ambient host userspace: GIWRI supplies no environment of its own
//! > beyond the composition described in §4, and makes no claim about what
//! > the host happens to contain.
//!
//! and:
//!
//! > The bootstrap realization has no strong exact userspace identity. V1
//! > therefore does not reuse one RuntimeResolutionResult across multiple
//! > Wakings. Each Waking gets a fresh trivial host-runtime observation.
//!
//! Per §6.1 this provider serves sandboxed Wakings too, because M2.1 has no
//! other provider: such a Waking is strongly confined and weakly realized,
//! and the sandbox kind is recorded separately from this realization's
//! strength precisely so a reader can tell the two apart.
//!
//! # Never strong, structurally
//!
//! [`BootstrapRealization::identity`] always answers
//! [`RealizationIdentity::Weak`]. There is no code path in this module that
//! could construct a `Strong` bootstrap identity, which is the structural
//! half of §3.1's eighth ordering law: an engine that cannot manufacture the
//! value cannot upgrade a provider's honest weakness by accident.
//!
//! # Never reusable across Wakings
//!
//! [`BootstrapProvider::available`] always answers `false`. That is the
//! whole of how §6's freshness law is enforced: whether a caller drives this
//! provider directly through [`crate::runtime_resolution::resolve_runtime`]
//! (which never reuses anything, and is what [`crate::waking::Executor`]
//! calls for every Waking, sandboxed or not, because M2.1 has no other
//! provider) or through
//! [`crate::runtime_resolution::HeldRuntimes::obtain`] (whose reuse
//! question this provider always answers no to), a realization this
//! provider hands out for one Waking is never treated as available for
//! another. Ambient host userspace may have changed between attempts, and
//! nothing here claims otherwise.
//!
//! # What provenance may honestly say
//!
//! [`HostObservation`] is the seam between "this provider's per-Waking
//! provenance" and "the actual host it runs on". The production
//! [`AmbientHost`] states this build's own compiled `os`/`arch` — coarse,
//! deterministic, non-secret facts, never a claim about which exact
//! userspace a payload will observe. Tests substitute a fake that states
//! something different on a later call, which is what proves two
//! observations are allowed to differ without this module inventing real
//! host instability to demonstrate it.

use crate::runtime_realization::{
    EnvironmentContribution, ProviderAuthority, ProviderFacts, ProviderRefusal, ProviderText,
    RealizationIdentity, RuntimeProvider, RuntimeRealization, UserspaceProjection,
};
use giwri_grammar::Name;

/// What the bootstrap provider states, non-secretly, about the host it ran
/// on for one `realize` call.
///
/// A trait rather than a fixed struct so a test can state a second, distinct
/// observation without this module claiming the real host is unstable to
/// make that possible.
pub trait HostObservation {
    /// The provenance this realize call states.
    fn observe(&self) -> ProviderFacts;
}

/// The production observation: this build's own compiled platform. Reading
/// `std::env::consts` requires no host inspection and is deterministic, so
/// every call states the same coarse facts — which is fine, because nothing
/// here claims those facts identify a userspace, only that they describe
/// one truthfully.
#[derive(Debug, Clone, Copy, Default)]
pub struct AmbientHost;

impl HostObservation for AmbientHost {
    fn observe(&self) -> ProviderFacts {
        ProviderFacts::stating([
            (
                Name::new("os").expect("'os' is a canonical fact name"),
                ProviderText::new(std::env::consts::OS)
                    .expect("the compiled OS name is always statable"),
            ),
            (
                Name::new("arch").expect("'arch' is a canonical fact name"),
                ProviderText::new(std::env::consts::ARCH)
                    .expect("the compiled architecture name is always statable"),
            ),
        ])
    }
}

/// The `strength` this module's identity is always recorded at. Defined once
/// so [`BootstrapRealization::identity`] can hand back a `'static`
/// reference: `Weak` carries no data, so this is the whole value, not a
/// cache of one computed elsewhere.
const WEAK_IDENTITY: RealizationIdentity = RealizationIdentity::Weak;

/// The realization the bootstrap provider hands back.
///
/// It projects no userspace of its own and contributes no environment of its
/// own: the payload already sees the whole host filesystem (see
/// `giwri_sandbox::Unsandboxed`), and R4's environment composition applies
/// the selected Runtime's authored `env` regardless of what a provider
/// states here. What this realization actually adds is the recorded
/// admission that userspace came from ambient host state, at weak strength,
/// with coarse non-secret provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootstrapRealization {
    class: Name,
    platform: ProviderFacts,
    provenance: ProviderFacts,
}

impl RuntimeRealization for BootstrapRealization {
    fn class(&self) -> &Name {
        &self.class
    }

    fn identity(&self) -> &RealizationIdentity {
        &WEAK_IDENTITY
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        &[]
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        &[]
    }

    fn platform(&self) -> &ProviderFacts {
        &self.platform
    }

    fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }
}

/// The bootstrap Runtime provider: realizes ambient host userspace, always
/// weakly, never claiming reuse across Wakings.
///
/// Generic over [`HostObservation`] so a test can inject a fake; production
/// code uses [`BootstrapProvider::new`], which observes [`AmbientHost`].
#[derive(Debug)]
pub struct BootstrapProvider<H: HostObservation = AmbientHost> {
    provider: Name,
    observation: H,
}

impl BootstrapProvider<AmbientHost> {
    /// The production bootstrap provider, observing this build's own
    /// compiled platform.
    #[must_use]
    pub fn new() -> Self {
        Self::observing(AmbientHost)
    }
}

impl Default for BootstrapProvider<AmbientHost> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: HostObservation> BootstrapProvider<H> {
    /// The bootstrap provider, stating whatever `observation` states on each
    /// `realize` call.
    ///
    /// # Panics
    ///
    /// Never in practice: `"bootstrap"` is a fixed literal that is always a
    /// canonical [`Name`].
    #[must_use]
    pub fn observing(observation: H) -> Self {
        Self {
            provider: Name::new("bootstrap").expect("'bootstrap' is a canonical provider name"),
            observation,
        }
    }
}

impl<H: HostObservation> RuntimeProvider for BootstrapProvider<H> {
    type Realization = BootstrapRealization;

    fn provider(&self) -> &Name {
        &self.provider
    }

    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal> {
        // The bootstrap provider realizes ambient host state regardless of
        // the pinned Runtime's declared authority — that authority is
        // enforced by the sandbox/capability layer, not by this provider —
        // but it still consults the seam every provider is handed, so a
        // provider that later needs to read the definition finds the path
        // already exercised, and so R2's ordering guarantee (a provider
        // cannot be asked for anything without a durable authority) is
        // exercised by this provider exactly as by any other.
        let _ = authority.runtime().definition();
        Ok(BootstrapRealization {
            class: Name::new("bootstrap").expect("'bootstrap' is a canonical realization class"),
            platform: ProviderFacts::none(),
            provenance: self.observation.observe(),
        })
    }

    fn available(&self, _realization: &Self::Realization) -> bool {
        // §6: "V1 therefore does not reuse one RuntimeResolutionResult
        // across multiple Wakings." Ambient host userspace may have changed
        // between attempts, and this provider has no way to establish that
        // it has not, so it never reports one reusable.
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_fixture::{name as fixture_name, text};
    use crate::runtime_realization::RealizationStrength;
    use crate::runtime_resolution::{ResolutionRequest, record_runtime_resolution};
    use giwri_domain::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    };
    use giwri_grammar::ConsumerRitualDocument;
    use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
    use giwri_store::AssumedDurable;
    use giwri_store::{ContentStore, MemoryObjectStore, MemoryRecordRegistry};
    use std::cell::Cell;

    fn graph() -> ValidatedConsumerRitual {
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
    }

    /// The authority one authoritative resolution grants a provider, built
    /// through the same [`record_runtime_resolution`] every real caller
    /// goes through rather than through a private reconstruction of what
    /// that admission requires.
    fn authorize<'g, H: HostObservation>(
        provider: &BootstrapProvider<H>,
        graph: &'g ValidatedConsumerRitual,
    ) -> ProviderAuthority<'g> {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let request = ResolutionRequest::new(
            effective_runtime(graph.ritual(), &fixture_name("only")).expect("declared Summon"),
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        );
        let (_, authority) = record_runtime_resolution(
            &content,
            &registry,
            provider,
            &request,
            ObservationTimestamp::observe(ClockQuality::Synchronized),
        )
        .expect("the resolution is authorized");
        authority
    }

    /// A realize call never returns a strong identity, and the trait method
    /// itself is incapable of being made to: there is no `Strong` arm this
    /// module could reach.
    #[test]
    fn a_bootstrap_realization_is_always_weak() {
        let provider = BootstrapProvider::default();
        assert_eq!(provider.provider(), &fixture_name("bootstrap"));

        let graph = graph();
        let granted = authorize(&provider, &graph);

        let realization = provider.realize(&granted).expect("bootstrap never refuses");
        assert_eq!(realization.identity(), &RealizationIdentity::Weak);
        assert_eq!(realization.identity().strength(), RealizationStrength::Weak);
        assert_eq!(realization.userspace(), []);
        assert!(
            crate::waking::runtime_projections(&realization).is_empty(),
            "ambient host userspace projects nothing into a sandbox, so a bootstrap Waking's \
             specification is the one the sandbox was always given"
        );
        assert_eq!(realization.environment(), []);
        assert!(realization.platform().is_empty());
        assert_eq!(realization.class(), &fixture_name("bootstrap"));
        assert!(!provider.available(&realization), "never reusable");
        assert!(
            !provider.available(&realization),
            "not even the second time it is asked"
        );
        assert!(format!("{realization:?}").contains("BootstrapRealization"));
        assert!(format!("{provider:?}").contains("BootstrapProvider"));
    }

    /// Provenance carries exactly what the observation stated, and the
    /// production observation states this build's own compiled platform.
    #[test]
    fn ambient_host_states_the_compiled_platform_truthfully() {
        let facts = AmbientHost.observe();
        assert_eq!(
            facts.get(&fixture_name("os")),
            Some(&text(std::env::consts::OS))
        );
        assert_eq!(
            facts.get(&fixture_name("arch")),
            Some(&text(std::env::consts::ARCH))
        );
    }

    /// A fake observation that states a different fact on its second call,
    /// proving two observations of the bootstrap provider are allowed to
    /// differ without this module inventing real host instability.
    struct ChangingHost {
        calls: Cell<u32>,
    }

    impl HostObservation for ChangingHost {
        fn observe(&self) -> ProviderFacts {
            let call = self.calls.get();
            self.calls.set(call + 1);
            ProviderFacts::stating([(
                fixture_name("generation"),
                text(if call == 0 { "first" } else { "second" }),
            )])
        }
    }

    /// Repeated bootstrap resolution is safe and repeatable, and distinct
    /// observations may truthfully describe changed host metadata: neither
    /// is upgraded into a claim that one environment was obtained twice,
    /// because the identity stays weak throughout.
    #[test]
    fn repeated_resolution_is_safe_and_observations_may_differ() {
        let provider = BootstrapProvider::observing(ChangingHost {
            calls: Cell::new(0),
        });
        let graph = graph();

        let first = provider
            .realize(&authorize(&provider, &graph))
            .expect("the first resolution succeeds");
        let second = provider
            .realize(&authorize(&provider, &graph))
            .expect("the second resolution succeeds");

        assert_ne!(
            first.provenance().get(&fixture_name("generation")),
            second.provenance().get(&fixture_name("generation")),
            "two temporally separated observations may truthfully differ"
        );
        assert_eq!(first.identity(), &RealizationIdentity::Weak);
        assert_eq!(second.identity(), &RealizationIdentity::Weak);
        assert!(
            !first.identity().establishes_equivalence(second.identity()),
            "weak identities never claim one environment was obtained twice"
        );
    }
}
