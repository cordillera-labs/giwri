use giwri_grammar::{ConsumerControl, Name};
use giwri_ritual::{ConsumerGraph, ConsumerGraphError, ConsumerGraphNode};
use std::collections::{BTreeMap, BTreeSet};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn control(text: &str) -> ConsumerControl {
    ConsumerControl::from_authored(&toml::from_str::<toml::Value>(text).unwrap(), "summon").unwrap()
}

#[test]
fn review_graph_removes_again_and_previous_from_skeleton() {
    let controls = BTreeMap::from([
        (
            n("review"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'decide', outcome = 'revise' }\nstate.plan = { kind = 'tree', initial = 'project.capture', previous = 'fold.plan' }\ninput = [{ from = 'review.state.plan', env = 'PLAN' }]",
            ),
        ),
        (
            n("decide"),
            control("input = [{ from = 'review.notes', env = 'NOTES' }]"),
        ),
        (
            n("fold"),
            control("when = { producer = 'decide', outcome = 'revise' }"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let required = graph.required_skeleton().unwrap();
    let current = graph.skeleton(&BTreeSet::new()).unwrap();
    let review = ConsumerGraphNode::Named(n("review"));
    let decide = ConsumerGraphNode::Named(n("decide"));
    let fold = ConsumerGraphNode::Named(n("fold"));
    let exhaustion = ConsumerGraphNode::Exhaustion(n("review"));
    assert_eq!(
        required
            .frontier(&BTreeSet::from([review, decide.clone(), fold.clone()]))
            .unwrap(),
        BTreeSet::from([fold])
    );
    assert_eq!(
        current
            .frontier(&BTreeSet::from([decide, exhaustion.clone()]))
            .unwrap(),
        BTreeSet::from([exhaustion])
    );
}

#[test]
fn optional_edges_are_removed_only_from_required_skeleton() {
    let controls = BTreeMap::from([
        (n("a"), control("")),
        (
            n("b"),
            control("input = [{ from = 'a.out', env = 'A', optional = true }]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let nodes = BTreeSet::from([
        ConsumerGraphNode::Named(n("a")),
        ConsumerGraphNode::Named(n("b")),
    ]);
    assert_eq!(
        graph.required_skeleton().unwrap().frontier(&nodes).unwrap(),
        nodes
    );
    assert_eq!(
        graph
            .skeleton(&BTreeSet::new())
            .unwrap()
            .frontier(&nodes)
            .unwrap(),
        BTreeSet::from([ConsumerGraphNode::Named(n("b"))])
    );
}

#[test]
fn missing_producer_and_unbounded_cycle_are_rejected() {
    let missing = BTreeMap::from([(
        n("a"),
        control("input = [{ from = 'missing.out', env = 'X' }]"),
    )]);
    assert!(matches!(
        ConsumerGraph::from_summons(&missing),
        Err(ConsumerGraphError::UnknownNode(_))
    ));
    let cycle = BTreeMap::from([
        (n("a"), control("input = [{ from = 'b.out', env = 'X' }]")),
        (n("b"), control("input = [{ from = 'a.out', env = 'X' }]")),
    ]);
    let graph = ConsumerGraph::from_summons(&cycle).unwrap();
    assert!(graph.required_skeleton().is_err());
}

#[test]
fn classified_previous_inputs_are_excluded_only_when_optional() {
    let controls = BTreeMap::from([
        (n("a"), control("")),
        (
            n("b"),
            control("input = [{ from = 'a.out', env = 'A', optional = true }]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let nodes = BTreeSet::from([
        ConsumerGraphNode::Named(n("a")),
        ConsumerGraphNode::Named(n("b")),
    ]);
    assert_eq!(
        graph
            .skeleton(&BTreeSet::from([(n("b"), 0)]))
            .unwrap()
            .frontier(&nodes)
            .unwrap(),
        nodes
    );
    assert!(matches!(
        graph.skeleton(&BTreeSet::from([(n("b"), 1)])),
        Err(ConsumerGraphError::InvalidPreviousInput { .. })
    ));
}

#[test]
fn expansion_group_and_gather_join_the_same_dependency_graph() {
    let controls = BTreeMap::from([
        (n("split"), control("")),
        (
            n("review"),
            control("input = [{ from = 'expansion.item', env = 'ITEM' }]"),
        ),
        (
            n("report"),
            control("input = [{ from = 'votes.population', env = 'VOTES' }]"),
        ),
    ]);
    let site = giwri_ritual::ConsumerGraphSite {
        template: n("review"),
        collection_producer: n("split"),
    };
    let sites = BTreeMap::from([(n("reviews"), site)]);
    let gathers = BTreeMap::from([(n("votes"), n("reviews"))]);
    let group_value: toml::Value = toml::from_str("members = ['reviews']\nfail-fast = { stop-on = ['fail'] }\noutcomes.pass = { all = 'pass' }\noutcomes.fail = 'stopped'").unwrap();
    let groups = BTreeMap::from([(
        n("suites"),
        giwri_grammar::ConsumerGroup::from_authored(&group_value, "group").unwrap(),
    )]);
    let graph = ConsumerGraph::from_parts(&controls, &sites, &gathers, &groups).unwrap();
    let skeleton = graph.required_skeleton().unwrap();
    let sources = ["split", "reviews", "review", "votes", "report"]
        .map(|name| ConsumerGraphNode::Named(n(name)))
        .into_iter()
        .collect();
    assert_eq!(
        skeleton.frontier(&sources).unwrap(),
        BTreeSet::from([ConsumerGraphNode::Named(n("report"))])
    );
}

#[test]
fn graph_builds_loop_forest_from_declared_back_edges() {
    let controls = BTreeMap::from([
        (
            n("review"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'decide', outcome = 'revise' }\nstate.plan = { kind = 'tree', initial = 'project.capture', previous = 'fold.plan' }",
            ),
        ),
        (
            n("decide"),
            control("input = [{ from = 'review.notes', env = 'NOTES' }]"),
        ),
        (
            n("fold"),
            control("when = { producer = 'decide', outcome = 'revise' }"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let loops = graph.loop_forest(&BTreeSet::new()).unwrap();
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].entry, ConsumerGraphNode::Named(n("review")));
    assert_eq!(
        loops[0].members,
        ["review", "decide", "fold"]
            .map(|name| ConsumerGraphNode::Named(n(name)))
            .into_iter()
            .collect()
    );
}

#[test]
fn graph_refuses_back_dependencies_without_a_visit_budget() {
    let controls = BTreeMap::from([(
        n("review"),
        control("again = { producer = 'review', outcome = 'retry' }"),
    )]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    assert!(matches!(
        graph.loop_forest(&BTreeSet::new()),
        Err(ConsumerGraphError::MissingVisitBudget(_))
    ));
}

#[test]
fn plan_review_specimen_builds_its_loop_from_real_controls() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-review-loop.toml"
    ))
    .unwrap();
    let ritual =
        giwri_grammar::ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    let graph = ConsumerGraph::from_ritual(&ritual).unwrap();
    let loops = graph.loop_forest(&BTreeSet::new()).unwrap();
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].entry, ConsumerGraphNode::Named(n("review")));
    assert_eq!(
        loops[0].members,
        ["review", "summarize", "check", "decide", "fold"]
            .map(|name| ConsumerGraphNode::Named(n(name)))
            .into_iter()
            .collect()
    );
}

#[test]
fn downstream_and_self_optional_reads_are_previous_visit_dependencies() {
    let controls = BTreeMap::from([
        (
            n("entry"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'review', outcome = 'changes' }",
            ),
        ),
        (
            n("code"),
            control(
                "input = [{ from = 'entry.context', env = 'CTX' }, { from = 'code.work', env = 'OLD', optional = true }, { from = 'review.notes', env = 'NOTES', optional = true }]",
            ),
        ),
        (
            n("review"),
            control("input = [{ from = 'code.work', env = 'WORK' }]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let previous = graph
        .classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(previous, BTreeSet::from([(n("code"), 1), (n("code"), 2)]));
    assert!(graph.skeleton(&previous).is_ok());
}

#[test]
fn reachable_bypass_marks_an_upstream_optional_input_previous() {
    let controls = BTreeMap::from([
        (
            n("entry"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'gate', outcome = 'retry' }",
            ),
        ),
        (
            n("producer"),
            control("input = [{ from = 'entry.start', env = 'START' }]"),
        ),
        (
            n("gate"),
            control(
                "input = [{ from = 'producer.out', env = 'P', optional = true }, { from = 'entry.start', env = 'START' }]\nwhen = { any = [{ producer = 'producer', outcome = 'done' }, { producer = 'entry', outcome = 'bypass' }] }",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let bypassed = BTreeSet::from([(n("gate"), 0)]);
    assert!(
        graph
            .classify_previous_inputs(&BTreeMap::new(), &bypassed)
            .unwrap()
            .contains(&(n("gate"), 0))
    );
}

#[test]
fn inner_reader_cannot_reach_an_earlier_outer_visit() {
    let controls = BTreeMap::from([
        (
            n("outer"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'outer_gate', outcome = 'retry' }",
            ),
        ),
        (
            n("inner"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'inner_gate', outcome = 'retry' }\ninput = [{ from = 'outer.start', env = 'START' }]",
            ),
        ),
        (
            n("work"),
            control(
                "input = [{ from = 'inner.start', env = 'START' }, { from = 'outer_gate.notes', env = 'OLD', optional = true }]",
            ),
        ),
        (
            n("inner_gate"),
            control("input = [{ from = 'work.out', env = 'WORK' }]"),
        ),
        (
            n("outer_gate"),
            control("input = [{ from = 'inner_gate.out', env = 'INNER' }]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    assert!(
        matches!(graph.classify_previous_inputs(&BTreeMap::new(), &BTreeSet::new()), Err(ConsumerGraphError::OuterPrevious { consumer, index: 1, outer, inner }) if consumer == n("work") && outer == n("outer") && inner == n("inner"))
    );
}

#[test]
fn scoped_side_branch_classifies_a_reachable_bypass() {
    let controls = BTreeMap::from([
        (
            n("entry"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'gate', outcome = 'retry' }",
            ),
        ),
        (
            n("producer"),
            control("input = [{ from = 'entry.start', env = 'START' }]"),
        ),
        (
            n("gate"),
            control(
                "input = [{ from = 'entry.start', env = 'START' }]\nwhen = { any = [{ producer = 'producer', outcome = 'done' }, { producer = 'entry', outcome = 'bypass' }] }",
            ),
        ),
        (
            n("log"),
            control(
                "input = [{ from = 'gate.out', env = 'G' }, { from = 'producer.out', env = 'P', optional = true }]",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let scopes = BTreeMap::from([(n("log"), n("entry"))]);
    let bypassed = BTreeSet::from([(n("log"), 1)]);
    assert!(
        graph
            .classify_previous_inputs(&scopes, &bypassed)
            .unwrap()
            .contains(&(n("log"), 1))
    );
}

#[test]
fn previous_classification_drives_the_final_loop_forest() {
    let controls = BTreeMap::from([
        (
            n("entry"),
            control(
                "max_visits = { from = 'invocation.n' }\nagain = { producer = 'review', outcome = 'changes' }",
            ),
        ),
        (
            n("code"),
            control(
                "input = [{ from = 'entry.context', env = 'CTX' }, { from = 'review.notes', env = 'NOTES', optional = true }]",
            ),
        ),
        (
            n("review"),
            control("input = [{ from = 'code.work', env = 'WORK' }]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    assert_eq!(analysis.previous_inputs, BTreeSet::from([(n("code"), 1)]));
    assert_eq!(analysis.loops.len(), 1);
    assert_eq!(analysis.loops[0].members.len(), 3);
}

#[test]
fn classification_rejects_bypass_claims_for_non_optional_inputs() {
    let controls = BTreeMap::from([
        (n("a"), control("")),
        (n("b"), control("input = [{ from = 'a.out', env = 'A' } ]")),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    assert!(matches!(
        graph.classify_previous_inputs(&BTreeMap::new(), &BTreeSet::from([(n("b"), 0)])),
        Err(ConsumerGraphError::InvalidPreviousInput { .. })
    ));
}

#[test]
fn complete_feature_specimen_builds_consumer_dependencies() {
    let document: toml::Value = toml::from_str(include_str!(
        "../../../giwri-cli/tests/fixtures/admission-feature-loop.toml"
    ))
    .unwrap();
    let ritual =
        giwri_grammar::ConsumerRitual::from_authored(&document["ritual"], "ritual").unwrap();
    ConsumerGraph::from_ritual(&ritual).unwrap();
}

#[test]
fn complete_ritual_graph_accepts_overlap_and_refuses_mixed_selector_families() {
    let graph = |outcome_b: &str| {
        let text = format!(
            "name='gate'\nentries=['gate']\n[summon.gate]\ncommand=['true']\noutcomes.a={{exit=[0,1]}}\noutcomes.b={outcome_b}"
        );
        let value: toml::Value = toml::from_str(&text).unwrap();
        let ritual = giwri_grammar::ConsumerRitual::from_authored(&value, "ritual").unwrap();
        ConsumerGraph::from_ritual(&ritual)
    };
    graph("{exit=1}").expect("overlapping exit selectors contribute both labels");
    assert!(matches!(
        graph("{value='gate.ready',eq=true}"),
        Err(ConsumerGraphError::InvalidGate { .. })
    ));
}

fn site(template: &str, producer: &str) -> giwri_ritual::ConsumerGraphSite {
    giwri_ritual::ConsumerGraphSite {
        template: n(template),
        collection_producer: n(producer),
    }
}

#[test]
fn assembling_parts_refuses_each_unresolved_name() {
    let named = |name: &str| ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(n(name)));
    let controls = BTreeMap::from([(n("source"), control("")), (n("worker"), control(""))]);
    let sites = BTreeMap::from([(n("site"), site("worker", "source"))]);
    let none = BTreeMap::new();
    let groups = BTreeMap::new();
    for (controls, sites, gathers, expected) in [
        (
            controls.clone(),
            BTreeMap::from([(n("source"), site("worker", "source"))]),
            none.clone(),
            ConsumerGraphError::DuplicateNode(n("source")),
        ),
        (
            BTreeMap::from([(
                n("reader"),
                control("input=[{from='expansion.item',env='ITEM'}]"),
            )]),
            BTreeMap::new(),
            none.clone(),
            ConsumerGraphError::UnresolvedExpansionItem(n("reader")),
        ),
        (
            BTreeMap::from([(n("lap"), control("again={producer='ghost',outcome='more'}"))]),
            BTreeMap::new(),
            none.clone(),
            named("ghost"),
        ),
        (
            controls.clone(),
            BTreeMap::from([(n("site"), site("absent", "source"))]),
            none.clone(),
            named("absent"),
        ),
        (
            controls.clone(),
            BTreeMap::from([(n("site"), site("worker", "absent"))]),
            none.clone(),
            named("absent"),
        ),
        (
            controls.clone(),
            sites.clone(),
            BTreeMap::from([(n("all"), n("absent"))]),
            named("absent"),
        ),
    ] {
        assert_eq!(
            ConsumerGraph::from_parts(&controls, &sites, &gathers, &groups),
            Err(expected)
        );
    }
}

#[test]
fn a_scope_must_name_a_loop() {
    let controls = BTreeMap::from([
        (n("source"), control("")),
        (
            n("reader"),
            control("input=[{from='source.out',target='/in',access='read',optional=true}]"),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    assert_eq!(
        graph.analyze_loops(
            &BTreeMap::from([(n("reader"), n("nowhere"))]),
            &BTreeSet::new()
        ),
        Err(ConsumerGraphError::UnknownScope(n("nowhere")))
    );
}

#[test]
fn an_optional_input_with_no_graph_producer_is_never_undeliverable() {
    let controls = BTreeMap::from([
        (n("source"), control("")),
        (
            n("reader"),
            control(
                "input=[{from='invocation.label',env='LABEL',optional=true},{from='source.out',target='/in',access='read',optional=true}]",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_summons(&controls).unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let inputs = graph
        .derive_undeliverable_analysis_inputs(
            &controls,
            &BTreeMap::new(),
            &analysis,
            &BTreeMap::new(),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(
        inputs.candidate_locations.values().collect::<Vec<_>>(),
        [&(n("reader"), 1)]
    );
}

#[test]
fn a_template_reads_its_expansion_item_only_as_an_input() {
    let ritual = |worker: &str| {
        let text = format!(
            "name='r'\nentries=['source']\n[summon.source]\ncommand=['true']\nslots.items={{kind='collection',path='/out'}}\n[summon.worker]\ncommand=['true']\n{worker}\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n"
        );
        let value: toml::Value = toml::from_str(&text).unwrap();
        ConsumerGraph::from_ritual(
            &giwri_grammar::ConsumerRitual::from_authored(&value, "ritual").unwrap(),
        )
    };
    let input = "input=[{from='expansion.item',target='/item',access='read'}]";
    assert!(ritual(input).is_ok());
    assert!(matches!(
        ritual(&format!("{input}\nwhen={{value='expansion.item',eq=1}}")),
        Err(ConsumerGraphError::InvalidTemplateItem { count: 2, .. })
    ));
    assert!(matches!(
        ritual("when={value='expansion.item',eq=1}"),
        Err(ConsumerGraphError::InvalidTemplateItem { count: 1, .. })
    ));
}
