use crate::{GraphErrorKind, ValidatedRitual};
use giwri_grammar::{Name, RitualDocument};

const BOUNDED_ROUTE: &str = r#"
giwri_schema = "0.5.1"

[ritual]
name = "review-plan"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.model_tier]
kind = "json"
shape = { type = "enum", values = ["mid", "high"] }
default = "mid"

[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 5

[ritual.argument.seed]
kind = "json"
shape = { type = "string", max_bytes = 128 }
default = "initial plan"

[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.max_rounds" }
carry.plan = { kind = "tree", first = "project.capture", next = "fold.plan" }
binding = [{ kind = "create", path = "/out" }]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "invocation.model_tier", env = "MODEL_TIER" },
  { from = "visit.number", env = "ROUND" },
]
slots.notes = { path = "/out/notes", kind = "file" }
policy.resolved = ["summarize", "check"]

[ritual.summon.summarize]
command = ["true"]
input = [{ from = "review.notes", target = "/in/notes", access = "read" }]
binding = [{ kind = "create", path = "/out" }]
slots.summary = { path = "/out/summary", kind = "file" }

[ritual.summon.check]
command = ["true"]
input = [{ from = "review.notes", target = "/in/notes", access = "read" }]
binding = [{ kind = "create", path = "/out" }]
slots.findings = { path = "/out/findings", kind = "file" }

[ritual.summon.decide]
command = ["true"]
input = [
  { from = "summarize.summary", target = "/in/summary", access = "read" },
  { from = "check.findings", target = "/in/findings", access = "read" },
]
binding = [{ kind = "create", path = "/out" }]
slots.assessment = { path = "/out/assessment", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
route = [
  { when = { output = "assessment.verdict", eq = "revise" }, to = ["fold"] },
  { when = { output = "assessment.verdict", eq = "done" }, to = ["report"] },
]

[ritual.summon.fold]
command = ["true"]
binding = [{ kind = "create", path = "/out" }]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment", access = "read" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
command = ["true"]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment", access = "read" },
]
"#;

fn name(value: &str) -> Name {
    Name::new(value).expect("fixture name is valid")
}

fn parse(text: &str) -> Result<ValidatedRitual, crate::GraphError> {
    // Staging only: the accepted authored mapping stays 0.5.0 until the new
    // parser/runtime cutover is wired atomically. Exercising the additive
    // grammar fields under today's accepted version keeps graph tests useful
    // without publishing or accepting the proposed schema early.
    let staged = text.replace(
        "giwri_schema = \"0.5.1\"",
        &format!("giwri_schema = \"{}\"", giwri_grammar::SCHEMA_VERSION),
    );
    let document = RitualDocument::parse(&staged).expect("bounded route fixture parses");
    ValidatedRitual::validate(document.ritual)
}

#[test]
fn approved_control_shape_derives_route_edges_and_the_carry_back_edge() {
    let graph = parse(BOUNDED_ROUTE).expect("the bounded control shape validates");
    let edge_pairs = graph
        .edges()
        .iter()
        .map(|edge| (edge.producer.as_str(), edge.consumer.as_str()))
        .collect::<Vec<_>>();

    assert!(edge_pairs.contains(&("decide", "fold")));
    assert!(edge_pairs.contains(&("decide", "report")));
    assert!(edge_pairs.contains(&("fold", "review")));
    let back_edge = graph
        .edges()
        .iter()
        .find(|edge| edge.producer == name("fold") && edge.consumer == name("review"))
        .expect("carry.next derives the cycle back edge");
    assert!(back_edge.is_order_only());

    let cycle = graph.cycle().expect("one bounded cycle is inferred");
    assert_eq!(cycle.entry, name("review"));
    assert_eq!(cycle.back_edge, (name("fold"), name("review")));
    assert_eq!(cycle.members.len(), 5);
    assert_eq!(
        graph
            .policy(&name("decide"))
            .unwrap()
            .route()
            .unwrap()
            .0
            .len(),
        2,
        "typed route metadata remains exact rather than becoming a legacy policy union"
    );
    let successors = graph.successors();
    assert!(successors[&name("decide")].contains(&name("fold")));
    assert!(
        !successors
            .get(&name("fold"))
            .is_some_and(|next| next.contains(&name("review")))
    );
}

#[test]
fn route_target_must_match_an_existing_derived_edge() {
    let invalid = BOUNDED_ROUTE.replacen(
        "eq = \"revise\" }, to = [\"fold\"]",
        "eq = \"revise\" }, to = [\"review\"]",
        1,
    );
    let error = parse(&invalid).expect_err("route targets cannot invent value edges");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::RouteTargetHasNoDerivedEdge { source, target }
            if source == &name("decide") && target == &name("review")
    ));
}

#[test]
fn visit_budget_and_carry_seed_contract_fail_closed_when_unprovable() {
    let weak_budget = BOUNDED_ROUTE.replace(
        "shape = { type = \"integer\", min = 1, max = 10 }",
        "shape = { type = \"integer\", min = 0, max = 10 }",
    );
    let error = parse(&weak_budget).expect_err("visit budget must prove the hard range");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { .. }
    ));

    let invalid_seed =
        BOUNDED_ROUTE.replace("first = \"project.capture\"", "first = \"fold.plan\"");
    let error = parse(&invalid_seed).expect_err("carry.first cannot depend on a later Summon");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { .. }
    ));
}
