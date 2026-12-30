//! The execution-understanding questions of
//! `agent-plans/2026-11-28-execution-understanding-commands.md`, asked
//! through the real command line over real in-process `invoke` runs and
//! read cold from the recorded history: `why summon`, `why activation
//! --trace`, `why fact`, `why exhaustion`, `why group-result`, `why
//! group-stop`, and the typed identities every printed id round-trips as.
//! Every answer is held to `report`, the runtime overlay and `why
//! activation`, which compute the same projection.

use super::super::tests::project;
use super::condition_tests::review;
use super::explain_tests::{
    DECISIONS, FAIL_FAST, QUIESCENCE, QUIESCENCE_ENTRIES, QUORUM, RETRY, activations, find,
    graph_instance, records, reported, why,
};
use super::resume_tests::interrupted;
use super::tests::{awaken, awaken_in_flight, awaken_with, root_continuation};
use crate::history_association::AssociationRequest;
use giwri_domain::{RecordId, RecordKind};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

/// One command line against the project: its exit code, stdout and stderr.
fn cli(root: &Path, json: bool, args: &[&str]) -> (ExitCode, String, String) {
    let mut command = vec!["giwri"];
    if json {
        command.push("--json");
    }
    command.extend(["--project", root.to_str().unwrap()]);
    command.extend(args);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&command, &mut stdout, &mut stderr);
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

/// A question's `--json` payload and its text, both successful.
fn answer(root: &Path, args: &[&str]) -> (Value, String) {
    let (code, json, stderr) = cli(root, true, args);
    assert_eq!(code, ExitCode::SUCCESS, "{args:?}: {json}{stderr}");
    let envelope: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(envelope["protocol_version"], 2);
    let (code, text, stderr) = cli(root, false, args);
    assert_eq!(code, ExitCode::SUCCESS, "{args:?}: {stderr}");
    (envelope["payload"].clone(), text)
}

/// A refused question's machine error code.
fn refusal(root: &Path, args: &[&str]) -> String {
    let (code, json, _) = cli(root, true, args);
    assert_eq!(code, ExitCode::from(1), "{args:?}: {json}");
    let envelope: Value = serde_json::from_str(&json).unwrap();
    envelope["error"]["code"].as_str().unwrap().to_owned()
}

fn why_summon(root: &Path, summon: &str) -> (Value, String) {
    let instance = graph_instance(root);
    answer(root, &["why", "summon", summon, "--instance", &instance])
}

