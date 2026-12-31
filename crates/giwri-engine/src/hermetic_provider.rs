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
//! # A second ecosystem, and what it cost
//!
//! Milestone 2.3 N1 added a second member to `RuntimeSource` and routed it at
//! a provider that named itself truthfully and refused, because N0 had not yet
//! measured what an adapter could stand on. N2 replaces that refusal with
//! [`NixRuntimeProvider`], and the claim O1 made about this routing — that a
//! second ecosystem would cost the generic path one arm and nothing else — is
//! now measured rather than asserted: [`select_provider`] gained one match
//! arm, [`SelectedProvider`] and [`SelectedRealization`] gained one member
//! each, and no generic executor type learned a Nix concept.
//!
//! The two adapters are deliberately not symmetrical, because their
//! ecosystems are not. The OCI adapter links its tooling as libraries, owns a
//! blob cache, and hands back one root filesystem. The Nix adapter composes
//! two ordinary processes, owns no cache — Nix's store is already the
//! content-addressed one — and hands back an output path plus the closure Nix
//! states for it. That the generic boundary accepted both without widening is
//! the whole of what M2.3 is for.
//!
//! With both authored tags now adapted, there is no such thing in this build
//! as a declared provider nothing can realize, so the refusing provider N1
//! held is gone rather than kept as scaffolding. A third tag would bring its
//! own back, as N1's did.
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
use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_blob_cache::BlobCache;
use crate::hermetic_resolution::{ResolvedUserspace, SOURCELESS, Unrealized, client, realize};
use crate::hermetic_store_expression::{EXPRESSION_LAYOUT, NixpkgsPin, archive_url, render};
use crate::hermetic_store_resolution::{
    Evaluated, INPUT_UNWRITABLE, NIX_CONFIGURATION_DIRECTORY, NIX_STORE_DIRECTORY, PIN_DIVERGENT,
    PIN_MALFORMED, RealizedEnvironment, Realizing, SOURCELESS as NIX_SOURCELESS, UNFETCHABLE,
    UNRECORDABLE, begin as begin_realizing, rerun_options, shell_word,
};
use crate::hermetic_store_tooling::{HostNix, NixTooling};
use crate::name_acquisition::{HostMutations, Mutations, acquire, vacate};
use crate::provider_history::ProviderHistory;
use crate::runtime_realization::{
    EnvironmentContribution, PROVIDER_TEXT_LIMIT, ProviderAuthority, ProviderFacts,
    ProviderRefusal, ProviderText, RealizationIdentity, RuntimeProvider, RuntimeRealization,
    UserspaceProjection,
};
use giwri_domain::{ContentDigest, render_bare_hex};
use giwri_grammar::{
    Name, NixInstallable, NixPackageSet, NixRuntimeSource, NixpkgsRevision, OciDigest,
    OciReference, RuntimeDefinition, RuntimeSource,
};
use giwri_threshold::anchored_walk::Exchanged;
use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::secrets::RegistryAuth;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The provider's own name for what it realizes.
pub(crate) const REALIZATION_CLASS: &str = "oci-rootfs";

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

// clone-accepted: trait-getter boilerplate over the realization facts; one struct per provider keeps OCI's held manifest and Nix's closure beside their own accessor set, and a shared facts struct with one impl would put a provider's identity behind a field of a field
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
    /// How this provider speaks to registries. The client itself is built
    /// when a registry is about to be asked, so a machine that cannot build
    /// one is refused there, with a reason.
    protocol: ClientProtocol,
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
    pub(crate) fn under(cache_root: EnginePrivateLocation) -> Self {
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
    pub(crate) fn plainly_under(cache_root: EnginePrivateLocation) -> Self {
        Self::speaking(cache_root, ClientProtocol::Http, RegistryAuth::Anonymous)
    }

    /// As [`Self::plainly_under`], authenticating every resolution with
    /// `username`/`password` — the O6 seam that measures where a registry
    /// credential can and cannot reach, over the real hermetic registry
    /// fixture rather than a mock of this adapter's own call shape.
    #[cfg(test)]
    pub(crate) fn plainly_under_authenticated(
        cache_root: EnginePrivateLocation,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self::speaking(
            cache_root,
            ClientProtocol::Http,
            RegistryAuth::Basic(username.into(), password.into()),
        )
    }

    fn speaking(
        cache_root: EnginePrivateLocation,
        protocol: ClientProtocol,
        credentials: RegistryAuth,
    ) -> Self {
        // A materialized realization becomes a sandbox projection source, and
        // every path crossing the sandbox boundary must be absolute. The
        // operator is allowed to name the project root relatively —
        // `--project` defaults to the current directory — and that spelling is
        // resolved here, where the location enters the provider, rather than
        // surviving into a boundary refusal whose frozen detail code cannot
        // explain it.
        // Only the claimed root is made absolute. The engine-composed remainder
        // is already a sequence of ordinary names by construction, and joining
        // it back on here would collapse the split the anchoring depends on.
        let cache_root = cache_root.rooted_absolutely();
        Self {
            provider: canonical("oci"),
            cache: BlobCache::open(cache_root),
            protocol,
            credentials,
        }
    }
}

impl fmt::Debug for OciRuntimeProvider {
    /// Written out because a registry credential must never be printed,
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
                    "oci",
                    SOURCELESS,
                    &[(
                        "detail",
                        "the pinned Runtime declares no OCI source".to_owned(),
                    )],
                ));
            }
        };

        client(ClientConfig {
            protocol: self.protocol.clone(),
            ..ClientConfig::default()
        })
        .and_then(|client| {
            realize(
                shared_runtime(),
                &client,
                &self.cache,
                &source,
                &self.credentials,
            )
        })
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

/// The provider's own name for what a Nix realization is.
///
/// Deliberately not "rootfs" and not "image": a realized Nix environment is
/// one output path plus the closure Nix states for it, and calling it a root
/// filesystem is exactly the mistake M2.3 exists to expose.
pub(crate) const NIX_REALIZATION_CLASS: &str = "nix-environment";

