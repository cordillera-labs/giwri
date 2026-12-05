//! The M2.3 N6 least-authority conformance specimen: the agent/test/publish
//! separation, repeated over Nix-sourced Runtimes realized into a real store.
//!
//! `agent-plans/2026-08-27-m2.3-nix-runtime-provider-plan.md` §11 asks this
//! slice to repeat under Nix what
//! `crate::hermetic_least_authority_conformance` measured under OCI, and to
//! add the one thing that is Nix's own: the credentials a private binary cache
//! is reached with. Both providers are asked the same question — *can anything
//! the engine used to acquire a realization be seen from inside the Waking
//! that runs on it* — and each answers it in the vocabulary of its own
//! ecosystem.
//!
//! ```text
//! OCI     a registry login this adapter holds and passes per call
//! Nix     the invoking account's own configuration, read by the nix child
//! ```
//!
//! # Where a Nix cache credential actually lives
//!
//! GIWRI holds no Nix credential and has nowhere to put one: the provider
//! composes two command-line tools and passes them no authentication of any
//! kind. What a host with a private substituter states instead is Nix's own
//! configuration — a netrc, an `access-tokens` setting — and Nix reads it
//! from two places. A Nix host was measured on 2026-09-02, on a multi-user
//! daemon installation of 2.35.2: `netrc-file` resolved to `/etc/nix/netrc`
//! under every home it was asked under, which is a system-wide path no
//! variable moves and nothing GIWRI passes can reach at all. The other place
//! is the invoking account's own `$HOME/.config/nix/nix.conf`, which is
//! reached through the home directory `crate::hermetic_store_tooling` passes
//! on deliberately, and which may itself state where a netrc or a token is.
//!
//! That pass is correct, and it is the acquisition authority
//! `docs/runtime-environment-and-secret-semantics.md` §8.1 describes: the
//! engine side of a resolution may hold what the resolution needs. The
//! account-home channel is the one this specimen models, because it is the
//! only one of the two that anything GIWRI states can influence, and so the
//! only one whose containment is GIWRI's to prove.
//!
//! So the law this file measures is not that the channel is closed to Nix. It
//! is that the channel stops at Nix:
//!
//! > **A credential the engine's Nix reached a substituter with must be
//! > absent from every payload surface, every durable record, and every
//! > projected path — while remaining reachable by the child that needs it.**
//!
//! Both halves are measured together in
//! [`cache_credentials_the_nix_child_really_read_reach_no_payload_surface`],
//! because either alone would be misleading: a credential nothing ever read
//! proves no containment, and containment nothing ever tested for proves no
//! reachability.
//!
//! # The channel a failure opens
//!
//! A successful acquisition is not where such a credential escapes. A failed
//! one is: a private substituter is commonly stated as
//! `https://<login>:<token>@cache…`, an ordinary authentication or network
//! failure makes Nix echo that URL back on its standard error, and a provider
//! refusal is retained for as long as the history that names it. So the law
//! above is measured a second time down the diagnostic channel, in
//! [`a_cache_url_nix_echoes_while_refusing_reaches_no_refusal_detail_or_durable_record`],
//! against a real child really writing a real credential-bearing URL.
//!
//! It holds by construction rather than by filtering.
//! `crate::hermetic_store_tooling` reads no standard error at all, so the
//! detail `crate::hermetic_store_resolution` composes is GIWRI's own — the
//! argument vector it built and the status it read — and there is no code path
//! that could spell Nix's words into a record. §4.2 of
//! `docs/runtime-environment-and-secret-semantics.md` states this law for the
//! OCI adapter's registry credentials, and since N8 §4.1 states the Nix
//! counterpart in the form measured here, naming this file the way §4.2 names
//! its own specimen.
//!
//! # What is already proven, and is not repeated here
//!
//! N3 and N4 landed most of §11's surface, and this specimen points at those
//! measurements rather than restating them:
//!
//! - the payload's environment is exactly the realized output's `bin` plus the
//!   authored `env`, with no ambient engine variable and neither of the two
//!   this process passes to Nix
//!   (`crate::hermetic_store_conformance`'s
//!   `no_ambient_engine_environment_reaches_a_nix_backed_payload`);
//! - a delivered secret reaches the payload and no durable byte of the
//!   realization (that module's
//!   `a_delivered_secret_reaches_the_payload_and_no_durable_record_of_the_realization`);
//! - provider acquisition network grants a payload nothing (its
//!   `provider_acquisition_network_is_independent_of_the_payloads_network_authority`);
//! - the userspace is the stated closure, member by member, and never a bind
//!   of the store (its
//!   `every_closure_member_projects_read_only_at_its_own_native_store_path`),
//!   which a real mount namespace then enforces in
//!   `crates/giwri-sandbox/tests/kernel_isolation.rs`'s
//!   `unrelated_store_paths_and_host_userspace_are_absent_from_the_private_root`.
//!
//! What N6 adds is the composition of all of it: three Runtimes at once, each
//! carrying its own authority and no other's, and an engine whose store, whose
//! private records, and whose account configuration are all real and all
//! absent from what a payload would run under.
//!
//! # What this specimen deliberately does not claim
//!
//! Everything here is measured at the specification level, exactly as its OCI
//! counterpart is: it proves what a Waking's [`giwri_sandbox::SandboxSpec`]
//! would carry, not that a kernel enforces it. The kernel half lives in
//! `crates/giwri-sandbox/tests`, which measures the same delivery and
//! projection shapes against a real mount namespace. And as every specimen in
//! this lineage states: a process that legitimately receives a credential may
//! still leak it by its own means, and nothing here claims otherwise.

