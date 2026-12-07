use giwri_grammar::{
    AdmissionValueSource, BoundarySummon, ConsumerInputSource, ConsumerRitualDocument, Name,
    SlotKind,
};

fn name(value: &str) -> Name {
    Name::new(value).expect("example names are canonical")
}

#[test]
fn causal_boundary_example_pins_the_admission_reobserve_vigil_publish_shape() {
    let document = ConsumerRitualDocument::parse(include_str!(
        "../../../examples/boundary-summons/ritual.toml"
    ))
    .expect("the shipped Boundary Summons example parses on the consumer-declared surface");
    let summons = &document.ritual().summons;

    let build = &summons[&name("build-report")];
    assert!(
        build.boundary.is_none(),
        "ordinary work remains a command Summon"
    );
    let inputs = &build.control.inputs;
    assert_eq!(inputs.len(), 1);
    let ConsumerInputSource::Semantic(source) = &inputs[0].source else {
        panic!("the first work reads a value, not retained evidence")
    };
    assert_eq!(
        source.to_string(),
        "project.capture",
        "GraphInstance admission state is the immutable input to the first work"
    );
    assert!(matches!(
        source.source,
        AdmissionValueSource::ProjectCapture
    ));
    assert!(build.control.when.is_none() && build.control.after.is_empty());
    assert_eq!(build.slots[&name("report")].kind, SlotKind::File);

    let reobserve = &summons[&name("reobserve-source")];
    let Some(BoundarySummon::Capture(capture)) = reobserve.boundary.as_ref() else {
        panic!("the later causal observation must remain an explicit Capture Summon")
    };
    assert_eq!(capture.source.to_authored(), "src");
    assert_eq!(reobserve.control.after, vec![name("build-report")]);
    assert_eq!(reobserve.slots.len(), 1);
    assert_eq!(reobserve.slots[&name("snapshot")].kind, SlotKind::Tree);

    let vigil = &summons[&name("vigil-report")];
    assert!(
        vigil.boundary.is_none(),
        "the Vigil remains ordinary graph work"
    );
    assert_eq!(vigil.control.after, vec![name("reobserve-source")]);
    assert_eq!(vigil.control.inputs.len(), 1);
    let ConsumerInputSource::Semantic(source) = &vigil.control.inputs[0].source else {
        panic!("the Vigil reads the build artifact itself")
    };
    assert_eq!(source.to_string(), "build-report.report");

    let publish = &summons[&name("publish-report")];
    let Some(BoundarySummon::Publish(boundary)) = publish.boundary.as_ref() else {
        panic!("the final sink must remain an engine-side Publish Summon")
    };
    assert_eq!(
        boundary.from.to_string(),
        "vigil-report.report",
        "the gate passes through the artifact so publication follows the completed join"
    );
    assert_eq!(boundary.destination.to_authored(), "published/report.txt");
    assert_eq!(publish.control.after, vec![name("vigil-report")]);
    assert!(
        publish.slots.is_empty(),
        "Publish is a no-value-slot dataflow sink"
    );
    assert!(
        publish.command.is_empty(),
        "Publish launches no command payload"
    );
}

#[test]
fn shipped_boundary_example_includes_its_source_and_publish_parent() {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/boundary-summons");
    assert!(root.join("src/input.txt").is_file());
    assert!(root.join("src/generated/excluded.txt").is_file());
    assert!(root.join("published").is_dir());
}
