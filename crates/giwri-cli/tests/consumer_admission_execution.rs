//! Consumer-declared fan-out through the real binary and local execution path.
#![cfg(unix)]

use assert_cmd::Command;
use std::fs;
use tempfile::TempDir;

const FAN_OUT: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "consumer-fanout"
entries = ["producer"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.producer]
command = ["/bin/sh", "-c", "printf 'artifact' > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.first]
command = ["/bin/sh", "-c", "test \"$(cat in/value)\" = artifact"]
input = [{ from = "producer.value", target = "/in/value", access = "read" }]
[ritual.summon.second]
command = ["/bin/sh", "-c", "test \"$(cat in/value)\" = artifact"]
input = [{ from = "producer.value", target = "/in/value", access = "read" }]
[ritual.summon.third]
command = ["/bin/sh", "-c", "test \"$(cat in/value)\" = artifact"]
input = [{ from = "producer.value", target = "/in/value", access = "read" }]
"#
);

fn project(source: &str) -> TempDir {
    let root = TempDir::new().expect("temporary project");
    fs::write(
        root.path().join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fanout\"\n[capture]\ninclude = [\"input.txt\"]\n"),
    )
    .expect("write project configuration");
    fs::write(root.path().join("input.txt"), "fixture").expect("write captured file");
    fs::write(root.path().join("ritual.toml"), source).expect("write Ritual");
    root
}

fn awaken(root: &TempDir) -> serde_json::Value {
    awaken_with_capacity(root, "3")
}

fn awaken_with_capacity(root: &TempDir, capacity: &str) -> serde_json::Value {
    let ritual = root.path().join("ritual.toml");
    let output = Command::cargo_bin("giwri")
        .expect("CLI binary")
        .arg("--json")
        .arg("--project")
        .arg(root.path())
        .arg("awaken")
        .arg(&ritual)
        .args(["--unsandboxed", "--unlinked", "--max-in-flight", capacity])
        .output()
        .expect("run actual binary");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the CLI reports a JSON envelope");
    assert!(output.status.success(), "execution failed: {envelope}");
    envelope
}

#[test]
fn three_consumers_run_without_producer_routing() {
    let envelope = awaken(&project(FAN_OUT));
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    for summon in ["producer", "first", "second", "third"] {
        assert_eq!(
            visits
                .iter()
                .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
                .count(),
            1,
            "expected exactly one attempt for {summon}: {envelope}"
        );
    }
    assert_eq!(envelope["payload"]["outcome"]["successes"], 3);
    assert_eq!(envelope["payload"]["outcome"]["failures"], 0);
}

#[test]
fn claimed_nonzero_exit_supplies_its_declared_slot() {
    let source = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "claimed-exit"
entries = ["gate"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.gate]
command = ["/bin/sh", "-c", "printf 'failure report' > out/report; exit 1"]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.diagnose]
command = ["/bin/sh", "-c", "test \"$(cat in/report)\" = 'failure report'"]
when = { producer = "gate", outcome = "fail" }
input = [{ from = "gate.report", target = "/in/report", access = "read" }]
"#
    );
    let envelope = awaken(&project(source));
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    assert!(
        visits
            .iter()
            .any(|visit| { visit["summon"] == "diagnose" && visit["attempted"] == true }),
        "the fail outcome admits the consumer: {envelope}"
    );
    assert_eq!(envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(envelope["payload"]["outcome"]["failures"], 0);
}

#[test]
fn quorum_counts_a_failed_member_and_admits_one_outcome() {
    let source = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "quorum"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["/bin/sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.one]
command = ["/bin/sh", "-c", "exit 0"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.two]
command = ["/bin/sh", "-c", "exit 0"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.three]
command = ["/bin/sh", "-c", "exit 9"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.group.reviewers]
members = ["one", "two", "three"]
outcomes.approve = { at-least = 2, of = "approve" }
outcomes.changes = { fewer-than = 2, of = "approve" }
[ritual.summon.accept]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "reviewers", outcome = "approve" }
[ritual.summon.revise]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "reviewers", outcome = "changes" }
"#
    );
    let envelope = awaken(&project(source));
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    assert!(
        visits
            .iter()
            .any(|visit| visit["summon"] == "accept" && visit["attempted"] == true),
        "quorum admits accept: {envelope}"
    );
    assert!(
        !visits.iter().any(|visit| visit["summon"] == "revise"),
        "the unselected alternative has no Activation: {envelope}"
    );
    assert_eq!(envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(envelope["payload"]["outcome"]["failures"], 0);
}

#[test]
fn stateless_retry_advances_the_visit_until_done() {
    let source = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "stateless-retry"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 3
[ritual.summon.attempt]
command = ["/bin/sh", "-c", "if [ \"$ROUND\" -lt 2 ]; then exit 75; else exit 0; fi"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
input = [{ from = "attempt.iteration.number", env = "ROUND" }]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
[ritual.summon.done]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "attempt", outcome = "ok" }
"#
    );
    let envelope = awaken(&project(source));
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    assert_eq!(
        visits
            .iter()
            .filter(|visit| visit["summon"] == "attempt" && visit["attempted"] == true)
            .count(),
        2,
        "one retry and one successful visit: {envelope}"
    );
    assert_eq!(
        visits
            .iter()
            .filter(|visit| visit["summon"] == "done" && visit["attempted"] == true)
            .count(),
        1,
        "the exit claimant runs once: {envelope}"
    );
    assert_eq!(envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(envelope["payload"]["outcome"]["failures"], 0);
}

#[test]
fn fail_fast_cancels_queued_members_without_starting_them() {
    let source = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "queued-cancellation"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["/bin/sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.a]
command = ["/bin/sh", "-c", "exit 1"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b]
command = ["/bin/sh", "-c", "exit 1"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.c]
command = ["/bin/sh", "-c", "exit 1"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.suites]
members = ["a", "b", "c"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.report]
command = ["/bin/sh", "-c", "exit 0"]
when = { producer = "suites", outcome = "stopped" }
"#
    );
    let envelope = awaken_with_capacity(&project(source), "1");
    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("execution reports visits");
    let members: Vec<_> = visits
        .iter()
        .filter(|visit| ["a", "b", "c"].iter().any(|name| visit["summon"] == *name))
        .collect();
    assert_eq!(members.len(), 3, "one final record per member: {envelope}");
    assert_eq!(
        members
            .iter()
            .filter(|visit| visit["attempted"] == true)
            .count(),
        1,
        "{envelope}"
    );
    assert_eq!(
        members
            .iter()
            .filter(|visit| visit["disposition"] == "cancelled" && visit["attempted"] == false)
            .count(),
        2,
        "{envelope}"
    );
    assert!(
        visits
            .iter()
            .any(|visit| visit["summon"] == "report" && visit["attempted"] == true)
    );
}
