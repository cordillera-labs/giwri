//! `giwri graph <graph-instance>`: the runtime overlay of plan §7.4 over
//! real recorded runs (settled, exhausted, stopped, unfinished, held), each
//! read cold from the recorded history and held to `report`, `why
//! activation` and `graph <document>` as facts of record.

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::condition_tests::review;
use super::explain_tests::{
    DECISIONS, FAIL_FAST, QUORUM, RETRY, activations, graph_instance, records, reported, why,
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
pub(super) fn overlay(root: &Path) -> (Value, String) {
    let instance = graph_instance(root);
    let (code, bytes) = overlay_bytes(root, &instance);
    assert_eq!(
        code,
        ExitCode::SUCCESS,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(envelope["protocol_version"], 2);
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

/// What `graph <definition-text digest>` prints from the project's store:
/// its exit code, its `--json` bytes, and its text view.
fn definition_document(root: &Path, digest: &str) -> (ExitCode, Vec<u8>, Vec<u8>) {
    let run = |json: bool| {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut args = vec!["giwri"];
        if json {
            args.push("--json");
        }
        args.extend(["--project", root.to_str().unwrap(), "graph", digest]);
        let code = crate::execute(&args, &mut stdout, &mut stderr);
        if !json
            && stdout.starts_with(b"Project: ")
            && let Some(newline) = stdout.iter().position(|byte| *byte == b'\n')
        {
            stdout.drain(..=newline);
        }
        (code, stdout)
    };
    let ((code, json), (_, text)) = (run(true), run(false));
    (code, json, text)
}

/// The static document of the definition an overlay names, read from the
/// store by its digest alone.
fn named_document(root: &Path, payload: &Value) -> Value {
    let (code, bytes, _) = definition_document(root, payload["definition_text"].as_str().unwrap());
    assert_eq!(
        code,
        ExitCode::SUCCESS,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice::<Value>(&bytes).unwrap()["payload"].clone()
}

/// The project's one `GraphInstance` record.
fn instance(root: &Path) -> giwri_engine::GraphInstanceRecord {
    let [instance] = records(
        root,
        giwri_domain::RecordKind::GraphInstance,
        giwri_engine::GraphInstanceRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GraphInstance"));
    instance
}

fn set(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect()
}

/// The overlay names the definition and revision the instance recorded,
/// and the static document that definition's digest identifies; returns it.
fn agrees_on_definition(root: &Path, payload: &Value, text: &str) -> Value {
    let recorded = instance(root);
    assert_eq!(
        payload["definition_text"],
        recorded.definition_text().to_string()
    );
    assert_eq!(
        payload.get("ritual_revision").and_then(Value::as_str),
        recorded
            .ritual_revision()
            .map(|id| id.to_string())
            .as_deref(),
        "the overlay names exactly the revision the run recorded: {payload:#}"
    );
    assert!(
        payload.get("topology").is_none(),
        "the overlay names its definition"
    );
    let topology = named_document(root, payload);
    assert_eq!(
        topology,
        static_document(text),
        "the named definition is the one that ran"
    );
    assert_eq!(
        payload["normalized_definition"], topology["normalized_definition"],
        "the overlay names the digest that identifies its static document"
    );
    topology
}

/// Everything the overlay of a recorded run must agree with, whatever the
/// run: the instance's own definition text and revision association, the
/// static document `graph` derives from that digest alone (which is the
/// document of the Ritual that ran), `report`'s leaves and claimants for
/// each branch, `why activation`'s admission for each Activation, visit
/// statuses that are facts, a quiescence read off the same claimants,
/// byte-identical output across reads, every node id resolving in the
/// static document, and a text view that begins with the static one.
pub(super) fn agrees(root: &Path, text: &str) -> Value {
    let (payload, view) = overlay(root);
    assert_eq!(payload["overlay_schema"], 2);
    assert_eq!(payload["graph_instance"], graph_instance(root));
    let topology = agrees_on_definition(root, &payload, text);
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
        let outcome = &reported["outcome"];
        for list in ["leaves", "unclaimed", "claimants"] {
            assert_eq!(set(&branch[list]), set(&outcome[list]), "{list}");
        }
        for activation in branch["activations"].as_array().unwrap() {
            let id: giwri_domain::RecordId =
                activation["activation"].as_str().unwrap().parse().unwrap();
            assert_eq!(activation["admission"], why(root, id).0, "{activation:#}");
        }
        let working = branch["claimants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claimant| {
                ["active", "admissible", "waiting"].contains(&claimant["class"].as_str().unwrap())
            });
        let quiescent = [&branch["quiescent"], &outcome["quiescent"]];
        assert_eq!(quiescent, [&Value::Bool(!working); 2], "{branch:#}");
        facts_only(branch);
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
            ("unclaimed", "node"),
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
    let topology: giwri_protocol::StaticTopology = serde_json::from_value(topology).unwrap();
    let static_view = crate::graph_command::text_view(&topology);
    assert!(view.starts_with(&static_view), "{view}");
    let (_, _, named_view) =
        definition_document(root, payload["definition_text"].as_str().unwrap());
    assert_eq!(
        String::from_utf8(named_view).unwrap(),
        format!("{static_view}\n")
    );
    payload
}

/// A visit carries only what its facts establish, each of which stays true:
/// `continued` exactly when its loop's next visit in the same parent is
/// recorded, `exhausted` exactly when an `Exhaustion` names it, `exited`
/// exactly when something outside the loop was admitted on a fact inside
/// it. There is no `running` and no `ended`.
fn facts_only(branch: &Value) {
    let visits = branch["visits"].as_array().unwrap();
    let paths: BTreeSet<&str> = visits
        .iter()
        .map(|visit| visit["path"].as_str().unwrap())
        .collect();
    for visit in visits {
        assert!(visit.get("status").is_none(), "{visit:#}");
        let statuses: Vec<&str> = visit["statuses"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|status| status.as_str().unwrap())
            .collect();
        let path = visit["path"].as_str().unwrap();
        let (head, ordinal) = path.rsplit_once('#').unwrap();
        let next = format!("{head}#{}", ordinal.parse::<u32>().unwrap() + 1);
        let mut expected = Vec::new();
        if paths.contains(next.as_str()) {
            expected.push("continued");
        }
        if visit.get("exhaustion").is_some() {
            expected.push("exhausted");
        }
        if visit.get("exited_by").is_some() {
            expected.push("exited");
        }
        assert_eq!(statuses, expected, "{visit:#}");
    }
}

pub(super) fn branch(payload: &Value) -> &Value {
    let [branch] = payload["branches"].as_array().unwrap().as_slice() else {
        panic!("one branch: {payload:#}");
    };
    branch
}

/// (path, statuses, exited by, whether an exhaustion names it) per visit.
fn visits(branch: &Value) -> Vec<(String, Vec<String>, Vec<String>, bool)> {
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| item.as_str().unwrap().to_owned())
            .collect()
    };
    branch["visits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|visit| {
            (
                visit["path"].as_str().unwrap().to_owned(),
                strings(&visit["statuses"]),
                strings(&visit["exited_by"]),
                visit["exhaustion"].is_string(),
            )
        })
        .collect()
}

fn visit(
    path: &str,
    statuses: &[&str],
    exited_by: &[&str],
    exhausted: bool,
) -> (String, Vec<String>, Vec<String>, bool) {
    (
        path.to_owned(),
        statuses.iter().map(|status| (*status).to_owned()).collect(),
        exited_by.iter().map(|node| (*node).to_owned()).collect(),
        exhausted,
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
    assert_eq!(branch["quiescent"], true);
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

/// A loop is a tree of visits, each carrying what its facts establish: a
/// continued visit, the visit its gate let the exit consumer out of, and
/// an exhausted final visit that its exhaustion's claimant also exited.
#[test]
fn a_loop_overlays_its_visit_tree() {
    let done = project();
    let text = review("3", "1", "1", "done");
    awaken(done.path(), &text).expect("the loop runs");
    let payload = agrees(done.path(), &text);
    assert_eq!(
        visits(branch(&payload)),
        [
            visit("review#1", &["continued"], &[], false),
            visit("review#2", &["exited"], &["report"], false),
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
            visit("review#1", &["continued"], &[], false),
            visit("review#2", &["exhausted", "exited"], &["report"], true),
        ]
    );
}

/// An unhandled exhaustion is an exhausted leaf, and its visit is only
/// exhausted; a visit whose gate failed with nothing to claim it has no
/// status at all: the leaves say how the run ended, and the branch is
/// quiescent.
#[test]
fn an_unhandled_exhaustion_and_a_failed_gate_leave_their_visits_as_facts() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    let payload = agrees(project.path(), RETRY);
    let branch = branch(&payload);
    assert_eq!(
        visits(branch),
        [
            visit("attempt#1", &["continued"], &[], false),
            visit("attempt#2", &["exhausted"], &[], true),
        ]
    );
    let exhaustion = branch["visits"][1]["exhaustion"].clone();
    let leaf = &branch["leaves"][0];
    assert_eq!(
        (leaf["class"].as_str(), &leaf["fact"]),
        (Some("exhausted"), &exhaustion)
    );

    let failed = super::super::tests::project();
    let text = review("3", "*", "1", "done").replace(
        "> out/assessment.json\"]",
        "> out/assessment.json; exit 3\"]",
    );
    assert_ne!(text, review("3", "*", "1", "done"), "the gate now fails");
    awaken(failed.path(), &text).expect("the loop runs");
    let payload = agrees(failed.path(), &text);
    let branch = super::overlay_tests::branch(&payload);
    assert_eq!(visits(branch), [visit("review#1", &[], &[], false)]);
    assert!(branch["visits"][0].get("statuses").is_none());
    assert_eq!(branch["quiescent"], true);
    assert!(
        overlay(failed.path())
            .1
            .contains("\n  visit review#1 (budget 3)"),
        "a visit with no status is named alone"
    );
}

/// Nested visits name their parent visit, and the inner loop's visits are
/// sorted inside each outer one. Each inner loop's final visit is both
/// exhausted and exited, by `close`, which its exhaustion admits.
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
                visit["statuses"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|status| status.as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("+"),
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
                "exhausted+exited".to_owned()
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
                "exhausted+exited".to_owned()
            ),
        ]
    );
    // `close` exits each inner loop on its exhaustion.
    assert_eq!(
        branch["visits"][2]["exited_by"],
        serde_json::json!(["close"])
    );
    assert!(branch["visits"][2]["exhaustion"].is_string());
}

