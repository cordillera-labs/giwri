//! How a run says it ended, through the real command line: `invoke`,
//! `resume`, `report` and `list runs` over one recorded history
//! (`docs/cli-presentation-and-machine-contract.md`, "How a run ended").

use super::super::tests::{project, write_ritual};
use super::explain_tests::{FAIL_FAST, graph_instance};
use super::mapped_tests::{MIXED, mapped};
use super::tests::root_continuation;
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

/// One `giwri` command on the project: its exit, standard output and
/// standard error.
pub(super) fn giwri(root: &Path, arguments: &[&str]) -> (ExitCode, Vec<u8>, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut all = vec!["giwri", "--project", root.to_str().unwrap()];
    all.extend(arguments);
    let code = crate::execute(&all, &mut stdout, &mut stderr);
    (code, stdout, String::from_utf8(stderr).unwrap())
}

/// `giwri invoke` of `text`, with `flags`.
pub(super) fn invoke(root: &Path, text: &str, flags: &[&str]) -> (ExitCode, String) {
    let ritual = write_ritual(root, text);
    let mut arguments = vec![
        "invoke",
        ritual.to_str().unwrap(),
        "--unsandboxed",
        "--unlinked",
    ];
    arguments.extend(flags);
    let (code, stdout, stderr) = giwri(root, &arguments);
    assert!(!stdout.is_empty(), "{stderr}");
    (code, String::from_utf8(stdout).unwrap())
}

fn said(root: &Path, arguments: &[&str]) -> String {
    let (code, stdout, stderr) = giwri(root, arguments);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    String::from_utf8(stdout).unwrap()
}

/// `text` without the visit a loop that stopped early had reached, which is
/// progress and no part of a verdict.
fn verdicts_only(text: &str) -> String {
    text.lines()
        .map(|line| {
            let kept: Vec<&str> = line
                .split("; ")
                .filter(|clause| !clause.contains(" visit "))
                .collect();
            kept.join("; ") + "\n"
        })
        .collect()
}

/// The verdict of the project's one run, which `invoke` printed as `invoked`:
/// the words after "ritual", which every other command must repeat.
fn verdict(root: &Path, invoked: &str) -> String {
    let words = verdicts_only(invoked)
        .lines()
        .find_map(|line| line.strip_prefix("ritual "))
        .unwrap_or_else(|| panic!("a verdict in {invoked}"))
        .to_owned();
    let instance = graph_instance(root);
    let report = said(root, &["report", &instance]);
    let headline = report.lines().next().unwrap();
    assert!(
        headline.ends_with(&format!(" {words}")),
        "{words:?} in {headline:?}"
    );
    let verbose = verdicts_only(&said(root, &["report", &instance, "--verbose"]));
    for subject in ["ritual", "branch"] {
        assert!(
            verbose
                .lines()
                .any(|line| line.ends_with(&format!(": {subject} {words}"))),
            "{subject} {words:?} in {verbose}"
        );
    }
    for listing in [&["list", "runs"][..], &["status"][..]] {
        let listed = said(root, listing);
        assert!(
            listed
                .lines()
                .any(|line| line.contains(&format!(" {words}  "))),
            "{words:?} in {listed}"
        );
    }
    let continuation = root_continuation(root).typed().to_string();
    let resumed = verdicts_only(&said_whatever(root, &["resume", &continuation]));
    assert!(
        resumed.contains(&format!("; ritual {words}\n")),
        "{words:?} in {resumed}"
    );
    words
}

fn said_whatever(root: &Path, arguments: &[&str]) -> String {
    String::from_utf8(giwri(root, arguments).1).unwrap()
}

fn went_wrong(root: &Path) -> Value {
    let instance = graph_instance(root);
    let report = said(root, &["--json", "report", &instance]);
    let report: Value = serde_json::from_str(&report).unwrap();
    let outcome = &report["payload"]["outcome"]["went_wrong"];
    assert_eq!(
        outcome,
        &report["payload"]["branches"][0]["outcome"]["went_wrong"]
    );
    outcome.clone()
}

/// A loop whose `fix` runs `__FIX__` with its visit's number in `N`, goes
/// round while `__AGAIN__`, and whose exhaustion `give_up` handles.
pub(super) fn fixing(fix: &str, again: &str) -> String {
    concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "fixing"
entries = ["fix"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 3
[ritual.summon.fix]
command = ["sh", "-c", "__FIX__"]
max_visits = { from = "invocation.rounds" }
again = { producer = "fix", __AGAIN__ }
input = [{ from = "fix.iteration.number", env = "N" }]
outcomes.approve = { exit = 0 }
outcomes.reject = { exit = 1 }
[ritual.summon.give_up]
command = ["true"]
when = { exhausted = "fix" }
"#
    )
    .replace("__FIX__", fix)
    .replace("__AGAIN__", again)
}

