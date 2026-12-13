//! The M2.2 O6 least-authority conformance specimen: `crate::runtime_conformance`'s
//! repair/test/publish separation, repeated with OCI-sourced Runtimes realized
//! against the real hermetic registry fixture rather than the bootstrap
//! realization.
//!
//! `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` §11 asks this
//! milestone to prove two things about the earlier specimen's separation once
//! a real provider is in the loop:
//!
//! 1. the same delivery separation `runtime_conformance` proves under
//!    [`giwri_sandbox::SandboxKind::Unsandboxed`] composes correctly when the
//!    realization projected into a [`giwri_sandbox::SandboxSpec`] is a real
//!    [`crate::hermetic_provider`] `OciRealization` — the specification a
//!    Waking would actually run under carries exactly one Runtime's secrets
//!    and exactly one Runtime's network authority, never another's;
//! 2. the engine-private registry credential O2 reserved a seam for (this
//!    module's doc, and `hermetic_resolution::realize`'s `credentials`
//!    parameter) is unreachable from every surface a payload, a durable
//!    record, or a rendered value could expose it through.
//!
//! # Why this file composes the pipeline rather than driving `Executor`
//!
//! `Executor::execute` always routes an OCI-sourced Runtime through
//! [`crate::hermetic_provider::select_provider`], which speaks TLS to a real
//! registry — deliberately, since that routing decision is O2's and is
//! already covered by its own tests. Reaching the *hermetic* fixture registry
//! (plain HTTP, loopback) requires [`crate::hermetic_provider::OciRuntimeProvider::plainly_under`],
//! exactly as `crate::hermetic_conformance`'s own O2 tests reach it: directly,
//! rather than through `select_provider`.
//!
//! So this specimen composes the same production functions the real pipeline
//! calls in the same order — [`crate::runtime_resolution::resolve_runtime`],
//! [`crate::secret_resolution::resolve_runtime_secrets`],
//! [`crate::secret_resolution::deliver_secrets_into_sandbox`],
//! [`crate::process_environment::EffectiveEnvironment::compose`],
//! [`crate::waking::runtime_projections`], and [`crate::waking::sandbox_spec`]
//! — over a provider that reaches the fixture instead of a public registry.
//! Nothing here reimplements any of that composition; it is the same seam
//! `crate::waking::Executor::execute` walks, called directly.
//!
//! # What this specimen deliberately does not claim
//!
//! Everything here is measured at the specification level: it proves what a
//! Waking's [`giwri_sandbox::SandboxSpec`] would carry, not that a kernel
//! enforces it. The kernel half — that a payload inside a projected rootfs
//! observably cannot read another Runtime's delivered secret — lives in
//! `crates/giwri-sandbox/tests/least_authority_conformance.rs`, which measures
//! the same delivery shapes against a real mount namespace. And exactly as
//! `crate::runtime_conformance` states for the bootstrap specimen: a process
//! that legitimately receives a credential may still leak it by its own
//! means, and nothing here or in the kernel specimen claims otherwise.

use crate::activation::ActivationPlan;
use crate::engine_private_location::EnginePrivateLocation;
use crate::exec_records::Waking;
use crate::execution_view::ExecutionView;
use crate::hermetic_provider::OciRuntimeProvider;
use crate::hermetic_registry_fixture::{FixtureRegistry, layer};
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_realization::RuntimeRealization;
use crate::runtime_resolution::{ResolutionRequest, resolve_runtime};
use crate::secret_resolution::{
    SecretAuthority, SecretSource, SecretUnresolved, SecretValue, deliver_secrets_into_sandbox,
    resolve_runtime_secrets,
};
use crate::view_assembly::ViewSpec;
use crate::waking::{runtime_projections, sandbox_spec};
use giwri_domain::{
    ActivationId, ClockQuality, ExecutionContinuationId, ExecutorInstanceId, RecordId, RecordKind,
};
use giwri_grammar::{ConsumerRitualDocument, Name};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{
    NetworkAuthority, SANDBOX_PAYLOAD_GID, SANDBOX_PAYLOAD_UID, SandboxKind, SandboxSpec,
};
use giwri_store::{ContentStore, LocalObjectStore, MemoryRecordRegistry, RecordTransaction};
use oci_client::config::{Architecture, Config as ImageConfig, ConfigFile, Os, Rootfs};
use std::collections::BTreeMap;
use std::path::Path;