use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_provider::{NixRuntimeProvider, tests::authority_for, tests::graph as ritual};
use crate::hermetic_store_fixture::{ScriptedNix, authorized_waking};
use crate::hermetic_store_tooling::{HostNix, NixEnvironment, NixSearch};
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_fixture::{name, provider_default, spec_delivering, spec_for};
use crate::runtime_realization::{RealizationFacts, RuntimeProvider, RuntimeRealization};
use crate::runtime_resolution::{ResolutionRequest, RuntimeResolutionError, resolve_runtime};
use crate::secret_resolution::{
    SecretAuthority, SecretSource, SecretUnresolved, SecretValue, deliver_secrets_into_sandbox,
    resolve_runtime_secrets,
};
use giwri_domain::{ClockQuality, ExecutionContinuationId, ExecutorInstanceId};
use giwri_grammar::Name;
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{NetworkAuthority, RuntimeProjection, SandboxSpec};
use giwri_store::{
    ContentStore, LocalObjectStore, MemoryRecordRegistry, PhysicalObjectStore, RecordRegistry,
};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The authored installable every Runtime in this specimen declares. Carried,
/// never interpreted, exactly as N2 froze it.
const INSTALLABLE: &str = "./runtime#offline";

/// The credential only the `agent` Runtime declares.
const MODEL_CREDENTIAL: &str = "specimen-MODELMARKER-c0ffee1";

/// The credential only the `publish` Runtime declares.
const PUBLISH_CREDENTIAL: &str = "specimen-PUBLISHMARKER-d0cked2";

/// A real store sits beneath no GIWRI facility, and a fixture store that did
/// would be refused by `SandboxSpec::validate` before anything composed —
/// correctly, and for a reason that has nothing to do with authority. Every
/// store in this file is therefore grounded where `/nix/store` is: outside
/// `/tmp`.
const STORE_GROUND: &str = "/var/tmp";

/// The engine-private vault, holding **both** credentials.
///
/// That it holds both is the whole point: a Runtime that declares no reference
/// to one is never even asked for it, so its absence downstream is separation
/// rather than an empty vault.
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
        "specimen-nix-least-authority-vault"
    }

    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved> {
        let _ = authority.waking();
        self.held
            .get(reference)
            .map_or(Err(SecretUnresolved::Unconfigured), |held| {
                Ok(SecretValue::new(held.clone()))
            })
    }
}

