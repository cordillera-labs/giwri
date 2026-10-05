//! The local CAS collector's real command-line process boundary.

use assert_cmd::Command;
use giwri_domain::{
    ClockQuality, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
    TreeEntry, TreeEntryKind, TreeRecord,
};
use giwri_engine::{
    EffectiveConfigurationSnapshot, EntrySelectionSource, GraphInstanceRecord, GraphInstanceSource,
};
use giwri_store::{
    ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry, RecordTransaction,
};
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

fn giwri() -> Command {
    Command::cargo_bin("giwri").expect("the current CLI binary is built for this integration test")
}

fn run(project: &std::path::Path, form: &str) -> std::process::Output {
    giwri()
        .args([
            "--json",
            "--project",
            project.to_str().expect("the temp path is UTF-8"),
            "reclaim",
            "objects",
            form,
        ])
        .output()
        .expect("the actual giwri process starts")
}

fn seed_graph_root(project_root: &std::path::Path) -> (ContentDigest, ContentDigest) {
    let objects = LocalObjectStore::create(project_root).expect("creates the local CAS");
    let content = ContentStore::new(objects);

    let live_file = content
        .preserve(DigestDomain::FileContent, b"live tree leaf")
        .expect("preserves a tree leaf");
    let tree =
        TreeRecord::new([
            TreeEntry::new("live.txt", TreeEntryKind::File, live_file.digest())
                .expect("a valid tree entry"),
        ])
        .expect("a canonical tree");
    let live_tree = content
        .preserve_tree(&tree, &[live_file])
        .expect("preserves the transitive live tree");

    let definition = content
        .preserve(DigestDomain::DefinitionText, b"[ritual] entries = []")
        .expect("preserves the exact definition snapshot");
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    content
        .preserve(
            DigestDomain::EffectiveConfiguration,
            configuration.canonical_bytes(),
        )
        .expect("preserves the effective configuration snapshot");

    let graph = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        definition.digest(),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"identity only"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"identity only"),
        configuration.digest(),
        RecordId::generate(RecordKind::Capture),
        live_tree.digest(),
        GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from("/external/ritual.toml")),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        "binary-fixture",
        "0.1.0",
        None,
    )
    .expect("a typed GraphInstance root");
    let body = content
        .preserve(GraphInstanceRecord::DOMAIN, &graph.to_canonical_bytes())
        .expect("preserves the graph root");
    let orphan = content
        .preserve(DigestDomain::FileContent, b"binary smoke residue")
        .expect("preserves one orphan payload");
    let registry = DurableRecordRegistry::create(project_root, Arc::new(content))
        .expect("creates the durable registry");
    let mut transaction = registry.begin().expect("starts registry admission");
    transaction
        .admit(graph.id(), body)
        .expect("admits the typed graph root");
    transaction
        .finalize()
        .expect("durably records the root admission");

    drop(registry);
    (live_tree.digest(), orphan.digest())
}

#[test]
fn actual_binary_plans_without_creating_then_applies_only_the_orphan() {
    let project = TempDir::new().expect("an isolated initialized project");
    fs::write(project.path().join("giwri.toml"), "").expect("writes the project marker");

    let absent = run(project.path(), "plan");
    assert!(
        absent.status.success(),
        "{}",
        String::from_utf8_lossy(&absent.stderr)
    );
    let absent: serde_json::Value = serde_json::from_slice(&absent.stdout).unwrap();
    assert_eq!(absent["payload"]["object_count"], 0);
    assert!(!project.path().join(".giwri").exists());

    let (live_tree, orphan) = seed_graph_root(project.path());

    let planned = run(project.path(), "plan");
    assert!(
        planned.status.success(),
        "{}",
        String::from_utf8_lossy(&planned.stderr)
    );
    let planned: serde_json::Value = serde_json::from_slice(&planned.stdout).unwrap();
    assert_eq!(planned["payload"]["candidate_payload_bytes"], 20);
    assert_eq!(
        planned["payload"]["candidates"][0]["digest"],
        orphan.to_string()
    );

    let applied = run(project.path(), "apply");
    assert!(
        applied.status.success(),
        "{}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let applied: serde_json::Value = serde_json::from_slice(&applied.stdout).unwrap();
    assert_eq!(applied["payload"]["removed_count"], 1);
    assert_eq!(applied["payload"]["removed_payload_bytes"], 20);
    assert!(
        ContentStore::new(
            LocalObjectStore::open_existing(project.path())
                .expect("the real command leaves a valid layout")
                .expect("the object layout still exists"),
        )
        .load(&live_tree)
        .is_ok(),
        "the actual command retains a live tree root"
    );
}

#[cfg(unix)]
#[test]
fn actual_binary_refuses_a_symlinked_object_entry_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let project = TempDir::new().expect("an isolated initialized project");
    fs::write(project.path().join("giwri.toml"), "").expect("writes the project marker");
    let content =
        ContentStore::new(LocalObjectStore::create(project.path()).expect("creates the local CAS"));
    let registry = DurableRecordRegistry::create(project.path(), Arc::new(content))
        .expect("creates the durable registry");
    drop(registry);

    let outside = TempDir::new().expect("an external target directory");
    let victim = outside.path().join("victim");
    fs::write(&victim, b"must remain untouched").expect("writes an external sentinel");
    let object_root = project.path().join(".giwri/store/objects");
    symlink(outside.path(), object_root.join("outside-link"))
        .expect("adds a malformed symlink entry");

    let refused = run(project.path(), "plan");

    assert!(
        !refused.status.success(),
        "a symlink is not a complete inventory"
    );
    assert_eq!(
        fs::read(victim).expect("the target remains readable"),
        b"must remain untouched"
    );
}
