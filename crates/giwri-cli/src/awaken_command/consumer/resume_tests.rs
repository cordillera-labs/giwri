//! Resuming unfinished 0.6 work, entry selection and history association,
//! each through real `invoke` and `resume` runs. A run is interrupted
//! deterministically: a payload creates a marker, and from then on every
//! registry transaction of that run is refused, so the run stops with the
//! payload's Waking recorded and its result not — an in-flight Waking, as a
//! crash leaves it — and with every Activation queued behind it admitted
//! but never launched.

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::super::{AwakenPayload, default_workspace_root, unlinked_association_answer};
use super::explain_tests::graph_instance;
use super::tests::{
    CrashOnceMarked, attempted, awaken, awaken_with, leaves, message, resume,
    resume_with_scratch_policy,
};
use crate::cli_error::GiwriError;
use crate::history_association::{AssociationAnswer, AssociationQuestion, AssociationRequest};
use giwri_domain::{ExecutionContinuationId, RecordId, RecordKind};
use giwri_store::{
    ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore, RecordRegistry,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Every recorded body of `kind`.
pub(super) fn bodies(root: &Path, kind: RecordKind) -> Vec<Vec<u8>> {
    let Some(objects) = LocalObjectStore::open_existing(root).unwrap() else {
        return Vec::new();
    };
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(kind))
        .unwrap()
        .iter()
        .map(|entry| content.load(&entry.digest()).unwrap())
        .collect()
}

/// Run `text` until a payload creates `marker`, then refuse every
/// registry transaction: the run stops there.
pub(super) fn interrupted(root: &Path, text: &str, marker: &Path, entry: &[String]) {
    interrupted_with(root, text, marker, entry, AssociationRequest::Unlinked, 1);
}

/// [`interrupted`], answering the history-association question with
/// `association`, with `max_in_flight` workers.
pub(super) fn interrupted_with(
    root: &Path,
    text: &str,
    marker: &Path,
    entry: &[String],
    association: AssociationRequest,
    max_in_flight: usize,
) {
    let path = write_ritual(root, text);
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let crashed = super::super::run_observed_with_local_config(
        &held(root),
        &path,
        entry,
        &[],
        true,
        &[],
        DurabilityObservation::by(Arc::new(CrashOnceMarked {
            marker: marker.to_path_buf(),
        })),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        association,
        &mut choose,
        max_in_flight,
        false,
    );
    assert!(marker.exists(), "the payload reached the cut: {crashed:?}");
    assert!(crashed.is_err(), "the cut stops the run");
}

/// Resume one continuation.
pub(super) fn resume_at(
    root: &Path,
    continuation: ExecutionContinuationId,
) -> Result<(AwakenPayload, bool), GiwriError> {
    super::super::resume::run_resume_anchored_impl_with_observation(
        &held(root),
        continuation,
        &[],
        &mut Vec::new(),
        DurabilityObservation::unobserved(),
    )
}

/// The child continuation a resume admitted.
pub(super) fn child_of(payload: &AwakenPayload) -> ExecutionContinuationId {
    let child: RecordId = payload
        .resume
        .as_ref()
        .and_then(|resume| resume.child.as_ref())
        .expect("the resume admitted a child")
        .parse()
        .unwrap();
    ExecutionContinuationId::from_uuid(child.as_uuid()).unwrap()
}

/// Each recorded Waking of `summon`, as (ordinal, previous attempt).
pub(super) fn attempts_of(root: &Path, summon: &str) -> Vec<(u32, Option<giwri_domain::WakingId>)> {
    let mut found: Vec<_> = bodies(root, RecordKind::Waking)
        .iter()
        .map(|bytes| giwri_engine::Waking::decode(bytes).unwrap())
        .filter(|waking| waking.summon().as_str() == summon)
        .map(|waking| {
            (
                waking.coordinates().ordinal(),
                waking.coordinates().previous(),
            )
        })
        .collect();
    found.sort_by_key(|(ordinal, _)| *ordinal);
    found
}

