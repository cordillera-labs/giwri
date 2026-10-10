use crate::{GraphErrorKind, ValidatedRitual};
use giwri_grammar::{Name, RitualDocument, SlotRef};

#[test]
fn static_reachability_walks_terminate_when_a_malformed_edge_set_cycles() {
    let a = name("a");
    let b = name("b");
    let unreachable = name("unreachable");
    let outgoing = std::collections::BTreeMap::from([
        (a.clone(), std::collections::BTreeSet::from([b.clone()])),
        (b.clone(), std::collections::BTreeSet::from([a.clone()])),
    ]);
    assert!(!super::is_reachable(&a, &unreachable, &outgoing));

    // A self-routing fork is also the path start. Its parent relation is
    // internally consistent, but it cannot reach a distinct join.
    let self_loop = std::collections::BTreeMap::from([(
        a.clone(),
        std::collections::BTreeSet::from([a.clone()]),
    )]);
    let incoming = self_loop.clone();
    assert!(!super::has_unique_linear_path(
        &a, &a, &b, &self_loop, &incoming, None, false,
    ));

    let dead_end =
        std::collections::BTreeMap::from([(a.clone(), std::collections::BTreeSet::new())]);
    let dead_end_incoming = std::collections::BTreeMap::from([(
        a.clone(),
        std::collections::BTreeSet::from([b.clone()]),
    )]);
    assert!(!super::has_unique_linear_path(
        &b,
        &a,
        &unreachable,
        &dead_end,
        &dead_end_incoming,
        None,
        false,
    ));

    let next = name("next");
    let outgoing = std::collections::BTreeMap::from([
        (a.clone(), std::collections::BTreeSet::from([b.clone()])),
        (b.clone(), std::collections::BTreeSet::from([next.clone()])),
        (
            next.clone(),
            std::collections::BTreeSet::from([unreachable.clone()]),
        ),
        (unreachable.clone(), std::collections::BTreeSet::new()),
    ]);
    let incoming = std::collections::BTreeMap::from([
        (b.clone(), std::collections::BTreeSet::from([a.clone()])),
        (next.clone(), std::collections::BTreeSet::from([b.clone()])),
        (
            unreachable.clone(),
            std::collections::BTreeSet::from([next.clone()]),
        ),
    ]);
    let members = std::collections::BTreeSet::from([a.clone(), b.clone(), unreachable.clone()]);
    assert!(!super::has_unique_linear_path(
        &a,
        &b,
        &unreachable,
        &outgoing,
        &incoming,
        Some(&members),
        true,
    ));
}

#[test]
fn co_selected_targets_respect_routes_policies_and_derived_defaults() {
    let routed = parse(BOUNDED_ROUTE).unwrap();
    let route_sets =
        super::co_selected_target_sets(routed.ritual(), &name("decide"), routed.edges());
    assert_eq!(route_sets.len(), 2);
    assert!(route_sets.iter().all(|targets| targets.len() == 1));

    let policy = parse(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "policy-targets"
entries = ["fork"]
default-runtime = "offline"
[ritual.runtime.offline]
[ritual.summon.fork]
command = ["true"]
policy.resolved = ["left", "right"]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["true"]
"#,
    )
    .unwrap();
    let policy_sets =
        super::co_selected_target_sets(policy.ritual(), &name("fork"), policy.edges());
    assert_eq!(
        policy_sets,
        [std::collections::BTreeSet::from([
            name("left"),
            name("right")
        ])]
    );

    let default = parse(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "derived-default"
entries = ["producer"]
default-runtime = "offline"
[ritual.runtime.offline]
[ritual.summon.producer]
command = ["true"]
binding = [{ kind = "create", path = "/out" }]
slots.result = { path = "/out/result", kind = "file" }
[ritual.summon.consumer]
command = ["true"]
input = [{ from = "producer.result", target = "/in/result", access = "read" }]
"#,
    )
    .unwrap();
    let default_sets =
        super::co_selected_target_sets(default.ritual(), &name("producer"), default.edges());
    assert_eq!(
        default_sets,
        [std::collections::BTreeSet::from([name("consumer")])]
    );
}

#[test]
fn one_linear_fork_path_cannot_substitute_for_two_join_inputs() {
    let fork = name("fork");
    let start = name("start");
    let left = name("left");
    let right = name("right");
    let outgoing = std::collections::BTreeMap::from([
        (
            fork.clone(),
            std::collections::BTreeSet::from([start.clone()]),
        ),
        (
            start.clone(),
            std::collections::BTreeSet::from([left.clone()]),
        ),
        (
            left.clone(),
            std::collections::BTreeSet::from([right.clone()]),
        ),
    ]);
    let incoming = std::collections::BTreeMap::from([
        (
            start.clone(),
            std::collections::BTreeSet::from([fork.clone()]),
        ),
        (
            left.clone(),
            std::collections::BTreeSet::from([start.clone()]),
        ),
        (
            right.clone(),
            std::collections::BTreeSet::from([left.clone()]),
        ),
    ]);
    assert!(!super::proves_join_branches(
        &fork,
        &std::collections::BTreeSet::from([start]),
        &std::collections::BTreeSet::from([left, right]),
        &outgoing,
        &incoming,
        None,
        false,
    ));
}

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

