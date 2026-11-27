//! `giwri graph <graph-instance>`: the runtime overlay of plan §7.4 over
//! real recorded runs (settled, exhausted, stopped, unfinished, held), each
//! read cold from the recorded history and held to `report`, `why
//! activation` and `graph <document>` as facts of record.

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::condition_tests::review;
use super::explain_tests::{
    DECISIONS, FAIL_FAST, QUORUM, RETRY, activations, graph_instance, reported, why,
};
use super::resume_tests::{HELD_PUBLISH, NESTED, interrupted};
use super::tests::{awaken, awaken_in_flight, awaken_with, resume};
use crate::history_association::AssociationRequest;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

/// `graph <instance> --json`'s bytes, through the real command line.
fn overlay_bytes(root: &Path, instance: &str) -> (ExitCode, Vec<u8>) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &[
            "giwri",
            "--json",
            "--project",
            root.to_str().unwrap(),
            "graph",
            instance,
        ],
        &mut stdout,
        &mut stderr,
    );
    (code, stdout)
}

/// The overlay payload of the project's one instance, and its text view.
fn overlay(root: &Path) -> (Value, String) {
    let instance = graph_instance(root);
    let (code, bytes) = overlay_bytes(root, &instance);
    assert_eq!(
        code,
        ExitCode::SUCCESS,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope["protocol_version"], 1);
    let text =
        crate::why_execution_command::run_graph_overlay_anchored(false, &held(root), &instance)
            .unwrap();
    (envelope["payload"].clone(), text)
}

/// The static document `graph <document> --json` emits for `text`.
fn static_document(text: &str) -> Value {
    let directory = tempfile::TempDir::new().unwrap();
    let path = directory.path().join("ritual.toml");
    std::fs::write(&path, text).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &["giwri", "--json", "graph", path.to_str().unwrap()],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    serde_json::from_slice::<Value>(&stdout).unwrap()["payload"].clone()
}

fn set(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect()
}

/// Everything the overlay of a recorded run must agree with, whatever the
/// run: `report`'s leaves and claimants for each branch, `why activation`'s
/// admission for each Activation, the static document of the pinned
/// definition, byte-identical output across reads, every node id resolving
/// in that document, and a text view that begins with the static one.
fn agrees(root: &Path, text: &str) -> Value {
    let (payload, view) = overlay(root);
    assert_eq!(payload["overlay_schema"], 1);
    assert_eq!(payload["graph_instance"], graph_instance(root));
    let topology = &payload["topology"];
    assert_eq!(
        *topology,
        static_document(text),
        "the overlay changes no static fact"
    );
    let (report, _) = reported(root);
    let branches = payload["branches"].as_array().unwrap();
    assert_eq!(branches.len(), report["branches"].as_array().unwrap().len());
    for branch in branches {
        let reported = report["branches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|leaf| leaf["leaf_continuation"] == branch["leaf_continuation"])
            .expect("the overlay's branch is a reported branch");
        assert_eq!(set(&branch["leaves"]), set(&reported["outcome"]["leaves"]));
        assert_eq!(
            set(&branch["claimants"]),
            set(&reported["outcome"]["claimants"])
        );
        for activation in branch["activations"].as_array().unwrap() {
            let id: giwri_domain::RecordId =
                activation["activation"].as_str().unwrap().parse().unwrap();
            assert_eq!(activation["admission"], why(root, id).0, "{activation:#}");
        }
    }
    let ids: BTreeSet<&str> = topology["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap())
        .collect();
    for branch in branches {
        for (list, field) in [
            ("visits", "entry"),
            ("activations", "node"),
            ("claimants", "summon"),
            ("cohorts", "group"),
            ("stops", "group"),
            ("leaves", "node"),
        ] {
            for item in branch[list].as_array().unwrap() {
                let node = item[field].as_str().unwrap();
                // An exhaustion leaf names its loop's entry.
                assert!(ids.contains(node), "{list}.{field} {node}");
            }
        }
    }
    let instance = graph_instance(root);
    assert_eq!(
        overlay_bytes(root, &instance),
        overlay_bytes(root, &instance)
    );
    let line = overlay_bytes(root, &instance).1;
    let line = line.strip_suffix(b"\n").unwrap();
    assert_eq!(
        giwri_domain::CanonicalJson::parse(line)
            .unwrap()
            .to_canonical_bytes(),
        line
    );
    let topology: giwri_protocol::StaticTopology =
        serde_json::from_value(topology.clone()).unwrap();
    assert!(
        view.starts_with(&crate::graph_command::text_view(&topology)),
        "{view}"
    );
    payload
}

fn branch(payload: &Value) -> &Value {
    let [branch] = payload["branches"].as_array().unwrap().as_slice() else {
        panic!("one branch: {payload:#}");
    };
    branch
}

/// (path, status, exited by, exhaustion handled) per visit.
fn visits(branch: &Value) -> Vec<(String, String, Vec<String>, Option<bool>)> {
    branch["visits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|visit| {
            (
                visit["path"].as_str().unwrap().to_owned(),
                visit["status"].as_str().unwrap().to_owned(),
                visit["exited_by"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|node| node.as_str().unwrap().to_owned())
                    .collect(),
                visit["exhaustion"]["handled"].as_bool(),
            )
        })
        .collect()
}

fn visit(
    path: &str,
    status: &str,
    exited_by: &[&str],
    handled: Option<bool>,
) -> (String, String, Vec<String>, Option<bool>) {
    (
        path.to_owned(),
        status.to_owned(),
        exited_by.iter().map(|node| (*node).to_owned()).collect(),
        handled,
    )
}

/// (node, scope, state, disposition) per Activation.
fn states(branch: &Value) -> Vec<(String, String, String, String)> {
    branch["activations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|activation| {
            (
                activation["node"].as_str().unwrap().to_owned(),
                activation["scope"].as_str().unwrap().to_owned(),
                activation["state"].as_str().unwrap().to_owned(),
                activation["result"]["disposition"]
                    .as_str()
                    .unwrap_or("-")
                    .to_owned(),
            )
        })
        .collect()
}

