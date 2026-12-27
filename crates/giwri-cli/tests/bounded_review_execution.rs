//! Execute the shipped bounded-review example, and the loop-exhaustion
//! fixtures, through the actual CLI binary.

#![cfg(unix)]

#[path = "support/shipped_example.rs"]
mod shipped_example;

use assert_cmd::Command;
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::{
    AdmissionKind, AdmissionParts, AdmissionRecord, AdmittedCondition, ExhaustionRecord,
    GraphInstanceRecord, LoopVisitParent, LoopVisitRecord, RecordDecodeError,
};
use giwri_store::{
    ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry, RecordTransaction,
};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

fn store(root: &Path) -> (Arc<ContentStore<LocalObjectStore>>, DurableRecordRegistry) {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    (content, registry)
}

fn family<T>(
    root: &Path,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Vec<T> {
    let (content, registry) = store(root);
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode)
        .expect("the recorded family is readable")
}

fn graph_instance_id(root: &Path) -> String {
    let [instance] = family(root, RecordKind::GraphInstance, GraphInstanceRecord::decode)
        .try_into()
        .expect("one invocation admits exactly one GraphInstance");
    instance.id().to_string()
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
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "the CLI emits a JSON envelope: {error}\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
    (output.status.success(), envelope)
}

fn awaken(root: &Path, arguments: &[&str]) -> (bool, serde_json::Value) {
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
    giwri_json(root, &args)
}

/// The shipped example, as its directory ships: project marker, Ritual, and
/// the captured README and plan.
fn shipped_bounded_review() -> TempDir {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    let shipped_ritual = shipped_example::on_the_local_runtime(include_str!(
        "../../../examples/bounded-review/ritual.toml"
    ));
    for (name, text) in [
        (
            "giwri.toml",
            include_str!("../../../examples/bounded-review/giwri.toml"),
        ),
        ("ritual.toml", &shipped_ritual),
        (
            "README.md",
            include_str!("../../../examples/bounded-review/README.md"),
        ),
        (
            "plan.md",
            include_str!("../../../examples/bounded-review/plan.md"),
        ),
    ] {
        fs::write(root.join(name), text).expect("the example file is written");
    }
    project
}

fn attempted(payload: &serde_json::Value, summon: &str) -> usize {
    payload["visits"]
        .as_array()
        .expect("the execution reports its visits")
        .iter()
        .filter(|visit| visit["summon"] == summon && visit["attempted"] == true)
        .count()
}

fn bare(fact: &serde_json::Value) -> &str {
    fact.as_str()
        .and_then(|fact| fact.split_once(':'))
        .map(|(_, uuid)| uuid)
        .expect("a typed record identity")
}

/// The decision that admitted `summon` in the visit with this `ordinal`.
fn admission_in_visit<'a>(
    decisions: &'a [AdmissionRecord],
    visits: &[LoopVisitRecord],
    summon: &str,
    ordinal: u32,
) -> &'a AdmissionRecord {
    let visit = visits
        .iter()
        .find(|visit| visit.ordinal() == ordinal)
        .expect("the visit is recorded")
        .id();
    decisions
        .iter()
        .find(|decision| {
            decision.key().consumer().as_str() == summon
                && decision.key().scope_path().last() == Some(&visit)
        })
        .expect("the Summon was admitted in that visit")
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

