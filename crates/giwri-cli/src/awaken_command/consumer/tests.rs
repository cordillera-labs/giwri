//! The 0.6 driver run in-process over real Rituals, then reopened cold.

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::super::{AwakenPayload, default_workspace_root, unlinked_association_answer};
use crate::cli_error::GiwriError;
use giwri_domain::{ExecutionContinuationId, RecordKind, WakingId};
use giwri_engine::{CleanupOutcome, ExecutionContinuationRecord};
use giwri_store::{
    ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore, RecordRegistry,
    RecordTransaction,
};
use std::path::Path;
use std::sync::Arc;

#[test]
fn retained_scratch_paths_name_only_explicitly_retained_attempts() {
    let waking = WakingId::generate();
    assert_eq!(
        super::retained_scratch_path(
            Path::new("/project with space"),
            &CleanupOutcome::Retained,
            waking,
        ),
        Some(format!("/project with space/.giwri/scratch/{waking}"))
    );
    assert_eq!(
        super::retained_scratch_path(Path::new("/project"), &CleanupOutcome::Removed, waking),
        None
    );
}

/// A recorded attempt that kept its scratch is listed from its record alone,
/// so a resume lists it whether or not it has work to do.
#[test]
fn kept_scratch_is_listed_from_the_recorded_attempts() {
    let project = project();
    awaken(project.path(), VALUES).expect("the run executes");
    let listed = |from: &str, to: &str| {
        let bodies = recorded(project.path(), RecordKind::WakingResult, |bytes| {
            String::from_utf8(bytes.to_vec()).unwrap().replace(from, to)
        });
        let attempt = super::Governing::decode(bodies[0].as_bytes()).unwrap();
        let waking = attempt.evidence.waking();
        let activation = giwri_domain::RecordId::generate(RecordKind::Activation);
        let attempts = std::collections::HashMap::from([(activation, attempt)]);
        (
            super::retained_scratch(Path::new("/project"), &attempts),
            format!("/project/.giwri/scratch/{waking}"),
        )
    };
    assert_eq!(listed("absent", "").0, [] as [String; 0]);
    let (kept, expected) = listed(r#""outcome":"removed""#, r#""outcome":"retained""#);
    assert_eq!(kept, [expected]);
}

pub(super) fn awaken_with(
    root: &Path,
    text: &str,
    entry: &[String],
    arguments: &[String],
    association: crate::history_association::AssociationRequest,
) -> Result<(AwakenPayload, bool), GiwriError> {
    awaken_in_flight(root, text, entry, arguments, association, 2)
}

pub(super) fn awaken_in_flight(
    root: &Path,
    text: &str,
    entry: &[String],
    arguments: &[String],
    association: crate::history_association::AssociationRequest,
    max_in_flight: usize,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let ritual = write_ritual(root, text);
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    super::super::run_observed_with_local_config(
        &held(root),
        &ritual,
        entry,
        arguments,
        true,
        &[],
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        association,
        &mut choose,
        max_in_flight,
        false,
    )
}

pub(super) fn awaken(root: &Path, text: &str) -> Result<(AwakenPayload, bool), GiwriError> {
    awaken_with(
        root,
        text,
        &[],
        &[],
        crate::history_association::AssociationRequest::Unlinked,
    )
}

pub(super) fn attempted(payload: &AwakenPayload, summon: &str) -> Vec<String> {
    payload
        .visits
        .iter()
        .filter(|visit| visit.summon == summon)
        .map(|visit| visit.disposition.clone())
        .collect()
}

pub(super) fn leaves(payload: &AwakenPayload) -> (usize, usize, usize) {
    let outcome = &payload.outcome;
    (outcome.successes, outcome.failures, outcome.pending)
}

pub(super) fn root_continuation(root: &Path) -> ExecutionContinuationId {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    let entries = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap();
    let [entry] = entries.as_slice() else {
        panic!("one root continuation: {entries:?}");
    };
    let record =
        ExecutionContinuationRecord::decode(&content.load(&entry.digest()).unwrap()).unwrap();
    ExecutionContinuationId::from_uuid(record.id().as_uuid()).unwrap()
}

pub(super) fn resume(root: &Path) -> Result<(AwakenPayload, bool), GiwriError> {
    super::super::resume::run_resume_anchored_impl_with_observation(
        &held(root),
        root_continuation(root),
        &[],
        &mut Vec::new(),
        DurabilityObservation::unobserved(),
    )
}

pub(super) fn resume_with_scratch_policy(
    root: &Path,
    retain_scratch_on_limit: bool,
) -> Result<(AwakenPayload, bool), GiwriError> {
    super::super::resume::run_resume_anchored_impl_with_policy(
        &held(root),
        root_continuation(root),
        &[],
        1,
        retain_scratch_on_limit,
        &mut Vec::new(),
    )
}

pub(super) fn message(error: &GiwriError) -> String {
    format!("{error:?}")
}

/// Every value class: a file and a tree slot, a JSON slot read as a file,
/// a claimed nonzero exit, and an unclaimed failure.
const VALUES: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "values"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "mkdir -p out/tree && printf seed > out/value && printf leaf > out/tree/leaf && printf '{\"n\":1}' > out/data.json"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
slots.tree = { path = "/out/tree", kind = "tree" }
slots.data = { path = "/out/data.json", kind = "json" }
[ritual.summon.read]
command = ["sh", "-c", "test \"$(cat in/value)\" = seed && test -f in/tree/leaf && test -f in/data.json && exit 3"]
input = [
  { from = "seed.value", target = "/in/value", access = "read" },
  { from = "seed.tree", target = "/in/tree", access = "read" },
  { from = "seed.data", target = "/in/data.json", access = "read" },
]
outcomes.noted = { exit = 3 }
[ritual.summon.after]
command = ["true"]
when = { producer = "read", outcome = "noted" }
[ritual.summon.broken]
command = ["false"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
"#
);

#[test]
fn values_reach_consumers_and_a_settled_run_resumes_as_no_work() {
    let project = project();
    let (payload, sound) = awaken(project.path(), VALUES).expect("the 0.6 run executes");
    let instance = super::explain_tests::graph_instance(project.path());
    assert_eq!(payload.graph_instance, instance, "invoke names its run");
    assert_eq!(attempted(&payload, "seed"), ["resolved"]);
    assert_eq!(attempted(&payload, "read"), ["resolved"]);
    assert_eq!(attempted(&payload, "after"), ["resolved"]);
    assert_eq!(attempted(&payload, "broken"), ["execution_failed"]);
    assert_eq!(leaves(&payload), (1, 1, 0));
    assert!(!sound);

    let (resumed, _) = resume(project.path()).expect("a settled 0.6 branch resumes as no work");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(
        resumed.graph_instance, instance,
        "no-work resume names its run"
    );
    assert_eq!(resumed.visits.len(), 0);
    assert_eq!(leaves(&resumed), (1, 1, 0));
}

const RETRY: &str = concat!(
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
default = 3
[ritual.summon.attempt]
command = ["sh", "-c", "test \"$LIMIT\" = 3 && test \"$(cat in/round)\" = \"$ROUND\" && exit 75"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
input = [
  { from = "attempt.iteration.number", env = "ROUND" },
  { from = "attempt.iteration.number", target = "/in/round", access = "read" },
  { from = "attempt.iteration.max_visits", env = "LIMIT" },
]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
[ritual.summon.done]
command = ["true"]
when = { any = [{ producer = "attempt", outcome = "ok" }, { exhausted = "attempt" }] }
"#
);

#[test]
fn a_loop_runs_its_budget_records_exhaustion_and_resumes_settled() {
    let project = project();
    let (payload, sound) = awaken(project.path(), RETRY).expect("the loop runs");
    assert_eq!(attempted(&payload, "attempt"), ["resolved"; 3]);
    assert_eq!(attempted(&payload, "done"), ["resolved"]);
    assert_eq!(leaves(&payload), (1, 0, 0));
    assert!(sound);
    let (resumed, _) = resume(project.path()).expect("the exhausted loop is settled");
    assert_eq!(leaves(&resumed), (1, 0, 0));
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
command = ["sh", "-c", "printf picked > out/report"]
when = { producer = "classify", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["sh", "-c", "__CHECK__"]
when = { any = [{ producer = "classify", outcome = "pick" }, { producer = "classify", outcome = "elsewhere" }] }
input = [
  { from = "selected.report", target = "/in/report", access = "read", when = { producer = "classify", outcome = "pick" } },
]
"#
);

#[test]
fn a_guarded_input_is_the_current_value_or_a_proven_absence() {
    for (exit, check, joined) in [
        ("0", "test -f in/report", 1),
        ("1", "test ! -e in/report", 1),
    ] {
        let project = project();
        let text = GUARDED
            .replace("__EXIT__", exit)
            .replace("__CHECK__", check);
        let (payload, _) = awaken(project.path(), &text).expect("the guarded run executes");
        assert_eq!(
            attempted(&payload, "join"),
            vec!["resolved"; joined],
            "exit {exit}"
        );
        resume(project.path()).expect("the guarded run is settled");
    }
}

const QUORUM: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "quorum"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.one]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.two]
command = ["false"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.three]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.group.reviewers]
members = ["one", "two", "three"]
outcomes.approve = { at-least = 2, of = "approve" }
outcomes.changes = { fewer-than = 2, of = "approve" }
[ritual.summon.accept]
command = ["true"]
when = { producer = "reviewers", outcome = "approve" }
[ritual.summon.revise]
command = ["true"]
when = { producer = "reviewers", outcome = "changes" }
"#
);

