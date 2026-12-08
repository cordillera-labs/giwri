//! Real-binary coverage for value-selected outcome contracts: a gate whose
//! labels come from a JSON value it produced (plan
//! `2026-11-29-value-selector-outcomes-runtime.md` item 1.8), from a file or
//! from its standard output.

#![cfg(unix)]

use assert_cmd::Command;
use giwri_domain::{Disposition, RecordKind};
use giwri_engine::{
    ActivationRecord, ActivationResolutionFacts, DetailCode, MissReason, OutcomeSelectionEvidence,
    RecordDecodeError, ReuseAnswer, ReuseDecision, WakingResultConditionFacts,
};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

const RITUAL: &str = include_str!("fixtures/admission-value-outcomes.toml");

fn toml_string(script: &str) -> String {
    script.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The fixture with `gate` running `script`, and `reuse` in its table.
fn ritual(script: &str, reuse: &str) -> String {
    RITUAL
        .replace("__GATE__", &toml_string(script))
        .replace("__REUSE__", reuse)
}

/// The fixture with `gate`'s verdict read from its standard output rather
/// than from a file, and `gate` running `script`.
fn stdout_ritual(script: &str) -> String {
    let file = r#"slots.verdict = { path = "/out/verdict.json", kind = "json","#;
    assert!(RITUAL.contains(file));
    ritual(script, "").replace(
        file,
        r#"slots.verdict = { stream = "stdout", kind = "json","#,
    )
}

/// `giwri resume` of the one root continuation finds the run settled.
fn resumes_with_no_work(root: &Path) {
    let continuations: Vec<_> = bodies(root, RecordKind::ExecutionContinuation)
        .iter()
        .map(|bytes| {
            giwri_engine::ExecutionContinuationRecord::decode(bytes)
                .expect("a continuation decodes")
                .id()
                .to_string()
        })
        .collect();
    let [continuation] = continuations.as_slice() else {
        panic!("one root continuation: {continuations:?}");
    };
    let (resumed, resume) = giwri_json(root, &["resume", continuation]);
    assert!(resumed, "{resume}");
    assert_eq!(resume["payload"]["resume"]["no_work"], true, "{resume}");
}

/// A gate that writes `verdict` as its JSON verdict and exits 0.
fn writes(verdict: &str) -> String {
    format!("printf '%s' '{verdict}' > out/verdict.json")
}

fn giwri_json(root: &Path, args: &[&str]) -> (bool, Value) {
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

/// Run `text` as a fresh project's Ritual.
fn awaken(text: &str) -> (TempDir, bool, Value) {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"value-outcomes\"\n[capture]\ninclude = []\n"),
    )
    .expect("the project configuration is written");
    fs::write(root.join("ritual.toml"), text).expect("the Ritual is written");
    let ritual = root.join("ritual.toml");
    let (success, envelope) = giwri_json(
        root,
        &[
            "invoke",
            ritual.to_str().expect("a UTF-8 Ritual path"),
            "--unsandboxed",
            "--unlinked",
        ],
    );
    (project, success, envelope)
}

fn attempted(envelope: &Value, summon: &str) -> usize {
    envelope["payload"]["visits"]
        .as_array()
        .expect("the execution reports its visits")
        .iter()
        .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
        .count()
}

fn bodies(root: &Path, kind: RecordKind) -> Vec<Vec<u8>> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, |bytes| {
        Ok::<_, RecordDecodeError>(bytes.to_vec())
    })
    .expect("the recorded family is readable")
}

/// The one Activation of `summon`.
fn activation_of(root: &Path, summon: &str) -> giwri_domain::ActivationId {
    let found: Vec<_> = bodies(root, RecordKind::Activation)
        .iter()
        .map(|bytes| ActivationRecord::decode(bytes).expect("an Activation decodes"))
        .filter(|activation| activation.summon().as_str() == summon)
        .collect();
    let [activation] = found.as_slice() else {
        panic!("one Activation of {summon}: {found:?}");
    };
    giwri_domain::ActivationId::from_uuid(activation.id().as_uuid()).expect("an Activation id")
}

/// The gate's governing classification: its disposition and detail code.
fn classified(root: &Path) -> (Disposition, Option<DetailCode>) {
    let gate = activation_of(root, "gate");
    let results: Vec<_> = bodies(root, RecordKind::WakingResult)
        .iter()
        .map(|bytes| WakingResultConditionFacts::decode(bytes).expect("a WakingResult decodes"))
        .filter(|result| result.activation() == gate)
        .collect();
    let [result] = results.as_slice() else {
        panic!("one attempt of the gate: {results:?}");
    };
    (
        result.classification().disposition(),
        result
            .classification()
            .detail()
            .map(giwri_engine::DispositionDetail::code),
    )
}

