//! `report`, `why activation` and `resume` over recorded 0.6 runs (plan
//! item 7.1): every admitted Summon is explained by its recorded decision
//! and pins, every potential claimant not admitted by the scheduler's own
//! first miss, and every leaf by §6's classification — each through a real
//! `invoke` run, then read cold from the recorded history.

use super::super::test_support::held;
use super::super::tests::project;
use super::condition_tests::review;
use super::resume_tests::{child_of, interrupted, resume_at};
use super::tests::{awaken, awaken_in_flight, awaken_with, leaves, root_continuation};
use crate::history_association::AssociationRequest;
use crate::why_execution_command::RecordedQuestion;
use giwri_domain::{RecordId, RecordKind};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

pub(super) fn records<T>(
    root: &Path,
    kind: RecordKind,
    decode: fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(kind))
        .unwrap()
        .iter()
        .map(|entry| decode(&content.load(&entry.digest()).unwrap()).unwrap())
        .collect()
}

pub(super) fn graph_instance(root: &Path) -> String {
    let [instance] = records(
        root,
        RecordKind::GraphInstance,
        giwri_engine::GraphInstanceRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GraphInstance"));
    instance.id().to_string()
}

/// `report --json`'s payload and its text.
pub(super) fn reported(root: &Path) -> (Value, String) {
    let instance = graph_instance(root);
    let json = crate::why_execution_command::run_report_anchored(true, &held(root), &instance)
        .expect("the instance reports");
    let text =
        crate::why_execution_command::run_report_anchored(false, &held(root), &instance).unwrap();
    let value: Value = serde_json::from_str(&json).unwrap();
    (value["payload"].clone(), text)
}

fn report_text_again(root: &Path) -> String {
    crate::why_execution_command::run_report_anchored(false, &held(root), &graph_instance(root))
        .unwrap()
}

/// Every Activation of one Summon, in identity (creation) order.
pub(super) fn activations(root: &Path, summon: &str) -> Vec<RecordId> {
    let mut found: Vec<RecordId> = records(
        root,
        RecordKind::Activation,
        giwri_engine::ActivationRecord::decode,
    )
    .iter()
    .filter(|record| record.summon().as_str() == summon)
    .map(giwri_engine::ActivationRecord::id)
    .collect();
    found.sort_by_key(ToString::to_string);
    found
}

/// `why activation`'s JSON payload and text for one Activation.
pub(super) fn why(root: &Path, activation: RecordId) -> (Value, String) {
    let id = activation.as_uuid().to_string();
    let ask = |json| {
        crate::why_execution_command::run_anchored(
            json,
            &held(root),
            RecordedQuestion::Activation,
            &id,
        )
        .unwrap()
    };
    let value: Value = serde_json::from_str(&ask(true)).unwrap();
    let answer: crate::why_execution_command::WhyActivation =
        serde_json::from_value(value["payload"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(&answer).unwrap(),
        value["payload"],
        "the answer round-trips"
    );
    (
        value["payload"]["provenance"]["admission"].clone(),
        ask(false),
    )
}

pub(super) fn find<'v>(list: &'v Value, field: &str, name: &str, scope: &str) -> &'v Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|item| item[field] == name && item["scope"] == scope)
        .unwrap_or_else(|| panic!("no {name} at '{scope}' in {list:#}"))
}