/// One executable environment Nix realized, held on this executor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixRealization {
    class: Name,
    identity: RealizationIdentity,
    userspace: Vec<UserspaceProjection>,
    environment: Vec<EnvironmentContribution>,
    platform: ProviderFacts,
    provenance: ProviderFacts,
    /// What [`NixRuntimeProvider::available`] asks the filesystem about, and
    /// the text the strong identity above carries.
    output: PathBuf,
    /// Every member of the runtime closure Nix stated, in Nix's order. It is
    /// what [`Self::userspace`] projects — settled decision 2 binds each
    /// member read-only at its native absolute path — and it is executor-local
    /// physical detail that `RealizationFacts` cannot see: the durable result
    /// records the closure's size and never its members.
    closure: Vec<PathBuf>,
    /// The preserved expression Nix evaluated, when GIWRI rendered one.
    given: Option<ContentDigest>,
}

impl NixRealization {
    /// What `realized` realizes, described in the vocabulary a durable result
    /// records.
    ///
    /// The identity is the realized output store path, and settled decision 4
    /// says that is the whole of the strong identity: N0 measured one locked
    /// installable realizing to a byte-identical output path in two
    /// independent stores, so it names content rather than a place. No closure
    /// fingerprint is invented here for a consumer that does not exist.
    fn of(
        source: &[(&str, String)],
        given: Option<ContentDigest>,
        realized: RealizedEnvironment,
    ) -> Self {
        let mut provenance = source.to_vec();
        provenance.extend([
            // Explanatory, never identity, and a count rather than the
            // members: where this executor holds them is not history.
            ("closure-count", realized.closure.len().to_string()),
            // Nix's own statement of which Nix answered, verbatim. The key
            // names the *version*, beside the origin key naming where that
            // Nix was found: a durable vocabulary says what each fact is.
            ("realization-tool-version", realized.version.clone()),
            // How the tooling was located, so a result says which Nix
            // answered without carrying a host-local path into history.
            ("realization-tool-origin", realized.origin.to_owned()),
            // What the build boundary rested on, stated rather than
            // assumed. GIWRI forces the setting on the command line, which
            // settles it wherever the client is the builder; where a daemon
            // is, the client cannot settle it at all, so the installation's
            // own configuration was read and found not to disable it. A
            // result that could claim neither never became a result — see
            // `crate::hermetic_store_resolution`'s attestation.
            (
                "realization-build-isolation",
                "forced by this engine; system configuration attested not to disable it".to_owned(),
            ),
        ]);
        Self {
            class: canonical(NIX_REALIZATION_CLASS),
            identity: RealizationIdentity::Strong(stated_text(
                &realized.output.display().to_string(),
            )),
            // Settled decision 2, and the whole of N3's physical answer: one
            // read-only projection per closure member, each at the exact
            // absolute path Nix named it by, because that is the path every
            // binary in the closure was built to look for its neighbours at.
            // Never one bind of the store — that would carry every unrelated
            // package on this executor into every Waking, which is the ambient
            // host state this milestone exists to expose rather than inherit.
            // The store directory itself is therefore not a projection at all;
            // the sandbox creates the intermediate `/nix/store` as an
            // engine-owned skeleton so the members' paths resolve, and grants
            // no write authority over it.
            userspace: projected(&realized.closure),
            // N4: what this provider contributes to a payload's environment.
            environment: contributed_environment(&realized.output),
            // Settled decision 3: Nix's own statement, verbatim. Not `uname`,
            // not a target triple this engine assembled, and never absent —
            // a realization whose platform nothing states is one nothing can
            // explain.
            platform: facts(&[("system", realized.system.clone())]),
            provenance: facts(&provenance),
            output: realized.output,
            closure: realized.closure,
            given,
        }
    }

    /// The closure members, as Nix stated them. [`Self::userspace`] is this
    /// set, projected read-only at these exact absolute paths; nothing here is
    /// reachable from any durable record.
    #[cfg(test)]
    pub(crate) fn closure(&self) -> &[PathBuf] {
        &self.closure
    }
}

/// Where nixpkgs' `cacert` puts its bundle, relative to an output.
const CA_BUNDLE: &str = "etc/ssl/certs/ca-bundle.crt";

/// The whole of what a Nix realization contributes to a payload's
/// environment, read off the realized output's own tree.
///
/// N4: `PATH` into the output's own `bin`. N0's V1 source restriction is what
/// makes that statable rather than a guess — a Nix Runtime source names an
/// *executable environment*, so `bin` is Nix's own answer to where this
/// realization's executables are. Every dependency stays at the native store
/// path its neighbours were built to find it at and is reached by the loader,
/// never by a search path GIWRI assembled; manufacturing an FHS tree, or
/// naming any other member here, would be the guessing §9 forbids.
///
/// And, when the output carries [`CA_BUNDLE`] — nixpkgs' own `cacert`
/// convention, which `NIX_SSL_CERT_FILE` exists to point at — both
/// `NIX_SSL_CERT_FILE` and `SSL_CERT_FILE` at that path (owner decision
/// 2026-12-04: a missing trust store fails as a mysterious network error,
/// not as the configuration gap it is). It is the output's own path, as
/// `bin` is: a package set's `buildEnv` links the output's `etc` into the
/// `cacert` member, which is projected at its own path, so the output's path
/// resolves inside the sandbox without this naming that member. It is the
/// realization's trust store, never the host's. An output without the bundle
/// contributes `PATH` alone.
///
/// Everything here composes *beneath* the Runtime's authored `env`, so an
/// author who states any of these names wins.
fn contributed_environment(output: &Path) -> Vec<EnvironmentContribution> {
    let mut environment = vec![EnvironmentContribution::new(
        "PATH",
        output.join("bin").display().to_string(),
    )];
    let bundle = output.join(CA_BUNDLE);
    // Followed through links on purpose: `buildEnv` makes the bundle a link
    // into the `cacert` member, and a link that resolves to no file is no
    // bundle a payload could read.
    if bundle.is_file() {
        let bundle = bundle.display().to_string();
        environment.extend([
            EnvironmentContribution::new("NIX_SSL_CERT_FILE", bundle.clone()),
            EnvironmentContribution::new("SSL_CERT_FILE", bundle),
        ]);
    }
    environment
}