/// Two independent consumers of one producer, then a join of both. With one
/// Activation in flight, `first` runs while `second` waits admitted.
pub(super) const FRONTIER: &str = concat!(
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
command = ["sh", "-c", ": > '__MARKER__'; test \"$(cat in/value)\" = seed && printf one > out/value"]
__POLICY__
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.second]
command = ["sh", "-c", "test \"$(cat in/value)\" = seed && printf __SECOND__ > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.join]
command = ["sh", "-c", "test \"$(cat in/one)\" = one && test \"$(cat in/two)\" = two"]
input = [
  { from = "first.value", target = "/in/one", access = "read" },
  { from = "second.value", target = "/in/two", access = "read" },
]
"#
);

pub(super) fn frontier(marker: &Path, policy: &str) -> String {
    FRONTIER
        .replace("__MARKER__", &marker.display().to_string())
        .replace("__POLICY__", policy)
        .replace("__SECOND__", "two")
}

/// The interrupted run left `seed` settled, `first` ambiguous (its Waking
/// recorded, its result not) and `second` admitted but never launched.
/// Resume relaunches exactly those two — `first` fenced after its
/// ambiguous attempt, under its default `safe` policy — admits `join`, and
/// never touches `seed`; it runs the pinned Ritual, not the edited file;
/// and resuming its child again is no work.
#[test]
fn resume_continues_exactly_the_unsettled_frontier_once() {
    let project = project();
    let marker = project.path().join("first-ran");
    let text = frontier(&marker, "");
    interrupted(project.path(), &text, &marker, &[]);
    assert_eq!(attempts_of(project.path(), "first").len(), 1);
    assert_eq!(attempts_of(project.path(), "second").len(), 0);

    // The file on disk is not what resumes: the pinned DefinitionText is.
    write_ritual(project.path(), &text.replace("printf two", "printf other"));
    let (resumed, sound) = resume_with_scratch_policy(project.path(), true)
        .expect("the frontier resumes with scratch retention enabled");
    assert!(sound, "{resumed:?}");
    assert_eq!(
        resumed.graph_instance,
        graph_instance(project.path()),
        "a resume names the GraphInstance of the run it continues"
    );
    assert_eq!(attempted(&resumed, "seed").len(), 0, "settled work stays");
    assert_eq!(attempted(&resumed, "first"), ["resolved"]);
    assert_eq!(attempted(&resumed, "second"), ["resolved"]);
    assert_eq!(attempted(&resumed, "join"), ["resolved"]);
    assert_eq!(leaves(&resumed), (1, 0, 0));
    assert!(!resumed.resume.as_ref().unwrap().no_work);

    let first = attempts_of(project.path(), "first");
    assert_eq!(first.len(), 2);
    assert_eq!(first[1].0, 1, "the relaunch follows the fenced attempt");
    assert!(first[1].1.is_some());
    assert_eq!(attempts_of(project.path(), "second"), [(0, None)]);
    assert_eq!(
        bodies(project.path(), RecordKind::AdmissionDecision).len(),
        4,
        "nothing admitted before the cut is admitted again"
    );

    let continuations = bodies(project.path(), RecordKind::ExecutionContinuation).len();
    let (again, _) = resume_at(project.path(), child_of(&resumed)).expect("the child is settled");
    assert!(again.resume.as_ref().unwrap().no_work);
    assert_eq!(again.visits.len(), 0);
    assert_eq!(leaves(&again), (1, 0, 0));
    assert_eq!(
        bodies(project.path(), RecordKind::ExecutionContinuation).len(),
        continuations,
        "a settled resume admits no child"
    );
}