/// The miss kinds of one claimant, in alternative order.
fn misses(claimant: &Value) -> Vec<&str> {
    claimant["misses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|miss| miss["kind"].as_str().unwrap())
        .collect()
}

pub(super) const DECISIONS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "decisions"
entries = ["seed", "spare"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.label]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 2
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.spare]
command = ["true"]
[ritual.summon.gate]
command = ["sh", "-c", "exit 1"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.go = { exit = 0 }
outcomes.stop = { exit = 1 }
[ritual.summon.on_go]
command = ["true"]
when = { producer = "gate", outcome = "go" }
[ritual.summon.on_stop]
command = ["sh", "-c", "test \"$(cat in/value)\" = seed"]
when = { producer = "gate", outcome = "stop" }
input = [
  { from = "seed.value", target = "/in/value", access = "read" },
  { from = "invocation.label", env = "LABEL" },
]
[ritual.summon.broken]
command = ["false"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.out = { path = "/out/out", kind = "file" }
[ritual.summon.after_broken]
command = ["true"]
when = { producer = "broken", disposition = "resolved" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "seed.value", target = "/in/a", access = "read" },
  { from = "broken.out", target = "/in/b", access = "read" },
]
[ritual.summon.lonely]
command = ["sh", "-c", "printf l > out/x"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.x = { path = "/out/x", kind = "file" }
[ritual.summon.pair]
command = ["true"]
input = [
  { from = "lonely.x", target = "/in/a", access = "read" },
  { from = "broken.out", target = "/in/b", access = "read" },
]
"#
);

/// Every claimant not admitted says why, with the scheduler's first miss:
/// a gate's answer, a failed producer's disposition, an unpinnable input,
/// an unselected entry. The failed producer nothing handles is a failure
/// leaf naming the input it left unsatisfied; the handled gate is no leaf.
#[test]
fn report_explains_every_leaf_and_every_claimant_not_admitted() {
    let project = project();
    let (payload, sound) = awaken_with(
        project.path(),
        DECISIONS,
        &["seed".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the run executes");
    assert!(!sound, "an unhandled failure is a failure leaf");
    let (report, text) = reported(project.path());
    let outcome = &report["outcome"];
    assert_eq!(outcome["frontier"], "closed");
    assert_eq!(outcome["success_fraction"], "1/3");
    assert_eq!(
        (
            &outcome["successes"],
            &outcome["failures"],
            &outcome["pending"]
        ),
        (&Value::from(1), &Value::from(2), &Value::from(0))
    );
    assert_eq!(outcome["blocked"], 1);
    // The run reports what `report` derives from the same facts.
    assert_eq!(
        serde_json::to_value(payload.outcome).unwrap(),
        report["branches"][0]["outcome"]
    );
    assert_eq!(report["branches"][0]["outcome"], *outcome);

    let leaves = &outcome["leaves"];
    assert_eq!(leaves.as_array().unwrap().len(), 3, "{leaves:#}");
    assert_eq!(find(leaves, "node", "on_stop", "")["class"], "success");
    let broken = find(leaves, "node", "broken", "");
    assert_eq!(broken["class"], "failure");
    assert_eq!(
        broken["unsatisfied"],
        serde_json::json!(["join:broken.out", "pair:broken.out"])
    );
    // `lonely` resolved, but the one claimant that required it is
    // impossible only because `broken.out` never will be: stranded.
    let lonely = find(leaves, "node", "lonely", "");
    assert_eq!(lonely["class"], "blocked");
    assert_eq!(lonely["stranded_by"], "pair");
    assert_eq!(
        broken["fact"],
        activations(project.path(), "broken")[0].to_string()
    );

    let claimants = &outcome["claimants"];
    let gate = activations(project.path(), "gate")[0].to_string();
    let on_go = find(claimants, "summon", "on_go", "");
    assert_eq!(
        (&on_go["class"], &on_go["kind"]),
        (&Value::from("closed"), &Value::from("when"))
    );
    assert_eq!(misses(on_go), ["condition_false"]);
    assert_eq!(on_go["misses"][0]["fact"], gate);
    assert_eq!(
        on_go["misses"][0]["statement"],
        "the condition on 'gate' is false: it settled 'resolved' with outcomes [stop]"
    );
    let after = find(claimants, "summon", "after_broken", "");
    assert_eq!(
        after["misses"][0]["statement"],
        "the condition on 'broken' is false: it settled 'execution_failed' with outcomes []"
    );
    let join = find(claimants, "summon", "join", "");
    assert_eq!(misses(join), ["input_unavailable"]);
    assert_eq!(
        join["misses"][0]["statement"],
        "required input 1 from 'broken' cannot be pinned"
    );
    let spare = find(claimants, "summon", "spare", "");
    assert_eq!(misses(spare), ["unselected"]);
    assert_eq!(
        (spare["class"].as_str(), spare["kind"].as_str()),
        (Some("closed"), Some("when"))
    );
    assert_eq!(
        misses(find(claimants, "summon", "pair", "")),
        ["input_unavailable"]
    );
    assert_eq!(claimants.as_array().unwrap().len(), 5, "{claimants:#}");

    assert!(text.contains("success leaf 'on_stop' at root"), "{text}");
    assert!(
        text.contains("(unsatisfied join:broken.out) (unsatisfied pair:broken.out)"),
        "{text}"
    );
    assert!(text.contains("blocked leaf 'lonely' at root"), "{text}");
    assert!(
        text.contains("(stranded: 'pair' became impossible)"),
        "{text}"
    );
    assert!(
        text.contains("closed claimant 'spare' (when) at root"),
        "{text}"
    );
    assert!(
        text.contains("alternative 0: entry 'spare' was not selected for this invocation"),
        "{text}"
    );
    // Reported twice from the same facts, byte for byte.
    assert_eq!(report_text_again(project.path()), text);
}

/// Each admitted Summon is explained by its recorded decision: the kind,
/// the alternative that held, its anchors and the fact each condition read,
/// and every input position as admission pinned it.
#[test]
fn why_activation_renders_the_recorded_admission_and_its_pins() {
    let project = project();
    awaken_with(
        project.path(),
        DECISIONS,
        &["seed".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the run executes");
    let gate = activations(project.path(), "gate")[0];
    let seed = activations(project.path(), "seed")[0];
    let (admission, text) = why(project.path(), activations(project.path(), "on_stop")[0]);
    assert_eq!(admission["kind"], "when");
    assert_eq!(admission["scope"], "");
    assert_eq!(
        admission["alternative"],
        serde_json::json!(["'gate' outcome in [stop]"])
    );
    assert_eq!(
        admission["anchors"],
        serde_json::json!([{ "fact": gate.to_string(), "of": "gate" }])
    );
    assert_eq!(admission["evidence"][0]["fact"]["fact"], gate.to_string());
    assert!(
        admission["evidence"][0]["fate"]
            .as_str()
            .unwrap()
            .starts_with("activation_resolution:")
    );
    assert_eq!(admission["inputs"][0]["kind"], "value");
    assert_eq!(admission["inputs"][0]["fact"]["fact"], seed.to_string());
    assert_eq!(admission["inputs"][0]["resolution"], "same_visit");
    assert_eq!(admission["inputs"][1]["kind"], "given");
    assert!(admission["group"].is_null());
    assert!(
        text.contains("admitted (when) in the root scope by AdmissionDecision"),
        "{text}"
    );
    assert!(
        text.contains("alternative: 'gate' outcome in [stop]"),
        "{text}"
    );
    assert!(
        text.contains(&format!("anchored on {gate} (gate)")),
        "{text}"
    );
    assert!(
        text.contains(&format!("input 0: value {seed} (seed), same_visit")),
        "{text}"
    );
    assert!(text.contains("input 1: given"), "{text}");
    assert!(!text.contains("AND-join"), "{text}");

    let (entry, text) = why(project.path(), seed);
    assert_eq!(
        entry["alternative"],
        Value::Null,
        "an entry has no condition"
    );
    assert_eq!(entry["anchors"], serde_json::json!([]));
    assert!(
        text.contains("alternative: no condition beyond its inputs"),
        "{text}"
    );
}

/// A loop's visits, its exhaustion and its continuation-only member: the
/// exhausted visit's `fold` is closed as not continuing, the visit past the
/// budget closed by the budget, and `report` admitted on the exhaustion.
#[test]
fn a_loop_is_explained_by_visit_path_exhaustion_and_budget() {
    let project = project();
    let (payload, _) =
        awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let (report, text) = reported(project.path());
    let outcome = &report["outcome"];
    assert_eq!(outcome["cycles"][0]["entry"], "review");
    assert_eq!(outcome["cycles"][0]["current_visit"], 2);
    assert_eq!(outcome["cycles"][0]["budget"], 2);
    let claimants = &outcome["claimants"];
    assert_eq!(
        misses(find(claimants, "summon", "fold", "review#2")),
        ["not_continuing"]
    );
    let next = find(claimants, "summon", "review", "review#3");
    assert_eq!(next["kind"], "again");
    assert_eq!(misses(next), ["visit_budget"]);
    assert_eq!(
        next["misses"][0]["statement"],
        "the next visit would pass the loop's budget of 2"
    );
    assert!(
        text.contains("closed claimant 'fold' (when) at review#2"),
        "{text}"
    );
    assert_eq!(leaves(&payload), (1, 0, 0));

    let (second, text) = why(project.path(), activations(project.path(), "review")[1]);
    assert_eq!(second["kind"], "again");
    assert_eq!(second["scope"], "review#2");
    assert_eq!(second["visits"].as_array().unwrap().len(), 1);
    assert_eq!(
        second["alternative"],
        serde_json::json!(["'decide' outcome in [revise]"])
    );
    let state = &second["inputs"][2];
    assert_eq!(state["fact"]["of"], "fold");
    assert_eq!(state["resolution"], "previous_visit");
    assert_eq!(second["inputs"][1]["kind"], "visit_number");
    assert_eq!(second["inputs"][1]["number"], 2);
    assert!(text.contains("admitted (again) in review#2"), "{text}");
    assert!(text.contains("input 1: visit_number 2"), "{text}");

    let (exit, _) = why(project.path(), activations(project.path(), "report")[0]);
    assert_eq!(
        exit["alternative"],
        serde_json::json!(["'review' exhausted"])
    );
    assert_eq!(exit["anchors"][0]["of"], "exhausted review");
    assert_eq!(exit["inputs"][0]["resolution"], "exited_loop");

    // A fold that leaves no plan closes the next visit on its state.
    let missing = super::super::tests::project();
    let text =
        review("3", "1", "1", "done").replace("mkdir -p out/plan && printf '", "true || printf '");
    awaken(missing.path(), &text).expect("the loop runs");
    let (report, _) = reported(missing.path());
    let next = find(
        &report["outcome"]["claimants"],
        "summon",
        "review",
        "review#2",
    );
    assert_eq!(misses(next), ["state_unavailable"]);
    assert_eq!(
        next["misses"][0]["statement"],
        "state 'plan' has no resolved selected source"
    );
}

/// Observed conditions are rendered as recorded, and a detail or attempt
/// test names the `WakingResult` it read.
#[test]
fn observed_conditions_name_what_they_read() {
    let project = project();
    let text = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "observed"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["sh", "-c", "printf '{\"ok\":true}' > out/v.json"]
binding = [{ kind = "create", path = "/out/" }]
slots.v = { path = "/out/v.json", kind = "json", shape = { type = "object", fields = { ok = { type = "boolean" } } } }
[ritual.summon.yes]
command = ["true"]
when = { value = "a.v.ok", eq = true }
[ritual.summon.g]
command = ["sh", "-c", "exit 2"]
after = ["a"]
[ritual.summon.two]
command = ["true"]
when = { producer = "g", disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } }
[ritual.summon.three]
command = ["true"]
when = { producer = "g", disposition = "execution_failed" }
"#
    );
    awaken(project.path(), text).expect("the run executes");
    let (yes, _) = why(project.path(), activations(project.path(), "yes")[0]);
    assert!(
        yes["alternative"][0]
            .as_str()
            .unwrap()
            .starts_with("observed {"),
        "{yes:#}"
    );
    assert!(yes["evidence"][0]["waking_result"].is_null());
    let (two, text) = why(project.path(), activations(project.path(), "two")[0]);
    assert!(
        two["evidence"][0]["waking_result"]
            .as_str()
            .unwrap()
            .starts_with("waking_result:"),
        "{two:#}"
    );
    assert!(text.contains("evaluated on"), "{text}");
    let (three, _) = why(project.path(), activations(project.path(), "three")[0]);
    assert_eq!(
        three["alternative"],
        serde_json::json!(["'g' disposition execution_failed"])
    );
}

pub(super) const QUORUM: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "quorum"
entries = ["one", "two"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.one]
command = ["true"]
outcomes.approve = { exit = 0 }
[ritual.summon.two]
command = ["true"]
outcomes.approve = { exit = 0 }
[ritual.group.reviewers]
members = ["one", "two"]
outcomes.approve = { at-least = 2, of = "approve" }
"#
);

/// A member of a group with no fail-fast stop has no claims: only its
/// occurrence's result names it, and the unclaimed result is the leaf.
#[test]
fn a_counted_group_member_names_its_result_and_no_claim() {
    let project = project();
    awaken_with(
        project.path(),
        QUORUM,
        &["one".to_owned(), "two".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the group settles");
    let (one, text) = why(project.path(), activations(project.path(), "one")[0]);
    assert_eq!(one["group"]["outcomes"], serde_json::json!(["approve"]));
    assert!(one["group"]["claims"].is_null());
    assert!(!text.contains("claims:"), "{text}");
    let (report, _) = reported(project.path());
    let leaf = &report["outcome"]["leaves"][0];
    assert_eq!(
        (leaf["node"].as_str(), leaf["class"].as_str()),
        (Some("reviewers"), Some("success"))
    );
    assert!(leaf["fact"].as_str().unwrap().starts_with("group_result:"));
}

pub(super) const RETRY: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "retry"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 2
[ritual.summon.attempt]
command = ["sh", "-c", "test \"$LIMIT\" = 2 && exit 75"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
input = [{ from = "attempt.iteration.max_visits", env = "LIMIT" }]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
"#
);

/// An unhandled exhaustion is an `exhausted` leaf, counted within failure;
/// each visit names its kind, and a visit budget read is pinned as such.
#[test]
fn an_unhandled_exhaustion_is_an_exhausted_leaf() {
    let project = project();
    let (payload, sound) = awaken(project.path(), RETRY).expect("the loop exhausts");
    assert!(!sound);
    assert_eq!(leaves(&payload), (0, 1, 0));
    let outcome = payload.outcome;
    assert_eq!((outcome.exhausted, outcome.blocked), (1, 0));
    assert_eq!(outcome.leaves[0].class, "exhausted");
    assert_eq!(outcome.leaves[0].node, "attempt");
    assert_eq!(outcome.leaves[0].scope, "attempt#2");
    assert!(outcome.leaves[0].fact.starts_with("exhaustion:"));
    let (_, text) = reported(project.path());
    assert!(
        text.contains("exhausted leaf 'attempt' at attempt#2: exhaustion:"),
        "{text}"
    );
    let visits = activations(project.path(), "attempt");
    let (first, text) = why(project.path(), visits[0]);
    assert_eq!(first["kind"], "first_visit");
    assert_eq!(first["scope"], "attempt#1");
    assert_eq!(first["inputs"][0]["kind"], "visit_limit");
    assert_eq!(first["inputs"][0]["number"], 2);
    assert!(text.contains("input 0: visit_limit 2"), "{text}");
    assert_eq!(why(project.path(), visits[1]).0["kind"], "again");
}

/// `why graph-instance` names each Activation's visit path (plan item 7.1),
/// the same path its recorded admission states, and none for a root one.
#[test]
fn why_graph_instance_names_each_activations_visit_path() {
    let project = project();
    awaken(project.path(), RETRY).expect("the loop exhausts");
    let instance = graph_instance(project.path());
    let ask = |json| {
        crate::why_execution_command::run_anchored(
            json,
            &held(project.path()),
            RecordedQuestion::GraphInstance,
            &instance,
        )
        .unwrap()
    };
    let text = ask(false);
    let visits = activations(project.path(), "attempt");
    for (activation, path) in visits.iter().zip(["attempt#1", "attempt#2"]) {
        // The Activation is named as the existing view names it: bare.
        let line = format!("{} 'attempt' at {path} is ", activation.as_uuid());
        assert!(text.contains(&line), "{line}\n{text}");
        assert_eq!(why(project.path(), *activation).0["scope"], path);
    }
    // The JSON form already carries the path, in each recorded admission.
    let payload: Value = serde_json::from_str(&ask(true)).unwrap();
    let paths: Vec<&str> = payload["payload"]["activations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|activation| {
            activation["provenance"]["admission"]["scope"]
                .as_str()
                .unwrap()
        })
        .collect();
    assert_eq!(paths.len(), 2);
    assert!(paths.contains(&"attempt#1") && paths.contains(&"attempt#2"));

    let root_only = super::super::tests::project();
    awaken_with(
        root_only.path(),
        DECISIONS,
        &["seed".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the decisions run");
    let instance = graph_instance(root_only.path());
    let text = crate::why_execution_command::run_anchored(
        false,
        &held(root_only.path()),
        RecordedQuestion::GraphInstance,
        &instance,
    )
    .unwrap();
    assert!(
        !text.contains("' at "),
        "a root Activation has no path: {text}"
    );
}

const GUARDED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "guarded"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.classify]
command = ["sh", "-c", "exit __EXIT__"]
outcomes.pick = { exit = 0 }
outcomes.elsewhere = { exit = 1 }
[ritual.summon.selected]
command = ["sh", "-c", "printf r > out/report"]
when = { producer = "classify", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "selected.report", target = "/in/report", access = "read", when = { producer = "classify", outcome = "pick" } },
]
"#
);

/// A guarded position names its classifier proof, selected or not.
#[test]
fn a_guarded_input_is_explained_by_its_proof() {
    for (exit, kind, selected) in [("0", "value", "selected"), ("1", "absent", "not selected")] {
        let project = project();
        awaken(project.path(), &GUARDED.replace("__EXIT__", exit)).expect("the run executes");
        let classify = activations(project.path(), "classify")[0];
        let (join, text) = why(project.path(), activations(project.path(), "join")[0]);
        let input = &join["inputs"][0];
        assert_eq!(input["kind"], kind);
        assert_eq!(input["guard"]["classifier"], classify.to_string());
        assert_eq!(input["guard"]["label"], "pick");
        assert_eq!(input["guard"]["selected"], exit == "0");
        assert!(
            text.contains(&format!("guarded by {classify} 'pick' {selected}")),
            "{text}"
        );
    }
}

pub(super) const FAIL_FAST: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "fail-fast"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.a]
command = ["sh", "-c", "__CUT__ exit 1"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.suites]
members = ["a", "b"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.report]
command = ["true"]
when = { producer = "suites", outcome = "stopped" }
[ritual.summon.ship]
command = ["true"]
when = { producer = "suites", outcome = "ok" }
"#
);