/// One read-only projection per distinct closure member, at its own path.
///
/// Source and target are the same path, which is the point rather than a
/// simplification: a store path *is* an absolute location, and moving one
/// would break every reference the closure's own binaries carry.
///
/// Distinct because `nix-store --query --requisites` states a set and GIWRI
/// projects a set. Nix's answer does not repeat a path, so the deduplication
/// is not a shape being accommodated: it is the one misreading of that answer
/// that would otherwise surface as a sandbox refusing to launch, long after
/// the provider operation was recorded as a success.
fn projected(closure: &[PathBuf]) -> Vec<UserspaceProjection> {
    // A closure is commonly hundreds of members, so what has been seen is a
    // set rather than a scan of what has been kept: the order below is still
    // Nix's own, and the first mention of a member is the one projected.
    let mut seen: BTreeSet<&Path> = BTreeSet::new();
    let mut projections: Vec<UserspaceProjection> = Vec::with_capacity(closure.len());
    for member in closure {
        if seen.insert(member.as_path()) {
            projections.push(
                UserspaceProjection::new(member.clone(), member.clone())
                    .expect("a Nix store path is absolute"),
            );
        }
    }
    projections
}

// clone-accepted: same getter set as OciRealization, kept per provider so each realization's own fields (here the Nix closure) stay next to what the trait exposes
impl RuntimeRealization for NixRealization {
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

    fn provider_input(&self) -> Option<ContentDigest> {
        self.given
    }
}

/// Where this adapter's engine-held garbage-collection roots live, beneath the
/// engine-private provider storage `select_provider` is given.
///
/// Named beside the OCI adapter's `blobs`/`roots` rather than inside them: the
/// two providers share a parent directory and nothing else, and what is kept
/// here is a link into a store this engine does not own.
pub(crate) const HELD_ROOTS: &str = "nix-held-roots";

/// Where a package-set source's rendered expressions are written for Nix to
/// evaluate, beside [`HELD_ROOTS`] beneath the same engine-private storage.
///
/// Cache and nothing else: every file here is rewritten from the preserved
/// object on every realization before Nix is handed it, so deleting the whole
/// directory loses nothing a result names.
pub(crate) const NIX_INPUTS: &str = "nix-inputs";

/// The Nix Runtime provider: an authored installable or package set in, an
/// exact realized output and its stated closure out, or a refusal that
/// explains itself.
///
/// It owns no cache. Nix's store *is* the cache, it is already
/// content-addressed, and a second GIWRI-owned copy of it would duplicate the
/// store, change physical identity, and give GIWRI ownership of package-store
/// mechanics it deliberately does not own (M2.3 §3).
///
/// What it does own is one link per realization. A store path no root names is
/// one the host's next collection may delete, so every realization is built
/// with `--out-link` into [`Self::roots`] and stays rooted until an operator
/// explicitly releases it — see `crate::hermetic_store_resolution`'s "what
/// holds the realization still" section, and
/// `crate::runtime_cache_reclamation` for what releasing one means. That is a
/// *root*, not a cache: nothing is copied, nothing is looked up here, and the
/// answer to reuse remains the store's.
#[derive(Debug)]
pub(crate) struct NixRuntimeProvider<'h> {
    provider: Name,
    tooling: Box<dyn NixTooling>,
    /// Where this host's Nix keeps realized outputs. A stated constant for an
    /// ordinary installation, and injectable so the realization contract can
    /// be measured on a host that has no Nix at all.
    store: PathBuf,
    /// Engine-private storage for this adapter's held roots. Never the
    /// author's checkout, which is what `--no-link` was originally chosen to
    /// keep clean, and never inside the store.
    roots: EnginePrivateLocation,
    /// Engine-private storage for rendered expressions, beside the roots.
    inputs: EnginePrivateLocation,
    /// Where this host states the configuration a build daemon obeys. A stated
    /// constant for an ordinary installation, and injectable so the isolation
    /// attestation is measured on a scripted directory rather than on whatever
    /// the machine running the tests happens to carry.
    configuration: PathBuf,
    /// The root of the project the realization is for, which every Nix
    /// invocation runs in: an authored relative installable is relative to it,
    /// as every other authored project path is.
    project_root: PathBuf,
    /// The history this provider's results are recorded into: where a package
    /// set's rendered expression is preserved, and where its nixpkgs pin is
    /// read back from.
    history: ProviderHistory<'h>,
}

impl<'h> NixRuntimeProvider<'h> {
    /// The provider composing the Nix this host has installed, holding its
    /// roots beneath the engine-private provider storage at `provider_root`,
    /// resolving a relative installable against `project_root`, and recording
    /// into `history`.
    pub(crate) fn under(
        provider_root: &EnginePrivateLocation,
        project_root: &Path,
        history: ProviderHistory<'h>,
    ) -> Self {
        Self::composing(
            Box::new(HostNix::of_this_process()),
            PathBuf::from(NIX_STORE_DIRECTORY),
            provider_root.join(HELD_ROOTS),
            PathBuf::from(NIX_CONFIGURATION_DIRECTORY),
            project_root.to_path_buf(),
            history,
        )
    }

    /// The provider composing `tooling` over the store at `store`, holding its
    /// roots at `roots` and writing rendered expressions beside them.
    ///
    /// The seam is the process boundary and nothing higher: every argument
    /// vector is still the one `crate::hermetic_store_resolution` builds, so a
    /// test substituting the transport still measures GIWRI's own command
    /// surface rather than a mock's opinion of it.
    pub(crate) fn composing(
        tooling: Box<dyn NixTooling>,
        store: PathBuf,
        roots: EnginePrivateLocation,
        configuration: PathBuf,
        project_root: PathBuf,
        history: ProviderHistory<'h>,
    ) -> Self {
        Self {
            provider: canonical(NIX_PROVIDER),
            tooling,
            store,
            inputs: roots.enclosing().join(NIX_INPUTS),
            roots,
            configuration,
            project_root,
            history,
        }
    }

