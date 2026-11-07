//! Execute the shipped bounded-review specimen through the actual CLI binary.

#![cfg(unix)]

use assert_cmd::Command;
use giwri_domain::RecordKind;
use giwri_engine::{
    EvaluatedRouteFact, ExecutionContinuationRecord, GraphInstanceRecord, JoinDecisionRecord,
    RouteDecisionRecord, RouteValueSelector, TerminalOccurrenceCategory, TerminalOccurrencePath,
    TerminalOccurrenceRecord, VisitValueSelector,
};
use giwri_store::{
    ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry, RecordTransaction,
};
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

fn graph_instance_id(root: &std::path::Path) -> String {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    let admissions = registry
        .enumerate(Some(RecordKind::GraphInstance))
        .expect("the registry enumerates GraphInstance records");
    let [admission] = admissions.as_slice() else {
        panic!("one invocation admits exactly one GraphInstance")
    };
    GraphInstanceRecord::decode(
        &content
            .load(&admission.digest())
            .expect("the GraphInstance body remains available"),
    )
    .expect("the GraphInstance body decodes")
    .id()
    .to_string()
}

fn route_decisions(root: &std::path::Path) -> Vec<RouteDecisionRecord> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    registry
        .enumerate(Some(RecordKind::RouteDecision))
        .expect("the registry enumerates route decisions")
        .iter()
        .map(|admission| {
            RouteDecisionRecord::decode(
                &content
                    .load(&admission.digest())
                    .expect("the route decision body remains available"),
            )
            .expect("the route decision body decodes")
        })
        .collect()
}

fn terminal_occurrences(root: &std::path::Path) -> Vec<TerminalOccurrenceRecord> {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    registry
        .enumerate(Some(RecordKind::TerminalOccurrence))
        .expect("the registry enumerates terminal occurrences")
        .iter()
        .map(|admission| {
            TerminalOccurrenceRecord::decode(
                &content
                    .load(&admission.digest())
                    .expect("the terminal occurrence body remains available"),
            )
            .expect("the terminal occurrence body decodes")
        })
        .collect()
}

#[test]
fn shipped_bounded_review_completes_its_recurrence_and_terminal_route() {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        include_str!("../../../examples/bounded-review/giwri.toml"),
    )
    .expect("the project configuration is written");
    fs::write(
        root.join("ritual.toml"),
        include_str!("../../../examples/bounded-review/ritual.toml"),
    )
    .expect("the Ritual is written");
    fs::write(
        root.join("README.md"),
        include_str!("../../../examples/bounded-review/README.md"),
    )
    .expect("the captured README is written");
    fs::write(
        root.join("plan.md"),
        include_str!("../../../examples/bounded-review/plan.md"),
    )
    .expect("the captured plan is written");

    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "awaken",
            root.join("ritual.toml")
                .to_str()
                .expect("a UTF-8 Ritual path"),
            "--argument",
            "max_rounds=3",
            "--unsandboxed",
            "--unlinked",
        ])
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
    assert!(
        output.status.success(),
        "the bounded review finishes: {envelope}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert_awaken_projection(&envelope);
    let graph_instance = graph_instance_id(root);
    assert_report_and_why_reconstruct_history(root, &graph_instance);

    let original = join_decision(root);
    let continuation = execution_continuation(root, original.continuation());
    let rival = JoinDecisionRecord::new(
        giwri_domain::RecordId::generate(RecordKind::JoinDecision),
        &continuation,
        original.join_summon().clone(),
        giwri_domain::RecordId::generate(RecordKind::RouteDecision),
        original.visit(),
        original.required_branches().to_vec(),
        original.outcome().clone(),
    )
    .expect("a rival can make an individually well-shaped immutable claim");
    assert_eq!(rival.causal_key(), original.causal_key());
    admit_join_decision(root, &rival);

    let report = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "report",
            &graph_instance,
        ])
        .output()
        .expect("the report command runs against rival history");
    let diagnostic = format!(
        "{}{}",
        String::from_utf8_lossy(&report.stdout),
        String::from_utf8_lossy(&report.stderr)
    );
    assert!(!report.status.success(), "a rival join claim has no winner");
    assert!(
        diagnostic.contains("multiple JoinDecisions claim the same causal join key"),
        "the report exposes branch-set divergence instead of selecting by arrival: {diagnostic}"
    );
}

