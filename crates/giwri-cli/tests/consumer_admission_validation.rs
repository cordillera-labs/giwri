//! The complete authored specimens in the consumer-admission plan must validate
//! through the actual CLI, rather than only through an isolated parser.

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

fn validate_specimen(source: &str) {
    let directory = TempDir::new().expect("temporary specimen directory");
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).expect("write the specimen");
    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("validate")
        .arg(&ritual)
        .output()
        .expect("run validation");
    assert!(
        output.status.success(),
        "specimen must validate; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn repair_specimen_is_accepted() {
    validate_specimen(include_str!("fixtures/admission-repair.toml"));
}

#[test]
fn review_loop_specimen_is_accepted() {
    validate_specimen(include_str!("fixtures/admission-review-loop.toml"));
}

#[test]
fn nested_feature_loop_specimen_is_accepted() {
    validate_specimen(include_str!("fixtures/admission-feature-loop.toml"));
}

#[test]
fn push_policy_is_rejected_after_the_new_surface_is_accepted() {
    let source = include_str!("fixtures/admission-repair.toml");
    validate_specimen(source);
    let directory = TempDir::new().expect("temporary specimen directory");
    let ritual = directory.path().join("ritual.toml");
    let old_policy = source.replace(
        "[ritual.summon.a]\n",
        "[ritual.summon.a]\npolicy.resolved = [\"b\"]\n",
    );
    assert_ne!(old_policy, source, "the mutation applies to the fixture");
    fs::write(&ritual, old_policy).expect("write the mutated specimen");
    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("validate")
        .arg(&ritual)
        .output()
        .expect("run validation");
    assert!(
        !output.status.success(),
        "producer policy must be rejected in the new grammar"
    );
}

#[test]
fn repair_topology_is_byte_identical_across_runs() {
    assert_static_topology_is_stable(include_str!("fixtures/admission-repair.toml"));
}

#[test]
fn review_loop_topology_is_byte_identical_across_runs() {
    assert_static_topology_is_stable(include_str!("fixtures/admission-review-loop.toml"));
}

#[test]
fn feature_loop_topology_is_byte_identical_across_runs() {
    assert_static_topology_is_stable(include_str!("fixtures/admission-feature-loop.toml"));
}

fn assert_static_topology_is_stable(source: &str) {
    let directory = TempDir::new().expect("temporary specimen directory");
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).expect("write the specimen");
    let graph = || {
        let output = Command::cargo_bin("giwri")
            .expect("CLI binary")
            .args(["--json", "graph"])
            .arg(&ritual)
            .output()
            .expect("run graph");
        assert!(
            output.status.success(),
            "graph must succeed; stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        let _: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("graph emits a JSON document");
        output.stdout
    };
    assert_eq!(graph(), graph());
}

#[test]
fn previous_visit_read_must_be_optional() {
    let source = include_str!("fixtures/admission-review-loop.toml");
    let optional = source.replacen(
        "{ from = \"review.state.plan\", target = \"/in/plan\", access = \"read\" },",
        "{ from = \"review.state.plan\", target = \"/in/plan\", access = \"read\" },\n  { from = \"review.notes\", target = \"/in/previous-notes.json\", access = \"read\", optional = true },",
        1,
    );
    assert_ne!(optional, source, "the previous-visit read was inserted");
    validate_specimen(&optional);
    let required = optional.replace(", optional = true", "");
    let directory = TempDir::new().expect("temporary specimen directory");
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, required).expect("write the mutated specimen");
    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("validate")
        .arg(&ritual)
        .output()
        .expect("run validation");
    assert!(
        !output.status.success(),
        "a previous-visit read must be optional"
    );
}