#[test]
fn shipped_bounded_review_revises_twice_and_exits_on_its_gate() {
    let project = shipped_bounded_review();
    let root = project.path();
    let (success, envelope) = awaken(root, &["max_rounds=3"]);
    assert!(success, "the bounded review finishes: {envelope}");
    let payload = &envelope["payload"];
    let outcome = &payload["outcome"];
    assert_eq!(outcome["frontier"], "closed", "{payload}");
    assert_eq!(outcome["successes"], 1, "{payload}");
    assert_eq!(outcome["failures"], 0, "{payload}");
    assert_eq!(outcome["exhausted"], 0, "{payload}");
    assert_eq!(outcome["success_fraction"], "1/1", "{payload}");
    for (summon, expected) in [
        ("prepare", 1),
        ("review", 3),
        ("summarize", 3),
        ("check", 3),
        ("decide", 3),
        ("fold", 2),
        ("report", 1),
    ] {
        assert_eq!(attempted(payload, summon), expected, "{summon}: {payload}");
    }
    // Nothing is admitted that does not run: an unselected consumer has no
    // Activation at all, rather than a skipped one.
    assert!(
        payload["visits"]
            .as_array()
            .expect("visits")
            .iter()
            .all(|visit| visit["attempted"] == true),
        "{payload}"
    );
    // `decide` selects its label from its JSON assessment.
    assert_eq!(
        selections(root, "decide"),
        valued(&[(&["done"], 1), (&["revise"], 2)])
    );
    let [leaf] = outcome["leaves"].as_array().expect("leaves").as_slice() else {
        panic!("one terminal leaf: {payload}")
    };
    assert_eq!(leaf["node"], "report");
    assert_eq!(leaf["class"], "success");
    // `fold` is continuation-only: on the final visit it is closed by the
    // gate's answer, not left waiting.
    assert!(
        outcome["claimants"]
            .as_array()
            .expect("claimants")
            .iter()
            .any(|claimant| claimant["summon"] == "fold"
                && claimant["scope"] == "review#3"
                && claimant["class"] == "closed"),
        "{payload}"
    );

    // The loop is three recorded visits; each one after the first is minted
    // by an `again` admission of `review`.
    let visits = family(root, RecordKind::LoopVisit, LoopVisitRecord::decode);
    let mut ordinals: Vec<u32> = visits.iter().map(LoopVisitRecord::ordinal).collect();
    ordinals.sort_unstable();
    assert_eq!(ordinals, [1, 2, 3]);
    assert!(
        visits
            .iter()
            .all(|visit| visit.cycle_entry().as_str() == "review"
                && visit.parent() == LoopVisitParent::Root)
    );
    let decisions = family(root, RecordKind::AdmissionDecision, AdmissionRecord::decode);
    let reviews: Vec<_> = decisions
        .iter()
        .filter(|decision| decision.key().consumer().as_str() == "review")
        .map(AdmissionRecord::kind)
        .collect();
    assert_eq!(reviews.len(), 3);
    assert_eq!(
        reviews
            .iter()
            .filter(|kind| **kind == AdmissionKind::Again)
            .count(),
        2
    );

    // `report` reads the plan the deciding visit reviewed: the plan visit 2's
    // `fold` wrote, which became visit 3's state.
    let graph_instance = graph_instance_id(root);
    let (explained, why) = giwri_json(root, &["why", "activation", bare(&leaf["fact"])]);
    assert!(explained, "{why}");
    let admission = &why["payload"]["provenance"]["admission"];
    assert_eq!(admission["kind"], "when", "{why}");
    assert_eq!(
        admission["alternative"][0], "'decide' outcome in [done]",
        "{why}"
    );
    let fold = admission_in_visit(&decisions, &visits, "fold", 2);
    assert_eq!(admission["inputs"][0]["fact"]["of"], "fold", "{why}");
    assert_eq!(
        admission["inputs"][0]["fact"]["fact"],
        fold.activation().to_string(),
        "{why}"
    );
    assert_eq!(admission["inputs"][1]["fact"]["of"], "decide", "{why}");

    let (reported, report) = giwri_json(root, &["report", &graph_instance]);
    assert!(reported, "{report}");
    assert_eq!(report["payload"]["outcome"]["success_fraction"], "1/1");
    let (explained, why) = giwri_json(root, &["why", "graph-instance", &graph_instance]);
    assert!(explained, "{why}");
    assert_eq!(why["payload"]["graph_instance"], graph_instance);

    assert_a_rival_admission_is_refused(root, &decisions, &graph_instance);
}