const STRUCTURED_JOIN_ROUTE: &str = r#"
giwri_schema = "0.5.1"

[ritual]
name = "structured-join"
entries = ["fork"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.summon.fork]
command = ["true"]
binding = [{ kind = "create", path = "/out" }]
slots.choice = { path = "/out/choice", kind = "json", shape = { type = "enum", values = ["go"] } }
route = [{ when = { output = "choice", eq = "go" }, to = ["left", "right"] }]

[ritual.summon.left]
command = ["true"]
input = [{ from = "fork.choice", target = "/in/choice", access = "read" }]
binding = [{ kind = "create", path = "/out" }]
slots.result = { path = "/out/result", kind = "file" }

[ritual.summon.right]
command = ["true"]
input = [{ from = "fork.choice", target = "/in/choice", access = "read" }]
binding = [{ kind = "create", path = "/out" }]
slots.result = { path = "/out/result", kind = "file" }

[ritual.summon.join]
command = ["true"]
input = [
  { from = "left.result", target = "/in/left", access = "read" },
  { from = "right.result", target = "/in/right", access = "read" },
]
binding = [{ kind = "create", path = "/out" }]
"#;

fn name(value: &str) -> Name {
    Name::new(value).expect("fixture name is valid")
}

fn parse(text: &str) -> Result<ValidatedRitual, crate::GraphError> {
    // Keep the fixture aligned with the parser's current accepted version as
    // the feature-level tests exercise the same latest-only authored surface.
    let staged = text.replace(
        "giwri_schema = \"0.5.1\"",
        &format!("giwri_schema = \"{}\"", giwri_grammar::SCHEMA_VERSION),
    );
    let document = RitualDocument::parse(&staged).expect("bounded route fixture parses");
    ValidatedRitual::validate(document.ritual)
}

#[test]
fn recurrence_diagnostics_cover_the_closed_error_vocabulary() {
    use crate::recurrence::RecurrenceError;

    let cases = [
        (
            RecurrenceError::UnknownEdgeEndpoint,
            "bounded recurrence contains an edge to an undeclared Summon",
        ),
        (
            RecurrenceError::UnboundedCycle,
            "dependency cycle has no max_visits annotation and would be unbounded",
        ),
        (
            RecurrenceError::BoundOutsideCycle,
            "max_visits is declared outside the graph's unique control cycle",
        ),
        (
            RecurrenceError::MultipleCycles,
            "the first bounded-recurrence slice admits one cyclic component only",
        ),
        (
            RecurrenceError::MultipleEntries,
            "the bounded cycle has more than one external entry",
        ),
        (
            RecurrenceError::AmbiguousBackEdge,
            "the bounded cycle does not have exactly one edge whose removal makes its body acyclic",
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(super::recurrence_error_message(&error), expected);
    }
}

#[test]
fn multiple_cycles_are_reported_through_the_recurrence_validator() {
    let document = r#"
giwri_schema = "0.5.1"

[ritual]
name = "two-cycles"
entries = ["first", "other"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 2 }
default = 2

[ritual.summon.first]
command = ["true"]
after = ["first_back"]
max_visits = { from = "invocation.rounds" }

[ritual.summon.first_back]
command = ["true"]
after = ["first"]
policy.resolved = ["first"]

[ritual.summon.other]
command = ["true"]
after = ["other_back"]

[ritual.summon.other_back]
command = ["true"]
after = ["other"]
policy.resolved = ["other"]
"#;

    let error = parse(document).expect_err("this slice admits one cyclic component");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidRecurrence { reason }
            if reason == "the first bounded-recurrence slice admits one cyclic component only"
    ));
}

#[test]
fn typed_inputs_reject_undeclared_summon_and_gather_slots() {
    let summon_source =
        BOUNDED_ROUTE.replace("from = \"review.notes\"", "from = \"review.unknown\"");
    let error = parse(&summon_source).expect_err("a Summon cannot supply an undeclared slot");
    assert!(
        error
            .to_string()
            .contains("declares no slot named 'unknown'"),
        "{error}"
    );

    let gather_source = BOUNDED_ROUTE
        .replace(
            "slots.notes = { path = \"/out/notes\", kind = \"file\" }",
            concat!(
                "slots.notes = { path = \"/out/notes\", kind = \"file\" }\n",
                "slots.items = { path = \"/out/items\", kind = \"collection\" }"
            ),
        )
        .replace(
            "[ritual.summon.report]",
            concat!(
                "[ritual.summon.worker]\n",
                "command = [\"true\"]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.expansion.items]\n",
                "template = \"worker\"\n",
                "collection = \"review.items\"\n",
                "key = \"id\"\n",
                "item = { target = \"/in/item\", access = \"read\" }\n\n",
                "[ritual.gather.results]\n",
                "expansion = \"items\"\n",
                "member-slot = \"result\"\n",
                "slots.population = { kind = \"collection\" }\n\n",
                "[ritual.summon.report]"
            ),
        )
        .replace("from = \"decide.assessment\"", "from = \"results.unknown\"");
    let error = parse(&gather_source).expect_err("a Gather cannot supply an undeclared slot");
    assert!(
        error
            .to_string()
            .contains("declares no slot named 'unknown'"),
        "{error}"
    );

    // The public validator rejects these references earlier during edge
    // derivation. Exercise the typed-contract resolver's defensive diagnostics
    // directly so a future validation-order change cannot silently weaken them.
    let staged = BOUNDED_ROUTE.replace(
        "giwri_schema = \"0.5.1\"",
        &format!("giwri_schema = \"{}\"", giwri_grammar::SCHEMA_VERSION),
    );
    let summon_document = RitualDocument::parse(&staged).expect("the raw Summon document parses");
    let missing_summon_slot = SlotRef::parse("review.unknown").unwrap();
    let error = super::slot_value_contract(
        &summon_document.ritual,
        &missing_summon_slot,
        "test.summon_slot",
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("undeclared slot 'review.unknown'")
    );

    let gather_document =
        RitualDocument::parse(&gather_source).expect("the raw Gather document parses");
    let missing_gather_slot = SlotRef::parse("results.unknown").unwrap();
    let error = super::slot_value_contract(
        &gather_document.ritual,
        &missing_gather_slot,
        "test.gather_slot",
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("undeclared slot 'results.unknown'")
    );
}