const REJECTED: &str = r#"outcome = "reject""#;

/// `fixing`, whose loop goes round when `fix` failed: `decide` reads how it
/// ended.
fn retrying(fix: &str) -> String {
    fixing(fix, "").replace(
        r#"{ producer = "fix",  }"#,
        r#"{ producer = "decide", outcome = "again" }"#,
    ) + r#"[ritual.summon.decide]
command = ["grep", "-q", "resolved", "in/fix.json"]
input = [{ from = "fix.disposition", target = "/in/fix.json", access = "read" }]
outcomes.done = { exit = 0 }
outcomes.again = { exit = 1 }
"#
}

/// Failed members a Gather counted leave no failed leaf. The run says so
/// anyway, and how many: a member whose own outcome is `fail` did its work.
#[test]
fn failed_members_a_gather_counted_are_named() {
    for (items, words, keys) in [
        (MIXED, "finished: 1 of 3 part failed", json!(["c"])),
        (
            r#"[{"id":"b","mode":"crash"},{"id":"a","mode":"crash"}]"#,
            "finished: 2 of 2 part failed",
            json!(["a", "b"]),
        ),
    ] {
        let project = project();
        let root = project.path();
        let (code, invoked) = invoke(root, &mapped(root, items), &[]);
        assert_eq!(code, ExitCode::SUCCESS, "{invoked}");
        assert_eq!(verdict(root, &invoked), words);
        assert_eq!(
            went_wrong(root),
            json!({ "steps": [{
                "node": "part",
                "scope": "",
                "disposition": "execution_failed",
                "exit_code": 3,
                "members": keys.clone(),
                "population": items.matches("id").count(),
            }] })
        );
        let first = format!(
            "giwri show {} 'part[{}]'",
            graph_instance(root),
            keys[0].as_str().unwrap()
        );
        assert!(invoked.contains(&first), "{first} in {invoked}");
        let report = said(root, &["report", "--latest"]);
        assert!(report.contains(&first), "{first} in {report}");
    }
}

/// Members that failed in different ways are told apart in the facts, in an
/// order that does not depend on which ended first, and are one clause.
#[test]
fn members_that_failed_differently_are_counted_together() {
    let project = project();
    let root = project.path();
    let items = r#"[{"id":"d","mode":"lost"},{"id":"c","mode":"four"},{"id":"b","mode":"crash"},{"id":"a","mode":"four"}]"#;
    let text = mapped(root, items).replace(
        "|| exit 3;",
        "|| exit 3; ! grep -q four in/item || exit 4; ! grep -q lost in/item || rm out/report;",
    );
    let (_, invoked) = invoke(root, &text, &[]);
    assert_eq!(verdict(root, &invoked), "finished: 4 of 4 part failed");
    let wrong = went_wrong(root);
    let told: Vec<_> = wrong["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| (&step["disposition"], &step["exit_code"], &step["members"]))
        .collect();
    assert_eq!(
        told,
        [
            (&json!("contract_failed"), &json!(0), &json!(["d"])),
            (&json!("execution_failed"), &json!(3), &json!(["b"])),
            (&json!("execution_failed"), &json!(4), &json!(["a", "c"])),
        ]
    );
}

/// A run in which nothing went wrong says that and no more, and points
/// nowhere. A rejecting answer is an answer.
#[test]
fn a_run_with_nothing_wrong_succeeded() {
    let project = project();
    let root = project.path();
    let items = r#"[{"id":"b","mode":"fail"},{"id":"a","mode":"pass"}]"#;
    let (code, invoked) = invoke(root, &mapped(root, items), &["--strict"]);
    assert_eq!(code, ExitCode::SUCCESS, "{invoked}");
    assert_eq!(verdict(root, &invoked), "succeeded");
    assert_eq!(went_wrong(root), Value::Null);
    assert!(!invoked.contains("giwri show"), "{invoked}");
}

#[test]
fn a_loop_that_used_its_last_round_is_named() {
    let project = project();
    let root = project.path();
    let (code, invoked) = invoke(root, &fixing("exit 1", REJECTED), &[]);
    assert_eq!(code, ExitCode::SUCCESS, "{invoked}");
    assert_eq!(
        verdict(root, &invoked),
        "finished: fix ran out of rounds (3 of 3)"
    );
    assert_eq!(
        went_wrong(root),
        json!({ "loops": [{ "entry": "fix", "scope": "fix#3", "budget": 3 }] })
    );
    let first = format!("giwri show {} fix#3", graph_instance(root));
    assert!(invoked.contains(&first), "{invoked}");
}

#[test]
fn a_failed_step_and_the_loop_it_exhausted_are_both_named() {
    let project = project();
    let root = project.path();
    let (_, invoked) = invoke(root, &retrying("exit 4"), &[]);
    assert_eq!(
        verdict(root, &invoked),
        "finished: fix failed (exit 4); fix ran out of rounds (3 of 3)"
    );
}

/// What a later visit repaired did not go wrong in the end, whether the
/// repair is the loop's own next visit or an enclosing loop's.
#[test]
fn a_failure_a_later_visit_repaired_is_not_mentioned() {
    let project = project();
    let root = project.path();
    let (code, invoked) = invoke(root, &retrying("test $N = 2 || exit 4"), &["--strict"]);
    assert_eq!(code, ExitCode::SUCCESS, "{invoked}");
    assert_eq!(verdict(root, &invoked), "succeeded");

    let nested = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "nested"
entries = ["outer"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 2 }
default = 2
[ritual.summon.outer]
command = ["true"]
max_visits = { from = "invocation.rounds" }
again = { producer = "close", outcome = "again" }
[ritual.summon.inner]
command = ["sh", "-c", "test $OUTER = 2"]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 1 }
when = { producer = "outer", disposition = "resolved" }
max_visits = { from = "invocation.rounds" }
again = { producer = "inner", outcome = "retry" }
input = [{ from = "outer.iteration.number", env = "OUTER" }]
[ritual.summon.close]
command = ["true"]
when = { exhausted = "inner" }
outcomes.again = { exit = 0 }
"#
    );
    let project = super::super::tests::project();
    let root = project.path();
    let (_, invoked) = invoke(root, nested, &[]);
    assert_eq!(verdict(root, &invoked), "succeeded");
}

