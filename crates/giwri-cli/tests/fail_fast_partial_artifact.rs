//! A fail-fast stop must discard a running member's partial output.
#![cfg(unix)]

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

#[test]
fn stopped_member_does_not_publish_partial_slot() {
    assert_partial_slot_is_discarded("", "");
}

#[test]
fn stopped_networked_member_declared_safe_does_not_publish_partial_slot() {
    assert_partial_slot_is_discarded("capabilities = [\"network\"]", "ambiguous_retry = \"safe\"");
}

/// Run a group whose failing member stops `slow`, which selects a Runtime
/// with `authority` and declares `policy`.
fn assert_partial_slot_is_discarded(authority: &str, policy: &str) {
    let root = TempDir::new().expect("temporary project");
    fs::write(
        root.path().join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fail-fast-partial\"\n[capture]\ninclude = []\n"),
    )
    .expect("write project configuration");
    // This test explicitly uses `--unsandboxed`, so the marker is an external
    // synchronization point shared by the two worker processes. It guarantees
    // that the failing member cannot finish before `slow` has written its
    // partial slot.
    let marker = root.path().join("slow-ready");
    let ritual = concat!("\n", giwri_grammar::schema_line!(), r#"[ritual]
name = "fail-fast-partial"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.runtime.slow]
__AUTHORITY__
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.fail]
command = ["sh", "-c", "i=0; while [ \"$i\" -lt 100 ]; do if [ -e '__MARKER__' ]; then exit 1; fi; sleep 0.05; i=$((i + 1)); done; exit 2"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.slow]
runtime = "slow"
__POLICY__
command = ["sh", "-c", "printf partial > out/report; : > '__MARKER__'; i=0; while [ \"$i\" -lt 100 ]; do sleep 0.05; i=$((i + 1)); done; exit 0"]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.group.suites]
members = ["fail", "slow"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.check_absence]
command = ["sh", "-c", "test ! -e in/report"]
when = { producer = "suites", outcome = "stopped" }
input = [{ from = "slow.report", target = "/in/report", access = "read", optional = true }]
"#)
    .replace("__AUTHORITY__", authority)
    .replace("__POLICY__", policy)
    .replace("__MARKER__", marker.to_str().expect("marker path is UTF-8"));
    fs::write(root.path().join("ritual.toml"), ritual).expect("write Ritual");

    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .args(["--json", "--project"])
        .arg(root.path())
        .arg("invoke")
        .arg(root.path().join("ritual.toml"))
        .args(["--unsandboxed", "--unlinked", "--max-in-flight", "2"])
        .output()
        .expect("run actual binary");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("CLI emits a JSON envelope");
    assert!(
        output.status.success(),
        "execution failed: {envelope}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    assert!(
        visits.iter().any(|visit| visit["summon"] == "slow"
            && visit["disposition"] == "cancelled"
            && visit["attempted"] == true),
        "the running member is cancelled after the stop: {envelope}"
    );
    assert!(
        visits.iter().any(|visit| visit["summon"] == "check_absence"
            && visit["attempted"] == true
            && visit["disposition"] == "resolved"),
        "the stopped outcome admits the absence check: {envelope}"
    );
}