/// §11's graph, Nix-shaped: the three Runtimes
/// `docs/runtime-environment-and-secret-semantics.md` §12 separates, all
/// realized from one installable, differing only in the authority they carry.
fn separated_graph() -> ValidatedConsumerRitual {
    ritual(&format!(
        "giwri_schema = \"{giwri_schema_version}\"\n\
         [ritual]\nname = \"nix-least-authority\"\ndefault-runtime = \"offline-test\"\n\
         entries = [\"agent\", \"offline-test\", \"publish\"]\n\
         [ritual.runtime.agent]\n\
         source = {{ nix = \"{INSTALLABLE}\" }}\ncapabilities = [\"network\"]\n\
         env = {{ SPECIMEN_RUNTIME = \"agent\" }}\n\
         secrets = [{{ ref = \"model-service\", env = \"MODEL_API_KEY\" }}]\n\
         [ritual.runtime.offline-test]\n\
         source = {{ nix = \"{INSTALLABLE}\" }}\ncapabilities = []\n\
         env = {{ SPECIMEN_RUNTIME = \"offline-test\" }}\n\
         [ritual.runtime.publish]\n\
         source = {{ nix = \"{INSTALLABLE}\" }}\ncapabilities = [\"network\"]\n\
         env = {{ SPECIMEN_RUNTIME = \"publish\" }}\n\
         secrets = [{{ ref = \"publish-token\", file = \"publish-token\" }}]\n\
         [ritual.summon.agent]\nruntime = \"agent\"\ncommand = [\"tool\"]\n\
         [ritual.summon.offline-test]\nruntime = \"offline-test\"\ncommand = [\"tool\"]\n\
         [ritual.summon.publish]\nruntime = \"publish\"\ncommand = [\"tool\"]\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    ))
}

/// The exact `SandboxSpec` a Waking of `summon_name` would run under, over a
/// realization this provider produced and the secrets this vault answers for.
fn spec_of<P: PhysicalObjectStore, R: RecordRegistry>(
    content: &ContentStore<P>,
    registry: &R,
    provider: &NixRuntimeProvider,
    graph: &ValidatedConsumerRitual,
    summon_name: &Name,
    root: &Path,
    vault: &Vault,
) -> SandboxSpec {
    let runtime = effective_runtime(graph.ritual(), summon_name).expect("declared Summon");
    let realization = provider
        .realize(&authority_for(provider, graph, summon_name))
        .expect("the installable realizes");
    let environment =
        EffectiveEnvironment::compose(&provider_default(&realization), &runtime.definition().env);
    let delivered = deliver_secrets_into_sandbox(
        resolve_runtime_secrets(
            &authorized_waking(content, registry),
            runtime,
            &runtime.definition().secrets,
            vault,
        )
        .expect("the vault answers every reference this Runtime declares"),
    )
    .expect("every declared file name has an in-sandbox spelling");
    let environment = environment.telling_secret_paths(
        delivered
            .paths()
            .iter()
            .map(|(reference, path)| (reference.as_str(), path.as_node().to_owned())),
    );
    spec_delivering(
        graph,
        summon_name,
        root,
        &realization,
        &environment,
        delivered.delivery().clone(),
    )
}

/// A provider composing `nix`, over the store that fixture realizes into,
/// holding its roots in the fixture's own engine-private storage.
fn provider(nix: &Arc<ScriptedNix>) -> NixRuntimeProvider<'static> {
    NixRuntimeProvider::composing(
        Box::new(Arc::clone(nix)),
        nix.store().to_path_buf(),
        EnginePrivateLocation::named(nix.roots()),
        nix.configuration().to_path_buf(),
        nix.project().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    )
}

fn workspace() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// §11's central claim, over a store-shaped realization: each Runtime's
/// specification carries exactly its own declared secrets and network
/// authority, and never another Runtime's.
#[test]
fn each_runtimes_specification_carries_only_its_own_secrets_and_network_authority() {
    let nix = Arc::new(ScriptedNix::stored_beneath(Path::new(STORE_GROUND)));
    nix.realizing("aaa-env", 2);
    let graph = separated_graph();
    let provider = provider(&nix);
    let engine = workspace();
    let content = ContentStore::new(
        LocalObjectStore::create(&engine.path().join("content")).expect("a writable engine root"),
    );
    let registry = MemoryRecordRegistry::new();
    let vault = Vault::holding_everything();

    let composed = |summon: &str| {
        spec_of(
            &content,
            &registry,
            &provider,
            &graph,
            &name(summon),
            &engine.path().join(summon),
            &vault,
        )
    };
    let agent = composed("agent");
    let offline = composed("offline-test");
    let publish = composed("publish");

    // Ambient process authority: exactly what each Runtime declared.
    assert_eq!(agent.network(), NetworkAuthority::Granted);
    assert_eq!(offline.network(), NetworkAuthority::Denied);
    assert_eq!(publish.network(), NetworkAuthority::Granted);

    // agent: the model-service credential, delivered by environment, and
    // nothing else — no file, and no publishing credential under any name.
    assert!(agent.secrets().files().is_empty());
    assert_eq!(
        agent
            .secrets()
            .environment()
            .get("MODEL_API_KEY")
            .expect("agent's own declared secret is delivered")
            .expose_for_delivery(),
        MODEL_CREDENTIAL
    );
    assert!(
        !agent
            .secrets()
            .environment()
            .values()
            .any(|value| value.expose_for_delivery() == PUBLISH_CREDENTIAL),
        "the agent never receives the publishing credential under any name"
    );

    // offline-test: declares nothing, receives nothing.
    assert!(
        offline.secrets().is_empty(),
        "a Runtime that declares nothing is delivered nothing"
    );

    // publish: the publishing credential, delivered by file, and no model
    // credential under any name.
    assert!(publish.secrets().environment().is_empty());
    assert_eq!(
        publish
            .secrets()
            .files()
            .get("publish-token")
            .expect("publish's own declared secret is delivered")
            .expose_for_delivery(),
        PUBLISH_CREDENTIAL
    );
    assert!(
        !publish
            .secrets()
            .files()
            .values()
            .any(|value| value.expose_for_delivery() == MODEL_CREDENTIAL),
        "the publisher never receives the model credential under any name"
    );

    // The non-secret told environment names where a file secret landed, and
    // only for the Runtime that declared one.
    assert!(
        !agent
            .environment()
            .contains_key("GIWRI_SECRET_FILE_PUBLISH_TOKEN")
    );
    assert!(
        publish
            .environment()
            .contains_key("GIWRI_SECRET_FILE_PUBLISH_TOKEN")
    );

    // And each payload is told its own authored `env` over one shared
    // provider contribution: the separation under measurement is authority,
    // not realization.
    for (spec, declared) in [
        (&agent, "agent"),
        (&offline, "offline-test"),
        (&publish, "publish"),
    ] {
        assert_eq!(
            spec.environment().get("SPECIMEN_RUNTIME"),
            Some(&declared.to_owned())
        );
    }
    assert_ne!(agent.runtime(), []);
    assert_eq!(targets(&agent), targets(&offline));
    assert_eq!(targets(&agent), targets(&publish));
}

/// Where a specification projects a realization from, in order.
fn targets(spec: &SandboxSpec) -> Vec<&Path> {
    spec.runtime()
        .iter()
        .map(RuntimeProjection::target)
        .collect()
}

/// An engine whose Nix reaches a private substituter the way a real host
/// does: with a credential stated in the invoking account's own configuration,
/// which the child reads and GIWRI never touches.
struct AuthenticatedHost {
    /// The engine's own root: its content store, its tooling, and the account
    /// home it passes on.
    engine: tempfile::TempDir,
    /// The store the realization lands in. Held so it outlives the provider.
    store: tempfile::TempDir,
    /// The account home the credential is stated beneath.
    home: PathBuf,
    /// What the child recorded having read.
    witness: PathBuf,
    /// The realized output path.
    output: PathBuf,
    provider: NixRuntimeProvider<'static>,
}

impl AuthenticatedHost {
    /// A host whose netrc states `credential`, whose store already holds the
    /// realization its Nix will print, and whose provider reaches both through
    /// the real process transport.
    fn stating(credential: &str) -> Self {
        let engine = workspace();
        let home = engine.path().join("account-home");
        let configuration = home.join(".config").join("nix");
        std::fs::create_dir_all(&configuration).expect("a writable account configuration");
        std::fs::write(configuration.join("netrc"), netrc(credential))
            .expect("a stated cache credential");

        let store = tempfile::Builder::new()
            .prefix("giwri-nix-store")
            .tempdir_in(STORE_GROUND)
            .expect("a temporary store");
        let output = store.path().join("aaa-env");
        let member = store.path().join("aaa-env-dependency-0");
        std::fs::create_dir_all(output.join("bin")).expect("a realized executable environment");
        std::fs::create_dir_all(&member).expect("a closure member in the store");

        let witness = engine.path().join("what-nix-read");
        let nix = installation(&engine.path().join("tooling"), &witness, &output, &member);
        let provider = NixRuntimeProvider::composing(
            Box::new(
                HostNix::searching(NixSearch::new(Some(nix), Vec::new())).passing(
                    NixEnvironment::passing(vec![(
                        "HOME".to_owned(),
                        OsString::from(home.display().to_string()),
                    )]),
                ),
            ),
            store.path().to_path_buf(),
            EnginePrivateLocation::named(engine.path().join("held-roots")),
            engine.path().to_path_buf(),
            engine.path().to_path_buf(),
            crate::provider_history::ProviderHistory::detached(),
        );
        Self {
            engine,
            store,
            home,
            witness,
            output,
            provider,
        }
    }

    /// What the child read out of the account configuration, if anything.
    fn what_nix_read(&self) -> String {
        std::fs::read_to_string(&self.witness).expect("the child wrote what it read")
    }
}

/// One private substituter's credential, as a host states it.
fn netrc(credential: &str) -> String {
    format!("machine cache.example.test login giwri password {credential}\n")
}

/// §11's Nix-shaped claim: a credential the engine's `nix` really read, out of
/// the account configuration this process passes on, reaches no payload
/// surface, no durable record, and no projected path.
///
/// The fake Nix here is a real executable spawned through the real transport
/// ([`HostNix`]), so `HOME` really is passed to a real child and the child
/// really does read a netrc out of it — which is the acquisition-authority
/// half. Everything downstream is then composed by the production path, and
/// scanned.
#[test]
fn cache_credentials_the_nix_child_really_read_reach_no_payload_surface() {
    const CACHE_CREDENTIAL: &str = "specimen-CACHESECRET-4b19af";

    let host = AuthenticatedHost::stating(CACHE_CREDENTIAL);
    let graph = separated_graph();
    let summon_name = name("agent");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
    let content = ContentStore::new(
        LocalObjectStore::create(&host.engine.path().join("content"))
            .expect("a writable engine root"),
    );
    let registry = MemoryRecordRegistry::new();

    let obtained = resolve_runtime(
        &content,
        &registry,
        &host.provider,
        &ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        ),
        ClockQuality::Synchronized,
    )
    .expect("the installable realizes");

    // The acquisition half: the child really did reach the credential, so what
    // follows is containment rather than an absent channel.
    assert_eq!(
        host.what_nix_read(),
        netrc(CACHE_CREDENTIAL),
        "the nix child reads the account's own cache credential, which is its acquisition \
         authority"
    );

    let realization = obtained.realization();
    let environment =
        EffectiveEnvironment::compose(&provider_default(realization), &runtime.definition().env);
    let spec = spec_for(
        &graph,
        &summon_name,
        &host.engine.path().join("waking"),
        realization,
        &environment,
    );

    // The payload is told the composed environment, entire: no `HOME`, and so
    // nothing that could lead to the file the credential is stated in.
    assert_eq!(
        spec.environment(),
        &BTreeMap::from([
            (
                "PATH".to_owned(),
                host.output.join("bin").display().to_string()
            ),
            ("SPECIMEN_RUNTIME".to_owned(), "agent".to_owned()),
        ])
    );

    let held = host.home.display().to_string();
    let scan = |what: &str, rendered: &str| {
        assert!(
            !rendered.contains(CACHE_CREDENTIAL),
            "{what} holds the cache credential"
        );
        assert!(
            !rendered.contains(&held),
            "{what} names the account home the credential is stated in"
        );
    };

    scan("the composed SandboxSpec", &format!("{spec:?}"));
    scan(
        "the realization's provenance",
        &format!("{:?}", realization.provenance()),
    );
    scan(
        "what a durable result records",
        &format!("{:?}", RealizationFacts::of(realization)),
    );
    scan(
        "the composed environment's provenance",
        &format!("{:?}", environment.provenance()),
    );
    for projection in spec.runtime() {
        scan(
            "a projected path",
            &projection.source().display().to_string(),
        );
        scan(
            "a projected path",
            &projection.target().display().to_string(),
        );
    }
    scan_tree(&host.engine.path().join("content"), &scan);

    // The store outlived the whole composition, which is what made every path
    // above a real one rather than a name.
    assert!(host.store.path().is_dir());
}

