//! Where a Waking's `RuntimeProvider` comes from, and the OCI adapter itself.
//!
//! `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` O1 landed the
//! authored grammar for a Runtime's declared `source` and the routing below;
//! O2 replaces what that routing pointed at. Where the adapter used to refuse
//! truthfully because nothing had chosen the tooling yet, it now resolves,
//! acquires, verifies, and materializes through
//! [`crate::hermetic_resolution`].
//!
//! # This is the one region allowed to know "OCI"
//!
//! `crate::runtime_realization`'s architecture test scans this crate's own
//! sources for identifiers naming one provider ecosystem's physical model —
//! `oci`, `image`, `layer`, `manifest`, `rootfs`, and friends — and refuses to
//! let any of them reach the generic executor or Waking lifecycle. This module
//! and the four beside it — the resolution path, the cache it owns, the
//! registry its tests run against, and those tests — are the scan's deliberate
//! exemption, held in one explicit allowlist that is itself checked: selecting
//! *which* provider answers a declared `source`,
//! and then speaking that ecosystem's protocol, is inherently ecosystem-aware,
//! and confining that awareness is the whole of what the exemption costs.
//! [`select_provider`] returns the provider-neutral [`SelectedProvider`], and
//! nothing about OCI crosses back out — neither `SelectedProvider` nor
//! [`SelectedRealization`] says which ecosystem answered.
//!
//! # A second tag with no adapter behind it yet
//!
//! Milestone 2.3 N1 adds a second member to `RuntimeSource`, so routing now
//! reads two tags rather than one — and the claim O1 made about that routing,
//! that a second ecosystem would cost the generic path one arm and nothing
//! else, is now measured rather than asserted. The Nix adapter itself is N2's
//! work and is gated on evidence N0 has not produced yet, so the arm N1 adds
//! routes to [`SelectedProvider::Unadapted`]: a provider that names itself
//! truthfully and refuses, exactly as this module's OCI arm did between O1 and
//! O2. What it must never do is fall back to the bootstrap provider, because
//! that would run a Waking on ambient host userspace while its durable record
//! said a Nix Runtime was pinned.
//!
//! # Synchronous over an async client, with one runtime
//!
//! [`RuntimeProvider::realize`] is synchronous and `oci-client` is async, so
//! the adapter drives the async work with `block_on`. The runtime is a
//! process-wide [`OnceLock`] rather than one built per call: the spike named
//! this as a real constraint to state rather than discover
//! (`agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md` §8.1), because a
//! runtime per `realize` would spawn a thread pool for every Waking.
//!
//! # Credentials are unreachable from anything durable
//!
//! Registry authentication is a per-call value `oci-client` takes and this
//! adapter owns. It never becomes process environment, a file, a command
//! argument, or a member of any type the resolution path returns — and
//! `RealizationFacts::of` reads only class, identity, platform, and
//! provenance, all of which are built here from resolved digests and tool
//! versions. So a registry credential cannot reach a durable record or a
//! payload surface by construction rather than by care. O2 authenticates
//! anonymously; O6 supplies the engine-private store, and the only line that
//! changes is the `RegistryAuth` construction. Reading an ambient host
//! credential file — `~/.docker/config.json`, by way of `docker_credential` —
//! is forbidden, and no such dependency exists in this workspace.

use crate::bootstrap_runtime::{
    AmbientHost, BootstrapProvider, BootstrapRealization, HostObservation,
};
use crate::hermetic_blob_cache::BlobCache;
use crate::hermetic_resolution::{ResolvedUserspace, SOURCELESS, Unrealized, realize};
use crate::runtime_realization::{
    EnvironmentContribution, PROVIDER_TEXT_LIMIT, ProviderAuthority, ProviderFacts,
    ProviderRefusal, ProviderText, RealizationIdentity, RuntimeProvider, RuntimeRealization,
    UserspaceProjection,
};
use giwri_definition::{Name, OciDigest, OciReference, RuntimeDefinition, RuntimeSource};
use oci_client::Client;
use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::secrets::RegistryAuth;
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The provider's own name for what it realizes.
const REALIZATION_CLASS: &str = "oci-rootfs";

