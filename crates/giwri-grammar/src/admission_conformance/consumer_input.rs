use giwri_grammar::{AdmissionValueSource, ConsumerInput, ConsumerInputSource, InputDelivery};

fn parse(text: &str) -> Result<ConsumerInput, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerInput::from_authored(&value, "ritual.summon.code.input[0]")
}

#[test]
fn parses_optional_state_and_evidence_inputs() {
    let input = parse("from = 'review.state.plan'\nenv = 'PLAN'\noptional = true").unwrap();
    assert!(input.optional());
    assert!(
        matches!(input.source, ConsumerInputSource::Semantic(ref path) if matches!(path.source, AdmissionValueSource::State { .. }))
    );
    assert!(matches!(input.delivery, InputDelivery::Environment(_)));
    let evidence = parse(
        "evidence-from = 'build.file'\ntarget = '/in/file'\naccess = 'read'\noptional = true",
    )
    .unwrap();
    assert!(evidence.optional());
    assert!(matches!(evidence.source, ConsumerInputSource::Evidence(_)));
}

#[test]
fn preserves_explicit_false_and_refuses_invalid_shapes() {
    assert_eq!(
        parse("from = 'a.x'\nenv = 'X'").unwrap().optional_declared,
        None
    );
    assert_eq!(
        parse("from = 'a.x'\nenv = 'X'\noptional = false")
            .unwrap()
            .optional_declared,
        Some(false)
    );
    for text in [
        "from = 'a.x'\nenv = 'X'\noptional = 'yes'",
        "from = 'a.x'\nevidence-from = 'b.y'\nenv = 'X'",
        "from = 'a.x'\nenv = 'X'\naccess = 'read'",
        "from = 'a.x'\ntarget = '/in/x'",
    ] {
        assert!(parse(text).is_err(), "invalid input: {text}");
    }
}

#[test]
fn stdin_uses_consumer_reference_grammar() {
    let value: toml::Value = toml::from_str("from = 'review.state.plan'").unwrap();
    let stdin =
        giwri_grammar::ConsumerStdin::from_authored(&value, "ritual.summon.review.stdin").unwrap();
    assert!(matches!(
        stdin.source.source,
        AdmissionValueSource::State { .. }
    ));
    let invalid: toml::Value = toml::from_str("evidence-from = 'a.x'").unwrap();
    assert!(giwri_grammar::ConsumerStdin::from_authored(&invalid, "stdin").is_err());
}

#[test]
fn guarded_current_occurrence_input_has_distinct_contract_from_historical_optional() {
    let guarded = parse(
        "from = 'selected.report'\ntarget = '/in/report'\naccess = 'read'\nwhen = { producer = 'classify', outcome = 'pick' }",
    )
    .unwrap();
    assert!(!guarded.optional());
    assert!(guarded.when.is_some());
    let historical =
        parse("from = 'selected.report'\ntarget = '/in/report'\naccess = 'read'\noptional = true")
            .unwrap();
    assert!(historical.optional());
    assert!(historical.when.is_none());
}

#[test]
fn guarded_inputs_refuse_optional_or_evidence_contracts() {
    for source in [
        "from = 'a.report'\ntarget = '/in/report'\naccess = 'read'\noptional = true\nwhen = { producer = 'c', outcome = 'pick' }",
        "evidence-from = 'a.report'\ntarget = '/in/report'\naccess = 'read'\nwhen = { producer = 'c', outcome = 'pick' }",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}
