//! The M2.3 N5 laws: two materially unlike providers, one generic lifecycle,
//! and no equality between them that neither provider claimed.
//!
//! `agent-plans/2026-08-27-m2.3-nix-runtime-provider-plan.md` §2 states the
//! thesis this file exists to measure:
//!
//! > **M2.2 proves that GIWRI can run hermetic userspace. M2.3 proves that
//! > "Runtime realization" did not quietly become "container rootfs."**
//!
//! N3 and N4 each found the generic surface they needed already neutral and
//! said so. That is a per-slice observation; this is where it becomes a
//! measured, regression-guarded property, and it is measured in three
//! deliberately different ways.
//!
//! ```text
//! mechanical    identifier scans over the generic crates
//!               (crate::runtime_realization's two self-tests)
//!
//! behavioural   one generic driver, two real adapters
//!               (drive, below: no branch on provider anywhere in it)
//!
//! negative      nothing equates the two, at any layer that could
//! ```
//!
//! # Why one driver rather than two matched tests
//!
//! [`drive`] is generic over [`RuntimeProvider`] and contains no `match`, no
//! provider name, and no realization-shape test. It is monomorphized twice and
//! that is the whole proof: if the OCI path and the Nix path needed different
//! generic code, this function could not exist. Two hand-written tests
//! asserting matching outcomes would prove only that two authors wrote matching
//! assertions.
//!
//! Both halves run against the adapters' own hermetic fixtures — a real
//! registry over a real socket, and a Nix that answers from a script — because
//! those are the seams the two ecosystems are honestly reachable at on a host
//! with neither a registry nor a store. What this file cannot do is launch a
//! payload under both: an OCI realization here is a real merged tree, and a
//! scripted Nix store holds directories rather than a linked executable. The
//! real-process halves are measured per provider elsewhere and on hosts that
//! can: `crate::hermetic_least_authority_conformance` for OCI, and the
//! kernel-gated suites in `crates/giwri-sandbox/tests` for a store-shaped
//! realization on a real Nix host.

use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_blob_cache::sha256_of;
use crate::hermetic_provider::{NixRuntimeProvider, OciRuntimeProvider};
use crate::hermetic_registry_fixture::{FixtureRegistry, layer};
use crate::hermetic_store_fixture::ScriptedNix;
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_fixture::{name, provider_default, spec_for};
use crate::runtime_realization::{RealizationFacts, RuntimeProvider, RuntimeRealization};
use crate::runtime_resolution::{
    HeldRuntimes, ProviderOperationState, ResolutionRequest, RuntimeAcquisition,
    provider_operations,
};
use giwri_domain::{
    ClockQuality, ContentDigest, ExecutionContinuationId, ExecutorInstanceId, RecordId,
};
use giwri_grammar::Name;
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{NetworkAuthority, RuntimeProjection, SandboxSpec};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use oci_client::config::{Architecture, Config as ImageConfig, ConfigFile, Os, Rootfs};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The one Summon both workloads declare.
const SUMMON: &str = "only";

/// The environment entry the authored Runtime states, in both workloads. It
/// collides with nothing either provider contributes, so what is measured is
/// composition rather than precedence — precedence has its own measurements in
/// each adapter's conformance.
const AUTHORED: &str = "WORKLOAD";

/// The one non-secret variable each provider contributes, under the one name
/// an executable environment is found through in either ecosystem.
const CONTRIBUTED: &str = "PATH";

// ---------------------------------------------------------------------------
// The generic lifecycle, once
// ---------------------------------------------------------------------------

