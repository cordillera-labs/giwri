//! Plan §11 fixture 7 (Lead-in) through the actual CLI binary: a chain
//! `fetch → normalize → prepare → review`, where `prepare` AND-joins two
//! lead-in branches and the loop's first visit waits for `prepare.plan`.
//! One run is crashed for real — visit 2's payload kills the `giwri`
//! process that launched it — and resumed by a second process.

#![cfg(unix)]

use assert_cmd::Command;
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::{ExecutionContinuationRecord, LoopVisitRecord, RecordDecodeError};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

const LEAD_IN: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "lead-in"
entries = ["fetch"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.fetch]
command = ["sh", "-c", "printf raw > out/raw"]
binding = [{ kind = "create", path = "/out/" }]
slots.raw = { path = "/out/raw", kind = "file" }
[ritual.summon.normalize]
command = ["sh", "-c", "cat in/raw > out/norm && printf n >> out/norm"]
input = [{ from = "fetch.raw", target = "/in/raw", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.norm = { path = "/out/norm", kind = "file" }
[ritual.summon.side]
command = ["sh", "-c", "__SIDE__"]
input = [{ from = "fetch.raw", target = "/in/raw", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.side = { path = "/out/side", kind = "file" }
[ritual.summon.prepare]
command = ["sh", "-c", "cat in/norm in/side > out/plan"]
input = [
  { from = "normalize.norm", target = "/in/norm", access = "read" },
  { from = "side.side", target = "/in/side", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "file" }
[ritual.summon.review]
command = ["sh", "-c", "test \"$(cat in/norm)\" = rawn || exit 9; cat in/plan > out/plan && printf x >> out/plan; __CRASH__ test \"$ROUND\" = 2 && exit 0; exit 10"]
max_visits = { from = "invocation.rounds" }
again = { producer = "review", outcome = "again" }
state.plan = { kind = "file", initial = "prepare.plan", previous = "review.plan" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "normalize.norm", target = "/in/norm", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "file" }
outcomes.again = { exit = 10 }
outcomes.done = { exit = 0 }
[ritual.summon.report]
command = ["sh", "-c", "test \"$(cat in/plan)\" = rawnsxx"]
when = { producer = "review", outcome = "done" }
input = [{ from = "review.plan", target = "/in/plan", access = "read" }]
"#
);

fn giwri(root: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--json")
        .arg("--project")
        .arg(root)
        .args(args)
        .output()
        .expect("the actual binary runs");
    let envelope = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (output.status.code(), envelope)
}

fn project(side: &str, crash: &str) -> TempDir {
    let project = TempDir::new().unwrap();
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"lead-in\"\n[capture]\ninclude = []\n"),
    )
    .unwrap();
    fs::write(
        root.join("ritual.toml"),
        LEAD_IN
            .replace("__SIDE__", side)
            .replace("__CRASH__", crash),
    )
    .unwrap();
    project
}

fn awaken(root: &Path) -> (Option<i32>, Value) {
    let ritual = root.join("ritual.toml");
    giwri(
        root,
        &[
            "awaken",
            ritual.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
            "--max-in-flight",
            "1",
        ],
    )
}

fn family<T>(
    root: &Path,
    kind: RecordKind,
    decode: fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode).unwrap()
}

/// How many Wakings each Summon has recorded, from the records alone.
fn wakings(root: &Path, summon: &str) -> usize {
    family(root, RecordKind::Waking, giwri_engine::Waking::decode)
        .iter()
        .filter(|waking| waking.summon().as_str() == summon)
        .count()
}

fn attempted(envelope: &Value, summon: &str) -> usize {
    envelope["payload"]["visits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
        .count()
}

/// `why activation` of the Activation `id` names, as its admission.
fn admission(root: &Path, id: &str) -> Value {
    let (code, why) = giwri(
        root,
        &["why", "activation", id.trim_start_matches("activation:")],
    );
    assert_eq!(code, Some(0), "{why}");
    why["payload"]["provenance"]["admission"].clone()
}

/// Visit 1 waits for `prepare.plan`, which joins both lead-in branches;
/// visit 2 is admitted by `again`, and `why` names both origins: visit 1
/// through `initial` (`prepare`'s plan), visit 2 through `again` and
/// `previous` (visit 1's plan); the lead-in `normalize.norm` is the same
/// fact on every visit.
#[test]
fn a_lead_in_chain_opens_the_loop_and_is_read_identically_on_every_visit() {
    let project = project("printf s > out/side", "");
    let root = project.path();
    let (code, run) = awaken(root);
    assert_eq!(code, Some(0), "{run}");
    for (summon, count) in [
        ("fetch", 1),
        ("normalize", 1),
        ("side", 1),
        ("prepare", 1),
        ("review", 2),
        ("report", 1),
    ] {
        assert_eq!(attempted(&run, summon), count, "{summon}: {run}");
    }
    let leaf = run["payload"]["outcome"]["leaves"][0]["fact"]
        .as_str()
        .unwrap()
        .to_owned();
    let report = admission(root, &leaf);
    let review_2 = report["anchors"][0]["fact"].as_str().unwrap().to_owned();
    let second = admission(root, &review_2);
    assert_eq!(second["kind"], "again");
    assert_eq!(second["scope"], "review#2");
    let review_1 = second["anchors"][0]["fact"].as_str().unwrap().to_owned();
    let first = admission(root, &review_1);
    assert_eq!(first["kind"], "first_visit");
    assert_eq!(first["scope"], "review#1");
    // Inputs: the state, the lead-in, the round; then the state selection.
    let state = |admission: &Value| admission["inputs"][3].clone();
    assert_eq!(state(&first)["fact"]["of"], "prepare");
    assert_eq!(state(&second)["fact"]["of"], "review");
    assert_eq!(state(&second)["fact"]["fact"], review_1.as_str());
    assert_eq!(first["inputs"][1]["fact"]["of"], "normalize");
    assert_eq!(first["inputs"][1]["fact"], second["inputs"][1]["fact"]);
    assert_eq!(second["inputs"][1]["resolution"], "enclosing_scope");
    // `prepare` waited for both lead-in branches.
    let prepare = admission(root, state(&first)["fact"]["fact"].as_str().unwrap());
    let joined: Vec<&str> = prepare["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["fact"]["of"].as_str().unwrap())
        .collect();
    assert_eq!(joined, ["normalize", "side"]);
    assert_eq!(
        family(root, RecordKind::LoopVisit, LoopVisitRecord::decode).len(),
        2
    );
}

/// A lead-in failure mints no `LoopVisit`; the resolved lead-in its sibling
/// stranded is a `blocked` leaf beside the failure.
#[test]
fn a_lead_in_failure_mints_no_visit_and_strands_its_sibling() {
    let project = project("exit 4", "");
    let root = project.path();
    let (code, run) = awaken(root);
    assert_ne!(code, Some(0), "{run}");
    assert_eq!(attempted(&run, "prepare"), 0);
    assert_eq!(attempted(&run, "review"), 0);
    assert_eq!(
        family(root, RecordKind::LoopVisit, LoopVisitRecord::decode),
        Vec::<LoopVisitRecord>::new()
    );
    let mut leaves: Vec<(String, String)> = run["payload"]["outcome"]["leaves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|leaf| {
            (
                leaf["node"].as_str().unwrap().to_owned(),
                leaf["class"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    leaves.sort();
    assert_eq!(
        leaves,
        [
            ("normalize".to_owned(), "blocked".to_owned()),
            ("side".to_owned(), "failure".to_owned()),
        ]
    );
}

/// Visit 2's payload kills the `giwri` process that launched it, once: the
/// crash leaves visit 2's Waking recorded without a result. A second
/// process resumes the root continuation, relaunches only that Waking —
/// never the lead-in chain or visit 1 — and finishes the run.
#[test]
fn a_crash_inside_the_loop_resumes_without_rerunning_the_chain() {
    let marker_directory = TempDir::new().unwrap();
    let marker = marker_directory.path().join("crashed");
    let crash = format!(
        "test \\\"$ROUND\\\" = 2 && test ! -e '{}' && : > '{}' && kill -KILL $PPID && sleep 5;",
        marker.display(),
        marker.display()
    );
    let project = project("printf s > out/side", &crash);
    let root = project.path();
    let (code, _) = awaken(root);
    assert_eq!(code, None, "the coordinator was killed");
    assert!(marker.exists());
    for (summon, count) in [
        ("fetch", 1),
        ("normalize", 1),
        ("prepare", 1),
        ("review", 2),
    ] {
        assert_eq!(wakings(root, summon), count, "{summon} before the resume");
    }
    let [root_continuation] = family(
        root,
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one root continuation"));
    let continuation: RecordId = root_continuation.id();
    let (code, resumed) = giwri(root, &["resume", &continuation.to_string()]);
    assert_eq!(code, Some(0), "{resumed}");
    for (summon, count) in [
        ("fetch", 1),
        ("normalize", 1),
        ("side", 1),
        ("prepare", 1),
        ("review", 3),
        ("report", 1),
    ] {
        assert_eq!(wakings(root, summon), count, "{summon} after the resume");
    }
    assert_eq!(attempted(&resumed, "fetch"), 0);
    assert_eq!(attempted(&resumed, "review"), 1);
    assert_eq!(attempted(&resumed, "report"), 1);
    assert_eq!(
        family(root, RecordKind::LoopVisit, LoopVisitRecord::decode).len(),
        2,
        "the resume reuses visit 2, it does not mint another"
    );
}