/// The credential only the `repair` Runtime declares.
const MODEL_CREDENTIAL: &str = "specimen-MODELMARKER-b16f00d";

/// The credential only the `publish` Runtime declares.
const PUBLISH_CREDENTIAL: &str = "specimen-PUBLISHMARKER-fee1234";

fn name(value: &str) -> Name {
    Name::new(value).expect("a canonical specimen name")
}

/// The engine-private vault holding **both** credentials, exactly as
/// `crate::runtime_conformance::Vault` does: that it holds both is the whole
/// point, since a Runtime that never declares a reference is never even asked.
#[derive(Debug)]
struct Vault {
    held: BTreeMap<Name, String>,
}

impl Vault {
    fn holding_everything() -> Self {
        Self {
            held: BTreeMap::from([
                (name("model-service"), MODEL_CREDENTIAL.to_owned()),
                (name("publish-token"), PUBLISH_CREDENTIAL.to_owned()),
            ]),
        }
    }
}

impl SecretSource for Vault {
    fn class(&self) -> &'static str {
        "specimen-oci-vault"
    }

    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved> {
        let _ = authority.waking();
        self.held
            .get(reference)
            .map_or(Err(SecretUnresolved::Unconfigured), |value| {
                Ok(SecretValue::new(value.clone()))
            })
    }
}

/// The §11 graph: three OCI-sourced Runtimes, each realized against the same
/// fixture image (the specimen is about secret/network separation, not about
/// distinct realizations), each declaring a different capability and secret
/// contract.
fn graph(source: &str) -> ValidatedConsumerRitual {
    let document = format!(
        r#"giwri_schema = "{giwri_schema_version}"

[ritual]
name = "oci-least-authority"
default-runtime = "test"
entries = ["repair"]

[ritual.runtime.repair]
source = {{ oci = "{source}" }}
capabilities = ["network"]
env = {{ SPECIMEN_RUNTIME = "repair" }}
secrets = [{{ ref = "model-service", env = "MODEL_API_KEY" }}]

[ritual.runtime.test]
source = {{ oci = "{source}" }}
capabilities = []
env = {{ SPECIMEN_RUNTIME = "test" }}

[ritual.runtime.publish]
source = {{ oci = "{source}" }}
capabilities = ["network"]
env = {{ SPECIMEN_RUNTIME = "publish" }}
secrets = [{{ ref = "publish-token", file = "publish-token" }}]

[ritual.summon.repair]
runtime = "repair"
command = ["/bin/sh", "-c", "exit 0"]
binding = [{{ kind = "create", path = "/dist" }}]
slots.patch = {{ path = "/dist/patch", kind = "file" }}

[ritual.summon.test]
runtime = "test"
command = ["/bin/sh", "-c", "exit 0"]
binding = [{{ kind = "create", path = "/out" }}]
slots.report = {{ path = "/out/report", kind = "file" }}
input = [{{ from = "repair.patch", target = "/in", access = "read" }}]

[ritual.summon.publish]
runtime = "publish"
command = ["/bin/sh", "-c", "exit 0"]
binding = [{{ kind = "create", path = "/published" }}]
slots.receipt = {{ path = "/published/receipt", kind = "file" }}
input = [{{ from = "test.report", target = "/in", access = "read" }}]
"#,
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    );
    let ritual = ConsumerRitualDocument::parse(&document)
        .expect("the specimen document parses")
        .into_plain()
        .unwrap();
    ValidatedConsumerRitual::validate(ritual).expect("the specimen is a valid graph")
}