    /// Everything every realization begins with, keyed by the durable
    /// operation that authorized it.
    fn begin(&self, authority: &ProviderAuthority<'_>) -> Result<Realizing<'_>, Unrealized> {
        // The held root is keyed by the durable operation that authorized this
        // realization, so a replay of the same operation rewrites one link
        // while a second authoritative operation gets its own — never
        // displacing a root some earlier result still stands on.
        begin_realizing(
            self.tooling.as_ref(),
            &self.store,
            &self.roots,
            &self.configuration,
            &authority.resolution().to_string(),
            &self.project_root,
        )
    }

    /// Realizes an authored installable, carried exactly as authored.
    fn realize_installable(
        &self,
        authority: &ProviderAuthority<'_>,
        installable: &str,
    ) -> Result<NixRealization, ProviderRefusal> {
        let source = [("source", installable.to_owned())];
        self.begin(authority)
            .and_then(|realizing| realizing.build(Evaluated::Installable(installable)))
            .map(|realized| NixRealization::of(&source, None, realized))
            .map_err(|unrealized| nix_refusal(&unrealized, &source, None))
    }

    /// Realizes a package set: pin, render, preserve, write, then build — in
    /// that order, so what Nix evaluates is exactly the bytes the result
    /// names, and the result can name them whichever way it ends.
    fn realize_package_set(
        &self,
        authority: &ProviderAuthority<'_>,
        set: &NixPackageSet,
    ) -> Result<NixRealization, ProviderRefusal> {
        let revision = set.nixpkgs();
        let mut stated = vec![("nixpkgs-rev", revision.as_str().to_owned())];
        let recorded = self
            .recorded_pin(revision)
            .map_err(|unrealized| nix_refusal(&unrealized, &stated, None))?;
        let realizing = self
            .begin(authority)
            .map_err(|unrealized| nix_refusal(&unrealized, &stated, None))?;
        let (pin, origin) = match recorded {
            Some(pin) => (pin, "recorded"),
            None => (
                fetched_pin(&realizing, revision)
                    .map_err(|unrealized| nix_refusal(&unrealized, &stated, None))?,
                "fetched",
            ),
        };
        stated.push(("nixpkgs-sha256", pin.as_str().to_owned()));
        stated.push(("nixpkgs-sha256-origin", origin.to_owned()));
        stated.push(("package-count", set.packages().len().to_string()));
        stated.push(("expression-layout", EXPRESSION_LAYOUT.to_string()));

        let rendered = render(set, &pin);
        let given = self
            .history
            .preserve(rendered.as_bytes())
            .map_err(|error| {
                nix_refusal(
                    &Unrealized::new(
                        UNRECORDABLE,
                        format!("the rendered expression could not be preserved: {error}"),
                    ),
                    &stated,
                    None,
                )
            })?;
        let (path, spelled) = self
            .write_input(given, rendered.as_bytes())
            .map_err(|unrealized| nix_refusal(&unrealized, &stated, Some(given)))?;
        realizing
            .build(Evaluated::File {
                path: &path,
                spelled: &spelled,
            })
            .map(|realized| NixRealization::of(&stated, Some(given), realized))
            .map_err(|unrealized| nix_refusal(&unrealized, &stated, Some(given)))
    }

    /// The one pin authorized, successful results of this provider recorded
    /// for `revision`, under any definition — or none, when none did.
    ///
    /// # Errors
    ///
    /// [`PIN_MALFORMED`] when a recorded pin is not one GIWRI can render,
    /// [`PIN_DIVERGENT`] when two or more different ones were recorded, and
    /// [`UNRECORDABLE`] when the history could not be read.
    fn recorded_pin(&self, revision: &NixpkgsRevision) -> Result<Option<NixpkgsPin>, Unrealized> {
        let recorded = self
            .history
            .recorded(self.provider.as_str(), "nixpkgs-rev", revision.as_str())
            .map_err(|error| {
                Unrealized::new(
                    UNRECORDABLE,
                    format!(
                        "the recorded pins for this nixpkgs revision could not be read: {error}"
                    ),
                )
            })?;
        let pin_fact = canonical("nixpkgs-sha256");
        let mut pins: BTreeMap<NixpkgsPin, Vec<String>> = BTreeMap::new();
        for result in &recorded {
            let pin = result
                .provenance()
                .get(&pin_fact)
                .and_then(|pin| NixpkgsPin::parse(pin.as_str()))
                .ok_or_else(|| {
                    Unrealized::new(
                        PIN_MALFORMED,
                        format!(
                            "result {} recorded no nixpkgs pin GIWRI can render for this revision; \
                             merged-in history is checked exactly as a fresh pin is",
                            result.result()
                        ),
                    )
                })?;
            pins.entry(pin)
                .or_default()
                .push(result.result().to_string());
        }
        if pins.len() > 1 {
            let mut pieces: Vec<(String, String)> = vec![(
                "detail".to_owned(),
                "earlier results recorded different nixpkgs pins for this revision, and GIWRI does \
                 not choose between them; change 'nixpkgs' to another revision to resolve"
                    .to_owned(),
            )];
            // One fact per pin, each naming the first result that recorded it
            // and how many more agree, for the first few pins; the rest are
            // counted. Bounded however many results, and however many pins.
            for (ordinal, (pin, results)) in pins.iter().take(DIVERGENT_PINS_STATED).enumerate() {
                let others = match results.len() - 1 {
                    0 => String::new(),
                    more => format!(" and {more} more"),
                };
                pieces.push((
                    format!("divergent-pin-{}", ordinal + 1),
                    format!("{} recorded by {}{others}", pin.as_str(), results[0]),
                ));
            }
            if let Some(unstated) = pins
                .len()
                .checked_sub(DIVERGENT_PINS_STATED)
                .filter(|n| *n > 0)
            {
                pieces.push((
                    "divergent-pins-unstated".to_owned(),
                    format!(
                        "{unstated} more pins, each recorded by results this refusal does not name"
                    ),
                ));
            }
            return Err(Unrealized::stating(PIN_DIVERGENT, pieces));
        }
        Ok(pins.into_keys().next())
    }

    /// Writes `bytes` — the object `given` names — where Nix is handed it, and
    /// says how Nix and an operator each name the file.
    ///
    /// Rewritten on every realization, through a temporary name and an atomic
    /// exchange, so the file Nix evaluates holds exactly the bytes in memory
    /// that were just preserved: nothing already standing at the name is
    /// trusted, whatever it holds.
    fn write_input(
        &self,
        given: ContentDigest,
        bytes: &[u8],
    ) -> Result<(PathBuf, String), Unrealized> {
        // The location as the project root names it, never the descriptor
        // path the engine reached it through, which means nothing to anyone
        // reading the refusal later.
        let lexical = self.inputs.path();
        let logical = lexical
            .strip_prefix(&self.project_root)
            .unwrap_or(Path::new(NIX_INPUTS));
        let unwritable = |error: &dyn fmt::Display| {
            Unrealized::new(
                INPUT_UNWRITABLE,
                format!(
                    "{} is not a place this engine can write a rendered expression: {error}",
                    logical.display()
                ),
            )
        };
        let name = input_name(given);
        let path = place(&self.inputs, &name, bytes, &HostMutations)
            .map_err(|error| unwritable(&error))?;
        Ok((path, logical.join(&name).display().to_string()))
    }
}

/// The file name a preserved input is written under: its content identity.
fn input_name(given: ContentDigest) -> String {
    format!("{}.nix", render_bare_hex(given.bytes()))
}

/// Writes `bytes` as `name` beneath `location`, replacing whatever stood
/// there, and says how a separately executed program names the file.
///
/// The bytes are staged under a private name first, so a reader never sees a
/// half-written file. A free name is then taken with one no-replace rename. A
/// taken one is exchanged for the staged file in one step, so the name is never
/// empty: Wakings that start together place one input at once, and each finds a
/// whole file whoever placed it. Where the filesystem has no exchange, the
/// occupant is moved aside through [`crate::name_acquisition`] first. Nothing
/// already at the name is trusted, whatever it holds, and no filesystem lets it
/// survive.
fn place(
    location: &EnginePrivateLocation,
    name: &str,
    bytes: &[u8],
    ops: &dyn Mutations,
) -> std::io::Result<PathBuf> {
    let anchored = location.create()?;
    let directory = anchored.proven()?;
    let private = |suffix: &str| {
        format!(
            "{name}.{}.{}.{suffix}",
            std::process::id(),
            STAGED.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )
    };
    let (staged, displaced) = (private("staged"), private("displaced"));
    let (staged, displaced, contested) = (
        OsStr::new(&staged),
        OsStr::new(&displaced),
        OsStr::new(name),
    );
    directory
        .create_file(staged, bytes, 0o644)
        .map_err(std::io::Error::other)?;
    let renamed = ops.rename(directory, staged, contested);
    if renamed
        .as_ref()
        .is_err_and(|error| error.kind() == std::io::ErrorKind::AlreadyExists)
    {
        match ops.exchange(directory, staged, contested)? {
            Exchanged::Performed => ops.remove(directory, staged, false)?,
            Exchanged::Unsupported => {
                let acquired = acquire(directory, contested, displaced, ops)?;
                vacate(directory, contested, acquired, ops)?;
                ops.rename(directory, staged, contested)?;
                ops.remove(directory, displaced, false)?;
            }
        }
    } else {
        renamed?;
    }
    Ok(anchored.exported_path()?.join(name))
}

/// How many divergent pins a refusal names one by one before counting the
/// rest, so the refusal stays bounded however many histories disagree.
pub(crate) const DIVERGENT_PINS_STATED: usize = 4;

/// The Nix provider's name, as every result of it records.
const NIX_PROVIDER: &str = "nix";

/// A command an operator can run, from the project root, to put a Nix
/// refusal back in front of Nix — and, first, the input that refusal names,
/// re-materialized from the content store where GIWRI wrote it.
///
/// It is not GIWRI's exact invocation: the operator's shell finds `nix` on
/// `PATH` and passes its own environment, and `--no-link` stands where the
/// engine's held root was. What it does carry is GIWRI's own options and the
/// same evaluated thing.
///
/// The command is composed from GIWRI's own typed options, never from the
/// recorded text, which is history a merge may have brought in. The recorded
/// pieces are only checked against it: `None` when `provider` is not the Nix
/// provider, when the refusal is not one stated in rerunnable pieces, when
/// the recorded invocation is not the one GIWRI states for that evaluated
/// thing, when an installable is one GIWRI's grammar refuses, or when the
/// pieces and the named input disagree about where the input lives.
///
/// The input is rewritten even when a file already stands at its name, for
/// the reason the provider rewrites it: nothing there is trusted.
///
/// # Errors
///
/// Returns the storage or filesystem failure that kept the input from being
/// re-materialized. A rerun without its input would evaluate nothing GIWRI
/// evaluated.
pub fn provider_rerun<P: giwri_store::PhysicalObjectStore>(
    content: &giwri_store::ContentStore<P>,
    anchored: &crate::ProjectAnchor,
    provider: &str,
    refusal: &ProviderRefusal,
) -> Result<Option<String>, String> {
    let stated = |piece: &str| refusal.provenance().get(&canonical(piece));
    let (Some(recorded), Some(installable)) = (stated("invocation"), stated("installable")) else {
        return Ok(None);
    };
    let installable = installable.as_str();
    let logical = crate::runtime_cache_reclamation::provider_cache_root(Path::new(""))
        .join(NIX_INPUTS)
        .path();
    let evaluated = match refusal.provider_input() {
        Some(given) if Path::new(installable) == logical.join(input_name(given)) => {
            Evaluated::File {
                path: Path::new(installable),
                spelled: installable,
            }
        }
        None if NixInstallable::parse(installable).is_ok() => Evaluated::Installable(installable),
        Some(_) | None => return Ok(None),
    };
    let invocation = rerun_options(evaluated);
    if provider != NIX_PROVIDER || recorded.as_str() != invocation {
        return Ok(None);
    }
    if let Some(given) = refusal.provider_input() {
        let bytes = content
            .load(&given)
            .map_err(|error| format!("the input {given} could not be read back: {error}"))?;
        let location = crate::runtime_cache_reclamation::provider_cache_root_anchored(anchored)
            .join(NIX_INPUTS);
        place(&location, &input_name(given), &bytes, &HostMutations).map_err(|error| {
            format!(
                "the input could not be re-materialized beneath {}: {error}",
                logical.display()
            )
        })?;
    }
    Ok(Some(format!(
        "cd {} && {invocation} {}",
        shell_word(&anchored.path().display().to_string()),
        shell_word(installable)
    )))
}

/// Distinguishes one process's concurrent staged writes from each other.
static STAGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A fresh pin for `revision`, asked of the installation `realizing` located.
fn fetched_pin(
    realizing: &Realizing<'_>,
    revision: &NixpkgsRevision,
) -> Result<NixpkgsPin, Unrealized> {
    let line = realizing.prefetched(revision)?;
    NixpkgsPin::parse(&line).ok_or_else(|| {
        Unrealized::new(
            UNFETCHABLE,
            format!(
                "`nix-prefetch-url` printed one line for {} that is not a sha256 GIWRI can \
                 render, and it is refused rather than parsed",
                archive_url(revision)
            ),
        )
    })
}

/// The durable refusal one unrealized Nix realization becomes: the provider,
/// what was being realized, and either the refusal's own pieces or its detail.
fn nix_refusal(
    unrealized: &Unrealized,
    source: &[(&str, String)],
    given: Option<ContentDigest>,
) -> ProviderRefusal {
    let mut stated = source.to_vec();
    if unrealized.pieces().is_empty() {
        stated.push(("detail", unrealized.detail().to_owned()));
    } else {
        stated.extend(
            unrealized
                .pieces()
                .iter()
                .map(|(piece, value)| (piece.as_str(), value.clone())),
        );
    }
    let refusal = refusal("nix", unrealized.code(), &stated);
    match given {
        Some(given) => refusal.given(given),
        None => refusal,
    }
}

impl RuntimeProvider for NixRuntimeProvider<'_> {
    type Realization = NixRealization;