/// Everything one complete pass through the generic lifecycle produced,
/// described only in the provider-neutral vocabulary.
///
/// Nothing here names an ecosystem, and nothing here is a provider's own type:
/// this is exactly the surface the executor, the recovery reader, and the
/// sandbox see, which is why two providers can be compared field for field
/// across it at all.
#[derive(Debug)]
struct GenericLifecycle {
    /// The provider name the durable authorization recorded.
    provider: Name,
    /// The pinned Runtime definition the operation was for.
    definition: ContentDigest,
    /// The successful result every Waking under this realization would cite.
    result: RecordId,
    /// What that result records about the realization.
    facts: RealizationFacts,
    /// How the realization was acquired, on the first pass and the second.
    acquisitions: [RuntimeAcquisition; 2],
    /// Every recorded provider operation, read back off the registry.
    operations: Vec<(ContentDigest, bool)>,
    /// The userspace the sandbox would project.
    projections: Vec<RuntimeProjection>,
    /// The provider's own non-secret environment contribution.
    contributed: BTreeMap<String, String>,
    /// The specification a Waking of the workload would run under.
    spec: SandboxSpec,
}

/// Runs one workload through admission, resolution, realization, executor-local
/// reuse, the sandbox specification, and the durable read-back — for whatever
/// provider it is handed.
///
/// This function is the claim. It is generic over [`RuntimeProvider`], it
/// branches on nothing, and it names no ecosystem; both providers below are
/// driven through this one body, unmodified. `ground` is where the executor's
/// own state goes, and is stated by the caller only because a realization
/// beneath a GIWRI sandbox facility is refused for a reason that has nothing to
/// do with provider neutrality.
fn drive<V, Z>(provider: &V, graph: &ValidatedConsumerRitual, ground: &Path) -> GenericLifecycle
where
    V: RuntimeProvider<Realization = Z>,
    Z: RuntimeRealization,
{
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let summon = name(SUMMON);
    let request = ResolutionRequest::new(
        effective_runtime(graph.ritual(), &summon).expect("the workload declares this Summon"),
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    );

    let mut held = HeldRuntimes::new();
    let (first, obtained) = held
        .obtain(
            &content,
            &records,
            provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("the workload's Runtime realizes");

    let realization = obtained.realization();
    let definition = obtained.runtime_definition();
    let result = obtained.result();
    let facts = RealizationFacts::of(realization);
    let contributed = provider_default(realization);
    let runtime =
        effective_runtime(graph.ritual(), &summon).expect("the workload declares this Summon");
    let spec = spec_for(
        graph,
        &summon,
        ground,
        realization,
        &EffectiveEnvironment::compose(&contributed, &runtime.definition().env),
    );
    let projections = spec.runtime().to_vec();

    // The reuse law, on the same held realization: a second Waking of the same
    // pinned definition performs no further provider work.
    let (second, _) = held
        .obtain(
            &content,
            &records,
            provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect("an available realization supports a second Waking");

    let operations = provider_operations(&content, &records)
        .expect("the recorded provider history reads back")
        .into_iter()
        .map(|operation| {
            (
                operation.runtime_definition(),
                matches!(operation.state(), ProviderOperationState::Resolved { .. }),
            )
        })
        .collect();

    GenericLifecycle {
        provider: provider.provider().clone(),
        definition,
        result,
        facts,
        acquisitions: [first, second],
        operations,
        projections,
        contributed,
        spec,
    }
}

// ---------------------------------------------------------------------------
// The two workloads: the same thing said twice, in two ecosystems
// ---------------------------------------------------------------------------

/// The OCI half: a registry serving one single-platform image whose `config`
/// states one environment entry, and a provider caching beneath `ground`.
fn oci_workload(
    ground: &Path,
) -> (
    FixtureRegistry,
    OciRuntimeProvider,
    ValidatedConsumerRitual,
    PathBuf,
) {
    let registry = FixtureRegistry::start();
    let layers = vec![layer(&[
        ("bin/", b""),
        ("bin/tool", b"the workload"),
        ("usr/", b""),
    ])];
    let config = serde_json::to_vec(&ConfigFile {
        architecture: Architecture::default(),
        os: Os::default(),
        config: Some(ImageConfig {
            env: Some(vec![format!("{CONTRIBUTED}=/bin")]),
            ..ImageConfig::default()
        }),
        rootfs: Rootfs {
            r#type: "layers".to_owned(),
            diff_ids: layers.iter().map(|content| sha256_of(content)).collect(),
        },
        ..ConfigFile::default()
    })
    .expect("a configuration document serializes");
    registry.publish_image_with_config(Some("v1"), layers, config);

    let cache = ground.join("oci-cache");
    let graph = authored(&format!("{{ oci = \"{}\" }}", registry.reference("v1")));
    (
        registry,
        OciRuntimeProvider::plainly_under(EnginePrivateLocation::named(cache.clone())),
        graph,
        cache,
    )
}

/// The Nix half: a scripted Nix realizing an executable environment with a
/// three-member runtime closure, over a store beneath `ground`.
fn nix_workload(
    ground: &Path,
) -> (
    Arc<ScriptedNix>,
    NixRuntimeProvider<'static>,
    ValidatedConsumerRitual,
) {
    let nix = Arc::new(ScriptedNix::stored_beneath(ground));
    nix.realizing("aaa-workload", 3);
    let graph = authored("{ nix = \"./workload#tool\" }");
    let provider = NixRuntimeProvider::composing(
        Box::new(Arc::clone(&nix)),
        nix.store().to_path_buf(),
        EnginePrivateLocation::named(nix.roots()),
        nix.configuration().to_path_buf(),
        nix.project().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    );
    (nix, provider, graph)
}

/// The same authored workload for both: one Summon, one command, one authored
/// environment entry, no declared capability. Only `source` differs, which is
/// the one difference the comparison is about.
fn authored(source: &str) -> ValidatedConsumerRitual {
    crate::hermetic_provider::tests::graph(&format!(
        "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n\
         runtime.local = {{ source = {source}, capabilities = [], \
         env = {{ {AUTHORED} = \"equivalent\" }} }}\n\
         default-runtime = \"local\"\nname = \"neutrality\"\nentries = [\"{SUMMON}\"]\n\
         [ritual.summon.{SUMMON}]\ncommand = [\"tool\", \"--run\"]\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    ))
}

// ---------------------------------------------------------------------------
// N5, first law: the same lifecycle
// ---------------------------------------------------------------------------

/// Semantically equivalent workloads run the identical generic lifecycle under
/// both providers.
///
/// What is compared is everything the executor, the recovery reader, and the
/// sandbox actually consume: how many authoritative operations were recorded
/// and how they stand, whether a second Waking repeated provider work, what
/// the payload is told, what it may reach, where it starts, and what it is
/// asked to run. All of it is equal, and all of it was produced by one
/// function that never learns which provider it was handed.
///
/// What the two ecosystems honestly disagree about is measured next door, in
/// [`the_two_providers_differ_in_exactly_the_provider_native_facts`]. The
/// split is the claim: the differing facts are enumerable, and none of them is
/// in the list above.
#[test]
fn equivalent_workloads_run_the_identical_generic_lifecycle_under_both_providers() {
    let ground = executor_ground();
    let (registry, oci, oci_graph, _cache) = oci_workload(ground.path());
    let (nix, store, nix_graph) = nix_workload(ground.path());

    let through_oci = drive(&oci, &oci_graph, ground.path());
    let through_nix = drive(&store, &nix_graph, ground.path());

    assert!(
        registry.answered() > 0,
        "the OCI half really reached a registry"
    );
    assert!(nix.invoked() > 0, "the Nix half really invoked Nix");

    assert_eq!(
        through_oci.acquisitions,
        [RuntimeAcquisition::Resolved, RuntimeAcquisition::Reused],
        "one authoritative operation, then reuse"
    );
    assert_eq!(
        through_oci.acquisitions, through_nix.acquisitions,
        "the reuse law is the same law under both providers"
    );
    assert_eq!(
        through_oci.operations.len(),
        1,
        "exactly one provider operation was recorded"
    );
    assert_eq!(
        through_oci.operations.len(),
        through_nix.operations.len(),
        "and the same number under either provider"
    );
    assert!(
        through_oci.operations[0].1 && through_nix.operations[0].1,
        "both stand as resolved, in one shared recorded vocabulary"
    );
    assert_eq!(
        through_oci.operations[0].0, through_oci.definition,
        "the recorded operation names the pinned definition it was for"
    );
    assert_eq!(
        through_nix.operations[0].0, through_nix.definition,
        "and so does the other"
    );

    assert_eq!(
        through_oci.spec.argv(),
        ["tool", "--run"],
        "the payload runs what the Summon authored, not what an ecosystem prefers"
    );
    assert_eq!(
        through_oci.spec.argv(),
        through_nix.spec.argv(),
        "no provider metadata displaces the authored command"
    );
    assert_eq!(
        through_oci.spec.network(),
        NetworkAuthority::Denied,
        "an undeclared capability is denied"
    );
    assert_eq!(through_oci.spec.network(), through_nix.spec.network());
    assert_eq!(
        through_oci.spec.scopes(),
        through_nix.spec.scopes(),
        "the workflow's own writable state is the view's, under either provider"
    );
    assert_eq!(
        through_oci.spec.facilities(),
        through_nix.spec.facilities(),
        "GIWRI supplies its own facilities, its generated /etc among them, and a \
         realization contributes none"
    );
    assert_eq!(
        through_oci.spec.etc_files(),
        through_nix.spec.etc_files(),
        "one template under either provider"
    );
    assert_eq!(
        through_oci.spec.secrets(),
        through_nix.spec.secrets(),
        "neither workload declares a credential, and neither delivery invents one"
    );
    assert_eq!(
        through_oci.spec.ceilings(),
        through_nix.spec.ceilings(),
        "resource authority is the Summon's"
    );
    assert_eq!(
        through_oci.spec.working_directory(),
        through_nix.spec.working_directory(),
    );

    // Both specifications are ones a sandbox would actually build. The claim
    // is not that the two are interchangeable — it is that the single
    // validator has no shape preference between them.
    through_oci
        .spec
        .validate()
        .expect("one tree at the process root is a specification a sandbox will build");
    through_nix
        .spec
        .validate()
        .expect("and so is a closure of sibling paths");
}

/// One environment-composition rule serves both providers, and each provider
/// contributes under it rather than around it.
///
/// M2.1 owns composition and neither adapter was allowed to add to it. What
/// each ecosystem supplies is its own answer to one generic question — where
/// are this realization's executables — and the composed result has the same
/// shape either way: the authored entry, unchanged, beside exactly one
/// contributed name. Precedence on a name collision is M2.1's rule and is
/// measured in each adapter's own conformance; what is measured here is that
/// the *rule* is one rule.
#[test]
fn one_composition_rule_serves_both_providers_contributions() {
    let ground = executor_ground();
    let (_registry, oci, oci_graph, _cache) = oci_workload(ground.path());
    let (_nix, store, nix_graph) = nix_workload(ground.path());

    let through_oci = drive(&oci, &oci_graph, ground.path());
    let through_nix = drive(&store, &nix_graph, ground.path());

    // The composed environment: identical key set, identical authored value,
    // and exactly one contributed name in each — the whole of what either
    // provider is allowed to add here.
    assert_eq!(
        through_oci.spec.environment().keys().collect::<Vec<_>>(),
        through_nix.spec.environment().keys().collect::<Vec<_>>(),
        "one composition rule, one composed key set"
    );
    assert_eq!(
        through_oci.spec.environment().get(AUTHORED),
        Some(&"equivalent".to_owned()),
    );
    assert_eq!(
        through_oci.spec.environment().get(AUTHORED),
        through_nix.spec.environment().get(AUTHORED),
        "the authored entry survives both providers unchanged"
    );
    assert_eq!(
        through_oci.contributed.keys().collect::<Vec<_>>(),
        [CONTRIBUTED]
    );
    assert_eq!(
        through_oci.contributed.keys().collect::<Vec<_>>(),
        through_nix.contributed.keys().collect::<Vec<_>>(),
        "each provider states the one name an executable environment is found through"
    );
}

/// The two providers differ in exactly the provider-native facts, and in
/// nothing else.
///
/// This is the other half of the neutrality claim, and the harder one to state
/// honestly: a boundary that made two ecosystems *indistinguishable* would have
/// erased the thing it was supposed to carry. So the difference is enumerated
/// — which provider was authorized, what class of thing it realized, how it
/// identified it, the shape of the userspace it projected, and the vocabulary
/// it explains itself in — and that enumeration is closed. One tree at the
/// process root against a closure member by member is the whole of the
/// physical disagreement, and it reaches nothing the previous test compared.
#[test]
fn the_two_providers_differ_in_exactly_the_provider_native_facts() {
    let ground = executor_ground();
    let (_registry, oci, oci_graph, _cache) = oci_workload(ground.path());
    let (_nix, store, nix_graph) = nix_workload(ground.path());

    let through_oci = drive(&oci, &oci_graph, ground.path());
    let through_nix = drive(&store, &nix_graph, ground.path());

    assert_ne!(
        through_oci.provider, through_nix.provider,
        "the durable authorization names which provider was permitted to work"
    );
    assert_ne!(
        through_oci.facts.class(),
        through_nix.facts.class(),
        "two ecosystems do not realize one kind of thing"
    );
    assert_ne!(
        through_oci.facts.identity(),
        through_nix.facts.identity(),
        "and they do not identify it the same way"
    );
    assert_eq!(
        through_oci.projections.len(),
        1,
        "an image-derived realization is one tree"
    );
    assert!(
        through_oci.projections[0].is_whole_tree(),
        "projected at the process root"
    );
    assert_eq!(
        through_nix.projections.len(),
        4,
        "a store-derived realization is its closure, member by member"
    );
    assert!(
        through_nix
            .projections
            .iter()
            .all(|projection| !projection.is_whole_tree()),
        "and nothing at the process root at all"
    );
    assert_ne!(
        provenance_names(&through_oci.facts),
        provenance_names(&through_nix.facts),
        "each provider explains itself in its own vocabulary"
    );
    assert_eq!(
        provenance_names(&through_oci.facts)
            .intersection(&provenance_names(&through_nix.facts))
            .cloned()
            .collect::<BTreeSet<String>>(),
        shared_provenance(),
        "the only provenance name they share is the generic one: what was I asked for"
    );
}

// ---------------------------------------------------------------------------
// N5, second law: no inferred cross-provider equality
// ---------------------------------------------------------------------------

/// Nothing in the engine equates an OCI realization with a Nix one, converts
/// either into the other, or lets one stand in for the other.
///
/// Four layers could each have made that mistake, and each is measured:
///
/// - the *definition*, where §3's non-goal "infer cross-provider equality"
///   starts: the same authored Runtime re-sourced from one ecosystem to the
///   other is a different pinned identity, so nothing downstream is even asked
///   the question. `giwri-ritual`'s
///   `runtime_definitions_differing_only_in_source_have_different_identities`
///   already fixes this for the authored surface; what is added here is that
///   the durable execution records really do follow it apart.
/// - the *identity comparison*, which is the engine's whole comparison
///   authority: two strong identities from two ecosystems establish no
///   equivalence, because they are not equal — and the engine has nothing that
///   would make them so, no normalization and no conversion.
/// - the *durable facts*, which must not cross-attribute: neither result's
///   recorded facts carry anything the other provider stated.
/// - the *executor's reuse*, which is the one place a realization could be
///   handed to a Waking that did not obtain it: an executor holding both
///   answers each pinned definition with its own, and a provider asked about a
///   realization it did not produce answers that it does not have it.
#[test]
fn no_layer_infers_that_an_image_and_a_closure_are_one_environment() {
    let ground = executor_ground();
    let (_registry, oci, oci_graph, _cache) = oci_workload(ground.path());
    let (_nix, store, nix_graph) = nix_workload(ground.path());

    let through_oci = drive(&oci, &oci_graph, ground.path());
    let through_nix = drive(&store, &nix_graph, ground.path());

    // The definition, and the durable records that name it.
    assert_ne!(
        through_oci.definition, through_nix.definition,
        "the same workload re-sourced is a different pinned environment contract"
    );
    assert_ne!(
        through_oci.result, through_nix.result,
        "and a different successful result identity"
    );
    assert_ne!(
        through_oci.operations[0].0, through_nix.operations[0].0,
        "each recorded operation is for exactly one of the two"
    );

    // The comparison authority itself, in both directions.
    let one = through_oci.facts.identity();
    let another = through_nix.facts.identity();
    assert!(
        !one.establishes_equivalence(another) && !another.establishes_equivalence(one),
        "two ecosystems' strong identities establish nothing about each other"
    );
    assert_eq!(
        one.strength(),
        another.strength(),
        "and they are not told apart by strength — both providers are honestly strong here, \
         which is precisely why an engine that compared across them would be believed"
    );

    // The durable facts: neither result carries anything the other provider
    // stated. Compared fact by fact rather than as text, because a provenance
    // value can be as short as a count and a substring search over one would
    // be answered by arithmetic rather than by attribution.
    for (recorded, foreign) in [
        (&through_oci.facts, &through_nix.facts),
        (&through_nix.facts, &through_oci.facts),
    ] {
        assert_ne!(
            recorded.class(),
            foreign.class(),
            "a result recorded the other provider's realization class"
        );
        for (fact, value) in foreign.provenance().iter() {
            assert_ne!(
                recorded.provenance().get(fact),
                Some(value),
                "a result recorded the other provider's own statement of '{fact}'"
            );
        }
    }

    // And the identities themselves, which are the values a cross-provider
    // inference would have to carry: neither appears anywhere in what the
    // other recorded, under any key. Each is compared as its own recorded
    // form, which is by construction a substring of the record that carries
    // it — so this asks the question of the whole facts and not of one field.
    let from_image = format!("{:?}", through_oci.facts.identity());
    let from_closure = format!("{:?}", through_nix.facts.identity());
    assert!(
        format!("{:?}", through_oci.facts).contains(&from_image),
        "an identity is recorded in the result that states it"
    );
    assert!(
        !format!("{:?}", through_nix.facts).contains(&from_image),
        "an image's identity reached a store-shaped result"
    );
    assert!(
        !format!("{:?}", through_oci.facts).contains(&from_closure),
        "a closure's identity reached an image-shaped result"
    );

    // And the executor's own reuse seam. Reuse is keyed by the pinned
    // definition, which the first assertion above already separates, so no
    // Waking under one source can ever be answered by the other's
    // realization; `crate::hermetic_provider`'s
    // `a_provider_holds_no_realization_another_produced` and
    // `availability_is_total_across_mismatched_branches` pin the seam beneath
    // it, where a provider asked about a realization it did not produce
    // answers that it does not have it.
    assert_ne!(
        through_oci.projections, through_nix.projections,
        "neither realization's projections stood in for the other's"
    );
}

// ---------------------------------------------------------------------------
// Shared reading
// ---------------------------------------------------------------------------

/// Every provenance fact name one result records.
fn provenance_names(facts: &RealizationFacts) -> BTreeSet<String> {
    facts
        .provenance()
        .iter()
        .map(|(fact, _)| fact.as_str().to_owned())
        .collect()
}

/// The provenance fact names both providers legitimately state, because both
/// are answering the same generic question: what was I asked for.
fn shared_provenance() -> BTreeSet<String> {
    ["source".to_owned()].into_iter().collect()
}

/// Where this executor's own state goes.
///
/// Beneath `/var/tmp` rather than `/tmp`: `/tmp` is a facility GIWRI creates
/// inside every private root, and a Runtime projection sourced from beneath one
/// is refused before anything is launched — correctly, and for a reason that
/// has nothing to do with provider neutrality. A real store is `/nix/store` and
/// a real cache is engine-private; neither sits beneath a facility.
fn executor_ground() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("giwri-neutrality")
        .tempdir_in("/var/tmp")
        .expect("a temporary ground for this executor's own state")
}