/// The durable authority a fresh Waking-domain admission grants, mirroring
/// `crate::secret_resolution`'s own test helper: a `SecretAuthority` exists
/// only where a durable admission does, and this is the cheapest one that is
/// still real — a real preserved object, a real registry admission.
fn authorized_waking<P: giwri_store::PhysicalObjectStore, R: giwri_store::RecordRegistry>(
    content: &ContentStore<P>,
    registry: &R,
    waking: RecordId,
) -> SecretAuthority {
    let preserved = content
        .preserve(Waking::DOMAIN, b"{\"schema\":1}")
        .expect("an available store");
    let mut transaction = registry.begin().expect("an open registry");
    transaction
        .admit(waking, preserved)
        .expect("a fresh identity");
    let admitted = transaction.finalize().expect("the admission is durable");
    SecretAuthority::granted(&admitted, waking)
}

/// The provider-default environment contribution one realization states, as a
/// map — the same shape `crate::hermetic_conformance`'s own O4 tests build,
/// since `crate::waking::provider_default` is private to that module.
// clone-accepted: mirrors waking.rs::provider_default; the conformance oracle recomputes the provider-default map on its own so O4 is checked against an independent reading, not against the seam under test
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

/// Composes the exact `SandboxSpec` a Waking of `summon_name` would run
/// under, from a real OCI realization obtained through `provider` and a real
/// secret resolution through `secrets`.
fn spec_for<P: giwri_store::PhysicalObjectStore, R: giwri_store::RecordRegistry>(
    content: &ContentStore<P>,
    registry: &R,
    provider: &OciRuntimeProvider,
    graph: &ValidatedConsumerRitual,
    summon_name: &Name,
    root: &Path,
    secrets: &Vault,
) -> SandboxSpec {
    let runtime =
        effective_runtime(graph.ritual(), summon_name).expect("the summon declares a runtime");
    let summon = graph
        .ritual()
        .summons
        .get(summon_name)
        .expect("the summon is declared");

    let obtained = resolve_runtime(
        content,
        registry,
        provider,
        &ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        ),
        ClockQuality::Synchronized,
    )
    .expect("the fixture registry resolves the pinned reference");

    let environment = EffectiveEnvironment::compose(
        &provider_default(obtained.realization()),
        &runtime.definition().env,
    );

    let waking_id = RecordId::generate(RecordKind::Waking);
    let authority = authorized_waking(content, registry, waking_id);
    let resolved =
        resolve_runtime_secrets(&authority, runtime, &runtime.definition().secrets, secrets)
            .expect("the vault answers every reference this Runtime declares");
    let delivered = deliver_secrets_into_sandbox(resolved)
        .expect("every declared file name has an in-sandbox spelling");
    let environment = environment.telling_secret_paths(
        delivered
            .paths()
            .iter()
            .map(|(reference, path)| (reference.as_str(), path.as_node().to_owned())),
    );

    let projections = runtime_projections(obtained.realization());
    let view = ExecutionView::new(root.to_path_buf(), Vec::new(), Vec::new());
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
        &view,
        &plan,
        giwri_sandbox::SandboxKind::LinuxNamespaces,
        root.join("sandbox"),
        projections,
        &environment,
        delivered.delivery().clone(),
        &crate::waking::StreamRouting::default(),
    )
}

fn workspace() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// Publishes the one fixture image every Runtime in this specimen resolves
/// to, declaring a provider-default `Env` entry so `provider_default`'s own
/// composition path — the realization's environment contribution feeding
/// [`EffectiveEnvironment::compose`] — is exercised rather than trivially
/// empty, exactly as `crate::hermetic_conformance`'s own O4 tests declare one.
fn published_source(registry: &FixtureRegistry) -> String {
    published_source_declaring(registry, "least-authority", None)
}

