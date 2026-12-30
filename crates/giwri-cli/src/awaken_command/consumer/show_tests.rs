//! `giwri show`: what one step of a recorded run kept, read through the real
//! command line (`docs/cli-presentation-and-machine-contract.md`, "What a
//! step produced").

use super::super::tests::project;
use super::explain_tests::graph_instance;
use super::mapped_tests::{MIXED, mapped};
use super::verdict_tests::{fixing, giwri, invoke};
use serde_json::{Value, json};
use std::path::Path;
use std::process::ExitCode;

/// What `giwri invoke` of `text` says.
fn ran(root: &Path, text: &str) -> String {
    invoke(root, text, &[]).1
}

/// `giwri show --latest`'s standard output, exactly.
fn bytes(root: &Path, arguments: &[&str]) -> Vec<u8> {
    let mut all = vec!["show", "--latest"];
    all.extend(arguments);
    let (code, stdout, stderr) = giwri(root, &all);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    stdout
}

fn shown(root: &Path, arguments: &[&str]) -> String {
    String::from_utf8(bytes(root, arguments)).unwrap()
}

/// The message `giwri show --latest` refuses with, having written no bytes a
/// pipe would read.
fn refused(root: &Path, arguments: &[&str]) -> String {
    let mut all = vec!["show", "--latest"];
    all.extend(arguments);
    let (code, stdout, stderr) = giwri(root, &all);
    assert_ne!(code, ExitCode::SUCCESS);
    assert!(stdout.is_empty(), "{}", String::from_utf8_lossy(&stdout));
    stderr
}

fn facts(root: &Path, arguments: &[&str]) -> Value {
    let mut all = vec!["--json", "show", "--latest"];
    all.extend(arguments);
    let (code, stdout, stderr) = giwri(root, &all);
    assert_eq!(code, ExitCode::SUCCESS, "{stderr}");
    serde_json::from_slice::<Value>(&stdout).unwrap()["payload"].clone()
}

/// One entry, `step`, with `body` beneath it.
fn one(body: &str) -> String {
    format!(
        "\n{}[ritual]\nname = \"one\"\nentries = [\"step\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.step]\n{body}",
        giwri_grammar::schema_line!()
    )
}

/// Every step that ran, one line each, and one member by its key.
#[test]
fn a_mapped_run_lists_its_steps_and_shows_a_member() {
    let project = project();
    let root = project.path();
    ran(root, &mapped(root, MIXED));
    let listing = shown(root, &[]);
    for line in [
        "split  resolved  guide (5 bytes), items (",
        "split  resolved  guide (5 bytes), items (77 bytes)\nparts  resolved  3 members: b, a, c\npart[a]  ",
        "part[a]  resolved  pass  report (",
        "part[b]  resolved (exit 1)  fail  report (",
        "part[c]  execution_failed (exit 3)  report (",
        "collected  resolved  bad  population (directory)",
        "fold  resolved  cohort (",
    ] {
        assert!(listing.contains(line), "{line:?} in {listing}");
    }
    let instance = graph_instance(root);
    let (_, by_id, _) = giwri(root, &["show", &instance]);
    assert_eq!(String::from_utf8(by_id).unwrap(), listing);

    let member = shown(root, &["part[c]"]);
    assert!(
        member.starts_with("part[c]  execution_failed (exit 3)\n"),
        "{member}"
    );
    assert!(
        member.contains("slot report  30 bytes\n  guide{\"id\":\"c\",\"mode\":\"crash\"}\n"),
        "{member}"
    );
    // The key may be spelled as the tree spells it.
    assert_eq!(shown(root, &["part[\"c\"]"]), member);
    assert_eq!(
        bytes(root, &["part[c]", "--slot", "report"]),
        br#"guide{"id":"c","mode":"crash"}"#
    );
}

/// A name several members share lists them, and is refused with a selector.
#[test]
fn a_name_several_members_share_lists_them() {
    let project = project();
    let root = project.path();
    ran(root, &mapped(root, MIXED));
    let listing = shown(root, &["part"]);
    assert!(listing.contains("part[a]  resolved  pass"), "{listing}");
    assert!(!listing.contains("split"), "{listing}");
    let message = refused(root, &["part", "--stdout"]);
    assert!(message.contains("names several steps"), "{message}");
    assert!(message.contains("part[a], part[b], part[c]"), "{message}");
}