#[test]
fn carry_rejects_a_source_that_does_not_refine_its_declared_kind() {
    let document = BOUNDED_ROUTE.replace(
        "kind = \"tree\", first = \"project.capture\"",
        "kind = \"file\", first = \"project.capture\"",
    );
    let error = parse(&document).expect_err("a captured tree cannot refine a carried file");
    assert!(
        error
            .to_string()
            .contains("source value does not refine the required contract"),
        "{error}"
    );
}

#[test]
fn typed_input_delivery_collision_with_runtime_env_is_a_graph_error() {
    let document = BOUNDED_ROUTE.replace(
        "[ritual.runtime.offline]",
        "[ritual.runtime.offline]\nenv = { MODEL_TIER = \"fixed\" }",
    );
    let error = parse(&document).expect_err("typed input cannot shadow Runtime-authored env");
    assert!(
        error
            .to_string()
            .contains("collides with Runtime-authored env"),
        "{error}"
    );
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
fn invocation_value_routes_and_file_stdin_sources_have_static_contracts() {
    let document = BOUNDED_ROUTE
        .replace(
            "policy.resolved = [\"summarize\", \"check\"]",
            "route = [{ when = { disposition = \"resolved\", source = \"invocation.model_tier\", eq = \"high\" }, to = [\"summarize\", \"check\"] }]",
        )
        .replace(
            "[ritual.summon.summarize]\ncommand = [\"true\"]",
            "[ritual.summon.summarize]\ncommand = [\"true\"]\nstdin = { from = \"review.notes\" }",
        );

    parse(&document)
        .expect("invocation values can be tested and immutable file values can feed stdin");
}

#[test]
fn a_cycle_route_can_stop_on_its_scoped_visit_number() {
    let document = BOUNDED_ROUTE.replace(
        "policy.resolved = [\"review\"]",
        "route = [{ when = { disposition = \"resolved\", source = \"visit.number\", lt = 10 }, to = [\"review\"] }]",
    );

    parse(&document).expect("the recurrent body can test its own one-based visit number");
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
fn legacy_policy_fanout_cannot_exceed_the_decision_safety_ceiling() {
    use std::fmt::Write as _;

    let mut ritual = String::from(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\nname = \"wide-policy\"\nentries = [\"source\"]\ndefault-runtime = \"offline\"\n\n[ritual.runtime.offline]\n\n[ritual.summon.source]\ncommand = [\"true\"]\npolicy.resolved = [\n",
    );
    for index in 0..257 {
        let _ = writeln!(ritual, "  \"sink-{index}\",");
    }
    ritual.push_str("]\n");
    for index in 0..257 {
        let _ = write!(
            ritual,
            "\n[ritual.summon.sink-{index}]\ncommand = [\"true\"]\n"
        );
    }

    let error = parse(&ritual).expect_err("legacy policies use the same scheduler fan-out bound");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { reason }
            if reason.contains("at most 256 distinct successor edges")
    ));
}

#[test]
fn legacy_policy_fanout_at_the_decision_safety_ceiling_is_admitted() {
    use std::fmt::Write as _;

    let mut ritual = String::from(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\nname = \"wide-policy\"\nentries = [\"source\"]\ndefault-runtime = \"offline\"\n\n[ritual.runtime.offline]\n\n[ritual.summon.source]\ncommand = [\"true\"]\npolicy.resolved = [\n",
    );
    for index in 0..256 {
        let _ = writeln!(ritual, "  \"sink-{index}\",");
    }
    ritual.push_str("]\n");
    for index in 0..256 {
        let _ = write!(
            ritual,
            "\n[ritual.summon.sink-{index}]\ncommand = [\"true\"]"
        );
    }

    let graph = parse(&ritual).expect("the safety ceiling is inclusive");
    assert_eq!(graph.edges().len(), 256);
}