/// `report`'s text through the real command line, with `more` arguments.
pub(super) fn report_text(root: &Path, more: &[&str]) -> String {
    let instance = graph_instance(root);
    let mut args = vec!["giwri", "--project", root.to_str().unwrap(), "report"];
    args.push(&instance);
    args.extend(more);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&args, &mut stdout, &mut stderr);
    assert_eq!(
        code,
        ExitCode::SUCCESS,
        "{}",
        String::from_utf8_lossy(&stderr)
    );
    String::from_utf8(stdout).unwrap()
}

/// `report` draws a recorded nested run as a tree: the finished outer visit
/// folds to what its `again` admission recorded, and the latest one opens
/// its own inner loop. The run and project close it, and `--verbose` adds
/// the records.
#[test]
fn a_report_draws_nested_loops_as_a_tree() {
    let project = project();
    let text = NESTED.replace("__INNER__", "").replace("__CLOSE__", "");
    awaken(project.path(), &text).expect("the nested loops run");
    let instance = graph_instance(project.path());
    let report = report_text(project.path(), &[]);
    let expected = format!(
        "\
nested  x failed: 0 of 1 end succeeded; outer ran out of rounds (2 of 2); inner ran out of rounds (2 of 2)

outer  2 of 2
|- 1  <- close: again  (inner ran 2 times)
`- 2  exhausted
  |- + outer
  |- inner  2 of 2
  | |- 1  <- inner: retry
  | `- 2  exhausted
  |   `- + inner: retry
  `- + close: again

x exhausted: outer at outer#2

See what it produced with `giwri show {instance} outer#2`

{instance}
"
    );
    assert!(report.starts_with(&expected), "{report}");
    assert!(report.ends_with(" (explicit)\n"), "{report}");
    assert!(!report.contains("claimant"), "{report}");
    let verbose = report_text(project.path(), &["--verbose"]);
    assert!(verbose.starts_with(report.trim_end()), "{verbose}");
    assert!(
        verbose.contains("\n    exhausted leaf 'outer' at outer#2: exhaustion:"),
        "{verbose}"
    );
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

pub(super) const UNFINISHED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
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
"#
);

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
        let (code, shown, _) =
            super::verdict_tests::giwri(project.path(), &["show", "--latest", "first"]);
        assert_eq!(code, std::process::ExitCode::SUCCESS);
        let shown = String::from_utf8(shown).unwrap();
        assert!(
            shown.starts_with("first  running or interrupted: no result is recorded"),
            "{shown}"
        );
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