    fn provider(&self) -> &Name {
        &self.provider
    }

    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal> {
        // The pinned definition, read from the authority. Reaching this line
        // at all required that authority, which required the durable
        // `RuntimeResolution`: no evaluation, substitution, or build can
        // precede it.
        match &authority.runtime().definition().source {
            Some(RuntimeSource::Nix(NixRuntimeSource::Installable(installable))) => {
                self.realize_installable(authority, installable.as_str())
            }
            Some(RuntimeSource::Nix(NixRuntimeSource::PackageSet(set))) => {
                self.realize_package_set(authority, set)
            }
            Some(RuntimeSource::Oci(_)) | None => Err(refusal(
                "nix",
                NIX_SOURCELESS,
                &[(
                    "detail",
                    "the pinned Runtime declares no Nix source".to_owned(),
                )],
            )),
        }
    }

    fn available(&self, realization: &Self::Realization) -> bool {
        // The whole of the local-reuse question: is the output this
        // realization names still in the store. A `false` answer sends the
        // next Waking through a new authoritative operation constrained by the
        // pinned definition — never by this realization.
        realization.output.is_dir()
    }
}

/// The durable refusal one unrealized reference becomes.
fn refused(source: &OciReference, unrealized: &Unrealized) -> ProviderRefusal {
    refusal(
        "oci",
        unrealized.code(),
        &[
            ("source", source.to_string()),
            ("detail", unrealized.detail().to_owned()),
        ],
    )
}