/// A rival decision for one of the recorded causal keys is a divergent
/// claim: `report` refuses the branch instead of choosing by arrival.
fn assert_a_rival_admission_is_refused(
    root: &Path,
    decisions: &[AdmissionRecord],
    graph_instance: &str,
) {
    let original = decisions
        .iter()
        .find(|decision| decision.key().consumer().as_str() == "report")
        .expect("report was admitted");
    let rival = AdmissionRecord::new(
        RecordId::generate(RecordKind::AdmissionDecision),
        AdmissionParts {
            owner: original.owner(),
            key: original.key().clone(),
            kind: original.kind(),
            // The same Activation, claimed through the other alternative.
            alternative: vec![AdmittedCondition::Exhausted(
                giwri_grammar::Name::new("review").expect("a name"),
            )],
            evidence: original.evidence().to_vec(),
            activation: original.activation(),
            resolved_inputs: original.resolved_inputs(),
            visit: original.visit(),
        },
    )
    .expect("a rival can make an individually well-shaped claim");
    let (content, registry) = store(root);
    let body = content
        .preserve(AdmissionRecord::DOMAIN, &rival.to_canonical_bytes())
        .expect("the rival body is preserved");
    let mut transaction = registry.begin().expect("the registry transaction begins");
    transaction
        .admit(rival.id(), body)
        .expect("the rival admission is staged");
    transaction
        .finalize()
        .expect("the rival becomes an immutable competing claim");
    drop(registry);
    let (reported, report) = giwri_json(root, &["report", graph_instance]);
    assert!(!reported, "a rival admission has no winner: {report}");
    assert!(
        report["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("a divergent claim")),
        "the report exposes the divergence: {report}"
    );
}

#[test]
fn shipped_bounded_review_out_of_rounds_reports_through_the_exhaustion() {
    let project = shipped_bounded_review();
    let root = project.path();
    let (success, envelope) = awaken(root, &["max_rounds=2", "approve_round=3"]);
    assert!(success, "a handled exhaustion is a success: {envelope}");
    let payload = &envelope["payload"];
    assert_eq!(payload["outcome"]["successes"], 1, "{payload}");
    assert_eq!(payload["outcome"]["exhausted"], 0, "{payload}");
    // `fold` is not admitted on the final visit even though `decide` said
    // `revise` there: no Waking is spent on a next visit that cannot happen.
    for (summon, expected) in [("review", 2), ("decide", 2), ("fold", 1), ("report", 1)] {
        assert_eq!(attempted(payload, summon), expected, "{summon}: {payload}");
    }

    // The exhaustion is recorded at visit 2's decision point and claimed by
    // `report`, which receives the final visit's plan and assessment.
    let visits = family(root, RecordKind::LoopVisit, LoopVisitRecord::decode);
    let [exhaustion] = family(root, RecordKind::Exhaustion, ExhaustionRecord::decode)
        .try_into()
        .expect("one exhaustion");
    assert_eq!(exhaustion.loop_entry().as_str(), "review");
    let final_visit = visits
        .iter()
        .find(|visit| visit.ordinal() == 2)
        .expect("visit 2");
    assert_eq!(exhaustion.final_visit(), final_visit.id());
    let decisions = family(root, RecordKind::AdmissionDecision, AdmissionRecord::decode);
    let decide = admission_in_visit(&decisions, &visits, "decide", 2);
    assert_eq!(exhaustion.anchors(), [decide.activation()]);
    let report = decisions
        .iter()
        .find(|decision| decision.key().consumer().as_str() == "report")
        .expect("report was admitted");
    assert_eq!(report.key().anchors(), [exhaustion.id()]);
    let leaf = &payload["outcome"]["leaves"][0];
    let (explained, why) = giwri_json(root, &["why", "activation", bare(&leaf["fact"])]);
    assert!(explained, "{why}");
    let admission = &why["payload"]["provenance"]["admission"];
    assert_eq!(admission["alternative"][0], "'review' exhausted", "{why}");
    assert_eq!(
        admission["inputs"][1]["fact"]["fact"],
        decide.activation().to_string(),
        "the final visit's assessment: {why}"
    );
}

/// The unhandled exhaustion: `again` always holds, nothing claims the
/// exhaustion, and the budget stops the loop without a third Waking.
#[test]
fn recurrence_ceiling_closes_the_requested_back_edge_without_a_next_waking() {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000002\"\nname = \"recurrence-exhaustion\"\n[capture]\ninclude = []\n"),
    )
    .expect("the project configuration is written");
    fs::write(
        root.join("ritual.toml"),
        include_str!("fixtures/recurrence-exhaustion.toml"),
    )
    .expect("the exhaustion Ritual is written");

    let (success, envelope) = awaken(root, &["rounds=2"]);
    assert!(
        !success,
        "an unhandled exhaustion is a failed outcome: {envelope}"
    );
    let outcome = &envelope["payload"]["outcome"];
    assert_eq!(outcome["frontier"], "closed");
    assert_eq!(outcome["successes"], 0);
    assert_eq!(outcome["failures"], 1);
    assert_eq!(outcome["exhausted"], 1);
    assert_eq!(outcome["success_fraction"], "0/1");
    for summon in ["iterate", "request"] {
        assert_eq!(
            attempted(&envelope["payload"], summon),
            2,
            "the ceiling prevents a third {summon} Waking: {envelope}"
        );
    }
    let [leaf] = outcome["leaves"].as_array().expect("leaves").as_slice() else {
        panic!("one terminal leaf: {envelope}")
    };
    assert_eq!(leaf["class"], "exhausted");
    assert_eq!(leaf["node"], "iterate");
    assert_eq!(leaf["scope"], "iterate#2");
    // The next visit is still claimed — `again` held — and only the budget
    // closes it.
    let next = outcome["claimants"]
        .as_array()
        .expect("claimants")
        .iter()
        .find(|claimant| claimant["summon"] == "iterate" && claimant["kind"] == "again")
        .expect("the requested next visit is a claimant");
    assert_eq!(next["scope"], "iterate#3");
    assert_eq!(next["class"], "closed");
    assert_eq!(next["misses"][0]["kind"], "visit_budget");

    let visits = family(root, RecordKind::LoopVisit, LoopVisitRecord::decode);
    assert_eq!(visits.len(), 2, "no third visit is minted");
    let [exhaustion] = family(root, RecordKind::Exhaustion, ExhaustionRecord::decode)
        .try_into()
        .expect("one exhaustion");
    assert_eq!(leaf["fact"], exhaustion.id().to_string());
    let final_visit = visits
        .iter()
        .find(|visit| visit.ordinal() == 2)
        .expect("visit 2");
    assert_eq!(exhaustion.final_visit(), final_visit.id());
    let decisions = family(root, RecordKind::AdmissionDecision, AdmissionRecord::decode);
    let request = admission_in_visit(&decisions, &visits, "request", 2);
    assert_eq!(
        exhaustion.anchors(),
        [request.activation()],
        "the exhaustion is anchored on the decision point that requested visit 3"
    );
}

