//! Black-box 0.6 revenance and cold-start provenance conformance.
//! This must pass on the real binary before the 0.6 schema can be frozen.
#![cfg(unix)]

use assert_cmd::Command;
use giwri_domain::RecordKind;
use giwri_engine::{ExecutionContinuationRecord, GraphInstanceRecord};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use serde_json::Value;
use std::{fs, sync::Arc};
use tempfile::TempDir;

fn command(root: &std::path::Path, args: &[&str]) -> (Value, bool) {
    let output = Command::cargo_bin("giwri")
        .expect("real GIWRI binary")
        .args(["--json", "--project"])
        .arg(root)
        .args(args)
        .output()
        .expect("real CLI process starts");
    let json: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "GIWRI JSON envelope: {error}; stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        )
    });
    (json, output.status.success())
}

fn count(visits: &[Value], name: &str) -> usize {
    visits
        .iter()
        .filter(|visit| visit["summon"] == name && visit["attempted"] == true)
        .count()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one real-CLI scenario follows three visits, a restart and the reopened history in causal order"
)]
fn real_ritual_changes_selected_branches_across_three_visits_and_reopens_history() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"conditional-revenance\"\n[capture]\ninclude = []\n"),
    ).unwrap();
    fs::write(
        root.join("ritual.toml"),
        include_str!("fixtures/admission-conditional-revenance.toml"),
    )
    .unwrap();
    let ritual = root.join("ritual.toml");
    let (run, success) = command(
        root,
        &[
            "awaken",
            ritual.to_str().unwrap(),
            "--max-in-flight",
            "1",
            "--unsandboxed",
            "--unlinked",
        ],
    );
    assert!(success, "the real 0.6 Ritual must finish: {run}");
    let visits = run["payload"]["visits"]
        .as_array()
        .expect("visit projection");
    for (name, expected) in [
        ("classify", 3),
        ("auth", 2),
        ("api", 1),
        ("join", 3),
        ("done", 1),
    ] {
        assert_eq!(count(visits, name), expected, "{name}: {run}");
    }
    assert!(
        visits.iter().all(|visit| visit["disposition"] != "skipped"),
        "pull admission must not fabricate skipped Activations: {run}"
    );

    // Drop every process before reopening the actual durable CAS and registry.
    let objects = LocalObjectStore::open_existing(root)
        .unwrap()
        .expect("CAS exists");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    let graphs = registry.enumerate(Some(RecordKind::GraphInstance)).unwrap();
    let [graph] = graphs.as_slice() else {
        panic!("exactly one GraphInstance must be persisted: {graphs:?}");
    };
    let graph_id = GraphInstanceRecord::decode(&content.load(&graph.digest()).unwrap())
        .unwrap()
        .id()
        .to_string();
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::LoopVisit))
            .unwrap()
            .len(),
        3,
        "all visits must survive a cold reopen",
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::AdmissionDecision))
            .unwrap()
            .len()
            >= 3,
        "each guarded consumer admission must retain proof, not merely output bytes",
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::ResolvedInputSet))
            .unwrap()
            .len()
            >= 3,
        "selected and proven-absent inputs must be recorded atomically",
    );
    let continuations = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap();
    let [root_entry] = continuations.as_slice() else {
        panic!("a single complete invocation has one root continuation: {continuations:?}");
    };
    let root_continuation =
        ExecutionContinuationRecord::decode(&content.load(&root_entry.digest()).unwrap())
            .unwrap()
            .id()
            .to_string();
    drop(registry);
    drop(content);

    // Independent CLI process: must use preserved definition, not current
    // working tree or a reconstruction of the old branch selection.
    let (why, explained) = command(root, &["why", "graph-instance", &graph_id]);
    assert!(
        explained,
        "cold why must reconstruct durable history: {why}"
    );
    assert_eq!(why["payload"]["graph_instance"], graph_id, "{why}");

    // Cold resume of an already settled branch is idempotent. A separate
    // forced mid-visit crash/recovery conformance test is still required.
    let (resume, resumed) = command(root, &["resume", &root_continuation]);
    assert!(
        resumed,
        "cold settled resume cannot invent another visit: {resume}"
    );
    let (why_again, explained_again) = command(root, &["why", "graph-instance", &graph_id]);
    assert!(explained_again, "{why_again}");
    assert_eq!(
        why["payload"]["graph_instance"],
        why_again["payload"]["graph_instance"]
    );
}