/// A member a fail-fast stop cancelled did not go wrong: its group's result
/// says why it did not run.
#[test]
fn a_member_a_stop_cancelled_is_not_named() {
    let project = project();
    let root = project.path();
    let text = FAIL_FAST.replace("__CUT__", "");
    let (_, invoked) = invoke(root, &text, &["--max-in-flight", "1"]);
    let report = said(root, &["report", "--latest"]);
    assert!(report.contains("cancelled"), "{report}");
    assert_eq!(verdict(root, &invoked), "succeeded");
}

/// The Ritual's author names outcomes, and no name decides a verdict.
#[test]
fn renaming_every_outcome_changes_no_verdict() {
    for (approve, reject) in [
        ("approve", "reject"),
        ("failed", "ok"),
        ("error", "succeeded"),
    ] {
        let project = project();
        let root = project.path();
        let text = fixing("exit 1", REJECTED)
            .replace("outcomes.approve", &format!("outcomes.{approve}"))
            .replace("reject", reject);
        let (_, invoked) = invoke(root, &text, &[]);
        assert_eq!(
            verdict(root, &invoked),
            "finished: fix ran out of rounds (3 of 3)"
        );
    }
}

/// An end that is not a success fails the run, and the verdict names the
/// step with its exit code, whichever visit it was in.
#[test]
fn a_failed_end_is_named_with_its_exit_code() {
    let one = |command: &str| {
        format!(
            "\n{}[ritual]\nname = \"one\"\nentries = [\"build\", \"lint\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"{command}\"]\n[ritual.summon.lint]\ncommand = [\"true\"]\n",
            giwri_grammar::schema_line!()
        )
    };
    let project = project();
    let root = project.path();
    let (code, invoked) = invoke(root, &one("exit 2"), &["--entry", "build", "--strict"]);
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(
        verdict(root, &invoked),
        "failed: 0 of 1 end succeeded; build failed (exit 2)"
    );

    let project = super::super::tests::project();
    let root = project.path();
    let both = ["--entry", "build", "--entry", "lint"];
    let (code, invoked) = invoke(root, &one("exit 2"), &both);
    assert_eq!(code, ExitCode::FAILURE);
    assert_eq!(
        verdict(root, &invoked),
        "partly succeeded: 1 of 2 ends; build failed (exit 2)"
    );
}

/// `--strict` tells a finished run from one that simply succeeded, on
/// `invoke` and on a `resume` that finds no work left.
#[test]
fn strict_exits_three_for_a_run_that_only_finished() {
    let project = project();
    let root = project.path();
    let (code, invoked) = invoke(root, &fixing("exit 1", REJECTED), &["--strict"]);
    assert_eq!(code, ExitCode::from(3), "{invoked}");
    let continuation = root_continuation(root).typed().to_string();
    assert_eq!(giwri(root, &["resume", &continuation]).0, ExitCode::SUCCESS);
    let (code, stdout, _) = giwri(root, &["--json", "resume", &continuation, "--strict"]);
    assert_eq!(code, ExitCode::from(3));
    let resumed: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(
        resumed["payload"]["outcome"]["went_wrong"]["loops"][0]["entry"],
        "fix"
    );
}