/// A stopped group: each member names its occurrence's result, stop and
/// its own claims; a cancelled member is never a leaf; the consumer of the
/// stopped result is admitted on the `GroupResult` and its sibling closed
/// on it.
#[test]
fn a_stopped_group_is_explained_by_its_result_stop_and_claims() {
    let project = project();
    let (payload, _) = awaken_in_flight(
        project.path(),
        &FAIL_FAST.replace("__CUT__", ""),
        &[],
        &[],
        AssociationRequest::Unlinked,
        1,
    )
    .expect("the stopped group settles");
    let (b, text) = why(project.path(), activations(project.path(), "b")[0]);
    let group = &b["group"];
    assert_eq!(group["group"], "suites");
    assert_eq!(group["outcomes"], serde_json::json!(["stopped"]));
    assert!(group["stop"].as_str().unwrap().starts_with("group_stop:"));
    assert_eq!(group["claims"], serde_json::json!(["cancel"]));
    assert!(text.contains("member of group 'suites'"), "{text}");
    assert!(text.contains("stopped by GroupStop"), "{text}");
    assert!(text.contains("claims: cancel"), "{text}");
    let (a, _) = why(project.path(), activations(project.path(), "a")[0]);
    assert_eq!(
        a["group"]["claims"],
        serde_json::json!(["launch", "settlement"])
    );

    let (consumer, _) = why(project.path(), activations(project.path(), "report")[0]);
    assert_eq!(consumer["anchors"][0]["of"], "suites");
    assert_eq!(
        consumer["alternative"],
        serde_json::json!(["'suites' outcome in [stopped]"])
    );
    let (report, _) = reported(project.path());
    let outcome = &report["outcome"];
    assert_eq!(
        outcome["leaves"].as_array().unwrap().len(),
        1,
        "{outcome:#}"
    );
    assert_eq!(outcome["leaves"][0]["node"], "report");
    let ship = find(&outcome["claimants"], "summon", "ship", "");
    assert_eq!(misses(ship), ["condition_false"]);
    assert_eq!(
        ship["misses"][0]["statement"],
        "the condition on 'suites' is false: it settled 'resolved' with outcomes [stopped]"
    );
    assert_eq!(leaves(&payload), (1, 0, 0));

    // Cut while `a` runs: its launch claim is recorded, its group has no
    // result yet, and `report` shows the run open.
    let cut = super::super::tests::project();
    let marker = cut.path().join("a-ran");
    interrupted(
        cut.path(),
        &FAIL_FAST.replace("__CUT__", &format!(": > '{}';", marker.display())),
        &marker,
        &[],
    );
    let (a, text) = why(cut.path(), activations(cut.path(), "a")[0]);
    assert_eq!(a["group"]["group"], "suites");
    assert!(a["group"]["result"].is_null());
    assert_eq!(a["group"]["claims"], serde_json::json!(["launch"]));
    assert!(!text.contains("GroupResult"), "{text}");
}