#[test]
fn recurrence_ceiling_closes_the_requested_back_edge_without_a_next_waking() {
    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000002\"\nname = \"recurrence-exhaustion\"\n[capture]\ninclude = []\n",
    )
    .expect("the project configuration is written");
    fs::write(
        root.join("ritual.toml"),
        include_str!("fixtures/recurrence-exhaustion.toml"),
    )
    .expect("the exhaustion Ritual is written");

    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "awaken",
            root.join("ritual.toml")
                .to_str()
                .expect("a UTF-8 Ritual path"),
            "--argument",
            "rounds=2",
            "--unsandboxed",
            "--unlinked",
        ])
        .output()
        .expect("the actual binary runs");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the CLI emits a JSON envelope");
    assert!(
        !output.status.success(),
        "an exhausted back edge is a failed outcome: {envelope}"
    );
    assert_eq!(envelope["payload"]["outcome"]["frontier"], "closed");
    assert_eq!(envelope["payload"]["outcome"]["successes"], 0);
    assert_eq!(envelope["payload"]["outcome"]["failures"], 1);
    assert_eq!(envelope["payload"]["outcome"]["exhausted"], 1);
    assert_eq!(envelope["payload"]["outcome"]["success_fraction"], "0/1");

    let visits = envelope["payload"]["visits"]
        .as_array()
        .expect("the execution reports its visits");
    for summon in ["iterate", "again"] {
        assert_eq!(
            visits
                .iter()
                .filter(|visit| {
                    visit["summon"] == summon && visit["attempted"].as_bool() == Some(true)
                })
                .count(),
            2,
            "the ceiling prevents a third {summon} Waking: {envelope}"
        );
    }

    let decisions = route_decisions(root);
    let ceiling = decisions
        .iter()
        .find(|decision| {
            decision.route_site().as_str() == "again"
                && decision
                    .requested_targets()
                    .iter()
                    .any(|target| target.as_str() == "iterate")
                && decision.admitted_targets().is_empty()
        })
        .expect("the final back-edge decision retains its request but admits no successor");
    let occurrences = terminal_occurrences(root);
    assert!(occurrences.iter().any(|occurrence| {
        occurrence.category() == TerminalOccurrenceCategory::Exhausted
            && occurrence.visit() == ceiling.visit()
            && matches!(
                occurrence.path(),
                TerminalOccurrencePath::RequestedEdge { decision, target }
                    if *decision == ceiling.id() && target.as_str() == "iterate"
            )
    }));
}

fn join_decision(root: &std::path::Path) -> JoinDecisionRecord {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry =
        DurableRecordRegistry::create(root, content.clone()).expect("the record registry opens");
    let admissions = registry
        .enumerate(Some(RecordKind::JoinDecision))
        .expect("the registry enumerates JoinDecision records");
    let admission = admissions
        .first()
        .expect("the specimen records its structured joins");
    JoinDecisionRecord::decode(
        &content
            .load(&admission.digest())
            .expect("the JoinDecision body remains available"),
    )
    .expect("the JoinDecision body decodes")
}

fn execution_continuation(
    root: &std::path::Path,
    id: giwri_domain::RecordId,
) -> ExecutionContinuationRecord {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry =
        DurableRecordRegistry::create(root, content.clone()).expect("the record registry opens");
    let admissions = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .expect("the registry enumerates continuations");
    let admission = admissions
        .iter()
        .find(|admission| admission.id() == id)
        .expect("the JoinDecision continuation is admitted");
    ExecutionContinuationRecord::decode(
        &content
            .load(&admission.digest())
            .expect("the continuation body remains available"),
    )
    .expect("the continuation body decodes")
}

fn admit_join_decision(root: &std::path::Path, record: &JoinDecisionRecord) {
    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry =
        DurableRecordRegistry::create(root, content.clone()).expect("the record registry opens");
    let body = content
        .preserve(JoinDecisionRecord::DOMAIN, &record.to_canonical_bytes())
        .expect("the rival JoinDecision body is preserved");
    let mut transaction = registry.begin().expect("the registry transaction begins");
    transaction
        .admit(record.id(), body)
        .expect("the rival JoinDecision admission is staged");
    transaction
        .finalize()
        .expect("the rival JoinDecision becomes an immutable competing claim");
}

