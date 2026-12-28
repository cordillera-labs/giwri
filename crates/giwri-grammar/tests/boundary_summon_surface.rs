use giwri_grammar::{
    BoundarySummon, CapturePattern, ConsumerRitualDocument, DefinitionErrorKind, Name, SlotKind,
};

fn document(summon_body: &str) -> String {
    format!(
        concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\n",
            "name = \"boundary-surface\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "{}\n"
        ),
        summon_body
    )
}

fn kind(summon_body: &str) -> DefinitionErrorKind {
    ConsumerRitualDocument::parse(&document(summon_body))
        .expect_err("fixture is intentionally invalid")
        .kind()
        .clone()
}

fn only() -> Name {
    Name::new("only").expect("fixture name is canonical")
}

fn snapshot() -> Name {
    Name::new("snapshot").expect("fixture slot name is canonical")
}

#[test]
fn boundary_summon_kinds_are_exactly_three_and_mutually_exclusive() {
    let only = only();
    let command = ConsumerRitualDocument::parse(&document("command = [\"true\"]"))
        .expect("command remains an authored Summon kind");
    assert!(command.ritual().summons[&only].boundary.is_none());

    let capture = ConsumerRitualDocument::parse(&document(concat!(
        "capture = { source = \"external-results/\" }\n",
        "slots.snapshot = { kind = \"tree\" }"
    )))
    .expect("Capture is an authored Summon kind");
    assert!(matches!(
        capture.ritual().summons[&only].boundary,
        Some(BoundarySummon::Capture(_))
    ));

    let publish = ConsumerRitualDocument::parse(&document(
        "publish = { from = \"build.artifacts\", destination = \"dist/\" }",
    ))
    .expect("Publish is an authored Summon kind");
    assert!(matches!(
        publish.ritual().summons[&only].boundary,
        Some(BoundarySummon::Publish(_))
    ));

    assert_eq!(kind(""), DefinitionErrorKind::MissingSummonKind);
    assert_eq!(
        kind(concat!(
            "command = [\"true\"]\n",
            "capture = { source = \"external-results/\" }\n",
            "slots.snapshot = { kind = \"tree\" }"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
    assert_eq!(
        kind(concat!(
            "command = [\"true\"]\n",
            "publish = { from = \"build.artifacts\", destination = \"dist/\" }"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
    assert_eq!(
        kind(concat!(
            "capture = { source = \"external-results/\" }\n",
            "publish = { from = \"build.artifacts\", destination = \"dist/\" }\n",
            "slots.snapshot = { kind = \"tree\" }"
        )),
        DefinitionErrorKind::ConflictingSummonKind
    );
}

#[test]
fn boundary_summon_fields_parse_into_the_exact_typed_contract() {
    let only = only();
    let capture = ConsumerRitualDocument::parse(&document(concat!(
        "capture = { source = \"external-results/\", include = [\"reports/\", \"raw.json\"], exclude = [\"reports/tmp/\"] }\n",
        "slots.snapshot = { kind = \"tree\" }"
    )))
    .expect("Capture fields form one typed boundary declaration");
    let Some(BoundarySummon::Capture(capture)) = capture.ritual().summons[&only].boundary.as_ref()
    else {
        panic!("Capture declaration must remain a Capture boundary")
    };
    assert_eq!(capture.source.to_authored(), "external-results/");
    assert_eq!(
        capture
            .include
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["reports/", "raw.json"]
    );
    assert_eq!(
        capture
            .exclude
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["reports/tmp/"]
    );

    let publish = ConsumerRitualDocument::parse(&document(
        "publish = { from = \"build.artifacts\", destination = \"dist/\" }",
    ))
    .expect("Publish fields form one typed boundary declaration");
    let Some(BoundarySummon::Publish(publish)) = publish.ritual().summons[&only].boundary.as_ref()
    else {
        panic!("Publish declaration must remain a Publish boundary")
    };
    assert_eq!(publish.from.to_string(), "build.artifacts");
    assert_eq!(publish.destination.to_authored(), "dist/");
}

#[test]
fn boundary_summons_reject_command_only_fields_and_publish_modes_are_closed() {
    for extra in [
        "reuse = \"never\"",
        "reuse = \"exact\"",
        "ambiguous_retry = \"safe\"",
        "runtime = \"local\"",
        "timeout = \"1s\"",
        "retry = { on = { kind = \"timed_out\" }, attempts = 2 }",
        "input = [{ from = \"build.artifacts\", target = \"/in\", access = \"read\" }]",
        "binding = [{ kind = \"scratch\", path = \"/tmp/\" }]",
    ] {
        let body = format!(
            "capture = {{ source = \"external-results/\" }}\nslots.snapshot = {{ kind = \"tree\" }}\n{extra}"
        );
        assert_eq!(
            kind(&body),
            DefinitionErrorKind::CommandFieldOnBoundarySummon,
            "Capture must reject command-only field: {extra}"
        );

        let body =
            format!("publish = {{ from = \"build.artifacts\", destination = \"dist/\" }}\n{extra}");
        assert_eq!(
            kind(&body),
            DefinitionErrorKind::CommandFieldOnBoundarySummon,
            "Publish must reject command-only field: {extra}"
        );
    }

    assert_eq!(
        kind(
            "publish = { from = \"build.artifacts\", destination = \".\", mode = \"force\", base = \"project.capture\" }"
        ),
        DefinitionErrorKind::UnknownValue {
            value: "force".to_owned(),
            expected: "\"merge\""
        }
    );

    // A boundary Summon has no reuse key at all, so it can never be a
    // substitution source or a substituted consumer. The refusal names the
    // field rather than leaving an author to guess which of the listed ones
    // was theirs.
    let refusal = DefinitionErrorKind::CommandFieldOnBoundarySummon.to_string();
    for named in ["reuse", "ambiguous-retry"] {
        assert!(
            refusal.contains(named),
            "the refusal names every command-only field it refuses: {named}"
        );
    }
}

#[test]
fn capture_slot_shape_and_publish_sink_shape_are_closed() {
    assert_eq!(
        kind("capture = { source = \"external-results/\" }"),
        DefinitionErrorKind::CaptureSlotCardinality
    );
    assert_eq!(
        kind(concat!(
            "capture = { source = \"external-results/\" }\n",
            "slots.a = { kind = \"tree\" }\n",
            "slots.b = { kind = \"file\" }"
        )),
        DefinitionErrorKind::CaptureSlotCardinality
    );
    assert_eq!(
        kind(concat!(
            "capture = { source = \"external-results/\" }\n",
            "slots.snapshot = { kind = \"tree\", path = \"/snapshot\" }"
        )),
        DefinitionErrorKind::CaptureSlotPath
    );
    assert_eq!(
        kind(concat!(
            "capture = { source = \"external-results/\" }\n",
            "slots.snapshot = { kind = \"collection\" }"
        )),
        DefinitionErrorKind::CaptureSlotKind
    );

    let only = only();
    let snapshot = snapshot();
    let file = ConsumerRitualDocument::parse(&document(concat!(
        "capture = { source = \"external-result.json\" }\n",
        "slots.snapshot = { kind = \"file\" }"
    )))
    .expect("Capture may produce a file");
    assert_eq!(
        file.ritual().summons[&only].slots[&snapshot].kind,
        SlotKind::File
    );

    assert_eq!(
        kind(concat!(
            "publish = { from = \"build.artifacts\", destination = \"dist/\" }\n",
            "slots.result = { kind = \"tree\" }"
        )),
        DefinitionErrorKind::PublishHasSlots
    );
}

#[test]
fn boundary_paths_are_project_relative_and_reserved_paths_are_refused() {
    for body in [
        "capture = { source = \"/absolute\" }\nslots.snapshot = { kind = \"tree\" }",
        "capture = { source = \".git/\" }\nslots.snapshot = { kind = \"tree\" }",
        "capture = { source = \".giwri/\" }\nslots.snapshot = { kind = \"tree\" }",
        "publish = { from = \"build.artifacts\", destination = \"/absolute\" }",
        "publish = { from = \"build.artifacts\", destination = \".git/\" }",
        "publish = { from = \"build.artifacts\", destination = \".giwri/\" }",
    ] {
        assert!(
            matches!(kind(body), DefinitionErrorKind::InvalidCapturePattern(_)),
            "boundary path must be a permitted project-relative CapturePattern: {body}"
        );
    }
}

#[test]
fn retired_effect_binding_and_old_schema_are_ordinarily_refused() {
    assert!(matches!(
        kind("command = [\"true\"]\nbinding = [{ kind = \"effect\", path = \"/host\" }]"),
        DefinitionErrorKind::UnknownValue { .. }
    ));

    let old = document("command = [\"true\"]").replace(giwri_grammar::SCHEMA_VERSION, "0.2.3");
    assert_eq!(
        ConsumerRitualDocument::parse(&old)
            .expect_err("this build refuses the retired authored surface")
            .kind(),
        &DefinitionErrorKind::UnsupportedSchemaVersion("0.2.3".to_owned())
    );
}
