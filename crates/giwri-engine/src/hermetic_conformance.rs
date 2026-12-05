//! The M2.2 O2 laws, measured against a real registry over a real socket.
//!
//! Every test here drives the actual `oci-client` distribution path and the
//! actual `ocirender` merge engine against
//! [`crate::hermetic_registry_fixture`], a registry running in this process on
//! the loopback interface. Nothing contacts a public registry, so the quality
//! gate stays hermetic; and nothing mocks GIWRI's own adapter, so a regression
//! in the composed tooling is caught here rather than by a payload behaving
//! oddly.
//!
//! The one thing this file cannot measure is a *public* registry, which is
//! where TLS, a real anonymous token exchange, and a genuinely multi-platform
//! index live. Those need the network, so they sit in
//! `crates/giwri-engine/tests/public_registry.rs` — outside the library suite
//! the coverage gate measures — are `#[ignore]`d, and print why they skipped,
//! the convention `crates/giwri-sandbox/tests/kernel_isolation.rs` already
//! establishes for measurements a gate cannot make for itself.

use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_blob_cache::sha256_of;
use crate::hermetic_provider::tests::{authority, sourced_graph};
use crate::hermetic_provider::{OciRuntimeProvider, SelectedRealization, select_provider};
use crate::hermetic_registry_fixture::{FixtureRegistry, layer};
use crate::hermetic_resolution::{
    UNAVAILABLE, UNMATERIALIZED, UNREACHABLE, UNRESOLVABLE, UNSUPPORTED_PLATFORM, UNUSABLE,
};
use crate::process_environment::{EffectiveEnvironment, EnvironmentVariableSource};
use crate::runtime_fixture::name;
use crate::runtime_realization::{
    ProviderRefusal, RealizationIdentity, RealizationStrength, RuntimeProvider, RuntimeRealization,
};
use crate::runtime_resolution::{
    HeldRuntimes, ProviderOperationState, ResolutionRequest, RuntimeAcquisition,
    provider_operations, record_runtime_resolution, resolve_runtime,
};
use giwri_domain::{
    ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use oci_client::config::{Architecture, Config as ImageConfig, ConfigFile, Os, Rootfs};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

/// A base layer and a layer above it that deletes across it: one simple
/// whiteout, one opaque directory, and one overwrite.
///
/// This is the spike's §9.3 standing fixture. `ocirender` is the composition's
/// youngest member, so its merge algorithm gets a regression net inside
/// GIWRI's own gate rather than being trusted to a crate's own suite.
fn layered_deletion() -> Vec<Vec<u8>> {
    vec![
        layer(&[
            ("bin/", b""),
            ("bin/tool", b"first"),
            ("etc/", b""),
            ("etc/keep", b"kept"),
            ("opt/", b""),
            ("opt/data/", b""),
            ("opt/data/one", b"one"),
            ("opt/data/two", b"two"),
            ("var/", b""),
            ("var/gone", b"doomed"),
        ]),
        layer(&[
            // An overwrite: the newer layer wins.
            ("bin/tool", b"second"),
            // A simple whiteout: `var/gone` is deleted.
            ("var/.wh.gone", b""),
            // An opaque directory: everything a lower layer put in
            // `opt/data` is hidden, and only what this layer adds survives.
            ("opt/data/.wh..wh..opq", b""),
            ("opt/data/three", b"three"),
        ]),
    ]
}

/// A provider caching beneath a fresh directory, speaking plain HTTP.
fn provider(cache: &Path) -> OciRuntimeProvider {
    OciRuntimeProvider::plainly_under(EnginePrivateLocation::named(cache))
}

/// Realizes `source` through one provider, as a Waking would.
fn realize(
    provider: &OciRuntimeProvider,
    graph: &ValidatedConsumerRitual,
) -> Result<<OciRuntimeProvider as RuntimeProvider>::Realization, ProviderRefusal> {
    provider.realize(&authority(provider, graph))
}

/// Every path beneath `root`, relative and sorted.
fn tree(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).expect("a readable tree") {
            let path = entry.expect("a readable entry").path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.insert(
                path.strip_prefix(root)
                    .expect("every path is beneath the root")
                    .display()
                    .to_string(),
            );
        }
    }
    found
}

fn workspace() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary directory")
}

/// An image configuration document, serialized, with `layers`' own diff IDs
/// and the given platform and `config.Config`.
///
/// This is O4's test seam into `config.Env`/`Entrypoint`/`Cmd`/`Volumes`/
/// `WorkingDir`/`User` and into a declared platform, over the real
/// `oci-client` decode path `hermetic_resolution.rs` reads.
fn config_bytes(
    layers: &[Vec<u8>],
    architecture: Architecture,
    os: Os,
    config: Option<ImageConfig>,
) -> Vec<u8> {
    serde_json::to_vec(&ConfigFile {
        architecture,
        os,
        config,
        rootfs: Rootfs {
            r#type: "layers".to_owned(),
            diff_ids: layers.iter().map(|layer| sha256_of(layer)).collect(),
        },
        ..ConfigFile::default()
    })
    .expect("a config file serializes")
}