#[test]
fn a_cohort_result_admits_its_consumer_and_survives_a_cold_resume() {
    let project = project();
    let (payload, _) = awaken(project.path(), QUORUM).expect("the quorum runs");
    assert_eq!(attempted(&payload, "accept"), ["resolved"]);
    assert_eq!(attempted(&payload, "revise"), Vec::<String>::new());
    let (resumed, _) = resume(project.path()).expect("the quorum is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// The quorum with an overlapping outcome and a crash outcome: `two` asks for
/// changes, so the group settles `{approve, dissent}`.
fn votes() -> String {
    QUORUM.replace(
        "[ritual.summon.accept]",
        "outcomes.dissent = { any = \"changes\" }\n\
         outcomes.broken = { any = { disposition = \"execution_failed\" } }\n\
         [ritual.summon.discuss]\ncommand = [\"true\"]\nwhen = { producer = \"reviewers\", outcome = \"dissent\" }\n\
         [ritual.summon.repair]\ncommand = [\"true\"]\nwhen = { producer = \"reviewers\", outcome = \"broken\" }\n\
         [ritual.summon.accept]",
    )
}

#[test]
fn a_cohort_settles_every_outcome_that_holds_and_resumes_the_set() {
    let project = project();
    let (payload, _) = awaken(project.path(), &votes()).expect("the overlapping quorum runs");
    assert_eq!(attempted(&payload, "accept"), ["resolved"]);
    assert_eq!(attempted(&payload, "discuss"), ["resolved"]);
    assert_eq!(attempted(&payload, "revise"), Vec::<String>::new());
    assert_eq!(
        attempted(&payload, "repair"),
        Vec::<String>::new(),
        "no member crashed, so the set lacks broken"
    );
    let (resumed, _) = resume(project.path()).expect("the two-label result is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

const UNLABELLED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "unlabelled"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.a]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.suites]
members = ["a"]
outcomes.failed = { all = "fail" }
[ritual.summon.fix]
command = ["true"]
when = { producer = "suites", outcome = "failed" }
[ritual.summon.report]
command = ["true"]
after = ["suites"]
"#
);

#[test]
fn a_cohort_with_no_outcome_holding_resolves_and_excludes_its_consumers() {
    let project = project();
    let (payload, _) = awaken(project.path(), UNLABELLED).expect("the group resolves unlabelled");
    assert_eq!(attempted(&payload, "report"), ["resolved"]);
    assert_eq!(attempted(&payload, "fix"), Vec::<String>::new());
    let (resumed, _) = resume(project.path()).expect("the empty set is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

#[test]
fn unsupported_surfaces_are_refused_before_anything_runs() {
    let base = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"refused\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n"
    );
    for (extra, expected) in [
        (
            "[ritual.summon.a]\ncommand = [\"true\"]\nreuse = \"exact\"\noutcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n\
             [ritual.group.g]\nmembers = [\"a\"]\nfail-fast = { stop-on = [\"fail\"] }\noutcomes.ok = { all = \"pass\" }\noutcomes.stopped = \"stopped\"\n",
            "fail-fast group member",
        ),
        (
            "[ritual.summon.a]\ncommand = [\"true\"]\nslots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n\
             [ritual.summon.observe]\ncapture = { source = \"incoming/\" }\nslots.tree = { kind = \"tree\" }\n\
             [ritual.expansion.each]\ntemplate = \"observe\"\ncollection = \"a.items\"\nkey = \"item_id\"\n",
            "cannot be a template",
        ),
        (
            "[ritual.argument.text]\nkind = \"json\"\ndefault = \"x\"\n[ritual.summon.a]\ncommand = [\"true\"]\nstdin = { from = \"invocation.text\" }\n",
            "stdin",
        ),
        (
            "[ritual.summon.a]\ncommand = [\"true\"]\nnot-a-key = 1\n",
            "UnknownKey",
        ),
        (
            "[ritual.summon.a]\ncommand = [\"true\"]\nslots.c = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n[ritual.summon.b]\ncommand = [\"true\"]\nafter = [\"a\"]\ninput = [{ evidence-from = \"a.c\", target = \"/in/c\", access = \"read\", optional = true }]\n",
            "retained evidence",
        ),
        (
            "[ritual.summon.a]\ncommand = [\"true\"]\nwhen = { producer = \"missing\", outcome = \"x\" }\n",
            "InvalidPredicate",
        ),
    ] {
        let project = project();
        let error = awaken(project.path(), &format!("{base}{extra}")).unwrap_err();
        assert!(message(&error).contains(expected), "{expected}: {error:?}");
    }
}

const FAIL_FAST: &str = concat!(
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
command = ["false"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.other]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.group.suites]
members = ["a", "b"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.report]
command = ["true"]
when = { producer = "suites", outcome = "stopped" }
"#
);

#[test]
fn a_fail_fast_stop_cancels_queued_members_and_resumes_settled() {
    let project = project();
    let unlinked = crate::history_association::AssociationRequest::Unlinked;
    let (payload, _) = awaken_in_flight(project.path(), FAIL_FAST, &[], &[], unlinked, 1)
        .expect("one Activation in flight runs a fail-fast group");
    assert_eq!(attempted(&payload, "a"), ["resolved"]);
    let b: Vec<_> = payload
        .visits
        .iter()
        .filter(|visit| visit.summon == "b")
        .collect();
    assert_eq!(b.len(), 1);
    assert_eq!(
        (b[0].disposition.as_str(), b[0].attempted),
        ("cancelled", false)
    );
    assert_eq!(
        attempted(&payload, "other"),
        ["resolved"],
        "a non-member is not cancelled"
    );
    assert_eq!(attempted(&payload, "report"), ["resolved"]);
    let (resumed, _) = resume(project.path()).expect("the stopped group is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));

    let (concurrent, _) = awaken_in_flight(project.path(), FAIL_FAST, &[], &[], unlinked, 2)
        .expect("a fail-fast group also runs with several members in flight");
    assert_eq!(attempted(&concurrent, "report"), ["resolved"]);
}

#[test]
fn a_lower_layer_error_keeps_its_location() {
    use super::Located;
    let failed: Result<(), &str> = Err("broken");
    assert!(message(&failed.at("here").unwrap_err()).contains("here"));
    assert!(message(&failed.refused_at("there").unwrap_err()).contains("there"));
    assert_eq!(failed.text(), Err("broken".to_owned()));
    assert!(message(&failed.admitted_at(Path::new("/r.toml")).unwrap_err()).contains("r.toml"));
    // A recorded run's steps may have run, so its refusal is the reason alone.
    let recorded = failed.recorded_at(Path::new("/project")).unwrap_err();
    assert_eq!(recorded.to_string(), "/project: broken");
}

#[test]
fn recorded_facts_outside_the_pinned_plan_or_lineage_are_refused() {
    use giwri_engine::consumer_admission::{ConsumerFact, FactFamily};
    let document = giwri_grammar::ConsumerRitualDocument::parse(VALUES).unwrap();
    let validated =
        giwri_ritual::ValidatedConsumerRitual::validate(document.into_plain().unwrap()).unwrap();
    let record = giwri_domain::RecordId::generate(RecordKind::Activation);
    let missing = giwri_grammar::Name::new("missing").unwrap();
    assert!(
        super::pinned_node(validated.execution_plan(), &missing, record)
            .unwrap_err()
            .contains("missing")
    );
    let fact = ConsumerFact {
        family: FactFamily::Activation,
        node: 0,
        scope: Vec::new(),
        anchors: vec![giwri_domain::RecordId::generate(RecordKind::Activation)],
        reads: Vec::new(),
        result: None,
        states: Vec::new(),
        occurrences: Vec::new(),
    };
    let mut projection = giwri_engine::consumer_admission::AdmissionProjection::default();
    assert!(
        super::join_in_causal_order(&mut projection, vec![(record, fact)])
            .unwrap_err()
            .contains("outside the selected lineage")
    );
}

const NESTED: &str = concat!(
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
command = ["sh", "-c", "test \"$LIMIT\" = 2 && exit 75"]
when = { producer = "outer", disposition = "resolved" }
max_visits = { from = "invocation.rounds" }
again = { producer = "inner", outcome = "retry" }
input = [{ from = "inner.iteration.max_visits", env = "LIMIT" }]
outcomes.retry = { exit = 75 }
outcomes.ok = { exit = 0 }
[ritual.summon.close]
command = ["sh", "-c", "test \"$LIMIT\" = 2 && exit 0"]
when = { exhausted = "inner" }
input = [{ from = "outer.iteration.max_visits", env = "LIMIT" }]
outcomes.again = { exit = 0 }
outcomes.done = { exit = 1 }
"#
);

#[test]
fn nested_loops_restart_per_parent_visit_and_resume_settled() {
    let project = project();
    let (payload, _) = awaken(project.path(), NESTED).expect("the nested loops run");
    assert_eq!(attempted(&payload, "outer").len(), 2);
    assert_eq!(
        attempted(&payload, "inner").len(),
        4,
        "two inner visits per outer visit"
    );
    assert_eq!(attempted(&payload, "close").len(), 2);
    let (resumed, _) = resume(project.path()).expect("the nested loops are settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// Refuses every registry transaction once `marker` exists: a crash cut at
/// whatever the coordinator writes after the stopped payload saw its stop.
pub(super) struct CrashOnceMarked {
    pub(super) marker: std::path::PathBuf,
}

impl giwri_store::DurabilityObserver for CrashOnceMarked {
    fn reach_registry(&self, _: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
        if self.marker.exists() {
            giwri_store::Continue::Abort
        } else {
            giwri_store::Continue::Proceed
        }
    }
}

/// The `cancelled` fate the recorded stop claim named.
fn stopped_fate(
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
) -> giwri_domain::RecordId {
    registry
        .enumerate(Some(RecordKind::MemberClaim))
        .unwrap()
        .iter()
        .find_map(|entry| {
            giwri_engine::MemberClaimRecord::decode(&content.load(&entry.digest()).unwrap())
                .unwrap()
                .cancelled_fate()
        })
        .expect("the stop claimed the running member")
}

/// Two fail-fast members in flight: `fail` fails once `slow` has written its
/// partial slot; `slow` marks the path answered when its stop reaches it.
fn stoppable_ritual(root: &Path) -> (String, std::path::PathBuf) {
    let ready = root.join("slow-ready");
    let stopped = root.join("slow-stopped");
    let ritual = format!(
        r#"
giwri_schema = "{giwri_schema_version}"
[ritual]
name = "fail-fast-crash"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{{ kind = "create", path = "/out/" }}]
slots.value = {{ path = "/out/value", kind = "file" }}
[ritual.summon.fail]
command = ["sh", "-c", "while [ ! -e '{ready}' ]; do sleep 0.02; done; exit 1"]
input = [{{ from = "seed.value", target = "/in/value", access = "read" }}]
outcomes.pass = {{ exit = 0 }}
outcomes.fail = {{ exit = 1 }}
[ritual.summon.slow]
command = ["sh", "-c", "trap ': > {stopped}; exit 3' TERM; printf partial > out/report; : > '{ready}'; i=0; while [ $i -lt 400 ]; do sleep 0.05; i=$((i + 1)); done"]
binding = [{{ kind = "create", path = "/out/" }}]
slots.report = {{ path = "/out/report", kind = "file" }}
input = [{{ from = "seed.value", target = "/in/value", access = "read" }}]
[ritual.group.suites]
members = ["fail", "slow"]
fail-fast = {{ stop-on = ["fail"] }}
outcomes.ok = {{ all = "pass" }}
outcomes.stopped = "stopped"
"#,
        ready = ready.display(),
        stopped = stopped.display(),
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION,
    );
    (ritual, stopped)
}

/// A running member whose stop wins is terminated for real and closed
/// `cancelled` with `attempted = true`: its partial slot never reaches the
/// CAS, it has no result, and its fate is the one body recovery would write.
#[test]
fn a_running_member_whose_stop_wins_is_cancelled_for_real() {
    let project = project();
    let (ritual, stopped) = stoppable_ritual(project.path());
    let (payload, _) = awaken_in_flight(
        project.path(),
        &ritual,
        &[],
        &[],
        crate::history_association::AssociationRequest::Unlinked,
        2,
    )
    .expect("the stopped group settles");
    assert!(stopped.exists(), "the running member was stopped for real");
    let slow: Vec<_> = payload
        .visits
        .iter()
        .filter(|visit| visit.summon == "slow")
        .map(|visit| (visit.disposition.as_str(), visit.attempted))
        .collect();
    assert_eq!(slow, [("cancelled", true)]);
    assert_eq!(attempted(&payload, "fail"), ["resolved"]);

    let objects = LocalObjectStore::open_existing(project.path())
        .unwrap()
        .unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let fate = stopped_fate(&content, &registry);
    let closed = registry
        .lookup(fate)
        .unwrap()
        .expect("the runner closed it");
    let terminal =
        giwri_engine::TerminalDisposition::decode(&content.load(&closed.digest()).unwrap())
            .unwrap();
    assert_eq!(terminal.disposition(), giwri_domain::Disposition::Cancelled);
    assert!(
        !content
            .contains(&giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::FileContent,
                b"partial"
            ))
            .unwrap()
    );
}

/// Runs [`stoppable_ritual`] two members in flight and cuts it after the
/// stop transaction, before the coordinator closed the stopped member.
pub(super) fn crashed_after_a_stop(root: &Path) {
    let (ritual, stopped) = stoppable_ritual(root);
    let path = write_ritual(root, &ritual);
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let crashed = super::super::run_observed_with_local_config(
        &held(root),
        &path,
        &[],
        &[],
        true,
        &[],
        DurabilityObservation::by(Arc::new(CrashOnceMarked {
            marker: stopped.clone(),
        })),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
        false,
    );
    assert!(crashed.is_err(), "the cut stops the run");
    assert!(stopped.exists(), "the running member was stopped for real");
}

/// Two members in flight: `fail` fails once `slow` has written its partial
/// slot, the group stops, and `slow` is terminated for real. The payload's
/// TERM handler marks that it was stopped; from then on the registry
/// refuses everything, so the crash lands after the stop transaction and
/// before the coordinator closed `slow`. Resume recovers exactly the fate
/// the stop claim named, the partial slot never reaches the CAS, and the
/// stopped member is never settled any other way.
#[test]
fn a_crash_after_a_stop_is_recovered_with_the_fate_its_claim_named() {
    let project = project();
    crashed_after_a_stop(project.path());

    let objects = LocalObjectStore::open_existing(project.path())
        .unwrap()
        .unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let fate = stopped_fate(&content, &registry);
    assert!(
        registry.lookup(fate).unwrap().is_none(),
        "the cut came first"
    );
    drop(registry);

    // Resume finishes the arbitration before anything else, then resumes
    // the unfinished work after it: the stopped group's result.
    let resumed = resume(project.path());
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let closed = registry.lookup(fate).unwrap().expect("recovery closed it");
    let terminal =
        giwri_engine::TerminalDisposition::decode(&content.load(&closed.digest()).unwrap())
            .unwrap();
    assert_eq!(terminal.disposition(), giwri_domain::Disposition::Cancelled);
    assert!(
        !content
            .contains(&giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::FileContent,
                b"partial"
            ))
            .unwrap(),
        "the stopped member's partial slot never reached the CAS"
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .len(),
        2,
        "seed and fail have results; the stopped member never does"
    );
    let results = registry.enumerate(Some(RecordKind::GroupResult)).unwrap();
    let [result] = results.as_slice() else {
        panic!("the resume records the stopped group's one result: {results:?}");
    };
    let result =
        giwri_engine::GroupResultRecord::decode(&content.load(&result.digest()).unwrap()).unwrap();
    assert!(
        result.stop().is_some(),
        "the result names the recovered stop"
    );
    drop(registry);
    let (resumed, _) = resumed.expect("the stopped group's result is resumed");
    assert!(resumed.resume.as_ref().unwrap().child.is_some());
    assert!(resumed.visits.is_empty(), "no member is relaunched");
}

#[test]
fn a_member_whose_stop_won_is_cancelled_however_its_attempt_ended() {
    use super::{MemberEnd, member_end};
    use giwri_engine::{ExecutionFailure, StagedOutcome};
    let fate = giwri_domain::RecordId::generate(RecordKind::TerminalDisposition);
    let waking = giwri_domain::WakingId::generate();
    let unobserved = || ExecutionFailure::Unobserved {
        waking,
        cause: Box::new(std::io::Error::other("the observation failed")),
    };
    let activation = giwri_domain::ActivationId::generate();
    let source = giwri_domain::RecordId::generate(RecordKind::ActivationResolution);
    let finished = giwri_engine::ActivationOutcome::Substituted {
        decision: Box::new(giwri_engine::ReuseDecision::hit_with_outcome_witnesses(
            giwri_domain::RecordId::generate(RecordKind::ReuseDecision),
            activation,
            None,
            source,
            1,
        )),
        resolution: giwri_engine::ActivationResolution::of_substitution(
            giwri_domain::RecordId::generate(RecordKind::ActivationResolution),
            activation,
            source,
            Vec::new(),
        ),
    };
    let ends = [
        member_end(
            Ok(StagedOutcome::Cancelled {
                waking: None,
                cancelled: fate,
            }),
            None,
        ),
        member_end(
            Ok(StagedOutcome::Cancelled {
                waking: Some(waking),
                cancelled: fate,
            }),
            Some(fate),
        ),
        member_end(Err(unobserved()), Some(fate)),
        // It had finished, and its Activation was still open: a stop between
        // its report and its retry.
        member_end(Ok(StagedOutcome::Settled(finished)), Some(fate)),
    ];
    let [before, running, unobserved_end, finished_end] = ends;
    assert!(matches!(
        before,
        Ok(MemberEnd::Stopped { fate: closed, attempted: false }) if closed == fate
    ));
    for end in [running, unobserved_end, finished_end] {
        assert!(matches!(
            end,
            Ok(MemberEnd::Stopped { fate: closed, attempted: true }) if closed == fate
        ));
    }
    assert!(
        member_end(Err(unobserved()), None)
            .unwrap_err()
            .may_have_executed()
    );
}

#[test]
fn a_project_holding_0_6_decisions_exhaustions_and_group_stops_is_reclaimable() {
    use crate::local_cas_reclamation_command::{Form, run_anchored};
    let project = project();
    awaken(project.path(), RETRY).expect("the loop runs and exhausts");
    let unlinked = crate::history_association::AssociationRequest::Unlinked;
    awaken_in_flight(project.path(), FAIL_FAST, &[], &[], unlinked, 1)
        .expect("the fail-fast group stops");
    let registry = {
        let objects = LocalObjectStore::open_existing(project.path())
            .unwrap()
            .unwrap();
        let content = Arc::new(ContentStore::new(objects));
        DurableRecordRegistry::create(project.path(), content).unwrap()
    };
    for kind in [
        RecordKind::AdmissionDecision,
        RecordKind::Exhaustion,
        RecordKind::GroupStop,
    ] {
        assert!(
            !registry.enumerate(Some(kind)).unwrap().is_empty(),
            "the runs admit a {kind}"
        );
    }
    drop(registry);

    // The plan after the apply proves the apply kept every object the
    // admitted records still reach.
    for form in [Form::Plan, Form::Apply, Form::Plan] {
        let report = run_anchored(true, &held(project.path()), form)
            .unwrap_or_else(|error| panic!("{form:?} reclaims a 0.6 project: {error:?}"));
        assert!(report.contains("\"record_count\""), "{report}");
    }
}

#[test]
fn an_unmapped_node_under_refuse_stops_a_0_6_instance_before_any_activation() {
    let project = project();
    std::fs::write(
        project.path().join("giwri.toml"),
        concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"r.toml\"]\nunmapped = \"refuse\"\n"
        ),
    )
    .unwrap();
    std::fs::write(project.path().join("unspoken.txt"), "nobody said\n").unwrap();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"refused\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
    );
    let refused = awaken(project.path(), text).unwrap_err();
    assert_eq!(
        crate::error_code::code(&refused),
        "capture_unmapped_refused",
        "{refused}"
    );
    assert!(refused.to_string().contains("unspoken.txt"), "{refused}");
}