fn typed_route_with_fanout(target_count: usize) -> String {
    use std::fmt::Write as _;

    let mut ritual = String::from(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\nname = \"wide-route\"\nentries = [\"source\"]\ndefault-runtime = \"offline\"\n\n[ritual.runtime.offline]\n\n[ritual.summon.source]\ncommand = [\"true\"]\nroute = [{ when = \"otherwise\", to = [\n",
    );
    for index in 0..target_count {
        let _ = writeln!(ritual, "  \"sink-{index}\",");
    }
    ritual.push_str("] } ]\n");
    for index in 0..target_count {
        let _ = write!(
            ritual,
            "\n[ritual.summon.sink-{index}]\ncommand = [\"true\"]\nafter = [\"source\"]\n"
        );
    }
    ritual
}

#[test]
fn typed_route_fanout_cannot_exceed_the_decision_safety_ceiling() {
    let ritual = typed_route_with_fanout(257);

    let error = parse(&ritual).expect_err("typed routes use the scheduler fan-out bound");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { reason }
            if reason.contains("at most 256 distinct successor edges")
    ));
}

#[test]
fn typed_route_fanout_at_the_decision_safety_ceiling_is_admitted() {
    let ritual = typed_route_with_fanout(256);

    let graph = parse(&ritual).expect("the typed-route safety ceiling is inclusive");
    assert_eq!(graph.edges().len(), 256);
}

#[test]
fn one_typed_route_target_set_proves_a_structured_join() {
    let graph = parse(STRUCTURED_JOIN_ROUTE).expect("one decision selects both join branches");
    assert!(
        graph
            .edges()
            .iter()
            .any(|edge| { edge.producer == name("left") && edge.consumer == name("join") })
    );
    assert!(
        graph
            .edges()
            .iter()
            .any(|edge| { edge.producer == name("right") && edge.consumer == name("join") })
    );
}

#[test]
fn unique_linear_branch_paths_prove_a_structured_join() {
    let chained = STRUCTURED_JOIN_ROUTE
        .replace("from = \"left.result\"", "from = \"left_done.result\"")
        .replace("from = \"right.result\"", "from = \"right_done.result\"")
        .replace(
            "[ritual.summon.join]",
            concat!(
                "[ritual.summon.left_done]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"left.result\", target = \"/in/result\", access = \"read\" }]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.summon.right_done]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"right.result\", target = \"/in/result\", access = \"read\" }]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.summon.join]"
            ),
        );
    parse(&chained).expect("each selected branch has one linear path to the join");
}

#[test]
fn separate_route_rules_cannot_prove_alternative_subset_reconvergence() {
    let split = STRUCTURED_JOIN_ROUTE
        .replace("values = [\"go\"]", "values = [\"left\", \"right\"]")
        .replace(
            "route = [{ when = { output = \"choice\", eq = \"go\" }, to = [\"left\", \"right\"] }]",
            concat!(
                "route = [\n",
                "  { when = { output = \"choice\", eq = \"left\" }, to = [\"left\"] },\n",
                "  { when = { output = \"choice\", eq = \"right\" }, to = [\"right\"] },\n",
                "]"
            ),
        );
    let error =
        parse(&split).expect_err("separate predicates do not establish a shared fork cohort");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { reason }
            if reason.contains("structured fork")
    ));
}

#[test]
fn a_route_fork_cannot_pair_outputs_across_cycle_visit_scope() {
    let crossed_scope = BOUNDED_ROUTE
        .replace(
            "eq = \"done\" }, to = [\"report\"]",
            "eq = \"done\" }, to = [\"left\", \"right\"]",
        )
        .replace(
            "[ritual.summon.report]\ncommand = [\"true\"]\ninput = [\n  { from = \"visit.plan\", target = \"/in/plan\", access = \"read\" },\n  { from = \"decide.assessment\", target = \"/in/assessment\", access = \"read\" },\n]\n",
            concat!(
                "[ritual.summon.left]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"decide.assessment\", target = \"/in/assessment\", access = \"read\" }]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.summon.right]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"decide.assessment\", target = \"/in/assessment\", access = \"read\" }]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.summon.report]\n",
                "command = [\"true\"]\n",
                "input = [\n",
                "  { from = \"left.result\", target = \"/in/left\", access = \"read\" },\n",
                "  { from = \"right.result\", target = \"/in/right\", access = \"read\" },\n",
                "]\n"
            ),
        );
    let error = parse(&crossed_scope)
        .expect_err("one visit's fork cannot be statically paired with an outside-cycle join");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { reason }
            if reason.contains("structured fork") && reason.contains("cross-visit")
    ));
}