/// A directory is listed by path and size, and one file of it is written
/// exactly.
#[test]
fn a_population_is_listed_and_one_file_of_it_is_written() {
    let project = project();
    let root = project.path();
    ran(root, &mapped(root, MIXED));
    let gather = shown(root, &["collected"]);
    assert!(gather.starts_with("collected  resolved  bad\n"), "{gather}");
    for line in [
        "slot population  directory, ",
        "\n  index.json  ",
        "\n  0002/value  ",
    ] {
        assert!(gather.contains(line), "{line:?} in {gather}");
    }
    assert_eq!(
        bytes(root, &["collected", "--slot", "population/0002/value"]),
        bytes(root, &["part[b]", "--slot", "report"])
    );
    for (selector, words) in [
        (
            "population",
            "is a directory; add the path of one of its files: ",
        ),
        (
            "population/0002",
            "is a directory; add the path of one of its files: ",
        ),
        ("population/9999/value", "holds no '9999/value'"),
        ("population/", "holds no ''"),
        (
            "nothing",
            "has no output named 'nothing'; it has slot population",
        ),
    ] {
        let message = refused(root, &["collected", "--slot", selector]);
        assert!(message.contains(words), "{words:?} in {message}");
    }
    // A Gather runs nothing, so it has no try to choose.
    let message = refused(root, &["collected", "--try", "1"]);
    assert!(message.contains("made 0 tries"), "{message}");
    // A file has nothing beneath it.
    let message = refused(root, &["part[a]", "--slot", "report/deeper"]);
    assert!(message.contains("holds no \'deeper\'"), "{message}");

    let facts = facts(root, &["collected"]);
    let output = &facts["steps"][0]["outputs"][0];
    assert_eq!(output["name"], "population");
    assert!(
        output["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["path"] == "0002/value"),
        "{output}"
    );
}

/// `fix` is its latest visit, and `fix#1` a particular one.
#[test]
fn a_looped_step_is_named_by_its_visit() {
    let project = project();
    let root = project.path();
    let text = fixing("echo round $N; exit 1", r#"outcome = "reject""#).replace(
        "input = [{ from = \"fix.iteration.number\"",
        "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\ninput = [{ from = \"fix.iteration.number\"",
    );
    let invoked = ran(root, &text);
    assert_eq!(
        bytes(root, &["fix", "--slot", "said"]),
        b"round 3\n",
        "{invoked}"
    );
    assert_eq!(bytes(root, &["fix#3", "--slot", "said"]), b"round 3\n");
    assert_eq!(bytes(root, &["fix#1", "--stdout"]), b"round 1\n");
    let step = shown(root, &["fix"]);
    assert!(
        step.starts_with("fix#3  resolved (exit 1)  reject\n"),
        "{step}"
    );
    assert!(step.contains("stdout: the bytes of slot 'said'"), "{step}");
    let activation = facts(root, &["fix#2"])["steps"][0]["record"].clone();
    assert!(shown(root, &[activation.as_str().unwrap()]).starts_with("fix#2  "));

    let message = refused(root, &["fix#4"]);
    assert!(
        message.contains("it has give_up, fix#1, fix#2, fix#3"),
        "{message}"
    );
}

/// A failed step's own streams are what a reader came for. A step that
/// succeeded kept none, and says so.
#[test]
fn a_failed_step_shows_the_streams_that_were_kept() {
    let project = project();
    let root = project.path();
    let failing = one("command = [\"sh\", \"-c\", \"echo said; echo broken >&2; exit 7\"]\n");
    let invoked = ran(root, &failing);
    let command = invoked
        .split_once("`giwri ")
        .and_then(|(_, rest)| rest.split_once('`'))
        .unwrap()
        .0;
    let (code, stdout, _) = giwri(root, &command.split(' ').collect::<Vec<_>>());
    assert_eq!(code, ExitCode::SUCCESS);
    let step = String::from_utf8(stdout).unwrap();
    assert_eq!(
        step,
        "step  execution_failed (exit 7)\n\nstdout  5 bytes\n  said\n\nstderr  7 bytes\n  broken\n"
    );
    assert_eq!(bytes(root, &["step", "--stderr"]), b"broken\n");

    let project = super::super::tests::project();
    let root = project.path();
    ran(root, &one("command = [\"sh\", \"-c\", \"echo said\"]\n"));
    let step = shown(root, &["step"]);
    assert!(
        step.contains(
            "stdout: not kept: no slot claimed this stream, and an attempt that resolved"
        ),
        "{step}"
    );
    let message = refused(root, &["step", "--stdout"]);
    assert!(message.contains("was not kept: "), "{message}");
}

/// Every try of a retried step is its own evidence.
#[test]
fn a_try_is_chosen_by_its_number() {
    let project = project();
    let root = project.path();
    let marker = root.join("tried");
    let text = one(&format!(
        "command = [\"sh\", \"-c\", \"echo again >&2; test -e '{0}' && exit 5; touch '{0}'; exit 4\"]\nretry = {{ on = {{ kind = \"exited\", exit_code = 4 }}, attempts = 2 }}\n",
        marker.display()
    ));
    let invoked = ran(root, &text);
    assert!(invoked.contains("exit 5"), "{invoked}");
    assert!(shown(root, &["step"]).starts_with("step  execution_failed (exit 5)  try 2 of 2\n"),);
    assert!(
        shown(root, &["step", "--try", "1"])
            .starts_with("step  execution_failed (exit 4)  try 1 of 2\n"),
    );
    let message = refused(root, &["step", "--try", "3"]);
    assert!(message.contains("2 tries"), "{message}");
}

/// The headed view cannot drive a terminal, prints no more than 64 KiB of a
/// value, and never guesses at bytes that are not text. A selector is exact.
#[test]
fn the_headed_view_is_safe_and_a_selector_is_exact() {
    let project = project();
    let root = project.path();
    let text = one(concat!(
        r#"command = ["sh", "-c", "printf 'red\\033[31m\\tkept' > out/control; printf '\\377\\376' > out/binary; head -c 70000 /dev/zero | tr '\\0' x > out/long; : > out/empty"]"#,
        "\nbinding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.control = { path = \"/out/control\", kind = \"file\" }\n",
        "slots.binary = { path = \"/out/binary\", kind = \"file\" }\n",
        "slots.long = { path = \"/out/long\", kind = \"file\" }\n",
        "slots.empty = { path = \"/out/empty\", kind = \"file\" }\n",
    ));
    let invoked = ran(root, &text);
    assert!(invoked.contains("succeeded"), "{invoked}");
    let step = shown(root, &["step"]);
    assert!(step.contains("  red\\u{1b}[31m\tkept\n"), "{step}");
    assert!(!step.contains('\u{1b}'));
    assert!(
        step.contains("slot binary  2 bytes, not text: file-content:"),
        "{step}"
    );
    assert!(step.contains("slot empty  0 bytes\n"), "{step}");
    assert!(
        step.contains("  … 4464 bytes more; `--slot long` writes all of it\n"),
        "{}",
        step.len()
    );
    assert_eq!(
        bytes(root, &["step", "--slot", "control"]),
        b"red\x1b[31m\tkept"
    );
    assert_eq!(bytes(root, &["step", "--slot", "binary"]), b"\xff\xfe");
    assert_eq!(bytes(root, &["step", "--slot", "long"]).len(), 70000);
    assert_eq!(bytes(root, &["step", "--slot", "empty"]), b"");
}

/// What a failed step did not produce says why, and what is no longer stored
/// says that rather than looking empty.
#[test]
fn an_unmade_slot_and_a_missing_value_each_say_so() {
    let project = project();
    let root = project.path();
    let text = one(concat!(
        "command = [\"sh\", \"-c\", \"printf kept > out/made\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.made = { path = \"/out/made\", kind = \"file\" }\n",
        "slots.unmade = { path = \"/out/unmade\", kind = \"file\" }\n",
    ));
    ran(root, &text);
    let step = shown(root, &["step"]);
    assert!(
        step.starts_with("step  contract_failed (slot_missing)\n"),
        "{step}"
    );
    assert!(step.contains("slot unmade: not kept: "), "{step}");
    assert!(step.contains("slot made  4 bytes\n  kept\n"), "{step}");
    let message = refused(root, &["step", "--slot", "unmade"]);
    assert!(message.contains("was not kept: "), "{message}");

    let facts = facts(root, &["step"]);
    let outputs = facts["steps"][0]["outputs"].as_array().unwrap();
    let made = outputs
        .iter()
        .find(|output| output["name"] == "made")
        .unwrap();
    let digest: giwri_domain::ContentDigest = made["content"].as_str().unwrap().parse().unwrap();
    let removed = remove_object(root, &digest);
    assert!(removed, "the value is stored");
    let step = shown(root, &["step"]);
    assert!(
        step.contains("slot made: not kept: its bytes are no longer in this project's store"),
        "{step}"
    );
    let message = refused(root, &["step", "--slot", "made"]);
    assert!(message.contains("was not kept: "), "{message}");
}

/// So do a stream, and a file inside a directory that is still there.
#[test]
fn a_missing_stream_or_file_says_so() {
    let project = project();
    let root = project.path();
    ran(root, &mapped(root, MIXED));
    let file = facts(root, &["collected"])["steps"][0]["outputs"][0]["files"][0].clone();
    assert_eq!(file["path"], "0001/value");
    assert!(remove_object(
        root,
        &file["content"].as_str().unwrap().parse().unwrap()
    ));
    let message = refused(root, &["collected", "--slot", "population/0001/value"]);
    assert!(
        message.contains("was not kept: its bytes are no longer"),
        "{message}"
    );

    let project = super::super::tests::project();
    let root = project.path();
    ran(
        root,
        &one("command = [\"sh\", \"-c\", \"echo broken >&2; exit 7\"]\n"),
    );
    let stderr = facts(root, &["step"])["steps"][0]["outputs"][1].clone();
    assert!(remove_object(
        root,
        &stderr["content"].as_str().unwrap().parse().unwrap()
    ));
    let step = shown(root, &["step"]);
    assert!(
        step.contains("stderr: not kept: its bytes are no longer in this project's store"),
        "{step}"
    );
}

/// Removes the stored object `digest` names, as a reclaim elsewhere would.
fn remove_object(root: &Path, digest: &giwri_domain::ContentDigest) -> bool {
    use giwri_store::PhysicalObjectStore as _;
    giwri_store::LocalObjectStore::open_existing(root)
        .unwrap()
        .unwrap()
        .remove(&giwri_store::physical_identity(digest))
        .unwrap()
}

/// A boundary Capture's tree is its slot, and a Publish keeps nothing.
#[test]
fn boundary_steps_show_what_they_have() {
    let project = project();
    let root = project.path();
    std::fs::create_dir_all(root.join("incoming/deep")).unwrap();
    std::fs::write(root.join("incoming/note"), "captured").unwrap();
    std::fs::write(root.join("incoming/deep/er"), "below").unwrap();
    let invoked = ran(root, super::boundary_tests::CROSSINGS);
    let step = shown(root, &["observe"]);
    assert!(
        step.contains("slot tree  directory, 2 files\n"),
        "{step}\n{invoked}"
    );
    assert!(step.contains("\n  note  8 bytes\n"), "{step}");
    assert_eq!(
        bytes(root, &["observe", "--slot", "tree/note"]),
        b"captured"
    );
    assert_eq!(
        bytes(root, &["observe", "--slot", "tree/deep/er"]),
        b"below"
    );
    assert_eq!(
        shown(root, &["release"]),
        "release  resolved\n\nIt kept no output.\n"
    );
}

/// Reading creates and changes nothing, and is answered while a run holds the
/// registry.
#[test]
fn showing_changes_no_file_and_is_answered_during_a_run() {
    let project = project();
    let root = project.path();
    ran(
        root,
        &one("command = [\"sh\", \"-c\", \"echo broken >&2; exit 7\"]\n"),
    );
    let content = std::sync::Arc::new(giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::open_existing(root)
            .unwrap()
            .unwrap(),
    ));
    let held = giwri_store::DurableRecordRegistry::create(root, content).unwrap();
    let before = files(root);
    assert_eq!(bytes(root, &["step", "--stderr"]), b"broken\n");
    shown(root, &[]);
    assert!(files(root) == before, "a file changed");
    drop(held);
}