/// A consumer-declared root whose recorded identity its own pinned text
/// cannot reproduce: here, a run-metadata digest the text never yields.
fn admit_forged_consumer_root(root: &Path) -> ExecutionContinuationId {
    admit_forged_root(root, |original| {
        giwri_engine::GraphInstanceRecord::new(
            giwri_domain::RecordId::generate(RecordKind::GraphInstance),
            original.definition_text(),
            original.normalized_ritual(),
            original.normalized_fault_overlay(),
            Some(giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::NormalizedRunMetadata,
                b"metadata this text never yields",
            )),
            original.effective_configuration(),
            original.admission_capture(),
            original.admission_tree(),
            original.source().clone(),
            original.started_at(),
            original.executor_profile(),
            original.giwri_version(),
            original.ritual_revision(),
        )
        .unwrap()
    })
}

/// A second root over the recorded `GraphInstance`'s own pins, except for
/// whatever `forge` changes, admitted with its continuation and invocation.
fn admit_forged_root(
    root: &Path,
    forge: impl FnOnce(&giwri_engine::GraphInstanceRecord) -> giwri_engine::GraphInstanceRecord,
) -> ExecutionContinuationId {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    let decode = |kind| {
        let entries = registry.enumerate(Some(kind)).unwrap();
        content.load(&entries[0].digest()).unwrap()
    };
    let original =
        giwri_engine::GraphInstanceRecord::decode(&decode(RecordKind::GraphInstance)).unwrap();
    let configuration = giwri_engine::EffectiveConfigurationSnapshot::decode(
        &content.load(&original.effective_configuration()).unwrap(),
    )
    .unwrap();
    let forged = forge(&original);
    let continuation = ExecutionContinuationRecord::root(
        giwri_domain::RecordId::generate(RecordKind::ExecutionContinuation),
        forged.id(),
    )
    .unwrap();
    let invocation = giwri_engine::InvocationValuesRecord::new(
        giwri_domain::RecordId::generate(RecordKind::InvocationValues),
        &forged,
        &continuation,
        &configuration,
    )
    .unwrap();
    let mut transaction = registry.begin().unwrap();
    for (id, domain, bytes) in [
        (
            forged.id(),
            giwri_engine::GraphInstanceRecord::DOMAIN,
            forged.to_canonical_bytes(),
        ),
        (
            continuation.id(),
            ExecutionContinuationRecord::DOMAIN,
            continuation.to_canonical_bytes(),
        ),
        (
            invocation.id(),
            giwri_engine::InvocationValuesRecord::DOMAIN,
            invocation.to_canonical_bytes(),
        ),
    ] {
        transaction
            .admit(id, content.preserve(domain, &bytes).unwrap())
            .unwrap();
    }
    transaction.finalize().unwrap();
    ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap()
}

