use giwri_grammar::ConsumerRitual;
use giwri_ritual::{ConsumerGraph, ConsumerGraphError};

#[test]
fn exit_outcome_fixture_has_a_valid_baseline_and_refuses_the_overlap() {
    let source = include_str!("../../giwri-cli/tests/fixtures/admission-exit-outcome-overlap.toml");
    let parse_graph = |source: &str| {
        let value: toml::Value = toml::from_str(source).unwrap();
        let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
        ConsumerGraph::from_ritual(&ritual)
    };

    parse_graph(source).expect("disjoint exit outcomes are a valid gate");
    let mutation = source.replace(
        "outcomes.retry = { exit = 75 }",
        "outcomes.retry = { exit = [0, 75] }",
    );
    assert_ne!(mutation, source, "the overlap mutation applies");
    assert!(matches!(
        parse_graph(&mutation),
        Err(ConsumerGraphError::InvalidGate { .. })
    ));
}