/// An executable pair that answers the four invocations of the frozen V1
/// command surface the way this host's Nix would, reading the account's own
/// cache credential on the way — and recording, in `witness`, exactly what it
/// read.
///
/// A private substituter is reached with an account-local credential rather
/// than with anything GIWRI passes, so this is what a real acquisition against
/// one looks like from the engine's side.
fn installation(root: &Path, witness: &Path, output: &Path, member: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::create_dir_all(root).expect("a tool directory");
    let script = format!(
        "#!/bin/sh\n\
         [ \"$1\" = --extra-experimental-features ] && shift 2\n\
         case \"$1\" in\n\
         build)\n\
           if [ -r \"$HOME/.config/nix/netrc\" ]\n\
           then cat \"$HOME/.config/nix/netrc\" >> {witness}\n\
           fi\n\
           printf '%s\\n' {output}\n\
           ;;\n\
         --query) printf '%s\\n%s\\n' {member} {output} ;;\n\
         config) printf 'x86_64-linux\\n' ;;\n\
         --version) printf 'nix (Nix) 2.35.2\\n' ;;\n\
         *) printf 'error: outside the V1 command surface\\n' >&2; exit 1 ;;\n\
         esac\n\
         exit 0\n",
        witness = witness.display(),
        output = output.display(),
        member = member.display(),
    );
    for tool in ["nix", "nix-store"] {
        let path = root.join(tool);
        std::fs::write(&path, &script).expect("a tool");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("an executable");
    }
    root.join("nix")
}

