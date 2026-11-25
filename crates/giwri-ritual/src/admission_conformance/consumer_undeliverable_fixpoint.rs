use giwri_ritual::{UndeliverableCandidate, UndeliverableEdge, find_undeliverable_inputs};
use std::collections::BTreeSet;

fn edge(source: &str, target: &str, candidate: Option<usize>) -> UndeliverableEdge<String> {
    UndeliverableEdge {
        source: source.to_owned(),
        target: target.to_owned(),
        candidate,
    }
}

fn candidate(edge: usize, producer: &str, anchors: &[&str]) -> UndeliverableCandidate<String> {
    UndeliverableCandidate {
        edge,
        producer: producer.to_owned(),
        anchors: anchors.iter().map(|anchor| (*anchor).to_owned()).collect(),
        deliverable_in_current_visit: false,
    }
}

#[test]
fn removes_chained_optional_edges_at_the_greatest_fixpoint() {
    // P can reach Q only through the second optional input. That input cannot
    // reach its own anchor T, so removing it makes the first input undeliverable.
    let edges = [
        edge("P", "R", Some(0)),
        edge("P", "X", Some(1)),
        edge("X", "Q", None),
        edge("Q", "R", None),
        edge("T", "X", None),
    ];
    let candidates = [candidate(0, "P", &["Q"]), candidate(1, "P", &["T"])];
    assert_eq!(
        find_undeliverable_inputs(&edges, &candidates),
        BTreeSet::from([0, 1])
    );
    assert_eq!(
        find_undeliverable_inputs(&edges, &[candidates[1].clone(), candidates[0].clone()]),
        BTreeSet::from([0, 1]),
        "the greatest fixpoint is independent of candidate iteration order"
    );
}

#[test]
fn one_reachable_alternative_anchor_keeps_an_optional_input_deliverable() {
    // R can be anchored by either Q or V. P reaches V, so the read is
    // deliverable even though it cannot reach the other alternative Q.
    let edges = [
        edge("P", "R", Some(0)),
        edge("P", "X", None),
        edge("X", "V", None),
        edge("Q", "R", None),
        edge("V", "R", None),
    ];
    let candidates = [candidate(0, "P", &["Q", "V"])];
    assert!(find_undeliverable_inputs(&edges, &candidates).is_empty());
}

#[test]
fn current_visit_bypass_exempts_an_input_from_the_previous_visit_test() {
    let edges = [edge("P", "R", Some(0))];
    let mut input = candidate(0, "P", &[]);
    input.deliverable_in_current_visit = true;
    assert!(find_undeliverable_inputs(&edges, &[input]).is_empty());
}