/// The tooling this adapter composes, recorded on every successful result so a
/// realization can be explained by the versions that produced it.
const DISTRIBUTION_TOOL: &str = "oci-client 0.17";
const APPLICATION_TOOL: &str = "ocirender 0.2.2";

/// The one runtime every OCI provider operation in this process is driven on.
fn shared_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME
        .get_or_init(|| tokio::runtime::Runtime::new().expect("a tokio runtime for provider work"))
}

/// One executable userspace obtained from a registry, held on this executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OciRealization {
    class: Name,
    identity: RealizationIdentity,
    userspace: Vec<UserspaceProjection>,
    environment: Vec<EnvironmentContribution>,
    platform: ProviderFacts,
    provenance: ProviderFacts,
    /// What [`OciRuntimeProvider::available`] asks the cache about. Not
    /// durable identity — the identity above already carries this digest —
    /// but the key the local tree is named by.
    held: OciDigest,
}

impl OciRealization {
    /// What `obtained` realizes, described in the vocabulary a durable result
    /// records.
    ///
    /// The identity is the platform **manifest** digest and never the index
    /// digest: two Wakings that resolved one index on different architectures
    /// did not obtain the same userspace, and an identity that equated them
    /// would be the engine upgrading a claim the provider never made.
    fn of(source: &OciReference, obtained: ResolvedUserspace) -> Self {
        let mut provenance = vec![
            ("source", source.to_string()),
            ("config-digest", obtained.config.to_string()),
            ("layer-count", obtained.layers.to_string()),
            ("distribution-tool", DISTRIBUTION_TOOL.to_owned()),
            ("application-tool", APPLICATION_TOOL.to_owned()),
            // What was read from `config.Env`, truthfully — never what was
            // read from `Entrypoint`/`Cmd`/`Volumes`/`WorkingDir`/`User`,
            // because nothing in this module reads any of those five at all
            // (module doc, and O4's narrow metadata policy).
            ("image-env-count", obtained.environment.len().to_string()),
        ];
        if let Some(index) = &obtained.index {
            // Retained, and deliberately here rather than in the identity:
            // provenance is never consulted for equivalence.
            provenance.push(("resolved-index-digest", index.to_string()));
        }
        if obtained.environment_malformed > 0 {
            // A count only — the malformed text itself is never carried into
            // a durable fact, so a broken line is never mistaken for one this
            // provider honoured.
            provenance.push((
                "image-env-malformed-count",
                obtained.environment_malformed.to_string(),
            ));
        }

        Self {
            class: canonical(REALIZATION_CLASS),
            identity: RealizationIdentity::Strong(stated_text(obtained.manifest.as_str())),
            // Executor-local, and unreachable from `RealizationFacts`: the
            // whole tree, at the root the realized process sees.
            userspace: vec![
                UserspaceProjection::new(obtained.root, PathBuf::from("/"))
                    .expect("the process root is an absolute path"),
            ],
            // O4's whole environment contribution: the image's own `Env`
            // entries are live execution values, not durable provider prose.
            // Preserve them byte-for-byte as Rust strings here; the process
            // launch boundary, not history encoding, decides whether the host
            // can represent a particular name/value. Authored Runtime env still
            // wins a name collision during effective-environment composition.
            environment: obtained
                .environment
                .iter()
                .map(|(name, value)| EnvironmentContribution::new(name.clone(), value.clone()))
                .collect(),
            platform: facts(&[
                ("os", obtained.operating_system),
                ("architecture", obtained.architecture),
            ]),
            provenance: facts(&provenance),
            held: obtained.manifest,
        }
    }
}

impl RuntimeRealization for OciRealization {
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

/// The OCI Runtime provider: an authored reference in, an exact immutable
/// realization out, or a refusal that explains itself.
pub(crate) struct OciRuntimeProvider {
    provider: Name,
    cache: BlobCache,
    client: Client,
    /// The engine-private registry credential this provider authenticates
    /// with. Anonymous for every ordinary construction; O6 is the one seam
    /// that supplies anything else, and it does so only in tests — a
    /// production credential store is M3's concern, not this adapter's.
    /// This is a per-call value `oci-client` takes, never retained anywhere
    /// a durable record or a payload could see it (module doc above).
    credentials: RegistryAuth,
}

impl OciRuntimeProvider {
    /// The provider caching beneath `cache_root` and speaking to registries
    /// over TLS, anonymously.
    pub(crate) fn under(cache_root: PathBuf) -> Self {
        Self::speaking(cache_root, ClientProtocol::Https, RegistryAuth::Anonymous)
    }

