//! Where a Waking's `RuntimeProvider` comes from, when the pinned Runtime
//! definition names an ecosystem the bootstrap provider cannot honestly claim
//! to be.
//!
//! `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` O1 lands the
//! authored grammar and the identity for a Runtime's declared `source`, and
//! this module lands the other half: the provider-neutral executor still
//! needs *a* [`crate::runtime_realization::RuntimeProvider`] for every Waking,
//! and something has to decide which one without teaching the generic
//! executor a provider ecosystem's own name.
//!
//! # This is the one file allowed to know "OCI"
//!
//! `crate::runtime_realization`'s architecture test scans this crate's own
//! sources for identifiers naming one provider ecosystem's physical model —
//! `oci`, `image`, `layer`, `manifest`, `registry`, and friends — and refuses
//! to let any of them reach the generic executor or Waking lifecycle. This
//! module is the test's one deliberate exemption: selecting *which* provider
//! answers a declared `source` is inherently ecosystem-aware, and confining
//! that awareness to one narrow file is the whole of what the exemption
//! costs. [`select_provider`] is `pub(crate)` and returns the provider-neutral
//! [`SelectedProvider`]; nothing about "OCI" crosses back out of this module's
//! own return types, whose names — `SelectedProvider`, `SelectedRealization`
//! — say nothing about which ecosystem answered.
//!
//! # A truthful skeleton, not a stub that pretends
//!
//! [`OciRuntimeProvider::realize`] always refuses, with the distinct code
//! [`OCI_PROVIDER_UNIMPLEMENTED`]. A concurrent O0 spike is choosing the real
//! OCI tooling this adapter will compose; O2 replaces this whole function.
//! Refusing honestly here — rather than launching against host userspace, or
//! fabricating a fake success — is what keeps R2's zero-Waking law true for an
//! OCI-sourced Runtime today: `resolve_runtime` records the refusal as a
//! durable `RuntimeResolutionResult` and no Waking follows it, exactly as any
//! other provider refusal.

use crate::bootstrap_runtime::{
    AmbientHost, BootstrapProvider, BootstrapRealization, HostObservation,
};
use crate::runtime_realization::{
    EnvironmentContribution, ProviderAuthority, ProviderFacts, ProviderRefusal, ProviderText,
    RealizationIdentity, RuntimeProvider, RuntimeRealization, UserspaceProjection,
};
use giwri_definition::{Name, RuntimeDefinition, RuntimeSource};

/// The refusal code every O1 resolution states.
///
/// A stable, distinct code — never `bootstrap`'s vocabulary, and never a
/// generic "unavailable" — so a caller reading a failed
/// `RuntimeResolutionResult` can tell "this Runtime named a provider that
/// exists but is not wired up yet" apart from every other provider failure
/// mode.
pub(crate) const OCI_PROVIDER_UNIMPLEMENTED: &str = "oci_provider_unimplemented";

/// The realization the OCI adapter will hand back once O2 lands real
/// resolution.
///
/// Uninhabited today: O1's `realize` never returns `Ok`, so nothing ever
/// constructs one. The type states that structurally — every method is
/// unreachable by construction — rather than by a convention someone has to
/// remember.
#[derive(Debug)]
pub(crate) enum OciRealization {}

impl RuntimeRealization for OciRealization {
    fn class(&self) -> &Name {
        match *self {}
    }

    fn identity(&self) -> &RealizationIdentity {
        match *self {}
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        match *self {}
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        match *self {}
    }

    fn platform(&self) -> &ProviderFacts {
        match *self {}
    }

    fn provenance(&self) -> &ProviderFacts {
        match *self {}
    }
}

/// The OCI Runtime provider. Every `realize` call truthfully refuses: O0's
/// tooling spike is still choosing what performs real resolution, and this
/// adapter must not fabricate success in the meantime.
#[derive(Debug)]
pub(crate) struct OciRuntimeProvider {
    provider: Name,
}

impl OciRuntimeProvider {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            provider: Name::new("oci").expect("'oci' is a canonical provider name"),
        }
    }
}

impl Default for OciRuntimeProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeProvider for OciRuntimeProvider {
    type Realization = OciRealization;