/// A settled run with a gate, failures and a stranded join: every
/// Activation is settled with its result and fate, the outcome set of the
/// gate is carried, and no visit exists.
#[test]
fn a_settled_run_overlays_its_activations_and_leaves() {
    let project = project();
    awaken_with(
        project.path(),
        DECISIONS,
        &["seed".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the run executes");
    let payload = agrees(project.path(), DECISIONS);
    let branch = branch(&payload);
    assert_eq!(branch["visits"], serde_json::json!([]));
    let gate = branch["activations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activation| activation["node"] == "gate")
        .unwrap();
    assert_eq!(gate["state"], "settled");
    assert_eq!(gate["result"]["disposition"], "resolved");
    assert_eq!(gate["result"]["outcomes"], serde_json::json!(["stop"]));
    assert!(
        gate["result"]["fate"]
            .as_str()
            .unwrap()
            .starts_with("activation_resolution:"),
        "{gate:#}"
    );
    let broken = states(branch)
        .into_iter()
        .find(|(node, ..)| node == "broken")
        .unwrap();
    assert_eq!(broken.3, "execution_failed");
    // Sorted by scope, then node: the root's Activations by name.
    let nodes: Vec<String> = states(branch).into_iter().map(|(node, ..)| node).collect();
    let mut sorted = nodes.clone();
    sorted.sort();
    assert_eq!(nodes, sorted);
}

/// A loop is a tree of visits: each continued visit, the visit its gate
/// ended (exited by the exit consumer), and an exhausted final visit whose
/// exhaustion an exit claims.
#[test]
fn a_loop_overlays_its_visit_tree() {
    let done = project();
    let text = review("3", "1", "1", "done");
    awaken(done.path(), &text).expect("the loop runs");
    let payload = agrees(done.path(), &text);
    assert_eq!(
        visits(branch(&payload)),
        [
            visit("review#1", "continued", &[], None),
            visit("review#2", "exited", &["report"], None),
        ]
    );
    let first = &branch(&payload)["visits"][0];
    assert_eq!(first["entry"], "review");
    assert_eq!(
        (first["ordinal"].as_u64(), first["budget"].as_u64()),
        (Some(1), Some(3))
    );
    assert!(first["parent"].is_null());
    assert!(first["visit"].as_str().unwrap().starts_with("loop_visit:"));

    let exhausted = project();
    let text = review("2", "*", "1", "revise");
    awaken(exhausted.path(), &text).expect("the loop exhausts");
    let payload = agrees(exhausted.path(), &text);
    assert_eq!(
        visits(branch(&payload)),
        [
            visit("review#1", "continued", &[], None),
            visit("review#2", "exhausted", &["report"], Some(true)),
        ]
    );
}

/// An unhandled exhaustion is an exhausted leaf and an unhandled visit; a
/// visit whose gate failed with nothing to claim it ended there.
#[test]
fn an_unhandled_exhaustion_and_a_failed_gate_end_their_visits() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    let payload = agrees(project.path(), RETRY);
    let branch = branch(&payload);
    assert_eq!(
        visits(branch),
        [
            visit("attempt#1", "continued", &[], None),
            visit("attempt#2", "exhausted", &[], Some(false)),
        ]
    );
    let exhaustion = branch["visits"][1]["exhaustion"]["fact"].clone();
    let leaf = &branch["leaves"][0];
    assert_eq!(
        (leaf["class"].as_str(), &leaf["fact"]),
        (Some("exhausted"), &exhaustion)
    );

    let failed = super::super::tests::project();
    let text = review("3", "*", "1", "done").replace("test \\\"$v\\\" = done || exit 10", "exit 3");
    assert_ne!(text, review("3", "*", "1", "done"), "the gate now fails");
    awaken(failed.path(), &text).expect("the loop runs");
    let payload = agrees(failed.path(), &text);
    assert_eq!(
        visits(super::overlay_tests::branch(&payload)),
        [visit("review#1", "ended", &[], None)]
    );
}

/// Nested visits name their parent visit, and the inner loop's visits are
/// sorted inside each outer one.
#[test]
fn nested_visits_name_their_parent() {
    let project = project();
    let text = NESTED.replace("__INNER__", "").replace("__CLOSE__", "");
    awaken(project.path(), &text).expect("the nested loops run");
    let payload = agrees(project.path(), &text);
    let branch = branch(&payload);
    let tree: Vec<(String, Option<String>, String)> = branch["visits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|visit| {
            (
                visit["path"].as_str().unwrap().to_owned(),
                visit["parent"].as_str().map(ToOwned::to_owned),
                visit["status"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let some = |path: &str| Some(path.to_owned());
    assert_eq!(
        tree,
        [
            ("outer#1".to_owned(), None, "continued".to_owned()),
            (
                "outer#1/inner#1".to_owned(),
                some("outer#1"),
                "continued".to_owned()
            ),
            (
                "outer#1/inner#2".to_owned(),
                some("outer#1"),
                "exhausted".to_owned()
            ),
            ("outer#2".to_owned(), None, "exhausted".to_owned()),
            (
                "outer#2/inner#1".to_owned(),
                some("outer#2"),
                "continued".to_owned()
            ),
            (
                "outer#2/inner#2".to_owned(),
                some("outer#2"),
                "exhausted".to_owned()
            ),
        ]
    );
    // `close` exits each inner loop on its exhaustion.
    assert_eq!(
        branch["visits"][2]["exited_by"],
        serde_json::json!(["close"])
    );
    assert_eq!(branch["visits"][2]["exhaustion"]["handled"], true);
}

/// A stopped group: its result names the stop, the stop is listed with its
/// occurrence, each member is an Activation with its final result, and a
/// cancelled member is no leaf. An optional member read the stop decides
/// is flagged timing-dependent on the reader.
#[test]
fn a_stopped_group_overlays_its_result_stop_and_members() {
    let project = project();
    let text = FAIL_FAST.replace("__CUT__", "").replace(
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\ninput = [{ from = \"b.value\", target = \"/in/b\", access = \"read\", optional = true }]\n",
    ).replace(
        "[ritual.summon.b]\ncommand = [\"true\"]\n",
        "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"printf b > out/value\"]\nbinding = [{ kind = \"create\", path = \"/out/\" }]\nslots.value = { path = \"/out/value\", kind = \"file\" }\n",
    );
    awaken_in_flight(
        project.path(),
        &text,
        &[],
        &[],
        AssociationRequest::Unlinked,
        1,
    )
    .expect("the stopped group settles");
    let payload = agrees(project.path(), &text);
    let branch = branch(&payload);
    let [cohort] = branch["cohorts"].as_array().unwrap().as_slice() else {
        panic!("one group result: {branch:#}");
    };
    let [stop] = branch["stops"].as_array().unwrap().as_slice() else {
        panic!("one stop: {branch:#}");
    };
    assert_eq!(cohort["group"], "suites");
    assert_eq!(cohort["scope"], "");
    assert_eq!(cohort["outcomes"], serde_json::json!(["stopped"]));
    assert_eq!(cohort["stop"], stop["stop"]);
    assert_eq!(stop["group"], "suites");
    assert_eq!(stop["anchors"].as_array().unwrap().len(), 1);
    let members: BTreeSet<String> = ["a", "b"]
        .iter()
        .map(|member| activations(project.path(), member)[0].to_string())
        .collect();
    assert_eq!(
        cohort["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|member| member.as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>(),
        members
    );
    let states = states(branch);
    assert!(
        states.contains(&(
            "b".to_owned(),
            String::new(),
            "settled".to_owned(),
            "cancelled".to_owned()
        )),
        "{states:?}"
    );
    let report = branch["activations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activation| activation["node"] == "report")
        .unwrap();
    assert_eq!(report["timing_dependent"], serde_json::json!([0]));
    assert!(branch["activations"][0].get("timing_dependent").is_none());
    let view = overlay(project.path()).1;
    assert!(
        view.contains("group suites at root: [stopped] of 2 members, stopped by group_stop:"),
        "{view}"
    );
    assert!(
        view.contains("stop of suites at root: group_stop:"),
        "{view}"
    );
}

/// A counted group with no stop names no stop.
#[test]
fn a_counted_group_overlays_its_result() {
    let project = project();
    awaken_with(
        project.path(),
        QUORUM,
        &["one".to_owned(), "two".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the group settles");
    let payload = agrees(project.path(), QUORUM);
    let branch = branch(&payload);
    assert_eq!(
        branch["cohorts"][0]["outcomes"],
        serde_json::json!(["approve"])
    );
    assert!(branch["cohorts"][0].get("stop").is_none());
    assert_eq!(branch["stops"], serde_json::json!([]));
}

const UNFINISHED: &str = r#"
giwri_schema = "0.6.0"
[ritual]
name = "frontier"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.first]
command = ["sh", "-c", ": > '__MARKER__'; printf one > out/value"]
__POLICY__
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.join]
command = ["true"]
input = [{ from = "first.value", target = "/in/one", access = "read" }]
"#;

/// An unfinished run: the interrupted Activation is active, or held by an
/// `unsafe` ambiguity, what waits on it is a waiting claimant, and nothing
/// is a leaf; after the resume the overlay is the resumed branch's, at a
/// new snapshot.
#[test]
fn an_unfinished_run_overlays_its_active_held_and_waiting_claimants() {
    for (policy, state) in [("", "active"), ("ambiguous_retry = \"unsafe\"", "held")] {
        let project = project();
        let marker = project.path().join("first-ran");
        let text = UNFINISHED
            .replace("__MARKER__", &marker.display().to_string())
            .replace("__POLICY__", policy);
        interrupted(project.path(), &text, &marker, &[]);
        let payload = agrees(project.path(), &text);
        let branch = branch(&payload);
        assert_eq!(branch["leaves"], serde_json::json!([]));
        let first = branch["activations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|activation| activation["node"] == "first")
            .unwrap();
        assert_eq!(first["state"], state);
        assert!(first.get("result").is_none());
        let join = branch["claimants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|claimant| claimant["summon"] == "join")
            .unwrap();
        assert_eq!(join["class"], "waiting");
        if state == "active" {
            let before = payload["snapshot"].clone();
            let root_branch = branch["leaf_continuation"].clone();
            resume(project.path()).expect("the branch resumes");
            let payload = agrees(project.path(), &text);
            assert_ne!(payload["snapshot"], before);
            assert!(
                payload["snapshot"]
                    .as_str()
                    .unwrap()
                    .starts_with("json-value:b3:"),
                "{payload:#}"
            );
            let branch = super::overlay_tests::branch(&payload);
            assert_ne!(
                branch["leaf_continuation"], root_branch,
                "the child is the leaf now"
            );
            assert!(
                states(branch)
                    .iter()
                    .all(|(_, _, state, _)| state == "settled")
            );
        }
    }
}

/// An unfinished visit is running.
#[test]
fn an_unfinished_visit_is_running() {
    let project = project();
    let marker = project.path().join("summarized");
    let text = review("3", "1", "1", "done").replace(
        "command = [\"sh\", \"-c\", \"cp in/notes.json out/summary.json\"]",
        &format!(
            "command = [\"sh\", \"-c\", \": > '{}'; cp in/notes.json out/summary.json\"]",
            marker.display()
        ),
    );
    interrupted(project.path(), &text, &marker, &[]);
    let payload = agrees(project.path(), &text);
    assert_eq!(
        visits(branch(&payload)),
        [visit("review#1", "running", &[], None)]
    );
}

/// An unresolved Publish holds its Activation.
#[test]
fn an_unresolved_publish_is_held() {
    let project = project();
    let marker = project.path().join("a-ran");
    let text = HELD_PUBLISH.replace("__MARKER__", &marker.display().to_string());
    interrupted(project.path(), &text, &marker, &[]);
    let payload = agrees(project.path(), &text);
    let release = branch(&payload)["activations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activation| activation["node"] == "release")
        .expect("the Publish was admitted");
    assert_eq!(release["state"], "held");
    let claimant = branch(&payload)["claimants"]
        .as_array()
        .unwrap()
        .iter()
        .find(|claimant| claimant["summon"] == "release")
        .unwrap();
    assert_eq!(claimant["class"], "held");
}

/// The overlay is of the pinned definition, not the current file.
#[test]
fn the_overlay_reads_the_pinned_definition() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    write_ritual(project.path(), &QUORUM.replace("quorum", "edited"));
    let (payload, _) = overlay(project.path());
    assert_eq!(payload["topology"], static_document(RETRY));
}

/// A name that is not a recorded `GraphInstance` is refused as `report`
/// refuses it; a producer-routed instance has no topology.
#[test]
fn the_overlay_refuses_what_is_not_a_consumer_declared_instance() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    let code = |instance: &str| {
        let (code, bytes) = overlay_bytes(project.path(), instance);
        let envelope: Value = serde_json::from_slice(&bytes).unwrap();
        (code, envelope["error"]["code"].as_str().unwrap().to_owned())
    };
    let activation = activations(project.path(), "attempt")[0].to_string();
    let (refused, wrong_kind) = code(&activation);
    assert_eq!(refused, ExitCode::from(1));
    let report =
        crate::why_execution_command::run_report_anchored(true, &held(project.path()), &activation)
            .expect_err("report refuses it too");
    assert_eq!(wrong_kind, crate::error_code::code(&report));
    let unknown = "graph_instance:01920000-0000-7000-8000-000000000001";
    let (_, unknown_code) = code(unknown);
    let report =
        crate::why_execution_command::run_report_anchored(true, &held(project.path()), unknown)
            .expect_err("report refuses it too");
    assert_eq!(unknown_code, crate::error_code::code(&report));

    let legacy = super::super::tests::project();
    let text = include_str!("../../../tests/fixtures/legacy-0.5.1/recurrence-exhaustion.toml");
    let ritual = write_ritual(legacy.path(), text);
    super::super::run(
        legacy.path(),
        &ritual,
        &[],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the 0.5.1 run executes");
    let (code, bytes) = overlay_bytes(legacy.path(), &graph_instance(legacy.path()));
    assert_eq!(code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope["error"]["code"], "schema_has_no_topology");
}

const TWO_STOPS: &str = r#"
giwri_schema = "0.6.0"
[ritual]
name = "two-stops"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["true"]
[ritual.summon.a1]
command = ["sh", "-c", "exit 1"]
after = ["seed"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b1]
command = ["true"]
after = ["seed"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.a2]
command = ["sh", "-c", "exit 1"]
after = ["seed"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b2]
command = ["true"]
after = ["seed"]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.second]
members = ["a2", "b2"]
fail-fast = { stop-on = ["fail"] }
outcomes.stopped = "stopped"
[ritual.group.first]
members = ["a1", "b1"]
fail-fast = { stop-on = ["fail"] }
outcomes.stopped = "stopped"
"#;

/// Two group occurrences in one scope are listed by group name, and so are
/// their stops, whatever order they were recorded in.
#[test]
fn group_results_and_stops_are_ordered_by_scope_and_group() {
    let project = project();
    awaken_in_flight(
        project.path(),
        TWO_STOPS,
        &[],
        &[],
        AssociationRequest::Unlinked,
        1,
    )
    .expect("both groups stop");
    let payload = agrees(project.path(), TWO_STOPS);
    let branch = branch(&payload);
    let groups = |list: &str| -> Vec<String> {
        branch[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["group"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(groups("cohorts"), ["first", "second"]);
    assert_eq!(groups("stops"), ["first", "second"]);
}