/// Not one registry request precedes the durable `RuntimeResolution` that
/// authorizes it.
///
/// R2 already makes this structural — `RuntimeProvider::realize` takes a
/// `ProviderAuthority`, which cannot be built without the `Finalized` of the
/// transaction that admitted the resolution — so this cannot be violated by
/// rearranging code. What it adds is the OCI-shaped measurement of that claim:
/// a registry that counts everything it answers, observed on both sides of the
/// admission. Provider work being *externally observable* is exactly why the
/// ordering law exists, and a socket is where "externally observable" stops
/// being an abstraction.
#[test]
fn not_one_registry_request_precedes_the_durable_resolution() {
    let cache = workspace();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"only")])]);

    let graph = sourced_graph(&registry.reference("v1"));
    let request = ResolutionRequest::new(
        effective_runtime(graph.ritual(), &name("only")).expect("declared Summon"),
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    );
    let provider = provider(cache.path());
    assert_eq!(
        registry.answered(),
        0,
        "constructing a provider contacts nothing"
    );

    // Recording the resolution is what yields the authority, and is the whole
    // of what happens here.
    let (_, authority) = record_runtime_resolution(
        &content,
        &records,
        &provider,
        &request,
        ObservationTimestamp::observe(ClockQuality::Synchronized),
    )
    .expect("the resolution is authorized");
    assert_eq!(
        registry.answered(),
        0,
        "durable authority precedes every registry request, without exception"
    );

    provider
        .realize(&authority)
        .expect("and the provider work follows it");
    assert!(
        registry.answered() > 0,
        "the provider did reach the registry, once it was permitted to"
    );
}

/// A mutable tag resolves to an exact immutable identity, recorded before any
/// Waking; the realization identity is the platform manifest digest; and the
/// merged tree is the one the layers describe, with no whiteout residue.
#[test]
fn a_mutable_tag_resolves_to_an_exact_immutable_realization() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let published = registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));

    let provider = provider(cache.path());
    let realization = realize(&provider, &graph).expect("the fixture image realizes");

    assert_eq!(realization.class(), &name("oci-rootfs"));
    assert_eq!(
        realization.identity(),
        &RealizationIdentity::Strong(
            crate::runtime_realization::ProviderText::new(&published.digest)
                .expect("a digest is statable")
        ),
        "the realization identity is the exact manifest digest the tag resolved to"
    );
    assert_eq!(
        realization.identity().strength(),
        RealizationStrength::Strong
    );

    // Source, platform, and tool provenance — and no executor-local path.
    let provenance = realization.provenance();
    assert_eq!(
        provenance.get(&name("source")).map(ToString::to_string),
        Some(registry.reference("v1")),
        "the authored reference is retained verbatim, mutable tag and all"
    );
    assert_eq!(
        provenance
            .get(&name("layer-count"))
            .map(ToString::to_string),
        Some("2".to_owned())
    );
    assert!(
        provenance
            .get(&name("config-digest"))
            .is_some_and(|digest| digest.as_str().starts_with("sha256:"))
    );
    assert_eq!(
        provenance
            .get(&name("distribution-tool"))
            .map(ToString::to_string),
        Some("oci-client 0.17".to_owned())
    );
    assert_eq!(
        provenance
            .get(&name("application-tool"))
            .map(ToString::to_string),
        Some("ocirender 0.2.2".to_owned())
    );
    assert_eq!(
        provenance.get(&name("resolved-index-digest")),
        None,
        "a reference that never went through an index records no index digest"
    );
    assert!(realization.platform().get(&name("os")).is_some());
    assert!(realization.platform().get(&name("architecture")).is_some());
    assert!(
        realization.environment().is_empty(),
        "admitting the image's own environment defaults is O4's question, not O2's"
    );

    // The materialized tree: exactly what the two layers describe.
    let root = realization.userspace()[0].source().to_path_buf();
    assert_eq!(realization.userspace()[0].target(), Path::new("/"));
    let merged = tree(&root);
    assert_eq!(
        fs::read(root.join("bin/tool")).expect("the overwrite survived"),
        b"second",
        "the newer layer wins an overwrite"
    );
    assert!(merged.contains("etc/keep"), "an untouched file survives");
    assert!(
        !merged.contains("var/gone"),
        "a simple whiteout deletes across layers"
    );
    assert!(merged.contains("var"), "and leaves the directory behind");
    assert!(
        merged.contains("opt/data/three"),
        "an opaque directory keeps what the layer that opened it added"
    );
    assert!(
        !merged.contains("opt/data/one") && !merged.contains("opt/data/two"),
        "and hides everything a lower layer had put there"
    );
    assert!(
        merged.iter().all(|path| !path.contains(".wh.")),
        "zero whiteout residue reaches the realized tree: {merged:?}"
    );

    // Provenance carries no executor-local path, however convenient one might
    // seem: `RealizationFacts` cannot reach `userspace` at all.
    let facts = crate::runtime_realization::RealizationFacts::of(&realization);
    let recorded = format!("{facts:?}");
    assert!(
        !recorded.contains(&cache.path().display().to_string()),
        "an unpack directory is not durable identity"
    );

    // And availability is the local tree, which is what lets one result
    // support many Wakings.
    assert!(provider.available(&realization));
    fs::remove_dir_all(&root).expect("the cache is ours");
    assert!(
        !provider.available(&realization),
        "a swept cache means the next Waking needs a new authoritative operation"
    );
}