#[test]
fn visit_number_predicate_routes_and_persists_its_typed_selector() {
    const RITUAL: &str = r#"
giwri_schema = "0.5.1"

[ritual]
name = "visit-number-route"
entries = ["iterate"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 2, max = 2 }
default = 2

[ritual.summon.iterate]
command = ["true"]
after = ["again"]
max_visits = { from = "invocation.rounds" }
route = [
  { when = { disposition = "resolved", source = "visit.number", lt = 2 }, to = ["again"] },
  { when = { disposition = "resolved", source = "visit.number", ge = 2 }, to = ["finish"] },
]

[ritual.summon.again]
command = ["true"]
after = ["iterate"]
policy.resolved = ["iterate"]

[ritual.summon.finish]
command = ["true"]
after = ["iterate"]
"#;

    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"visit-number-route\"\n[capture]\ninclude = []\n",
    )
    .expect("the project configuration is written");
    fs::write(root.join("ritual.toml"), RITUAL).expect("the Ritual is written");

    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "awaken",
            root.join("ritual.toml")
                .to_str()
                .expect("a UTF-8 Ritual path"),
            "--max-in-flight",
            "1",
            "--unsandboxed",
            "--unlinked",
        ])
        .output()
        .expect("the actual binary runs");
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the CLI emits a JSON envelope");
    assert!(
        output.status.success(),
        "the visit-number route completes: {envelope}\nstderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(envelope["payload"]["outcome"]["success_fraction"], "1/1");

    let objects = LocalObjectStore::open_existing(root)
        .expect("the CLI leaves a readable object store")
        .expect("the CLI creates an object store");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone())
        .expect("the CLI leaves a readable record registry");
    let continuations = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .expect("the registry enumerates continuation policy facts");
    let [continuation] = continuations.as_slice() else {
        panic!("the fresh bounded execution has one root continuation");
    };
    let continuation = ExecutionContinuationRecord::decode(
        &content
            .load(&continuation.digest())
            .expect("the continuation body remains available"),
    )
    .expect("the continuation body decodes");
    assert_eq!(continuation.max_in_flight(), Some(1));
    drop(registry);

    let decisions = route_decisions(root);
    let first_visit = decisions
        .iter()
        .find(|decision| {
            decision.route_site().as_str() == "iterate"
                && decision
                    .requested_targets()
                    .iter()
                    .any(|target| target.as_str() == "again")
        })
        .expect("visit one routes to another visit");
    assert!(first_visit.evaluated_facts().iter().any(|fact| matches!(
        fact,
        EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            value: VisitValueSelector::Number,
            fields,
            ..
        }) if fields.is_empty()
    )));
}

#[test]
fn actual_cli_reports_a_fractional_mixed_terminal_outcome() {
    const RITUAL: &str = r#"
giwri_schema = "0.5.1"

[ritual]
name = "fractional-terminal-outcome"
entries = ["fork"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.summon.fork]
command = ["true"]
route = [{ when = "otherwise", to = ["passed", "failed"] }]

[ritual.summon.passed]
command = ["true"]
after = ["fork"]

[ritual.summon.failed]
command = ["false"]
after = ["fork"]
"#;

    let project = TempDir::new().expect("a temporary project");
    let root = project.path();
    fs::write(
        root.join("giwri.toml"),
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fractional-terminal-outcome\"\n[capture]\ninclude = []\n",
    )
    .expect("the project configuration is written");
    fs::write(root.join("ritual.toml"), RITUAL).expect("the Ritual is written");

    let awaken = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "awaken",
            root.join("ritual.toml")
                .to_str()
                .expect("a UTF-8 Ritual path"),
            "--unsandboxed",
            "--unlinked",
        ])
        .output()
        .expect("the actual binary runs");
    let awaken_envelope: serde_json::Value =
        serde_json::from_slice(&awaken.stdout).expect("awaken emits a JSON envelope");
    assert_eq!(
        awaken_envelope["payload"]["outcome"]["frontier"], "closed",
        "awaken must complete the mixed outcome: {awaken_envelope}"
    );
    assert_eq!(awaken_envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(awaken_envelope["payload"]["outcome"]["failures"], 1);
    assert_eq!(
        awaken_envelope["payload"]["outcome"]["success_fraction"],
        "1/2"
    );

    let graph_instance = graph_instance_id(root);
    let report = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "report",
            &graph_instance,
        ])
        .output()
        .expect("the actual report command runs");
    let report_envelope: serde_json::Value =
        serde_json::from_slice(&report.stdout).expect("report emits a JSON envelope");
    assert!(report.status.success(), "{report_envelope}");
    assert_eq!(report_envelope["payload"]["outcome"]["successes"], 1);
    assert_eq!(report_envelope["payload"]["outcome"]["failures"], 1);
    assert_eq!(
        report_envelope["payload"]["outcome"]["success_fraction"],
        "1/2"
    );

    let human_report_output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "report",
            &graph_instance,
        ])
        .output()
        .expect("the human report command runs");
    assert!(human_report_output.status.success());
    let human_report = String::from_utf8_lossy(&human_report_output.stdout);
    assert!(
        human_report
            .contains("ritual partially succeeded: 1 successes out of 2 terminal occurrence(s)"),
        "human report explains the fractional terminal outcome: {human_report}"
    );
}