#[test]
fn resume_refuses_a_consumer_instance_its_pinned_text_does_not_reproduce() {
    let project = project();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"forged\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
    );
    assert!(awaken(project.path(), text).unwrap().1);
    let forged = admit_forged_consumer_root(project.path());
    let error = super::super::resume::run_resume_anchored_impl_with_observation(
        &held(project.path()),
        forged,
        &[],
        &mut Vec::new(),
        DurabilityObservation::unobserved(),
    )
    .expect_err("the pinned text cannot stand for a different recorded identity");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("does not reproduce the GraphInstance's recorded identity"),
        "{error}"
    );
}

/// Every record of `kind`, decoded; the registry handle is released on return.
fn recorded<T>(root: &Path, kind: RecordKind, decode: impl Fn(&[u8]) -> T) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(kind))
        .unwrap()
        .into_iter()
        .map(|entry| decode(&content.load(&entry.digest()).unwrap()))
        .collect()
}

const ONE_STEP: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"pinned\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
);

/// The recorded `GraphInstance` with one pin replaced.
fn repinned(
    original: &giwri_engine::GraphInstanceRecord,
    admission: (giwri_domain::RecordId, giwri_domain::ContentDigest),
    profile: &str,
) -> giwri_engine::GraphInstanceRecord {
    giwri_engine::GraphInstanceRecord::new(
        giwri_domain::RecordId::generate(RecordKind::GraphInstance),
        original.definition_text(),
        original.normalized_ritual(),
        original.normalized_fault_overlay(),
        original.normalized_run_metadata(),
        original.effective_configuration(),
        admission.0,
        admission.1,
        original.source().clone(),
        original.started_at(),
        profile,
        original.giwri_version(),
        original.ritual_revision(),
    )
    .unwrap()
}