/// The one branch of a single-lineage answer.
fn only_branch(payload: &Value) -> &Value {
    let branches = payload["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 1, "{payload:#}");
    &branches[0]
}

fn scope<'v>(branch: &'v Value, path: &str) -> &'v Value {
    branch["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["scope"] == path)
        .unwrap_or_else(|| panic!("no scope '{path}' in {branch:#}"))
}

fn place(scope: &str) -> &str {
    if scope.is_empty() { "root" } else { scope }
}

fn decisions(root: &Path) {
    awaken_with(
        root,
        DECISIONS,
        &["seed".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the run executes");
}

/// The words of the removed push model (plan §4), which no answer uses.
const PUSH_WORDS: [&str; 8] = [
    "route",
    "routes",
    "routed",
    "edge",
    "edges",
    "skipped",
    "successor",
    "successors",
];

fn assert_pull_wording(text: &str) {
    for word in text
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .map(str::to_ascii_lowercase)
    {
        assert!(
            !PUSH_WORDS.contains(&word.as_str()),
            "push vocabulary '{word}' in:\n{text}"
        );
    }
}

// ── 1.1 why summon ──────────────────────────────────────────────────────

/// An admitted Summon is explained by its recorded admission, exactly as
/// `why activation` renders it, and its settled result.
#[test]
fn why_summon_explains_one_admission_by_its_recorded_decision() {
    let project = project();
    decisions(project.path());
    let (payload, text) = why_summon(project.path(), "on_stop");
    assert_eq!(payload["summon_schema"], 1);
    assert_eq!(payload["summon"], "on_stop");
    assert_eq!(payload["graph_instance"], graph_instance(project.path()));
    let branch = only_branch(&payload);
    assert_eq!(branch["quiescent"], true);
    let scopes = branch["scopes"].as_array().unwrap();
    assert_eq!(scopes.len(), 1, "{branch:#}");
    let admitted = &scopes[0];
    let activation = activations(project.path(), "on_stop")[0];
    assert_eq!(admitted["admitted"], true);
    assert_eq!(admitted["kind"], "when");
    assert_eq!(admitted["class"], "settled");
    assert_eq!(admitted["activation"], activation.to_string());
    assert_eq!(admitted["result"]["disposition"], "resolved");
    let (recorded, why_text) = why(project.path(), activation);
    assert_eq!(
        admitted["admission"], recorded,
        "why activation's admission"
    );
    assert!(admitted.get("misses").is_none(), "{admitted:#}");
    assert!(
        text.contains(&format!(
            "on_stop at root: admitted (when), settled resolved as {activation}"
        )),
        "{text}"
    );
    // The admission lines are `why activation`'s, verbatim.
    for line in why_text
        .lines()
        .skip_while(|line| !line.starts_with("  admitted ("))
        .take_while(|line| !line.starts_with("  loop ") && !line.starts_with("  see "))
    {
        assert!(text.contains(line.trim_start()), "{line}\n---\n{text}");
    }
}

/// A loop entry is admitted once per visit, and its visit past the budget
/// is not admitted, for the frontier's own reason.
#[test]
fn why_summon_explains_each_visit_and_the_budget() {
    let project = project();
    awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let (payload, text) = why_summon(project.path(), "review");
    let branch = only_branch(&payload);
    let visits = activations(project.path(), "review");
    let first = scope(branch, "review#1");
    assert_eq!(
        (&first["admitted"], &first["kind"], &first["class"]),
        (
            &Value::from(true),
            &Value::from("first_visit"),
            &Value::from("settled")
        )
    );
    let second = scope(branch, "review#2");
    assert_eq!(second["kind"], "again");
    let admitted: BTreeSet<String> = [first, second]
        .iter()
        .map(|item| item["activation"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        admitted,
        visits.iter().map(ToString::to_string).collect(),
        "one admission per visit"
    );
    let next = scope(branch, "review#3");
    assert_eq!(next["admitted"], false);
    assert_eq!(next["class"], "closed");
    assert_eq!(next["misses"][0]["kind"], "visit_budget");
    assert!(next.get("activation").is_none());
    assert!(
        text.contains("review at review#3: not admitted (again), closed"),
        "{text}"
    );
    assert!(
        text.contains("visit_budget: the next visit would pass the loop's budget of 2"),
        "{text}"
    );
    // `fold` is not admitted on the exhausted visit, which does not continue.
    let (fold, _) = why_summon(project.path(), "fold");
    let closed = scope(only_branch(&fold), "review#2");
    assert_eq!(closed["misses"][0]["kind"], "not_continuing");
}

/// Each frontier reason, with what it names: the fact a false condition
/// read, the input that cannot be pinned, an unselected entry.
#[test]
fn why_summon_names_the_first_failed_check_of_each_claimant() {
    let project = project();
    decisions(project.path());
    let gate = activations(project.path(), "gate")[0].to_string();
    let (on_go, text) = why_summon(project.path(), "on_go");
    let miss = &scope(only_branch(&on_go), "")["misses"][0];
    assert_eq!(miss["kind"], "condition_false");
    assert_eq!(miss["fact"], gate);
    assert!(
        text.contains("condition_false: the condition on 'gate' is false"),
        "{text}"
    );
    let (join, text) = why_summon(project.path(), "join");
    let miss = &scope(only_branch(&join), "")["misses"][0];
    assert_eq!(miss["kind"], "input_unavailable");
    assert_eq!(
        miss["statement"],
        "required input 1 from 'broken' cannot be pinned"
    );
    assert!(
        text.contains("input_unavailable: required input 1"),
        "{text}"
    );
    let (spare, _) = why_summon(project.path(), "spare");
    assert_eq!(
        scope(only_branch(&spare), "")["misses"][0]["kind"],
        "unselected"
    );
}

/// Before quiescence a claimant waits on a named producer, and an
/// Activation admitted and not settled is active.
#[test]
fn why_summon_names_the_producer_a_claimant_waits_on() {
    let project = project();
    let marker = project.path().join("second-ran");
    interrupted(
        project.path(),
        &QUIESCENCE.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &QUIESCENCE_ENTRIES.map(str::to_owned),
    );
    let (join, text) = why_summon(project.path(), "join");
    let branch = only_branch(&join);
    assert_eq!(branch["quiescent"], false);
    let waiting = scope(branch, "");
    assert_eq!(
        (&waiting["admitted"], &waiting["class"]),
        (&Value::from(false), &Value::from("waiting"))
    );
    assert_eq!(waiting["misses"][0]["kind"], "no_occurrence");
    assert_eq!(
        waiting["misses"][0]["statement"],
        "no settled 'second' this claimant can anchor on or reach"
    );
    assert!(
        text.contains("join at root: not admitted (when), waiting"),
        "{text}"
    );
    let (second, _) = why_summon(project.path(), "second");
    let active = scope(only_branch(&second), "");
    assert_eq!(
        (&active["admitted"], &active["class"]),
        (&Value::from(true), &Value::from("active"))
    );
    assert!(active.get("result").is_none());
}

/// `seed` feeds `first` and `second`; `first` is `__POLICY__`, and the run
/// is cut while it runs (`explain_tests`' interrupted frontier).
const HELD: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "held"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.first]
command = ["sh", "-c", ": > '__MARKER__'; printf one > out/value"]
ambiguous_retry = "unsafe"
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.join]
command = ["true"]
input = [{ from = "first.value", target = "/in/one", access = "read" }]
"#
);

/// An `unsafe` ambiguous Waking holds its Activation.
#[test]
fn why_summon_reports_a_held_admission() {
    let project = project();
    let marker = project.path().join("first-ran");
    interrupted(
        project.path(),
        &HELD.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &[],
    );
    let (first, text) = why_summon(project.path(), "first");
    let held = scope(only_branch(&first), "");
    assert_eq!(
        (&held["admitted"], &held["class"]),
        (&Value::from(true), &Value::from("held"))
    );
    assert_eq!(
        held["activation"],
        activations(project.path(), "first")[0].to_string()
    );
    assert!(
        text.contains("first at root: admitted (when), held as activation:"),
        "{text}"
    );
}

/// Every claimant `report` lists is the `why summon` scope of the same
/// Summon, with the same class, kind, Activation and misses.
#[test]
fn why_summon_agrees_with_reports_claimants() {
    for (text, entries) in [
        (DECISIONS.to_owned(), vec!["seed".to_owned()]),
        (review("2", "*", "1", "revise"), Vec::new()),
    ] {
        let project = project();
        awaken_with(
            project.path(),
            &text,
            &entries,
            &[],
            AssociationRequest::Unlinked,
        )
        .expect("the run executes");
        let (report, _) = reported(project.path());
        let claimants = report["outcome"]["claimants"].as_array().unwrap();
        assert_ne!(claimants.len(), 0);
        for claimant in claimants {
            let summon = claimant["summon"].as_str().unwrap();
            let (payload, _) = why_summon(project.path(), summon);
            let found = scope(only_branch(&payload), claimant["scope"].as_str().unwrap());
            for field in ["class", "kind", "misses", "activation"] {
                assert_eq!(found.get(field), claimant.get(field), "{field}: {found:#}");
            }
        }
    }
}

/// A Summon whose loop the branch never entered has no scope at all, and
/// says why in one line, though the branch entered another loop.
#[test]
fn why_summon_names_why_a_summon_was_never_reachable() {
    let project = project();
    let text = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "unentered"
entries = ["k"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.a]
command = ["sh", "-c", "exit 1"]
when = { producer = "k", outcome = "enough" }
outcomes.go = { exit = 0 }
outcomes.stop = { exit = 1 }
[ritual.summon.l]
command = ["true"]
when = { producer = "a", outcome = "go" }
max_visits = { from = "invocation.limit" }
again = { producer = "m", outcome = "more" }
[ritual.summon.m]
command = ["true"]
after = ["l"]
outcomes.more = { exit = 10 }
outcomes.enough = { exit = 0 }
[ritual.summon.k]
command = ["true"]
max_visits = { from = "invocation.limit" }
again = { producer = "k", outcome = "more" }
outcomes.more = { exit = 10 }
outcomes.enough = { exit = 0 }
"#
    );
    awaken(project.path(), text).expect("the run executes");
    let (entered, _) = why_summon(project.path(), "k");
    assert_eq!(only_branch(&entered)["scopes"][0]["scope"], "k#1");
    let (payload, rendered) = why_summon(project.path(), "m");
    let branch = only_branch(&payload);
    assert_eq!(branch["scopes"], serde_json::json!([]));
    assert_eq!(
        branch["never_reachable"],
        "its loop 'l' was never entered in this branch"
    );
    assert!(
        rendered.contains("m: never reachable: its loop 'l' was never entered in this branch"),
        "{rendered}"
    );
}

