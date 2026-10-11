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
use giwri_domain::RecordKind;
use giwri_engine::{GraphInstanceRecord, RouteDecisionMatch, RouteDecisionRecord};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use std::fs;
use std::path::Path;
use std::sync::Arc;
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
    "command = [\"sh\", \"-c\", \"test -s input/report.txt && test -d now && cp input/report.txt out/report.txt\"]\n",
    "input = [\n",
    "  { from = \"build-report.report\", target = \"/input/report.txt\", access = \"read\" },\n",
    "  { from = \"reobserve-source.snapshot\", target = \"/now\", access = \"read\" },\n",
    "]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    "after = [\"reobserve-source\"]\n\n",
    // Publish is the engine-side boundary sink: no Runtime, no Waking, no slots.
    "[ritual.summon.publish-report]\n",
    "publish = { from = \"vigil-report.report\", destination = \"published/report.txt\" }\n",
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

fn awaken_with_rounds(root: &Path, rounds: u8) -> std::process::Output {
    giwri()
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 path"),
            "awaken",
            root.join("ritual.toml").to_str().expect("a UTF-8 path"),
            "--unsandboxed",
            "--unlinked",
            "--max-in-flight",
            "1",
            "--argument",
            &format!("rounds={rounds}"),
        ])
        .output()
        .expect("the command runs")
}

fn graph_instance_id(root: &Path) -> String {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the actual binary leaves a readable object store")
        .expect("the actual binary creates its object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the actual binary leaves a readable registry");
    let admissions = registry
        .enumerate(Some(RecordKind::GraphInstance))
        .expect("the registry enumerates GraphInstance admissions");
    let [admission] = admissions.as_slice() else {
        panic!("one awaken invocation admits exactly one GraphInstance")
    };
    GraphInstanceRecord::decode(
        &content
            .load(&admission.digest())
            .expect("the admitted GraphInstance body is retained"),
    )
    .expect("the GraphInstance body decodes")
    .id()
    .to_string()
}

fn route_decisions(root: &Path) -> Vec<RouteDecisionRecord> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the actual binary leaves a readable object store")
        .expect("the actual binary creates its object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the actual binary leaves a readable registry");
    registry
        .enumerate(Some(RecordKind::RouteDecision))
        .expect("the registry enumerates route decisions")
        .iter()
        .map(|admission| {
            RouteDecisionRecord::decode(
                &content
                    .load(&admission.digest())
                    .expect("the route decision body is retained"),
            )
            .expect("the route decision body decodes")
        })
        .collect()
}

fn report(root: &Path, graph_instance: &str) -> std::process::Output {
    giwri()
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 path"),
            "report",
            graph_instance,
        ])
        .output()
        .expect("the report command runs")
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