/// An unfinished visit has no status, since nothing about it is settled
/// yet, and its branch is not quiescent: work remains.
#[test]
fn an_unfinished_visit_has_no_status_and_its_branch_is_not_quiescent() {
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
        [visit("review#1", &[], &[], false)]
    );
    assert_eq!(branch(&payload)["quiescent"], false);
    let view = overlay(project.path()).1;
    assert!(view.contains(": not quiescent"), "{view}");
    // A pull-model branch has live claimants, not pending paths.
    let (_, report) = reported(project.path());
    assert!(report.contains(" live claimant(s)"), "{report}");
    assert!(!report.contains("pending path"), "{report}");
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

/// The overlay names the pinned definition, not the current file: after
/// the file is edited, the digest it names still renders the Ritual that
/// ran, from the store alone. A digest the store does not hold is refused,
/// and `--file` still reads a file named like one.
#[test]
fn the_overlay_names_the_pinned_definition() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    let before = overlay(project.path()).0;
    write_ritual(project.path(), &QUORUM.replace("quorum", "edited"));
    let (payload, _) = overlay(project.path());
    assert_eq!(payload["definition_text"], before["definition_text"]);
    assert_eq!(
        named_document(project.path(), &payload),
        static_document(RETRY)
    );

    let unknown = format!("definition-text:b3:{}", "0".repeat(64));
    let (code, bytes, _) = definition_document(project.path(), &unknown);
    assert_eq!(
        code,
        ExitCode::from(1),
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    let directory = tempfile::TempDir::new().unwrap();
    let named = directory.path().join(&unknown);
    std::fs::write(&named, RETRY).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &[
            "giwri",
            "--json",
            "graph",
            "--file",
            named.to_str().unwrap(),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(
        serde_json::from_slice::<Value>(&stdout).unwrap()["payload"],
        static_document(RETRY)
    );
}

/// A name that is not a recorded `GraphInstance` is refused as `report`
/// refuses it.
#[test]
fn the_overlay_refuses_what_is_not_a_recorded_instance() {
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
}

/// The overlay is computed under the text the run pinned, so a store that has
/// lost it is refused as `report` refuses it, never drawn without it.
#[test]
fn the_overlay_refuses_an_instance_whose_pinned_text_is_gone() {
    fn remove_holding(directory: &Path, text: &[u8]) -> usize {
        std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                if path.is_dir() {
                    return remove_holding(&path, text);
                }
                let holds = std::fs::read(&path).unwrap() == text;
                if holds {
                    std::fs::remove_file(&path).unwrap();
                }
                usize::from(holds)
            })
            .sum()
    }
    let project = project();
    let root = project.path();
    awaken(root, RETRY).expect("the loop exhausts");
    let instance = graph_instance(root);
    // Every identity the text is stored under goes.
    assert_ne!(
        remove_holding(&root.join(".giwri/store/objects"), RETRY.as_bytes()),
        0
    );
    let (code, bytes) = overlay_bytes(root, &instance);
    assert_eq!(code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    let report = crate::why_execution_command::run_report_anchored(true, &held(root), &instance)
        .expect_err("report refuses it too");
    assert_eq!(envelope["error"]["code"], crate::error_code::code(&report));
}

