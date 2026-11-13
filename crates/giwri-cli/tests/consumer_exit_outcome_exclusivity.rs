//! Real-binary coverage for §11.11 exit-selected outcome exclusivity.

use assert_cmd::Command;
use std::{fs, path::Path};
use tempfile::TempDir;

const DISJOINT_OUTCOMES: &str = include_str!("fixtures/admission-exit-outcome-overlap.toml");

fn validate(ritual: &Path) -> std::process::Output {
    Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("validate")
        .arg(ritual)
        .output()
        .expect("run validation")
}

fn write_and_validate(directory: &TempDir, source: &str) -> std::process::Output {
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).expect("write exit-gate Ritual");
    validate(&ritual)
}

#[test]
fn disjoint_exit_outcomes_are_accepted() {
    let directory = TempDir::new().expect("temporary specimen directory");
    let output = write_and_validate(&directory, DISJOINT_OUTCOMES);
    assert!(
        output.status.success(),
        "disjoint exit outcomes must validate; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn overlapping_exit_outcomes_are_refused_with_a_located_diagnostic() {
    let directory = TempDir::new().expect("temporary specimen directory");
    let baseline = write_and_validate(&directory, DISJOINT_OUTCOMES);
    assert!(
        baseline.status.success(),
        "the positive exit-gate baseline must validate before mutation; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&baseline.stdout),
        String::from_utf8_lossy(&baseline.stderr),
    );

    let mutation = DISJOINT_OUTCOMES.replace(
        "outcomes.retry = { exit = 75 }",
        "outcomes.retry = { exit = [0, 75] }",
    );
    assert_ne!(
        mutation, DISJOINT_OUTCOMES,
        "the overlapping selector mutation applies"
    );
    let output = write_and_validate(&directory, &mutation);
    let diagnostic = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(
        !output.status.success(),
        "overlapping outcomes must be refused; got:\n{diagnostic}"
    );
    assert!(
        diagnostic.contains("gate"),
        "diagnostic must locate gate: {diagnostic}"
    );
    assert!(
        ["overlap", "exclusive", "disjoint"]
            .iter()
            .any(|phrase| diagnostic.to_ascii_lowercase().contains(phrase)),
        "diagnostic must explain the outcome overlap: {diagnostic}"
    );
}