    /// The provider speaking `protocol`, with `credentials`.
    ///
    /// The protocol is stated rather than assumed so the hermetic local
    /// registry the tests run against — plain HTTP on the loopback interface —
    /// is reached by the *real* client, over the real distribution protocol,
    /// rather than by a mock of this adapter.
    /// The provider caching beneath `cache_root` and speaking plain HTTP,
    /// which is how the tests reach the hermetic loopback registry.
    #[cfg(test)]
    pub(crate) fn plainly_under(cache_root: PathBuf) -> Self {
        Self::speaking(cache_root, ClientProtocol::Http, RegistryAuth::Anonymous)
    }

    /// As [`Self::plainly_under`], authenticating every resolution with
    /// `username`/`password` — the O6 seam that measures where a registry
    /// credential can and cannot reach, over the real hermetic registry
    /// fixture rather than a mock of this adapter's own call shape.
    #[cfg(test)]
    pub(crate) fn plainly_under_authenticated(
        cache_root: PathBuf,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self::speaking(
            cache_root,
            ClientProtocol::Http,
            RegistryAuth::Basic(username.into(), password.into()),
        )
    }

    fn speaking(cache_root: PathBuf, protocol: ClientProtocol, credentials: RegistryAuth) -> Self {
        // A materialized realization becomes a sandbox projection source, and
        // every path crossing the sandbox boundary must be absolute. The
        // operator is allowed to name the project root relatively —
        // `--project` defaults to the current directory — and that spelling is
        // resolved here, where the location enters the provider, rather than
        // surviving into a boundary refusal whose frozen detail code cannot
        // explain it.
        let cache_root = std::path::absolute(&cache_root).unwrap_or(cache_root);
        Self {
            provider: canonical("oci"),
            cache: BlobCache::open(cache_root),
            // Infallible: no proxy and no extra certificates are configured,
            // which are the only settings whose construction can fail.
            client: Client::new(ClientConfig {
                protocol,
                ..ClientConfig::default()
            }),
            credentials,
        }
    }
}

impl fmt::Debug for OciRuntimeProvider {
    /// Written out because `oci_client::Client` states nothing about itself,
    /// and a provider that could not be printed would make every value
    /// carrying one unprintable.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OciRuntimeProvider")
            .field("provider", &self.provider)
            .field("cache", &self.cache)
            .finish_non_exhaustive()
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
        // The pinned definition, read from the authority rather than from an
        // author-facing name whose meaning may since have moved. Reaching this
        // line at all required that authority, which required the durable
        // `RuntimeResolution`: no registry or tool call can precede it.
        let source = match &authority.runtime().definition().source {
            Some(RuntimeSource::Oci(source)) => source.reference().clone(),
            // Routing never sends a Runtime this adapter cannot read here —
            // neither a sourceless one nor another provider's — so this is
            // totality rather than an expected path, and refusing is the
            // honest answer: a provider that invented a reference would be
            // realizing something nobody authored.
            Some(RuntimeSource::Nix(_)) | None => {
                return Err(refusal(
                    SOURCELESS,
                    &[(
                        "detail",
                        "the pinned Runtime declares no OCI source".to_owned(),
                    )],
                ));
            }
        };

        realize(
            shared_runtime(),
            &self.client,
            &self.cache,
            &source,
            &self.credentials,
        )
        .map(|obtained| OciRealization::of(&source, obtained))
        .map_err(|unrealized| refused(&source, &unrealized))
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        // The whole of the local-reuse question: is the tree this realization
        // names still here. A `false` answer sends the next Waking through a
        // new authoritative operation constrained by the pinned definition —
        // which is exactly how a mutable tag may truthfully resolve to
        // something else, and an immutable one must refuse.
        self.cache.materialized(&realization.held)
    }
}

