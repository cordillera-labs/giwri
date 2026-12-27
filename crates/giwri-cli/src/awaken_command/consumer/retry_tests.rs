//! An authored `retry` through real `invoke` and `resume` runs: which end
//! settles the Activation, when the next Waking starts, and what a stop, a
//! crash and a loop visit each make of an Activation between attempts.

use super::super::AwakenPayload;
use super::super::tests::project;
use super::overlay_tests::{overlay, report_text};
use super::resume_tests::{attempts_of, bodies, interrupted};
use super::tests::{attempted, awaken_in_flight, compared_projections, leaves, message, resume};
use crate::history_association::AssociationRequest;
use giwri_domain::{Disposition, RecordKind};
use std::path::Path;

/// `body` as a Ritual whose Summon `flaky` counts its Wakings in `count` and
/// ends the nth one as the nth of `ends` says; every later one exits 9.
fn ritual(root: &Path, entries: &str, ends: &[&str], body: &str) -> String {
    let count = root.join("count").display().to_string();
    let cases = ends
        .iter()
        .enumerate()
        .map(|(index, end)| format!("{}) {end};; ", index + 1))
        .collect::<Vec<_>>()
        .concat();
    format!(
        "\n{}[ritual]\nname = \"retried\"\nentries = [{entries}]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n{}",
        giwri_grammar::schema_line!(),
        body.replace(
            "__FLAKY__",
            &format!(
                r#"command = ["sh", "-c", "n=$(($(cat '{count}' 2>/dev/null || echo 0) + 1)); echo $n > '{count}'; case $n in {cases}*) exit 9;; esac"]"#
            ),
        )
        .replace("__MARKER__", &root.join("marker").display().to_string())
        .replace("__TEMPORARY__", r#"{ kind = "exited", exit_code = 75 }"#)
    )
}

fn run(root: &Path, text: &str, max_in_flight: usize) -> (AwakenPayload, bool) {
    let unlinked = AssociationRequest::Unlinked;
    awaken_in_flight(root, text, &[], &[], unlinked, max_in_flight).expect("the Ritual runs")
}

fn ordinals(root: &Path, summon: &str) -> Vec<u32> {
    attempts_of(root, summon)
        .iter()
        .map(|(ordinal, _)| *ordinal)
        .collect()
}

/// Each Waking of `summon`, in attempt order.
fn wakings(root: &Path, summon: &str) -> Vec<giwri_engine::Waking> {
    let mut wakings: Vec<_> = bodies(root, RecordKind::Waking)
        .iter()
        .map(|bytes| giwri_engine::Waking::decode(bytes).unwrap())
        .filter(|waking| waking.summon().as_str() == summon)
        .collect();
    wakings.sort_by_key(|waking| waking.coordinates().ordinal());
    wakings
}

fn cancelled(payload: &AwakenPayload, summon: &str) -> Vec<(String, bool)> {
    payload
        .visits
        .iter()
        .filter(|visit| visit.summon == summon)
        .map(|visit| (visit.disposition.clone(), visit.attempted))
        .collect()
}

/// `giwri report`'s line for `summon`, and its overlay `attempts`.
fn reported(root: &Path, summon: &str) -> (String, serde_json::Value) {
    let report = report_text(root, &[]);
    let line = report
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(summon))
        .unwrap_or_else(|| panic!("no line for {summon}: {report}"))
        .to_owned();
    let (payload, _) = overlay(root);
    let activation = payload["branches"][0]["activations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|activation| activation["node"] == summon)
        .unwrap()
        .clone();
    (line, activation["attempts"].clone())
}

const MOVING: &str = r#"[ritual.summon.seed]
command = ["sh", "-c", "printf seed > out/value"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.flaky]
__FLAKY__
retry = { on = __TEMPORARY__, attempts = 3, delay = "1s" }
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.other]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
[ritual.summon.later]
command = ["true"]
when = { producer = "other", disposition = "resolved" }
"#;

