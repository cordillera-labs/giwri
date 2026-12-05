//! The OCI provider against a real public registry.
//!
//! # These measurements need the network, and the quality gate does not have it
//!
//! `crates/giwri-engine/src/hermetic_conformance.rs` measures the whole
//! composition — reference parsing, manifest and index dispatch, platform
//! selection, sha256 verification, blob transfer, the overlay merge, every
//! refusal — against a registry running in-process on the loopback interface.
//! What it cannot measure is TLS, a real anonymous token exchange against a
//! `WWW-Authenticate` challenge, and a genuinely multi-platform index.
//!
//! So those live here, `#[ignore]`d, and print why they skipped when the host
//! reaches no registry — the convention
//! `crates/giwri-sandbox/tests/kernel_isolation.rs` already establishes for
//! measurements a gate cannot make for itself. Run them by hand:
//!
//! ```text
//! cargo test -p giwri-engine --test public_registry -- --ignored --nocapture
//! ```
//!
//! # Why through `Executor`, rather than through the provider
//!
//! The OCI adapter is deliberately not public: `giwri-engine` exports no type
//! whose name says "OCI", which is the whole of what
//! `runtime_realization`'s vocabulary scan protects. An integration test sees
//! only the public surface, so it reaches the provider the way a Waking does —
//! by declaring a Runtime `source` and running the ordinary lifecycle. The
//! provider operation happens before any Waking is authorized, so what these
//! measure is exactly the recorded `RuntimeResolution` and its result,
//! whatever subsequently becomes of the payload.

#![cfg(target_os = "linux")]

use giwri_domain::{
    ClockQuality, ExecutionContinuationId, ExecutorInstanceId, RecordId, RecordKind,
};
use giwri_engine::{
    ActivationPlan, BoundScope, Executor, MaterializationCache, ProviderOperation,
    ProviderOperationState, RealizationIdentity, ViewSpec, provider_operations,
};
use giwri_grammar::{ConsumerRitualDocument, Name};
use giwri_ritual::ValidatedConsumerRitual;
use giwri_sandbox::Unsandboxed;
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};

/// A public multi-platform reference: dynamically linked, small, and published
/// as an index over several architectures — the spike's own probe.
const PUBLIC_REFERENCE: &str = "docker.io/library/busybox:latest";

fn graph(source: &str) -> ValidatedConsumerRitual {
    let document = ConsumerRitualDocument::parse(&format!(
        "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\n\
         runtime.base = {{ source = {{ oci = \"{source}\" }} }}\n\
         default-runtime = \"base\"\nname = \"r\"\nentries = [\"only\"]\n\
         [ritual.summon.only]\ncommand = [\"/bin/true\"]\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    ))
    .expect("the fixture parses")
    .into_plain()
    .unwrap();
    ValidatedConsumerRitual::validate(document).expect("the fixture validates")
}

/// Runs one Summon's whole lifecycle and answers every recorded provider
/// operation.
///
/// The Waking itself is expected to fail on a host with no sandbox and no
/// projected userspace — projecting an OCI root filesystem into the sandbox is
/// O3's slice, not O2's. That does not weaken these measurements: the provider
/// operation is authorized, performed, and recorded strictly before a Waking
/// exists, so its record is complete either way.
fn resolved(source: &str) -> Vec<ProviderOperation> {
    let graph = graph(source);
    let workspace = tempfile::tempdir().expect("a temporary directory");
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let records = MemoryRecordRegistry::new();
    let cache = MaterializationCache::under(workspace.path());
    let summon = Name::new("only").expect("a canonical name");
    let continuation = ExecutionContinuationId::generate();

    let executor = Executor::new(
        &content,
        &records,
        &Unsandboxed,
        &cache,
        workspace.path().join("state"),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let declared = &graph.ritual().summons[&summon];
    let plan = ActivationPlan::of_summon(
        giwri_domain::ActivationId::generate(),
        continuation,
        summon.clone(),
        declared,
        giwri_ritual::effective_runtime(graph.ritual(), &summon)
            .expect("one pinned Runtime")
            .definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(
            declared
                .bindings
                .iter()
                .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone()))
                .collect::<Vec<_>>(),
        ),
    );

    // Whatever becomes of the Waking, the provider operation is already
    // recorded by the time this returns.
    drop(executor.execute(
        &plan,
        giwri_ritual::effective_runtime(graph.ritual(), &summon).expect("declared Summon"),
    ));
    provider_operations(&content, &records).expect("recorded provider history reads")
}

/// The strong realization identity one operation recorded, when it resolved.
fn identity(operations: &[ProviderOperation]) -> Option<String> {
    operations.iter().find_map(|operation| {
        if let ProviderOperationState::Resolved { realization, .. } = operation.state()
            && let RealizationIdentity::Strong(digest) = realization.identity()
        {
            return Some(digest.to_string());
        }
        None
    })
}

/// A mutable public tag resolves, over TLS and through a real anonymous token
/// exchange, to an exact platform manifest digest — and the index it went
/// through is retained beside it, never as the identity.
#[test]
#[ignore = "contacts a public registry; the quality gate is hermetic"]
fn a_public_registry_resolves_a_tag_to_an_exact_platform_manifest() {
    let operations = resolved(PUBLIC_REFERENCE);
    let Some(manifest) = identity(&operations) else {
        println!(
            "SKIPPED a_public_registry_resolves_a_tag_to_an_exact_platform_manifest: \
             this host reached no public registry — {}",
            operations
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")
        );
        return;
    };

    assert!(manifest.starts_with("sha256:"));
    println!("{PUBLIC_REFERENCE} resolved to platform manifest {manifest}");

    let recorded = format!("{operations:?}");
    assert!(
        recorded.contains("resolved-index-digest"),
        "busybox:latest is published as a multi-platform index"
    );
    assert!(
        !recorded.contains("Authorization") && !recorded.contains("Bearer"),
        "a real token exchange leaves no credential in durable history"
    );
}

/// The authored index digest and the platform manifest digest beneath it are
/// two different immutable values, and both authored forms record the *same*
/// realization identity — the platform manifest. Measured against a registry
/// that really does publish an index.
#[test]
#[ignore = "contacts a public registry; the quality gate is hermetic"]
fn a_public_index_digest_records_the_platform_manifest_as_its_identity() {
    let through_tag = resolved(PUBLIC_REFERENCE);
    let Some(manifest) = identity(&through_tag) else {
        println!(
            "SKIPPED a_public_index_digest_records_the_platform_manifest_as_its_identity: \
             this host reached no public registry"
        );
        return;
    };

    let recorded = format!("{through_tag:?}");
    let index = recorded
        .split("resolved-index-digest")
        .nth(1)
        .and_then(|rest| rest.split("sha256:").nth(1))
        .map(|rest| format!("sha256:{}", &rest[..64]))
        .expect("the recorded index digest is readable");
    assert_ne!(
        index, manifest,
        "an index and the platform manifest below it are two different \
         immutable digests"
    );

    let through_index = resolved(&format!("docker.io/library/busybox@{index}"));
    assert_eq!(
        identity(&through_index),
        Some(manifest.clone()),
        "an authored index digest is honoured as immutable, and still records \
         the platform manifest as the realization identity"
    );
    println!("index {index} realized as platform manifest {manifest}");
}