/// The durable refusal one unrealized reference becomes.
fn refused(source: &OciReference, unrealized: &Unrealized) -> ProviderRefusal {
    refusal(
        unrealized.code(),
        &[
            ("source", source.to_string()),
            ("detail", unrealized.detail().to_owned()),
        ],
    )
}

fn refusal(code: &str, provenance: &[(&str, String)]) -> ProviderRefusal {
    let mut stated: Vec<(&str, String)> = vec![("provider", "oci".to_owned())];
    stated.extend_from_slice(provenance);
    ProviderRefusal::new(canonical(code), facts(&stated))
}

/// The facts `stated`, keyed by name.
fn facts(stated: &[(&str, String)]) -> ProviderFacts {
    ProviderFacts::stating(
        stated
            .iter()
            .map(|(fact, value)| (canonical(fact), stated_text(value))),
    )
}

/// A name this module wrote itself, which is therefore canonical.
fn canonical(name: &str) -> Name {
    Name::new(name).expect("this module states only canonical names")
}

/// `value` as something a durable record can carry.
///
/// Total on purpose. Digests, references, and platform names are already
/// bounded and printable, but the *detail* of a refusal is whatever the
/// composed tooling said — and a multi-line transport error must become a
/// readable fact rather than either a lost one or an unbounded one. So control
/// characters become spaces, length is bounded, and a value that said nothing
/// at all says so.
fn stated_text(value: &str) -> ProviderText {
    let flattened: String = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(PROVIDER_TEXT_LIMIT)
        .collect();
    let trimmed = flattened.trim();
    ProviderText::new(if trimmed.is_empty() {
        "(unstated)"
    } else {
        trimmed
    })
    .expect("a flattened, bounded, non-empty value is statable")
}

/// The declared provider is one this build's authored surface admits and this
/// build has no adapter for.
///
/// Deliberately not ecosystem-named: it is a fact about which adapters this
/// build ships, not about Nix, and the refusal states the declared provider as
/// a fact rather than encoding it in the code.
const UNADAPTED: &str = "runtime_provider_unadapted";

/// Every provider the executor may route a Waking's provider work through.
///
/// [`select_provider`] is the one place that reads a Runtime definition's
/// declared source to decide which; every other generic executor path only
/// ever needs to know it obtained *a* [`RuntimeProvider`], never which one.
#[derive(Debug)]
pub(crate) enum SelectedProvider<H: HostObservation = AmbientHost> {
    Bootstrap(BootstrapProvider<H>),
    Oci(OciRuntimeProvider),
    /// A declared provider this build admits on the authored surface and
    /// cannot realize, holding the provider's own name so its refusal can say
    /// which one it was. It realizes nothing, so it contributes no member to
    /// [`SelectedRealization`].
    Unadapted(Name),
}

/// The realization either provider in [`SelectedProvider`] hands back.
#[derive(Debug)]
pub(crate) enum SelectedRealization {
    Bootstrap(BootstrapRealization),
    Oci(OciRealization),
}

impl RuntimeRealization for SelectedRealization {
    fn class(&self) -> &Name {
        match self {
            Self::Bootstrap(realization) => realization.class(),
            Self::Oci(realization) => realization.class(),
        }
    }

    fn identity(&self) -> &RealizationIdentity {
        match self {
            Self::Bootstrap(realization) => realization.identity(),
            Self::Oci(realization) => realization.identity(),
        }
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        match self {
            Self::Bootstrap(realization) => realization.userspace(),
            Self::Oci(realization) => realization.userspace(),
        }
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        match self {
            Self::Bootstrap(realization) => realization.environment(),
            Self::Oci(realization) => realization.environment(),
        }
    }

    fn platform(&self) -> &ProviderFacts {
        match self {
            Self::Bootstrap(realization) => realization.platform(),
            Self::Oci(realization) => realization.platform(),
        }
    }

    fn provenance(&self) -> &ProviderFacts {
        match self {
            Self::Bootstrap(realization) => realization.provenance(),
            Self::Oci(realization) => realization.provenance(),
        }
    }
}

impl<H: HostObservation> RuntimeProvider for SelectedProvider<H> {
    type Realization = SelectedRealization;

