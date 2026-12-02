//! Predicate alternatives preserve their atoms and authored ordering.
use giwri_grammar::Name;
use giwri_ritual::{
    AdmissionCondition, AdmissionPredicate as P, ConsumerGraphNode, normalize_admission,
};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}

#[test]
fn conjunction_distributes_over_alternatives() {
    let predicate = P::All(vec![
        P::Atom("a"),
        P::Any(vec![P::Atom("b"), P::Atom("c")]),
        P::Any(vec![P::Atom("d"), P::Atom("e")]),
    ]);
    assert_eq!(
        normalize_admission(&predicate, 4).unwrap(),
        vec![
            vec!["a", "b", "d"],
            vec!["a", "b", "e"],
            vec!["a", "c", "d"],
            vec!["a", "c", "e"]
        ]
    );
    assert!(normalize_admission(&predicate, 3).is_err());
}

#[test]
fn empty_operators_and_duplicate_alternatives_follow_the_reference_model() {
    assert_eq!(
        normalize_admission(&P::<&str>::All(vec![]), 1).unwrap(),
        vec![Vec::<&str>::new()]
    );
    assert_eq!(
        normalize_admission(&P::<&str>::Any(vec![]), 0).unwrap(),
        [] as [std::vec::Vec<&str>; 0]
    );
    let duplicate = P::Any(vec![P::Atom("a"), P::Atom("a")]);
    assert_eq!(
        normalize_admission(&duplicate, 2).unwrap(),
        vec![vec!["a"], vec!["a"]]
    );
}

#[test]
fn nested_false_conjunction_has_no_alternatives() {
    let predicate = P::All(vec![P::Atom("a"), P::Any(vec![])]);
    assert_eq!(
        normalize_admission(&predicate, 1).unwrap(),
        Vec::<Vec<&str>>::new()
    );
}

#[test]
fn normalizes_the_parsed_consumer_predicate() {
    let value: toml::Value = toml::from_str("all = [{ producer = 'a', outcome = 'ok' }, { any = [{ producer = 'b', outcome = 'yes' }, { exhausted = 'loop' }] }]").unwrap();
    let parsed = giwri_grammar::AdmissionPredicate::from_authored(&value, "when").unwrap();
    let alternatives = giwri_ritual::normalize_authored_admission(&parsed, 2).unwrap();
    assert_eq!(alternatives.len(), 2);
    assert_eq!(alternatives[0].len(), 2);
    assert_eq!(alternatives[0][0], alternatives[1][0]);
    assert_ne!(alternatives[0][1], alternatives[1][1]);
}

fn authored(text: &str) -> Vec<Vec<AdmissionCondition>> {
    let value: toml::Value = toml::from_str(text).unwrap();
    let parsed = giwri_grammar::AdmissionPredicate::from_authored(&value, "when").unwrap();
    giwri_ritual::normalize_authored_admission(&parsed, 8).unwrap()
}

fn labels(producer: &str, labels: &[&str]) -> AdmissionCondition {
    AdmissionCondition::Outcome {
        producer: n(producer),
        any_of: labels.iter().map(|label| n(label)).collect(),
    }
}

#[test]
fn a_disjunction_of_one_classifiers_labels_is_one_membership_test() {
    assert_eq!(
        authored("any = [{ producer = 'c', outcome = 'x' }, { producer = 'c', outcome = 'y' }]"),
        vec![vec![labels("c", &["x", "y"])]]
    );
    assert_eq!(
        authored(
            "all = [{ exhausted = 'l' }, { any = [{ producer = 'c', outcome = 'y' }, { producer = 'c', outcome = 'x' }] }]"
        ),
        vec![vec![
            AdmissionCondition::Exhausted(n("l")),
            labels("c", &["x", "y"])
        ]]
    );
}

#[test]
fn disjunctions_over_several_facts_stay_competing_alternatives() {
    for text in [
        "any = [{ producer = 'c', outcome = 'x' }, { producer = 'd', outcome = 'y' }]",
        "any = [{ producer = 'c', outcome = 'x' }, { producer = 'c', disposition = 'execution_failed' }]",
        "any = [{ producer = 'c', outcome = 'x' }, { all = [{ producer = 'c', outcome = 'y' }] }]",
    ] {
        assert_eq!(authored(text).len(), 2, "{text}");
    }
}

#[test]
fn every_condition_names_the_node_it_tests() {
    let node = |text: &str| authored(text)[0][0].node();
    let named = |name: &str| Some(ConsumerGraphNode::Named(n(name)));
    assert_eq!(node("producer = 'c'\noutcome = 'x'"), named("c"));
    assert_eq!(node("producer = 'c'\ndisposition = 'resolved'"), named("c"));
    assert_eq!(node("value = 'c.slot.field'\neq = true"), named("c"));
    assert_eq!(
        node("value = 'c.disposition.outcome'\neq = 'x'"),
        named("c")
    );
    assert_eq!(node("value = 'c.state.s'\neq = 'x'"), named("c"));
    assert_eq!(node("value = 'c.iteration.number'\neq = 1"), named("c"));
    assert_eq!(
        node("exhausted = 'l'"),
        Some(ConsumerGraphNode::Exhaustion(n("l")))
    );
    for text in [
        "value = 'invocation.a'\neq = 1",
        "value = 'expansion.item.a'\neq = 1",
    ] {
        assert_eq!(node(text), None, "{text}");
    }
}

#[test]
fn the_limit_counts_every_atom_and_every_alternative() {
    use giwri_ritual::AlternativeLimitExceeded;
    assert_eq!(
        normalize_admission(&P::Atom("a"), 0),
        Err(AlternativeLimitExceeded)
    );
    assert_eq!(
        normalize_admission(&P::Any(vec![P::Atom("a"), P::Atom("b")]), 1),
        Err(AlternativeLimitExceeded)
    );
    assert_eq!(
        normalize_admission(&P::All(vec![P::Any(vec![]), P::Atom("a"), P::Atom("b")]), 1),
        Ok(Vec::<Vec<&str>>::new())
    );
}
