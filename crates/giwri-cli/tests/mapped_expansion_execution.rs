//! Fixture 16 of the consumer-declared admission plan through the real
//! binary: a collection fanned out over one template, gathered whole, and
//! read by the Gather's claimant (`docs/mapped-expansion-runtime-semantics.md`).

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

fn giwri_json(root: &Path, arguments: &[&str]) -> (bool, Value) {
    let output = Command::new(assert_cmd::cargo::cargo_bin("giwri"))
        .args(["--json", "--project", root.to_str().unwrap()])
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}

/// A project whose Ritual is the fixture with `split` writing `collection`.
fn project(collection: Option<&str>) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        format!(
            "giwri_schema = \"{}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = []\n",
            giwri_grammar::SCHEMA_VERSION
        ),
    )
    .unwrap();
    // `triage` checks what it was handed.
    let mut text = include_str!("fixtures/admission-mapped-expansion.toml").replace(
        "set -e; cat in/findings/index.json;",
        r#"set -e; grep -qF '\"key\":\"cli\",\"outcomes\":[\"blocked\"]' in/findings/index.json; grep -qF '\"id\":\"store\"' in/findings/0003/value;"#,
    );
    assert!(text.contains("0003/value"));
    if let Some(collection) = collection {
        let start = text.find("[{\\\"id\\\"").unwrap();
        let end = start + text[start..].find("\\n").unwrap();
        text.replace_range(start..end, &collection.replace('"', "\\\""));
    }
    fs::write(root.join("ritual.toml"), text).unwrap();
    project
}

fn invoke(root: &Path) -> (bool, Value) {
    let ritual = root.join("ritual.toml");
    giwri_json(
        root,
        &[
            "invoke",
            ritual.to_str().unwrap(),
            "--unsandboxed",
            "--unlinked",
            "--max-in-flight",
            "4",
        ],
    )
}

/// Each run Summon, with its mapped key when it has one, in name order.
fn ran(envelope: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = envelope["payload"]["visits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|visit| {
            (
                visit["summon"].as_str().unwrap().to_owned(),
                visit["member"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_population_is_fanned_out_gathered_and_triaged() {
    let project = project(None);
    let (success, envelope) = invoke(project.path());
    assert!(success, "{envelope}");
    let pair = |summon: &str, member: &str| (summon.to_owned(), member.to_owned());
    assert_eq!(
        ran(&envelope),
        [
            pair("review", "cli"),
            pair("review", "parser"),
            pair("review", "store"),
            pair("split", ""),
            pair("triage", ""),
        ]
    );
}

#[test]
fn a_collection_without_keys_is_explained_by_the_sites_handler() {
    let project = project(Some(r#"[{"name":"parser"}]"#));
    let (success, envelope) = invoke(project.path());
    assert!(success, "{envelope}");
    let site = &envelope["payload"]["visits"][1];
    assert_eq!(
        (&site["summon"], &site["disposition"], &site["attempted"]),
        (&json!("reviews"), &json!("contract_failed"), &json!(false))
    );
}