    fn provider(&self) -> &Name {
        &self.provider
    }

    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal> {
        // The pinned definition is read exactly as every provider is handed
        // it, even though O1 has nothing further to do with it: R2's ordering
        // guarantee — a provider cannot be asked for anything without a
        // durable authority — is exercised here exactly as by any other
        // provider.
        let _ = authority.runtime().definition();
        Err(ProviderRefusal::new(
            Name::new(OCI_PROVIDER_UNIMPLEMENTED).expect("a canonical refusal code"),
            ProviderFacts::stating([(
                Name::new("provider").expect("a canonical fact name"),
                ProviderText::new("oci").expect("a statable provenance value"),
            )]),
        ))
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        match *realization {}
    }
}

/// Either provider the executor may route a Waking's provider work through.
///
/// [`select_provider`] is the one place that reads a Runtime definition's
/// declared source to decide which; every other generic executor path only
/// ever needs to know it obtained *a* [`RuntimeProvider`], never which one —
/// this type's own name says nothing about OCI, and neither does
/// [`SelectedRealization`].
#[derive(Debug)]
pub(crate) enum SelectedProvider<H: HostObservation = AmbientHost> {
    Bootstrap(BootstrapProvider<H>),
    Oci(OciRuntimeProvider),
}

/// The realization either provider in [`SelectedProvider`] hands back.
///
/// One variant today, deliberately: O1's OCI adapter never succeeds, so
/// there is no live `OciRealization` value for a second variant to ever
/// carry, and adding one now would be an uninhabited arm every method here
/// would have to prove unreachable rather than simply not writing. O2 adds
/// the variant the moment it has something real to put in it.
#[derive(Debug)]
pub(crate) enum SelectedRealization {
    Bootstrap(BootstrapRealization),
}

impl RuntimeRealization for SelectedRealization {
    fn class(&self) -> &Name {
        let Self::Bootstrap(realization) = self;
        realization.class()
    }

    fn identity(&self) -> &RealizationIdentity {
        let Self::Bootstrap(realization) = self;
        realization.identity()
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        let Self::Bootstrap(realization) = self;
        realization.userspace()
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        let Self::Bootstrap(realization) = self;
        realization.environment()
    }

    fn platform(&self) -> &ProviderFacts {
        let Self::Bootstrap(realization) = self;
        realization.platform()
    }

    fn provenance(&self) -> &ProviderFacts {
        let Self::Bootstrap(realization) = self;
        realization.provenance()
    }
}

impl<H: HostObservation> RuntimeProvider for SelectedProvider<H> {
    type Realization = SelectedRealization;

    fn provider(&self) -> &Name {
        match self {
            Self::Bootstrap(provider) => provider.provider(),
            Self::Oci(provider) => provider.provider(),
        }
    }

    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal> {
        match self {
            Self::Bootstrap(provider) => provider
                .realize(authority)
                .map(SelectedRealization::Bootstrap),
            // Matched on the provider's own result, rather than
            // `.map(...)`, so the `Ok` arm — which O1's always-refusing
            // adapter can never reach — is inline rather than a separate
            // closure a coverage tool would flag as an uncalled function.
            // The uninhabited `OciRealization` proves it unreachable by
            // construction, not by convention.
            Self::Oci(provider) => match provider.realize(authority) {
                Ok(never) => match never {},
                Err(refusal) => Err(refusal),
            },
        }
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        let SelectedRealization::Bootstrap(realization) = realization;
        match self {
            Self::Bootstrap(provider) => provider.available(realization),
            // The OCI adapter never hands back a `SelectedRealization`
            // (above), so it is never asked whether one is still available.
            // `false` is the honest total answer rather than an unreachable
            // panic: "not available" never violates anything this method
            // promises.
            Self::Oci(_) => false,
        }
    }
}