/// An `unsafe` Waking that may have run is never relaunched: the resume
/// is refused before any child continuation exists.
#[test]
fn an_unsafe_ambiguous_waking_holds_the_branch() {
    let project = project();
    let marker = project.path().join("first-ran");
    interrupted(
        project.path(),
        &frontier(&marker, "ambiguous_retry = \"unsafe\""),
        &marker,
        &[],
    );
    let error = resume(project.path()).expect_err("the ambiguity holds the branch");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        message(&error).contains("no child continuation was admitted"),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("so start a new one; if running 'first' twice is safe, declare ambiguous_retry = \"safe\" on it before that"),
        "{error:?}"
    );
    assert!(!error.to_string().contains("no entry ran"), "{error:?}");
    assert_eq!(
        bodies(project.path(), RecordKind::ExecutionContinuation).len(),
        1
    );
    assert_eq!(attempts_of(project.path(), "first").len(), 1);
    assert_eq!(attempts_of(project.path(), "second").len(), 0);
}

/// An outer loop of two visits, each running an inner loop of two visits
/// and closing on the inner exhaustion. `__CRASH__` names the one
/// (outer, inner) visit pair — or the outer visit, for `close` — whose
/// payload makes the cut.
pub(super) const NESTED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "nested"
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
command = ["sh", "-c", "__INNER__ exit 75"]
when = { producer = "outer", disposition = "resolved" }
max_visits = { from = "invocation.rounds" }
again = { producer = "inner", outcome = "retry" }
input = [
  { from = "outer.iteration.number", env = "OUTER" },
  { from = "inner.iteration.number", env = "INNER" },
]
outcomes.retry = { exit = 75 }
outcomes.ok = { exit = 0 }
[ritual.summon.close]
command = ["sh", "-c", "__CLOSE__ exit 0"]
when = { exhausted = "inner" }
input = [{ from = "outer.iteration.number", env = "OUTER" }]
outcomes.again = { exit = 0 }
outcomes.done = { exit = 1 }
"#
);

/// Each recorded inner visit, as (its parent outer visit's ordinal, its
/// own ordinal).
fn inner_visits(root: &Path) -> Vec<(u32, u32)> {
    let visits: Vec<giwri_engine::LoopVisitRecord> = bodies(root, RecordKind::LoopVisit)
        .iter()
        .map(|bytes| giwri_engine::LoopVisitRecord::decode(bytes).unwrap())
        .collect();
    let mut found: Vec<(u32, u32)> = visits
        .iter()
        .filter(|visit| visit.cycle_entry().as_str() == "inner")
        .map(|visit| {
            let giwri_engine::LoopVisitParent::Visit(parent) = visit.parent() else {
                panic!("an inner visit names its outer visit");
            };
            let parent = visits.iter().find(|outer| outer.id() == parent).unwrap();
            (parent.ordinal(), visit.ordinal())
        })
        .collect();
    found.sort_unstable();
    found
}

/// Inner loops restart at visit 1 in each outer visit from the recorded
/// history: whether the cut lands in `close` at the end of outer visit 1
/// (so outer visit 2 and its whole inner loop start after the resume), or
/// in inner visit 1 of outer visit 2 (so the resume continues that inner
/// loop), the resumed run reaches exactly the uninterrupted run's visits
/// and leaves.
#[test]
fn nested_loops_restart_per_parent_visit_from_recorded_history() {
    let reference = project();
    let unbroken = NESTED.replace("__INNER__", "").replace("__CLOSE__", "");
    let (whole, _) = awaken(reference.path(), &unbroken).expect("the nested loops run");
    assert_eq!(
        inner_visits(reference.path()),
        [(1, 1), (1, 2), (2, 1), (2, 2)]
    );

    for (inner, close, expected) in [
        (
            "",
            r#"[ \"$OUTER\" = 1 ] && : > '__MARKER__';"#,
            [("outer", 1), ("inner", 2), ("close", 2)],
        ),
        (
            r#"[ \"$OUTER\" = 2 ] && [ \"$INNER\" = 1 ] && : > '__MARKER__';"#,
            "",
            [("outer", 0), ("inner", 2), ("close", 1)],
        ),
    ] {
        let project = project();
        let marker = project.path().join("cut");
        let text = NESTED
            .replace("__INNER__", inner)
            .replace("__CLOSE__", close)
            .replace("__MARKER__", &marker.display().to_string());
        interrupted(project.path(), &text, &marker, &[]);
        let (resumed, _) = resume(project.path()).expect("the nested loops resume");
        for (summon, count) in expected {
            assert_eq!(
                attempted(&resumed, summon).len(),
                count,
                "{summon}: {close}{inner}"
            );
        }
        assert_eq!(leaves(&resumed), leaves(&whole));
        assert_eq!(inner_visits(project.path()), inner_visits(reference.path()));
    }
}

