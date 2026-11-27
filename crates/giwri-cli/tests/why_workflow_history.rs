//! The workflow-history `why` questions at the actual process boundary.

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

// A 0.5.1 Ritual: `ritual track` records only the producer-routed surface
// until a 0.6 normalized-definition identity exists (`schema_not_executable`
// otherwise). Move this to 0.6.0 when `ritual record` accepts it.
const RITUAL: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\n",
    "name = \"history-query\"\n",
    "entries = [\"work\"]\n",
    "default-runtime = \"local\"\n",
    "runtime.local.capabilities = []\n\n",
    "[ritual.summon.work]\n",
    "command = [\"true\"]\n",
);

fn giwri() -> Command {
    Command::cargo_bin("giwri").expect("the current CLI binary is built for this integration test")
}

fn project_args(project: &TempDir) -> Vec<String> {
    vec![
        "--json".to_owned(),
        "--project".to_owned(),
        project
            .path()
            .to_str()
            .expect("temp path is UTF-8")
            .to_owned(),
    ]
}

fn query(project: &TempDir, noun: &str, id: &str) -> serde_json::Value {
    let mut args = project_args(project);
    args.extend(["why".to_owned(), noun.to_owned(), id.to_owned()]);
    let output = giwri()
        .args(args)
        .output()
        .expect("the actual binary starts");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("the actual command emits JSON")
}

#[test]
fn actual_binary_answers_all_three_workflow_history_questions_without_a_working_document() {
    let project = TempDir::new().expect("an isolated project directory");
    let ritual_path = project.path().join("ritual.toml");
    fs::write(&ritual_path, RITUAL).expect("the tracked Ritual is written");

    let initialized = giwri()
        .args([
            "--json",
            "--project",
            project.path().to_str().expect("temp path is UTF-8"),
            "init",
        ])
        .output()
        .expect("the actual binary starts");
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );

    let tracked = giwri()
        .args([
            "--json",
            "--project",
            project.path().to_str().expect("temp path is UTF-8"),
            "ritual",
            "track",
            ritual_path.to_str().expect("temp path is UTF-8"),
            "--name",
            "history-query",
        ])
        .output()
        .expect("the actual binary starts");
    assert!(
        tracked.status.success(),
        "{}",
        String::from_utf8_lossy(&tracked.stderr)
    );
    let tracked: serde_json::Value =
        serde_json::from_slice(&tracked.stdout).expect("track emits JSON");
    let payload = &tracked["payload"];
    let grimoire = payload["grimoire"].as_str().expect("Grimoire ID");
    let revision = payload["root_revision"].as_str().expect("root ID");
    let bloodline = payload["bloodline"].as_str().expect("Bloodline ID");

    // If a query tries to re-open or parse the mutable definition, all three
    // questions fail. Their facts are already in the project's admitted store.
    fs::write(&ritual_path, "not a Ritual").expect("the current file is changed");

    let grimoire_report = query(&project, "grimoire", grimoire);
    assert_eq!(grimoire_report["payload"]["grimoire"], grimoire);
    assert_eq!(grimoire_report["payload"]["root_revision"], revision);

    let revision_report = query(&project, "ritual-revision", revision);
    assert_eq!(revision_report["payload"]["ritual_revision"], revision);
    assert_eq!(revision_report["payload"]["placement"], "tethered");

    let bloodline_report = query(&project, "bloodline", bloodline);
    assert_eq!(bloodline_report["payload"]["selection"]["state"], "scion");
    assert_eq!(
        bloodline_report["payload"]["selection"]["claimants"],
        serde_json::json!([revision])
    );
}