/// An interrupted run is open: what was admitted and not settled is active,
/// what depends on it waits, and nothing is a leaf yet; held by an `unsafe`
/// ambiguity it is held; and after a resume the same report closes.
#[test]
fn an_interrupted_run_reports_active_waiting_and_held_claimants() {
    let frontier = concat!(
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
[ritual.summon.second]
command = ["sh", "-c", "printf two > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.join]
command = ["true"]
input = [
  { from = "first.value", target = "/in/one", access = "read" },
  { from = "second.value", target = "/in/two", access = "read" },
]
"#
    );
    for (policy, held) in [("", "active"), ("ambiguous_retry = \"unsafe\"", "held")] {
        let project = project();
        let marker = project.path().join("first-ran");
        let text = frontier
            .replace("__MARKER__", &marker.display().to_string())
            .replace("__POLICY__", policy);
        interrupted(project.path(), &text, &marker, &[]);
        let (report, text) = reported(project.path());
        let outcome = &report["outcome"];
        assert_eq!(outcome["frontier"], "open", "{outcome:#}");
        assert!(outcome["leaves"].is_null(), "{outcome:#}");
        let claimants = &outcome["claimants"];
        let first = find(claimants, "summon", "first", "");
        assert_eq!(first["class"], held);
        assert_eq!(
            first["activation"],
            activations(project.path(), "first")[0].to_string()
        );
        assert_eq!(find(claimants, "summon", "second", "")["class"], "active");
        let join = find(claimants, "summon", "join", "");
        assert_eq!(join["class"], "waiting");
        assert_eq!(misses(join), ["no_occurrence"]);
        assert_eq!(
            join["misses"][0]["statement"],
            "no settled 'first' this claimant can anchor on or reach"
        );
        assert_eq!(outcome["pending"], 3);
        assert_eq!(outcome["ambiguous"], u64::from(held == "held"));
        assert!(
            text.contains(&format!(
                "{held} claimant 'first' (when) at root: activation:"
            )),
            "{text}"
        );
        assert!(text.contains("waiting claimant 'join'"), "{text}");
    }

    // Resumed, the same report closes, and the resumed child is settled.
    let project = project();
    let marker = project.path().join("first-ran");
    interrupted(
        project.path(),
        &frontier
            .replace("__MARKER__", &marker.display().to_string())
            .replace("__POLICY__", ""),
        &marker,
        &[],
    );
    let root = root_continuation(project.path());
    let (resumed, _) = resume_at(project.path(), root).expect("the frontier resumes");
    let (again, _) = resume_at(project.path(), child_of(&resumed)).expect("the child is settled");
    assert_eq!(leaves(&again), (1, 0, 0));
    assert_eq!(
        again.outcome, resumed.outcome,
        "resume and its no-work resume agree"
    );
    let (report, _) = reported(project.path());
    assert_eq!(report["outcome"]["frontier"], "closed");
    assert_eq!(report["outcome"]["leaves"][0]["node"], "join");
    assert_eq!(
        serde_json::to_value(again.outcome).unwrap(),
        report["outcome"]
    );
}

/// The entries [`QUIESCENCE`] runs from.
pub(super) const QUIESCENCE_ENTRIES: [&str; 2] = ["seed", "note"];

/// `seed` feeds `first`, `other` and `second`, which `join` reads; `note`, which
/// nothing reads, fails. The run is cut while `second` runs.
pub(super) const QUIESCENCE: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "quiescence"
entries = ["seed", "note"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.note]
command = ["false"]
[ritual.summon.first]
command = ["sh", "-c", "printf one > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.other]
command = ["sh", "-c", "printf other > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.second]
command = ["sh", "-c", ": > '__MARKER__'; printf two > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.join]
command = ["true"]
input = [
  { from = "first.value", target = "/in/one", access = "read" },
  { from = "other.value", target = "/in/other", access = "read" },
  { from = "second.value", target = "/in/two", access = "read" },
]
"#
);

/// Before quiescence, a settled fact a waiting claimant may still claim is
/// unclaimed so far, not a leaf; a fact nothing in the plan can claim is
/// already the leaf quiescence reports. After the resume reaches
/// quiescence, every unclaimed fact is classified and the early leaf is
/// unchanged.
#[test]
fn leaves_are_classified_at_quiescence_and_only_final_ones_before() {
    let project = project();
    let marker = project.path().join("second-ran");
    interrupted(
        project.path(),
        &QUIESCENCE.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &QUIESCENCE_ENTRIES.map(str::to_owned),
    );
    let (report, text) = reported(project.path());
    let outcome = &report["outcome"];
    assert_eq!(outcome["quiescent"], false, "{outcome:#}");
    let first = activations(project.path(), "first")[0].to_string();
    let other = activations(project.path(), "other")[0].to_string();
    assert_eq!(
        outcome["unclaimed"],
        serde_json::json!([
            { "fact": first, "node": "first", "scope": "" },
            { "fact": other, "node": "other", "scope": "" },
        ]),
        "{outcome:#}"
    );
    // `note` failed and nothing in the plan reads it: a final leaf.
    let note = activations(project.path(), "note")[0].to_string();
    assert_eq!(
        outcome["leaves"],
        serde_json::json!([{ "fact": note, "node": "note", "scope": "", "class": "failure" }]),
        "{outcome:#}"
    );
    assert_eq!(
        (&outcome["successes"], &outcome["failures"]),
        (&serde_json::json!(0), &serde_json::json!(1))
    );
    assert!(
        text.contains(&format!("    unclaimed 'first' at root: {first}")),
        "{text}"
    );
    assert!(
        text.contains("    not quiescent: 2 settled fact(s) unclaimed so far, not yet leaves"),
        "{text}"
    );
    assert!(!text.contains("leaf 'first'"), "{text}");

    let root = root_continuation(project.path());
    let (resumed, _) = resume_at(project.path(), root).expect("the frontier resumes");
    let outcome = resumed.outcome;
    assert!(outcome.quiescent);
    assert_eq!(outcome.unclaimed, Vec::new());
    let (report, text) = reported(project.path());
    let outcome = &report["outcome"];
    assert_eq!(outcome["quiescent"], true, "{outcome:#}");
    assert!(outcome["unclaimed"].is_null(), "{outcome:#}");
    let leaves = &outcome["leaves"];
    assert_eq!(leaves.as_array().unwrap().len(), 2, "{leaves:#}");
    assert_eq!(find(leaves, "node", "note", "")["fact"], note);
    assert_eq!(find(leaves, "node", "note", "")["class"], "failure");
    assert_eq!(find(leaves, "node", "join", "")["class"], "success");
    assert!(!text.contains("not quiescent"), "{text}");
}