/// Two entries: `a` (which makes the cut) and `b`; `c` follows `a`.
const ENTRIES: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "entries"
entries = ["a", "b"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["sh", "-c", ": > '__MARKER__'"]
[ritual.summon.b]
command = ["true"]
[ritual.summon.c]
command = ["true"]
when = { producer = "a", disposition = "resolved" }
"#
);

/// With two entries the invocation must select; it may name only declared
/// entries, each a valid name; an unselected entry, and what waits on it,
/// is never admitted — on resume too, which honours the pinned selection.
#[test]
fn entry_selection_is_required_honoured_and_pinned_across_resume() {
    let project = project();
    let marker = project.path().join("a-ran");
    let text = ENTRIES.replace("__MARKER__", &marker.display().to_string());
    let select = |entry: &[&str]| {
        awaken_with(
            project.path(),
            &text,
            &entry.iter().map(ToString::to_string).collect::<Vec<_>>(),
            &[],
            AssociationRequest::Unlinked,
        )
        .unwrap_err()
    };
    for (entry, code) in [
        (&[][..], "no_entry_selected"),
        (&["z"][..], "undeclared_entry"),
        (&["not a name"][..], "invalid_entry_name"),
    ] {
        let error = select(entry);
        assert_eq!(
            crate::error_code::code(&error),
            code,
            "{entry:?}: {error:?}"
        );
    }
    assert_eq!(
        bodies(project.path(), RecordKind::GraphInstance).len(),
        0,
        "a refused selection admits nothing"
    );

    let (payload, _) = awaken_with(
        project.path(),
        &text,
        &["b".to_owned()],
        &[],
        AssociationRequest::Unlinked,
    )
    .expect("one selected entry runs");
    assert_eq!(payload.entries, ["b"]);
    assert_eq!(attempted(&payload, "b"), ["resolved"]);
    assert_eq!(attempted(&payload, "a").len(), 0, "a was not selected");
    assert_eq!(attempted(&payload, "c").len(), 0);
    assert!(!marker.exists());
    let (resumed, _) = resume(project.path()).expect("the selection is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(resumed.entries, ["b"]);

    let other = super::super::tests::project();
    let marker = other.path().join("a-ran");
    let text = ENTRIES.replace("__MARKER__", &marker.display().to_string());
    interrupted(other.path(), &text, &marker, &["a".to_owned()]);
    let (resumed, sound) = resume(other.path()).expect("the selected entry resumes");
    assert!(sound);
    assert_eq!(resumed.entries, ["a"]);
    assert_eq!(attempted(&resumed, "a"), ["resolved"]);
    assert_eq!(attempted(&resumed, "c"), ["resolved"]);
    assert_eq!(attempted(&resumed, "b").len(), 0, "b was not selected");
    let configuration = giwri_engine::GraphInstanceRecord::decode(
        &bodies(other.path(), RecordKind::GraphInstance)[0],
    )
    .unwrap()
    .effective_configuration();
    let objects = LocalObjectStore::open_existing(other.path())
        .unwrap()
        .unwrap();
    let effective = giwri_engine::EffectiveConfigurationSnapshot::decode(
        &ContentStore::new(objects).load(&configuration).unwrap(),
    )
    .unwrap();
    assert_eq!(
        effective.selection_source(),
        giwri_engine::EntrySelectionSource::Explicit
    );
}

/// `invoke` with an explicit chooser for the association question.
pub(super) fn awaken_choosing(
    root: &Path,
    text: &str,
    request: AssociationRequest,
    choose: &mut dyn FnMut(&AssociationQuestion) -> Result<AssociationAnswer, String>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let path: PathBuf = write_ritual(root, text);
    super::super::run_observed_with_local_config(
        &held(root),
        &path,
        &[],
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        &mut Vec::new(),
        &crate::local_config::LocalConfigSearch::of_this_process(),
        request,
        choose,
        1,
        false,
    )
}

/// A run answers the association question before anything is captured: with no bound history the automatic request asks,
/// a cancelled answer admits nothing, an explicit revision is refused, and
/// an unlinked answer runs and records no revision.
#[test]
fn history_association_is_resolved_before_capture_and_recorded() {
    const ONE: &str = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"one\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
    );
    let project = project();
    let mut asked = Vec::new();
    let error = awaken_choosing(
        project.path(),
        ONE,
        AssociationRequest::Automatic,
        &mut |question| {
            asked.push(question.clone());
            Ok(AssociationAnswer::Cancel)
        },
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "ritual_revision_association_cancelled"
    );
    assert_eq!(asked, [AssociationQuestion::NoBinding]);
    let revision = RecordId::generate(RecordKind::RitualRevision);
    let error = awaken_choosing(
        project.path(),
        ONE,
        AssociationRequest::Revision(revision),
        &mut unlinked_association_answer,
    )
    .unwrap_err();
    assert!(
        message(&error).contains("no project-bound Grimoire"),
        "{error:?}"
    );
    assert_eq!(bodies(project.path(), RecordKind::Capture).len(), 0);

    let (payload, sound) = awaken_choosing(
        project.path(),
        ONE,
        AssociationRequest::Automatic,
        &mut unlinked_association_answer,
    )
    .expect("an unlinked answer runs");
    assert!(sound);
    assert_eq!(attempted(&payload, "a"), ["resolved"]);
    let instance = giwri_engine::GraphInstanceRecord::decode(
        &bodies(project.path(), RecordKind::GraphInstance)[0],
    )
    .unwrap();
    assert_eq!(instance.ritual_revision(), None);
}

