//! Execute the shipped feature-loop example (plan §2.3) through the actual CLI binary.

#![cfg(unix)]

#[path = "support/shipped_example.rs"]
mod shipped_example;

use assert_cmd::Command;
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::{
    AdmissionRecord, ExhaustionRecord, LoopVisitParent, LoopVisitRecord, RecordDecodeError,
};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

fn family<T>(
    root: &Path,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode)
        .expect("the recorded family is readable")
}

fn giwri_json(root: &Path, args: &[&str]) -> (bool, serde_json::Value) {
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--json")
        .arg("--project")
        .arg(root)
        .args(args)
        .output()
        .expect("the actual binary runs");
    let envelope = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "the CLI emits a JSON envelope: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    (output.status.success(), envelope)
}

/// The example as it ships, run with `arguments`.
fn run(arguments: &[&str]) -> (TempDir, bool, serde_json::Value) {
    run_edited(arguments, str::to_owned)
}

/// The example with its Ritual's text changed by `edit`.
fn run_edited(
    arguments: &[&str],
    edit: impl FnOnce(&str) -> String,
) -> (TempDir, bool, serde_json::Value) {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::create_dir(root.join("src")).expect("the source directory");
    let shipped_ritual = edit(&shipped_example::on_the_local_runtime(include_str!(
        "../../../examples/feature-loop/ritual.toml"
    )));
    for (name, text) in [
        (
            "giwri.toml",
            include_str!("../../../examples/feature-loop/giwri.toml"),
        ),
        ("ritual.toml", &shipped_ritual),
        (
            "src/greeting.txt",
            include_str!("../../../examples/feature-loop/src/greeting.txt"),
        ),
    ] {
        fs::write(root.join(name), text).expect("the example file is written");
    }
    let ritual = root.join("ritual.toml");
    let mut args = vec![
        "invoke",
        ritual.to_str().expect("a UTF-8 Ritual path"),
        "--unsandboxed",
        "--unlinked",
    ];
    for argument in arguments {
        args.extend(["--argument", argument]);
    }
    let (success, envelope) = giwri_json(root, &args);
    (project, success, envelope)
}

fn attempted(envelope: &serde_json::Value, summon: &str) -> usize {
    envelope["payload"]["visits"]
        .as_array()
        .expect("the execution reports its visits")
        .iter()
        .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
        .count()
}

fn leaves(envelope: &serde_json::Value) -> Vec<(String, String, String)> {
    envelope["payload"]["outcome"]["leaves"]
        .as_array()
        .expect("the outcome lists its leaves")
        .iter()
        .map(|leaf| {
            let text = |key: &str| leaf[key].as_str().expect("a leaf member").to_owned();
            (text("node"), text("scope"), text("class"))
        })
        .collect()
}

/// The visits of `entry`, in ordinal order within each parent.
fn visits_of(visits: &[LoopVisitRecord], entry: &str) -> Vec<LoopVisitRecord> {
    let mut found: Vec<_> = visits
        .iter()
        .filter(|visit| visit.cycle_entry().as_str() == entry)
        .cloned()
        .collect();
    found.sort_by_key(LoopVisitRecord::ordinal);
    found
}

/// The pinned inputs `why activation` reports for the decision that admitted
/// `summon` at exactly this visit path (its own visit included).
fn admitted_inputs(
    root: &Path,
    decisions: &[AdmissionRecord],
    summon: &str,
    path: &[RecordId],
) -> serde_json::Value {
    let decision = decisions
        .iter()
        .find(|decision| {
            // A loop entry's key names its parent path; the visit it mints
            // completes its own.
            let own: Vec<RecordId> = decision
                .key()
                .scope_path()
                .iter()
                .copied()
                .chain(decision.visit())
                .collect();
            decision.key().consumer().as_str() == summon && own == path
        })
        .expect("the Summon was admitted at that visit path");
    inputs_of(root, decision)
}

fn inputs_of(root: &Path, decision: &AdmissionRecord) -> serde_json::Value {
    let (explained, why) = giwri_json(
        root,
        &[
            "why",
            "activation",
            &decision.activation().as_uuid().to_string(),
        ],
    );
    assert!(explained, "{why}");
    why["payload"]["provenance"]["admission"]["inputs"].clone()
}