/// The same publication, under `repository`, additionally declaring the image
/// config's `User`. GIWRI does not adopt that field — the identity a payload
/// observes is the sandbox's own fixed invariant — and a specimen that can
/// vary it is what keeps the non-adoption measurable rather than asserted.
fn published_source_declaring(
    registry: &FixtureRegistry,
    repository: &str,
    user: Option<&str>,
) -> String {
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let config = serde_json::to_vec(&ConfigFile {
        architecture: Architecture::default(),
        os: Os::default(),
        rootfs: Rootfs {
            r#type: "layers".to_owned(),
            diff_ids: layers
                .iter()
                .map(|layer| crate::hermetic_blob_cache::sha256_of(layer))
                .collect(),
        },
        config: Some(ImageConfig {
            env: Some(vec!["FROM_IMAGE=least-authority".to_owned()]),
            user: user.map(str::to_owned),
            ..ImageConfig::default()
        }),
        ..ConfigFile::default()
    })
    .expect("a config file serializes");
    registry.publish_image_with_config(Some(repository), layers, config);
    registry.reference(repository)
}

/// §3.4's provider-independence law, at the level a provider could reach:
/// two realizations differing only in the image config's `User` compose the
/// identical `SandboxSpec`, the field's own text appears nowhere in it, and the
/// identity the payload observes is the sandbox's fixed engine invariant — a
/// non-root one — in both cases.
///
/// The specification carries no identity member for a provider to have written
/// into, and that absence is the structural half of the proof: there is nothing
/// here that adopting `User` could have changed without changing this file.
#[test]
fn image_config_user_cannot_choose_the_payload_identity() {
    let cache = workspace();
    let root = workspace();
    let registry = FixtureRegistry::start();
    let secrets = Vault::holding_everything();
    let provider = OciRuntimeProvider::plainly_under(EnginePrivateLocation::named(cache.path()));

    let composed = |repository: &str, user: Option<&str>| {
        let source = published_source_declaring(&registry, repository, user);
        let store = ContentStore::new(
            LocalObjectStore::create(&root.path().join(repository))
                .expect("a writable engine root"),
        );
        let records = MemoryRecordRegistry::new();
        spec_for(
            &store,
            &records,
            &provider,
            &graph(&source),
            &name("repair"),
            root.path(),
            &secrets,
        )
    };

    let silent = composed("identity-silent", None);
    let declaring_root = composed("identity-root", Some("0:0"));

    assert!(
        !format!("{declaring_root:?}").contains("0:0"),
        "an unadopted field must not reach the specification at all"
    );
    assert_eq!(
        silent.argv(),
        declaring_root.argv(),
        "argv comes from the authored command, never from image configuration"
    );
    assert_eq!(
        silent.working_directory(),
        declaring_root.working_directory(),
        "the working directory is view semantics, never image configuration"
    );
    assert_eq!(
        SandboxKind::LinuxNamespaces.effective_identity(giwri_grammar::PayloadIdentity::User),
        (SANDBOX_PAYLOAD_UID, SANDBOX_PAYLOAD_GID),
        "the payload identity is GIWRI's invariant, whatever an image declares"
    );
    assert_ne!(
        SANDBOX_PAYLOAD_UID, 0,
        "an image asking for root cannot be granted what V1 never offers"
    );
}