/// The name is checked against the definition the run pinned, never the
/// file on disk.
#[test]
fn why_summon_refuses_a_name_the_pinned_definition_does_not_declare() {
    let project = project();
    decisions(project.path());
    let instance = graph_instance(project.path());
    let edited =
        format!("{DECISIONS}[ritual.summon.added]\ncommand = [\"true\"]\nafter = [\"seed\"]\n");
    std::fs::write(project.path().join("r.toml"), edited).unwrap();
    assert_eq!(
        refusal(
            project.path(),
            &["why", "summon", "added", "--instance", &instance]
        ),
        "unknown_summon"
    );
    assert_eq!(
        refusal(
            project.path(),
            &["why", "summon", "suites", "--instance", &instance]
        ),
        "unknown_summon",
        "no such node"
    );
    // A group is not a Summon.
    let quorum = project_with(QUORUM, &["one", "two"]);
    let instance = graph_instance(quorum.path());
    assert_eq!(
        refusal(
            quorum.path(),
            &["why", "summon", "reviewers", "--instance", &instance]
        ),
        "unknown_summon"
    );
    let (code, _, stderr) = cli(
        project.path(),
        false,
        &[
            "why",
            "summon",
            "added",
            "--instance",
            &graph_instance(project.path()),
        ],
    );
    assert_eq!(code, ExitCode::from(1));
    assert!(stderr.contains("'added'"), "{stderr}");
}