/// `b` and `c` wait admitted behind `a`'s cut with every kind of recorded pin but
/// a producer value: an invocation value, a guard-proven absence and a
/// loop's budget. The resume delivers each from the recorded pins.
const PINS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "pins"
entries = ["k"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.word]
kind = "json"
shape = { type = "string", max_bytes = 8 }
default = "w"
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 2 }
default = 1
[ritual.summon.k]
command = ["sh", "-c", "exit 1"]
outcomes.pick = { exit = 0 }
outcomes.other = { exit = 1 }
[ritual.summon.x]
command = ["sh", "-c", "printf x > out/value"]
when = { producer = "k", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.a]
command = ["sh", "-c", ": > '__MARKER__'"]
when = { producer = "k", disposition = "resolved" }
[ritual.summon.b]
command = ["sh", "-c", "test \"$WORD\" = w && test \"$LIMIT\" = 1"]
when = { producer = "k", disposition = "resolved" }
max_visits = { from = "invocation.limit" }
again = { producer = "b", outcome = "retry" }
input = [
  { from = "invocation.word", env = "WORD" },
  { from = "b.iteration.max_visits", env = "LIMIT" },
]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
[ritual.summon.c]
command = ["sh", "-c", "test ! -e in/x"]
when = { producer = "k", disposition = "resolved" }
input = [
  { from = "x.value", target = "/in/x", access = "read", when = { producer = "k", outcome = "pick" } },
]
"#
);

#[test]
fn a_relaunched_activation_is_delivered_its_recorded_pins() {
    let project = project();
    let marker = project.path().join("a-ran");
    let text = PINS.replace("__MARKER__", &marker.display().to_string());
    interrupted(project.path(), &text, &marker, &[]);
    assert_eq!(
        attempts_of(project.path(), "b").len(),
        0,
        "b waited behind the cut"
    );
    let (resumed, _) = resume(project.path()).expect("the pinned inputs resume");
    assert_eq!(attempted(&resumed, "a"), ["resolved"]);
    assert_eq!(attempted(&resumed, "b"), ["resolved"]);
    assert_eq!(attempted(&resumed, "c"), ["resolved"]);
    assert_eq!(attempted(&resumed, "x").len(), 0);
}

