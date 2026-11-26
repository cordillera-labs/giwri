use giwri_grammar::{AdmissionValuePath, AdmissionValueSource};

#[test]
fn loop_state_and_iteration_are_structural_sources() {
    let state = AdmissionValuePath::parse("review.state.plan.verdict").unwrap();
    assert!(matches!(state.source, AdmissionValueSource::State { .. }));
    assert_eq!(state.to_string(), "review.state.plan.verdict");
    let iteration = AdmissionValuePath::parse("review.iteration.number").unwrap();
    assert!(matches!(
        iteration.source,
        AdmissionValueSource::Iteration { .. }
    ));
    assert_eq!(iteration.to_string(), "review.iteration.number");
}

#[test]
fn reserved_first_components_do_not_turn_into_loop_references() {
    let argument = AdmissionValuePath::parse("invocation.state.x").unwrap();
    assert!(matches!(
        argument.source,
        AdmissionValueSource::Invocation(_)
    ));
    assert_eq!(argument.to_string(), "invocation.state.x");
    let project = AdmissionValuePath::parse("project.capture").unwrap();
    assert!(matches!(
        project.source,
        AdmissionValueSource::ProjectCapture
    ));
    assert!(matches!(
        AdmissionValuePath::parse("project.state.x").unwrap().source,
        AdmissionValueSource::Slot(_)
    ));
    assert!(AdmissionValuePath::parse("project.capture.x").is_err());
    assert!(matches!(
        AdmissionValuePath::parse("expansion.item").unwrap().source,
        AdmissionValueSource::ExpansionItem
    ));
}

#[test]
fn ordinary_slots_and_settled_dispositions_stay_distinct() {
    assert!(matches!(
        AdmissionValuePath::parse("visit.plan").unwrap().source,
        AdmissionValueSource::Slot(_)
    ));
    assert!(matches!(
        AdmissionValuePath::parse("review.disposition")
            .unwrap()
            .source,
        AdmissionValueSource::Disposition(_)
    ));
    assert!(AdmissionValuePath::parse("review.iteration.other").is_err());
    assert!(matches!(
        AdmissionValuePath::parse("review.state").unwrap().source,
        AdmissionValueSource::Slot(_)
    ));
    assert!(AdmissionValuePath::parse("review.state.").is_err());
    assert!(AdmissionValuePath::parse("expansion.other").is_err());
}

#[test]
fn every_source_renders_as_the_path_it_was_authored_as() {
    for text in [
        "invocation.answer.field",
        "project.capture",
        "expansion.item",
        "build.report.score",
        "review.disposition",
        "review.state.plan.ready",
        "review.iteration.number",
        "review.iteration.max_visits",
    ] {
        assert_eq!(AdmissionValuePath::parse(text).unwrap().to_string(), text);
    }
}