/// An index and the platform manifest below it are two different immutable
/// digests. Both authored forms record the *same* realization identity — the
/// platform manifest — and different authored sources.
#[test]
fn an_index_and_a_manifest_source_record_one_identity_and_two_sources() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let manifest = registry.publish_image(None, vec![layer(&[("bin/tool", b"only")])]);
    let index = registry.publish_index(Some("multi"), &manifest);
    assert_ne!(index.digest, manifest.digest);

    let provider = provider(cache.path());
    let through_index = realize(
        &provider,
        &sourced_graph(&registry.digest_reference(&index.digest)),
    )
    .expect("an index-digest source realizes");
    let through_manifest = realize(
        &provider,
        &sourced_graph(&registry.digest_reference(&manifest.digest)),
    )
    .expect("a manifest-digest source realizes");

    assert_eq!(
        through_index.identity(),
        through_manifest.identity(),
        "both authored forms obtained the same platform userspace, so they \
         record the same realization identity"
    );
    assert!(
        through_index
            .identity()
            .establishes_equivalence(through_manifest.identity())
    );
    assert_ne!(
        through_index.provenance().get(&name("source")),
        through_manifest.provenance().get(&name("source")),
        "and two different authored references, both retained"
    );

    assert_eq!(
        through_index
            .provenance()
            .get(&name("resolved-index-digest"))
            .map(ToString::to_string),
        Some(index.digest.clone()),
        "the index the reference went through is retained as provenance, \
         where nothing compares it"
    );
    assert_eq!(
        through_manifest
            .provenance()
            .get(&name("resolved-index-digest")),
        None
    );
    assert_ne!(
        through_index.identity(),
        &RealizationIdentity::Strong(
            crate::runtime_realization::ProviderText::new(&index.digest).expect("statable")
        ),
        "the identity is never the index digest: two architectures resolving \
         one index did not obtain one userspace"
    );
}

/// An immutable digest source cannot drift. Either the same digest, or a
/// truthful failure — never a substitution.
#[test]
fn an_immutable_digest_source_cannot_drift() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let first = registry.publish_image(Some("pinned"), vec![layer(&[("bin/tool", b"first")])]);
    let graph = sourced_graph(&registry.digest_reference(&first.digest));
    let provider = provider(cache.path());

    let before = realize(&provider, &graph).expect("the pinned digest realizes");

    // Move every tag in the registry and publish something else. The pinned
    // reference names content, not a name, so it is unmoved.
    let second = registry.publish_image(Some("pinned"), vec![layer(&[("bin/tool", b"second")])]);
    assert_ne!(first.digest, second.digest);

    let after = realize(&provider, &graph).expect("the pinned digest still realizes");
    assert_eq!(
        before.identity(),
        after.identity(),
        "an immutable source resolves to the same realization or fails"
    );

    // And when the content it names is gone, it fails rather than resolving to
    // whatever the registry now has.
    registry
        .catalogue()
        .refuse(&format!("/manifests/{}", first.digest), 404);
    let refusal = realize(&provider, &graph).expect_err("the pinned content is gone");
    assert_eq!(refusal.code(), &name(UNRESOLVABLE));
    assert_eq!(
        refusal
            .provenance()
            .get(&name("source"))
            .map(ToString::to_string),
        Some(registry.digest_reference(&first.digest))
    );
}

/// The spike's §6.3 nuance, as behaviour: a mutable tag may resolve AAA for
/// one Waking and BBB after reacquisition or retry. Both historical results
/// are retained, and each Waking points at the result it actually used.
#[test]
fn a_mutable_tag_may_resolve_differently_and_both_results_are_retained() {
    let cache = workspace();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let registry = FixtureRegistry::start();

    let first = registry.publish_image(Some("latest"), vec![layer(&[("bin/tool", b"AAA")])]);
    let graph = sourced_graph(&registry.reference("latest"));
    let runtime = effective_runtime(graph.ritual(), &name("only")).expect("declared Summon");
    let request = ResolutionRequest::new(
        runtime,
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    );
    let provider = provider(cache.path());

    let mut held = HeldRuntimes::new();
    let (acquisition, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("the tag resolves");
    assert_eq!(acquisition, RuntimeAcquisition::Resolved);
    let first_result = obtained.result();
    let first_root = obtained.realization().userspace()[0].source().to_path_buf();

    // A second Waking under the same still-available realization performs no
    // provider work at all: one successful result, many Wakings.
    let (reused, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("the realization is still here");
    assert_eq!(reused, RuntimeAcquisition::Reused);
    assert_eq!(obtained.result(), first_result);

    // Now the tag moves, and this executor loses what it held — a swept cache,
    // a fresh executor, a resume elsewhere. The next Waking performs a new
    // authoritative operation constrained by the pinned *definition*, never by
    // the previous realization.
    let second = registry.publish_image(None, vec![layer(&[("bin/tool", b"BBB")])]);
    registry.catalogue().retag("latest", &second);
    assert_ne!(first.digest, second.digest);
    fs::remove_dir_all(&first_root).expect("the cache is ours");

    let (reacquired, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("the moved tag resolves");
    assert_eq!(reacquired, RuntimeAcquisition::Resolved);
    let second_result = obtained.result();
    assert_ne!(
        first_result, second_result,
        "a new authoritative operation produced a new result"
    );

    // Both results are retained, each naming the realization it obtained, and
    // neither reinterpreted by the other.
    let operations = provider_operations(&content, &records).expect("recorded history reads");
    let recorded = format!("{operations:?}");
    assert!(
        recorded.contains(&first.digest) && recorded.contains(&second.digest),
        "both historical realizations are retained: {recorded}"
    );
    assert_eq!(
        operations.len(),
        2,
        "the reused Waking performed no provider work"
    );
    assert!(
        operations
            .iter()
            .all(|operation| operation.state().authorizes_waking())
    );
}

/// A provider failure records a failed result and authorizes zero Wakings.
/// The refusal codes deliberately do not promise to distinguish "absent" from
/// "unauthorized" — registries conflate them — but do distinguish a registry
/// that answered from one that never did.
#[test]
fn a_provider_failure_records_a_failed_result_and_no_waking() {
    let cache = workspace();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"only")])]);

    let graph = sourced_graph(&registry.reference("v1"));
    let runtime = effective_runtime(graph.ritual(), &name("only")).expect("declared Summon");
    let request = ResolutionRequest::new(
        runtime,
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    );
    let provider = provider(cache.path());

    for status in [401_u16, 404] {
        registry.catalogue().refuse("/manifests/v1", status);
        let failure = resolve_runtime(
            &content,
            &records,
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect_err("the registry did not yield the reference");
        assert!(
            failure.to_string().contains(UNRESOLVABLE),
            "a registry conflates absence with denial, so status {status} \
             reaches one code: {failure}"
        );
    }

    // Every operation is recorded, every one failed, and not one authorizes a
    // Waking.
    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), 2);
    for operation in &operations {
        assert!(matches!(
            operation.state(),
            ProviderOperationState::Failed { .. }
        ));
        assert!(!operation.state().authorizes_waking());
        assert!(
            !operation.state().proves_payload_ran(),
            "provider ambiguity is never Waking ambiguity"
        );
    }
}