#[test]
fn unrelated_legacy_fan_in_stays_outside_typed_route_validation() {
    let mixed = STRUCTURED_JOIN_ROUTE.replace(
        "entries = [\"fork\"]",
        "entries = [\"fork\", \"legacy_start\"]",
    ) + concat!(
        "\n[ritual.summon.legacy_start]\n",
        "command = [\"true\"]\n",
        "policy.resolved = [\"legacy_left\", \"legacy_right\"]\n\n",
        "[ritual.summon.legacy_left]\n",
        "command = [\"true\"]\n",
        "slots.result = { path = \"/legacy-left\", kind = \"file\" }\n\n",
        "[ritual.summon.legacy_right]\n",
        "command = [\"true\"]\n",
        "slots.result = { path = \"/legacy-right\", kind = \"file\" }\n\n",
        "[ritual.summon.legacy_join]\n",
        "command = [\"true\"]\n",
        "input = [\n",
        "  { from = \"legacy_left.result\", target = \"/in/left\", access = \"read\" },\n",
        "  { from = \"legacy_right.result\", target = \"/in/right\", access = \"read\" },\n",
        "]\n"
    );
    parse(&mixed).expect("an unrelated legacy fan-in is not part of the typed-route slice");
}

#[test]
fn a_nested_fork_before_the_join_is_rejected() {
    let nested = STRUCTURED_JOIN_ROUTE
        .replace(
            "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n[ritual.summon.right]",
            concat!(
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n",
                "policy.resolved = [\"join\", \"left_side\"]\n\n",
                "[ritual.summon.right]"
            ),
        )
        .replace(
            "[ritual.summon.join]",
            concat!(
                "[ritual.summon.left_side]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"left.result\", target = \"/in/result\", access = \"read\" }]\n",
                "\n[ritual.summon.join]"
            ),
        );
    let error = parse(&nested).expect_err("a branch may not fork again before its join edge");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { reason }
            if reason.contains("structured fork")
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

    let visit_seed =
        BOUNDED_ROUTE.replace("first = \"project.capture\"", "first = \"visit.number\"");
    let error = parse(&visit_seed).expect_err("the first visit has no prior visit value to carry");
    assert!(
        error
            .to_string()
            .contains("carry.first must be an invocation value or project.capture"),
        "{error}"
    );

    let invalid_seed =
        BOUNDED_ROUTE.replace("first = \"project.capture\"", "first = \"fold.plan\"");
    let error = parse(&invalid_seed).expect_err("carry.first cannot depend on a later Summon");
    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidTypedControl { .. }
    ));
}

#[test]
fn bounded_recurrence_refuses_multiple_visit_budget_annotations() {
    let document = BOUNDED_ROUTE.replace(
        "[ritual.summon.summarize]\ncommand = [\"true\"]",
        "[ritual.summon.summarize]\ncommand = [\"true\"]\nmax_visits = { from = \"invocation.max_rounds\" }",
    );

    let error = parse(&document).expect_err("the first slice admits only one bounded cycle");

    assert!(matches!(
        error.kind(),
        GraphErrorKind::InvalidRecurrence { reason }
            if reason.contains("exactly one max_visits entry")
    ));
}

#[test]
fn carry_is_restricted_to_the_inferred_cycle_entry() {
    let document = BOUNDED_ROUTE.replace(
        "[ritual.summon.summarize]\ncommand = [\"true\"]",
        concat!(
            "[ritual.summon.summarize]\ncommand = [\"true\"]\n",
            "carry.other = { kind = \"tree\", first = \"project.capture\", next = \"project.capture\" }"
        ),
    );

    let error = parse(&document).expect_err("only the inferred entry can own carried values");

    assert!(
        matches!(
            error.kind(),
            GraphErrorKind::InvalidRecurrence { reason }
                if reason.contains("allowed only on the inferred bounded-cycle entry")
        ),
        "{error}"
    );
}

#[test]
fn bounded_cycle_entry_must_be_a_declared_ritual_entry() {
    let document = BOUNDED_ROUTE.replace("entries = [\"review\"]", "entries = [\"summarize\"]");

    let error = parse(&document).expect_err("the recurrence must have its one approved entry");

    assert!(
        matches!(
            error.kind(),
            GraphErrorKind::InvalidRecurrence { reason }
                if reason.contains("bounded-cycle entry must be a declared Ritual entry")
        ),
        "{error}"
    );
}