fn refusal(provider: &str, code: &str, provenance: &[(&str, String)]) -> ProviderRefusal {
    let mut stated: Vec<(&str, String)> = vec![("provider", provider.to_owned())];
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

/// Every provider the executor may route a Waking's provider work through.
///
/// [`select_provider`] is the one place that reads a Runtime definition's
/// declared source to decide which; every other generic executor path only
/// ever needs to know it obtained *a* [`RuntimeProvider`], never which one.
#[derive(Debug)]
pub(crate) enum SelectedProvider<'h, H: HostObservation = AmbientHost> {
    Bootstrap(BootstrapProvider<H>),
    Oci(OciRuntimeProvider),
    Nix(NixRuntimeProvider<'h>),
}

/// The realization either provider in [`SelectedProvider`] hands back.
#[derive(Debug)]
pub(crate) enum SelectedRealization {
    Bootstrap(BootstrapRealization),
    Oci(OciRealization),
    Nix(NixRealization),
}

impl RuntimeRealization for SelectedRealization {
    fn class(&self) -> &Name {
        match self {
            Self::Bootstrap(realization) => realization.class(),
            Self::Oci(realization) => realization.class(),
            Self::Nix(realization) => realization.class(),
        }
    }

    fn identity(&self) -> &RealizationIdentity {
        match self {
            Self::Bootstrap(realization) => realization.identity(),
            Self::Oci(realization) => realization.identity(),
            Self::Nix(realization) => realization.identity(),
        }
    }

    fn userspace(&self) -> &[UserspaceProjection] {
        match self {
            Self::Bootstrap(realization) => realization.userspace(),
            Self::Oci(realization) => realization.userspace(),
            Self::Nix(realization) => realization.userspace(),
        }
    }

    fn environment(&self) -> &[EnvironmentContribution] {
        match self {
            Self::Bootstrap(realization) => realization.environment(),
            Self::Oci(realization) => realization.environment(),
            Self::Nix(realization) => realization.environment(),
        }
    }

    fn platform(&self) -> &ProviderFacts {
        match self {
            Self::Bootstrap(realization) => realization.platform(),
            Self::Oci(realization) => realization.platform(),
            Self::Nix(realization) => realization.platform(),
        }
    }

    fn provenance(&self) -> &ProviderFacts {
        match self {
            Self::Bootstrap(realization) => realization.provenance(),
            Self::Oci(realization) => realization.provenance(),
            Self::Nix(realization) => realization.provenance(),
        }
    }

    fn provider_input(&self) -> Option<ContentDigest> {
        match self {
            Self::Bootstrap(realization) => realization.provider_input(),
            Self::Oci(realization) => realization.provider_input(),
            Self::Nix(realization) => realization.provider_input(),
        }
    }
}

impl<H: HostObservation> RuntimeProvider for SelectedProvider<'_, H> {
    type Realization = SelectedRealization;

    fn provider(&self) -> &Name {
        match self {
            Self::Bootstrap(provider) => provider.provider(),
            Self::Oci(provider) => provider.provider(),
            Self::Nix(provider) => provider.provider(),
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
            Self::Nix(provider) => provider.realize(authority).map(SelectedRealization::Nix),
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
            (Self::Nix(provider), SelectedRealization::Nix(realization)) => {
                provider.available(realization)
            }
            _ => false,
        }
    }
}