fn resume_refusal(root: &Path, continuation: ExecutionContinuationId) -> GiwriError {
    super::super::run_resume_anchored_with_policy(
        &held(root),
        continuation,
        &[],
        super::super::AwakeningExecutionPolicy::default(),
        &mut Vec::new(),
    )
    .expect_err("a damaged pin is refused before a child is admitted")
}

#[test]
fn resume_refuses_an_executor_profile_this_build_does_not_support() {
    let project = project();
    assert!(awaken(project.path(), ONE_STEP).unwrap().1);
    let forged = admit_forged_root(project.path(), |original| {
        repinned(
            original,
            (original.admission_capture(), original.admission_tree()),
            "unknown-executor-profile",
        )
    });
    let error = resume_refusal(project.path(), forged);
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error.to_string().contains("unsupported by this build"),
        "{error}"
    );
}

#[test]
fn resume_refuses_an_instance_linked_to_a_direct_capture() {
    let project = project();
    assert!(awaken(project.path(), ONE_STEP).unwrap().1);
    crate::capture_command::run(false, project.path(), &mut Vec::new())
        .expect("a standalone Capture is admitted");
    let direct = recorded(project.path(), RecordKind::Capture, |bytes| {
        giwri_engine::CaptureRecord::decode(bytes).unwrap()
    })
    .into_iter()
    .find(|capture| {
        matches!(
            capture.authority().invocation(),
            giwri_domain::InvocationCause::Direct { .. }
        )
    })
    .expect("the standalone Capture has a direct cause");
    let forged = admit_forged_root(project.path(), |original| {
        repinned(
            original,
            (direct.id(), direct.tree()),
            original.executor_profile(),
        )
    });
    let error = resume_refusal(project.path(), forged);
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("valid instance-admission Capture"),
        "{error}"
    );
}