/// Two failures the policy names, then a success. Every attempt reads the
/// input set its admission resolved, the wait before each is observed, and
/// the one worker slot runs the other branch meanwhile.
#[test]
fn a_temporary_failure_is_retried_with_the_same_inputs_and_holds_no_slot() {
    let project = project();
    let root = project.path();
    let text = ritual(root, "\"seed\"", &["exit 75", "exit 75", "exit 0"], MOVING);
    let (payload, sound) = run(root, &text, 1);
    assert!(sound, "{payload:?}");
    assert_eq!(attempted(&payload, "flaky"), ["resolved"]);

    let flaky = wakings(root, "flaky");
    let coordinates: Vec<_> = flaky
        .iter()
        .map(|waking| {
            let at = waking.coordinates();
            (at.ordinal(), at.previous())
        })
        .collect();
    assert_eq!(
        coordinates,
        [
            (0, None),
            (1, Some(flaky[0].waking())),
            (2, Some(flaky[1].waking()))
        ]
    );
    for retried in &flaky[1..] {
        assert_eq!(retried.activation(), flaky[0].activation());
        assert_eq!(retried.resolved_input_set(), flaky[0].resolved_input_set());
        assert_eq!(retried.envelope(), flaky[0].envelope());
    }
    let started = |waking: &giwri_engine::Waking| waking.authorized_at().utc_ms();
    for pair in flaky.windows(2) {
        assert!(started(&pair[1]) - started(&pair[0]) >= 1_000, "{flaky:?}");
    }
    let [other] = wakings(root, "other").try_into().unwrap();
    assert!(
        started(&other) > started(&flaky[0]) && started(&other) < started(&flaky[1]),
        "'other' ran while the retry waited"
    );

    let resolutions = bodies(root, RecordKind::ActivationResolution);
    let basis = resolutions
        .iter()
        .map(|bytes| giwri_engine::ActivationResolutionFacts::decode(bytes).unwrap())
        .find(|facts| facts.activation() == flaky[0].activation())
        .unwrap()
        .basis();
    assert_eq!(basis.waking(), Some(flaky[2].waking()));

    let (line, attempts) = reported(root, "flaky");
    assert_eq!(line, "+ flaky  3 tries");
    assert_eq!(attempts, serde_json::json!({ "made": 3, "permitted": 3 }));
    assert_eq!(reported(root, "other").1, serde_json::Value::Null);
}

const HANDLED: &str = r#"[ritual.summon.flaky]
__FLAKY__
retry = { on = __TEMPORARY__, attempts = 3 }
[ritual.summon.temporary]
command = ["true"]
when = { producer = "flaky", disposition = "execution_failed", attempt = __TEMPORARY__ }
[ritual.summon.defect]
command = ["true"]
when = { producer = "flaky", disposition = "execution_failed", attempt = { kind = "exited", exit_code = 4 } }
"#;

/// The attempt that settles is the one conditions read: the last one the
/// policy permits, or the first failure it does not name.
#[test]
fn the_last_attempt_or_an_unnamed_failure_settles_the_activation() {
    for (ends, made, admitted, excluded) in [
        (["exit 75", "exit 75", "exit 75"], 3, "temporary", "defect"),
        (["exit 75", "exit 4", "exit 0"], 2, "defect", "temporary"),
        (["exit 4", "exit 0", "exit 0"], 1, "defect", "temporary"),
    ] {
        let project = project();
        let root = project.path();
        let ((payload, _), resumed) = compared_projections(|| {
            let ran = run(root, &ritual(root, "\"flaky\"", &ends, HANDLED), 1);
            (ran, resume(root).expect("the run is settled").0)
        });
        assert_eq!(attempted(&payload, "flaky"), ["execution_failed"]);
        assert_eq!(attempted(&payload, admitted), ["resolved"]);
        assert_eq!(attempted(&payload, excluded), [] as [String; 0]);
        assert_eq!(attempts_of(root, "flaky").len(), made);
        assert_eq!(bodies(root, RecordKind::TerminalDisposition).len(), 1);
        assert!(resumed.resume.unwrap().no_work);
    }
}

/// Each visit admits a new Activation, whose attempts are counted afresh.
#[test]
fn each_loop_visit_counts_its_own_attempts() {
    let project = project();
    let root = project.path();
    let text = ritual(
        root,
        "\"flaky\"",
        &["exit 75", "exit 10", "exit 75", "exit 0"],
        r#"[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 2 }
default = 2
[ritual.summon.flaky]
__FLAKY__
retry = { on = __TEMPORARY__, attempts = 2 }
max_visits = { from = "invocation.rounds" }
again = { producer = "flaky", outcome = "again" }
outcomes.again = { exit = 10 }
outcomes.done = { exit = 0 }
[ritual.summon.finish]
command = ["true"]
when = { any = [{ producer = "flaky", outcome = "done" }, { exhausted = "flaky" }] }
"#,
    );
    let (payload, sound) = run(root, &text, 1);
    assert!(sound, "{payload:?}");
    assert_eq!(attempted(&payload, "flaky"), ["resolved"; 2]);
    assert_eq!(ordinals(root, "flaky"), [0, 0, 1, 1]);
}

