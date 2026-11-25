//! Predicate alternatives preserve their atoms and authored ordering.
use giwri_ritual::{AdmissionPredicate as P, normalize_admission};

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