/// A registry that never answered is distinguished from one that answered
/// without yielding the reference.
#[test]
fn a_registry_that_never_answered_is_distinguished_from_one_that_refused() {
    let cache = workspace();
    let authority_text = {
        let registry = FixtureRegistry::start();
        registry.reference("v1")
        // The registry stops listening here.
    };

    let refusal = realize(&provider(cache.path()), &sourced_graph(&authority_text))
        .expect_err("nothing is listening");
    assert_eq!(refusal.code(), &name(UNREACHABLE));
}

/// Content the registry named but could not supply, or supplied wrongly, is a
/// refusal rather than a realization built from whatever arrived.
#[test]
fn content_that_cannot_be_obtained_or_does_not_verify_is_refused() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let layer_digest = sha256_of(&layers[0]);
    registry.publish_image(Some("v1"), layers);
    let graph = sourced_graph(&registry.reference("v1"));
    let provider = provider(cache.path());

    registry
        .catalogue()
        .refuse(&format!("/blobs/{layer_digest}"), 404);
    let missing = realize(&provider, &graph).expect_err("the layer is gone");
    assert_eq!(missing.code(), &name(UNAVAILABLE));

    registry.catalogue().refuse("/blobs/nothing-matches", 404);
    registry
        .catalogue()
        .corrupt(&layer_digest, b"not what was asked for".to_vec());
    let corrupt = realize(&provider, &graph).expect_err("the bytes do not hash to the digest");
    assert_eq!(
        corrupt.code(),
        &name(UNAVAILABLE),
        "content is trusted only after it agrees with the digest that named it"
    );
}

/// A registry that answers with something this provider cannot realize is
/// refused, rather than realized approximately.
#[test]
fn a_response_this_provider_cannot_realize_is_refused() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let provider = provider(cache.path());

    let empty = registry.publish_image(Some("empty"), Vec::new());
    let refusal = realize(&provider, &sourced_graph(&registry.reference("empty")))
        .expect_err("an image with no layers realizes no userspace");
    assert_eq!(refusal.code(), &name(UNUSABLE));
    assert_ne!(empty.digest, "");

    // A reference this provider's own grammar accepts and the distribution
    // protocol does not. GIWRI's repository rule admits `-` anywhere in a
    // component, because `localhost:5000/my-base` must parse; the
    // distribution grammar requires every path component to *begin* with an
    // alphanumeric and treats a separator as something between two of them.
    // Only the distribution library can judge that, so the refusal arrives
    // here — still the reference's own, before anything is contacted.
    //
    // Length is no longer one of these cases: a component over the
    // specification's 255 characters is refused where it is authored, by
    // `giwri_grammar::runtime_source`'s
    // `a_reference_longer_than_a_registry_accepts_is_refused_at_its_boundary`.
    assert_eq!(
        realize(&provider, &sourced_graph("example.test/-base"))
            .expect_err("no registry names a repository component starting with '-'")
            .code(),
        &name(UNUSABLE)
    );

    // A configuration document the registry served exactly as promised, and
    // which is nonetheless not one this provider can read. Verification cannot
    // catch this, because nothing was corrupted.
    registry.publish_image_with_config(
        Some("undescribed"),
        vec![layer(&[("bin/tool", b"only")])],
        b"not a configuration document".to_vec(),
    );
    assert_eq!(
        realize(
            &provider,
            &sourced_graph(&registry.reference("undescribed"))
        )
        .expect_err("the configuration says nothing this provider can record")
        .code(),
        &name(UNUSABLE),
        "a provider that cannot state the platform it realized must refuse \
         rather than guess one"
    );

    // A layer no decompressor answers to: the content arrives, and layer
    // application is what fails.
    registry.publish_image_with(
        Some("exotic"),
        vec![layer(&[("bin/tool", b"only")])],
        "application/vnd.oci.image.layer.v1.tar+brotli",
    );
    let unmerged = realize(&provider, &sourced_graph(&registry.reference("exotic")))
        .expect_err("no decompressor answers to that media type");
    assert_eq!(unmerged.code(), &name(UNMATERIALIZED));
    assert!(
        unmerged
            .provenance()
            .get(&name("detail"))
            .is_some_and(|detail| !detail.as_str().is_empty()),
        "a refusal explains itself in the vocabulary a success uses"
    );
}