#[test]
fn typed_inputs_and_route_predicates_refuse_unprovable_semantic_contracts() {
    let cases = [
        (
            BOUNDED_ROUTE.replace("invocation.model_tier", "invocation.unknown"),
            "undeclared invocation argument",
        ),
        (
            BOUNDED_ROUTE.replace(
                "slots.notes = { path = \"/out/notes\", kind = \"file\" }",
                "slots.notes = { path = \"/out/notes\", kind = \"file\" }\nstdin = { from = \"visit.plan\" }",
            ),
            "stdin requires a value statically proven to be one immutable file",
        ),
        (
            BOUNDED_ROUTE.replace(
                "{ from = \"invocation.model_tier\", env = \"MODEL_TIER\" }",
                "{ from = \"visit.plan\", env = \"MODEL_TIER\" }",
            ),
            "environment delivery requires a statically constrained JSON scalar",
        ),
        (
            BOUNDED_ROUTE.replace(
                "shape = { type = \"enum\", values = [\"mid\", \"high\"] }",
                "shape = { type = \"any\" }",
            ),
            "environment delivery accepts only constrained strings, enums, integers, or booleans",
        ),
        (
            BOUNDED_ROUTE.replace(
                "slots.notes = { path = \"/out/notes\", kind = \"file\" }",
                concat!(
                    "slots.notes = { path = \"/out/notes\", kind = \"file\" }\n",
                    "stdin = { from = \"invocation.model_tier\" }"
                ),
            ),
            "stdin requires a value statically proven to be one immutable file",
        ),
        (
            BOUNDED_ROUTE.replace(
                "output = \"assessment.verdict\"",
                "output = \"assessment.missing\"",
            ),
            "predicate field path is not a required field",
        ),
        (
            BOUNDED_ROUTE.replace(
                "output = \"assessment.verdict\", eq = \"revise\"",
                "output = \"assessment.verdict\", eq = 1",
            ),
            "predicate comparison is incompatible",
        ),
        (
            BOUNDED_ROUTE.replace("max = 10 }", "max = 101 }"),
            "max_visits requires an invocation argument constrained to integers from 1 through 100",
        ),
        (
            BOUNDED_ROUTE
                .replace(
                    "verdict = { type = \"enum\", values = [\"revise\", \"done\"] }",
                    "verdict = { type = \"integer\", min = 1, max = 10 }",
                )
                .replace(
                    "output = \"assessment.verdict\", eq = \"revise\"",
                    "output = \"assessment.verdict\", gt = 10",
                ),
            "predicate comparison is incompatible with, or can never match",
        ),
        (
            BOUNDED_ROUTE.replace(
                "slots.assessment = { path = \"/out/assessment\", kind = \"json\", shape = { type = \"object\", fields = { verdict = { type = \"enum\", values = [\"revise\", \"done\"] } } } }",
                "slots.assessment = { path = \"/out/assessment\", kind = \"file\" }",
            ),
            "output predicates require a JSON slot",
        ),
        (
            BOUNDED_ROUTE.replace(
                "output = \"assessment.verdict\"",
                "output = \"missing.verdict\"",
            ),
            "output predicate names undeclared own slot",
        ),
        (
            BOUNDED_ROUTE.replace(
                "from = \"invocation.max_rounds\"",
                "from = \"invocation.unknown\"",
            ),
            "max_visits names undeclared invocation argument",
        ),
    ];
    for (document, expected) in cases {
        let error = parse(&document).expect_err(expected);
        assert!(
            error.to_string().contains(expected),
            "expected '{expected}' in {error}"
        );
    }
}

#[test]
fn boundary_capture_cannot_supply_waking_failure_evidence() {
    let document = r#"
giwri_schema = "0.5.1"
[ritual]
name = "capture-evidence"
entries = ["observe"]
default-runtime = "offline"
[ritual.runtime.offline]
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.snapshot = { kind = "tree" }
policy.resolved = ["consume"]
[ritual.summon.consume]
command = ["true"]
input = [{ evidence-from = "observe.snapshot", target = "/in/snapshot", access = "read" }]
"#;
    let error = parse(document).expect_err("Capture does not create a Waking evidence set");
    assert!(
        error.to_string().contains(
            "boundary Summon 'observe' creates no Waking and therefore supplies no Waking evidence"
        ),
        "{error}"
    );
}

#[test]
fn exact_reuse_cannot_supply_the_physical_attempt_for_a_route_predicate() {
    let document = BOUNDED_ROUTE
        .replace(
            "[ritual.summon.decide]\ncommand = [\"true\"]",
            "[ritual.summon.decide]\ncommand = [\"true\"]\nreuse = \"exact\"",
        )
        .replace(
            "route = [\n  { when = { output = \"assessment.verdict\", eq = \"revise\" }, to = [\"fold\"] },\n  { when = { output = \"assessment.verdict\", eq = \"done\" }, to = [\"report\"] },\n]",
            "route = [{ when = { disposition = \"execution_failed\", attempt = { kind = \"timed_out\" } }, to = [\"fold\"] }]",
        );
    let error =
        parse(&document).expect_err("an exact substitution has no current WakingResult to inspect");
    assert!(
        error
            .to_string()
            .contains("no governing Waking attempt for an attempt predicate"),
        "{error}"
    );
}

#[test]
fn a_route_may_not_read_an_upstream_value_it_did_not_bind() {
    let document = BOUNDED_ROUTE
        .replace(
            "slots.summary = { path = \"/out/summary\", kind = \"file\" }",
            "slots.summary = { path = \"/out/summary\", kind = \"json\", shape = { type = \"boolean\" } }",
        )
        .replace(
            "[ritual.summon.decide]\ncommand = [\"true\"]\ninput = [\n  { from = \"summarize.summary\", target = \"/in/summary\", access = \"read\" },\n  { from = \"check.findings\", target = \"/in/findings\", access = \"read\" },\n]",
            "[ritual.summon.decide]\ncommand = [\"true\"]\nafter = [\"summarize\"]\ninput = [{ from = \"check.findings\", target = \"/in/findings\", access = \"read\" }]",
        )
        .replace(
            "output = \"assessment.verdict\", eq = \"revise\"",
            "disposition = \"resolved\", source = \"summarize.summary\", eq = true",
        );
    let error = parse(&document).expect_err("the route value must be an input binding");
    assert!(
        error
            .to_string()
            .contains("must also be bound as an input of 'decide'"),
        "{error}"
    );
}