/// Chooses the provider `definition` must be realized through: the bootstrap
/// provider when it declares no source, the OCI adapter when it names one.
///
/// This is the one place generic executor routing touches a provider
/// ecosystem's name, and it touches only the tag `RuntimeSource` carries,
/// never that ecosystem's physical vocabulary — nothing here mentions a
/// layer, an image, a manifest, or a registry.
#[must_use]
pub(crate) fn select_provider(definition: &RuntimeDefinition) -> SelectedProvider {
    match &definition.source {
        None => SelectedProvider::Bootstrap(BootstrapProvider::new()),
        Some(RuntimeSource::Oci(_)) => SelectedProvider::Oci(OciRuntimeProvider::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_fixture::name as fixture_name;
    use crate::runtime_realization::RealizationStrength;
    use crate::runtime_resolution::{ResolutionRequest, record_runtime_resolution};
    use giwri_core::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    };
    use giwri_definition::{RitualDocument, ValidatedRitual, effective_runtime};
    use giwri_store::{ContentStore, MemoryObjectStore, MemoryRecordRegistry};

    fn graph(text: &str) -> ValidatedRitual {
        let document = RitualDocument::parse(text)
            .expect("the fixture parses")
            .ritual;
        ValidatedRitual::validate(document).expect("the fixture validates")
    }

    fn bootstrap_graph() -> ValidatedRitual {
        graph(
            "giwri_schema = \"0.2.3\"\n[ritual]\nruntime.local.capabilities = []\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
        )
    }

    fn oci_graph() -> ValidatedRitual {
        graph(
            "giwri_schema = \"0.2.3\"\n[ritual]\n\
             runtime.local = { source = { oci = \"example.test/base:v1\" } }\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
        )
    }

    fn authority<'g, V: RuntimeProvider>(
        provider: &V,
        graph: &'g ValidatedRitual,
    ) -> ProviderAuthority<'g> {
        let content = ContentStore::new(MemoryObjectStore::new());
        let registry = MemoryRecordRegistry::new();
        let request = ResolutionRequest::new(
            effective_runtime(graph, &fixture_name("only")).expect("declared Summon"),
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

    /// `Default` and `new` build the same provider.
    #[test]
    fn the_oci_provider_default_matches_new() {
        assert_eq!(
            OciRuntimeProvider::default().provider(),
            OciRuntimeProvider::new().provider()
        );
    }

    /// A Runtime with no declared source routes to the bootstrap provider.
    #[test]
    fn a_runtime_with_no_source_selects_the_bootstrap_provider() {
        let graph = bootstrap_graph();
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(definition);
        assert!(matches!(provider, SelectedProvider::Bootstrap(_)));
        assert_eq!(provider.provider(), &fixture_name("bootstrap"));

        let realization = provider
            .realize(&authority(&provider, &graph))
            .expect("bootstrap never refuses");
        assert!(matches!(realization, SelectedRealization::Bootstrap(_)));
        assert_eq!(realization.identity().strength(), RealizationStrength::Weak);
        assert!(
            realization.userspace().is_empty(),
            "the bootstrap realization projects no userspace of its own"
        );
        assert!(
            !provider.available(&realization),
            "bootstrap is never reused"
        );
    }

    /// A Runtime declaring an OCI source routes to the OCI adapter, which
    /// truthfully refuses today rather than silently falling back to the
    /// host.
    #[test]
    fn a_runtime_with_an_oci_source_selects_the_oci_provider_and_it_refuses() {
        let graph = oci_graph();
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(definition);
        assert!(matches!(provider, SelectedProvider::Oci(_)));
        assert_eq!(provider.provider(), &fixture_name("oci"));

        let refusal = provider
            .realize(&authority(&provider, &graph))
            .expect_err("O1's adapter is a truthful skeleton");
        assert_eq!(refusal.code(), &fixture_name(OCI_PROVIDER_UNIMPLEMENTED));
        assert_eq!(
            refusal
                .provenance()
                .get(&fixture_name("provider"))
                .map(ToString::to_string),
            Some("oci".to_owned())
        );
    }

    /// The OCI provider is never handed a realization it produced itself —
    /// it never produces one — so `available` answers `false` for it
    /// unconditionally, even asked about a Bootstrap realization no real
    /// caller would ever offer it.
    #[test]
    fn available_is_total_across_mismatched_branches() {
        let graph = bootstrap_graph();
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let bootstrap_provider = select_provider(definition);
        let bootstrap_realization = bootstrap_provider
            .realize(&authority(&bootstrap_provider, &graph))
            .expect("bootstrap never refuses");

        let oci_graph = oci_graph();
        let oci_definition = oci_graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let oci_provider = select_provider(oci_definition);

        assert!(!oci_provider.available(&bootstrap_realization));
    }
}
