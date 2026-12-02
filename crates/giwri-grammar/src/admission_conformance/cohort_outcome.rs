use giwri_domain::Disposition;
use giwri_grammar::{CohortOutcome, CriterionAtom, Name};
use std::collections::BTreeSet;

const PASS: &[&str] = &["pass", "resolved"];
const OK: &[&str] = &["ok", "resolved"];
const FAIL: &[&str] = &["fail", "resolved"];

fn parse(text: &str) -> Result<CohortOutcome, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(text).unwrap();
    CohortOutcome::from_authored(value.get("outcome").unwrap(), "group.outcomes.test")
}

#[test]
fn percentages_and_complements_use_exact_arithmetic() {
    let at_least = parse("outcome = { at-least = '66.5%', of = ['pass', 'ok'] }").unwrap();
    let fewer = parse("outcome = { fewer-than = '66.5%', of = ['pass', 'ok'] }").unwrap();
    assert!(at_least.matches(&[PASS, OK, FAIL], false));
    assert!(!fewer.matches(&[PASS, PASS, FAIL], false));
    assert!(!at_least.matches(&[PASS, FAIL, FAIL], false));
    assert!(fewer.matches(&[PASS, FAIL, FAIL], false));
    assert!(
        !at_least.matches(&[], false),
        "a percentage is false at n = 0"
    );
    assert!(fewer.matches(&[], false), "and its complement true");
}

#[test]
fn supports_sugar_and_special_outcomes() {
    assert!(
        !parse("outcome = { all = 'pass' }")
            .unwrap()
            .matches(&[], false),
        "all implies at least one member"
    );
    assert!(
        !parse("outcome = { any = 'pass' }")
            .unwrap()
            .matches(&[], false)
    );
    assert!(matches!(
        parse("outcome = 'vacuous'").unwrap(),
        CohortOutcome::Vacuous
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
    assert!(!over.matches(&[PASS, PASS, FAIL], false));
    assert!(under.matches(&[PASS, PASS, FAIL], false));
    let huge =
        parse("outcome = { at-least = '999999999999999999999999999999999999999%', of = 'pass' }")
            .unwrap();
    assert!(!huge.matches(&[PASS], false));
}

#[test]
fn the_special_outcomes_hold_only_on_their_own_condition() {
    let vacuous = parse("outcome = 'vacuous'").unwrap();
    assert!(vacuous.matches(&[], false));
    assert!(!vacuous.matches(&[PASS], false));
    assert!(
        !vacuous.matches(&[], true),
        "after a stop only stopped holds"
    );
    let stopped = parse("outcome = 'stopped'").unwrap();
    assert!(stopped.matches(&[PASS], true));
    assert!(!stopped.matches(&[], false));
}

fn label(name: &str) -> CriterionAtom {
    CriterionAtom::Label(Name::new(name).unwrap())
}

fn of(outcome: &CohortOutcome) -> BTreeSet<CriterionAtom> {
    outcome.criterion().unwrap().clone()
}

#[test]
fn criteria_take_typed_atoms_singly_listed_or_mixed() {
    let crash = CriterionAtom::Disposition(Disposition::ExecutionFailed);
    let broken = CriterionAtom::Disposition(Disposition::ContractFailed);
    assert_eq!(
        of(&parse("outcome = { any = 'yes' }").unwrap()),
        BTreeSet::from([label("yes")])
    );
    assert_eq!(
        of(&parse("outcome = { any = { disposition = 'execution_failed' } }").unwrap()),
        BTreeSet::from([crash.clone()])
    );
    assert_eq!(
        of(
            &parse("outcome = { all = { disposition = ['execution_failed', 'contract_failed'] } }")
                .unwrap()
        ),
        BTreeSet::from([crash.clone(), broken.clone()])
    );
    let mixed = parse(
        "outcome = { at-least = 2, of = ['fail', { disposition = ['execution_failed', 'contract_failed'] }] }",
    )
    .unwrap();
    assert_eq!(of(&mixed), BTreeSet::from([label("fail"), crash, broken]));
    assert!(mixed.matches(&[&["execution_failed"], FAIL], false));
    assert!(!mixed.matches(&[&["execution_failed"], PASS], false));
    let resolved = parse("outcome = { all = { disposition = 'resolved' } }").unwrap();
    assert!(
        resolved.matches(&[PASS, &["resolved"]], false),
        "every resolved member, whatever its labels"
    );
    assert!(!resolved.matches(&[PASS, &["execution_failed"]], false));
    assert!(
        parse("outcome = { any = 'yes' }")
            .unwrap()
            .matches(&[&["no", "yes", "resolved"]], false)
    );
}

#[test]
fn criteria_refuse_untyped_dispositions_cancelled_and_unknown_names() {
    for (text, message) in [
        (
            "outcome = { any = 'execution_failed' }",
            "group.outcomes.test.any: invalid gate outcome: 'execution_failed' is a disposition; write { disposition = \"execution_failed\" }",
        ),
        (
            "outcome = { at-least = 1, of = ['yes', 'resolved'] }",
            "group.outcomes.test.of[1]: invalid gate outcome: 'resolved' is a disposition; write { disposition = \"resolved\" }",
        ),
        (
            "outcome = { any = { disposition = 'crashed' } }",
            "group.outcomes.test.any.disposition: invalid gate outcome: unknown disposition",
        ),
        (
            "outcome = { any = { disposition = ['execution_failed', 'cancelled'] } }",
            "group.outcomes.test.any.disposition[1]: invalid gate outcome: members are cancelled only after a stop, when no count form is evaluated; recover through the group's \"stopped\" outcome",
        ),
        (
            "outcome = { any = { disposition = 'execution_failed', detail = 'x' } }",
            "group.outcomes.test.any.detail: unknown key 'detail'; the authored surface is closed and does not ignore extras",
        ),
        (
            "outcome = { any = { disposition = [] } }",
            "group.outcomes.test.any.disposition: list must declare at least one entry",
        ),
        (
            "outcome = 'empty'",
            "group.outcomes.test: invalid gate outcome: \"empty\" is now spelled \"vacuous\"",
        ),
    ] {
        assert_eq!(parse(text).unwrap_err().to_string(), message, "{text}");
    }
}

#[test]
fn trivial_thresholds_are_refused_where_authored() {
    for (text, location) in [
        ("outcome = { at-least = 0, of = 'yes' }", "at-least"),
        ("outcome = { at-least = '0%', of = 'yes' }", "at-least"),
        ("outcome = { fewer-than = 0, of = 'yes' }", "fewer-than"),
        (
            "outcome = { fewer-than = '0.00%', of = 'yes' }",
            "fewer-than",
        ),
    ] {
        assert_eq!(
            parse(text).unwrap_err().to_string(),
            format!(
                "group.outcomes.test.{location}: invalid gate outcome: a zero threshold always holds or never does; depend on the cohort with no outcome condition instead"
            ),
            "{text}"
        );
    }
    assert!(parse("outcome = { at-least = '0.5%', of = 'yes' }").is_ok());
}