#[test]
fn carry_next_must_come_from_the_inferred_back_edge_source() {
    let document = BOUNDED_ROUTE
        .replace(
            "slots.notes = { path = \"/out/notes\", kind = \"file\" }",
            "slots.notes = { path = \"/out/notes\", kind = \"file\" }\nslots.items = { path = \"/out/items\", kind = \"collection\" }",
        )
        .replace("next = \"fold.plan\"", "next = \"results.population\"")
        .replace(
            "[ritual.summon.report]",
            concat!(
                "[ritual.summon.worker]\n",
                "command = [\"true\"]\n",
                "binding = [{ kind = \"create\", path = \"/out\" }]\n",
                "slots.result = { path = \"/out/result\", kind = \"file\" }\n\n",
                "[ritual.expansion.items]\n",
                "template = \"worker\"\n",
                "collection = \"review.items\"\n",
                "key = \"id\"\n",
                "item = { target = \"/in/item\", access = \"read\" }\n\n",
                "[ritual.gather.results]\n",
                "expansion = \"items\"\n",
                "member-slot = \"result\"\n",
                "slots.population = { kind = \"collection\" }\n\n",
                "[ritual.summon.report]"
            ),
        );
    let error = parse(&document).expect_err("the carry must follow the inferred back edge");
    assert!(
        error
            .to_string()
            .contains("carry.next must be supplied by the inferred back-edge source 'fold'"),
        "{error}"
    );
}

#[test]
fn defensive_contract_resolution_rejects_missing_semantic_sources() {
    let graph = parse(BOUNDED_ROUTE).expect("the shared cycle fixture validates");
    let cycle = graph.cycle().expect("the shared fixture has a cycle");
    let entry = name("review");

    let bad_first = BOUNDED_ROUTE.replace(
        "first = \"project.capture\"",
        "first = \"invocation.unknown\"",
    );
    let document = raw_document(&bad_first);
    let carry = &document.ritual.summons[&entry].carry[&name("plan")];
    assert!(
        super::check_one_carry(&document.ritual, cycle, graph.edges(), &name("plan"), carry,)
            .is_err()
    );

    let bad_next = BOUNDED_ROUTE.replace("next = \"fold.plan\"", "next = \"fold.missing\"");
    let document = raw_document(&bad_next);
    let carry = &document.ritual.summons[&entry].carry[&name("plan")];
    assert!(
        super::check_one_carry(&document.ritual, cycle, graph.edges(), &name("plan"), carry,)
            .is_err()
    );

    let document = raw_document(BOUNDED_ROUTE);
    let missing_argument = giwri_grammar::ValueSource::Invocation(name("missing"));
    assert!(
        super::semantic_source_contract(
            &document.ritual,
            &missing_argument,
            &entry,
            Some(cycle),
            graph.edges(),
            "test.invocation",
        )
        .is_err()
    );

    let visit_number = giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::Number);
    assert!(
        super::semantic_source_contract(
            &document.ritual,
            &visit_number,
            &entry,
            None,
            graph.edges(),
            "test.no_cycle",
        )
        .is_err()
    );
    assert!(
        super::semantic_source_contract(
            &document.ritual,
            &visit_number,
            &name("outside"),
            Some(cycle),
            graph.edges(),
            "test.outside_cycle",
        )
        .is_err()
    );

    let visit_max = giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::MaxVisits);
    assert!(
        super::semantic_source_contract(
            &document.ritual,
            &visit_max,
            &entry,
            Some(cycle),
            graph.edges(),
            "test.max_visits",
        )
        .is_ok()
    );

    let missing_carry =
        giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::Carry(name("missing")));
    assert!(
        super::semantic_source_contract(
            &document.ritual,
            &missing_carry,
            &entry,
            Some(cycle),
            graph.edges(),
            "test.missing_carry",
        )
        .is_err()
    );

    assert!(
        super::slot_value_contract(
            &document.ritual,
            &SlotRef::parse("project.unknown").unwrap(),
            "test.reserved_slot",
        )
        .is_err()
    );
    assert!(
        super::slot_value_contract(
            &document.ritual,
            &SlotRef::parse("missing.slot").unwrap(),
            "test.missing_producer",
        )
        .is_err()
    );
}

#[test]
fn route_contracts_refuse_unprovable_sources() {
    let graph = parse(BOUNDED_ROUTE).expect("the shared cycle fixture validates");
    let decide = name("decide");

    let unknown_value = BOUNDED_ROUTE
        .replace(
            "output = \"assessment.verdict\", eq = \"revise\"",
            "disposition = \"resolved\", source = \"missing.value\", eq = \"revise\"",
        )
        .replace(
            "output = \"assessment.verdict\", eq = \"done\"",
            "disposition = \"resolved\", source = \"missing.value\", eq = \"done\"",
        );
    let document = raw_document(&unknown_value);
    assert!(
        super::check_route_predicates(
            &document.ritual,
            &decide,
            &document.ritual.summons[&decide],
            graph.cycle(),
            graph.edges(),
        )
        .is_err()
    );

    let file_value = BOUNDED_ROUTE
        .replace(
            "output = \"assessment.verdict\", eq = \"revise\"",
            "disposition = \"resolved\", source = \"summarize.summary\", eq = \"revise\"",
        )
        .replace(
            "output = \"assessment.verdict\", eq = \"done\"",
            "disposition = \"resolved\", source = \"summarize.summary\", eq = \"done\"",
        );
    let document = raw_document(&file_value);
    assert!(
        super::check_route_predicates(
            &document.ritual,
            &decide,
            &document.ritual.summons[&decide],
            graph.cycle(),
            graph.edges(),
        )
        .is_err()
    );

}