/// An executable pair whose `build` refuses the way a substituter
/// authentication failure does: it writes `said` on its standard error — and,
/// so the test can prove the child really said it, into `witness` too — and
/// exits non-zero.
fn refusing_installation(root: &Path, witness: &Path, said: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    std::fs::create_dir_all(root).expect("a tool directory");
    let script = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"{said}\" >&2\n\
         printf '%s\\n' \"{said}\" >> {witness}\n\
         exit 1\n",
        said = said,
        witness = witness.display(),
    );
    for tool in ["nix", "nix-store"] {
        let path = root.join(tool);
        std::fs::write(&path, &script).expect("a tool");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("an executable");
    }
    root.join("nix")
}

/// The containment law's diagnostic half: a credential Nix echoes back while
/// *failing* reaches no refusal detail and no durable byte.
///
/// The specimen above measures the channel a successful acquisition uses. This
/// one measures the channel a failure opens, which is the one that leaks
/// without anybody meaning it to: a private substituter is commonly stated as
/// `https://<login>:<token>@cache…`, and an ordinary authentication or network
/// failure makes Nix echo that URL back. A refusal detail is retained for as
/// long as the history naming it, so carrying the tool's words there would put
/// a long-lived credential in permanent workflow history.
///
/// It cannot, and the reason is structural rather than a filter:
/// `crate::hermetic_store_tooling` reads no standard error at all, so the
/// detail `crate::hermetic_store_resolution` composes is GIWRI's own — the
/// argument vector it built and the status it read. The child here is a real
/// process writing a real credential-bearing URL on a real standard error, so
/// what is measured is the whole path rather than a fixture's manners.
#[test]
fn a_cache_url_nix_echoes_while_refusing_reaches_no_refusal_detail_or_durable_record() {
    const CACHE_URL_CREDENTIAL: &str = "specimen-CACHEURLMARKER-9f3a17";

    let engine = workspace();
    let witness = engine.path().join("what-nix-said");
    let said = format!(
        "error: unable to download \
         'https://giwri:{CACHE_URL_CREDENTIAL}@cache.example.test/nar/1q9x.nar.xz': HTTP error 403"
    );
    let nix = refusing_installation(&engine.path().join("tooling"), &witness, &said);
    let provider = NixRuntimeProvider::composing(
        Box::new(HostNix::searching(NixSearch::new(Some(nix), Vec::new()))),
        engine.path().join("store"),
        EnginePrivateLocation::named(engine.path().join("held-roots")),
        engine.path().to_path_buf(),
        engine.path().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    );
    let graph = separated_graph();
    let summon_name = name("agent");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
    let content = ContentStore::new(
        LocalObjectStore::create(&engine.path().join("content")).expect("a writable engine root"),
    );
    let registry = MemoryRecordRegistry::new();

    let failure = resolve_runtime(
        &content,
        &registry,
        &provider,
        &ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        ),
        ClockQuality::Synchronized,
    )
    .expect_err("the substituter refused this realization");
    assert!(
        matches!(failure, RuntimeResolutionError::Refused { .. }),
        "a tool that ran and refused is a provider refusal: {failure:?}"
    );

    // The half that makes the rest mean something: the child really did write
    // the credential-bearing URL, so its absence below is containment rather
    // than a diagnostic nothing ever produced.
    assert_eq!(
        std::fs::read_to_string(&witness).expect("the child wrote what it said"),
        format!("{said}\n"),
        "the nix child really echoed the substituter URL it failed against"
    );

    // What the refusal says instead: GIWRI's own vocabulary, and the exact
    // command an operator can run themselves. The whole failure is rendered,
    // so the refusal's own provenance is what is read here and what is
    // scanned below.
    let refused = format!("{failure:?}");
    assert!(
        refused.contains(
            "nix --extra-experimental-features 'nix-command flakes' build --no-link \
             --print-out-paths --no-write-lock-file --option sandbox true --"
        ) && refused.contains(INSTALLABLE)
            && refused.contains("exited 1"),
        "a refusal states the invocation GIWRI built and the status it read: {refused}"
    );

    let scan = |what: &str, rendered: &str| {
        assert!(
            !rendered.contains(CACHE_URL_CREDENTIAL),
            "{what} holds the cache credential Nix echoed"
        );
        assert!(
            !rendered.contains("cache.example.test"),
            "{what} names the substituter the credential authenticates to"
        );
    };
    scan("the refusal, entire", &refused);
    scan("the rendered resolution failure", &failure.to_string());
    scan_tree(&engine.path().join("content"), &scan);
}

