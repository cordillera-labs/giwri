use giwri_grammar::{GateOutcome, GateSelector};

fn parse(source: &str) -> Result<GateOutcome, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(source).unwrap();
    GateOutcome::from_authored(&value, "ritual.summon.check.outcomes.pass")
}

#[test]
fn parses_exit_sets_and_outcome_specific_slots() {
    let gate = parse("exit = [1, 0, 1]\nslots = ['report']").unwrap();
    let GateSelector::Exit(codes) = gate.selector else {
        panic!("expected exit selector")
    };
    assert_eq!(codes.into_iter().collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(gate.slots.unwrap().len(), 1);
    assert!(matches!(
        parse("exit = 0").unwrap().selector,
        GateSelector::Exit(_)
    ));
}

#[test]
fn parses_a_value_selector_and_rejects_competing_shapes() {
    let gate = parse("value = 'assessment.verdict'\neq = 'done'").unwrap();
    assert!(matches!(gate.selector, GateSelector::Value { .. }));
    for source in [
        "exit = []",
        "exit = 2147483648",
        "exit = 0\nvalue = 'result.ok'\neq = true",
        "value = 'result.ok'",
        "slots = []",
        "exit = 0\nextra = true",
    ] {
        assert!(parse(source).is_err(), "invalid selector: {source}");
    }
}