fn files(root: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut open = vec![root.to_owned()];
    while let Some(directory) = open.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// The two positions mean a run and a step, or with `--latest` a step alone;
/// anything else is refused with what to write.
#[test]
fn a_misplaced_argument_is_refused_with_the_right_command() {
    let project = project();
    let root = project.path();
    ran(root, &one("command = [\"true\"]\n"));
    let instance = graph_instance(root);
    for (arguments, words) in [
        (vec!["show", "step"], "giwri show --latest step"),
        (
            vec!["show", "--latest", &instance, "step"],
            "without `--latest`",
        ),
        (vec!["show", "--latest", "--stdout"], "name the step"),
        (vec!["show", "--latest", "--try", "1"], "name the step"),
        (
            vec!["--json", "show", "--latest", "step", "--stdout"],
            "without `--json`",
        ),
    ] {
        let (code, stdout, stderr) = giwri(root, &arguments);
        assert_ne!(code, ExitCode::SUCCESS, "{arguments:?}");
        let said = String::from_utf8(stdout).unwrap() + &stderr;
        assert!(said.contains(words), "{words:?} in {said}");
    }
    // Outside a project there is no history to show.
    let elsewhere = tempfile::tempdir().unwrap();
    let (code, _, stderr) = giwri(elsewhere.path(), &["show", "--latest", "step"]);
    assert_ne!(code, ExitCode::SUCCESS);
    assert!(stderr.contains("giwri init"), "{stderr}");
    // With no run named, the runs are listed, as `report` lists them.
    let (_, listed, _) = giwri(root, &["show"]);
    let (_, runs, _) = giwri(root, &["list", "runs"]);
    assert_eq!(listed, runs);
}

/// `--json` is the facts, never the bytes.
#[test]
fn the_facts_carry_identities_and_sizes() {
    let project = project();
    let root = project.path();
    ran(
        root,
        &one("command = [\"sh\", \"-c\", \"echo broken >&2; exit 7\"]\n"),
    );
    let facts = facts(root, &["step"]);
    assert_eq!(facts["graph_instance"], json!(graph_instance(root)));
    let step = &facts["steps"][0];
    assert_eq!(step["step"], "step");
    assert_eq!(step["disposition"], "execution_failed");
    assert_eq!(step["try"]["exit_code"], 7);
    assert_eq!(step["try"]["detail"], "nonzero_exit");
    let stderr = step["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|output| output["name"] == "stderr")
        .unwrap();
    assert_eq!(stderr["bytes"], 7);
    assert!(
        stderr["content"]
            .as_str()
            .unwrap()
            .starts_with("file-content:")
    );
}

/// A long stream keeps its two ends. The reader is told that the middle is
/// gone, and a selector writes both ends and says so apart from the bytes.
#[test]
fn a_stream_with_its_middle_gone_says_so() {
    let project = project();
    let root = project.path();
    let text = one(
        "command = [\"sh\", \"-c\", \"{ echo first; head -c 3000000 /dev/zero | tr '\\\\0' x; echo; echo last; } >&2; exit 7\"]\n",
    );
    ran(root, &text);
    let step = shown(root, &["step"]);
    assert!(step.contains("\n  first\n"), "{}", step.len());
    assert!(step.contains("the middle of this stream was not kept"));
    assert!(step.ends_with("x\n  last\n"));
    let (code, stdout, stderr) = giwri(root, &["show", "--latest", "step", "--stderr"]);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(stdout.starts_with(b"first\n") && stdout.ends_with(b"x\nlast\n"));
    assert!(
        stderr.contains("the middle of this stream was not kept"),
        "{stderr}"
    );
    let stream = facts(root, &["step"])["steps"][0]["outputs"][1].clone();
    assert_eq!(stream["bytes"], json!(stdout.len()));
}

/// `why` gives the exit code, and points to what the step kept.
#[test]
fn why_gives_the_exit_code_and_points_to_show() {
    let project = project();
    let root = project.path();
    let failing = one("command = [\"sh\", \"-c\", \"exit 7\"]\n");
    ran(root, &failing);
    let step = facts(root, &["step"])["steps"][0].clone();
    let (activation, waking) = (
        step["record"].as_str().unwrap(),
        step["try"]["waking"].as_str().unwrap(),
    );
    // It failed without a word, which is not the same as words withheld.
    let shown = shown(root, &["step"]);
    assert!(
        shown.ends_with("stderr: not kept: the step wrote nothing to it\n"),
        "{shown}"
    );
    let why = |arguments: &[&str]| String::from_utf8(giwri(root, arguments).1).unwrap();
    let answer = why(&["why", "activation", activation]);
    assert!(
        answer.contains("ended 'execution_failed' (exit 7)"),
        "{answer}"
    );
    let command = format!("giwri show {} {activation}", graph_instance(root));
    assert!(answer.contains(&command), "{answer}");
    let answer = why(&["why", "waking", waking]);
    assert!(
        answer.contains("execution_failed (nonzero_exit, exit 7) after "),
        "{answer}"
    );
    let answer: Value = serde_json::from_str(&why(&["--json", "why", "waking", waking])).unwrap();
    assert_eq!(answer["payload"]["result"]["exit_code"], 7);
}
