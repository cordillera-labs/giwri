use giwri_grammar::{CohortOutcome, ConsumerGroup};

fn parse(text: &str) -> Result<ConsumerGroup, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerGroup::from_authored(&value, "ritual.group.tests")
}

#[test]
fn parses_fail_fast_group_and_count_outcomes() {
    let group = parse("members = ['unit', 'integration']\nfail-fast = { stop-on = ['fail', 'execution_failed'], tolerate = '2%' }\noutcomes.pass = { all = 'pass' }\noutcomes.fail = 'stopped'").unwrap();
    assert_eq!(group.members.len(), 2);
    assert_eq!(group.fail_fast.unwrap().stop_on.len(), 2);
    assert!(
        group
            .outcomes
            .values()
            .any(|o| matches!(o, CohortOutcome::Stopped))
    );
}

#[test]
fn refuses_empty_members_missing_outcomes_and_unknown_fields() {
    for text in [
        "members = []\noutcomes.pass = { all = 'pass' }",
        "members = ['unit']",
        "members = ['unit', 'unit']\noutcomes.pass = { all = 'pass' }",
        "members = ['unit']\nfail-fast = { stop-on = [] }\noutcomes.pass = { all = 'pass' }",
        "members = ['unit']\noutcomes.pass = { all = 'pass' }\nunknown = true",
    ] {
        assert!(parse(text).is_err(), "{text}");
    }
}
