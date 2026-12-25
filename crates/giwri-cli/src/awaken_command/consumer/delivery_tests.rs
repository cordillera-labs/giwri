//! Every input source and delivery the 0.6 runtime executes, run through a
//! real `invoke --unsandboxed --unlinked`, checked by the payload itself,
//! by the recorded `ResolvedInputSet`, and by a cold resume that finds the
//! settled branch has no work.

use super::super::tests::project;
use super::tests::{attempted, awaken, leaves, message, resume};
use giwri_domain::RecordKind;
use giwri_engine::{AdmissionRecord, AdmittedInput, ResolvedInputSet};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use std::path::Path;
use std::sync::Arc;

/// Every recorded input set of `consumer`, in no particular order.
pub(super) fn input_sets(root: &Path, consumer: &str) -> Vec<ResolvedInputSet> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    let load = |id: giwri_domain::RecordId| {
        let entry = registry
            .enumerate(Some(id.kind()))
            .unwrap()
            .into_iter()
            .find(|entry| entry.id() == id)
            .expect("a named record is registered");
        content.load(&entry.digest()).unwrap()
    };
    registry
        .enumerate(Some(RecordKind::AdmissionDecision))
        .unwrap()
        .into_iter()
        .map(|entry| AdmissionRecord::decode(&content.load(&entry.digest()).unwrap()).unwrap())
        .filter(|decision| decision.key().consumer().as_str() == consumer)
        .map(|decision| ResolvedInputSet::decode(&load(decision.resolved_inputs())).unwrap())
        .collect()
}

/// The one recorded input set of `consumer`.
pub(super) fn input_set(root: &Path, consumer: &str) -> ResolvedInputSet {
    let mut sets = input_sets(root, consumer);
    assert_eq!(sets.len(), 1, "{consumer} was admitted once");
    sets.remove(0)
}

const HEADER: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"delivery\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n"
);