fn project_with(text: &str, entries: &[&str]) -> super::super::tests::Project {
    let project = project();
    awaken_with(
        project.path(),
        text,
        &entries
            .iter()
            .map(|entry| (*entry).to_owned())
            .collect::<Vec<_>>(),
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("the run executes");
    project
}

/// The text is derived from the JSON: every scope, class and miss
/// statement it holds is printed.
#[test]
fn why_summon_text_and_json_agree() {
    let project = project();
    awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    for summon in ["review", "fold", "report", "decide"] {
        let (payload, text) = why_summon(project.path(), summon);
        assert!(
            text.starts_with(&format!("summon '{summon}' of graph instance ")),
            "{text}"
        );
        for branch in payload["branches"].as_array().unwrap() {
            assert!(
                text.contains(branch["leaf_continuation"].as_str().unwrap()),
                "{text}"
            );
            for item in branch["scopes"].as_array().unwrap() {
                let status = if item["admitted"] == true {
                    "admitted"
                } else {
                    "not admitted"
                };
                let line = format!(
                    "{summon} at {}: {status} ({}), {}",
                    place(item["scope"].as_str().unwrap()),
                    item["kind"].as_str().unwrap(),
                    item["class"].as_str().unwrap()
                );
                assert!(text.contains(&line), "{line}\n---\n{text}");
                for miss in item["misses"].as_array().into_iter().flatten() {
                    assert!(
                        text.contains(miss["statement"].as_str().unwrap()),
                        "{miss}\n---\n{text}"
                    );
                }
            }
        }
        assert_pull_wording(&text);
    }
}

// ── 1.2 why activation --trace ──────────────────────────────────────────

fn trace(root: &Path, activation: RecordId) -> (Value, String) {
    answer(
        root,
        &["why", "activation", &activation.to_string(), "--trace"],
    )
}

/// The trace's node for one Activation.
fn node(trace: &Value, activation: RecordId) -> &Value {
    let id = activation.to_string();
    trace["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["fact"] == id.as_str())
        .unwrap_or_else(|| panic!("no node {id} in {trace:#}"))
}

/// Every root source kind of every step of a trace.
fn roots(trace: &Value) -> BTreeSet<String> {
    trace["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|node| node["steps"].as_array().unwrap())
        .filter_map(|step| step["root"].as_str().map(str::to_owned))
        .collect()
}

/// The trace walks pins back to invocation values, the admission Capture,
/// state seeds and visit counters, naming each position's source and
/// resolution.
#[test]
fn a_trace_reaches_every_root_source_kind() {
    let project = project();
    decisions(project.path());
    let on_stop = activations(project.path(), "on_stop")[0];
    let seed = activations(project.path(), "seed")[0];
    let (payload, text) = trace(project.path(), on_stop);
    assert_eq!(payload["trace_schema"], 1);
    assert_eq!(payload["activation"], on_stop.to_string());
    let steps = &node(&payload, on_stop)["steps"];
    assert_eq!(steps[0]["position"], 0);
    assert_eq!(steps[0]["source"], "seed.value");
    assert_eq!(steps[0]["resolution"], "same_visit");
    assert_eq!(steps[0]["fact"], seed.to_string());
    assert_eq!(steps[1]["source"], "invocation.label");
    assert_eq!(steps[1]["resolution"], "given");
    assert_eq!(steps[1]["root"], "invocation");
    assert!(roots(&payload).contains("invocation"));
    assert!(
        text.contains(&format!(
            "input 0 seed.value: same_visit {seed} (seed at root)"
        )),
        "{text}"
    );
    assert!(
        text.contains("input 1 invocation.label: given, from invocation"),
        "{text}"
    );

    let looped = super::super::tests::project();
    awaken(looped.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let report = activations(looped.path(), "report")[0];
    let (payload, _) = trace(looped.path(), report);
    let found = roots(&payload);
    assert!(found.contains("capture"), "{found:?}");
    assert!(found.contains("visit_counter"), "{found:?}");
    assert_eq!(
        payload["admission_capture"],
        looped_capture(looped.path()),
        "the admission Capture is named"
    );

    let seeded = super::super::tests::project();
    awaken(seeded.path(), SEEDED).expect("the seeded loop runs");
    let m = activations(seeded.path(), "m")[0];
    let (payload, _) = trace(seeded.path(), m);
    assert!(roots(&payload).contains("state_seed"), "{payload:#}");
    let seed_step = payload["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|node| node["steps"].as_array().unwrap())
        .find(|step| step["root"] == "state_seed")
        .unwrap();
    assert_eq!(seed_step["state"], "initial");
    assert_eq!(seed_step["seed"], "invocation.seed");
}

fn looped_capture(root: &Path) -> String {
    let [instance] = records(
        root,
        RecordKind::GraphInstance,
        giwri_engine::GraphInstanceRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GraphInstance"));
    instance.admission_capture().to_string()
}

/// `condition_tests`' seeded loop: `a`'s state starts from an invocation
/// value, then carries its own note.
const SEEDED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "seeded"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.seed]
kind = "json"
shape = { type = "string", max_bytes = 8 }
default = "s"
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.a]
command = ["sh", "-c", "case $ROUND in 1) test \"$(cat in/note.json)\" = '\"s\"' && printf '\"t\"' > out/note.json && exit 75 ;; *) test \"$(cat in/note.json)\" = '\"t\"' && printf '\"u\"' > out/note.json ;; esac"]
max_visits = { from = "invocation.limit" }
again = { producer = "a", outcome = "retry" }
state.note = { kind = "json", shape = { type = "string", max_bytes = 8 }, initial = "invocation.seed", previous = "a.note" }
input = [
  { from = "a.state.note", target = "/in/note.json", access = "read" },
  { from = "a.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.note = { path = "/out/note.json", kind = "json", shape = { type = "string", max_bytes = 8 } }
outcomes.retry = { exit = 75 }
outcomes.ok = { exit = 0 }
[ritual.summon.m]
command = ["sh", "-c", "grep -q . in/note.json"]
after = ["a"]
input = [{ from = "a.state.note", target = "/in/note.json", access = "read" }]
"#
);

/// A fact two consumers pinned is one node of the trace, and a loop's
/// state traces through `previous` across visits to its `initial` seed.
#[test]
fn a_trace_is_a_dag_that_follows_loop_state_to_its_seed() {
    let project = project();
    awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let by_scope = |summon: &str| {
        let mut found: Vec<(String, RecordId)> = activations(project.path(), summon)
            .into_iter()
            .map(|id| {
                let (admission, _) = why(project.path(), id);
                (admission["scope"].as_str().unwrap().to_owned(), id)
            })
            .collect();
        found.sort_by(|left, right| left.0.cmp(&right.0));
        found.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
    };
    let reviews = by_scope("review");
    let folds = by_scope("fold");
    let decide = by_scope("decide");
    let prepare = by_scope("prepare")[0];
    let (payload, _) = trace(project.path(), decide[0]);
    let ids: Vec<&str> = payload["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["fact"].as_str().unwrap())
        .collect();
    let unique: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "each fact once: {ids:?}");
    assert!(
        unique.contains(reviews[0].to_string().as_str()),
        "review#1 is shared by summarize and check"
    );

    let (payload, text) = trace(project.path(), reviews[1]);
    let state = node(&payload, reviews[1])["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["state"] == "previous")
        .expect("visit 2's state is its previous source")
        .clone();
    assert_eq!(state["fact"], folds[0].to_string());
    assert_eq!(state["resolution"], "previous_visit");
    let initial = node(&payload, reviews[0])["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|step| step["state"] == "initial")
        .expect("visit 1's state is its initial source")
        .clone();
    assert_eq!(initial["fact"], prepare.to_string());
    assert!(
        node(&payload, prepare)["steps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["root"] == "capture"),
        "the seed's producer read the admission Capture"
    );
    assert!(text.contains("(state, previous)"), "{text}");
    assert_pull_wording(&text);
}

/// A resumed branch's Activation traces into the facts its parent
/// continuation recorded, and two reads of a trace are byte-identical.
#[test]
fn a_trace_crosses_the_continuation_boundary_and_is_deterministic() {
    let project = project();
    let marker = project.path().join("second-ran");
    interrupted(
        project.path(),
        &QUIESCENCE.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &QUIESCENCE_ENTRIES.map(str::to_owned),
    );
    super::resume_tests::resume_at(project.path(), root_continuation(project.path()))
        .expect("the frontier resumes");
    let join = activations(project.path(), "join")[0];
    let seed = activations(project.path(), "seed")[0];
    let (payload, text) = trace(project.path(), join);
    let continuations: BTreeSet<&str> = payload["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| node["continuation"].as_str().unwrap())
        .collect();
    assert_eq!(continuations.len(), 2, "parent and child: {payload:#}");
    assert_eq!(node(&payload, seed)["summon"], "seed");
    let id = join.to_string();
    let args = ["why", "activation", id.as_str(), "--trace"];
    assert_eq!(
        cli(project.path(), true, &args).1,
        cli(project.path(), true, &args).1
    );
    assert_eq!(
        cli(project.path(), false, &args).1,
        cli(project.path(), false, &args).1
    );
    assert!(text.contains(&format!("trace of {join}")), "{text}");
}

// ── 1.3 why fact ────────────────────────────────────────────────────────

/// Every (consumer, use, position) the recorded consumer facts name for
/// `fact`, read straight off the `AdmissionDecision`, `ResolvedInputSet`,
/// `GroupResult` and `Exhaustion` records: the brute-force scan.
fn scanned_uses(root: &Path, fact: RecordId) -> BTreeSet<(String, String, Option<u64>)> {
    let mut uses = BTreeSet::new();
    let sets = records(
        root,
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    );
    for decision in records(
        root,
        RecordKind::AdmissionDecision,
        giwri_engine::AdmissionRecord::decode,
    ) {
        let consumer = decision.activation().to_string();
        if decision.key().anchors().contains(&fact) {
            uses.insert((consumer.clone(), "anchor".to_owned(), None));
        }
        for (position, evidence) in decision.evidence().iter().enumerate() {
            if evidence.fact() == fact {
                uses.insert((
                    consumer.clone(),
                    "evidence".to_owned(),
                    Some(position as u64),
                ));
            }
        }
        let set = sets
            .iter()
            .find(|set| set.id() == decision.resolved_inputs())
            .unwrap();
        for (position, pin) in set.admission().unwrap().iter().enumerate() {
            let (value, guard) = match pin {
                giwri_engine::AdmittedInput::Value { fact, guard, .. } => {
                    (Some(*fact), guard.as_ref())
                }
                giwri_engine::AdmittedInput::Absent { guard } => (None, guard.as_ref()),
                _ => (None, None),
            };
            if value == Some(fact) {
                uses.insert((consumer.clone(), "input".to_owned(), Some(position as u64)));
            }
            if guard.is_some_and(|proof| proof.classifier == fact) {
                uses.insert((consumer.clone(), "guard".to_owned(), Some(position as u64)));
            }
        }
    }
    for result in records(
        root,
        RecordKind::GroupResult,
        giwri_engine::GroupResultRecord::decode,
    ) {
        if result.members().contains(&fact) {
            uses.insert((result.id().to_string(), "member".to_owned(), None));
        }
    }
    for exhaustion in records(
        root,
        RecordKind::Exhaustion,
        giwri_engine::ExhaustionRecord::decode,
    ) {
        if exhaustion.anchors().contains(&fact) {
            uses.insert((exhaustion.id().to_string(), "anchor".to_owned(), None));
        }
    }
    uses
}

fn uses_of(branch: &Value) -> BTreeSet<(String, String, Option<u64>)> {
    branch["uses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["consumer"].as_str().unwrap().to_owned(),
                item["by"].as_str().unwrap().to_owned(),
                item["position"].as_u64(),
            )
        })
        .collect()
}

fn why_fact(root: &Path, fact: &str) -> (Value, String) {
    answer(root, &["why", "fact", fact])
}

/// Forward use is exactly what consumers recorded about the fact.
#[test]
fn why_fact_lists_exactly_the_recorded_anchors_evidence_and_pins() {
    let project = project();
    decisions(project.path());
    let mut checked = 0;
    for summon in ["seed", "gate", "broken", "lonely", "on_stop"] {
        let fact = activations(project.path(), summon)[0];
        let (payload, text) = why_fact(project.path(), &fact.to_string());
        assert_eq!(payload["fact_schema"], 1);
        assert_eq!(payload["of"], summon);
        let branch = only_branch(&payload);
        assert_eq!(
            uses_of(branch),
            scanned_uses(project.path(), fact),
            "{summon}"
        );
        checked += uses_of(branch).len();
        for item in branch["uses"].as_array().unwrap() {
            assert!(text.contains(item["consumer"].as_str().unwrap()), "{text}");
        }
        assert_pull_wording(&text);
    }
    assert!(
        checked >= 4,
        "the fixture exercises anchors, evidence and pins"
    );
    let (gate, _) = why_fact(
        project.path(),
        &activations(project.path(), "gate")[0].to_string(),
    );
    let kinds: BTreeSet<String> = uses_of(only_branch(&gate))
        .into_iter()
        .map(|(_, by, _)| by)
        .collect();
    assert_eq!(
        kinds,
        BTreeSet::from(["anchor".to_owned(), "evidence".to_owned()])
    );

    // A group member is counted by its result; an exhaustion's decision
    // point anchors it.
    let quorum = project_with(QUORUM, &["one", "two"]);
    let one = activations(quorum.path(), "one")[0];
    let (payload, _) = why_fact(quorum.path(), &one.to_string());
    assert_eq!(
        uses_of(only_branch(&payload)),
        scanned_uses(quorum.path(), one)
    );
    let looped = super::super::tests::project();
    awaken(looped.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    for summon in ["decide", "review", "fold", "prepare"] {
        for fact in activations(looped.path(), summon) {
            let (payload, _) = why_fact(looped.path(), &fact.to_string());
            assert_eq!(
                uses_of(only_branch(&payload)),
                scanned_uses(looped.path(), fact),
                "{summon}"
            );
        }
    }
}

/// Before quiescence the answer is "so far", with the live claimants that
/// could still claim the fact.
#[test]
fn why_fact_says_so_far_before_quiescence() {
    let project = project();
    let marker = project.path().join("second-ran");
    interrupted(
        project.path(),
        &QUIESCENCE.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &QUIESCENCE_ENTRIES.map(str::to_owned),
    );
    let first = activations(project.path(), "first")[0];
    let (payload, text) = why_fact(project.path(), &first.to_string());
    let branch = only_branch(&payload);
    assert_eq!(branch["quiescent"], false);
    assert_eq!(branch["unclaimed"], true);
    assert!(branch.get("leaf").is_none(), "no leaf before quiescence");
    let live: Vec<&str> = branch["live_claimants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|claimant| claimant["summon"].as_str().unwrap())
        .collect();
    assert_eq!(live, ["join"]);
    assert!(text.contains("so far: branch not quiescent"), "{text}");
    assert!(
        text.contains("could still be claimed by join (waiting) at root"),
        "{text}"
    );
}

/// At quiescence an unused fact is the leaf `report` classifies it as.
#[test]
fn why_fact_reports_an_unused_fact_as_its_leaf() {
    let project = project();
    decisions(project.path());
    let (report, _) = reported(project.path());
    for summon in ["lonely", "broken", "on_stop"] {
        let fact = activations(project.path(), summon)[0];
        let (payload, text) = why_fact(project.path(), &fact.to_string());
        let branch = only_branch(&payload);
        assert_eq!(branch["quiescent"], true);
        assert_eq!(branch["unclaimed"], false);
        assert!(branch.get("live_claimants").is_none(), "{branch:#}");
        let leaf = find(&report["outcome"]["leaves"], "node", summon, "");
        assert_eq!(&branch["leaf"], leaf, "{summon}");
        assert!(
            text.contains(&format!("{} leaf", leaf["class"].as_str().unwrap())),
            "{text}"
        );
    }
    let used = activations(project.path(), "seed")[0];
    let (payload, _) = why_fact(project.path(), &used.to_string());
    assert!(only_branch(&payload).get("leaf").is_none());
}

/// `<activation>.<slot>` restricts the answer to that slot's pins.
#[test]
fn why_fact_filters_a_slot_reference_to_its_pins() {
    let project = project();
    awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let decide = activations(project.path(), "decide")[0];
    let (whole, _) = why_fact(project.path(), &decide.to_string());
    let all = uses_of(only_branch(&whole));
    assert!(all.iter().any(|(_, by, _)| by == "anchor"), "{all:?}");
    let (slot, text) = why_fact(project.path(), &format!("{decide}.assessment"));
    assert_eq!(slot["slot"], "assessment");
    let pins = uses_of(only_branch(&slot));
    assert!(!pins.is_empty());
    assert_eq!(
        pins,
        all.iter()
            .filter(|(_, by, _)| by == "input")
            .cloned()
            .collect::<BTreeSet<_>>()
    );
    for item in only_branch(&slot)["uses"].as_array().unwrap() {
        assert_eq!(item["source"], "decide.assessment", "{item}");
    }
    assert!(text.contains(".assessment"), "{text}");
    assert_eq!(
        refusal(project.path(), &["why", "fact", &format!("{decide}.nope")]),
        "unknown_slot"
    );
}

/// A fact the named instance's branches do not hold is refused.
#[test]
fn why_fact_refuses_a_fact_outside_the_selected_branches() {
    let project = project();
    decisions(project.path());
    let first = graph_instance(project.path());
    let fact = activations(project.path(), "seed")[0].to_string();
    awaken(project.path(), ONE_STEP).expect("a second run");
    let instances: Vec<String> = records(
        project.path(),
        RecordKind::GraphInstance,
        giwri_engine::GraphInstanceRecord::decode,
    )
    .iter()
    .map(|instance| instance.id().to_string())
    .collect();
    let second = instances.iter().find(|id| **id != first).unwrap();
    assert_eq!(
        refusal(
            project.path(),
            &["why", "fact", &fact, "--instance", second]
        ),
        "fact_outside_branches"
    );
    let (payload, _) = answer(
        project.path(),
        &["why", "fact", &fact, "--instance", &first],
    );
    assert_eq!(payload["graph_instance"], first);
}

/// A second, unrelated run.
const ONE_STEP: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"other\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
);

// ── 1.4 why exhaustion / group-result / group-stop ──────────────────────

fn exhaustion_of(root: &Path) -> String {
    let [exhaustion] = records(
        root,
        RecordKind::Exhaustion,
        giwri_engine::ExhaustionRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one Exhaustion"));
    exhaustion.id().to_string()
}

/// A handled exhaustion names its loop, its final visit, the decision
/// point that hit the budget, the visit the budget refused, and its
/// claimant; an unhandled one is its leaf at quiescence.
#[test]
fn why_exhaustion_names_the_budget_and_who_claimed_it() {
    let project = project();
    awaken(project.path(), &review("2", "*", "1", "revise")).expect("the loop exhausts");
    let exhaustion = exhaustion_of(project.path());
    let (payload, text) = answer(project.path(), &["why", "exhaustion", &exhaustion]);
    assert_eq!(payload["exhaustion_schema"], 1);
    assert_eq!(payload["entry"], "review");
    let branch = only_branch(&payload);
    assert_eq!(branch["visit"]["path"], "review#2");
    assert_eq!(branch["visit"]["budget"], 2);
    assert_eq!(branch["visit"]["exhaustion"], exhaustion);
    let decide = &branch["decision_point"];
    assert!(
        decide
            .as_array()
            .unwrap()
            .iter()
            .any(|fact| fact["of"] == "decide"),
        "{decide:#}"
    );
    assert_eq!(branch["refused"]["scope"], "review#3");
    assert_eq!(branch["refused"]["misses"][0]["kind"], "visit_budget");
    let report = activations(project.path(), "report")[0].to_string();
    assert_eq!(branch["claimed_by"][0]["consumer"], report);
    assert_eq!(branch["claimed_by"][0]["by"], "anchor");
    assert!(branch.get("leaf").is_none());
    assert!(
        text.contains("loop 'review' exhausted at review#2 (budget 2)"),
        "{text}"
    );
    assert!(
        text.contains(&format!("claimed by {report} (report at root, anchor)")),
        "{text}"
    );
    assert_pull_wording(&text);

    let retry = super::super::tests::project();
    awaken(retry.path(), RETRY).expect("the loop exhausts");
    let exhaustion = exhaustion_of(retry.path());
    let (payload, text) = answer(retry.path(), &["why", "exhaustion", &exhaustion]);
    let branch = only_branch(&payload);
    assert_eq!(branch["claimed_by"], serde_json::json!([]));
    assert_eq!(branch["leaf"]["class"], "exhausted");
    assert!(text.contains("exhausted leaf"), "{text}");
}

/// Every count form, `vacuous` included, with whether it held (spelled by
/// the static document's `form` keywords); the
/// members' final records; and the result's claimant.
const COUNTED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "counted"
entries = ["one", "two"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.one]
command = ["true"]
outcomes.approve = { exit = 0 }
outcomes.reject = { exit = 1 }
[ritual.summon.two]
command = ["true"]
outcomes.approve = { exit = 0 }
outcomes.reject = { exit = 1 }
[ritual.group.reviewers]
members = ["one", "two"]
outcomes.unanimous = { all = "approve" }
outcomes.some = { any = "approve" }
outcomes.quorum = { at-least = 2, of = "approve" }
outcomes.few = { fewer-than = "50%", of = "approve" }
outcomes.none = "vacuous"
[ritual.summon.ship]
command = ["true"]
when = { producer = "reviewers", outcome = "quorum" }
"#
);

#[test]
fn why_group_result_names_each_count_form_and_its_claimant() {
    let project = project_with(COUNTED, &["one", "two"]);
    let [result] = records(
        project.path(),
        RecordKind::GroupResult,
        giwri_engine::GroupResultRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GroupResult"));
    let (payload, text) = answer(
        project.path(),
        &["why", "group-result", &result.id().to_string()],
    );
    assert_eq!(payload["group_result_schema"], 1);
    assert_eq!(payload["group"], "reviewers");
    let branch = only_branch(&payload);
    assert_eq!(
        branch["cohort"]["outcomes"],
        serde_json::json!(["quorum", "some", "unanimous"])
    );
    let held: Vec<(String, String, bool)> = branch["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["label"].as_str().unwrap().to_owned(),
                item["form"].as_str().unwrap().to_owned(),
                item["held"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        held,
        [
            ("few".to_owned(), "fewer_than".to_owned(), false),
            ("none".to_owned(), "vacuous".to_owned(), false),
            ("quorum".to_owned(), "at_least".to_owned(), true),
            ("some".to_owned(), "any".to_owned(), true),
            ("unanimous".to_owned(), "all".to_owned(), true),
        ]
    );
    let members: BTreeSet<String> = branch["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["activation"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        members,
        ["one", "two"]
            .iter()
            .map(|summon| activations(project.path(), summon)[0].to_string())
            .collect()
    );
    for member in branch["members"].as_array().unwrap() {
        assert_eq!(member["result"]["outcomes"], serde_json::json!(["approve"]));
    }
    let ship = activations(project.path(), "ship")[0].to_string();
    assert_eq!(branch["claimed_by"][0]["consumer"], ship);
    assert!(
        text.contains("few (fewer_than 50% of approve): not held"),
        "{text}"
    );
    assert!(
        text.contains("quorum (at_least 2 of approve): held"),
        "{text}"
    );
    assert!(text.contains("none (vacuous): not held"), "{text}");
    assert_pull_wording(&text);
}

/// A fail-fast stop names the member whose result fired it, the members
/// it cancelled, and the result it led to.
#[test]
fn why_group_stop_names_the_stopping_and_cancelled_members() {
    let project = project();
    awaken_in_flight(
        project.path(),
        &FAIL_FAST.replace("__CUT__", ""),
        &[],
        &[],
        AssociationRequest::Unlinked,
        1,
    )
    .expect("the stopped group settles");
    let [stop] = records(
        project.path(),
        RecordKind::GroupStop,
        giwri_engine::GroupStopRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GroupStop"));
    let (payload, text) = answer(
        project.path(),
        &["why", "group-stop", &stop.id().to_string()],
    );
    assert_eq!(payload["group_stop_schema"], 1);
    assert_eq!(payload["group"], "suites");
    let branch = only_branch(&payload);
    let ids = |field: &str| -> Vec<String> {
        branch[field]
            .as_array()
            .unwrap()
            .iter()
            .map(|member| member["activation"].as_str().unwrap().to_owned())
            .collect()
    };
    let a = activations(project.path(), "a")[0].to_string();
    let b = activations(project.path(), "b")[0].to_string();
    assert_eq!(ids("stopping"), std::slice::from_ref(&a));
    assert_eq!(ids("cancelled"), std::slice::from_ref(&b));
    assert_eq!(ids("unsettled"), Vec::<String>::new());
    assert_eq!(branch["result"]["outcomes"], serde_json::json!(["stopped"]));
    assert_eq!(branch["result"]["stop"], stop.id().to_string());
    assert!(
        text.contains(&format!("stopped by {a} (a at root): resolved [fail]")),
        "{text}"
    );
    assert!(
        text.contains(&format!("cancelled {b} (b at root)")),
        "{text}"
    );
    assert_pull_wording(&text);
    // The result the stop led to names it.
    let result = branch["result"]["result"].as_str().unwrap();
    let (_, text) = answer(project.path(), &["why", "group-result", result]);
    assert!(
        text.contains(&format!("stopped by {}", stop.id())),
        "{text}"
    );
}

/// A stop whose running member had not been closed when the run was cut
/// lists that member as unsettled, and no result yet.
#[test]
fn why_group_stop_lists_a_member_still_unsettled() {
    let project = project();
    super::tests::crashed_after_a_stop(project.path());
    let [stop] = records(
        project.path(),
        RecordKind::GroupStop,
        giwri_engine::GroupStopRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GroupStop"));
    let (payload, text) = answer(
        project.path(),
        &["why", "group-stop", &stop.id().to_string()],
    );
    let branch = only_branch(&payload);
    let slow = activations(project.path(), "slow")[0].to_string();
    let unsettled = branch["unsettled"].as_array().unwrap();
    assert_eq!(unsettled.len(), 1, "{branch:#}");
    assert_eq!(unsettled[0]["activation"], slow);
    assert_eq!(unsettled[0]["state"], "active");
    assert!(branch.get("result").is_none());
    assert_eq!(
        branch["stopping"][0]["activation"],
        activations(project.path(), "fail")[0].to_string()
    );
    assert!(
        text.contains(&format!("unsettled {slow} (slow at root): active")),
        "{text}"
    );
    assert!(text.contains("no GroupResult yet"), "{text}");
}

/// Wrong-kind and unknown identities are refused, each with its own code.
#[test]
fn group_and_exhaustion_questions_refuse_wrong_kinds_and_unknown_ids() {
    let project = project();
    decisions(project.path());
    let activation = activations(project.path(), "seed")[0].to_string();
    for question in ["exhaustion", "group-result", "group-stop"] {
        assert_eq!(
            refusal(project.path(), &["why", question, &activation]),
            "id_kind_mismatch",
            "{question}"
        );
    }
    let fresh = |kind| RecordId::generate(kind).to_string();
    for (question, kind) in [
        ("exhaustion", RecordKind::Exhaustion),
        ("group-result", RecordKind::GroupResult),
        ("group-stop", RecordKind::GroupStop),
        ("fact", RecordKind::Exhaustion),
        ("fact", RecordKind::Activation),
    ] {
        assert_eq!(
            refusal(project.path(), &["why", question, &fresh(kind)]),
            "unknown_record",
            "{question}"
        );
    }
    assert_eq!(
        refusal(
            project.path(),
            &["why", "fact", &fresh(RecordKind::GroupStop)]
        ),
        "id_kind_mismatch"
    );
    assert_eq!(
        refusal(project.path(), &["why", "exhaustion", "nope"]),
        "malformed_record_id"
    );
}

// ── 1.6 typed identities ────────────────────────────────────────────────

/// Every `kind:uuid` identity in a rendered output.
fn typed_ids(rendered: &str) -> Vec<RecordId> {
    let spelled: BTreeSet<&str> = rendered
        .split(|character: char| {
            !(character.is_ascii_alphanumeric()
                || character == '_'
                || character == ':'
                || character == '-')
        })
        .map(|word| word.trim_end_matches(':'))
        .collect();
    spelled
        .into_iter()
        .filter_map(|word| word.parse::<RecordId>().ok())
        .collect()
}

/// The `why` question that answers about a record of `kind`, if any.
fn question_for(kind: RecordKind) -> Option<&'static str> {
    Some(match kind {
        RecordKind::Activation => "activation",
        RecordKind::Exhaustion => "exhaustion",
        RecordKind::GroupResult => "group-result",
        RecordKind::GroupStop => "group-stop",
        RecordKind::GraphInstance => "graph-instance",
        _ => return None,
    })
}

/// Every id `report`, the overlay and each new question print can be
/// pasted back into the question about it; activations also into `why
/// fact`.
#[test]
fn every_printed_identity_round_trips_into_its_question() {
    let project = project();
    awaken_in_flight(
        project.path(),
        &FAIL_FAST.replace("__CUT__", ""),
        &[],
        &[],
        AssociationRequest::Unlinked,
        1,
    )
    .expect("the stopped group settles");
    let looped = project_with(&review("2", "*", "1", "revise"), &[]);
    let mut asked = BTreeSet::new();
    for root in [project.path(), looped.path()] {
        let instance = graph_instance(root);
        let mut printed = String::new();
        for json in [true, false] {
            printed.push_str(&cli(root, json, &["report", &instance]).1);
            printed.push_str(&cli(root, json, &["graph", &instance]).1);
        }
        for summon in ["a", "report", "review", "decide"] {
            for json in [true, false] {
                let (code, out, _) = cli(
                    root,
                    json,
                    &["why", "summon", summon, "--instance", &instance],
                );
                if code == ExitCode::SUCCESS {
                    printed.push_str(&out);
                }
            }
        }
        let ids = typed_ids(&printed);
        for id in &ids {
            if let Some(kind) = [
                RecordKind::Activation,
                RecordKind::Exhaustion,
                RecordKind::GroupResult,
            ]
            .iter()
            .find(|kind| **kind == id.kind())
            {
                let (_, text) = why_fact(root, &id.to_string());
                printed.push_str(&text);
                let _ = kind;
            }
        }
        for id in typed_ids(&printed) {
            let Some(question) = question_for(id.kind()) else {
                continue;
            };
            let (code, out, stderr) = cli(root, true, &["why", question, &id.to_string()]);
            assert_eq!(
                code,
                ExitCode::SUCCESS,
                "why {question} {id}: {out}{stderr}"
            );
            asked.insert(question);
        }
    }
    assert_eq!(
        asked,
        BTreeSet::from([
            "activation",
            "exhaustion",
            "graph-instance",
            "group-result",
            "group-stop"
        ])
    );
}

/// A typed id of the wrong kind is refused with the dedicated code, and
/// the bare UUIDs accepted before are still accepted.
#[test]
fn typed_ids_refuse_a_kind_mismatch_and_bare_uuids_still_work() {
    let project = project();
    decisions(project.path());
    let instance = graph_instance(project.path());
    let seed = activations(project.path(), "seed")[0];
    assert_eq!(
        refusal(project.path(), &["why", "activation", &instance]),
        "id_kind_mismatch"
    );
    assert_eq!(
        refusal(
            project.path(),
            &["why", "graph-instance", &seed.to_string()]
        ),
        "id_kind_mismatch"
    );
    assert_eq!(
        refusal(
            project.path(),
            &["why", "summon", "seed", "--instance", &seed.to_string()]
        ),
        "id_kind_mismatch"
    );
    let typed = answer(project.path(), &["why", "activation", &seed.to_string()]).0;
    let bare = answer(
        project.path(),
        &["why", "activation", &seed.as_uuid().to_string()],
    )
    .0;
    assert_eq!(typed, bare);
    let (trace_typed, _) = trace(project.path(), seed);
    let (trace_bare, _) = answer(
        project.path(),
        &["why", "activation", &seed.as_uuid().to_string(), "--trace"],
    );
    assert_eq!(trace_typed, trace_bare);
    // The attempt is printed typed; its bare UUID is still accepted.
    let waking = typed["attempts"][0]["waking"].as_str().unwrap().to_owned();
    let bare_waking = waking
        .strip_prefix("waking:")
        .expect("why activation prints the attempt typed");
    let by_bare = answer(project.path(), &["why", "waking", bare_waking]).0;
    let by_typed = answer(project.path(), &["why", "waking", &waking]).0;
    assert_eq!(by_bare, by_typed);
    let record = by_bare["record"].as_str().unwrap().to_owned();
    assert_eq!(
        answer(project.path(), &["why", "waking", &record]).0,
        by_bare
    );
    assert_eq!(
        refusal(project.path(), &["why", "waking", &seed.to_string()]),
        "id_kind_mismatch"
    );
    let (fact, _) = why_fact(project.path(), &seed.as_uuid().to_string());
    assert_eq!(
        fact["fact"],
        seed.to_string(),
        "a bare UUID names an Activation"
    );
}

// ── 1.7 pull invariants ─────────────────────────────────────────────────

/// No answer of any new question uses the push model's words.
#[test]
fn no_new_answer_uses_push_vocabulary() {
    let project = project();
    decisions(project.path());
    let instance = graph_instance(project.path());
    for summon in [
        "seed",
        "gate",
        "on_go",
        "on_stop",
        "spare",
        "broken",
        "join",
        "pair",
        "lonely",
        "after_broken",
    ] {
        let (_, text) = why_summon(project.path(), summon);
        assert_pull_wording(&text);
        for activation in activations(project.path(), summon) {
            assert_pull_wording(&trace(project.path(), activation).1);
            assert_pull_wording(&why_fact(project.path(), &activation.to_string()).1);
        }
    }
    let _ = instance;
}

/// A position that reads a group's disposition pins its `GroupResult`,
/// which the trace follows to the members it counted.
#[test]
fn a_trace_reads_through_a_group_result_to_its_members() {
    let text = format!(
        "{QUORUM}[ritual.summon.after]\ncommand = [\"true\"]\ninput = [{{ from = \"reviewers.disposition\", target = \"/in/reviewers.json\", access = \"read\" }}]\n"
    );
    let project = project_with(&text, &["one", "two"]);
    let after = activations(project.path(), "after")[0];
    let (payload, text) = trace(project.path(), after);
    let [result] = records(
        project.path(),
        RecordKind::GroupResult,
        giwri_engine::GroupResultRecord::decode,
    )
    .try_into()
    .unwrap_or_else(|_| panic!("one GroupResult"));
    let step = &node(&payload, after)["steps"][0];
    assert_eq!(step["source"], "reviewers.disposition");
    assert_eq!(step["fact"], result.id().to_string());
    let group = payload["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["fact"] == result.id().to_string().as_str())
        .unwrap();
    assert_eq!(group["summon"], "reviewers");
    let members: BTreeSet<String> = group["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| {
            assert_eq!(step["resolution"], "member");
            step["fact"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        members,
        ["one", "two"]
            .iter()
            .map(|summon| activations(project.path(), summon)[0].to_string())
            .collect()
    );
    let one = activations(project.path(), "one")[0];
    assert_eq!(node(&payload, one)["steps"].as_array().unwrap().len(), 0);
    assert!(text.contains("reviewers.members: member"), "{text}");
    let (fact, _) = why_fact(project.path(), &result.id().to_string());
    assert_eq!(fact["of"], "reviewers");
    assert_eq!(
        uses_of(only_branch(&fact)),
        scanned_uses(project.path(), result.id())
    );
}

/// A Capture, a Publish, a stdin and an `evidence-from` input: what each
/// boundary crossing and each authored source pins.
const CROSSED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "crossed"
entries = ["observe"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.tree = { kind = "tree" }
[ritual.summon.make]
command = ["sh", "-c", "cp in/tree/note out/report"]
input = [{ from = "observe.tree", target = "/in/tree", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.release]
publish = { from = "make.report", destination = "released/report" }
[ritual.summon.fails]
command = ["sh", "-c", "cp in/note out/log; exit 1"]
stdin = { from = "make.report" }
input = [{ from = "make.report", target = "/in/note", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.log = { path = "/out/log", kind = "file" }
[ritual.summon.repair]
command = ["sh", "-c", "test -f in/log"]
when = { producer = "fails", disposition = "execution_failed" }
input = [{ evidence-from = "fails.log", target = "/in/log", access = "read" }]
"#
);

/// A trace names each boundary crossing it passes through, and the
/// authored source of a Publish's slot, a stdin and an `evidence-from`.
#[test]
fn a_trace_names_boundary_crossings_and_every_authored_source() {
    let project = super::boundary_tests::prepared();
    awaken(project.path(), CROSSED).expect("the crossings run");
    let step = |payload: &Value, summon: &str, position: usize| {
        node(payload, activations(project.path(), summon)[0])["steps"][position].clone()
    };
    let release = activations(project.path(), "release")[0];
    let (payload, text) = trace(project.path(), release);
    assert_eq!(node(&payload, release)["boundary"], "publish");
    let observe = activations(project.path(), "observe")[0];
    assert_eq!(node(&payload, observe)["boundary"], "capture");
    assert_eq!(
        step(&payload, "release", 0)["source"],
        "publish.from make.report"
    );
    assert!(text.contains(", publish boundary"), "{text}");
    assert!(text.contains(", capture boundary"), "{text}");
    let repair = activations(project.path(), "repair")[0];
    let (payload, _) = trace(project.path(), repair);
    assert_eq!(
        step(&payload, "repair", 0)["source"],
        "evidence-from fails.log"
    );
    let sources: Vec<Value> = (0..2)
        .map(|position| step(&payload, "fails", position)["source"].clone())
        .collect();
    assert_eq!(sources, ["make.report", "make.report"]);
    let (fact, _) = why_fact(
        project.path(),
        &format!("{}.log", activations(project.path(), "fails")[0]),
    );
    let uses = &only_branch(&fact)["uses"];
    assert_eq!(uses[0]["source"], "evidence-from fails.log", "{fact}");
}

/// A question asked outside any project is refused before anything is
/// read, as every `why` question is.
#[test]
fn an_understanding_question_needs_a_project() {
    let outside = tempfile::TempDir::new().unwrap();
    let (code, _, stderr) = cli(
        outside.path(),
        false,
        &["why", "summon", "a", "--instance", "graph_instance:x"],
    );
    assert_ne!(code, ExitCode::SUCCESS);
    assert_ne!(stderr.len(), 0);
}
