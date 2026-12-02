use giwri_grammar::ConsumerSummon;
use giwri_grammar::Name;
use giwri_ritual::{ConsumerGateError, validate_consumer_gate};

fn summon(outcomes: &str) -> ConsumerSummon {
    let text = format!(
        "command=['true']\nslots.verdict={{kind='json',path='/out',shape={{type='object',fields={{ready={{type='boolean'}}, score={{type='integer',min=0,max=10}}}}}}}}\n{outcomes}"
    );
    let value: toml::Value = toml::from_str(&text).unwrap();
    ConsumerSummon::from_authored(&value, "summon.test").unwrap()
}

#[test]
fn validates_boolean_and_integer_value_gates() {
    for outcomes in [
        "outcomes.yes={value='verdict.ready',eq=true}\noutcomes.no={value='verdict.ready',eq=false}",
        "outcomes.low={value='verdict.score',lt=5}\noutcomes.high={value='verdict.score',ge=5}",
        "outcomes.low={value='verdict.score',in=[1,2]}\noutcomes.high={value='verdict.score',ge=3}",
        "outcomes.impossible={value='verdict.score',lt=0}\noutcomes.yes={value='verdict.ready',eq=true}",
        "outcomes.a={value='verdict.score',le=5}\noutcomes.b={value='verdict.score',ge=5}",
        "outcomes.a={value='verdict.ready',eq=true}\noutcomes.b={value='verdict.score',ge=5}",
        "outcomes.api={exit=0}\noutcomes.auth={exit=0}",
        "outcomes.api={exit=0}",
    ] {
        validate_consumer_gate(&summon(outcomes)).unwrap();
    }
}

#[test]
fn refuses_ambiguous_invalid_and_mixed_selectors() {
    for outcomes in [
        "outcomes.a={value='verdict.missing',eq=true}\noutcomes.b={value='verdict.ready',eq=false}",
        "outcomes.a={value='verdict.ready',eq='yes'}\noutcomes.b={value='verdict.ready',eq=false}",
        "outcomes.a={exit=0}\noutcomes.b={value='verdict.ready',eq=false}",
        "outcomes.a={exit=0,slots=['missing']}\noutcomes.b={exit=1}",
    ] {
        assert!(
            validate_consumer_gate(&summon(outcomes)).is_err(),
            "{outcomes}"
        );
    }
}

#[test]
fn selector_inputs_must_be_common_not_outcome_specific() {
    let source = "outcomes.yes={value='verdict.ready',eq=true,slots=['verdict']}\noutcomes.no={value='verdict.ready',eq=false}";
    assert!(validate_consumer_gate(&summon(source)).is_err());
}

#[test]
fn each_refusal_names_its_outcome_and_reason() {
    let name = |text: &str| Name::new(text).unwrap();
    for (outcomes, expected, message) in [
        (
            "outcomes.a={exit=0}\noutcomes.b={value='verdict.ready',eq=false}",
            ConsumerGateError::MixedSelectorKinds,
            "a gate cannot mix exit and value selectors",
        ),
        (
            "outcomes.a={exit=0,slots=['missing']}\noutcomes.b={exit=1}",
            ConsumerGateError::UnknownSlot {
                outcome: name("a"),
                slot: name("missing"),
            },
            "outcome 'a' names unknown slot 'missing'",
        ),
        (
            "outcomes.a={value='verdict.missing',eq=true}\noutcomes.b={value='verdict.ready',eq=false}",
            ConsumerGateError::InvalidValuePath { outcome: name("a") },
            "outcome 'a' does not name a declared JSON field",
        ),
        (
            "outcomes.a={value='verdict.ready',eq='yes'}\noutcomes.b={value='verdict.ready',eq=false}",
            ConsumerGateError::IncompatibleComparison { outcome: name("a") },
            "outcome 'a' comparison is incompatible with its JSON field",
        ),
    ] {
        let error = validate_consumer_gate(&summon(outcomes)).unwrap_err();
        assert_eq!(error, expected, "{outcomes}");
        assert_eq!(error.to_string(), message);
    }
}