#[test]
fn invocation_and_project_values_reach_a_consumer_pinned_as_given() {
    let project = project();
    let text = format!(
        r#"{HEADER}
[ritual.argument.word]
kind = "json"
shape = {{ type = "enum", values = ["w", "v"] }}
default = "w"
[ritual.argument.settings]
kind = "json"
shape = {{ type = "object", fields = {{ depth = {{ type = "integer", min = 0, max = 9 }} }} }}
default = {{ depth = 4 }}
[ritual.argument.free]
kind = "json"
default = [1, "x"]
[ritual.summon.a]
command = ["sh", "-c", '''test "$WORD" = w && test "$DEPTH" = 4 && test -f in/project/r.toml && test "$(cat in/settings.json)" = '{{"depth":4}}' && test "$(cat in/depth.json)" = 4 && test "$(cat in/free.json)" = '[1,"x"]'''']
input = [
  {{ from = "invocation.word", env = "WORD" }},
  {{ from = "invocation.settings.depth", env = "DEPTH" }},
  {{ from = "project.capture", target = "/in/project", access = "read" }},
  {{ from = "invocation.settings", target = "/in/settings.json", access = "read" }},
  {{ from = "invocation.settings.depth", target = "/in/depth.json", access = "read" }},
  {{ from = "invocation.free", target = "/in/free.json", access = "read" }},
]
"#
    );
    let (payload, sound) = awaken(project.path(), &text).expect("the run executes");
    assert_eq!(attempted(&payload, "a"), ["resolved"]);
    assert!(sound);
    let set = input_set(project.path(), "a");
    assert_eq!(
        set.admission(),
        Some(vec![AdmittedInput::Given; 6].as_slice())
    );
    assert_eq!(
        set.inputs().len(),
        1,
        "project.capture is an ordinary Capture value"
    );
    assert_eq!(set.typed_deliveries().len(), 5);
    let (resumed, _) = resume(project.path()).expect("the run is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
}

#[test]
fn slots_reach_environment_collection_and_field_deliveries() {
    let project = project();
    let text = format!(
        r#"{HEADER}
[ritual.summon.a]
command = ["sh", "-c", '''printf '{{"k":3,"name":"x"}}' > out/n.json && printf '[1,2]' ''']
binding = [{{ kind = "create", path = "/out/" }}]
slots.n = {{ path = "/out/n.json", kind = "json", shape = {{ type = "object", fields = {{ k = {{ type = "integer", min = 0, max = 9 }}, name = {{ type = "string", max_bytes = 8 }} }} }} }}
slots.c = {{ stream = "stdout", limit = "1MiB", kind = "collection" }}
[ritual.summon.b]
command = ["sh", "-c", '''test "$K" = 3 && test "$NAME" = x && test "$(cat in/n.json)" = '{{"k":3,"name":"x"}}' && test "$(cat in/c.json)" = '[1,2]' && test "$(cat in/name.json)" = '"x"' ''']
input = [
  {{ from = "a.n.k", env = "K" }},
  {{ from = "a.n.name", env = "NAME" }},
  {{ from = "a.n", target = "/in/n.json", access = "read" }},
  {{ from = "a.c", target = "/in/c.json", access = "read" }},
  {{ from = "a.n.name", target = "/in/name.json", access = "read" }},
]
"#
    );
    let (payload, _) = awaken(project.path(), &text).expect("the run executes");
    assert_eq!(attempted(&payload, "b"), ["resolved"]);
    let set = input_set(project.path(), "b");
    let pins = set.admission().unwrap();
    assert_eq!(pins.len(), 5);
    assert!(
        pins.iter()
            .all(|pin| matches!(pin, AdmittedInput::Value { fact, .. } if fact.kind() == RecordKind::Activation))
    );
    resume(project.path()).expect("the run is settled");
}

#[test]
fn disposition_reads_deliver_each_settled_result() {
    let project = project();
    let text = format!(
        r#"{HEADER}
[ritual.summon.a]
command = ["true"]
outcomes.ok = {{ exit = 0 }}
[ritual.summon.f]
command = ["false"]
after = ["a"]
[ritual.summon.one]
command = ["true"]
after = ["a"]
outcomes.pass = {{ exit = 0 }}
[ritual.group.g]
members = ["one"]
outcomes.ok = {{ all = "pass" }}
[ritual.summon.reader]
command = ["sh", "-c", '''test "$(cat in/a.json)" = '{{"detail":null,"disposition":"resolved","outcomes":["ok"],"schema":1}}' && test "$(cat in/f.json)" = '{{"detail":{{"code":"nonzero_exit","terminal_evidence":{{"exit_code":1}}}},"disposition":"execution_failed","outcomes":null,"schema":1}}' && test "$(cat in/g.json)" = '{{"n":1,"outcomes":["ok"],"schema":1}}' && test "$(cat in/fd.json)" = '"execution_failed"' ''']
input = [
  {{ from = "a.disposition", target = "/in/a.json", access = "read" }},
  {{ from = "f.disposition", target = "/in/f.json", access = "read" }},
  {{ from = "g.disposition", target = "/in/g.json", access = "read" }},
  {{ from = "f.disposition.disposition", target = "/in/fd.json", access = "read" }},
]
"#
    );
    let (payload, _) = awaken(project.path(), &text).expect("the run executes");
    assert_eq!(attempted(&payload, "reader"), ["resolved"]);
    let set = input_set(project.path(), "reader");
    let facts: Vec<RecordKind> = set
        .admission()
        .unwrap()
        .iter()
        .map(|pin| match pin {
            AdmittedInput::Value { fact, .. } => fact.kind(),
            other => panic!("a disposition read pins its fact: {other:?}"),
        })
        .collect();
    assert_eq!(
        facts,
        [
            RecordKind::Activation,
            RecordKind::Activation,
            RecordKind::GroupResult,
            RecordKind::Activation
        ]
    );
    let provenance: Vec<RecordKind> = set
        .typed_deliveries()
        .iter()
        .map(|delivery| delivery.record().kind())
        .collect();
    for kind in [
        RecordKind::ActivationResolution,
        RecordKind::TerminalDisposition,
        RecordKind::GroupResult,
    ] {
        assert!(provenance.contains(&kind), "{kind:?} in {provenance:?}");
    }
    let (resumed, _) = resume(project.path()).expect("the run is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

#[test]
fn stdin_delivers_one_file_slot_pinned_after_the_inputs() {
    let project = project();
    let text = format!(
        r#"{HEADER}
[ritual.summon.a]
command = ["sh", "-c", "printf 1 > out/f"]
binding = [{{ kind = "create", path = "/out/" }}]
slots.f = {{ path = "/out/f", kind = "file" }}
[ritual.summon.b]
command = ["sh", "-c", '''test "$(cat)" = 1 && test "$(cat in/f)" = 1''']
input = [{{ from = "a.f", target = "/in/f", access = "read" }}]
stdin = {{ from = "a.f" }}
"#
    );
    let (payload, _) = awaken(project.path(), &text).expect("the run executes");
    assert_eq!(attempted(&payload, "b"), ["resolved"]);
    let set = input_set(project.path(), "b");
    assert_eq!(set.admission().unwrap().len(), 2, "the input, then stdin");
    assert!(set.stdin().is_some());
    resume(project.path()).expect("the run is settled");
}

const TWO_LOOPS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "two-loops"
entries = ["outer"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.outer]
command = ["true"]
max_visits = { from = "invocation.rounds" }
again = { producer = "close", outcome = "again" }
[ritual.summon.inner]
command = ["sh", "-c", "printf '%s/%s\\n' \"$OUTER\" \"$INNER\" >> \"$LOG\" && exit 75"]
when = { producer = "outer", disposition = "resolved" }
max_visits = { from = "invocation.rounds" }
again = { producer = "inner", outcome = "retry" }
input = [
  { from = "inner.iteration.number", env = "INNER" },
  { from = "outer.iteration.number", env = "OUTER" },
  { from = "invocation.log", env = "LOG" },
]
outcomes.retry = { exit = 75 }
outcomes.ok = { exit = 0 }
[ritual.summon.close]
command = ["true"]
when = { exhausted = "inner" }
outcomes.again = { exit = 0 }
outcomes.done = { exit = 1 }
[ritual.argument.log]
kind = "json"
shape = { type = "string", max_bytes = 4096 }
"#
);

#[test]
fn visit_values_of_two_loops_reach_one_summon() {
    let project = project();
    let log = project.path().join("visits.log");
    let text = TWO_LOOPS.replace(
        "shape = { type = \"string\", max_bytes = 4096 }",
        &format!(
            "shape = {{ type = \"string\", max_bytes = 4096 }}\ndefault = {:?}",
            log.display().to_string()
        ),
    );
    let (payload, _) = awaken(project.path(), &text).expect("the nested loops run");
    assert_eq!(attempted(&payload, "inner").len(), 4);
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "1/1\n1/2\n2/1\n2/2\n",
        "each inner visit sees its own and its outer visit's ordinal"
    );
    let numbers: Vec<Vec<u32>> = input_sets(project.path(), "inner")
        .iter()
        .map(|set| {
            set.admission()
                .unwrap()
                .iter()
                .filter_map(|pin| match pin {
                    AdmittedInput::VisitNumber { number, .. } => Some(*number),
                    _ => None,
                })
                .collect()
        })
        .collect();
    assert_eq!(numbers.len(), 4);
    assert!(numbers.iter().all(|pair| pair.len() == 2));
    resume(project.path()).expect("the nested loops are settled");
}

#[test]
fn an_undeliverable_value_stops_the_run_and_leaves_unfinished_work_unresumable() {
    let project = project();
    let text = format!(
        r#"{HEADER}
[ritual.summon.a]
command = ["sh", "-c", '''printf %s '"a\u0000b"' > out/s.json''']
binding = [{{ kind = "create", path = "/out/" }}]
slots.s = {{ path = "/out/s.json", kind = "json", shape = {{ type = "string", max_bytes = 8 }} }}
[ritual.summon.b]
command = ["true"]
input = [{{ from = "a.s", env = "S" }}]
"#
    );
    let error = awaken(project.path(), &text).unwrap_err();
    assert_eq!(error.location(), "ritual.summon.b", "{error:?}");
    assert!(message(&error).contains("NUL"), "{error:?}");
    // Resume reaches the same refusal from the recorded facts: the pinned
    // plan admits `b` again, and its value is still undeliverable.
    let error = resume(project.path()).unwrap_err();
    assert_eq!(error.location(), "ritual.summon.b", "{error:?}");
    assert!(message(&error).contains("NUL"), "{error:?}");
}