const TWO_STOPS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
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
"#
);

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

/// Before quiescence the overlay lists a settled fact a waiting claimant
/// may still claim as unclaimed, beside the leaves already final; after
/// the resume it is classified.
#[test]
fn an_unquiescent_branch_overlays_its_unclaimed_facts() {
    let project = project();
    let marker = project.path().join("second-ran");
    let text =
        super::explain_tests::QUIESCENCE.replace("__MARKER__", &marker.display().to_string());
    interrupted(
        project.path(),
        &text,
        &marker,
        &super::explain_tests::QUIESCENCE_ENTRIES.map(str::to_owned),
    );
    let payload = agrees(project.path(), &text);
    let branch = branch(&payload);
    assert_eq!(branch["quiescent"], false);
    let first = activations(project.path(), "first")[0].to_string();
    let other = activations(project.path(), "other")[0].to_string();
    // Sorted by visit path and node, like the leaves.
    assert_eq!(
        branch["unclaimed"],
        serde_json::json!([
            { "fact": first, "node": "first", "scope": "" },
            { "fact": other, "node": "other", "scope": "" },
        ])
    );
    assert_eq!(branch["leaves"].as_array().unwrap().len(), 1);
    assert_eq!(branch["leaves"][0]["node"], "note");
    let view = overlay(project.path()).1;
    assert!(
        view.contains(&format!("\n  unclaimed first at root: {first}")),
        "{view}"
    );
    resume(project.path()).expect("the branch resumes");
    let payload = agrees(project.path(), &text);
    let branch = super::overlay_tests::branch(&payload);
    assert_eq!(branch["quiescent"], true);
    assert_eq!(branch["unclaimed"], serde_json::json!([]));
    assert_eq!(branch["leaves"].as_array().unwrap().len(), 2);
}

