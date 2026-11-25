use giwri_engine::{CausalFact, CausalWalkError, VisitStep, resolve_bounded_causal_slot};
use std::collections::BTreeMap;

fn fact(
    id: u64,
    producer: Option<&str>,
    predecessors: &[u64],
    value: Option<&str>,
) -> CausalFact<String> {
    CausalFact {
        id,
        producer: producer.map(str::to_owned),
        predecessors: predecessors.to_vec(),
        visit_path: Vec::new(),
        slots: value
            .map(|v| BTreeMap::from([("out".to_owned(), v.to_owned())]))
            .unwrap_or_default(),
    }
}

#[test]
fn selects_latest_producer_across_paths_without_falling_back_for_missing_slot() {
    let facts = [
        fact(1, Some("p"), &[], Some("old")),
        fact(2, Some("p"), &[1], None),
        fact(3, None, &[1, 2], None),
    ];
    let result = resolve_bounded_causal_slot(&facts, &[3], &[], "p", "out").unwrap();
    assert_eq!(result.producer_fact, Some(2));
    assert_eq!(result.value, None);
}

#[test]
fn excludes_earlier_enclosing_round_and_rejects_incomparable_producers() {
    let step = |ordinal| VisitStep {
        entry: "outer".into(),
        ordinal,
    };
    let mut old = fact(1, Some("p"), &[], Some("old"));
    old.visit_path = vec![step(1)];
    let mut anchor = fact(2, None, &[1], None);
    anchor.visit_path = vec![step(2)];
    let reader = vec![
        step(2),
        VisitStep {
            entry: "inner".into(),
            ordinal: 1,
        },
    ];
    assert_eq!(
        resolve_bounded_causal_slot(&[old, anchor], &[2], &reader, "p", "out")
            .unwrap()
            .producer_fact,
        None
    );

    let facts = [
        fact(1, Some("p"), &[], Some("a")),
        fact(2, Some("p"), &[], Some("b")),
        fact(3, None, &[1, 2], None),
    ];
    assert!(matches!(
        resolve_bounded_causal_slot(&facts, &[3], &[], "p", "out"),
        Err(CausalWalkError::AmbiguousProducer)
    ));
}

#[test]
fn malformed_reachable_history_is_refused() {
    assert!(matches!(
        resolve_bounded_causal_slot::<String>(&[fact(1, None, &[9], None)], &[1], &[], "p", "out"),
        Err(CausalWalkError::MissingFact)
    ));
    let cycle = [fact(1, Some("p"), &[2], None), fact(2, None, &[1], None)];
    assert!(matches!(
        resolve_bounded_causal_slot(&cycle, &[1], &[], "p", "out"),
        Err(CausalWalkError::CyclicHistory)
    ));
}

#[test]
fn an_inner_loop_member_can_read_the_latest_earlier_visit_in_its_round() {
    let step = |entry: &str, ordinal| VisitStep {
        entry: entry.into(),
        ordinal,
    };
    let mut prior = fact(1, Some("review"), &[], Some("notes"));
    prior.visit_path = vec![step("outer", 2), step("attempt", 1)];
    let mut anchor = fact(2, None, &[1], None);
    anchor.visit_path = vec![step("outer", 2), step("attempt", 3)];
    let reader = vec![step("outer", 2), step("attempt", 3)];
    let result =
        resolve_bounded_causal_slot(&[prior, anchor], &[2], &reader, "review", "out").unwrap();
    assert_eq!(result.producer_fact, Some(1));
    assert_eq!(result.value.as_deref(), Some("notes"));
}