    fn provider(&self) -> &Name {
        match self {
            Self::Bootstrap(provider) => provider.provider(),
            Self::Oci(provider) => provider.provider(),
            Self::Unadapted(provider) => provider,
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
            Self::Oci(provider) => provider.realize(authority).map(SelectedRealization::Oci),
            // The one thing an unadapted provider must not do is realize
            // something else. A durable failed result naming the declared
            // provider is a truthful answer; a bootstrap realization under a
            // record that pins another provider would not be.
            Self::Unadapted(provider) => Err(ProviderRefusal::new(
                canonical(UNADAPTED),
                facts(&[
                    ("provider", provider.as_str().to_owned()),
                    (
                        "detail",
                        "this build admits the declared provider on the authored surface and \
                         ships no adapter that can realize it"
                            .to_owned(),
                    ),
                ]),
            )),
        }
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        // A provider is only ever asked about a realization it produced
        // itself, and answering `false` about any other is the honest total
        // answer: "not available" never violates anything this method
        // promises, and it sends the caller through a new authoritative
        // operation rather than into a mismatched tree.
        match (self, realization) {
            (Self::Bootstrap(provider), SelectedRealization::Bootstrap(realization)) => {
                provider.available(realization)
            }
            (Self::Oci(provider), SelectedRealization::Oci(realization)) => {
                provider.available(realization)
            }
            _ => false,
        }
    }
}