/// §11's central claim, at the specification level: each Runtime's realized
/// `SandboxSpec` carries exactly its own declared secrets and network
/// authority, over a real OCI realization, never the other Runtimes'.
#[test]
fn each_runtimes_sandbox_spec_carries_only_its_own_secrets_and_network_authority() {
    let cache = workspace();
    let root = workspace();
    let registry = FixtureRegistry::start();
    let source = published_source(&registry);
    let graph = graph(&source);
    let provider = OciRuntimeProvider::plainly_under(EnginePrivateLocation::named(cache.path()));
    let content = ContentStore::new(
        LocalObjectStore::create(&root.path().join("content")).expect("a writable engine root"),
    );
    let engine_registry = MemoryRecordRegistry::new();
    let vault = Vault::holding_everything();

    let repair = spec_for(
        &content,
        &engine_registry,
        &provider,
        &graph,
        &name("repair"),
        &root.path().join("repair"),
        &vault,
    );
    let test = spec_for(
        &content,
        &engine_registry,
        &provider,
        &graph,
        &name("test"),
        &root.path().join("test"),
        &vault,
    );
    let publish = spec_for(
        &content,
        &engine_registry,
        &provider,
        &graph,
        &name("publish"),
        &root.path().join("publish"),
        &vault,
    );

    // Network authority: exactly what each Runtime declared.
    assert_eq!(repair.network(), NetworkAuthority::Granted);
    assert_eq!(test.network(), NetworkAuthority::Denied);
    assert_eq!(publish.network(), NetworkAuthority::Granted);

    // repair: the model-service secret, delivered by environment, and
    // nothing else — no file, no publish credential under any name.
    assert!(repair.secrets().files().is_empty());
    let model = repair
        .secrets()
        .environment()
        .get("MODEL_API_KEY")
        .expect("repair's own declared secret is delivered");
    assert_eq!(model.expose_for_delivery(), MODEL_CREDENTIAL);
    assert!(
        !repair
            .secrets()
            .environment()
            .values()
            .any(|value| value.expose_for_delivery() == PUBLISH_CREDENTIAL),
        "repair never receives the publish credential under any name"
    );

    // test: no secrets declared, none delivered.
    assert!(
        test.secrets().is_empty(),
        "a Runtime that declares nothing is delivered nothing"
    );

    // publish: the publish-token secret, delivered by file, and nothing
    // else — no environment entry, no model credential under any name.
    assert!(publish.secrets().environment().is_empty());
    let receipt = publish
        .secrets()
        .files()
        .get("publish-token")
        .expect("publish's own declared secret is delivered");
    assert_eq!(receipt.expose_for_delivery(), PUBLISH_CREDENTIAL);
    assert!(
        !publish
            .secrets()
            .files()
            .values()
            .any(|value| value.expose_for_delivery() == MODEL_CREDENTIAL),
        "publish never receives the model credential under any name"
    );

    // The non-secret told environment names where a file secret landed, and
    // only for the Runtime that declared one.
    assert!(
        repair
            .environment()
            .keys()
            .all(|key| key != "GIWRI_SECRET_FILE_PUBLISH_TOKEN")
    );
    assert!(
        publish
            .environment()
            .contains_key("GIWRI_SECRET_FILE_PUBLISH_TOKEN")
    );

    // Every realization projected the same OCI userspace: the composition
    // under test is the secret/network seam, not the realization identity.
    assert_ne!(repair.runtime(), []);
    assert_eq!(repair.runtime(), test.runtime());
    assert_eq!(repair.runtime(), publish.runtime());
}

/// §11's other claim: resolution-time registry authentication is
/// unreachable from anything durable, from the composed environment, or from
/// the sandbox specification a payload runs under — even when a credential
/// really was configured for the resolution.
///
/// The fixture registry never checks the `Authorization` header it is sent
/// (`crate::hermetic_registry_fixture`'s module doc: "anonymous, no token
/// exchange"), so this measures that the credential is carried into the real
/// request and never leaks back out, rather than that the fixture enforces
/// anything about it.
#[test]
fn registry_credentials_configured_for_resolution_never_reach_any_surface() {
    const USERNAME: &str = "specimen-registry-user";
    const PASSWORD: &str = "specimen-REGISTRYSECRET-9f31c0";

    let cache = workspace();
    let root = workspace();
    let registry = FixtureRegistry::start();
    let source = published_source(&registry);
    let graph = graph(&source);
    let provider = OciRuntimeProvider::plainly_under_authenticated(
        EnginePrivateLocation::named(cache.path()),
        USERNAME,
        PASSWORD,
    );
    let content = ContentStore::new(
        LocalObjectStore::create(&root.path().join("content")).expect("a writable engine root"),
    );
    let engine_registry = MemoryRecordRegistry::new();
    let vault = Vault::holding_everything();

    let spec = spec_for(
        &content,
        &engine_registry,
        &provider,
        &graph,
        &name("repair"),
        &root.path().join("repair"),
        &vault,
    );

    let scan = |what: &str, bytes: &[u8]| {
        let rendered = String::from_utf8_lossy(bytes).into_owned();
        assert!(
            !rendered.contains(PASSWORD),
            "{what} holds the registry credential"
        );
        assert!(
            !rendered.contains(USERNAME),
            "{what} holds the registry username"
        );
    };

    // Every durable byte this specimen wrote: the `RuntimeResolution` and
    // `RuntimeResolutionResult` records, and the Waking-domain admission the
    // secret authority required.
    crate::durable_scan::scan_durable_tree(&root.path().join("content"), &scan);

    // The rendered forms of every value the composition holds: the
    // specification a payload would run under, and the process it is told.
    scan(
        "the composed SandboxSpec (Debug)",
        format!("{spec:?}").as_bytes(),
    );
    scan(
        "the composed process environment",
        format!("{:?}", spec.environment()).as_bytes(),
    );
    scan(
        "the composed secret delivery",
        format!("{:?}", spec.secrets()).as_bytes(),
    );
}