/// Every value beneath the admission tree must still be present before a
/// child continuation may read it; a value the tree names twice is checked
/// once.
#[test]
fn resume_refuses_an_admission_tree_whose_values_are_gone() {
    let project = project();
    std::fs::create_dir(project.path().join("incoming")).unwrap();
    for name in ["a.txt", "b.txt"] {
        std::fs::write(project.path().join("incoming").join(name), b"twice-held\n").unwrap();
    }
    let (payload, sound) = awaken(project.path(), ONE_STEP).unwrap();
    assert!(sound, "{payload:?}");
    // A fresh root over the same pins has its whole frontier to run, so
    // resume reaches the admission tree before anything else.
    let root = admit_forged_root(project.path(), |original| {
        repinned(
            original,
            (original.admission_capture(), original.admission_tree()),
            original.executor_profile(),
        )
    });
    let (healthy, _) = super::super::run_resume_anchored_with_policy(
        &held(project.path()),
        root,
        &[],
        super::super::AwakeningExecutionPolicy::default(),
        &mut Vec::new(),
    )
    .expect("the intact tree, which names one value twice, admits the child");
    assert!(healthy.resume.is_some(), "{healthy:?}");
    let root = admit_forged_root(project.path(), |original| {
        repinned(
            original,
            (original.admission_capture(), original.admission_tree()),
            original.executor_profile(),
        )
    });
    let mut removed = 0;
    let mut pending = vec![project.path().join(".giwri")];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if std::fs::read(&path).unwrap() == b"twice-held\n" {
                std::fs::remove_file(&path).unwrap();
                removed += 1;
            }
        }
    }
    assert!(removed > 0, "the captured value is stored");
    let error = resume_refusal(project.path(), root);
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error.to_string().contains("required immutable value"),
        "{error}"
    );
}

