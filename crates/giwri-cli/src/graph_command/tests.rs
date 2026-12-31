//! `giwri graph` over the complete consumer-admission fixtures.
//!
//! The expectations here were written from the plan's §2 and §5 before the
//! command existed, and run the command in process.

use giwri_protocol::{TopologyCondition, TopologyTest};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::process::ExitCode;
use tempfile::TempDir;

const REPAIR: &str = include_str!("../../tests/fixtures/admission-repair.toml");
const REVIEW: &str = include_str!("../../tests/fixtures/admission-review-loop.toml");
const FEATURE: &str = include_str!("../../tests/fixtures/admission-feature-loop.toml");
const REVENANCE: &str = include_str!("../../tests/fixtures/admission-conditional-revenance.toml");
const EXACT: &str = include_str!("../../tests/fixtures/admission-exact-reuse.toml");
/// Plan §2.4 and §2.5, each made a complete Ritual.
const COHORT_GATES: &str = include_str!("../../tests/fixtures/admission-cohort-gates.toml");
const CODING_AGENT: &str = include_str!("../../tests/fixtures/admission-coding-agent.toml");

/// What one in-process run of the CLI printed.
struct Output {
    code: ExitCode,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Output {
    fn success(&self) -> bool {
        self.code == ExitCode::SUCCESS
    }
}

fn graph(source: &str, flags: &[&str]) -> Output {
    run("graph", source, flags)
}

fn run(command: &str, source: &str, flags: &[&str]) -> Output {
    let directory = TempDir::new().unwrap();
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).unwrap();
    let mut args = vec!["giwri"];
    args.extend(flags);
    args.push(command);
    args.push(ritual.to_str().unwrap());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&args, &mut stdout, &mut stderr);
    Output {
        code,
        stdout,
        stderr,
    }
}

fn bytes(source: &str) -> Vec<u8> {
    let output = graph(source, &["--json"]);
    assert!(
        output.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    output.stdout
}

fn document(source: &str) -> Value {
    let envelope: Value = serde_json::from_slice(&bytes(source)).unwrap();
    assert_eq!(envelope["protocol_version"], 2);
    envelope["payload"].clone()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("-").to_owned()
}

fn list(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().map(text).collect()
}

/// One `id kind scope roles` line per node.
fn nodes(document: &Value) -> Vec<String> {
    document["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| {
            format!(
                "{} {} {} {}",
                text(&node["id"]),
                text(&node["kind"]),
                text(&node["scope"]),
                list(&node["roles"]).join("+")
            )
        })
        .collect()
}

/// One `source>target kind reads` line per edge, with `*` on a back edge.
fn edges(document: &Value) -> BTreeSet<String> {
    document["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            let label = edge["condition"]["any_of"]
                .as_array()
                .map(|_| list(&edge["condition"]["any_of"]).join("|"))
                .unwrap_or_default();
            format!(
                "{}>{} {} {}{}{}",
                text(&edge["source"]),
                text(&edge["target"]),
                text(&edge["kind"]),
                edge["reads"].as_str().unwrap_or_default(),
                label,
                if edge["back_edge"] == true { "*" } else { "" }
            )
        })
        .collect()
}

fn lines(expected: &[&str]) -> BTreeSet<String> {
    expected.iter().map(|line| (*line).to_owned()).collect()
}

fn entry<'a>(document: &'a Value, list: &str, key: &str, value: &str) -> &'a Value {
    document[list]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item[key] == value)
        .unwrap_or_else(|| panic!("{list} has no {key} {value}"))
}

/// One `claimant by` line per claimant of one case, then `claimed` and `ends`.
fn case(document: &Value, producer: &str, name: &str) -> (BTreeSet<String>, String, String) {
    let cases = &entry(document, "claimants", "producer", producer)["cases"];
    let case = cases
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("{producer} has no case {name}"));
    (
        case["claimants"]
            .as_array()
            .unwrap()
            .iter()
            .map(|claim| format!("{} {}", text(&claim["claimant"]), text(&claim["by"])))
            .collect(),
        text(&case["claimed"]),
        text(&case["ends"]),
    )
}

fn claimed(claims: &[&str]) -> (BTreeSet<String>, String, String) {
    (lines(claims), "all".to_owned(), "-".to_owned())
}

fn unclaimed(ends: &str) -> (BTreeSet<String>, String, String) {
    (BTreeSet::new(), "none".to_owned(), ends.to_owned())
}