/// Chooses the provider `definition` must be realized through: the bootstrap
/// provider when it declares no source, the OCI adapter when it names an OCI
/// reference (caching beneath `cache_root`), and the Nix adapter when it names
/// a Nix source.
///
/// `cache_root` is the OCI adapter's, and the asymmetry is the point: the Nix
/// adapter owns no cache, because Nix's store already is one. `history` is
/// what the executor records into; only the Nix adapter asks anything of it,
/// and only for a package set.
///
/// This is the one place generic executor routing touches a provider
/// ecosystem's name, and it touches only the tag `RuntimeSource` carries.
pub(crate) fn select_provider<'h>(
    definition: &RuntimeDefinition,
    cache_root: &EnginePrivateLocation,
    project_root: &Path,
    history: ProviderHistory<'h>,
) -> SelectedProvider<'h> {
    match &definition.source {
        None => SelectedProvider::Bootstrap(BootstrapProvider::new()),
        Some(RuntimeSource::Oci(_)) => {
            SelectedProvider::Oci(OciRuntimeProvider::under(cache_root.clone()))
        }
        Some(RuntimeSource::Nix(_)) => {
            SelectedProvider::Nix(NixRuntimeProvider::under(cache_root, project_root, history))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::runtime_fixture::name as fixture_name;
    use crate::runtime_realization::RealizationStrength;
    use crate::runtime_resolution::{ResolutionRequest, record_runtime_resolution};
    use giwri_domain::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    };
    use giwri_grammar::ConsumerRitualDocument;
    use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
    use giwri_store::AssumedDurable;
    use giwri_store::{ContentStore, MemoryObjectStore, MemoryRecordRegistry};

    /// A filesystem with no atomic exchange.
    struct NoExchange;

    impl crate::name_acquisition::Mutations for NoExchange {
        fn exchange(
            &self,
            _directory: &giwri_threshold::anchored_walk::Directory,
            _a: &OsStr,
            _b: &OsStr,
        ) -> std::io::Result<giwri_threshold::anchored_walk::Exchanged> {
            Ok(giwri_threshold::anchored_walk::Exchanged::Unsupported)
        }
    }

    /// Two Wakings that start together and share one package set place the same
    /// input at once. Every one succeeds, and no reader ever finds the name
    /// empty or holding anything but the input.
    #[test]
    fn an_input_placed_by_many_at_once_is_always_whole() {
        let project = tempfile::tempdir().expect("a project");
        let location = EnginePrivateLocation::beneath(project.path(), "inputs");
        let bytes = b"the same expression";
        for stale in [None, Some("stale")] {
            if let Some(stale) = stale {
                std::fs::write(location.path().join("x.nix"), stale).expect("a stale input");
            }
            let start = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for _ in 0..8 {
                    scope.spawn(|| {
                        start.wait();
                        for _ in 0..200 {
                            let placed = place(&location, "x.nix", bytes, &HostMutations)
                                .expect("a concurrent placement succeeds");
                            assert_eq!(std::fs::read(placed).expect("the input"), bytes);
                        }
                    });
                }
            });
            assert_eq!(
                std::fs::read_dir(location.path())
                    .expect("the inputs")
                    .count(),
                1,
                "nothing is left staged"
            );
        }
    }

    /// Whatever stands at an input's name is replaced, on a filesystem with
    /// an atomic exchange and on one without: a stale file never survives to
    /// be evaluated, and no staged or displaced name is left behind.
    #[test]
    fn a_stale_input_is_replaced_with_or_without_an_atomic_exchange() {
        let mutations: [&dyn crate::name_acquisition::Mutations; 2] =
            [&crate::name_acquisition::HostMutations, &NoExchange];
        for ops in mutations {
            let root = tempfile::tempdir().expect("a root");
            let location = EnginePrivateLocation::beneath(root.path(), "inputs");
            std::fs::create_dir_all(location.path()).expect("a directory");
            std::fs::write(location.path().join("x.nix"), "stale").expect("a stale file");

            let placed = place(&location, "x.nix", b"fresh", ops).expect("placed");
            assert_eq!(std::fs::read(&placed).expect("readable"), b"fresh");
            assert_eq!(
                std::fs::read(location.path().join("x.nix")).expect("readable"),
                b"fresh"
            );
            let left: Vec<_> = std::fs::read_dir(location.path())
                .expect("listable")
                .map(|entry| entry.expect("an entry").file_name())
                .collect();
            assert_eq!(left, [std::ffi::OsString::from("x.nix")]);
        }
    }

    pub(crate) fn graph(text: &str) -> ValidatedConsumerRitual {
        let document = ConsumerRitualDocument::parse(text)
            .expect("the fixture parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(document).expect("the fixture validates")
    }

    pub(crate) fn bootstrap_graph() -> ValidatedConsumerRitual {
        graph(concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n"
        ))
    }

    pub(crate) fn sourced_graph(source: &str) -> ValidatedConsumerRitual {
        graph(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n\
             runtime.local = {{ source = {{ oci = \"{source}\" }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
    }

    pub(crate) fn nix_sourced_graph(installable: &str) -> ValidatedConsumerRitual {
        graph(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n\
             runtime.local = {{ source = {{ nix = \"{installable}\" }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
    }

    /// The revision every package-set specimen pins: the one Step 0 measured.
    pub(crate) const NIXPKGS_REVISION: &str = "478c8314389ef60a6286b825d8ab363ab62f73bd";

    pub(crate) fn package_set_graph(packages: &[&str]) -> ValidatedConsumerRitual {
        let listed = packages
            .iter()
            .map(|package| format!("\"{package}\""))
            .collect::<Vec<_>>()
            .join(", ");
        graph(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n\
             runtime.local = {{ source = {{ nix = {{ nixpkgs = \"{NIXPKGS_REVISION}\", \
             packages = [{listed}] }} }} }}\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n\
             [ritual.summon.only]\ncommand = [\"make\"]\n",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
    }

    /// The durable authority a provider cannot be asked for anything without.
    pub(crate) fn authority<'g, V: RuntimeProvider>(
        provider: &V,
        graph: &'g ValidatedConsumerRitual,
    ) -> ProviderAuthority<'g> {
        authority_for(provider, graph, &fixture_name("only"))
    }

    /// The same authority, for a graph declaring more than one Summon.
    pub(crate) fn authority_for<'g, V: RuntimeProvider>(
        provider: &V,
        graph: &'g ValidatedConsumerRitual,
        summon: &Name,
    ) -> ProviderAuthority<'g> {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let request = ResolutionRequest::new(
            effective_runtime(graph.ritual(), summon).expect("declared Summon"),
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
        let provider = select_provider(
            definition,
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        assert!(matches!(provider, SelectedProvider::Bootstrap(_)));
        assert_eq!(provider.provider(), &fixture_name("bootstrap"));

        let realization = provider
            .realize(&authority(&provider, &graph))
            .expect("bootstrap never refuses");
        assert!(matches!(realization, SelectedRealization::Bootstrap(_)));
        assert_eq!(realization.identity().strength(), RealizationStrength::Weak);
        assert_eq!(realization.userspace(), []);
        assert_eq!(realization.environment(), []);
        assert!(realization.platform().is_empty());
        assert!(!realization.provenance().is_empty());
        assert_eq!(realization.provider_input(), None);
        assert_ne!(realization.class().as_str(), "");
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
        let provider = select_provider(
            definition,
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        assert!(matches!(provider, SelectedProvider::Oci(_)));
        assert_eq!(provider.provider(), &fixture_name("oci"));
        assert!(format!("{provider:?}").contains("OciRuntimeProvider"));
    }

    /// A Runtime declaring a Nix source routes to the Nix adapter, which is
    /// the provider that names that ecosystem. It must never reach the
    /// bootstrap provider: a Waking on ambient host userspace under a record
    /// pinning a hermetic Runtime is the one wrong answer available here.
    ///
    /// The development host this suite runs on has no Nix, so the routed
    /// provider refuses — and refusing because no Nix is installed is exactly
    /// the truthful answer, stated in the adapter's own vocabulary and naming
    /// the paths it probed.
    #[test]
    fn a_runtime_with_a_nix_source_selects_the_nix_provider() {
        let root = temporary_root();
        let graph = nix_sourced_graph("./runtime#offline");
        let definition = graph
            .runtime(&fixture_name("only"))
            .expect("declared Summon");
        let provider = select_provider(
            definition,
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        assert!(matches!(provider, SelectedProvider::Nix(_)));
        assert_eq!(
            provider.provider(),
            &fixture_name("nix"),
            "the provider names the ecosystem the author declared"
        );
        assert!(format!("{provider:?}").contains("NixRuntimeProvider"));
    }

    /// Routing never sends a Runtime declaring another ecosystem to the Nix
    /// adapter, so the adapter refuses rather than inventing an installable
    /// nobody authored.
    #[test]
    fn the_nix_adapter_refuses_a_runtime_that_declares_no_nix_source() {
        let graph = sourced_graph("example.test/base:v1");
        let root = tempfile::tempdir().expect("a temporary engine root");
        let provider = NixRuntimeProvider::under(
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );

        let refusal = provider
            .realize(&authority(&provider, &graph))
            .expect_err("there is no Nix source to realize");
        assert_eq!(refusal.code(), &fixture_name(NIX_SOURCELESS));
        assert_eq!(
            refusal
                .provenance()
                .get(&fixture_name("provider"))
                .map(ToString::to_string),
            Some("nix".to_owned())
        );
    }

    /// Every provider answers `false` about a realization it did not produce.
    /// So the next Waking goes through a new authoritative operation rather
    /// than inheriting a userspace another provider obtained.
    #[test]
    fn a_provider_holds_no_realization_another_produced() {
        let root = temporary_root();
        let host = bootstrap_graph();
        let bootstrap = select_provider(
            host.runtime(&fixture_name("only"))
                .expect("declared Summon"),
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        let realization = bootstrap
            .realize(&authority(&bootstrap, &host))
            .expect("bootstrap never refuses");

        let declared = nix_sourced_graph("./runtime#offline");
        let nix = select_provider(
            declared
                .runtime(&fixture_name("only"))
                .expect("declared Summon"),
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        assert!(!nix.available(&realization));
    }

    /// Routing never sends a sourceless Runtime to the OCI adapter, so the
    /// adapter refuses rather than inventing a reference nobody authored.
    #[test]
    fn the_oci_adapter_refuses_a_runtime_that_declares_no_source() {
        let root = temporary_root();
        let graph = bootstrap_graph();
        let provider = OciRuntimeProvider::under(EnginePrivateLocation::named(root.path()));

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
        let bootstrap = select_provider(
            definition,
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
        );
        let realization = bootstrap
            .realize(&authority(&bootstrap, &graph))
            .expect("bootstrap never refuses");

        let sourced = sourced_graph("example.test/base:v1");
        let oci = select_provider(
            sourced
                .runtime(&fixture_name("only"))
                .expect("declared Summon"),
            &EnginePrivateLocation::named(root.path()),
            root.path(),
            crate::provider_history::ProviderHistory::detached(),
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
        let provider = OciRuntimeProvider::under(EnginePrivateLocation::named(".giwri/runtime"));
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
            Some(&RuntimeSource::Oci(giwri_grammar::OciRuntimeSource::new(
                source.clone()
            ))),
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