/// The gate's recorded resolution: its label set and selection evidence.
fn resolved(root: &Path) -> Option<(BTreeSet<String>, Option<OutcomeSelectionEvidence>)> {
    let gate = activation_of(root, "gate");
    bodies(root, RecordKind::ActivationResolution)
        .iter()
        .map(|bytes| ActivationResolutionFacts::decode(bytes).expect("a resolution decodes"))
        .find(|facts| facts.activation() == gate)
        .map(|facts| {
            (
                facts
                    .outcomes()
                    .expect("a schema-4 resolution states its label set")
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                facts.outcome_selection(),
            )
        })
}

/// The resolution a value-selected `names` records.
fn labels(names: &[&str]) -> (BTreeSet<String>, Option<OutcomeSelectionEvidence>) {
    (
        names.iter().map(|name| (*name).to_owned()).collect(),
        Some(OutcomeSelectionEvidence::Value),
    )
}

/// (a) A file JSON verdict routes the `when` consumers of the selected
/// label only.
#[test]
fn a_file_verdict_routes_only_the_selected_labels_consumers() {
    let (project, success, envelope) =
        awaken(&ritual(&writes(r#"{"decision":"go","score":10}"#), ""));
    assert!(success, "{envelope}");
    assert_eq!(resolved(project.path()), Some(labels(&["go"])));
    for (summon, expected) in [("on_go", 1), ("either", 1), ("on_hold", 0), ("on_high", 0)] {
        assert_eq!(
            attempted(&envelope, summon),
            expected,
            "{summon}: {envelope}"
        );
    }
}

/// (b) A stdout JSON verdict selects the outcome exactly as a file one does,
/// and the run's records decode, so it resumes settled.
#[test]
fn a_stdout_verdict_selects_the_outcome() {
    let (project, success, envelope) = awaken(&stdout_ritual(
        r#"printf '%s' '{ "decision" : "go", "score" : 90 }'"#,
    ));
    assert!(success, "{envelope}");
    assert_eq!(resolved(project.path()), Some(labels(&["go", "high"])));
    for (summon, expected) in [("on_go", 1), ("on_high", 1), ("either", 1), ("on_hold", 0)] {
        assert_eq!(
            attempted(&envelope, summon),
            expected,
            "{summon}: {envelope}"
        );
    }
    resumes_with_no_work(project.path());
}

/// A stdout verdict is validated as a file one is: malformed JSON, or JSON
/// outside the declared shape, is `slot_adapter_failed` with no label set.
#[test]
fn a_stdout_verdict_the_adapter_refuses_is_an_adapter_failure() {
    for script in [
        "printf 'not json'",
        r#"printf '%s' '{"decision":"maybe","score":10}'"#,
    ] {
        let (project, _, envelope) = awaken(&stdout_ritual(script));
        assert_eq!(
            classified(project.path()),
            (
                Disposition::ContractFailed,
                Some(DetailCode::SlotAdapterFailed)
            ),
            "{script}: {envelope}"
        );
        assert_eq!(resolved(project.path()), None, "{script}");
        assert_eq!(attempted(&envelope, "either"), 0, "{envelope}");
    }
}

/// (c) Two value labels co-hold, and each consumer is admitted exactly
/// once — `either`, which both admit, included.
#[test]
fn co_holding_value_labels_admit_each_consumer_once() {
    let (project, success, envelope) =
        awaken(&ritual(&writes(r#"{"decision":"go","score":90}"#), ""));
    assert!(success, "{envelope}");
    assert_eq!(resolved(project.path()), Some(labels(&["go", "high"])));
    for (summon, expected) in [("on_go", 1), ("on_high", 1), ("either", 1), ("on_hold", 0)] {
        assert_eq!(
            attempted(&envelope, summon),
            expected,
            "{summon}: {envelope}"
        );
    }
}

/// (d) No comparison holds: a resolved gate with the empty set, every label
/// consumer excluded, and the gate itself the one leaf at quiescence.
#[test]
fn no_matching_comparison_resolves_with_the_empty_set() {
    let (project, success, envelope) =
        awaken(&ritual(&writes(r#"{"decision":"stop","score":10}"#), ""));
    assert!(success, "{envelope}");
    assert_eq!(classified(project.path()), (Disposition::Resolved, None));
    assert_eq!(resolved(project.path()), Some(labels(&[])));
    for summon in ["on_go", "on_hold", "on_high", "either"] {
        assert_eq!(attempted(&envelope, summon), 0, "{summon}: {envelope}");
    }
    let outcome = &envelope["payload"]["outcome"];
    assert_eq!(outcome["frontier"], "closed", "{envelope}");
    let [leaf] = outcome["leaves"].as_array().expect("leaves").as_slice() else {
        panic!("one leaf: {envelope}");
    };
    assert_eq!(leaf["node"], "gate", "{envelope}");
    assert_eq!(leaf["class"], "success", "{envelope}");
}

/// (e) A verdict the JSON adapter refuses — malformed, or outside its
/// declared shape — is `slot_adapter_failed`, with no label set.
#[test]
fn a_verdict_the_adapter_refuses_is_an_adapter_failure() {
    for script in [
        "printf 'not json' > out/verdict.json".to_owned(),
        writes(r#"{"decision":"maybe","score":10}"#),
        writes(r#"{"decision":"go"}"#),
    ] {
        let (project, _, envelope) = awaken(&ritual(&script, ""));
        assert_eq!(
            classified(project.path()),
            (
                Disposition::ContractFailed,
                Some(DetailCode::SlotAdapterFailed)
            ),
            "{script}: {envelope}"
        );
        assert_eq!(resolved(project.path()), None, "{script}");
        assert_eq!(attempted(&envelope, "either"), 0, "{envelope}");
    }
}

/// (f) A missing verdict is `slot_missing`, never an empty set.
#[test]
fn a_missing_verdict_is_a_missing_slot() {
    let (project, _, envelope) = awaken(&ritual("true", ""));
    assert_eq!(
        classified(project.path()),
        (Disposition::ContractFailed, Some(DetailCode::SlotMissing)),
        "{envelope}"
    );
    assert_eq!(resolved(project.path()), None);
}

/// (g) A value gate requires exit 0: a nonzero exit is `execution_failed`
/// with `nonzero_exit`, even with a valid matching verdict.
#[test]
fn a_nonzero_exit_on_a_value_gate_is_an_execution_failure() {
    let script = format!("{}; exit 3", writes(r#"{"decision":"go","score":90}"#));
    let (project, _, envelope) = awaken(&ritual(&script, ""));
    assert_eq!(
        classified(project.path()),
        (Disposition::ExecutionFailed, Some(DetailCode::NonzeroExit)),
        "{envelope}"
    );
    assert_eq!(resolved(project.path()), None);
    assert_eq!(attempted(&envelope, "on_go"), 0, "{envelope}");
}

/// (h) A selected label's outcome-specific slot is missing: the whole
/// result is `contract_failed`.
#[test]
fn a_selected_labels_missing_slot_fails_the_result() {
    let (project, _, envelope) = awaken(&ritual(&writes(r#"{"decision":"hold","score":10}"#), ""));
    assert_eq!(
        classified(project.path()),
        (Disposition::ContractFailed, Some(DetailCode::SlotMissing)),
        "{envelope}"
    );
    assert_eq!(resolved(project.path()), None);
    assert_eq!(attempted(&envelope, "on_hold"), 0, "{envelope}");
}

/// (i) `reuse = "exact"` on a value gate runs. The bootstrap Runtime has no
/// strong realization identity, so the recorded decision is the
/// `weak_runtime_identity` miss, with no key (decision log 2026-11-27,
/// "Testing a hit").
#[test]
fn an_exact_value_gate_runs_and_records_its_miss() {
    let (project, success, envelope) = awaken(&ritual(
        &writes(r#"{"decision":"go","score":10}"#),
        r#"reuse = "exact""#,
    ));
    assert!(success, "{envelope}");
    assert_eq!(resolved(project.path()), Some(labels(&["go"])));
    let decisions: Vec<_> = bodies(project.path(), RecordKind::ReuseDecision)
        .iter()
        .map(|bytes| ReuseDecision::decode(bytes).expect("a decision decodes"))
        .collect();
    let [decision] = decisions.as_slice() else {
        panic!("one decision: {decisions:?}");
    };
    assert_eq!(decision.activation(), activation_of(project.path(), "gate"));
    assert_eq!(decision.key(), None);
    assert_eq!(
        decision.answer(),
        ReuseAnswer::Miss {
            reason: MissReason::WeakRuntimeIdentity
        }
    );
}

/// (j) A settled value-gated run resumes with no work, and `why summon`
/// renders the gate's recorded label set.
#[test]
fn a_settled_value_gated_run_resumes_with_no_work_and_explains_its_labels() {
    let (project, success, envelope) =
        awaken(&ritual(&writes(r#"{"decision":"go","score":90}"#), ""));
    assert!(success, "{envelope}");
    let root = project.path();
    resumes_with_no_work(root);

    let instances = bodies(root, RecordKind::GraphInstance);
    let [instance] = instances.as_slice() else {
        panic!("one GraphInstance");
    };
    let instance = giwri_engine::GraphInstanceRecord::decode(instance)
        .expect("a GraphInstance decodes")
        .id()
        .to_string();
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--project")
        .arg(root)
        .args(["why", "summon", "gate", "--instance", &instance])
        .output()
        .expect("the actual binary runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("resolved [go, high]"), "{text}");
}
