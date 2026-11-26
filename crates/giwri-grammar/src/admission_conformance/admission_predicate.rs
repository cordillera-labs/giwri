use giwri_grammar::{AdmissionAtom, AdmissionPredicate};

fn parse(source: &str) -> Result<AdmissionPredicate, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(source).unwrap();
    AdmissionPredicate::from_authored(&value, "ritual.summon.c.when")
}

#[test]
fn parses_nested_alternatives_and_settled_facts() {
    let predicate = parse("any = [{ producer = 'test', outcome = 'pass' }, { all = [{ exhausted = 'loop' }, { producer = 'a', disposition = 'resolved' }] }]").unwrap();
    assert!(
        matches!(&predicate, AdmissionPredicate::Any(alternatives)
            if matches!(&alternatives[0], AdmissionPredicate::Atom(AdmissionAtom::Outcome { .. }))
                && matches!(&alternatives[1], AdmissionPredicate::All(_))),
        "expected any: {predicate:?}"
    );
}

#[test]
fn parses_comparisons_and_details() {
    let comparison = parse("value = 'gate.verdict.answer'\neq = 'yes'").unwrap();
    assert!(matches!(
        comparison,
        AdmissionPredicate::Atom(AdmissionAtom::Value { .. })
    ));
    assert!(matches!(parse("producer = 'build'\ndisposition = 'contract_failed'\ndetail = { code = 'slot_missing', slot = 'file' }").unwrap(), AdmissionPredicate::Atom(AdmissionAtom::Disposition { .. })));
}

#[test]
fn rejects_ambiguous_or_malformed_forms() {
    for source in [
        "any = []",
        "all = []",
        "producer = 'a'",
        "producer = 'a'\noutcome = 'ok'\ndisposition = 'resolved'",
        "value = 'gate'\neq = 1",
        "exhausted = 'loop'\nextra = 1",
        "producer = 'a'\ndisposition = 'resolved'\ndetail = { code = 'slot_missing' }",
    ] {
        assert!(parse(source).is_err(), "invalid predicate: {source}");
    }
}

#[test]
fn value_predicates_share_the_loop_reference_grammar() {
    let predicate = parse("value = 'review.state.plan.ready'\neq = true").unwrap();
    assert!(
        matches!(&predicate, AdmissionPredicate::Atom(AdmissionAtom::Value { path, .. })
            if matches!(path.source, giwri_grammar::AdmissionValueSource::State { .. })
                && path.to_string() == "review.state.plan.ready"),
        "expected value predicate: {predicate:?}"
    );
}

#[test]
fn claimed_nonzero_exit_can_resolve_or_fail_its_slot_contract() {
    for disposition in ["resolved", "contract_failed", "execution_failed"] {
        let source = format!(
            "producer='test'\ndisposition='{disposition}'\nattempt={{kind='exited',exit_code=1}}"
        );
        assert!(parse(&source).is_ok(), "{source}");
    }
    assert!(
        parse("producer='test'\ndisposition='resolved'\nattempt={kind='signalled',signal=9}")
            .is_err()
    );
}
