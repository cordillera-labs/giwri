use giwri_grammar::{ConsumerControl, Name};
use giwri_ritual::{
    ConsumerGraph, FactSettlement, NonMemberScopeError, compute_non_member_scope,
    is_once_fact_on_continuing_visits, lift_fact_scope,
};
use std::collections::{BTreeMap, BTreeSet};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn control(text: &str, location: &str) -> ConsumerControl {
    let authored: toml::Value = toml::from_str(text).unwrap();
    ConsumerControl::from_authored(&authored, location).unwrap()
}

#[test]
fn a_side_branch_inherits_its_loop_from_lifted_frontier_facts() {
    let parents = BTreeMap::from([(name("review"), None)]);
    assert_eq!(
        compute_non_member_scope(&parents, &[vec![Some(name("review"))]]),
        Ok(Some(name("review")))
    );
}

#[test]
fn spike_side_branch_uses_analyzed_loop_parents_and_its_member_fact_scope() {
    // Mirrors spike specimen `side_branch`: log reads review.notes but is not
    // on a required path to review's back-edge producer. The graph analysis
    // supplies real loop membership/parents. The reference-model-backed
    // premise is that review.notes is not a once fact of review, so its lifted
    // scope stays review; this helper intentionally does not derive that.
    let controls = BTreeMap::from([
        (name("prepare"), control("", "ritual.summon.prepare")),
        (
            name("review"),
            control(
                "max_visits={from='invocation.n'}\nagain={producer='decide',outcome='revise'}\ninput=[{from='prepare.plan',target='/in/plan',access='read'}]",
                "ritual.summon.review",
            ),
        ),
        (
            name("decide"),
            control(
                "input=[{from='review.notes',target='/in/notes',access='read'}]",
                "ritual.summon.decide",
            ),
        ),
        (
            name("log"),
            control(
                "input=[{from='review.notes',target='/in/notes',access='read'}]",
                "ritual.summon.log",
            ),
        ),
    ]);
    let graph = ConsumerGraph::from_parts(
        &controls,
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
    .unwrap();
    let analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .unwrap();
    let review = giwri_ritual::ConsumerGraphNode::Named(name("review"));
    let log = giwri_ritual::ConsumerGraphNode::Named(name("log"));
    assert!(
        analysis
            .loops
            .iter()
            .any(|loop_| loop_.members.contains(&review))
    );
    assert!(
        !analysis
            .loops
            .iter()
            .any(|loop_| loop_.members.contains(&log))
    );
    let parents = analysis
        .loops
        .iter()
        .map(|loop_| {
            let giwri_ritual::ConsumerGraphNode::Named(entry) = &loop_.entry else {
                unreachable!("consumer loop entries are named nodes")
            };
            let parent = loop_.parent.as_ref().map(|parent| match parent {
                giwri_ritual::ConsumerGraphNode::Named(name) => name.clone(),
                giwri_ritual::ConsumerGraphNode::Exhaustion(_) => {
                    unreachable!("consumer loop parents are named nodes")
                }
            });
            (entry.clone(), parent)
        })
        .collect();
    assert_eq!(
        compute_non_member_scope(&parents, &[vec![Some(name("review"))]]),
        Ok(Some(name("review")))
    );
}

#[test]
fn deepest_scope_across_alternatives_wins_when_scopes_are_nested() {
    let parents = BTreeMap::from([(name("outer"), None), (name("inner"), Some(name("outer")))]);
    assert_eq!(
        compute_non_member_scope(
            &parents,
            &[vec![Some(name("outer")), None], vec![Some(name("inner"))],],
        ),
        Ok(Some(name("inner")))
    );
}

#[test]
fn incomparable_lifted_scopes_are_rejected() {
    let parents = BTreeMap::from([(name("left"), None), (name("right"), None)]);
    assert_eq!(
        compute_non_member_scope(
            &parents,
            &[vec![Some(name("left"))], vec![Some(name("right"))]],
        ),
        Err(NonMemberScopeError::NotOneChain)
    );
}

#[test]
fn fact_lifting_stops_at_first_loop_where_the_fact_is_not_once() {
    let parents = BTreeMap::from([(name("outer"), None), (name("inner"), Some(name("outer")))]);
    assert_eq!(
        lift_fact_scope(
            &parents,
            Some(name("inner")),
            &BTreeSet::from([name("inner")]),
        ),
        Ok(Some(name("outer")))
    );
}

#[test]
fn fact_lifting_reaches_root_when_every_enclosing_scope_marks_it_once() {
    let parents = BTreeMap::from([(name("outer"), None), (name("inner"), Some(name("outer")))]);
    assert_eq!(
        lift_fact_scope(
            &parents,
            Some(name("inner")),
            &BTreeSet::from([name("inner"), name("outer")]),
        ),
        Ok(None)
    );
}

#[test]
fn exit_gate_result_is_once_when_no_continuing_state_settles_that_result() {
    // In spike specimen `review_loop`, decide:done lifts report's scope out
    // of review because a continuing review visit can only settle revise.
    let observations = [
        (true, FactSettlement::Settled(1)), // decide:revise
        (true, FactSettlement::Unsettled),
        (false, FactSettlement::Settled(0)), // done only after exit
    ];
    assert!(is_once_fact_on_continuing_visits(
        &observations,
        &BTreeSet::from([0]), // decide:done
    ));
    assert_eq!(
        lift_fact_scope(
            &BTreeMap::from([(name("review"), None)]),
            Some(name("review")),
            &BTreeSet::from([name("review")]),
        ),
        Ok(None),
        "the spike's review_loop report lifts to the root"
    );
}

#[test]
fn matching_continuing_result_or_unknown_visibility_prevents_once_classification() {
    assert!(!is_once_fact_on_continuing_visits(
        &[(true, FactSettlement::Settled(0))],
        &BTreeSet::from([0]),
    ));
    assert!(!is_once_fact_on_continuing_visits(
        &[(true, FactSettlement::Unknown)],
        &BTreeSet::from([0]),
    ));
}
