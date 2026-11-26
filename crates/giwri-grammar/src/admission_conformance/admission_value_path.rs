use giwri_grammar::{AdmissionValuePath, AdmissionValueSource};

/// Which source `text` parses as, named so every assertion below compares
/// one value and every source kind is answered by one arm.
fn source_kind(text: &str) -> &'static str {
    match AdmissionValuePath::parse(text).unwrap().source {
        AdmissionValueSource::Invocation(_) => "invocation",
        AdmissionValueSource::ProjectCapture => "project capture",
        AdmissionValueSource::ExpansionItem => "expansion item",
        AdmissionValueSource::Slot(_) => "slot",
        AdmissionValueSource::Disposition(_) => "disposition",
        AdmissionValueSource::State { .. } => "state",
        AdmissionValueSource::Iteration { .. } => "iteration",
    }
}

#[test]
fn loop_state_and_iteration_are_structural_sources() {
    assert_eq!(source_kind("review.state.plan.verdict"), "state");
    let state = AdmissionValuePath::parse("review.state.plan.verdict").unwrap();
    assert_eq!(state.to_string(), "review.state.plan.verdict");
    assert_eq!(source_kind("review.iteration.number"), "iteration");
    let iteration = AdmissionValuePath::parse("review.iteration.number").unwrap();
    assert_eq!(iteration.to_string(), "review.iteration.number");
}

#[test]
fn reserved_first_components_do_not_turn_into_loop_references() {
    assert_eq!(source_kind("invocation.state.x"), "invocation");
    let argument = AdmissionValuePath::parse("invocation.state.x").unwrap();
    assert_eq!(argument.to_string(), "invocation.state.x");
    assert_eq!(source_kind("project.capture"), "project capture");
    assert_eq!(source_kind("project.state.x"), "slot");
    assert!(AdmissionValuePath::parse("project.capture.x").is_err());
    assert_eq!(source_kind("expansion.item"), "expansion item");
}

#[test]
fn ordinary_slots_and_settled_dispositions_stay_distinct() {
    assert_eq!(source_kind("visit.plan"), "slot");
    assert_eq!(source_kind("review.disposition"), "disposition");
    assert!(AdmissionValuePath::parse("review.iteration.other").is_err());
    assert_eq!(source_kind("review.state"), "slot");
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
