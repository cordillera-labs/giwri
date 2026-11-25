use giwri_grammar::ConsumerRitual;
use giwri_ritual::ConsumerGraph;

#[test]
fn unclaimed_exit_fixture_is_a_valid_authored_gate() {
    let source = include_str!("../../../giwri-cli/tests/fixtures/admission-unclaimed-exit.toml");
    let value: toml::Value = toml::from_str(source).unwrap();
    let ritual = ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap();
    ConsumerGraph::from_ritual(&ritual).expect("an exit-zero miss is classified at execution time");
}