/// Two child continuations of one interrupted frontier, as two concurrent
/// resumes of it make them (a resume of a non-leaf is refused, so the
/// siblings are admitted directly, exactly as `resume` admits its child).
fn siblings(root: &Path) -> [giwri_domain::ExecutionContinuationId; 2] {
    let parent = super::tests::root_continuation(root);
    let objects = giwri_store::LocalObjectStore::open_existing(root)
        .unwrap()
        .unwrap();
    let content = std::sync::Arc::new(giwri_store::ContentStore::new(objects));
    let registry = giwri_store::DurableRecordRegistry::create(root, content.clone()).unwrap();
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        parent,
        &giwri_store::Promised::nothing(),
    )
    .unwrap();
    let parent = giwri_domain::RecordId::new(
        giwri_domain::RecordKind::ExecutionContinuation,
        parent.as_uuid(),
    )
    .unwrap();
    [(), ()].map(|()| {
        super::super::resume::admit_child_continuation(
            content.as_ref(),
            &registry,
            &branch,
            parent,
            1,
            root,
        )
        .unwrap()
        .1
    })
}

/// Sibling lineages through the command line (plan §5.5 Y1, item 7.1): each
/// sibling runs the rest of the frontier itself, under keys that name the
/// same root, so `report`, the overlay and `why graph-instance` show two
/// branches, each with its own `join` and none of the other's.
#[test]
fn sibling_resumes_are_two_branches_that_share_only_their_ancestry() {
    use super::resume_tests::{child_of, frontier, resume_at};
    let project = project();
    let marker = project.path().join("first-ran");
    let text = frontier(&marker, "");
    interrupted(project.path(), &text, &marker, &[]);
    let [left, right] = siblings(project.path());
    let (left_run, left_sound) = resume_at(project.path(), left).unwrap();
    let (right_run, right_sound) = resume_at(project.path(), right).unwrap();
    assert!(left_sound && right_sound, "{left_run:?} {right_run:?}");
    for run in [&left_run, &right_run] {
        assert_eq!(super::tests::attempted(run, "join"), ["resolved"]);
        assert_eq!(super::tests::attempted(run, "seed").len(), 0);
    }
    let joins = activations(project.path(), "join");
    assert_eq!(joins.len(), 2, "one join per sibling lineage");

    let payload = agrees(project.path(), &text);
    let branches = payload["branches"].as_array().unwrap();
    let leaf_ids: BTreeSet<String> = [child_of(&left_run), child_of(&right_run)]
        .iter()
        .map(|leaf| {
            giwri_domain::RecordId::new(
                giwri_domain::RecordKind::ExecutionContinuation,
                leaf.as_uuid(),
            )
            .unwrap()
            .to_string()
        })
        .collect();
    let overlaid: BTreeSet<String> = branches
        .iter()
        .map(|branch| branch["leaf_continuation"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(overlaid, leaf_ids);
    let mut seen = BTreeSet::new();
    for branch in branches {
        let joins: Vec<&str> = branch["activations"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|activation| activation["node"] == "join")
            .map(|activation| activation["activation"].as_str().unwrap())
            .collect();
        let [join] = joins.as_slice() else {
            panic!("one join in each branch: {branch:#}");
        };
        assert!(seen.insert((*join).to_owned()), "the branches share a join");
        assert_eq!(branch["quiescent"], true);
    }
    let (report, report_text) = reported(project.path());
    assert_eq!(report["branches"].as_array().unwrap().len(), 2);
    for leaf in &leaf_ids {
        assert!(report_text.contains(leaf.as_str()), "{report_text}");
    }

    let instance = graph_instance(project.path());
    let why_text = crate::why_execution_command::run_anchored(
        false,
        &held(project.path()),
        crate::why_execution_command::RecordedQuestion::GraphInstance,
        &instance,
    )
    .unwrap();
    for leaf in &leaf_ids {
        assert!(
            why_text.contains(&format!("branch leaf {leaf}")),
            "{why_text}"
        );
    }
}

/// A retry loop whose every attempt asks for another, so it exhausts.
const EXHAUSTING: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "exhausting"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.attempt]
command = ["sh", "-c", ": > '__MARKER__'; exit 75"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
outcomes.retry = { exit = 75 }
"#
);

/// Y1 for the loop families: two sibling resumes of a loop interrupted in
/// its first visit each mint their own visit 2 and record their own
/// `Exhaustion`, under keys naming the same root, and each branch holds
/// only its own.
#[test]
fn sibling_resumes_mint_their_own_visits_and_exhaustions() {
    use super::resume_tests::resume_at;
    let project = project();
    let marker = project.path().join("attempted");
    let text = EXHAUSTING.replace("__MARKER__", &marker.display().to_string());
    interrupted(project.path(), &text, &marker, &[]);
    for sibling in siblings(project.path()) {
        resume_at(project.path(), sibling).unwrap();
    }
    let exhaustions = records(
        project.path(),
        giwri_domain::RecordKind::Exhaustion,
        giwri_engine::ExhaustionRecord::decode,
    );
    assert_eq!(exhaustions.len(), 2, "one exhaustion per sibling lineage");
    let payload = agrees(project.path(), &text);
    let branches = payload["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 2);
    let mut seen = BTreeSet::new();
    for branch in branches {
        let [leaf] = branch["leaves"].as_array().unwrap().as_slice() else {
            panic!("one leaf per branch: {branch:#}");
        };
        assert_eq!(leaf["class"], "exhausted");
        assert_eq!(leaf["scope"], "attempt#2");
        assert!(seen.insert(leaf["fact"].as_str().unwrap().to_owned()));
        let visits: Vec<&str> = branch["visits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|visit| visit["visit"].as_str().unwrap())
            .collect();
        assert_eq!(visits.len(), 2, "{branch:#}");
        assert!(seen.insert(visits[1].to_owned()), "visit 2 is its own");
    }
}
