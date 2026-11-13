use giwri_grammar::{GateOutcome, Name};
use giwri_ritual::{ExitGateError, validate_exit_gate};
use std::collections::BTreeMap;

fn outcomes(defs: &[(&str, &str)]) -> BTreeMap<Name, GateOutcome> {
    defs.iter()
        .map(|(name, text)| {
            let value: toml::Value = toml::from_str(text).unwrap();
            (
                Name::new(*name).unwrap(),
                GateOutcome::from_authored(&value, name).unwrap(),
            )
        })
        .collect()
}

#[test]
fn accepts_disjoint_exit_sets_and_refuses_overlap_with_names() {
    let valid = outcomes(&[("pass", "exit = 0"), ("retry", "exit = [1, 75]")]);
    assert!(validate_exit_gate(&valid).is_ok());
    let overlapping = outcomes(&[("pass", "exit = [0, 1]"), ("retry", "exit = [1, 75]")]);
    assert!(matches!(
        validate_exit_gate(&overlapping),
        Err(ExitGateError::Overlap { code: 1, .. })
    ));
}

#[test]
fn requires_multiple_outcomes_and_distinguishes_other_selector_kinds() {
    assert!(matches!(
        validate_exit_gate(&BTreeMap::new()),
        Err(ExitGateError::TooFewOutcomes)
    ));
    assert!(matches!(
        validate_exit_gate(&outcomes(&[("one", "exit = 0")])),
        Err(ExitGateError::TooFewOutcomes)
    ));
    let mixed = outcomes(&[
        ("one", "exit = 0"),
        ("two", "value = 'verdict.ok'\neq = true"),
    ]);
    assert!(matches!(
        validate_exit_gate(&mixed),
        Err(ExitGateError::NotExitSelector { .. })
    ));
}
