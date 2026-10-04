//! The worked boundary example, executed end to end through the real `giwri`
//! binary against a real project on a real filesystem.
//!
//! `examples/boundary-summons/ritual.toml` is the shape this pins — admission
//! Capture feeds ordinary work, a later explicit Capture re-observes mutable
//! project state at a causal point, a Vigil gates publication, and an
//! engine-side Publish applies the artifact to the project's own mutable
//! filesystem. It is the same graph with the local bootstrap Runtime in place
//! of the shipped OCI one, because the shipped example's `busybox` image is not
//! something a hermetic test may reach for; every boundary rule this exercises
//! is the engine's, not the Runtime's.
//!
//! `crates/giwri-grammar/tests/boundary_summon_example.rs` stays parse-only:
//! the definition layer cannot depend on the CLI, so the executable half lives
//! here.

#![cfg(unix)]

use assert_cmd::Command;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

/// The executable worked example. Each Summon is annotated with the boundary
/// law it stands for.
const EXAMPLE: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\n",
    "name = \"boundary-summons\"\n",
    "entries = [\"build-report\"]\n",
    "default-runtime = \"local\"\n",
    "runtime.local.capabilities = []\n\n",
    // GraphInstance admission captured `project.capture` exactly once before
    // this entry became eligible. Ordinary work consumes that pinned state.
    "[ritual.summon.build-report]\n",
    "command = [\"sh\", \"-c\", \"ls src > out/report.txt\"]\n",
    "input = [{ from = \"project.capture\", target = \"/src\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n\n",
    // A later explicit Capture is a fresh causal observation of mutable project
    // state. It refines the project `[capture]` grant and creates no Waking.
    "[ritual.summon.reobserve-source]\n",
    "capture = { source = \"src\" }\n",
    "slots.snapshot = { kind = \"tree\" }\n",
    "after = [\"build-report\"]\n\n",
    // The Vigil is ordinary graph work over immutable data, and it sees the
    // re-observed state beside the artifact it is gating.
    "[ritual.summon.vigil-report]\n",
    "command = [\"sh\", \"-c\", \"test -s input/report.txt && test -d now\"]\n",
    "input = [\n",
    "  { from = \"build-report.report\", target = \"/input/report.txt\", access = \"read\" },\n",
    "  { from = \"reobserve-source.snapshot\", target = \"/now\", access = \"read\" },\n",
    "]\n",
    "after = [\"reobserve-source\"]\n\n",
    // Publish is the engine-side boundary sink: no Runtime, no Waking, no slots.
    "[ritual.summon.publish-report]\n",
    "publish = { from = \"build-report.report\", destination = \"published/report.txt\" }\n",
    "after = [\"vigil-report\"]\n",
);

fn giwri() -> Command {
    Command::cargo_bin("giwri").expect("the command builds")
}

/// A project root with the `[capture]` grant every boundary crossing is
/// measured against, and a `src/` the example observes.
fn project() -> TempDir {
    let root = TempDir::new().expect("a temporary project");
    fs::write(
        root.path().join("giwri.toml"),
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"boundary-summons\"\n[capture]\ninclude = [\"src\"]\n",
    )
    .expect("the configuration is written");
    fs::create_dir(root.path().join("src")).expect("the fixture directory");
    // A bare-file Publish synthesizes no directories: unlike a tree, a file
    // source contains no directory structure to publish, so the destination's
    // parent must already be a directory. The project provides it.
    fs::create_dir(root.path().join("published")).expect("the destination parent");
    fs::write(root.path().join("src/main.txt"), b"one\n").expect("the fixture is written");
    fs::write(root.path().join("ritual.toml"), EXAMPLE).expect("the example is written");
    root
}

fn awaken(root: &Path) -> serde_json::Value {
    let output = giwri()
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 path"),
            "awaken",
            root.join("ritual.toml").to_str().expect("a UTF-8 path"),
            "--unsandboxed",
            "--unlinked",
        ])
        .output()
        .expect("the command runs");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "the terminal envelope is JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    assert!(
        value["payload"].get("visits").is_some(),
        "the envelope is an awaken payload: {value}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    value
}

fn disposition(payload: &serde_json::Value, summon: &str) -> String {
    payload["payload"]["visits"]
        .as_array()
        .expect("the payload lists its visits")
        .iter()
        .find(|visit| visit["summon"] == summon)
        .map_or_else(
            || "<never visited>".to_owned(),
            |visit| visit["disposition"].as_str().unwrap_or("?").to_owned(),
        )
}

/// The whole worked example, end to end: every Activation resolves, the
/// engine-side Publish put the artifact on the project's own mutable
/// filesystem, and a second run refuses to overwrite what the first one
/// created.
#[test]
fn the_boundary_example_runs_admission_capture_reobserve_vigil_and_publish() {
    let root = project();

    let first = awaken(root.path());
    for summon in [
        "build-report",
        "reobserve-source",
        "vigil-report",
        "publish-report",
    ] {
        assert_eq!(
            disposition(&first, summon),
            "resolved",
            "{summon} did not resolve: {first}"
        );
    }

    // The report lists the instance-initial project state the admission
    // Capture pinned, which under the allowlist is exactly what the grant
    // names — `src` — plus the manifest, which is project-reserved and
    // captured without being listed. `published/` and `ritual.toml` are on
    // the mutable root and outside the grant, so they are not in it; the
    // engine-private `.giwri` root never is.
    let published = root.path().join("published/report.txt");
    let report = fs::read_to_string(&published).expect("the artifact was published");
    assert_eq!(
        report, "giwri.toml\nsrc\n",
        "the engine applied the immutable artifact to the mutable project"
    );

    // Safe Publish is create-or-refuse. The second run's Publish finds its
    // destination occupied, establishes the collision before mutating
    // anything, and terminalizes `execution_failed` with the destination
    // exactly as the first run left it — never `publish_ambiguous`, which
    // would claim an uncertainty that does not exist here.
    fs::write(root.path().join("src/second.txt"), b"two\n").expect("the project moves on");
    let second = awaken(root.path());
    assert_eq!(disposition(&second, "build-report"), "resolved");
    assert_eq!(
        disposition(&second, "reobserve-source"),
        "resolved",
        "the later Capture observes the project as it now stands"
    );
    assert_eq!(disposition(&second, "vigil-report"), "resolved");
    assert_eq!(disposition(&second, "publish-report"), "execution_failed");
    assert_eq!(
        fs::read_to_string(&published).expect("still there"),
        report,
        "GIWRI declined to overwrite what was already at the destination"
    );
}
