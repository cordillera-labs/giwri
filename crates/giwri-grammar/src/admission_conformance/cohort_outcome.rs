use giwri_grammar::CohortOutcome;

fn parse(text: &str) -> Result<CohortOutcome, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(text).unwrap();
    CohortOutcome::from_authored(value.get("outcome").unwrap(), "group.outcomes.test")
}

#[test]
fn percentages_and_complements_use_exact_arithmetic() {
    let at_least = parse("outcome = { at-least = '66.5%', of = ['pass', 'ok'] }").unwrap();
    let fewer = parse("outcome = { fewer-than = '66.5%', of = ['pass', 'ok'] }").unwrap();
    assert!(at_least.matches(&["pass", "pass", "fail"], false));
    assert!(!fewer.matches(&["pass", "pass", "fail"], false));
    assert!(!at_least.matches(&["pass", "fail", "fail"], false));
    assert!(fewer.matches(&["pass", "fail", "fail"], false));
}

#[test]
fn supports_sugar_and_special_outcomes() {
    assert!(
        parse("outcome = { all = 'pass' }")
            .unwrap()
            .matches(&[], false)
    );
    assert!(
        !parse("outcome = { any = 'pass' }")
            .unwrap()
            .matches(&[], false)
    );
    assert!(matches!(
        parse("outcome = 'empty'").unwrap(),
        CohortOutcome::Empty
    ));
    assert!(matches!(
        parse("outcome = 'stopped'").unwrap(),
        CohortOutcome::Stopped
    ));
}

#[test]
fn rejects_malformed_thresholds_and_unknown_forms() {
    for text in [
        "outcome = { at-least = -1, of = 'pass' }",
        "outcome = { at-least = '2', of = 'pass' }",
        "outcome = { at-least = '2.%', of = 'pass' }",
        "outcome = { at-least = 'NaN%', of = 'pass' }",
        "outcome = { at-most = 2, of = 'pass' }",
        "outcome = { any = 'pass', of = 'pass' }",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}

#[test]
fn arbitrary_decimal_precision_is_compared_exactly() {
    let over =
        parse("outcome = { at-least = '66.6666666666666666666666666666666667%', of = 'pass' }")
            .unwrap();
    let under =
        parse("outcome = { at-least = '66.6666666666666666666666666666666666%', of = 'pass' }")
            .unwrap();
    assert!(!over.matches(&["pass", "pass", "fail"], false));
    assert!(under.matches(&["pass", "pass", "fail"], false));
    let huge =
        parse("outcome = { at-least = '999999999999999999999999999999999999999%', of = 'pass' }")
            .unwrap();
    assert!(!huge.matches(&["pass"], false));
}

#[test]
fn the_special_outcomes_hold_only_on_their_own_condition() {
    let empty = parse("outcome = 'empty'").unwrap();
    assert!(empty.matches(&[], false));
    assert!(!empty.matches(&["pass"], false));
    let stopped = parse("outcome = 'stopped'").unwrap();
    assert!(stopped.matches(&["pass"], true));
    assert!(!stopped.matches(&[], false));
}