/// Applies `scan` to the text of every durable file beneath `root`.
///
/// The walk is `crate::durable_scan`'s, including its refusal to report clean
/// over a tree it read nothing from; this only renders each file's bytes as
/// the text these claims are stated over.
fn scan_tree(root: &Path, scan: &impl Fn(&str, &str)) {
    crate::durable_scan::scan_durable_tree(root, &|named: &str, held: &[u8]| {
        scan(named, &String::from_utf8_lossy(held));
    });
}

/// Nothing unrelated on this executor — not a neighbouring store path, not the
/// store itself, not the engine's own private state, not the account home the
/// cache credential is stated in — appears in what a Waking would run under.
///
/// N3 measured the projection law at the provider seam and
/// `crates/giwri-sandbox/tests/kernel_isolation.rs` measured its kernel half
/// against a real mount namespace. What this adds is the composed
/// specification: a store holding a package this Runtime does not depend on,
/// and an engine whose private directories are real, with the whole `SandboxSpec`
/// scanned rather than only its projection list.
#[test]
fn the_specification_carries_no_unrelated_store_path_or_engine_private_location() {
    let nix = Arc::new(ScriptedNix::stored_beneath(Path::new(STORE_GROUND)));
    let output = nix.realizing("aaa-env", 1);
    let unrelated = nix.store().join("zzz-unrelated-package");
    std::fs::create_dir_all(unrelated.join("bin")).expect("a neighbour in the same store");
    let graph = separated_graph();
    let provider = provider(&nix);
    let summon_name = name("offline-test");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
    let engine = workspace();

    let realization = provider
        .realize(&authority_for(&provider, &graph, &summon_name))
        .expect("the installable realizes");
    let environment =
        EffectiveEnvironment::compose(&provider_default(&realization), &runtime.definition().env);
    let spec = spec_for(
        &graph,
        &summon_name,
        &engine.path().join("waking"),
        &realization,
        &environment,
    );

    let projected = targets(&spec);
    assert_eq!(
        projected,
        realization
            .userspace()
            .iter()
            .map(crate::runtime_realization::UserspaceProjection::target)
            .collect::<Vec<_>>(),
        "the specification projects the realization's own userspace, unaltered"
    );
    assert!(
        projected.contains(&output.as_path()),
        "the realized output is projected"
    );

    // The neighbour is absent from the whole specification, not merely from
    // the projection list: a payload that could name it could try to reach it.
    let composed = format!("{spec:?}");
    assert!(
        !composed.contains(&unrelated.display().to_string()),
        "a package this Runtime never depended on appears in what its payload would run under"
    );
    // And the store itself is projected nowhere. It is necessarily a prefix of
    // every member's path, so this is a claim about targets rather than about
    // the rendered specification: a bind of the store would carry every
    // neighbour in at once, which is exactly the ambient host state this
    // milestone exists to expose rather than inherit.
    assert!(
        !projected.contains(&nix.store()),
        "a whole-store bind would carry every unrelated package on this executor into the Waking"
    );

    // The engine's own private state is not a Runtime's to see either, and the
    // account home the cache credential of the specimen above is stated in is
    // reachable from nothing here at all.
    assert!(
        !composed.contains(&engine.path().join("content").display().to_string()),
        "engine-private storage appears in what a payload would run under"
    );
}