/// Bounded recurrence through the actual binary: an invocation value fixes
/// the visit budget, carry is delivered to two selected branches, their values
/// are joined, and a typed output predicate requests another visit or closes
/// successfully.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the end-to-end recurrence specimen and its assertions stay together as one CLI contract"
)]
fn the_real_binary_runs_bounded_fanout_join_carry_and_terminal_accounting() {
    const RECURRENCE: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nname = \"bounded-stop\"\nentries = [\"iterate\"]\n",
        "default-runtime = \"local\"\nruntime.local.capabilities = []\n\n",
        "[ritual.argument.rounds]\nkind = \"json\"\n",
        "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 1\n\n",
        "[ritual.argument.score]\nkind = \"json\"\n",
        "shape = { type = \"integer\", min = 0, max = 1 }\ndefault = 0\n\n",
        "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
        "max_visits = { from = \"invocation.rounds\" }\npolicy.resolved = [\"fold\"]\n\n",
        "carry.score = { kind = \"json\", shape = { type = \"integer\", min = 0, max = 2 }, first = \"invocation.score\", next = \"choose.score\" }\n\n",
        "[ritual.summon.fold]\n",
        "command = [\"true\"]\n",
        "policy.resolved = [\"inspect-a\", \"inspect-b\"]\n\n",
        "[ritual.summon.inspect-a]\n",
        "command = [\"sh\", \"-c\", \"printf '%s' \\\"$CARRY\\\" > out/score.json\"]\n",
        "input = [{ from = \"visit.score\", env = \"CARRY\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.score = { path = \"/out/score.json\", kind = \"json\", shape = { type = \"integer\", min = 0, max = 2 } }\n\n",
        "[ritual.summon.inspect-b]\n",
        "command = [\"sh\", \"-c\", \"printf '%s' \\\"$CARRY\\\" > out/score.json\"]\n",
        "input = [{ from = \"visit.score\", env = \"CARRY\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.score = { path = \"/out/score.json\", kind = \"json\", shape = { type = \"integer\", min = 0, max = 2 } }\n\n",
        "[ritual.summon.choose]\n",
        "command = [\"sh\", \"-c\", \"A=$(cat in/a.json); B=$(cat in/b.json); test \\\"$A\\\" = \\\"$B\\\"; NEXT=$((A + 1)); printf '%s' \\\"$NEXT\\\" > out/score.json; if [ \\\"$ROUND\\\" -lt \\\"$MAX\\\" ]; then printf true > out/repeat.json; else printf false > out/repeat.json; fi\"]\n",
        "input = [",
        " { from = \"inspect-a.score\", target = \"/in/a.json\", access = \"read\" },",
        " { from = \"inspect-b.score\", target = \"/in/b.json\", access = \"read\" },",
        " { from = \"visit.number\", env = \"ROUND\" },",
        " { from = \"visit.max_visits\", env = \"MAX\" },",
        "]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.score = { path = \"/out/score.json\", kind = \"json\", shape = { type = \"integer\", min = 0, max = 2 } }\n",
        "slots.repeat = { path = \"/out/repeat.json\", kind = \"json\", shape = { type = \"boolean\" } }\n",
        "route = [",
        " { when = { output = \"repeat\", eq = true }, to = [\"iterate\"] },",
        " { when = { output = \"repeat\", eq = false }, to = [\"finish\"] },",
        "]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"choose\"]\n",
        "route = [{ when = \"otherwise\", to = [] }]\n",
    );

    for (rounds, expected_visits) in [(1, 1), (2, 2)] {
        let root = project();
        fs::write(root.path().join("ritual.toml"), RECURRENCE)
            .expect("the recurrence Ritual is written");
        let output = awaken_with_rounds(root.path(), rounds);
        assert!(
            output.status.success(),
            "bounded stop is successful: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
        let value: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("the real binary emits a JSON envelope");
        let payload = &value["payload"];
        assert_eq!(payload["outcome"]["successes"], 1, "{payload}");
        assert_eq!(payload["outcome"]["failures"], 0, "{payload}");
        assert_eq!(payload["outcome"]["exhausted"], 0, "{payload}");
        assert_eq!(payload["outcome"]["success_fraction"], "1/1", "{payload}");
        assert_eq!(
            payload["visits"]
                .as_array()
                .expect("the payload includes actual Summon visits")
                .iter()
                .filter(|visit| visit["summon"] == "iterate")
                .count(),
            expected_visits,
            "{payload}"
        );
        for summon in ["inspect-a", "inspect-b", "choose"] {
            assert_eq!(
                payload["visits"]
                    .as_array()
                    .expect("the payload includes actual Summon visits")
                    .iter()
                    .filter(|visit| visit["summon"] == summon)
                    .count(),
                expected_visits,
                "the fan-out branch and joined selector run once per visit: {payload}"
            );
        }
        let visits = payload["visits"]
            .as_array()
            .expect("the payload includes actual Summon visits");
        assert_eq!(
            visits
                .iter()
                .filter(|visit| visit["summon"] == "finish")
                .count(),
            expected_visits,
            "the unselected terminal alternative is represented as skipped per visit: {payload}"
        );
        assert_eq!(
            visits
                .iter()
                .filter(|visit| visit["summon"] == "finish" && visit["disposition"] == "resolved")
                .count(),
            1,
            "one terminal branch resolves after the final joined visit: {payload}"
        );

        let instance = graph_instance_id(root.path());
        let policy_decisions = route_decisions(root.path());
        assert!(
            policy_decisions.iter().any(|decision| {
                decision.route_site().as_str() == "iterate"
                    && matches!(
                        decision.matching(),
                        RouteDecisionMatch::PolicyDisposition {
                            disposition: giwri_domain::Disposition::Resolved,
                            targets,
                        } if targets.iter().any(|target| target.as_str() == "fold")
                    )
                    && decision.requested_targets().len() == 1
                    && decision.requested_targets()[0].as_str() == "fold"
                    && decision.admitted_targets() == decision.requested_targets()
            }),
            "the actual binary durably records a resolved legacy policy as a typed policy-disposition match"
        );
        let reported = report(root.path(), &instance);
        assert!(
            reported.status.success(),
            "the real report command succeeds: stdout={} stderr={}",
            String::from_utf8_lossy(&reported.stdout),
            String::from_utf8_lossy(&reported.stderr),
        );
        let report: serde_json::Value = serde_json::from_slice(&reported.stdout)
            .expect("the real report command emits a JSON envelope");
        assert_eq!(report["payload"]["outcome"]["successes"], 1, "{report}");
        assert_eq!(report["payload"]["outcome"]["failures"], 0, "{report}");
        assert_eq!(
            report["payload"]["outcome"]["success_fraction"], "1/1",
            "{report}"
        );
        let cycles = report["payload"]["outcome"]["cycles"]
            .as_array()
            .expect("the GraphInstance report retains cycle progress");
        assert_eq!(cycles.len(), 1, "{report}");
        assert_eq!(cycles[0]["entry"], "iterate", "{report}");
        assert_eq!(cycles[0]["current_visit"], expected_visits, "{report}");
        assert_eq!(cycles[0]["budget"], rounds, "{report}");
    }
}