const GROUP: &str = r#"[ritual.summon.seed]
command = ["true"]
[ritual.summon.flaky]
__FLAKY__
retry = { on = __TEMPORARY__, attempts = 3__DELAY__ }
when = { producer = "seed", disposition = "resolved" }
[ritual.summon.peer]
command = ["sh", "-c", "__PEER__"]
when = { producer = "seed", disposition = "resolved" }
[ritual.group.suites]
members = ["flaky", "peer"]
fail-fast = { stop-on = [{ disposition = "execution_failed" }] }
outcomes.ok = { all = { disposition = "resolved" } }
outcomes.stopped = "stopped"
[ritual.summon.cut]
command = ["sh", "-c", ": > '__MARKER__'"]
when = { producer = "suites", outcome = "stopped" }
"#;

fn group(root: &Path, ends: &[&str], delay: &str, peer: &str) -> String {
    ritual(
        root,
        "\"seed\"",
        ends,
        &GROUP.replace("__DELAY__", delay).replace("__PEER__", peer),
    )
}

/// A member between attempts has not settled, so its failure stops nothing.
#[test]
fn a_retried_failure_does_not_stop_its_fail_fast_group() {
    let project = project();
    let root = project.path();
    let text = group(root, &["exit 75", "exit 0"], "", "exit 0");
    let (payload, sound) = run(root, &text, 1);
    assert!(sound, "{payload:?}");
    assert_eq!(attempted(&payload, "flaky"), ["resolved"]);
    assert_eq!(attempted(&payload, "peer"), ["resolved"]);
    assert_eq!(attempted(&payload, "cut"), [] as [String; 0]);
    assert_eq!(ordinals(root, "flaky"), [0, 1]);
    assert_eq!(bodies(root, RecordKind::GroupStop).len(), 0);
}

/// A stop cancels a member that waits for its next attempt, at once and for
/// good: its delay is never waited out, and its recorded failure governs
/// nothing once it is cancelled, live or resumed.
#[test]
fn a_stop_cancels_a_member_waiting_for_its_retry() {
    let project = project();
    let root = project.path();
    let text = group(root, &["exit 75"], ", delay = \"1h\"", "exit 1");
    let resumed = compared_projections(|| {
        let (payload, _) = run(root, &text, 1);
        assert_eq!(
            cancelled(&payload, "flaky"),
            [("cancelled".to_owned(), true)]
        );
        assert_eq!(attempted(&payload, "cut"), ["resolved"]);
        resume(root).expect("the stopped group is settled").0
    });
    assert!(resumed.resume.unwrap().no_work);
    assert_eq!(ordinals(root, "flaky"), [0]);
}

/// The same stop, cut before anything it admits is recorded: the resume
/// starts no further attempt of the cancelled member.
#[test]
fn a_member_cancelled_between_attempts_stays_cancelled_on_resume() {
    let project = project();
    let root = project.path();
    let text = group(root, &["exit 75"], ", delay = \"1h\"", "exit 1");
    interrupted(root, &text, &root.join("marker"), &[]);
    let (resumed, _) = resume(root).expect("the cut resumes");
    assert_eq!(attempted(&resumed, "cut"), ["resolved"]);
    assert_eq!(cancelled(&resumed, "flaky"), []);
    assert_eq!(ordinals(root, "flaky"), [0]);
}

/// A stop cancels a member whose retry is running, and starts nothing more.
#[test]
fn a_stop_cancels_a_member_whose_retry_is_running() {
    let project = project();
    let root = project.path();
    let ready = root.join("ready").display().to_string();
    let text = group(
        root,
        &["exit 75", &format!(": > '{ready}'; sleep 60")],
        "",
        &format!("while [ ! -e '{ready}' ]; do sleep 0.02; done; exit 1"),
    );
    let (payload, _) = run(root, &text, 2);
    assert_eq!(
        cancelled(&payload, "flaky"),
        [("cancelled".to_owned(), true)]
    );
    assert_eq!(ordinals(root, "flaky"), [0, 1]);
    let fates: Vec<_> = bodies(root, RecordKind::TerminalDisposition)
        .iter()
        .map(|bytes| {
            giwri_engine::TerminalDisposition::decode(bytes)
                .unwrap()
                .disposition()
        })
        .collect();
    assert_eq!(fates.len(), 2);
    assert!(fates.contains(&Disposition::Cancelled));
}

const CUT: &str = r#"[ritual.summon.flaky]
__FLAKY__
retry = { on = __TEMPORARY__, attempts = 3__DELAY__ }
__POLICY__
[ritual.summon.later]
command = ["sh", "-c", "__LATER__"]
"#;

