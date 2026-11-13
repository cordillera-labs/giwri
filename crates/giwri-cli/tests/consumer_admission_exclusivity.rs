//! Real-binary guardrail for the consumer-admission loop topology.

use assert_cmd::Command;
use std::{fs, path::Path};
use tempfile::TempDir;

const FEATURE_LOOP: &str = include_str!("fixtures/admission-feature-loop.toml");

fn validate(ritual: &Path) -> std::process::Output {
    Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("validate")
        .arg(ritual)
        .output()
        .expect("run validation")
}

#[test]
fn removing_split_guard_is_refused_because_implement_again_alternatives_overlap() {
    let directory = TempDir::new().expect("temporary specimen directory");
    let ritual = directory.path().join("ritual.toml");

    fs::write(&ritual, FEATURE_LOOP).expect("write valid feature-loop Ritual");
    let baseline = validate(&ritual);
    assert!(
        baseline.status.success(),
        "the complete feature-loop baseline must validate; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&baseline.stdout),
        String::from_utf8_lossy(&baseline.stderr),
    );

    let mutation = FEATURE_LOOP.replace(
        "[ritual.summon.split]\ncommand = [\"agents/split-for-review\"]\nwhen = { producer = \"test_shards\", outcome = \"pass\" }\n",
        "[ritual.summon.split]\ncommand = [\"agents/split-for-review\"]\n",
    );
    assert_ne!(mutation, FEATURE_LOOP, "the split guard mutation applies");
    fs::write(&ritual, mutation).expect("write mutated feature-loop Ritual");

    let output = validate(&ritual);
    let diagnostic = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(
        !output.status.success(),
        "removing split.when must expose overlapping alternatives for implement.again; got:\n{diagnostic}"
    );
    let diagnostic = diagnostic.to_ascii_lowercase();
    assert!(
        diagnostic.contains("implement"),
        "refusal should locate the affected implementation loop; got:\n{diagnostic}"
    );
    assert!(
        [
            "overlap",
            "non-exclusive",
            "not mutually exclusive",
            "not exclusive"
        ]
        .iter()
        .any(|phrase| diagnostic.contains(phrase)),
        "refusal should explain that the alternatives overlap or are non-exclusive; got:\n{diagnostic}"
    );
}