/// `release` waits admitted behind `a`'s cut and never crosses.
pub(super) const HELD_PUBLISH: &str = concat!(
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
[ritual.summon.a]
command = ["sh", "-c", ": > '__MARKER__'"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.release]
publish = { from = "seed.value", destination = "released/value" }
"#
);

/// An admitted Publish with no recorded outcome may have changed the
/// project, so it holds the branch for explicit reconciliation: the resume
/// is refused before any child continuation exists.
#[test]
fn an_unresolved_publish_holds_the_branch() {
    let project = project();
    let marker = project.path().join("a-ran");
    interrupted(
        project.path(),
        &HELD_PUBLISH.replace("__MARKER__", &marker.display().to_string()),
        &marker,
        &[],
    );
    let error = resume(project.path()).expect_err("the Publish holds the branch");
    assert!(
        message(&error).contains("unresolved Publish Activation"),
        "{error:?}"
    );
    assert_eq!(
        bodies(project.path(), RecordKind::ExecutionContinuation).len(),
        1
    );
}

/// A value gate whose verdict depends on whether it has run before: its
/// first attempt says `stop` and creates the marker, which cuts the run
/// before its result is recorded; a relaunch says `go`.
const VALUE_GATE: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "value-gate"
entries = ["gate"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.gate]
command = ["sh", "-c", "if [ -e '__MARKER__' ]; then v=go; else v=stop; fi; printf '{\"decision\":\"%s\"}' \"$v\" > out/verdict.json; : > '__MARKER__'"]
binding = [{ kind = "create", path = "/out/" }]
slots.verdict = { path = "/out/verdict.json", kind = "json", shape = { type = "object", fields = { decision = { type = "enum", values = ["go", "stop"] } } } }
outcomes.go = { value = "verdict.decision", eq = "go" }
outcomes.stop = { value = "verdict.decision", eq = "stop" }
[ritual.summon.on_go]
command = ["true"]
when = { producer = "gate", outcome = "go" }
[ritual.summon.on_stop]
command = ["true"]
when = { producer = "gate", outcome = "stop" }
"#
);

/// An interrupted value gate is relaunched once on `resume` and classified
/// from its own new verdict, never the interrupted attempt's; resuming the
/// settled child does no work.
#[test]
fn an_interrupted_value_gate_is_relaunched_and_classified_from_its_new_verdict() {
    let project = project();
    let marker = project.path().join("gate-ran");
    let text = VALUE_GATE.replace("__MARKER__", &marker.display().to_string());
    interrupted(project.path(), &text, &marker, &[]);
    assert_eq!(attempts_of(project.path(), "gate").len(), 1);

    let (resumed, sound) = resume(project.path()).expect("the gate resumes");
    assert!(sound, "{resumed:?}");
    assert_eq!(attempted(&resumed, "gate"), ["resolved"]);
    assert_eq!(attempted(&resumed, "on_go"), ["resolved"]);
    assert_eq!(attempted(&resumed, "on_stop").len(), 0);
    assert_eq!(attempts_of(project.path(), "gate").len(), 2);
    let selections: Vec<_> = bodies(project.path(), RecordKind::ActivationResolution)
        .iter()
        .map(|bytes| giwri_engine::ActivationResolutionFacts::decode(bytes).unwrap())
        .filter_map(|facts| facts.outcomes().cloned().zip(facts.outcome_selection()))
        .collect();
    assert_eq!(
        selections,
        [(
            std::collections::BTreeSet::from([giwri_grammar::Name::new("go").unwrap()]),
            giwri_engine::OutcomeSelectionEvidence::Value
        )]
    );

    let (again, _) = resume_at(project.path(), child_of(&resumed)).expect("the child is settled");
    assert!(again.resume.as_ref().unwrap().no_work);
    assert_eq!(again.visits.len(), 0);
}