fn assert_awaken_projection(envelope: &serde_json::Value) {
    let payload = &envelope["payload"];
    assert_eq!(payload["outcome"]["frontier"], "closed", "{payload}");
    assert_eq!(payload["outcome"]["successes"], 1, "{payload}");
    assert_eq!(payload["outcome"]["failures"], 0, "{payload}");
    assert_eq!(payload["outcome"]["success_fraction"], "1/1", "{payload}");
    let visits = payload["visits"].as_array().expect("visits are reported");
    for (summon, expected) in [
        ("review", 3),
        ("summarize", 3),
        ("check", 3),
        ("decide", 3),
        ("fold", 3),
        ("report", 3),
    ] {
        assert_eq!(
            visits
                .iter()
                .filter(|visit| visit["summon"] == summon)
                .count(),
            expected,
            "{summon} visit count: {payload}"
        );
    }
    for (summon, expected) in [("fold", 2), ("report", 1)] {
        assert_eq!(
            visits
                .iter()
                .filter(|visit| {
                    visit["summon"] == summon && visit["attempted"].as_bool() == Some(true)
                })
                .count(),
            expected,
            "{summon} attempted visit count: {payload}"
        );
    }
}

fn assert_report_and_why_reconstruct_history(root: &std::path::Path, graph_instance: &str) {
    let report = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "report",
            graph_instance,
        ])
        .output()
        .expect("the report command runs against persisted history");
    let report_envelope: serde_json::Value =
        serde_json::from_slice(&report.stdout).expect("report emits a JSON envelope");
    assert!(report.status.success(), "{report_envelope}");
    assert_eq!(
        report_envelope["payload"]["outcome"]["success_fraction"],
        "1/1"
    );

    let why = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args([
            "--json",
            "--project",
            root.to_str().expect("a UTF-8 project path"),
            "why",
            "graph-instance",
            graph_instance,
        ])
        .output()
        .expect("why reconstructs the bounded history");
    let why_envelope: serde_json::Value =
        serde_json::from_slice(&why.stdout).expect("why emits a JSON envelope");
    assert!(why.status.success(), "{why_envelope}");
    assert_eq!(why_envelope["payload"]["graph_instance"], graph_instance);
    let activations = why_envelope["payload"]["activations"]
        .as_array()
        .expect("why reports activations with provenance");
    let review_visits: Vec<_> = activations
        .iter()
        .filter(|activation| activation["summon"] == "review")
        .collect();
    assert_eq!(review_visits.len(), 3);
    assert_eq!(
        review_visits
            .iter()
            .map(
                |activation| activation["provenance"]["loop_visit"]["ordinal"]
                    .as_u64()
                    .expect("why retains the typed visit ordinal")
            )
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let route_decision_obligations = activations
        .iter()
        .filter_map(|activation| activation["provenance"]["obligations"].as_array())
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        route_decision_obligations
            .iter()
            .any(|obligation| obligation["route_decision"]["route_site"] == "decide"),
        "why traces the final branch to its typed route decision"
    );
}
