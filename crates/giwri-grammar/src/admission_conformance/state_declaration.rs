use giwri_grammar::{AdmissionValueSource, SlotKind, StateDeclaration};

fn parse(source: &str) -> Result<StateDeclaration, giwri_grammar::DefinitionError> {
    let value: toml::Value = toml::from_str(source).unwrap();
    StateDeclaration::from_authored(&value, "ritual.summon.review.state.plan")
}

#[test]
fn state_has_initial_and_previous_sources_and_a_value_contract() {
    let state = parse("kind = 'json'\nshape = { type = 'boolean' }\ninitial = 'invocation.start'\nprevious = 'fold.result'").unwrap();
    assert_eq!(state.kind, SlotKind::Json);
    assert!(state.shape.is_some());
    assert!(matches!(
        state.initial.source,
        AdmissionValueSource::Invocation(_)
    ));
    assert!(matches!(
        state.previous.source,
        AdmissionValueSource::Slot(_)
    ));
    let tree = parse("kind = 'tree'\ninitial = 'project.capture'\nprevious = 'fold.plan'").unwrap();
    assert!(matches!(
        tree.initial.source,
        AdmissionValueSource::ProjectCapture
    ));
}

#[test]
fn refuses_state_or_iteration_as_initial_or_previous_and_non_json_shapes() {
    for source in [
        "kind = 'tree'\ninitial = 'entry.state.x'\nprevious = 'fold.plan'",
        "kind = 'tree'\ninitial = 'entry.iteration.number'\nprevious = 'fold.plan'",
        "kind = 'tree'\ninitial = 'project.capture'\nprevious = 'entry.state.x'",
        "kind = 'tree'\ninitial = 'project.capture'\nprevious = 'invocation.plan'",
        "kind = 'tree'\nshape = { type = 'boolean' }\ninitial = 'project.capture'\nprevious = 'fold.plan'",
        "kind = 'stream'\ninitial = 'project.capture'\nprevious = 'fold.plan'",
    ] {
        assert!(parse(source).is_err(), "{source}");
    }
}