/// A cache that cannot be written explains itself, and produces no
/// realization.
#[test]
fn a_cache_that_cannot_be_written_refuses_rather_than_realizing() {
    use std::os::unix::fs::PermissionsExt as _;

    let workspace = workspace();
    let cache = workspace.path().join("readonly");
    fs::create_dir_all(&cache).expect("a directory");
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"only")])]);
    let graph = sourced_graph(&registry.reference("v1"));

    let provider = provider(&cache);
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o555)).expect("ours");
    let refusal = realize(&provider, &graph).expect_err("nothing can be cached");
    fs::set_permissions(&cache, fs::Permissions::from_mode(0o755)).expect("restored");

    assert_eq!(refusal.code(), &name(UNAVAILABLE));
    assert!(realize(&provider, &graph).is_ok(), "and it recovers");
}

/// Content that arrived and still could not become a tree is materialization's
/// failure, reported as such rather than as content the registry failed to
/// supply.
#[test]
fn a_root_filesystem_that_cannot_be_written_refuses_at_materialization() {
    use std::os::unix::fs::PermissionsExt as _;

    let cache = workspace();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));
    let provider = provider(cache.path());

    // One clean realization first, so every layer blob is held and verified.
    // Acquisition then has nothing left to do, and what fails below is layer
    // application alone.
    let realized = realize(&provider, &graph).expect("realizes");
    let published = realized.userspace()[0].source().to_path_buf();
    let roots = published.parent().expect("a published tree has a parent");

    fs::remove_dir_all(&published).expect("the cache is ours");
    fs::set_permissions(roots, fs::Permissions::from_mode(0o555)).expect("ours");
    let refused = realize(&provider, &graph).expect_err("no tree can be written");
    fs::set_permissions(roots, fs::Permissions::from_mode(0o755)).expect("restored");
    assert_eq!(
        refused.code(),
        &name(UNMATERIALIZED),
        "content that arrived and could not be applied is not content that \
         failed to arrive"
    );

    // And publication itself: the merge succeeds, and the name the tree must
    // be published under is occupied by something that is not a tree. An
    // occupant like that is never mistaken for a materialized root filesystem
    // — it is simply in the way, and refused rather than worked around.
    fs::write(&published, b"in the way").expect("the cache is ours");
    assert_eq!(
        realize(&provider, &graph)
            .expect_err("the published name is occupied")
            .code(),
        &name(UNMATERIALIZED)
    );

    fs::remove_file(&published).expect("the cache is ours");
    assert!(realize(&provider, &graph).is_ok(), "and it recovers");
}

/// A realization already materialized is reused from the cache rather than
/// merged again — the property that makes M2.1's local reuse law worth
/// anything for a strong realization.
#[test]
fn an_already_materialized_root_filesystem_is_not_merged_again() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let published = registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));

    let first = provider(cache.path());
    let before = realize(&first, &graph).expect("realizes");
    let root = before.userspace()[0].source().to_path_buf();
    fs::write(root.join("witness"), b"not rebuilt").expect("the cache is ours");

    // A second provider over the same cache root: a fresh executor process,
    // the same disk.
    let second = provider(cache.path());
    let after = realize(&second, &graph).expect("realizes again");
    assert_eq!(before.identity(), after.identity());
    assert_eq!(after.userspace()[0].source(), root);
    assert!(
        root.join("witness").exists(),
        "a materialized tree named by its manifest digest is reused, not rebuilt"
    );
    assert_ne!(published.digest, "");
}

/// Registry credentials are unreachable from anything durable. Nothing in a
/// recorded result, successful or failed, carries credential text — by
/// construction, since the resolution path never returns one and
/// `RealizationFacts` reads only class, identity, platform, and provenance.
#[test]
fn no_credential_text_reaches_any_durable_record() {
    let cache = workspace();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"only")])]);

    let graph = sourced_graph(&registry.reference("v1"));
    let runtime = effective_runtime(graph.ritual(), &name("only")).expect("declared Summon");
    let request = ResolutionRequest::new(
        runtime,
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    );
    let provider = provider(cache.path());

    resolve_runtime(
        &content,
        &records,
        &provider,
        &request,
        ClockQuality::Synchronized,
    )
    .expect("realizes");
    registry.catalogue().refuse("/manifests/v1", 401);
    drop(resolve_runtime(
        &content,
        &records,
        &provider,
        &request,
        ClockQuality::Synchronized,
    ));

    let recorded = format!(
        "{:?}",
        provider_operations(&content, &records).expect("recorded history reads")
    );
    for credential in [
        "Authorization",
        "Bearer",
        "Basic",
        "password",
        "docker/config.json",
        ".docker",
    ] {
        assert!(
            !recorded.contains(credential),
            "durable history must carry no credential vocabulary, found {credential}"
        );
    }
}