fn cut(root: &Path, ends: &[&str], delay: &str, policy: &str, later: &str) -> String {
    let body = CUT
        .replace("__DELAY__", delay)
        .replace("__POLICY__", policy)
        .replace("__LATER__", later);
    ritual(root, "\"flaky\", \"later\"", ends, &body)
}

/// `flaky` first, then `later`, whose payload can make the cut.
const BOTH: [&str; 2] = ["flaky", "later"];

/// A crash while a retry waits leaves the failure recorded and no fate. The
/// resume goes on at the next attempt at once, since it could not wait this
/// delay out again, and that attempt is the last the policy permits.
#[test]
fn a_resume_continues_a_waiting_retry_at_its_next_attempt() {
    let project = project();
    let root = project.path();
    let marker = ": > '__MARKER__'";
    let text = cut(root, &["exit 75"; 2], ", delay = \"1h\"", "", marker)
        .replace("attempts = 3", "attempts = 2");
    interrupted(root, &text, &root.join("marker"), &BOTH.map(str::to_owned));
    assert_eq!(ordinals(root, "flaky"), [0]);
    assert_eq!(bodies(root, RecordKind::TerminalDisposition).len(), 0);
    let (line, attempts) = reported(root, "flaky");
    assert_eq!(line, "* flaky  in progress");
    assert_eq!(attempts, serde_json::Value::Null);

    let (resumed, _) = resume(root).expect("the waiting retry resumes");
    assert_eq!(attempted(&resumed, "flaky"), ["execution_failed"]);
    let flaky = attempts_of(root, "flaky");
    assert_eq!(flaky.len(), 2);
    assert_eq!(flaky[1], (1, Some(wakings(root, "flaky")[0].waking())));
    assert_eq!(
        reported(root, "flaky").0,
        "x flaky  execution_failed, 2 tries"
    );
}

/// A crash during a retry is an ambiguous Waking, which `ambiguous_retry`
/// alone answers for. Its replay counts: it is the last attempt here.
#[test]
fn a_replay_after_ambiguity_counts_toward_the_attempts() {
    let project = project();
    let root = project.path();
    let ends = ["exit 75", ": > '__MARKER__'; exit 0", "exit 75", "exit 0"];
    let text = cut(root, &ends, "", "", "exit 0");
    let entry = ["flaky".to_owned()];
    interrupted(root, &text, &root.join("marker"), &entry);
    assert_eq!(ordinals(root, "flaky"), [0, 1]);
    let (line, attempts) = reported(root, "flaky");
    assert_eq!(line, "* flaky  in progress, try 2 of 3");
    assert_eq!(attempts, serde_json::json!({ "made": 2, "permitted": 3 }));

    let (resumed, _) = resume(root).expect("a safe ambiguity is replayed");
    assert_eq!(attempted(&resumed, "flaky"), ["execution_failed"]);
    assert_eq!(ordinals(root, "flaky"), [0, 1, 2]);
    assert_eq!(leaves(&resumed), (0, 1, 0));
}

/// The last permitted attempt can be ambiguous too. Nothing settled it, so
/// its replay runs, and settles whatever it comes to.
#[test]
fn an_ambiguous_last_attempt_is_replayed_once_and_settles() {
    let project = project();
    let root = project.path();
    let ends = ["exit 75", "exit 75", ": > '__MARKER__'; exit 0", "exit 75"];
    let text = cut(root, &ends, "", "", "exit 0");
    interrupted(root, &text, &root.join("marker"), &["flaky".to_owned()]);
    let (resumed, _) = resume(root).expect("a safe ambiguity is replayed");
    assert_eq!(attempted(&resumed, "flaky"), ["execution_failed"]);
    assert_eq!(ordinals(root, "flaky"), [0, 1, 2, 3]);
}

#[test]
fn an_unsafe_ambiguous_retry_holds_the_branch() {
    let project = project();
    let root = project.path();
    let ends = ["exit 75", ": > '__MARKER__'; exit 0"];
    let unsafe_policy = "ambiguous_retry = \"unsafe\"";
    let text = cut(root, &ends, "", unsafe_policy, "exit 0");
    interrupted(root, &text, &root.join("marker"), &["flaky".to_owned()]);
    let error = resume(root).expect_err("the ambiguity holds the branch");
    assert!(message(&error).contains("no child continuation was admitted"));
    assert_eq!(ordinals(root, "flaky"), [0, 1]);
}
