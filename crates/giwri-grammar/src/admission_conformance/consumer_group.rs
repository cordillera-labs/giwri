use giwri_grammar::{CohortOutcome, ConsumerGroup};

fn parse(text: &str) -> Result<ConsumerGroup, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerGroup::from_authored(&value, "ritual.group.tests")
}

#[test]
fn parses_fail_fast_group_and_count_outcomes() {
    let group = parse("members = ['unit', 'integration']\nfail-fast = { stop-on = ['fail', { disposition = 'execution_failed' }], tolerate = '2%' }\noutcomes.pass = { all = 'pass' }\noutcomes.fail = 'stopped'").unwrap();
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

#[test]
fn stop_on_takes_one_atom_and_refuses_cancelled_and_bare_dispositions() {
    let group = parse("members = ['unit']\nfail-fast = { stop-on = { disposition = 'execution_failed' } }\noutcomes.fail = 'stopped'").unwrap();
    assert_eq!(group.fail_fast.unwrap().stop_on.len(), 1);
    for (text, message) in [
        (
            "members = ['unit']\nfail-fast = { stop-on = [{ disposition = 'cancelled' }] }\noutcomes.fail = 'stopped'",
            "ritual.group.tests.fail-fast.stop-on[0].disposition: invalid gate outcome: members are cancelled only after a stop, when no count form is evaluated; recover through the group's \"stopped\" outcome",
        ),
        (
            "members = ['unit']\nfail-fast = { stop-on = 'contract_failed' }\noutcomes.fail = 'stopped'",
            "ritual.group.tests.fail-fast.stop-on: invalid gate outcome: 'contract_failed' is a disposition; write { disposition = \"contract_failed\" }",
        ),
    ] {
        assert_eq!(parse(text).unwrap_err().to_string(), message, "{text}");
    }
}

#[test]
fn disposition_spellings_are_reserved_as_cohort_outcome_names() {
    for name in giwri_domain::Disposition::ALL.map(giwri_domain::Disposition::key) {
        let text = format!("members = ['unit']\noutcomes.{name} = {{ all = 'pass' }}");
        assert_eq!(
            parse(&text).unwrap_err().to_string(),
            format!(
                "ritual.group.tests.outcomes.{name}: invalid gate outcome: '{name}' is a disposition name, reserved; choose another outcome name"
            ),
        );
    }
}