#[test]
fn actual_cli_reports_a_fractional_mixed_terminal_outcome() {
    const RITUAL: &str = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"
[ritual]
name = "fractional-terminal-outcome"
entries = ["fork"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.summon.fork]
command = ["true"]

[ritual.summon.passed]
command = ["true"]
after = ["fork"]

[ritual.summon.failed]
command = ["false"]
after = ["fork"]
"#
    );

    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fractional-terminal-outcome\"\n[capture]\ninclude = []\n"),
    )
    .expect("the project configuration is written");
    fs::write(root.join("ritual.toml"), RITUAL).expect("the Ritual is written");

    let (_, awaken_envelope) = awaken(root, &[]);
    let outcome = &awaken_envelope["payload"]["outcome"];
    assert_eq!(
        outcome["frontier"], "closed",
        "awaken must complete the mixed outcome: {awaken_envelope}"
    );
    assert_eq!(outcome["successes"], 1);
    assert_eq!(outcome["failures"], 1);
    assert_eq!(outcome["success_fraction"], "1/2");

    let graph_instance = graph_instance_id(root);
    let (reported, report_envelope) = giwri_json(root, &["report", &graph_instance]);
    assert!(reported, "{report_envelope}");
    assert_eq!(report_envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(report_envelope["payload"]["outcome"]["failures"], 1);
    assert_eq!(
        report_envelope["payload"]["outcome"]["success_fraction"],
        "1/2"
    );

    let human_report_output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .arg("--project")
        .arg(root)
        .args(["report", &graph_instance, "--verbose"])
        .output()
        .expect("the human report command runs");
    assert!(human_report_output.status.success());
    let human_report = String::from_utf8_lossy(&human_report_output.stdout);
    assert!(
        human_report
            .lines()
            .next()
            .is_some_and(|line| line.ends_with("  x partly succeeded, 1 of 2 ends")),
        "the tree's headline states the same fraction: {human_report}"
    );
    assert!(
        human_report.contains("ritual partially succeeded: 1 successes out of 2 leaves"),
        "human report explains the fractional terminal outcome: {human_report}"
    );
}