#[test]
fn evidence_contracts_refuse_unprovable_sources() {
    let evidence = r#"
giwri_schema = "0.5.1"
[ritual]
name = "evidence-provenance-check"
entries = ["consume"]
default-runtime = "offline"
[ritual.runtime.offline]
[ritual.summon.consume]
command = ["true"]
input = [{ evidence-from = "project.capture", target = "/in/evidence", access = "read" }]
"#;
    let document = raw_document(evidence);
    let consume = name("consume");
    assert!(
        super::check_typed_inputs(
            &document.ritual,
            &consume,
            &document.ritual.summons[&consume],
            None,
            &[],
        )
        .is_err()
    );

    let evidence = evidence.replace("project.capture", "missing.slot");
    let document = raw_document(&evidence);
    assert!(
        super::check_typed_inputs(
            &document.ritual,
            &consume,
            &document.ritual.summons[&consume],
            None,
            &[],
        )
        .is_err()
    );

    let boundary_evidence = evidence.replace(
        "missing.slot",
        "observe.snapshot",
    ).replace(
        "[ritual.summon.consume]",
        "[ritual.summon.observe]\ncapture = { source = \"incoming/\" }\nslots.snapshot = { kind = \"tree\" }\n[ritual.summon.consume]",
    );
    let document = raw_document(&boundary_evidence);
    assert!(
        super::check_typed_inputs(
            &document.ritual,
            &consume,
            &document.ritual.summons[&consume],
            None,
            &[],
        )
        .is_err()
    );

    let boundary_route = boundary_evidence.replace(
        "slots.snapshot = { kind = \"tree\" }",
        "slots.snapshot = { kind = \"tree\" }\nroute = [{ when = { disposition = \"execution_failed\", attempt = { kind = \"timed_out\" } }, to = [] }]",
    );
    let document = raw_document(&boundary_route);
    let observe = name("observe");
    assert!(
        super::check_route_predicates(
            &document.ritual,
            &observe,
            &document.ritual.summons[&observe],
            None,
            &[],
        )
        .is_err()
    );
}

#[test]
fn predicate_shape_comparison_edges_and_reserved_environment_are_checked() {
    use giwri_grammar::{JsonShape, RouteComparison};

    let integer = JsonShape::Integer { min: 2, max: 8 };
    assert!(super::comparison_can_match(
        &RouteComparison::Lt(3),
        &integer
    ));
    assert!(super::comparison_can_match(
        &RouteComparison::Le(2),
        &integer
    ));
    assert!(!super::comparison_can_match(
        &RouteComparison::Le(1),
        &integer
    ));
    assert!(super::comparison_can_match(
        &RouteComparison::Gt(7),
        &integer
    ));
    assert!(super::comparison_can_match(
        &RouteComparison::Ge(8),
        &integer
    ));
    assert!(!super::comparison_can_match(
        &RouteComparison::Ge(9),
        &integer
    ));
    assert!(super::comparison_can_match(
        &RouteComparison::Eq(giwri_domain::CanonicalJson::integer(3)),
        &integer,
    ));
    assert!(super::comparison_can_match(
        &RouteComparison::In(vec![giwri_domain::CanonicalJson::integer(3)]),
        &integer,
    ));
    assert!(!super::comparison_can_match(
        &RouteComparison::Lt(3),
        &JsonShape::Boolean,
    ));
    assert!(
        super::validate_predicate_shape(
            &JsonShape::Any,
            &[name("field")],
            &RouteComparison::Eq(giwri_domain::CanonicalJson::null()),
            "test.shape",
        )
        .is_err()
    );
    assert!(
        super::validate_predicate_shape(&integer, &[], &RouteComparison::Gt(8), "test.comparison",)
            .is_err()
    );

    let reserved_environment =
        BOUNDED_ROUTE.replace("env = \"MODEL_TIER\"", "env = \"GIWRI_ROUTE\"");
    let document = raw_document(&reserved_environment);
    let runtime_selection = document
        .ritual
        .summons
        .keys()
        .cloned()
        .map(|consumer| (consumer, name("offline")))
        .collect();
    assert!(super::check_typed_input_deliveries(&document.ritual, &runtime_selection).is_err());
}

fn raw_document(text: &str) -> RitualDocument {
    let staged = text.replace(
        "giwri_schema = \"0.5.1\"",
        &format!("giwri_schema = \"{}\"", giwri_grammar::SCHEMA_VERSION),
    );
    RitualDocument::parse(&staged).expect("the raw Ritual document parses")
}