/// The generic executor's own routing still reaches an OCI realization
/// through the provider-neutral seam, with nothing about OCI in its types.
#[test]
fn the_provider_neutral_seam_carries_an_oci_realization() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"only")])]);
    let graph = sourced_graph(&registry.reference("v1"));
    let definition = graph.runtime(&name("only")).expect("declared Summon");

    // Routing hands back an https-speaking provider, which cannot reach the
    // plain-HTTP fixture — so this asserts the routing and the refusal, and
    // the realization itself is asserted through the plain-HTTP provider.
    let routed = select_provider(
        definition,
        &EnginePrivateLocation::named(cache.path()),
        cache.path(),
        crate::provider_history::ProviderHistory::detached(),
    );
    assert_eq!(routed.provider(), &name("oci"));
    assert!(routed.realize(&authority(&routed, &graph)).is_err());

    let direct = provider(cache.path());
    let realization = SelectedRealization::Oci(realize(&direct, &graph).expect("realizes"));
    assert_eq!(realization.class(), &name("oci-rootfs"));
    assert_eq!(
        realization.identity().strength(),
        RealizationStrength::Strong
    );
    assert_eq!(realization.userspace().len(), 1);
    assert_eq!(realization.environment(), []);
    assert!(!realization.platform().is_empty());
    assert!(!realization.provenance().is_empty());
    assert_eq!(
        realization.provider_input(),
        None,
        "an image names no input"
    );
    assert!(
        routed.available(&realization),
        "availability is the local tree, so a second provider over the same \
         cache root can still supply this realization"
    );

    // A different executor holds nothing, and is not wrong about anything: it
    // simply performs its own authoritative operation.
    let elsewhere = workspace();
    assert!(
        !select_provider(
            definition,
            &EnginePrivateLocation::named(elsewhere.path()),
            elsewhere.path(),
            crate::provider_history::ProviderHistory::detached(),
        )
        .available(&realization),
        "a fresh executor's cache holds no tree, so the next Waking needs a \
         new authoritative operation"
    );

    // And a provider is never asked about a realization it did not produce:
    // the mismatched pairing answers `false` rather than reaching into a
    // realization of the wrong shape.
    let bootstrap = select_provider(
        crate::hermetic_provider::tests::bootstrap_graph()
            .runtime(&name("only"))
            .expect("declared Summon"),
        &EnginePrivateLocation::named(cache.path()),
        cache.path(),
        crate::provider_history::ProviderHistory::detached(),
    );
    assert!(!bootstrap.available(&realization));
}

/// O4: an image whose config declares a platform other than this host's is
/// refused at resolution, never silently materialized as though it were
/// usable — the client's default `platform_resolver` already filters an
/// index, so this is the remaining single-manifest case.
#[test]
fn an_image_declaring_a_mismatched_platform_is_refused() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let config = config_bytes(
        &layers,
        Architecture::Other("bogus-arch".to_owned()),
        Os::default(),
        None,
    );
    registry.publish_image_with_config(Some("wrong-arch"), layers, config);

    let provider = provider(cache.path());
    let refused = realize(&provider, &sourced_graph(&registry.reference("wrong-arch")))
        .expect_err("a userspace built for another architecture cannot execute here");
    assert_eq!(refused.code(), &name(UNSUPPORTED_PLATFORM));
    assert!(
        refused
            .provenance()
            .get(&name("detail"))
            .is_some_and(|detail| detail.as_str().contains("bogus-arch")),
        "the refusal explains which platform the image declared"
    );
}

/// O4: the image's own `Env` entries become this realization's provider-
/// default environment contribution, and compose beneath the Runtime's
/// authored `env` through M2.1's `EffectiveEnvironment::compose` — an
/// authored entry always wins a name collision, and the composed key set is
/// closed to exactly what the two sources named, so no ambient engine
/// variable can appear.
#[test]
fn image_env_becomes_the_provider_default_and_authored_env_wins_a_collision() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let config = config_bytes(
        &layers,
        Architecture::default(),
        Os::default(),
        Some(ImageConfig {
            env: Some(vec![
                "FROM_IMAGE=image-value".to_owned(),
                "SHARED=image-shared".to_owned(),
            ]),
            ..ImageConfig::default()
        }),
    );
    registry.publish_image_with_config(Some("with-env"), layers, config);

    let provider = provider(cache.path());
    let realization =
        realize(&provider, &sourced_graph(&registry.reference("with-env"))).expect("realizes");

    let provider_default: BTreeMap<String, String> = realization
        .environment()
        .iter()
        .map(|contribution| {
            (
                contribution.name().as_str().to_owned(),
                contribution.value().as_str().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        provider_default,
        BTreeMap::from([
            ("FROM_IMAGE".to_owned(), "image-value".to_owned()),
            ("SHARED".to_owned(), "image-shared".to_owned()),
        ])
    );

    let authored = BTreeMap::from([
        ("SHARED".to_owned(), "authored-shared".to_owned()),
        ("AUTHORED_ONLY".to_owned(), "x".to_owned()),
    ]);
    let composed = EffectiveEnvironment::compose(&provider_default, &authored);

    assert_eq!(
        composed.as_process_environment(),
        BTreeMap::from([
            ("FROM_IMAGE".to_owned(), "image-value".to_owned()),
            ("SHARED".to_owned(), "authored-shared".to_owned()),
            ("AUTHORED_ONLY".to_owned(), "x".to_owned()),
        ]),
        "authored wins the collision, and the composed key set is closed to \
         exactly the image's and the author's own entries -- no ambient \
         engine variable is present"
    );
    assert_eq!(
        composed.source_of("SHARED"),
        Some(EnvironmentVariableSource::Authored)
    );
    assert_eq!(
        composed.source_of("FROM_IMAGE"),
        Some(EnvironmentVariableSource::ProviderDefault)
    );
}

/// O4: an `Env` entry with no `=` at all is skipped rather than guessed at,
/// and only its count — never its text — is recorded, so it is never mistaken
/// for something this provider honoured.
#[test]
fn malformed_image_env_entries_are_skipped_and_recorded_as_a_count_only() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let config = config_bytes(
        &layers,
        Architecture::default(),
        Os::default(),
        Some(ImageConfig {
            env: Some(vec!["GOOD=ok".to_owned(), "NO_EQUALS_SIGN".to_owned()]),
            ..ImageConfig::default()
        }),
    );
    registry.publish_image_with_config(Some("malformed-env"), layers, config);

    let provider = provider(cache.path());
    let realization = realize(
        &provider,
        &sourced_graph(&registry.reference("malformed-env")),
    )
    .expect("realizes: a malformed advisory line is not a hard refusal");

    assert_eq!(realization.environment().len(), 1);
    assert_eq!(realization.environment()[0].name().as_str(), "GOOD");
    assert_eq!(
        realization
            .provenance()
            .get(&name("image-env-malformed-count"))
            .map(|value| value.as_str().to_owned()),
        Some("1".to_owned())
    );
    assert!(
        realization
            .provenance()
            .iter()
            .all(|(_, value)| !value.as_str().contains("NO_EQUALS_SIGN")),
        "the malformed line's own text is never carried into a durable fact"
    );
}