/// The code shapes a reintroduced credential channel would have: a settings
/// channel spelled as a string, an option override on the frozen command
/// surface, and a reach into the invoking account's own directories. The
/// account configuration is not GIWRI's to read; it is `nix`'s, reached by the
/// child through the `HOME` this process passes on and never by this crate.
const NEEDLES: [&str; 7] = [
    "\"netrc\"",
    "\"NIX_CONFIG\"",
    "\"access-tokens\"",
    "\"--option\"",
    ".join(\".config\")",
    ".join(\".ssh\")",
    ".join(\".aws\")",
];

/// The one file allowed to state one needle, and the reason it is allowed to.
///
/// A file is named by its path relative to the scanned source root, not by its
/// basename: an exemption is a statement about one known file, and a basename
/// would hand the same excuse to any namesake a subdirectory later acquires.
/// Every entry below happens to sit directly beneath `src/`, so every path is
/// a bare file name today and the distinction costs nothing until it matters.
///
/// Every entry but one names a *conformance* statement rather than an adapter
/// usage: a needle written in order to prove it never reaches Nix, or a host
/// configuration a specimen writes so that a real child has something to read.
/// The exception is the resolution module's single forced setting, and it is
/// an exception the scan cannot express: this is a substring scan, so it
/// cannot tell an override that weakens the boundary from the one that holds
/// it open. What can tell them apart is the command surface itself, and
/// `hermetic_store_conformance`'s frozen-surface specimen does: it asserts
/// that exactly one `--option` reaches any invocation and that it is the
/// isolation setting, so a second override — a credential channel, a
/// substituter, anything — fails there rather than passing unnoticed here.
/// No entry may exist without the reason beside it, and
/// [`every_exemption_still_names_something_real`] fails an entry that has
/// stopped matching, so a stale exemption cannot quietly widen the scan's
/// blind spot.
const EXEMPTED: [(&str, &str, &str); 4] = [
    (
        "hermetic_store_resolution.rs",
        "\"--option\"",
        "states the one setting GIWRI forces rather than inherits — the build isolation the \
         account's own configuration must not be able to turn off; the frozen-surface specimen \
         proves no second override joins it",
    ),
    (
        "hermetic_store_conformance.rs",
        "\"--option\"",
        "names the override in a negative assertion: the test proves no invocation carries it",
    ),
    (
        "hermetic_store_least_authority_conformance.rs",
        ".join(\".config\")",
        "this specimen writes the account configuration a real nix child then reads, standing \
         in for a host's own",
    ),
    (
        "hermetic_store_least_authority_conformance.rs",
        "\"netrc\"",
        "the same specimen's netrc, stated by the host and read by the child — never by this \
         crate",
    ),
];

/// Whether the source at `file` — a path relative to the scanned root — may
/// state `needle`, per [`EXEMPTED`].
fn exempted(file: &str, needle: &str) -> bool {
    EXEMPTED
        .iter()
        .any(|(exempt, allowed, _)| *exempt == file && *allowed == needle)
}

/// Every actual credential-reaching usage found anywhere in this crate's own
/// sources — never the modules' prose about why each channel is scrubbed,
/// since that prose necessarily names the channels and a substring scan over
/// it would fail on the very comment stating the law this checks. Comment
/// lines are therefore passed over, exactly as `giwri-sandbox`'s own
/// host-file scan passes over them.
///
/// The whole tree is walked rather than a named pair of adapter files: the
/// claim this scan backs is about the crate, and a claim about the crate that
/// looked at two of its files would be a claim about two of its files. A
/// credential channel reintroduced in a module nobody thought to list is
/// exactly the case a fixed list cannot see.
fn credential_reaching_usages(source: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut scanned = 0_usize;
    let mut unwalked = vec![source.to_path_buf()];
    while let Some(directory) = unwalked.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{} is readable: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("a readable entry").path();
            if path.is_dir() {
                unwalked.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            // Relative to the scanned root, so an exemption excuses the one
            // file it names and never a namesake somewhere below it.
            let file = path
                .strip_prefix(source)
                .expect("every walked path is beneath the scanned root")
                .to_string_lossy()
                .into_owned();
            let text =
                std::fs::read_to_string(&path).expect("every source in the tree is readable");
            scanned += 1;
            for line in text.lines() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for needle in NEEDLES {
                    if line.contains(needle) && !exempted(&file, needle) {
                        found.push(format!("{file}: {needle}"));
                    }
                }
            }
        }
    }
    assert!(
        scanned > 0,
        "no source beneath {} is readable, and a scan that read nothing proves nothing",
        source.display()
    );
    found.sort();
    found.dedup();
    found
}

