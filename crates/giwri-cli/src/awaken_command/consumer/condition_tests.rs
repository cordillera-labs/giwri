//! Loop state, retained evidence, and value, detail and attempt conditions,
//! run through a real `awaken --unsandboxed --unlinked` and reopened cold.

use super::super::tests::project;
use super::delivery_tests::{input_set, input_sets};
use super::tests::{attempted, awaken, leaves, message, resume};
use giwri_domain::RecordKind;
use giwri_engine::consumer_admission::InputResolution;
use giwri_engine::{AdmissionRecord, AdmittedCondition, AdmittedInput};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use std::path::Path;
use std::sync::Arc;

/// The §2.2 review loop, with every script a shell line. `decide` answers
/// `revise` on the rounds `__REVISE__` matches, and `done` otherwise; each
/// `fold` adds one to the plan's version.
const REVIEW: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "review-loop"
entries = ["prepare"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = __ROUNDS__
[ritual.summon.prepare]
command = ["sh", "-c", "test -f in/project/r.toml && mkdir -p out/plan && printf 0 > out/plan/v"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }
[ritual.summon.review]
command = ["sh", "-c", "test \"$(cat in/plan/v)\" = \"$((ROUND - 1))\" && printf '%s' \"$ROUND\" > out/notes.json"]
max_visits = { from = "invocation.max_rounds" }
again = { producer = "decide", outcome = "revise" }
state.plan = { kind = "tree", initial = "prepare.plan", previous = "fold.plan" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.json", kind = "file" }
[ritual.summon.summarize]
command = ["sh", "-c", "cp in/notes.json out/summary.json"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.summary = { path = "/out/summary.json", kind = "file" }
[ritual.summon.check]
command = ["sh", "-c", "cp in/notes.json out/findings.json"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.findings = { path = "/out/findings.json", kind = "file" }
[ritual.summon.decide]
command = ["sh", "-c", "case \"$ROUND\" in __REVISE__) v=revise ;; *) v=done ;; esac; printf '{\"verdict\":\"%s\"}' \"$v\" > out/assessment.json"]
input = [
  { from = "summarize.summary", target = "/in/summary.json", access = "read" },
  { from = "check.findings", target = "/in/findings.json", access = "read" },
  { from = "review.iteration.number", env = "ROUND" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.assessment = { path = "/out/assessment.json", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
outcomes.revise = { value = "assessment.verdict", eq = "revise" }
outcomes.done = { value = "assessment.verdict", eq = "done" }
[ritual.summon.fold]
command = ["sh", "-c", "mkdir -p out/plan && printf '%s' \"$(($(cat in/plan/v) + 1))\" > out/plan/v"]
when = { producer = "decide", outcome = "revise" }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.plan = { path = "/out/plan", kind = "tree" }
[ritual.summon.report]
command = ["sh", "-c", "test \"$(cat in/plan/v)\" = __FINAL__ && grep -q __VERDICT__ in/assessment.json"]
when = { any = [{ producer = "decide", outcome = "done" }, { exhausted = "review" }] }
input = [
  { from = "review.state.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
"#
);

pub(super) fn review(rounds: &str, revise: &str, last: &str, verdict: &str) -> String {
    REVIEW
        .replace("__ROUNDS__", rounds)
        .replace("__REVISE__", revise)
        .replace("__FINAL__", last)
        .replace("__VERDICT__", verdict)
}

/// Each visit's recorded state pin: the position after the authored inputs.
fn state_pins(root: &Path) -> Vec<AdmittedInput> {
    let mut pins: Vec<AdmittedInput> = input_sets(root, "review")
        .iter()
        .map(|set| {
            let pins = set.admission().unwrap();
            assert_eq!(pins.len(), 3, "two inputs, then the one state");
            assert_eq!(pins[0], pins[2], "the entry reads the state it selected");
            pins[2].clone()
        })
        .collect();
    pins.sort_by_key(|pin| matches!(pin, AdmittedInput::Value { resolution, .. } if *resolution == InputResolution::PreviousVisit));
    pins
}

#[test]
fn the_review_loop_carries_its_plan_through_state_and_resumes_settled() {
    let project = project();
    let text = review("3", "1", "1", "done");
    let (payload, sound) = awaken(project.path(), &text).expect("the review loop runs");
    assert_eq!(attempted(&payload, "review"), ["resolved"; 2]);
    assert_eq!(attempted(&payload, "fold"), ["resolved"]);
    assert_eq!(attempted(&payload, "report"), ["resolved"]);
    assert!(sound, "{payload:?}");
    let pins = state_pins(project.path());
    assert!(
        matches!(
            pins[0],
            AdmittedInput::Value {
                resolution: InputResolution::EnclosingScope,
                ..
            }
        ),
        "round 1 receives prepare.plan: {pins:?}"
    );
    assert!(
        matches!(
            pins[1],
            AdmittedInput::Value {
                resolution: InputResolution::PreviousVisit,
                ..
            }
        ),
        "round 2 receives round 1's fold.plan: {pins:?}"
    );
    let (resumed, _) = resume(project.path()).expect("the loop is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(leaves(&resumed), leaves(&payload));
}

#[test]
fn an_exhausted_review_loop_skips_fold_and_reports_the_final_plan() {
    let project = project();
    let text = review("2", "*", "1", "revise");
    let (payload, _) = awaken(project.path(), &text).expect("the loop exhausts");
    assert_eq!(attempted(&payload, "review"), ["resolved"; 2]);
    assert_eq!(
        attempted(&payload, "fold"),
        ["resolved"],
        "fold is continuation-only, so the exhausted visit does not run it"
    );
    assert_eq!(attempted(&payload, "report"), ["resolved"]);
    let (resumed, _) = resume(project.path()).expect("the exhausted loop is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
}

/// §2.1's repair, with detail tests and retained evidence: `b` fails as
/// `__B__` says, and `c` repairs a missing slot or exit 3.
const REPAIR: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "repair"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["sh", "-c", "mkdir -p out/context && printf ctx > out/context/c"]
binding = [{ kind = "create", path = "/out/" }]
slots.context = { path = "/out/context", kind = "tree" }
[ritual.summon.b]
command = ["sh", "-c", "__B__"]
input = [{ from = "a.context", target = "/in/context", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.file = { path = "/out/file", kind = "file" }
slots.j = { path = "/out/j.json", kind = "json" }
slots.t = { path = "/out/t", kind = "tree" }
[ritual.summon.d]
command = ["true"]
input = [{ from = "b.file", target = "/in/file", access = "read" }]
[ritual.summon.c]
command = ["sh", "-c", "test -f in/context/c && grep -q __DETAIL__ in/b.json && __EVIDENCE__"]
when = { any = [
  { producer = "b", disposition = "contract_failed", detail = { code = "slot_missing", slot = "file" } },
  { producer = "b", disposition = "execution_failed", detail = { code = "nonzero_exit", exit_code = 3 } },
] }
input = [
  { from = "a.context", target = "/in/context", access = "read" },
  { from = "b.disposition", target = "/in/b.json", access = "read" },
  { evidence-from = "b.file", target = "/in/file", access = "read", optional = true },
  { evidence-from = "b.j", target = "/in/j.json", access = "read", optional = true },
  { evidence-from = "b.t", target = "/in/t", access = "read", optional = true },
]
"#
);

fn decisions(root: &Path, consumer: &str) -> Vec<AdmissionRecord> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(RecordKind::AdmissionDecision))
        .unwrap()
        .into_iter()
        .map(|entry| AdmissionRecord::decode(&content.load(&entry.digest()).unwrap()).unwrap())
        .filter(|decision| decision.key().consumer().as_str() == consumer)
        .collect()
}

#[test]
fn a_repair_reads_the_failure_detail_and_its_retained_evidence() {
    for (b, detail, evidence, repaired) in [
        (
            "true",
            "slot_missing",
            "test ! -e in/file && test ! -e in/t",
            true,
        ),
        (
            "printf x > out/file && printf 1 > out/j.json && mkdir out/t && exit 3",
            "nonzero_exit",
            "test \\\"$(cat in/file)\\\" = x && test \\\"$(cat in/j.json)\\\" = 1 && test -d in/t",
            true,
        ),
        ("exit 4", "nonzero_exit", "true", false),
    ] {
        let project = project();
        let text = REPAIR
            .replace("__B__", b)
            .replace("__DETAIL__", detail)
            .replace("__EVIDENCE__", evidence);
        let (payload, _) = awaken(project.path(), &text).expect("the repair runs");
        assert_eq!(attempted(&payload, "d"), Vec::<String>::new(), "{b}");
        if !repaired {
            assert_eq!(attempted(&payload, "c"), Vec::<String>::new(), "{b}");
            assert_eq!(leaves(&payload), (0, 1, 0), "{b}");
            resume(project.path()).expect("the unhandled failure is settled");
            continue;
        }
        assert_eq!(attempted(&payload, "c"), ["resolved"], "{b}");
        let [decision] = decisions(project.path(), "c").try_into().unwrap();
        assert!(matches!(
            decision.alternative(),
            [AdmittedCondition::Observed(_)]
        ));
        assert!(decision.evidence()[0].waking_result().is_some());
        let set = input_set(project.path(), "c");
        let absent = set
            .admission()
            .unwrap()
            .iter()
            .filter(|pin| matches!(pin, AdmittedInput::Absent { .. }))
            .count();
        assert_eq!(absent, if detail == "slot_missing" { 3 } else { 0 }, "{b}");
        let (resumed, _) = resume(project.path()).expect("the repair is settled");
        assert!(resumed.resume.as_ref().unwrap().no_work);
    }
}

#[test]
fn value_and_attempt_conditions_admit_on_the_settled_result() {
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
[ritual.summon.no]
command = ["true"]
when = { value = "a.v.ok", eq = false }
[ritual.summon.g]
command = ["sh", "-c", "exit 2"]
after = ["a"]
[ritual.summon.two]
command = ["true"]
when = { producer = "g", disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } }
[ritual.summon.three]
command = ["true"]
when = { producer = "g", disposition = "execution_failed", attempt = { kind = "exited", exit_code = 3 } }
"#
    );
    let (payload, _) = awaken(project.path(), text).expect("the run executes");
    assert_eq!(attempted(&payload, "yes"), ["resolved"]);
    assert_eq!(attempted(&payload, "no"), Vec::<String>::new());
    assert_eq!(attempted(&payload, "two"), ["resolved"]);
    assert_eq!(attempted(&payload, "three"), Vec::<String>::new());
    let [yes] = decisions(project.path(), "yes").try_into().unwrap();
    assert!(
        yes.evidence()[0].waking_result().is_none(),
        "a value test reads the resolution"
    );
    let (resumed, _) = resume(project.path()).expect("the run is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
}

#[test]
fn a_state_seeded_by_an_invocation_value_is_given_then_previous() {
    let project = project();
    let text = concat!(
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
    let (payload, _) = awaken(project.path(), text).expect("the seeded loop runs");
    assert_eq!(attempted(&payload, "a"), ["resolved"; 2]);
    let mut states: Vec<AdmittedInput> = input_sets(project.path(), "a")
        .iter()
        .map(|set| set.admission().unwrap()[2].clone())
        .collect();
    states.sort_by_key(|pin| matches!(pin, AdmittedInput::Value { .. }));
    assert_eq!(
        states[0],
        AdmittedInput::Given,
        "visit 1 is seeded by the invocation"
    );
    assert!(matches!(
        states[1],
        AdmittedInput::Value {
            resolution: InputResolution::PreviousVisit,
            ..
        }
    ));
    assert_ne!(attempted(&payload, "m"), Vec::<String>::new());
    let (resumed, _) = resume(project.path()).expect("the seeded loop is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
}

#[test]
fn a_cold_resume_refuses_a_lost_value_a_condition_read() {
    let project = project();
    let text = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "lost"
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
"#
    );
    awaken(project.path(), text).expect("the run executes");
    let digests: Vec<_> = {
        let content = Arc::new(ContentStore::new(
            LocalObjectStore::open_existing(project.path())
                .unwrap()
                .unwrap(),
        ));
        let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
        registry
            .enumerate(Some(RecordKind::ActivationResolution))
            .unwrap()
            .into_iter()
            .flat_map(|entry| {
                giwri_engine::recorded_slot_values(&content.load(&entry.digest()).unwrap()).unwrap()
            })
            .filter(|(slot, _)| slot.as_str() == "v")
            .map(|(_, digest)| digest)
            .collect()
    };
    let [digest] = digests.try_into().unwrap();
    let object = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store/objects")
        .join(giwri_store::physical_identity(&digest).as_str());
    std::fs::remove_file(&object).expect("the value's object exists");
    let error = resume(project.path()).expect_err("the value the condition read is gone");
    assert!(
        message(&error).contains("no preserved value is stored"),
        "{error:?}"
    );
}