/// O4's non-adoption law, proved at the one boundary through which image
/// configuration could ever reach a payload: `Entrypoint`, `Cmd`, `Volumes`,
/// `WorkingDir`, and `User` do not appear anywhere in the realization this
/// provider hands back — not in its environment, not in its platform facts,
/// not in its provenance — and the identifying tokens below are the only
/// content of the config's `Env`, unlike the other five.
///
/// The generic executor's own argv comes from the authored Summon's
/// `command`, its working directory from `giwri-sandbox`'s own view
/// semantics, and it never asks a [`RuntimeRealization`] for any of the five:
/// the trait carries no such method at all. This realization-level proof is
/// therefore already the whole of what could be adopted; a sandboxed rootfs
/// still awaits O3.
#[test]
fn entrypoint_cmd_volumes_workingdir_and_user_are_never_adopted() {
    let cache = workspace();
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[("bin/tool", b"only")])];
    let config = config_bytes(
        &layers,
        Architecture::default(),
        Os::default(),
        Some(ImageConfig {
            entrypoint: Some(vec!["MAGIC_ENTRYPOINT_TOKEN".to_owned()]),
            cmd: Some(vec!["MAGIC_CMD_TOKEN".to_owned()]),
            volumes: Some(HashSet::from(["MAGIC_VOLUME_TOKEN".to_owned()])),
            working_dir: Some("MAGIC_WORKDIR_TOKEN".to_owned()),
            user: Some("MAGIC_USER_TOKEN".to_owned()),
            env: Some(vec!["KEPT=env-is-the-only-honoured-field".to_owned()]),
            ..ImageConfig::default()
        }),
    );
    registry.publish_image_with_config(Some("ignored-fields"), layers, config);

    let provider = provider(cache.path());
    let realization = realize(
        &provider,
        &sourced_graph(&registry.reference("ignored-fields")),
    )
    .expect("realizes");

    for token in [
        "MAGIC_ENTRYPOINT_TOKEN",
        "MAGIC_CMD_TOKEN",
        "MAGIC_VOLUME_TOKEN",
        "MAGIC_WORKDIR_TOKEN",
        "MAGIC_USER_TOKEN",
    ] {
        assert!(
            realization
                .environment()
                .iter()
                .all(|contribution| contribution.name().as_str() != token
                    && contribution.value().as_str() != token),
            "{token} must never appear in the contributed environment"
        );
        assert!(
            realization
                .platform()
                .iter()
                .all(|(_, value)| value.as_str() != token),
            "{token} must never appear as a platform fact"
        );
        assert!(
            realization
                .provenance()
                .iter()
                .all(|(_, value)| value.as_str() != token),
            "{token} must never appear as provenance -- an ignored field is \
             never recorded as if it had been honoured"
        );
    }
    assert_eq!(
        realization.environment().len(),
        1,
        "Env is the only one of the six fields this provider reads"
    );
    assert_eq!(realization.environment()[0].name().as_str(), "KEPT");
}

// The one thing this file cannot measure is a public registry: TLS, a real
// anonymous token exchange, and a real multi-platform index. Those need the
// network, so they live in `tests/public_registry.rs` — outside the library
// suite the coverage gate measures — are `#[ignore]`d, and print why they
// skipped, exactly as `crates/giwri-sandbox/tests/kernel_isolation.rs` does
// for measurements a host may refuse to supply.