#[test]
fn a_recorded_visit_path_must_stay_inside_the_pinned_plan() {
    let project = project();
    awaken(project.path(), VALUES).unwrap();
    let objects = LocalObjectStore::open_existing(project.path())
        .unwrap()
        .unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let load = |kind| {
        let entries = registry.enumerate(Some(kind)).unwrap();
        content.load(&entries[0].digest()).unwrap()
    };
    let instance =
        giwri_engine::GraphInstanceRecord::decode(&load(RecordKind::GraphInstance)).unwrap();
    let continuation =
        ExecutionContinuationRecord::decode(&load(RecordKind::ExecutionContinuation)).unwrap();
    let visit = giwri_engine::LoopVisitRecord::first(
        giwri_domain::RecordId::generate(RecordKind::LoopVisit),
        &instance,
        &continuation,
        continuation.id(),
        giwri_grammar::Name::new("seed").unwrap(),
        None,
        2,
        giwri_domain::ObservationTimestamp::new(
            1_724_700_000_000,
            giwri_domain::ClockQuality::Unknown,
        ),
    )
    .unwrap();
    let document = giwri_grammar::ConsumerRitualDocument::parse(VALUES).unwrap();
    let validated =
        giwri_ritual::ValidatedConsumerRitual::validate(document.into_plain().unwrap()).unwrap();
    let plan = validated.execution_plan();
    let visits = std::collections::HashMap::from([(visit.id(), &visit)]);
    assert!(
        super::visit_path(&visits, plan, visit.id())
            .unwrap_err()
            .contains("names no loop of the pinned plan")
    );
    let missing = giwri_domain::RecordId::generate(RecordKind::LoopVisit);
    assert!(
        super::visit_path(&visits, plan, missing)
            .unwrap_err()
            .contains("missing LoopVisit")
    );
}

