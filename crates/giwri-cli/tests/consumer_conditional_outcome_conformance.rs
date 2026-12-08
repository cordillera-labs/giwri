//! Production-binary 0.6 admission contract (deliberately red until the
//! staged grammar, validator, and coordinator are wired into the real binary).
//! This is not a test of the standalone reference model.
#![cfg(unix)]

use assert_cmd::Command;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn run_ritual(source: &str) -> Value {
    let root = TempDir::new().expect("temporary project");
    fs::write(
        root.path().join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"conditional-conformance\"\n[capture]\ninclude = []\n"),
    )
    .expect("project manifest");
    let ritual = root.path().join("ritual.toml");
    fs::write(&ritual, source).expect("Ritual");
    let output = Command::cargo_bin("giwri")
        .expect("real CLI binary")
        .arg("--json")
        .arg("--project")
        .arg(root.path())
        .arg("invoke")
        .arg(ritual)
        .args(["--unsandboxed", "--unlinked", "--max-in-flight", "1"])
        .output()
        .expect("invoke real CLI");
    let result: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "CLI must return JSON ({error}); stdout={}; stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    assert!(
        output.status.success(),
        "0.6 Ritual must run successfully: {result}; stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    result
}

fn attempted(result: &Value, summon: &str) -> usize {
    result["payload"]["visits"]
        .as_array()
        .expect("visits array")
        .iter()
        .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
        .count()
}

fn recorded(result: &Value, summon: &str) -> usize {
    result["payload"]["visits"]
        .as_array()
        .expect("visits array")
        .iter()
        .filter(|visit| visit["summon"] == summon)
        .count()
}

#[test]
fn overlapping_exit_labels_admit_both_independent_consumers_once() {
    let result = run_ritual(concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "outcome-set"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.classify]
command = ["/bin/sh", "-c", "exit 0"]
outcomes.api = { exit = 0 }
outcomes.auth = { exit = 0 }
[ritual.summon.api]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "classify", outcome = "api" }
[ritual.summon.auth]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "classify", outcome = "auth" }
[ritual.summon.either]
command = ["/bin/sh", "-c", "exit 0"]
when = { any = [
  { producer = "classify", outcome = "auth" },
  { producer = "classify", outcome = "api" },
] }
"#
    ));
    for name in ["classify", "api", "auth", "either"] {
        assert_eq!(attempted(&result, name), 1, "{name}: {result}");
    }
}

#[test]
fn exit_zero_without_matching_labels_is_resolved_with_empty_set() {
    let result = run_ritual(concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "empty-set"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.classify]
command = ["/bin/sh", "-c", "exit 0"]
outcomes.api = { exit = 2 }
outcomes.auth = { exit = 3 }
[ritual.summon.unselected]
command = ["/bin/sh", "-c", "exit 3"]
when = { producer = "classify", outcome = "auth" }
"#
    ));
    assert_eq!(attempted(&result, "classify"), 1, "{result}");
    assert_eq!(
        recorded(&result, "unselected"),
        0,
        "no synthetic skipped Activation: {result}"
    );
    assert_eq!(result["payload"]["outcome"]["failures"], 0, "{result}");
}

fn conditional_join(selected: bool) -> String {
    let exit = i32::from(!selected);
    // Provisional 0.6 input.when spelling; this conformance test does not
    // claim that the authored schema or durable encoding has been frozen.
    format!(
        r#"
giwri_schema = "{giwri_schema_version}"
[ritual]
name = "guarded-join"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.classify]
command = ["/bin/sh", "-c", "exit {exit}"]
outcomes.pick = {{ exit = 0 }}
outcomes.elsewhere = {{ exit = 1 }}
[ritual.summon.selected]
command = ["/bin/sh", "-c", "printf 'current' > out/report"]
when = {{ producer = "classify", outcome = "pick" }}
binding = [{{ kind = "create", path = "/out/" }}]
slots.report = {{ path = "/out/report", kind = "file" }}
[ritual.summon.join]
command = ["/bin/sh", "-c", "if [ -e in/report ]; then test \"$(cat in/report)\" = current; else test ! -e in/report; fi"]
input = [
  {{ from = "selected.report", target = "/in/report", access = "read", when = {{ producer = "classify", outcome = "pick" }} }},
]
"#,
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    )
}

#[test]
fn selected_conditional_input_is_a_required_current_occurrence_value() {
    let result = run_ritual(&conditional_join(true));
    assert_eq!(attempted(&result, "selected"), 1, "{result}");
    assert_eq!(attempted(&result, "join"), 1, "{result}");
}

#[test]
fn unselected_conditional_input_is_proven_absent_not_skipped_or_historical() {
    let result = run_ritual(&conditional_join(false));
    assert_eq!(
        recorded(&result, "selected"),
        0,
        "no invented skipped record: {result}"
    );
    assert_eq!(attempted(&result, "join"), 1, "{result}");
    assert_eq!(result["payload"]["outcome"]["failures"], 0, "{result}");
}
