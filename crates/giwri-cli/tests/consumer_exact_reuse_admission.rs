//! Real-binary coverage for the §11.12 stateless retry guardrail.

use assert_cmd::Command;
use std::{fs, path::Path};
use tempfile::TempDir;

const VARYING_RETRY: &str = include_str!("fixtures/admission-exact-reuse.toml");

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
    fs::write(&ritual, source).expect("write stateless retry Ritual");
    validate(&ritual)
}

#[test]
fn exact_reuse_is_accepted_when_iteration_number_varies_the_retry() {
    let directory = TempDir::new().expect("temporary specimen directory");
    let output = write_and_validate(&directory, VARYING_RETRY);
    assert!(
        output.status.success(),
        "iteration.number makes exact reuse safe; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn exact_reuse_without_a_varying_input_is_refused() {
    let directory = TempDir::new().expect("temporary specimen directory");
    let baseline = write_and_validate(&directory, VARYING_RETRY);
    assert!(
        baseline.status.success(),
        "the positive exact-reuse baseline must validate before mutation; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&baseline.stdout),
        String::from_utf8_lossy(&baseline.stderr),
    );

    let mutation = VARYING_RETRY.replace(
        "input = [{ from = \"job.iteration.number\", env = \"ROUND\" }]\n",
        "",
    );
    assert_ne!(
        mutation, VARYING_RETRY,
        "the varying input mutation applies"
    );
    let output = write_and_validate(&directory, &mutation);
    let diagnostic = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(
        !output.status.success(),
        "exact reuse without a varying input must be refused; got:\n{diagnostic}"
    );
    let diagnostic = diagnostic.to_ascii_lowercase();
    assert!(
        diagnostic.contains("job"),
        "refusal must locate the loop entry: {diagnostic}"
    );
    assert!(
        diagnostic.contains("exact") || diagnostic.contains("varying"),
        "refusal must identify the exact-reuse variation rule: {diagnostic}"
    );
}