/// The reclamation half of the materialized root's story, over the real
/// registry.
///
/// Releasing `roots/<manifest>` leaves `blobs/` entirely alone, so the next
/// realization rebuilds the tree from bytes already verified here. With the
/// blobs gone too, it re-pulls them from the authored reference. Which of
/// those two happened is invisible to the Waking either way: it gets the same
/// realization identity, or a truthful refusal from a registry that can no
/// longer serve it.
#[test]
fn a_released_materialization_is_rebuilt_from_cached_blobs_and_repulled_when_they_are_not() {
    let cache = workspace();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));
    let provider = provider(cache.path());

    let obtained = resolve_runtime(
        &content,
        &records,
        &provider,
        &ResolutionRequest::new(
            effective_runtime(graph.ritual(), &name("only")).expect("declared Summon"),
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        ),
        ClockQuality::Unknown,
    )
    .expect("the reference realizes");
    let root = obtained.realization().userspace()[0].source().to_path_buf();
    let blobs = cache.path().join("blobs");
    assert!(root.is_dir() && blobs.is_dir());

    let long_after = ObservationTimestamp::new(
        ObservationTimestamp::observe(ClockQuality::Unknown).utc_ms() + 365 * 86_400_000,
        ClockQuality::Unknown,
    );
    let threshold =
        crate::runtime_cache_reclamation::IdleThreshold::of_days(7).expect("a threshold");
    let released = crate::runtime_cache_reclamation::stage_reclamation(
        &content,
        &records,
        &EnginePrivateLocation::named(cache.path()),
        threshold,
        long_after,
    )
    .expect("the recorded history reads")
    .remove();

    assert_eq!(
        released.counted(crate::runtime_cache_reclamation::Disposition::Released),
        1
    );
    assert!(!root.exists(), "the materialized tree is released");
    assert!(
        std::fs::read_dir(&blobs).expect("a readable cache").count() > 0,
        "and every verified layer blob is exactly where it was"
    );

    let rebuilt = realize(&provider, &graph).expect("the tree is materialized again");
    assert_eq!(rebuilt.identity(), obtained.realization().identity());

    fs::remove_dir_all(&root).expect("the cache is ours");
    fs::remove_dir_all(&blobs).expect("the cache is ours");
    let repulled = realize(&provider, &graph).expect("the layers are fetched again");
    assert_eq!(repulled.identity(), obtained.realization().identity());

    let unreachable = {
        let gone = FixtureRegistry::start();
        let reference = gone.reference("v1");
        drop(gone);
        reference
    };
    fs::remove_dir_all(&root).expect("the cache is ours");
    assert_eq!(
        realize(&provider, &sourced_graph(&unreachable))
            .expect_err("a registry that no longer serves it")
            .code(),
        &name(UNREACHABLE),
        "a reference that can no longer be served refuses truthfully rather than \
         yielding an approximation"
    );
}

/// The provider an awakening project actually composes: caching beneath the
/// engine-private root of a project the invocation *holds*, derived exactly as
/// `Executor` derives it, but speaking plain HTTP to the loopback fixture.
fn anchored_provider(anchored: &crate::ProjectAnchor) -> OciRuntimeProvider {
    let cache = crate::MaterializationCache::under_anchored(anchored);
    OciRuntimeProvider::plainly_under(crate::runtime_cache_reclamation::provider_cache_beneath(
        cache.engine_root(),
    ))
}

/// The projection source a realization hands the sandbox is read by the
/// sandbox helper, which is a separately executed program. A
/// `/proc/self/fd/<n>` name — what an anchored project's caches are rooted at —
/// resolves against *that* program's descriptor table, where it names nothing
/// or something else, and the shipped OCI example failed at runtime projection
/// with `ENOTDIR` for exactly that reason. So the name is put to a separately
/// executed program here, the same way the helper meets it.
#[test]
fn a_realization_beneath_a_held_project_names_a_root_another_program_can_resolve() {
    let project = workspace();
    let anchored = crate::ProjectAnchor::open(project.path()).expect("the project opens");
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));

    let realization =
        realize(&anchored_provider(&anchored), &graph).expect("the fixture image realizes");
    let source = realization.userspace()[0].source().to_path_buf();

    let resolved_elsewhere = std::process::Command::new("/bin/sh")
        .args(["-c", "test -f \"$1/bin/tool\"", "sh"])
        .arg(&source)
        .status()
        .expect("a shell runs");
    assert!(
        resolved_elsewhere.success(),
        "the root must be named so that a program not sharing this process's descriptor \
         table resolves it"
    );
    let project_name = fs::canonicalize(project.path()).expect("the project has a canonical name");
    assert_eq!(
        source
            .strip_prefix(&project_name)
            .ok()
            .map(Path::to_path_buf),
        Some(Path::new(".giwri/runtime/roots").join(source.file_name().expect("a root name"))),
        "the name is the held project's own, not a descriptor alias"
    );
}

/// A materialized root is handed out only when it is reached through the
/// engine-composed remainder without a link. The cache's reuse check reads
/// the root by pathname, so a `runtime` directory replaced by a link into
/// another project's would otherwise hand that project's tree to this one's
/// sandbox.
#[test]
fn a_root_reached_through_a_link_in_the_engine_remainder_is_refused() {
    let elsewhere = workspace();
    let registry = FixtureRegistry::start();
    registry.publish_image(Some("v1"), layered_deletion());
    let graph = sourced_graph(&registry.reference("v1"));
    let honest = OciRuntimeProvider::plainly_under(
        crate::runtime_cache_reclamation::provider_cache_root(elsewhere.path()),
    );
    realize(&honest, &graph).expect("the other project materializes the root");

    let project = workspace();
    fs::create_dir(project.path().join(".giwri")).expect("this project's engine root");
    std::os::unix::fs::symlink(
        elsewhere.path().join(".giwri/runtime"),
        project.path().join(".giwri/runtime"),
    )
    .expect("a link where the provider cache belongs");
    let anchored = crate::ProjectAnchor::open(project.path()).expect("the project opens");

    let refusal = realize(&anchored_provider(&anchored), &graph)
        .expect_err("the root behind the link is not this project's");
    assert_eq!(refusal.code(), &name(UNMATERIALIZED));
}
