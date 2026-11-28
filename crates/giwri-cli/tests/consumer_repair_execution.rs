//! Plan §11 fixture 1 (Repair, §2.1) through the actual CLI binary: the
//! §2.1 Ritual with its commands replaced by shell that plays `b`'s result.

#![cfg(unix)]

use assert_cmd::Command;
use serde_json::Value;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn giwri_json(root: &Path, args: &[&str]) -> (bool, Value) {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--json")
        .arg("--project")
        .arg(root)
        .args(args)
        .output()
        .expect("the actual binary runs");
    let envelope = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "the CLI emits a JSON envelope: {error}\n{}",
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.success(), envelope)
}

/// §2.1 as the fixture spells it, with `b` running `build` and `c`
/// checking what it was handed with `repair`.
fn run(build: &str, repair: &str) -> (TempDir, bool, Value) {
    let project = TempDir::new().unwrap();
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        "giwri_schema = \"0.6.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"repair\"\n[capture]\ninclude = []\n",
    )
    .unwrap();
    let ritual = include_str!("fixtures/admission-repair.toml")
        .replace(
            r#"["scripts/gather-context"]"#,
            r#"["sh", "-c", "mkdir -p out/context && printf ctx > out/context/c"]"#,
        )
        .replace(
            r#"["scripts/build"]"#,
            &format!(r#"["sh", "-c", "{build}"]"#),
        )
        .replace(
            r#"["scripts/use"]"#,
            r#"["sh", "-c", "test \"$(cat in/file.json)\" = '{}'"]"#,
        )
        .replace(
            r#"["scripts/repair"]"#,
            &format!(r#"["sh", "-c", "test -f in/context/c && {repair}"]"#),
        );
    fs::write(root.join("ritual.toml"), ritual).unwrap();
    let path = root.join("ritual.toml");
    let (success, envelope) = giwri_json(
        root,
        &[
            "awaken",
            path.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
        ],
    );
    (project, success, envelope)
}

/// The Summons that ran, with their dispositions, by name.
fn ran(envelope: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = envelope["payload"]["visits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|visit| visit["attempted"] == true)
        .map(|visit| {
            (
                visit["summon"].as_str().unwrap().to_owned(),
                visit["disposition"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    found.sort();
    found
}

/// Each leaf as (node, class).
fn leaves(envelope: &Value) -> Vec<(String, String)> {
    envelope["payload"]["outcome"]["leaves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|leaf| {
            (
                leaf["node"].as_str().unwrap().to_owned(),
                leaf["class"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// `why activation`'s admission of the one leaf `node` names.
fn admission_of(root: &Path, envelope: &Value, node: &str) -> Value {
    let fact = envelope["payload"]["outcome"]["leaves"]
        .as_array()
        .unwrap()
        .iter()
        .find(|leaf| leaf["node"] == node)
        .and_then(|leaf| leaf["fact"].as_str())
        .unwrap_or_else(|| panic!("a leaf of {node}: {envelope}"));
    let (explained, why) = giwri_json(
        root,
        &["why", "activation", fact.trim_start_matches("activation:")],
    );
    assert!(explained, "{why}");
    why["payload"]["provenance"]["admission"].clone()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(left, right)| ((*left).to_owned(), (*right).to_owned()))
        .collect()
}

/// `d` runs on `b`'s valid file, and nothing repairs a success.
#[test]
fn d_runs_on_the_file_and_c_is_never_admitted() {
    let (_project, success, envelope) = run("printf {} > out/file.json", "false");
    assert!(success, "{envelope}");
    assert_eq!(
        ran(&envelope),
        pairs(&[("a", "resolved"), ("b", "resolved"), ("d", "resolved")])
    );
    assert_eq!(leaves(&envelope), pairs(&[("d", "success")]));
}

/// `b` writes nothing: `c` is admitted under the `slot_missing`
/// alternative, reads the `a` that `b` consumed and `b`'s recorded
/// disposition, and its optional evidence is recorded absent.
#[test]
fn c_repairs_a_missing_file_with_the_a_that_b_consumed() {
    let (project, success, envelope) = run(
        "true",
        "grep -q slot_missing in/b-result.json && test ! -e in/b-candidate.json",
    );
    assert!(success, "{envelope}");
    assert_eq!(
        ran(&envelope),
        pairs(&[
            ("a", "resolved"),
            ("b", "contract_failed"),
            ("c", "resolved")
        ])
    );
    assert_eq!(leaves(&envelope), pairs(&[("c", "success")]));
    let admission = admission_of(project.path(), &envelope, "c");
    assert_eq!(admission["kind"], "when");
    assert_eq!(
        admission["alternative"].as_array().unwrap().len(),
        1,
        "{admission:#}"
    );
    assert!(
        admission["alternative"][0]
            .as_str()
            .unwrap()
            .contains("slot_missing"),
        "{admission:#}"
    );
    let inputs = admission["inputs"].as_array().unwrap();
    assert_eq!(inputs[0]["fact"]["of"], "a");
    assert_eq!(inputs[0]["resolution"], "same_visit");
    assert_eq!(inputs[1]["fact"]["of"], "b");
    assert_eq!(inputs[2]["kind"], "absent");
    // The `a` that `c` reads is the one `b` consumed.
    let (_, b) = giwri_json(
        project.path(),
        &[
            "why",
            "activation",
            inputs[1]["fact"]["fact"]
                .as_str()
                .unwrap()
                .trim_start_matches("activation:"),
        ],
    );
    assert_eq!(
        b["payload"]["provenance"]["admission"]["inputs"][0]["fact"]["fact"],
        inputs[0]["fact"]["fact"]
    );
}

/// `b` writes a directory where its file slot is: `c` is admitted under
/// the `slot_kind_mismatch` alternative and reads that detail. (Whether the
/// rejected candidate is retained as evidence is an open question in the
/// 2026-11-28 decision-log entry, so it is not asserted here.)
#[test]
fn c_repairs_a_file_of_the_wrong_kind() {
    let (project, success, envelope) = run(
        "mkdir -p out/file.json/inner",
        "grep -q slot_kind_mismatch in/b-result.json",
    );
    assert!(success, "{envelope}");
    assert_eq!(
        ran(&envelope),
        pairs(&[
            ("a", "resolved"),
            ("b", "contract_failed"),
            ("c", "resolved")
        ])
    );
    let admission = admission_of(project.path(), &envelope, "c");
    assert!(
        admission["alternative"][0]
            .as_str()
            .unwrap()
            .contains("slot_kind_mismatch"),
        "{admission:#}"
    );
}

/// `b` crashes: neither `c` nor `d` can run, and the path ends in a
/// `failure` leaf for `b`, annotated with the input `d` required.
#[test]
fn an_unhandled_crash_is_a_failure_leaf_naming_the_gap() {
    let (_project, success, envelope) = run("exit 2", "true");
    assert!(
        !success,
        "an unhandled failure is not a success: {envelope}"
    );
    assert_eq!(
        ran(&envelope),
        pairs(&[("a", "resolved"), ("b", "execution_failed")])
    );
    assert_eq!(leaves(&envelope), pairs(&[("b", "failure")]));
    let leaf = &envelope["payload"]["outcome"]["leaves"][0];
    assert_eq!(
        leaf["unsatisfied"],
        serde_json::json!(["d:b.file"]),
        "{leaf}"
    );
    let claimants = envelope["payload"]["outcome"]["claimants"]
        .as_array()
        .unwrap();
    for summon in ["c", "d"] {
        let claimant = claimants
            .iter()
            .find(|claimant| claimant["summon"] == summon)
            .unwrap_or_else(|| panic!("{summon} is a claimant: {envelope}"));
        assert_eq!(claimant["class"], "closed", "{claimant}");
    }
}