thread_local! {
    /// Every projection a run in this thread admitted from, as each fact's
    /// anchors and reads: the live driver's, then a resume's recovered one.
    static PROJECTIONS: std::cell::RefCell<Vec<Projected>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

type Projected = std::collections::HashMap<
    giwri_domain::RecordId,
    (Vec<giwri_domain::RecordId>, Vec<giwri_domain::RecordId>),
>;

pub(super) fn observe_projection(facts: &giwri_engine::consumer_admission::AdmissionProjection) {
    let projected = facts
        .ids()
        .iter()
        .filter_map(|id| {
            facts
                .fact(*id)
                .map(|fact| (*id, (fact.anchors.clone(), fact.reads.clone())))
        })
        .collect();
    PROJECTIONS.with(|all| all.borrow_mut().push(projected));
}

const READS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "reads"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["sh", "-c", "printf a > out/f"]
when = { producer = "classify", disposition = "resolved" }
binding = [{ kind = "create", path = "/out/" }]
slots.f = { path = "/out/f", kind = "file" }
[ritual.summon.c]
command = ["sh", "-c", "printf c > out/g"]
when = { producer = "classify", disposition = "resolved" }
binding = [{ kind = "create", path = "/out/" }]
slots.g = { path = "/out/g", kind = "file" }
[ritual.summon.classify]
command = ["sh", "-c", "exit __EXIT__"]
outcomes.pick = { exit = 0 }
outcomes.elsewhere = { exit = 1 }
[ritual.summon.selected]
command = ["sh", "-c", "printf picked > out/report"]
when = { producer = "classify", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["sh", "-c", "cat > /dev/null"]
when = { any = [{ producer = "classify", outcome = "pick" }, { producer = "classify", outcome = "elsewhere" }] }
input = [
  { from = "a.f", target = "/in/f", access = "read" },
  { from = "selected.report", target = "/in/report", access = "read", when = { producer = "classify", outcome = "pick" } },
]
stdin = { from = "c.g" }
"#
);

/// A resumed run reads each recorded admission as the live run admitted it:
/// every fact anchored and reading what it did, guards and stdin included.
#[test]
fn a_recovered_projection_reads_what_the_live_one_did() {
    let guarded = |exit: &str| READS.replace("__EXIT__", exit);
    for text in [
        guarded("0"),
        guarded("1"),
        RETRY.to_owned(),
        NESTED.to_owned(),
    ] {
        let project = project();
        compared_projections(|| {
            awaken(project.path(), &text).expect("the run executes");
            resume(project.path()).expect("the run is settled")
        });
    }
}

/// Asserts that the resume `runs` ends with reads the projection the live
/// run before it admitted from.
pub(super) fn compared_projections<T>(runs: impl FnOnce() -> T) -> T {
    PROJECTIONS.with(|all| all.borrow_mut().clear());
    let ran = runs();
    let [live, recovered] = PROJECTIONS
        .with(std::cell::RefCell::take)
        .try_into()
        .unwrap();
    assert_eq!(recovered, live);
    ran
}