#[test]
fn the_repair_ritual_is_described_as_authored() {
    let document = document(REPAIR);
    assert_eq!(document["topology_schema"], 1);
    assert_eq!(document["giwri_schema"], giwri_grammar::SCHEMA_VERSION);
    assert_eq!(document["ritual"], "repair-example");
    assert_eq!(
        nodes(&document),
        [
            "a summon - ritual_entry",
            "b summon - ",
            "c summon - ",
            "d summon - ",
        ]
    );
    assert_eq!(
        edges(&document),
        lines(&[
            "a>b input a.context",
            "a>c input a.context",
            "b>c input b.disposition",
            "b>c when ",
            "b>d input b.file",
        ])
    );
    // The two `when` alternatives are two edges over one producer.
    assert_eq!(document["edges"].as_array().unwrap().len(), 6);
    let repair = entry(&document, "nodes", "id", "c");
    assert_eq!(repair["alternatives"].as_array().unwrap().len(), 2);
    for (alternative, code) in [(0, "slot_kind_mismatch"), (1, "slot_missing")] {
        let alternative = &repair["alternatives"][alternative];
        // `a` precedes `b`, so only `b` is on the frontier.
        assert_eq!(list(&alternative["frontier"]), ["b"]);
        let condition = &alternative["conditions"][0];
        assert_eq!(condition["test"], "disposition");
        assert_eq!(condition["disposition"], "contract_failed");
        assert_eq!(condition["detail"]["code"], code);
        assert_eq!(condition["detail"]["slot"], "file");
    }
    assert_eq!(document["loops"], serde_json::json!([]));
    assert_eq!(document["cohorts"], serde_json::json!([]));
    assert_eq!(case(&document, "b", "resolved"), claimed(&["d admission"]));
    assert_eq!(
        case(&document, "b", "contract_failed"),
        (
            lines(&["c admission"]),
            "some".to_owned(),
            "failure".to_owned()
        )
    );
    assert_eq!(
        case(&document, "b", "execution_failed"),
        unclaimed("failure")
    );
    assert_eq!(case(&document, "d", "resolved"), unclaimed("success"));
    assert_eq!(document["ceilings"]["activations"]["total"], 4);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one specimen's expectations read best as one list"
)]
fn the_review_loop_is_described_as_authored() {
    let document = document(REVIEW);
    assert_eq!(
        nodes(&document),
        [
            "check summon review member",
            "decide summon review member",
            "fold summon review continuation_only+member",
            "prepare summon - lead_in+ritual_entry",
            "report summon - exit_consumer",
            "review summon review loop_entry",
            "review.exhaustion exhaustion review ",
            "summarize summon review member",
        ]
    );
    assert_eq!(
        edges(&document),
        lines(&[
            "prepare>review initial prepare.plan",
            "fold>review previous fold.plan*",
            "decide>review again revise*",
            "decide>review.exhaustion exhaustion revise",
            "review>summarize input review.notes",
            "review>check input review.notes",
            "summarize>decide input summarize.summary",
            "check>decide input check.findings",
            "review>decide input review.iteration.number",
            "review>decide input review.iteration.max_visits",
            "review>fold input review.state.plan",
            "decide>fold input decide.assessment",
            "decide>fold when revise",
            "review>report input review.state.plan",
            "decide>report input decide.assessment",
            "decide>report when done",
            "review.exhaustion>report when ",
        ])
    );
    let decide = entry(&document, "nodes", "id", "decide");
    assert_eq!(list(&decide["outcomes"]["labels"]), ["done", "revise"]);
    assert_eq!(
        decide["outcomes"]["label_sets"],
        serde_json::json!([["done"], ["revise"]])
    );

    let review = entry(&document, "loops", "entry", "review");
    assert_eq!(review["parent"], Value::Null);
    assert_eq!(review["order"], 0);
    assert_eq!(
        list(&review["members"]),
        ["check", "decide", "fold", "review", "summarize"]
    );
    assert_eq!(review["budget"]["argument"], "max_rounds");
    assert_eq!(review["budget"]["maximum"], 10);
    // §5.3: the decision point is `decide`'s settlement, not `fold`'s.
    assert_eq!(review["again"].as_array().unwrap().len(), 1);
    assert_eq!(list(&review["again"][0]["decision_point"]), ["decide"]);
    assert_eq!(list(&review["again"][0]["frontier"]), ["fold"]);
    assert_eq!(list(&review["continuation_only"]), ["fold"]);
    assert_eq!(review["side_branches"], serde_json::json!([]));
    let exits: BTreeSet<String> = review["exits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|exit| {
            format!(
                "{} {} {}",
                text(&exit["claimant"]),
                text(&exit["anchors"][0]["node"]),
                exit["reaches_continuation"]
            )
        })
        .collect();
    assert_eq!(
        exits,
        lines(&["report decide false", "report review.exhaustion false"])
    );
    let back: BTreeSet<String> = review["back_edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|index| {
            let edge = &document["edges"][usize::try_from(index.as_u64().unwrap()).unwrap()];
            format!("{} {}", text(&edge["source"]), text(&edge["kind"]))
        })
        .collect();
    assert_eq!(back, lines(&["decide again", "fold previous"]));

    assert_eq!(
        case(&document, "decide", "done"),
        claimed(&["report admission"])
    );
    assert_eq!(
        case(&document, "decide", "revise"),
        claimed(&[
            "fold admission",
            "report admission",
            "review continuation",
            "review.exhaustion exhaustion",
        ])
    );
    assert_eq!(
        case(&document, "fold", "resolved"),
        claimed(&["review continuation"])
    );
    // `decide` and `report` read only what the engine gave `review`, so its
    // failure is handled by nothing.
    assert_eq!(
        case(&document, "review", "execution_failed"),
        unclaimed("failure")
    );
    let exhaustion = &entry(&document, "claimants", "producer", "review.exhaustion")["cases"];
    assert_eq!(exhaustion[0]["case"], "exhaustion");
    assert_eq!(exhaustion[0]["claimants"][0]["claimant"], "report");
    // Ten visits of five members, plus `prepare` and `report`.
    assert_eq!(document["ceilings"]["activations"]["total"], 52);
    assert_eq!(document["ceilings"]["activations"]["limit"], 100_000);
    assert_eq!(document["ceilings"]["loop_depth"]["deepest"], 1);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one specimen's expectations read best as one list"
)]
fn the_feature_loop_is_described_as_authored() {
    let document = document(FEATURE);
    assert_eq!(
        nodes(&document),
        [
            "code_review summon implement member+template",
            "code_review_results gather implement cohort_gate+member",
            "code_reviews expansion implement member",
            "deliver summon - exit_consumer",
            "e2e_tests summon implement member",
            "escalate summon - exit_consumer",
            "implement summon implement exit_consumer+loop_entry+member",
            "implement.exhaustion exhaustion implement ",
            "integration_tests summon implement member",
            "plan summon plan lead_in+loop_entry+member",
            "plan.exhaustion exhaustion plan lead_in",
            "plan_check summon plan lead_in+member",
            "prep summon prep lead_in+loop_entry+ritual_entry",
            "prep.exhaustion exhaustion prep ",
            "review summon prep exit_consumer+member",
            "split summon implement member",
            "test_shards group implement cohort_gate+member",
            "unit_tests summon implement member",
        ]
    );
    for (reader, reads) in [
        ("plan", "plan_check.notes"),
        ("implement", "test_shards.disposition"),
        ("implement", "unit_tests.report"),
        ("implement", "integration_tests.report"),
        ("implement", "e2e_tests.report"),
        ("implement", "code_review_results.population"),
    ] {
        let producer = reads.split('.').next().unwrap();
        assert!(
            edges(&document).contains(&format!(
                "{producer}>{reader} previous_visit_input {reads}*"
            )),
            "{reads}"
        );
    }
    assert!(edges(&document).contains("test_shards>implement again fail*"));
    assert!(edges(&document).contains("code_review_results>implement again changes*"));
    assert!(edges(&document).contains("plan_check>implement when ready"));
    assert!(edges(&document).contains("plan.exhaustion>implement when "));
    assert!(edges(&document).contains("code_reviews>code_review template "));
    assert!(edges(&document).contains("code_reviews>code_review_results gather "));
    assert!(edges(&document).contains("code_review>code_review_results cohort_member "));
    assert!(edges(&document).contains("split>code_reviews collection split.groups"));
    // An exit consumer's optional read of a finished loop is no back edge.
    assert!(edges(&document).contains("unit_tests>escalate optional_input unit_tests.report"));

    let loops: Vec<String> = document["loops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            format!(
                "{} {} {} {}",
                text(&item["entry"]),
                text(&item["parent"]),
                item["order"],
                item["budget"]["maximum"]
            )
        })
        .collect();
    assert_eq!(
        loops,
        ["implement prep 1 10", "plan prep 0 5", "prep - 0 5"]
    );
    let implement = entry(&document, "loops", "entry", "implement");
    // §5.3's table.
    for again in implement["again"].as_array().unwrap() {
        assert_eq!(again["decision_point"], again["frontier"]);
    }
    assert_eq!(
        implement["again"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|again| list(&again["decision_point"]))
            .collect::<BTreeSet<_>>(),
        lines(&["code_review_results", "test_shards"])
    );
    let exits = |entry_name: &str| -> BTreeSet<String> {
        entry(&document, "loops", "entry", entry_name)["exits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|exit| {
                format!(
                    "{} {} {}",
                    text(&exit["claimant"]),
                    text(&exit["anchors"][0]["node"]),
                    exit["reaches_continuation"]
                )
            })
            .collect()
    };
    assert_eq!(
        exits("plan"),
        lines(&[
            "implement plan.exhaustion true",
            "implement plan_check true"
        ])
    );
    assert_eq!(
        exits("implement"),
        lines(&[
            "escalate implement.exhaustion false",
            "review code_review_results true",
        ])
    );
    assert_eq!(
        exits("prep"),
        lines(&[
            "deliver review false",
            "escalate implement.exhaustion false"
        ])
    );

    let shards = entry(&document, "cohorts", "id", "test_shards");
    assert_eq!(
        list(&shards["members"]),
        ["e2e_tests", "integration_tests", "unit_tests"]
    );
    assert_eq!(
        shards["population"],
        serde_json::json!({"min": 3, "max": 3})
    );
    assert_eq!(
        list(&shards["fail_fast"]["stop_on"]),
        ["contract_failed", "execution_failed", "fail"]
    );
    let reviews = entry(&document, "cohorts", "id", "code_review_results");
    assert_eq!(reviews["expansion"], "code_reviews");
    assert_eq!(reviews["template"], "code_review");
    assert_eq!(
        reviews["population"],
        serde_json::json!({"min": 0, "max": 1000})
    );

    assert_eq!(
        case(&document, "test_shards", "fail"),
        claimed(&[
            "escalate admission",
            "implement continuation",
            "implement read",
            "implement.exhaustion exhaustion",
        ])
    );
    assert_eq!(
        case(&document, "review", "accept"),
        claimed(&["deliver admission"])
    );
    assert_eq!(
        case(&document, "unit_tests", "execution_failed"),
        claimed(&["test_shards cohort"])
    );
    // Three members and an exhaustive pair of outcomes leave no unmatched
    // result, and a dynamic all/fewer-than pair leaves none by construction.
    for gate in ["test_shards", "code_review_results"] {
        let cases = &entry(&document, "claimants", "producer", gate)["cases"];
        assert!(
            cases
                .as_array()
                .unwrap()
                .iter()
                .all(|case| case["name"] != "contract_failed"),
            "{gate}"
        );
    }
    let outer = &entry(&document, "claimants", "producer", "prep.exhaustion")["cases"][0];
    assert_eq!(outer["claimed"], "none");
    assert_eq!(outer["ends"], "exhausted");
    let codes: BTreeSet<String> = document["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|found| text(&found["code"]))
        .collect();
    assert_eq!(
        codes,
        lines(&[
            "timing_dependent_input",
            "unhandled_exhaustion",
            "unhandled_failure",
        ])
    );
    // The fan-out counts 1,000 members in each of 5 x 10 implement visits.
    let work = &document["ceilings"]["activations"];
    let template = work["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "code_review")
        .unwrap();
    assert_eq!(template["count"], 50_000);
    assert_eq!(document["ceilings"]["loop_depth"]["deepest"], 2);
}

#[test]
fn a_guarded_input_carries_its_classifier_guard() {
    let document = document(REVENANCE);
    for (source, label) in [("auth", "auth"), ("api", "api")] {
        let edge = document["edges"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["source"] == source && edge["target"] == "join")
            .unwrap();
        assert_eq!(edge["kind"], "guarded_input");
        assert_eq!(edge["condition"]["producer"], "classify");
        assert_eq!(list(&edge["condition"]["any_of"]), [label]);
        assert_eq!(edge["back_edge"], false);
        assert!(edges(&document).contains(&format!("classify>join input_guard {label}")));
    }
}

#[test]
fn a_loop_of_one_continues_on_its_own_outcome() {
    let document = document(EXACT);
    assert_eq!(
        edges(&document),
        lines(&[
            "job>job again retry*",
            "job>job.exhaustion exhaustion retry",
        ])
    );
    assert_eq!(
        list(&entry(&document, "loops", "entry", "job")["members"]),
        ["job"]
    );
}

/// The same Ritual with the order of everything that has no order changed.
fn reordered(source: &str) -> String {
    let mut document: toml::Value = toml::from_str(source).unwrap();
    reverse(&mut document);
    let text = toml::to_string(&document).unwrap();
    assert_ne!(text, source);
    text
}

/// Reverse every array but a command's arguments.
fn reverse(value: &mut toml::Value) {
    match value {
        toml::Value::Array(items) => {
            items.reverse();
            items.iter_mut().for_each(reverse);
        }
        toml::Value::Table(table) => {
            for (key, value) in table.iter_mut() {
                if key != "command" {
                    reverse(value);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn authored_order_changes_no_byte_of_the_document() {
    for source in [
        REPAIR,
        REVIEW,
        FEATURE,
        REVENANCE,
        EXACT,
        COHORT_GATES,
        CODING_AGENT,
    ] {
        assert_eq!(bytes(source), bytes(&reordered(source)));
        let spaced = source.replace('\n', "\n\n# a comment\n");
        assert_eq!(bytes(source), bytes(&spaced));
    }
}

#[test]
fn output_is_canonical_json() {
    let output = bytes(FEATURE);
    let line = output.strip_suffix(b"\n").unwrap();
    let canonical = giwri_domain::CanonicalJson::parse(line).unwrap();
    assert_eq!(canonical.to_canonical_bytes(), line);
}

#[test]
fn every_reference_in_a_document_resolves() {
    for source in [
        REPAIR,
        REVIEW,
        FEATURE,
        REVENANCE,
        EXACT,
        COHORT_GATES,
        CODING_AGENT,
    ] {
        let document = document(source);
        let ids: BTreeSet<String> = document["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| text(&node["id"]))
            .collect();
        let edges = document["edges"].as_array().unwrap();
        for edge in edges {
            assert!(ids.contains(&text(&edge["source"])), "{edge}");
            assert!(ids.contains(&text(&edge["target"])), "{edge}");
        }
        for found in document["diagnostics"].as_array().unwrap() {
            assert!(!text(&found["location"]).contains('['), "{found}");
            for node in list(&found["nodes"]) {
                assert!(ids.contains(&node), "{found}");
            }
            for edge in found["edges"].as_array().unwrap() {
                assert!(usize::try_from(edge.as_u64().unwrap()).unwrap() < edges.len());
            }
        }
    }
}

#[test]
fn an_earlier_schema_is_unsupported() {
    let source = ONE.replace(giwri_grammar::SCHEMA_VERSION, "0.5.1");
    let source = source.as_str();
    let output = graph(source, &["--json"]);
    assert_eq!(output.code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "unsupported_schema_version");
    let output = graph(source, &[]);
    assert_eq!(output.code, ExitCode::from(1));
    assert_eq!(output.stdout, b"");
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.starts_with("giwri_schema: "), "{message}");
}

#[test]
fn a_refused_ritual_reports_its_refusal_and_no_document() {
    let refused = REPAIR.replace("entries = [\"a\"]", "entries = [\"b\"]");
    let output = graph(&refused, &["--json"]);
    assert_eq!(output.code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "invalid_entry");
    assert_eq!(envelope.get("payload"), None);
}

#[test]
fn the_text_view_names_every_node() {
    let output = graph(FEATURE, &[]);
    assert!(output.success());
    let view = String::from_utf8(output.stdout).unwrap();
    for line in nodes(&document(FEATURE)) {
        let id = line.split(' ').next().unwrap();
        assert!(view.contains(id), "{id} is missing from:\n{view}");
    }
}

/// The golden documents were read against the fixtures and the plan by hand.
/// They are pretty-printed for review; the bytes they pin are the canonical
/// encoding of the envelope around them, plus a newline.
#[test]
fn the_fixtures_match_their_hand_checked_goldens() {
    for (source, golden) in [
        (REPAIR, include_str!("goldens/admission-repair.json")),
        (REVIEW, include_str!("goldens/admission-review-loop.json")),
        (FEATURE, include_str!("goldens/admission-feature-loop.json")),
        (
            REVENANCE,
            include_str!("goldens/admission-conditional-revenance.json"),
        ),
        (EXACT, include_str!("goldens/admission-exact-reuse.json")),
        (
            COHORT_GATES,
            include_str!("goldens/admission-cohort-gates.json"),
        ),
        (
            CODING_AGENT,
            include_str!("goldens/admission-coding-agent.json"),
        ),
    ] {
        let golden: Value = serde_json::from_str(golden).unwrap();
        let envelope = serde_json::json!({ "protocol_version": 2, "payload": golden });
        let mut expected =
            giwri_domain::CanonicalJson::parse(&serde_json::to_vec(&envelope).unwrap())
                .unwrap()
                .to_canonical_bytes();
        expected.push(b'\n');
        assert_eq!(
            String::from_utf8(bytes(source)).unwrap(),
            String::from_utf8(expected).unwrap()
        );
    }
}

#[test]
fn a_value_comparison_is_carried_and_shown() {
    let source = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"x\"]\nbinding = [{ kind = \"create\", path = \"/out/\" }]\nslots.v = { path = \"/out/v.json\", kind = \"json\", shape = { type = \"object\", fields = { n = { type = \"integer\", min = 0, max = 9 } } } }\n[ritual.summon.b]\ncommand = [\"x\"]\nwhen = { value = \"a.v.n\", gt = 3 }\n"
    );
    let document = document(source);
    let edge = entry(&document, "edges", "kind", "when");
    assert_eq!(edge["condition"]["test"], "value");
    assert_eq!(edge["condition"]["path"], "a.v.n");
    assert_eq!(
        edge["condition"]["comparison"],
        serde_json::json!({ "operator": "gt", "threshold": 3 })
    );
    let view = String::from_utf8(graph(source, &[]).stdout).unwrap();
    assert!(view.contains("if a a.v.n {"), "{view}");
}

#[test]
fn the_text_view_shows_a_disposition_condition() {
    let view = String::from_utf8(graph(REPAIR, &[]).stdout).unwrap();
    // The two alternatives differ only in their detail, so the view must show it.
    for code in ["slot_kind_mismatch", "slot_missing"] {
        let edge = format!(
            "b -> c when if b contract_failed detail {{\"code\":\"{code}\",\"slot\":\"file\"}}"
        );
        assert!(view.contains(&edge), "{view}");
    }
}

#[test]
fn the_text_view_shows_an_attempt_condition() {
    let condition = TopologyCondition {
        producer: "b".to_owned(),
        test: TopologyTest::Disposition {
            disposition: "execution_failed".to_owned(),
            detail: None,
            attempt: Some(serde_json::json!({ "kind": "exited", "code": 3 })),
        },
    };
    assert_eq!(
        super::condition_text(&condition),
        "b execution_failed attempt {\"code\":3,\"kind\":\"exited\"}"
    );
}

/// Every shipped example, by name.
const EXAMPLES: [(&str, &str); 7] = [
    (
        "boundary-summons",
        include_str!("../../../../examples/boundary-summons/ritual.toml"),
    ),
    (
        "bounded-review",
        include_str!("../../../../examples/bounded-review/ritual.toml"),
    ),
    (
        "feature-loop",
        include_str!("../../../../examples/feature-loop/ritual.toml"),
    ),
    // The composed example's inline twin: what its parent composes to.
    (
        "composed-feature-loop",
        include_str!("../../../../examples/composed-feature-loop/rituals/inline.ritual.toml"),
    ),
    (
        "hermetic-hello",
        include_str!("../../../../examples/hermetic-hello/ritual.toml"),
    ),
    (
        "least-authority",
        include_str!("../../../../examples/least-authority/ritual.toml"),
    ),
    (
        "secret-delivery",
        include_str!("../../../../examples/secret-delivery/ritual.toml"),
    ),
];

/// `check` lists exactly the static document's diagnostics: one line each,
/// after a verdict naming how many. Its JSON is the static document itself,
/// byte for byte, so the reports and the topology they name travel together.
fn check_lists_the_reports_of(source: &str) {
    let output = run("check", source, &[]);
    assert!(
        output.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let view = String::from_utf8(output.stdout).unwrap();
    let document = document(source);
    let reports = document["diagnostics"].as_array().unwrap();
    let mut lines = view.lines();
    let acknowledged = reports
        .iter()
        .filter(|found| found["acknowledged"] == true)
        .count();
    assert_eq!(
        lines.next().unwrap(),
        format!(
            "ritual {}: accepted with {} report{}{}",
            text(&document["ritual"]),
            reports.len(),
            if reports.len() == 1 { "" } else { "s" },
            if acknowledged == 0 {
                String::new()
            } else {
                format!(", {acknowledged} acknowledged")
            }
        )
    );
    let listed: Vec<String> = lines.map(ToOwned::to_owned).collect();
    let expected: Vec<String> = reports
        .iter()
        .map(|found| {
            format!(
                "  {} at {}: {}{}",
                text(&found["code"]),
                text(&found["location"]),
                text(&found["message"]),
                if found["acknowledged"] == true {
                    " (acknowledged)"
                } else {
                    ""
                }
            )
        })
        .collect();
    assert_eq!(listed, expected);
    let json = run("check", source, &["--json"]);
    assert!(json.success());
    assert_eq!(json.stdout, bytes(source));
}

/// `check` accepts every shipped example and every accepted fixture, and
/// lists the reports of each.
#[test]
fn check_lists_the_reports_of_every_accepted_ritual() {
    let fixtures = [
        REPAIR,
        REVIEW,
        FEATURE,
        REVENANCE,
        EXACT,
        COHORT_GATES,
        CODING_AGENT,
    ];
    std::thread::scope(|scope| {
        for source in EXAMPLES.iter().map(|(_, source)| *source).chain(fixtures) {
            scope.spawn(move || check_lists_the_reports_of(source));
        }
    });
}

/// The §7.3 reports of the shipped examples, by code: what an author of
/// each is told without being refused.
#[test]
fn check_reports_each_shipped_example_by_code() {
    let codes = |source: &str| -> BTreeSet<String> {
        document(source)["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|found| text(&found["code"]))
            .collect()
    };
    for (name, source) in EXAMPLES {
        let expected: &[&str] = match name {
            // Its review group's fail-fast stop can cancel the reviewers
            // whose notes are read optionally, and the outer feature loop's
            // exhaustion is left unhandled by design (§2.3). The bounded
            // review's `report` claims both its gate's `done` and its
            // exhaustion, so it has only failure reports.
            "feature-loop" => &[
                "timing_dependent_input",
                "unhandled_exhaustion",
                "unhandled_failure",
            ],
            // Its test suites run as a fail-fast group, read optionally
            // through the `test` Alcove.
            "composed-feature-loop" => &["timing_dependent_input", "unhandled_failure"],
            _ => &["unhandled_failure"],
        };
        assert_eq!(
            codes(source),
            expected.iter().map(|code| (*code).to_owned()).collect(),
            "{name}"
        );
    }
}

/// One report is counted in the singular.
#[test]
fn check_counts_a_single_report_in_the_singular() {
    let one = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"one\"\nentries = [\"only\"]\n\
        default-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.only]\ncommand = [\"true\"]\n"
    );
    let output = run("check", one, &[]);
    assert!(output.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "ritual one: accepted with 1 report\n  unhandled_failure at ritual.summon.only: results of \
         'only' ending execution_failed are handled by nothing and end as a failure leaf\n"
    );
}

/// An authored `env.HOME` may move `HOME` off the home facility, and `check`
/// warns when it names no place the payload can write: not `/tmp`, not the
/// home facility, and not one of the Summon's own writable scopes.
#[test]
fn check_warns_when_an_authored_home_names_no_writable_place() {
    let homed = |home: &str, binding: &str| {
        format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[ritual]\nname = \"one\"\nentries = [\"only\"]\n\
             default-runtime = \"local\"\n[ritual.runtime.local]\nenv = {{ HOME = \"{home}\" }}\n\
             [ritual.summon.only]\ncommand = [\"true\"]\n{binding}",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        )
    };
    let warnings = |text: &str| -> Vec<Value> {
        let output = run("check", text, &["--json"]);
        assert!(output.success(), "a warning never fails check");
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
        envelope
            .get("warnings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };

    let warned = warnings(&homed("/opt/home", ""));
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert_eq!(warned[0]["code"], "authored_home_unwritable");
    assert_eq!(warned[0]["location"], "ritual.runtime.local.env.HOME");
    assert!(
        warned[0]["message"]
            .as_str()
            .unwrap()
            .contains("'only' cannot write /opt/home"),
        "{warned:?}"
    );
    let text = run("check", &homed("/opt/home", ""), &[]);
    assert!(text.success());
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("warning: ritual.runtime.local.env.HOME: 'only' cannot write /opt/home"),
        "the text view lists the warning after the reports"
    );
    let read_only = homed(
        "/work/home",
        "binding = [{ kind = \"read\", path = \"/work/\" }]\n",
    );
    assert_eq!(
        warnings(&read_only).len(),
        1,
        "a read scope is not writable"
    );

    for quiet in [
        homed("/tmp/home", ""),
        homed("/home/giwri", ""),
        homed("/home/giwri/sub", ""),
        homed(
            "/work/home",
            "binding = [{ kind = \"create\", path = \"/work/\" }]\n",
        ),
    ] {
        assert!(warnings(&quiet).is_empty(), "{quiet}");
    }
}

/// A refused Ritual fails `check` with its refusal and no document, exactly
/// as `validate` and `graph` refuse it; a 0.5.1 document is unsupported.
#[test]
fn check_fails_on_a_refusal_and_an_earlier_schema() {
    let refused = REPAIR.replace("entries = [\"a\"]", "entries = [\"b\"]");
    let output = run("check", &refused, &["--json"]);
    assert_eq!(output.code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "invalid_entry");
    assert_eq!(envelope.get("payload"), None);
    let validated = run("validate", &refused, &["--json"]);
    assert_eq!(validated.stdout, output.stdout);
    let output = run("check", &refused, &[]);
    assert_eq!(output.code, ExitCode::from(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, run("validate", &refused, &[]).stderr);

    let earlier = ONE.replace(giwri_grammar::SCHEMA_VERSION, "0.5.1");
    let output = run("check", &earlier, &["--json"]);
    assert_eq!(output.code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "unsupported_schema_version");
}

/// `--file` always names a document, so a file whose name parses as a
/// record identity is still read as a Ritual.
#[test]
fn file_names_a_document_even_when_it_looks_like_a_record() {
    let directory = TempDir::new().unwrap();
    let name = "graph_instance:01920000-0000-7000-8000-000000000001";
    let ritual = directory.path().join(name);
    fs::write(&ritual, REPAIR).unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &[
            "giwri",
            "--json",
            "graph",
            "--file",
            ritual.to_str().unwrap(),
        ],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(stdout, bytes(REPAIR));
    // Named both ways it is the ordinary usage error, not an overlay.
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &["giwri", "graph", name, "--file", ritual.to_str().unwrap()],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout, b"");
}

const ONE: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"one\"\nentries = [\"only\"]\n\
    default-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.only]\ncommand = [\"true\"]\n"
);
const ONE_ACKNOWLEDGED: &str =
    "[ritual.acknowledge.only]\nunhandled_failure = [\"execution_failed\"]\n";
const ONE_REPORT: &str = "  unhandled_failure at ritual.summon.only: results of 'only' ending \
    execution_failed are handled by nothing and end as a failure leaf";

/// `check --strict` fails, with exit code 3 and otherwise the same output,
/// exactly when some report is not acknowledged; an acknowledged report is
/// still listed, marked, in `check`, in `graph`'s text view, and in the
/// document.
#[test]
fn check_strict_fails_only_on_an_unacknowledged_report() {
    let plain = run("check", ONE, &[]);
    assert!(plain.success());
    let strict = run("check", ONE, &[]);
    assert_eq!(strict.stdout, plain.stdout);
    let strict = run_strict(ONE, &[]);
    assert_eq!(strict.code, ExitCode::from(3));
    assert_eq!(
        String::from_utf8(strict.stdout).unwrap(),
        format!(
            "ritual one: accepted with 1 report\n{ONE_REPORT}\nstrict: 1 report is not acknowledged\n"
        )
    );
    let json = run_strict(ONE, &["--json"]);
    assert_eq!(json.code, ExitCode::from(3));
    assert_eq!(json.stdout, bytes(ONE));

    let acknowledged = format!("{ONE}{ONE_ACKNOWLEDGED}");
    let strict = run_strict(&acknowledged, &[]);
    assert!(strict.success());
    assert_eq!(
        String::from_utf8(strict.stdout).unwrap(),
        format!(
            "ritual one: accepted with 1 report, 1 acknowledged\n{ONE_REPORT} (acknowledged)\n"
        )
    );
    assert_eq!(
        document(&acknowledged)["diagnostics"][0]["acknowledged"],
        true
    );
    assert!(
        document(ONE)["diagnostics"][0]
            .get("acknowledged")
            .is_none()
    );
    let json = run_strict(&acknowledged, &["--json"]);
    assert!(json.success());
    assert_eq!(json.stdout, bytes(&acknowledged));
    let view = String::from_utf8(graph(&acknowledged, &[]).stdout).unwrap();
    assert!(
        view.contains(&format!("{ONE_REPORT} (acknowledged)\n")),
        "{view}"
    );

    // Two reports, one acknowledged: the plural, and only the other counts.
    let two = ONE.replace("command = [\"true\"]", "command = [\"true\"]\nslots.f = { path = \"/out/f\", kind = \"file\" }\nbinding = [{ kind = \"create\", path = \"/out/\" }]");
    let strict = run_strict(&format!("{two}{ONE_ACKNOWLEDGED}"), &[]);
    assert_eq!(strict.code, ExitCode::from(3));
    let view = String::from_utf8(strict.stdout).unwrap();
    assert!(
        view.starts_with("ritual one: accepted with 2 reports, 1 acknowledged\n"),
        "{view}"
    );
    assert!(
        view.ends_with("\nstrict: 1 report is not acknowledged\n"),
        "{view}"
    );
    let strict = run_strict(&two, &[]);
    let view = String::from_utf8(strict.stdout).unwrap();
    assert!(
        view.ends_with("\nstrict: 2 reports are not acknowledged\n"),
        "{view}"
    );
}

fn run_strict(source: &str, flags: &[&str]) -> Output {
    let directory = TempDir::new().unwrap();
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).unwrap();
    let mut args = vec!["giwri"];
    args.extend(flags);
    args.extend(["check", "--strict", ritual.to_str().unwrap()]);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&args, &mut stdout, &mut stderr);
    Output {
        code,
        stdout,
        stderr,
    }
}

/// Every shipped example acknowledges what it leaves unhandled.
#[test]
fn every_shipped_example_passes_check_strict() {
    for (name, source) in EXAMPLES {
        let output = run_strict(source, &[]);
        assert!(
            output.success(),
            "{name}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// An acknowledgement of a report that does not occur refuses the Ritual
/// wherever it is validated, strict or not.
#[test]
fn a_stale_acknowledgement_refuses_the_ritual() {
    let stale = format!("{ONE}[ritual.acknowledge.only]\nunhandled_exhaustion = true\n");
    for output in [
        run("check", &stale, &["--json"]),
        run_strict(&stale, &["--json"]),
        run("validate", &stale, &["--json"]),
        graph(&stale, &["--json"]),
    ] {
        assert_eq!(output.code, ExitCode::from(1));
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope["error"]["code"], "stale_acknowledgement");
        let message = text(&envelope["error"]["message"]);
        assert!(
            message.contains("ritual.acknowledge.only.unhandled_exhaustion"),
            "{message}"
        );
    }
    let malformed = format!("{ONE}[ritual.acknowledge.only]\nunhandled_exhaustion = false\n");
    let output = run("check", &malformed, &["--json"]);
    assert_eq!(output.code, ExitCode::from(1));
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(envelope["error"]["code"], "invalid_acknowledgement");
}

/// `giwri graph <document> --summon <name>` with `flags` before `graph`.
fn neighbourhood(source: &str, summon: &str, flags: &[&str]) -> Output {
    let directory = TempDir::new().unwrap();
    let ritual = directory.path().join("ritual.toml");
    fs::write(&ritual, source).unwrap();
    let mut args = vec!["giwri"];
    args.extend(flags);
    args.extend(["graph", ritual.to_str().unwrap(), "--summon", summon]);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&args, &mut stdout, &mut stderr);
    Output {
        code,
        stdout,
        stderr,
    }
}

fn neighbourhood_document(source: &str, summon: &str) -> Value {
    let output = neighbourhood(source, summon, &["--json"]);
    assert!(
        output.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
    envelope["payload"].clone()
}

fn summons(document: &Value) -> Vec<String> {
    document["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["kind"] == "summon")
        .map(|node| text(&node["id"]))
        .collect()
}

fn items<'v>(document: &'v Value, list: &str) -> &'v Vec<Value> {
    document[list].as_array().unwrap()
}

/// Whether `node` names `summon` or its loop's exhaustion.
fn names(item: &Value, summon: &str) -> bool {
    item == summon || *item == format!("{summon}.exhaustion").as_str()
}

/// A neighbourhood keeps exactly the reports naming its Summon, each with
/// its edge positions renumbered onto the same dependencies.
fn assert_reports_filtered(
    full: &Value,
    part: &Value,
    summon: &str,
    touching: &[&Value],
    ids: &BTreeSet<String>,
) {
    let reports: Vec<&Value> = items(full, "diagnostics")
        .iter()
        .filter(|found| {
            found["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| names(node, summon))
        })
        .collect();
    let kept = items(part, "diagnostics");
    assert_eq!(kept.len(), reports.len(), "{summon}");
    for (kept, original) in kept.iter().zip(&reports) {
        for field in ["code", "location", "message", "nodes"] {
            assert_eq!(kept[field], original[field]);
        }
        // An edge position names the same dependency in both.
        let original_edges: Vec<&Value> = original["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|position| {
                &items(full, "edges")[usize::try_from(position.as_u64().unwrap()).unwrap()]
            })
            .filter(|edge| touching.contains(edge))
            .collect();
        let kept_edges: Vec<&Value> = kept["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|position| {
                &items(part, "edges")[usize::try_from(position.as_u64().unwrap()).unwrap()]
            })
            .collect();
        assert_eq!(kept_edges, original_edges);
    }
    for found in kept {
        for node in list(&found["nodes"]) {
            assert!(ids.contains(&node), "{found}");
        }
    }
}

/// The neighbourhood is the full document filtered to one Summon: the same
/// types and node ids, every dependency touching it, its loops and groups,
/// the claimants of each of its cases, and the reports that name it.
#[test]
fn a_summons_neighbourhood_is_a_filtered_view_of_the_document() {
    for source in [REVIEW, FEATURE, REPAIR] {
        let full = document(source);
        for summon in summons(&full) {
            let part = neighbourhood_document(source, &summon);
            for field in [
                "topology_schema",
                "normalized_definition",
                "giwri_schema",
                "ritual",
            ] {
                assert_eq!(part[field], full[field], "{field}");
            }
            let ids: BTreeSet<String> = items(&part, "nodes")
                .iter()
                .map(|node| text(&node["id"]))
                .collect();
            assert!(ids.contains(&summon), "{summon}: {ids:?}");
            for node in items(&part, "nodes") {
                assert!(items(&full, "nodes").contains(node), "{node}");
            }
            let touching: Vec<&Value> = items(&full, "edges")
                .iter()
                .filter(|edge| names(&edge["source"], &summon) || names(&edge["target"], &summon))
                .collect();
            assert_eq!(
                items(&part, "edges").iter().collect::<Vec<_>>(),
                touching,
                "{summon}"
            );
            for edge in items(&part, "edges") {
                assert!(ids.contains(&text(&edge["source"])), "{edge}");
                assert!(ids.contains(&text(&edge["target"])), "{edge}");
            }
            let claimants: Vec<&Value> = items(&full, "claimants")
                .iter()
                .filter(|producer| names(&producer["producer"], &summon))
                .collect();
            assert_eq!(
                items(&part, "claimants").iter().collect::<Vec<_>>(),
                claimants
            );
            let loops: Vec<&Value> = items(&full, "loops")
                .iter()
                .filter(|item| {
                    item["entry"] == summon.as_str() || list(&item["members"]).contains(&summon)
                })
                .collect();
            assert_eq!(items(&part, "loops").iter().collect::<Vec<_>>(), loops);
            let cohorts: Vec<&Value> = items(&full, "cohorts")
                .iter()
                .filter(|item| list(&item["members"]).contains(&summon))
                .collect();
            assert_eq!(items(&part, "cohorts").iter().collect::<Vec<_>>(), cohorts);
            assert_reports_filtered(&full, &part, &summon, &touching, &ids);
            let ceilings = &part["ceilings"]["activations"];
            assert_eq!(ceilings["total"], full["ceilings"]["activations"]["total"]);
            assert_eq!(
                list(
                    &ceilings["nodes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|count| count["id"].clone())
                        .collect()
                ),
                vec![summon.clone()]
            );
        }
    }
}

/// The review loop's `decide` and the reports that name it, as text.
#[test]
fn a_summons_neighbourhood_text_names_its_inputs_cases_and_reports() {
    let part = neighbourhood_document(REVIEW, "decide");
    assert!(
        !items(&part, "diagnostics").is_empty(),
        "every Summon has a report"
    );
    let output = neighbourhood(REVIEW, "decide", &[]);
    assert!(output.success());
    let view = String::from_utf8(output.stdout).unwrap();
    assert!(view.starts_with("summon decide of ritual "), "{view}");
    assert!(view.contains("\nneeds:\n"), "{view}");
    assert!(view.contains("\nneeded by:\n"), "{view}");
    assert!(view.contains("summarize.summary"), "{view}");
    assert!(view.contains("\ncases:\n"), "{view}");
    for producer in items(&part, "claimants") {
        for case in producer["cases"].as_array().unwrap() {
            assert!(
                view.contains(&format!(
                    "  {} {}:",
                    text(&producer["producer"]),
                    text(&case["name"])
                )),
                "{view}"
            );
        }
    }
    for found in items(&part, "diagnostics") {
        assert!(view.contains(&text(&found["message"])), "{view}");
    }
    assert!(view.contains("\nloops:\n  review"), "{view}");
    // Each potential claimant is named with how it claims: a group member
    // by its group, an admission by its alternative's position.
    let member = String::from_utf8(neighbourhood(FEATURE, "unit_tests", &[]).stdout).unwrap();
    for (source, summon, view) in [(REVIEW, "decide", &view), (FEATURE, "unit_tests", &member)] {
        for producer in items(&neighbourhood_document(source, summon), "claimants") {
            for case in producer["cases"].as_array().unwrap() {
                for claim in case["claimants"].as_array().unwrap() {
                    let named = match claim["alternative"].as_u64() {
                        Some(position) => format!(
                            "{} ({} {position})",
                            text(&claim["claimant"]),
                            text(&claim["by"])
                        ),
                        None => format!("{} ({})", text(&claim["claimant"]), text(&claim["by"])),
                    };
                    assert!(view.contains(&named), "{named}\n---\n{view}");
                }
            }
        }
    }
    assert!(member.contains("(cohort)"), "{member}");
    for word in view.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        assert!(
            !["edge", "edges", "route", "routes", "skipped", "successor"].contains(&word),
            "push vocabulary '{word}' in {view}"
        );
    }
}

/// An unknown name, and a node that is not a Summon, are refused.
#[test]
fn a_neighbourhood_refuses_what_is_not_a_summon() {
    for name in ["nope", "review.exhaustion"] {
        let output = neighbourhood(REVIEW, name, &["--json"]);
        assert_eq!(output.code, ExitCode::from(1), "{name}");
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope["error"]["code"], "unknown_summon", "{name}");
    }
    let group = neighbourhood(FEATURE, "test_shards", &["--json"]);
    assert_eq!(group.code, ExitCode::from(1), "a group is not a Summon");
    let output = neighbourhood(REVIEW, "nope", &[]);
    assert!(String::from_utf8(output.stderr).unwrap().contains("'nope'"));
}

/// `--summon` renders one Summon of a Ritual document: given a recorded
/// identity instead, it is a usage error before anything is read.
#[test]
fn a_neighbourhood_of_a_recorded_identity_is_a_usage_error() {
    let id = giwri_domain::RecordId::generate(giwri_domain::RecordKind::GraphInstance).to_string();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(
        &["giwri", "graph", &id, "--summon", "review"],
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::from(2));
    assert_eq!(stdout.len(), 0);
    assert!(
        String::from_utf8(stderr)
            .unwrap()
            .contains("name the document, not a recorded identity")
    );
}