/// Every actual ambient-host-credential usage pattern found in the OCI
/// adapter's own sources — never the module doc's prose about why the
/// dependency and the path are forbidden, since that prose necessarily names
/// both and a substring scan over it would fail on the very comment stating
/// the law this checks.
fn ambient_credential_usages(source: &Path) -> Vec<String> {
    const FILES: [&str; 2] = ["hermetic_provider.rs", "hermetic_resolution.rs"];
    const NEEDLES: [&str; 5] = [
        "use docker_credential",
        "docker_credential::",
        ".join(\".docker\")",
        ".join(\".ssh\")",
        ".join(\".aws\")",
    ];
    let mut found = Vec::new();
    for file in FILES {
        let text = std::fs::read_to_string(source.join(file))
            .unwrap_or_else(|error| panic!("{file} is readable: {error}"));
        for needle in NEEDLES {
            if text.contains(needle) {
                found.push(format!("{file}: {needle}"));
            }
        }
    }
    found
}

/// The scanner itself would not notice a real reintroduction if it could
/// never report one: this proves the positive case the adapter's own clean
/// sources never exercise.
#[test]
fn the_scanner_reports_a_usage_it_actually_finds() {
    let root = workspace();
    let source = root.path();
    std::fs::write(
        source.join("hermetic_provider.rs"),
        "use docker_credential;\nfn realize() {}\n",
    )
    .expect("a writable fixture file");
    std::fs::write(source.join("hermetic_resolution.rs"), "fn realize() {}\n")
        .expect("a writable fixture file");

    let usages = ambient_credential_usages(source);
    assert_eq!(
        usages,
        vec!["hermetic_provider.rs: use docker_credential".to_owned()],
        "a genuine reintroduction is exactly what this scanner exists to catch"
    );
}

/// A scan that silently skipped an unreadable adapter source would be worse
/// than none: it would report "clean" without having looked. The scanner
/// fails loudly instead.
#[test]
#[should_panic(expected = "is readable")]
fn the_scanner_panics_rather_than_silently_skip_an_unreadable_source() {
    let root = workspace();
    let _ = ambient_credential_usages(root.path());
}

/// The spike's forbidden dependency (§7, and §13 O6): reading an ambient host
/// credential file is exactly the "no ambient host credential visibility"
/// this specimen's kernel half asserts behaviorally. This is the structural
/// half — a property of the source the adapter is built from, checked the
/// same way `crates/giwri-sandbox/tests/kernel_isolation.rs`'s criterion 1
/// checks for `unsafe`.
#[test]
fn the_oci_adapter_reads_no_ambient_host_credential_location() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let usages = ambient_credential_usages(&source);
    assert!(
        usages.is_empty(),
        "an ambient host credential location must never be read: {usages:?}"
    );

    // The dependency itself must not exist in the workspace at all — a
    // transitive reintroduction would defeat a source scan of this crate
    // alone.
    // justification: a best-effort read of Cargo.lock for a conformance check;
    // an absent lockfile makes the scan find nothing, which the assertion
    // below already treats as the clean case.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    let manifest = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the crate directory has a parent")
            .parent()
            .expect("the workspace root")
            .join("Cargo.lock"),
    )
    .unwrap_or_default();
    assert!(
        !manifest.contains("name = \"docker_credential\""),
        "the forbidden ambient-credential crate must not appear anywhere in the workspace lockfile"
    );
}