/// The scanner would not notice a real reintroduction if it could never report
/// one, so this proves the positive case the adapter's own clean sources never
/// exercise — and proves it over a file no allowlist ever named, in a
/// subdirectory, which is the case the two-file scan this replaced was blind
/// to. Prose naming a channel is passed over in the same specimen, so the
/// scan's one exemption from its own needles is measured rather than assumed.
///
/// The same specimen holds both halves of the exemption law: the exempted file
/// states its needle at the path [`EXEMPTED`] names and is passed over, while a
/// namesake of it in a subdirectory states the identical needle and is
/// reported. An exemption excuses one known file, never every file that happens
/// to be called the same thing.
#[test]
fn the_scanner_reports_a_usage_it_actually_finds_in_any_file_of_the_crate() {
    let root = workspace();
    let source = root.path();
    std::fs::write(
        source.join("hermetic_store_tooling.rs"),
        "const NETRC: &str = \"netrc\";\nfn realize() {}\n",
    )
    .expect("a writable fixture file");
    std::fs::write(
        source.join("hermetic_store_resolution.rs"),
        "//! GIWRI never states \"NIX_CONFIG\", and this line says so.\nfn realize() {}\n",
    )
    .expect("a writable fixture file");
    // The exempted file, at the exact path its exemption names: passed over.
    let exempted_usage = "fn read() { let _ = home.join(\".config\"); }\n";
    std::fs::write(
        source.join("hermetic_store_least_authority_conformance.rs"),
        exempted_usage,
    )
    .expect("a writable fixture file");
    let elsewhere = source.join("nested");
    std::fs::create_dir_all(&elsewhere).expect("a writable fixture directory");
    std::fs::write(
        elsewhere.join("a_module_no_allowlist_named.rs"),
        "fn reach() { let _ = home.join(\".ssh\"); }\n",
    )
    .expect("a writable fixture file");
    // A namesake of that exempted file, one directory down, stating the
    // identical needle: reported, because the exemption was never about the
    // name.
    std::fs::write(
        elsewhere.join("hermetic_store_least_authority_conformance.rs"),
        exempted_usage,
    )
    .expect("a writable fixture file");
    std::fs::write(elsewhere.join("not-rust.txt"), "netrc\n").expect("a writable fixture file");

    assert_eq!(
        credential_reaching_usages(source),
        vec![
            "hermetic_store_tooling.rs: \"netrc\"".to_owned(),
            "nested/a_module_no_allowlist_named.rs: .join(\".ssh\")".to_owned(),
            "nested/hermetic_store_least_authority_conformance.rs: .join(\".config\")".to_owned(),
        ],
        "a genuine reintroduction is exactly what this scanner exists to catch, wherever it is"
    );
}

/// A scan that silently skipped an unreadable adapter source would be worse
/// than none: it would report "clean" without having looked.
#[test]
#[should_panic(expected = "is readable")]
fn the_scanner_panics_rather_than_silently_skip_an_unreadable_source() {
    let _ = credential_reaching_usages(Path::new("/var/empty/giwri-no-such-source"));
}

/// A scan over a tree holding no source at all is silence, not a clean bill,
/// and says so.
#[test]
#[should_panic(expected = "proves nothing")]
fn a_scan_that_read_nothing_refuses_to_report_clean() {
    let root = workspace();
    let _ = credential_reaching_usages(root.path());
}

/// An exemption is a stated reason for one file to name one needle. When the
/// statement it excuses is gone, the exemption is a blind spot with nothing
/// behind it, so it must go too.
#[test]
fn every_exemption_still_names_something_real() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (file, needle, why) in EXEMPTED {
        assert!(!why.is_empty(), "{file} states no reason for {needle}");
        let text =
            std::fs::read_to_string(source.join(file)).expect("an exempted source is readable");
        assert!(
            text.lines()
                .any(|line| !line.trim_start().starts_with("//") && line.contains(needle)),
            "{file} no longer states {needle}, so its exemption excuses nothing: {why}"
        );
    }
}

/// The structural half of the containment law, over every source this crate
/// has: it states no cache credential, no settings channel, and no path into
/// the invoking account's own configuration, save the few conformance
/// statements [`EXEMPTED`] names with the reason each is allowed. Whatever a private substituter needs is `nix`'s to read
/// through the `HOME` it is passed, and GIWRI never holds it — which is why
/// there is nothing for a payload surface to leak.
#[test]
fn the_nix_adapter_reaches_no_credential_channel_of_its_own() {
    let usages = credential_reaching_usages(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(
        usages.is_empty(),
        "the adapter must state no credential channel of its own: {usages:?}"
    );
}