/// Each recorded resolution of `summon`: its label set and how it was
/// selected (spelled for sorting), sorted.
fn selections(root: &Path, summon: &str) -> Vec<(Vec<String>, String)> {
    let activations: Vec<_> = family(
        root,
        RecordKind::Activation,
        giwri_engine::ActivationRecord::decode,
    )
    .into_iter()
    .filter(|activation| activation.summon().as_str() == summon)
    .map(|activation| activation.id().as_uuid())
    .collect();
    let mut found: Vec<_> = family(
        root,
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .into_iter()
    .filter(|facts| activations.contains(&facts.activation().as_uuid()))
    .map(|facts| {
        (
            facts
                .outcomes()
                .into_iter()
                .flatten()
                .map(ToString::to_string)
                .collect(),
            format!("{:?}", facts.outcome_selection()),
        )
    })
    .collect();
    found.sort();
    found
}

/// `count` value-selected resolutions of `summon` with each of `labels`.
fn valued(labels: &[(&[&str], usize)]) -> Vec<(Vec<String>, String)> {
    let mut expected: Vec<_> = labels
        .iter()
        .flat_map(|(labels, count)| {
            std::iter::repeat_n(
                (
                    labels.iter().map(|label| (*label).to_owned()).collect(),
                    format!("{:?}", Some(giwri_engine::OutcomeSelectionEvidence::Value)),
                ),
                *count,
            )
        })
        .collect();
    expected.sort();
    expected
}

/// Nothing to review is nothing to object to: the first attempt whose tests
/// pass is delivered, rather than retried until the budget is spent.
#[test]
fn no_groups_to_review_delivers_without_another_attempt() {
    let (_project, success, envelope) = run_edited(&[], |ritual| {
        let start = ritual
            .find("printf '[{")
            .expect("`split` prints its groups");
        let end = start + ritual[start..].find(" > out").expect("into a file");
        format!("{}printf '[]'{}", &ritual[..start], &ritual[end..])
    });
    assert!(success, "{envelope}");
    assert_eq!(
        leaves(&envelope),
        [("deliver".to_owned(), String::new(), "success".to_owned())],
        "{envelope}"
    );
    for (summon, expected) in [("implement", 2), ("split", 1), ("code_review", 0)] {
        assert_eq!(attempted(&envelope, summon), expected, "{summon}");
    }
}

#[test]
fn one_scripted_feature_round_plans_retries_and_delivers() {
    let (project, success, envelope) = run(&[]);
    let root = project.path();
    assert!(success, "the scripted round delivers: {envelope}");
    assert_eq!(
        leaves(&envelope),
        [("deliver".to_owned(), String::new(), "success".to_owned())],
        "{envelope}"
    );
    for (summon, expected) in [
        ("prep", 1),
        ("plan", 2),
        ("plan_check", 2),
        ("implement", 3),
        ("split", 2),
        ("code_review", 4),
        ("review", 1),
        ("deliver", 1),
        ("escalate", 0),
    ] {
        assert_eq!(
            attempted(&envelope, summon),
            expected,
            "{summon}: {envelope}"
        );
    }
    // The failing suite runs on every attempt. The others run on attempts 2
    // and 3, and on attempt 1 only if they started before the stop.
    assert_eq!(attempted(&envelope, "integration_tests"), 3, "{envelope}");
    for suite in ["unit_tests", "e2e_tests"] {
        assert!(
            (2..=3).contains(&attempted(&envelope, suite)),
            "{suite}: {envelope}"
        );
    }

    // Every agent gate selects its labels from its JSON verdict.
    for (summon, expected) in [
        ("plan_check", valued(&[(&["ready"], 1), (&["revise"], 1)])),
        (
            "code_review",
            valued(&[(&["approve"], 3), (&["changes"], 1)]),
        ),
        ("review", valued(&[(&["accept"], 1)])),
    ] {
        assert_eq!(selections(root, summon), expected, "{summon}");
    }

    // Both inner loops are nested in the one feature round.
    let visits = family(root, RecordKind::LoopVisit, LoopVisitRecord::decode);
    let [prep] = visits_of(&visits, "prep")
        .try_into()
        .expect("one feature round");
    assert_eq!(prep.parent(), LoopVisitParent::Root);
    let plans = visits_of(&visits, "plan");
    let implements = visits_of(&visits, "implement");
    assert_eq!(plans.len(), 2);
    assert_eq!(implements.len(), 3);
    assert!(
        plans
            .iter()
            .chain(&implements)
            .all(|visit| visit.parent() == LoopVisitParent::Visit(prep.id()))
    );

    // `plan#1` has no previous check notes; `plan#2` receives `plan#1`'s,
    // resolved as a previous-visit input.
    let decisions = family(root, RecordKind::AdmissionDecision, AdmissionRecord::decode);
    let first = admitted_inputs(root, &decisions, "plan", &[prep.id(), plans[0].id()]);
    assert_eq!(first[1]["kind"], "absent", "{first}");
    let second = admitted_inputs(root, &decisions, "plan", &[prep.id(), plans[1].id()]);
    assert_eq!(second[1]["fact"]["of"], "plan_check", "{second}");
    assert_eq!(second[1]["resolution"], "previous_visit", "{second}");
    // Attempt 2 is a retry: it receives attempt 1's group result.
    let retry = admitted_inputs(
        root,
        &decisions,
        "implement",
        &[prep.id(), implements[1].id()],
    );
    assert_eq!(retry[2]["fact"]["of"], "test_shards", "{retry}");
    assert_eq!(retry[2]["resolution"], "previous_visit", "{retry}");
    // Attempt 3 receives attempt 2's whole review population.
    let reviewed = admitted_inputs(
        root,
        &decisions,
        "implement",
        &[prep.id(), implements[2].id()],
    );
    assert_eq!(
        reviewed[6]["fact"]["of"], "code_review_results",
        "{reviewed}"
    );
    assert_eq!(reviewed[6]["resolution"], "previous_visit", "{reviewed}");
    let start = admitted_inputs(
        root,
        &decisions,
        "implement",
        &[prep.id(), implements[0].id()],
    );
    assert_eq!(start[2]["kind"], "absent", "{start}");
}

#[test]
fn a_second_feature_round_restarts_the_inner_loops_with_fresh_budgets() {
    let (project, success, envelope) = run(&["accept_round=2"]);
    let root = project.path();
    assert!(success, "the second round delivers: {envelope}");
    for (summon, expected) in [
        ("prep", 2),
        ("plan", 4),
        ("implement", 6),
        ("review", 2),
        ("deliver", 1),
    ] {
        assert_eq!(
            attempted(&envelope, summon),
            expected,
            "{summon}: {envelope}"
        );
    }
    let visits = family(root, RecordKind::LoopVisit, LoopVisitRecord::decode);
    let rounds = visits_of(&visits, "prep");
    assert_eq!(rounds.len(), 2);
    let second_round: Vec<_> = visits_of(&visits, "plan")
        .into_iter()
        .filter(|visit| visit.parent() == LoopVisitParent::Visit(rounds[1].id()))
        .collect();
    assert_eq!(
        second_round
            .iter()
            .map(LoopVisitRecord::ordinal)
            .collect::<Vec<_>>(),
        [1, 2],
        "planning restarts at visit 1 in the second feature round"
    );
    // `prep#2/plan#1` starts from `prep#2`'s brief, and its previous-visit
    // input is absent again: the walk never leaves the feature round.
    let decisions = family(root, RecordKind::AdmissionDecision, AdmissionRecord::decode);
    let second_prep = decisions
        .iter()
        .find(|decision| {
            decision.key().consumer().as_str() == "prep" && decision.visit() == Some(rounds[1].id())
        })
        .expect("prep#2 was admitted");
    let brief = second_prep.activation();
    let restart = admitted_inputs(
        root,
        &decisions,
        "plan",
        &[rounds[1].id(), second_round[0].id()],
    );
    assert_eq!(restart[0]["fact"]["fact"], brief.to_string(), "{restart}");
    assert_eq!(restart[1]["kind"], "absent", "{restart}");
    // `prep#2` receives the outer review's feedback as its state.
    let feedback = inputs_of(root, second_prep);
    assert_eq!(feedback[0]["fact"]["of"], "review", "{feedback}");
    assert_eq!(feedback[0]["resolution"], "previous_visit", "{feedback}");
}

#[test]
fn exhaustion_is_escalated_inside_a_round_and_unhandled_outside_it() {
    let (project, success, envelope) = run(&["impl_rounds=1"]);
    assert!(
        success,
        "escalation handles the inner exhaustion: {envelope}"
    );
    assert_eq!(
        leaves(&envelope),
        [("escalate".to_owned(), String::new(), "success".to_owned())],
        "{envelope}"
    );
    assert_eq!(attempted(&envelope, "implement"), 1, "{envelope}");
    assert_eq!(attempted(&envelope, "review"), 0, "{envelope}");
    let [exhaustion] = family(
        project.path(),
        RecordKind::Exhaustion,
        ExhaustionRecord::decode,
    )
    .try_into()
    .expect("one exhaustion");
    assert_eq!(exhaustion.loop_entry().as_str(), "implement");

    // Planning out of rounds is handled by `implement` itself.
    let (_project, success, envelope) = run(&["plan_rounds=1"]);
    assert!(success, "{envelope}");
    assert_eq!(attempted(&envelope, "plan"), 1, "{envelope}");
    assert_eq!(attempted(&envelope, "implement"), 3, "{envelope}");

    // Nothing handles the outer loop running out of rounds.
    let (_project, success, envelope) = run(&["accept_round=2", "feature_rounds=1"]);
    assert!(
        !success,
        "an unhandled exhaustion fails the run: {envelope}"
    );
    assert_eq!(
        leaves(&envelope),
        [(
            "prep".to_owned(),
            "prep#1".to_owned(),
            "exhausted".to_owned()
        )],
        "{envelope}"
    );
    assert_eq!(envelope["payload"]["outcome"]["exhausted"], 1, "{envelope}");
}
