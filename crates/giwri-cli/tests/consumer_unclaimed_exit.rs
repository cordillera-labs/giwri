//! Real-binary coverage for an exit zero that no declared outcome claims.
//!
//! The 2026-11-13 amendment (docs/conditional-admission-record-freeze.md §1)
//! replaced the earlier rule that classified it as `execution_failed`: it is
//! a resolved result with an authoritative empty outcome set.
#![cfg(unix)]

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

const RITUAL: &str = include_str!("fixtures/admission-unclaimed-exit.toml");

#[test]
fn unclaimed_zero_exit_resolves_with_an_empty_outcome_set() {
    let project = TempDir::new().expect("temporary project");
    fs::write(
        project.path().join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"unclaimed-exit\"\n[capture]\ninclude = [\"ritual.toml\"]\n"),
    )
    .expect("write project configuration");
    let ritual = project.path().join("ritual.toml");
    fs::write(&ritual, RITUAL).expect("write Ritual");

    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .args(["--json", "--project"])
        .arg(project.path())
        .arg("awaken")
        .arg(&ritual)
        .args(["--unsandboxed", "--unlinked"])
        .output()
        .expect("run actual binary");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the CLI reports a JSON envelope");
    assert!(output.status.success(), "execution failed: {envelope}");
    let visit = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits")
        .iter()
        .find(|visit| visit["summon"] == "gate")
        .expect("entry gate has a final visit");
    assert_eq!(visit["disposition"], "resolved", "{envelope}");
    assert_eq!(envelope["payload"]["outcome"]["failures"], 0, "{envelope}");
}