/// Chooses the provider `definition` must be realized through: the bootstrap
/// provider when it declares no source, the OCI adapter when it names an OCI
/// reference (caching beneath `cache_root`), and a refusing provider when it
/// names one this build has no adapter for.
///
/// This is the one place generic executor routing touches a provider
/// ecosystem's name, and it touches only the tag `RuntimeSource` carries.
pub(crate) fn select_provider(
    definition: &RuntimeDefinition,
    cache_root: &std::path::Path,
) -> SelectedProvider {
    match &definition.source {
        None => SelectedProvider::Bootstrap(BootstrapProvider::new()),
        Some(RuntimeSource::Oci(_)) => {
            SelectedProvider::Oci(OciRuntimeProvider::under(cache_root.to_path_buf()))
        }
        Some(RuntimeSource::Nix(_)) => SelectedProvider::Unadapted(canonical("nix")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runtime_fixture::name as fixture_name;
    use crate::runtime_realization::RealizationStrength;
    use crate::runtime_resolution::{ResolutionRequest, record_runtime_resolution};
    use giwri_core::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    };
    use giwri_definition::{RitualDocument, ValidatedRitual, effective_runtime};
    use giwri_store::AssumedDurable;
    use giwri_store::{ContentStore, MemoryObjectStore, MemoryRecordRegistry};

    pub(crate) fn graph(text: &str) -> ValidatedRitual {
        let document = RitualDocument::parse(text)
            .expect("the fixture parses")
            .ritual;
        ValidatedRitual::validate(document).expect("the fixture validates")
    }

    pub(crate) fn bootstrap_graph() -> ValidatedRitual {
        graph(
            "giwri_schema = \"0.2.4\"\n[ritual]\nruntime.local.capabilities = []\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
        )
    }

    pub(crate) fn sourced_graph(source: &str) -> ValidatedRitual {
        graph(&format!(
            "giwri_schema = \"0.2.4\"\n[ritual]\n\
             runtime.local = {{ source = {{ oci = \"{source}\" }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n"
        ))
    }

    pub(crate) fn nix_sourced_graph(installable: &str) -> ValidatedRitual {
        graph(&format!(
            "giwri_schema = \"0.2.4\"\n[ritual]\n\
             runtime.local = {{ source = {{ nix = \"{installable}\" }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n"
        ))
    }

    /// The durable authority a provider cannot be asked for anything without.
    pub(crate) fn authority<'g, V: RuntimeProvider>(
        provider: &V,
        graph: &'g ValidatedRitual,
    ) -> ProviderAuthority<'g> {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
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

    fn temporary_root() -> tempfile::TempDir {
        tempfile::tempdir().expect("a temporary directory")
    }

    /// A Runtime with no declared source routes to the bootstrap provider.
    #[test]
    fn a_runtime_with_no_source_selects_the_bootstrap_provider() {
        let root = temporary_root();
        let graph = bootstrap_graph();
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(definition, root.path());
        assert!(matches!(provider, SelectedProvider::Bootstrap(_)));
        assert_eq!(provider.provider(), &fixture_name("bootstrap"));

        let realization = provider
            .realize(&authority(&provider, &graph))
            .expect("bootstrap never refuses");
        assert!(matches!(realization, SelectedRealization::Bootstrap(_)));
        assert_eq!(realization.identity().strength(), RealizationStrength::Weak);
        assert!(realization.userspace().is_empty());
        assert!(realization.environment().is_empty());
        assert!(realization.platform().is_empty());
        assert!(!realization.provenance().is_empty());
        assert!(!realization.class().as_str().is_empty());
        assert!(
            !provider.available(&realization),
            "bootstrap is never reused"
        );
    }

    /// A Runtime declaring an OCI source routes to the OCI adapter.
    #[test]
    fn a_runtime_with_an_oci_source_selects_the_oci_provider() {
        let root = temporary_root();
        let graph = sourced_graph("example.test/base:v1");
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(definition, root.path());
        assert!(matches!(provider, SelectedProvider::Oci(_)));
        assert_eq!(provider.provider(), &fixture_name("oci"));
        assert!(format!("{provider:?}").contains("OciRuntimeProvider"));
    }

    /// A Runtime declaring a provider this build has no adapter for routes to
    /// a provider that says so and refuses. It must not reach the bootstrap
    /// provider: a Waking on ambient host userspace under a record pinning a
    /// hermetic Runtime is the one wrong answer available here.
    #[test]
    fn a_runtime_declaring_an_unadapted_provider_refuses_rather_than_falling_back() {
        let root = temporary_root();
        let graph = nix_sourced_graph("./runtime#offline");
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(definition, root.path());
        assert!(matches!(provider, SelectedProvider::Unadapted(_)));
        assert_eq!(
            provider.provider(),
            &fixture_name("nix"),
            "the refusal names the provider the author declared"
        );
        assert!(format!("{provider:?}").contains("Unadapted"));

        let refusal = provider
            .realize(&authority(&provider, &graph))
            .expect_err("no adapter can realize it");
        assert_eq!(refusal.code(), &fixture_name(UNADAPTED));
        assert_eq!(
            refusal
                .provenance()
                .get(&fixture_name("provider"))
                .map(ToString::to_string),
            Some("nix".to_owned()),
        );
        assert!(
            refusal
                .provenance()
                .get(&fixture_name("detail"))
                .is_some_and(|detail| detail.as_str().contains("no adapter")),
            "the refusal explains itself rather than only naming a code"
        );
    }

    /// Every provider answers `false` about a realization it did not produce,
    /// and one that produces none answers `false` about all of them. So the
    /// next Waking goes through a new authoritative operation rather than
    /// inheriting a tree another provider obtained.
    #[test]
    fn an_unadapted_provider_holds_no_realization_to_reuse() {
        let root = temporary_root();
        let host = bootstrap_graph();
        let bootstrap = select_provider(
            host.runtime(&fixture_name("only"))
                .expect("declared Summon"),
            root.path(),
        );
        let realization = bootstrap
            .realize(&authority(&bootstrap, &host))
            .expect("bootstrap never refuses");

        let declared = nix_sourced_graph("./runtime#offline");
        let unadapted = select_provider(
            declared
                .runtime(&fixture_name("only"))
                .expect("declared Summon"),
            root.path(),
        );
        assert!(!unadapted.available(&realization));
    }

    /// Routing never sends a sourceless Runtime to the OCI adapter, so the
    /// adapter refuses rather than inventing a reference nobody authored.
    #[test]
    fn the_oci_adapter_refuses_a_runtime_that_declares_no_source() {
        let root = temporary_root();
        let graph = bootstrap_graph();
        let provider = OciRuntimeProvider::under(root.path().to_path_buf());

        let refusal = provider
            .realize(&authority(&provider, &graph))
            .expect_err("there is nothing to realize");
        assert_eq!(refusal.code(), &fixture_name(SOURCELESS));
        assert_eq!(
            refusal
                .provenance()
                .get(&fixture_name("provider"))
                .map(ToString::to_string),
            Some("oci".to_owned())
        );
    }

    /// A provider is never asked about a realization it did not produce, and
    /// answering `false` is the honest total answer when one is offered.
    #[test]
    fn availability_is_total_across_mismatched_branches() {
        let root = temporary_root();
        let graph = bootstrap_graph();
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let bootstrap = select_provider(definition, root.path());
        let realization = bootstrap
            .realize(&authority(&bootstrap, &graph))
            .expect("bootstrap never refuses");

        let sourced = sourced_graph("example.test/base:v1");
        let oci = select_provider(
            sourced
                .runtime(&fixture_name("only"))
                .expect("declared Summon"),
            root.path(),
        );
        assert!(!oci.available(&realization));
    }

    /// The operator may name the project root relatively — `--project`
    /// defaults to the current directory — but a materialized realization
    /// becomes a sandbox projection source, and the sandbox boundary refuses
    /// every relative path. First observed live: a default-project `awaken`
    /// of an OCI-sourced Runtime resolved, authorized, and then never
    /// spawned, because the projection source inherited the operator's
    /// relative spelling.
    #[test]
    fn a_relatively_named_cache_root_becomes_absolute_before_it_can_be_projected() {
        let provider = OciRuntimeProvider::under(PathBuf::from(".giwri/runtime"));
        assert!(
            provider
                .cache
                .root_filesystem(
                    &OciDigest::parse(
                        "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                    )
                    .expect("well-formed digest")
                )
                .is_absolute(),
            "every executor-local realization location must be spellable across the sandbox boundary"
        );
    }

    /// Whatever the composed tooling said becomes a readable, bounded fact —
    /// never a lost one, and never an unbounded one.
    #[test]
    fn any_provider_detail_becomes_a_statable_fact() {
        assert_eq!(stated_text("plain").as_str(), "plain");
        assert_eq!(
            stated_text("two\nlines\tand a tab").as_str(),
            "two lines and a tab",
            "a multi-line transport error is flattened, not discarded"
        );
        assert_eq!(
            stated_text(&"x".repeat(PROVIDER_TEXT_LIMIT + 100))
                .as_str()
                .chars()
                .count(),
            PROVIDER_TEXT_LIMIT
        );
        assert_eq!(
            stated_text("").as_str(),
            "(unstated)",
            "a value that said nothing says so, rather than failing to be recorded"
        );
        assert_eq!(stated_text("  \n ").as_str(), "(unstated)");
    }

    /// Image `Config.Env` is live execution input, not bounded durable provider
    /// prose. The adapter must preserve values exactly even when the durable
    /// fact encoder would normalize them.
    #[test]
    fn image_environment_is_preserved_exactly_for_execution() {
        let held = temporary_root();
        let graph = sourced_graph("example.test/base:v1");
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let source = OciReference::parse("example.test/base:v1").expect("the fixture parses");
        assert_eq!(
            definition.source.as_ref(),
            Some(&RuntimeSource::Oci(
                giwri_definition::OciRuntimeSource::new(source.clone())
            )),
            "the fixture declares exactly this OCI source"
        );
        let long = format!("  {}\n\t", "x".repeat(PROVIDER_TEXT_LIMIT + 100));
        let obtained = ResolvedUserspace {
            manifest: OciDigest::parse(
                "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            )
            .expect("manifest digest"),
            index: None,
            config: OciDigest::parse(
                "sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            )
            .expect("config digest"),
            layers: 1,
            operating_system: "linux".to_owned(),
            architecture: "amd64".to_owned(),
            environment: vec![
                ("LONG".to_owned(), long.clone()),
                ("EMPTY".to_owned(), String::new()),
            ],
            environment_malformed: 0,
            root: held.path().to_path_buf(),
        };

        let realization = OciRealization::of(&source, obtained);
        assert_eq!(realization.environment().len(), 2);
        assert_eq!(realization.environment()[0].name().as_str(), "LONG");
        assert_eq!(realization.environment()[0].value().as_str(), long);
        assert_eq!(realization.environment()[1].name().as_str(), "EMPTY");
        assert_eq!(realization.environment()[1].value().as_str(), "");
    }
}
