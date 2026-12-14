use super::*;
use crate::{ConsumerRitualDocument, DefinitionError, DefinitionErrorKind, SlotKind};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

const PARENT: &str = concat!(
    crate::schema_line!(),
    "[ritual]\nname = \"sdlc\"\nentries = [\"implement\"]\n",
    "[ritual.summon.implement]\ncommand = [\"true\"]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
    "[ritual.alcove.build]\n",
    "after = [\"implement\"]\n",
    "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
    "output.artifacts = { kind = \"tree\" }\n",
    "output.verdict = { kind = \"json\", shape = { type = \"boolean\" } }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
);

const FILL: &str = concat!(
    crate::schema_line!(),
    "[ritual]\nname = \"build\"\nentries = [\"compile\"]\n",
    "[ritual.summon.compile]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.dist = { path = \"/dist/\", kind = \"tree\" }\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.contract]\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.artifacts = { kind = \"tree\", from = \"compile.dist\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "result = \"compile\"\n",
);

fn parsed(text: &str) -> ConsumerRitualDocument {
    ConsumerRitualDocument::parse(text).unwrap()
}

fn refused(text: &str) -> DefinitionError {
    ConsumerRitualDocument::parse(text).unwrap_err()
}

#[test]
fn an_alcove_parses_beside_the_ritual() {
    let document = parsed(PARENT);
    let Some(CompositionDeclarations::Alcoves(alcoves)) = document.composition() else {
        panic!("alcoves");
    };
    let build = &alcoves[&name("build")];
    assert_eq!(build.after, vec![name("implement")]);
    assert!(build.when.is_none());
    assert_eq!(
        build.contract.inputs[&name("source")],
        ValueContract::opaque(SlotKind::Tree)
    );
    assert_eq!(build.sources[&name("source")].to_string(), "implement.work");
    assert_eq!(
        build.contract.outputs[&name("verdict")],
        ValueContract::json(Some(crate::JsonShape::Boolean))
    );
    assert_eq!(
        build.contract.outcomes,
        BTreeSet::from([name("pass"), name("fail")])
    );
    assert!(document.ritual().summons.contains_key(&name("implement")));
}

#[test]
fn an_alcove_admission_when_is_parsed() {
    let text = PARENT.replace(
        "after = [\"implement\"]\n",
        "when = { producer = \"implement\", disposition = \"resolved\" }\n",
    );
    let document = parsed(&text);
    let Some(CompositionDeclarations::Alcoves(alcoves)) = document.composition() else {
        panic!("alcoves");
    };
    assert!(alcoves[&name("build")].when.is_some());
    assert_eq!(alcoves[&name("build")].after, Vec::<Name>::new());
}

#[test]
fn malformed_optional_alcove_predicates_and_predecessors_are_refused() {
    let malformed_when = PARENT.replace(
        "after = [\"implement\"]\n",
        "when = \"not a predicate table\"\n",
    );
    assert!(refused(&malformed_when).to_string().contains("when"));

    let malformed_after = PARENT.replace(
        "after = [\"implement\"]\n",
        "after = [\"not a valid name\"]\n",
    );
    assert!(refused(&malformed_after).to_string().contains("after"));
}

#[test]
fn a_contract_parses_beside_the_ritual() {
    let document = parsed(FILL);
    let Some(CompositionDeclarations::Contract(contract)) = document.composition() else {
        panic!("contract");
    };
    assert_eq!(contract.result, name("compile"));
    assert_eq!(
        contract.standalone[&name("source")],
        StandaloneSource::ProjectCapture
    );
    assert_eq!(
        contract.output_from[&name("artifacts")].to_string(),
        "compile.dist"
    );
    assert_eq!(
        contract.contract.outputs[&name("artifacts")],
        ValueContract::opaque(SlotKind::Tree)
    );
}

#[test]
fn a_plain_document_declares_no_composition_and_is_unchanged() {
    let plain = concat!(
        crate::schema_line!(),
        "[ritual]\nname = \"r\"\nentries = [\"contract\"]\n",
        "[ritual.summon.contract]\ncommand = [\"true\"]\n",
        "[ritual.summon.\"a/b\"]\ncommand = [\"true\"]\nafter = [\"contract\"]\n",
    );
    let document = parsed(plain);
    assert!(document.composition().is_none());
    let ritual = document.clone().into_plain().unwrap();
    assert_eq!(&ritual, document.ritual());
    assert!(ritual.summons.contains_key(&name("a/b")));
}

#[test]
fn the_plain_path_refuses_a_composing_document() {
    for (text, location) in [(PARENT, "ritual.alcove"), (FILL, "ritual.contract")] {
        let error = parsed(text).into_plain().unwrap_err();
        assert_eq!(error.location(), location);
        assert_eq!(error.kind(), &DefinitionErrorKind::CompositionRequiresFills);
    }
}

fn assert_refused(text: &str, location: &str, kind: &DefinitionErrorKind) {
    let error = refused(text);
    assert_eq!((error.location(), error.kind()), (location, kind), "{text}");
}

#[test]
fn a_document_declaring_both_alcoves_and_a_contract_is_refused() {
    let both = format!("{FILL}[ritual.alcove.other]\noutcomes = [\"pass\"]\n");
    assert_refused(
        &both,
        "ritual.contract",
        &DefinitionErrorKind::ConflictingComposition,
    );
}

#[test]
fn unknown_composition_keys_are_refused_where_written() {
    for (text, location) in [
        (
            PARENT.replace("outcomes = [", "colour = 1\noutcomes = ["),
            "ritual.alcove.build.colour",
        ),
        (
            FILL.replace("result = ", "colour = 1\nresult = "),
            "ritual.contract.colour",
        ),
        (
            PARENT.replace(
                "kind = \"tree\" }\noutput.verdict",
                "kind = \"tree\", x = 1 }\noutput.verdict",
            ),
            "ritual.alcove.build.output.artifacts.x",
        ),
        (
            FILL.replace(
                "standalone = \"project.capture\" }",
                "standalone = \"project.capture\", from = \"x.y\" }",
            ),
            "ritual.contract.input.source.from",
        ),
    ] {
        assert_refused(
            &text,
            location,
            &DefinitionErrorKind::UnknownKey(location.rsplit('.').next().unwrap().to_owned()),
        );
    }
}

#[test]
fn a_contract_input_other_than_a_tree_is_refused_at_its_kind() {
    for kind in [SlotKind::File, SlotKind::Json, SlotKind::Collection] {
        let text = FILL.replace(
            "input.source = { kind = \"tree\"",
            &format!("input.source = {{ kind = \"{}\"", kind.keyword()),
        );
        assert_refused(
            &text,
            "ritual.contract.input.source.kind",
            &DefinitionErrorKind::NonTreeContractInput(kind),
        );
        let text = PARENT.replace(
            "input.source = { kind = \"tree\"",
            &format!("input.source = {{ kind = \"{}\"", kind.keyword()),
        );
        assert_refused(
            &text,
            "ritual.alcove.build.input.source.kind",
            &DefinitionErrorKind::NonTreeContractInput(kind),
        );
    }
}

#[test]
fn a_collection_contract_output_is_refused_at_its_kind() {
    let text = FILL.replace(
        "output.artifacts = { kind = \"tree\", from",
        "output.artifacts = { kind = \"collection\", from",
    );
    assert_refused(
        &text,
        "ritual.contract.output.artifacts.kind",
        &DefinitionErrorKind::CollectionContractOutput,
    );
    let text = PARENT.replace(
        "output.artifacts = { kind = \"tree\" }",
        "output.artifacts = { kind = \"collection\" }",
    );
    assert_refused(
        &text,
        "ritual.alcove.build.output.artifacts.kind",
        &DefinitionErrorKind::CollectionContractOutput,
    );
}

#[test]
fn a_member_key_that_is_no_name_is_refused() {
    let text = PARENT.replace(
        "output.artifacts = { kind = \"tree\" }",
        "output.\"no name\" = { kind = \"tree\" }",
    );
    assert!(matches!(
        refused(&text).kind(),
        DefinitionErrorKind::InvalidName(_)
    ));
}

#[test]
fn an_unknown_member_kind_is_refused_at_its_kind() {
    let text = PARENT.replace(
        "output.artifacts = { kind = \"tree\" }",
        "output.artifacts = { kind = \"blob\" }",
    );
    assert_refused(
        &text,
        "ritual.alcove.build.output.artifacts.kind",
        &DefinitionErrorKind::UnknownValue {
            value: "blob".to_owned(),
            expected: "\"file\", \"tree\", \"collection\", \"json\"",
        },
    );
}

#[test]
fn a_shape_on_a_non_json_output_is_refused() {
    let text = PARENT.replace(
        "output.artifacts = { kind = \"tree\" }",
        "output.artifacts = { kind = \"tree\", shape = { type = \"string\" } }",
    );
    assert_refused(
        &text,
        "ritual.alcove.build.output.artifacts.shape",
        &DefinitionErrorKind::ShapeOnNonJsonSlot,
    );
}

#[test]
fn required_composition_keys_are_refused_when_missing() {
    for (text, location) in [
        (
            PARENT.replace("outcomes = [\"pass\", \"fail\"]\n", ""),
            "ritual.alcove.build.outcomes",
        ),
        (
            FILL.replace("outcomes = [\"pass\", \"fail\"]\n", ""),
            "ritual.contract.outcomes",
        ),
        (
            FILL.replace("result = \"compile\"\n", ""),
            "ritual.contract.result",
        ),
        (
            PARENT.replace(", from = \"implement.work\"", ""),
            "ritual.alcove.build.input.source.from",
        ),
        (
            FILL.replace(", from = \"compile.dist\"", ""),
            "ritual.contract.output.artifacts.from",
        ),
        (
            FILL.replace(", standalone = \"project.capture\"", ""),
            "ritual.contract.input.source.standalone",
        ),
    ] {
        assert_refused(&text, location, &DefinitionErrorKind::MissingKey);
    }
}

#[test]
fn a_standalone_source_other_than_the_project_capture_is_refused() {
    let text = FILL.replace(
        "standalone = \"project.capture\"",
        "standalone = \"invocation.x\"",
    );
    assert_refused(
        &text,
        "ritual.contract.input.source.standalone",
        &DefinitionErrorKind::InvalidStandaloneSource("invocation.x".to_owned()),
    );
}

#[test]
fn an_unreadable_alcove_source_is_refused_at_its_from() {
    let text = PARENT.replace("from = \"implement.work\"", "from = \"implement\"");
    let error = refused(&text);
    assert_eq!(error.location(), "ritual.alcove.build.input.source.from");
    assert!(matches!(
        error.kind(),
        DefinitionErrorKind::InvalidAlcoveSource(_)
    ));
}

#[test]
fn an_alcove_colliding_with_a_construct_is_refused() {
    let text = PARENT.replace("[ritual.alcove.build]", "[ritual.alcove.implement]");
    assert_refused(
        &text,
        "ritual.alcove.implement",
        &DefinitionErrorKind::DuplicateProducerName,
    );
    let reserved = PARENT.replace("[ritual.alcove.build]", "[ritual.alcove.project]");
    assert_refused(
        &reserved,
        "ritual.alcove.project",
        &DefinitionErrorKind::ReservedConsumerName(name("project")),
    );
}

#[test]
fn a_slash_in_any_name_of_a_composing_document_is_refused() {
    let cases = [
        (
            PARENT.replace("[ritual.alcove.build]", "[ritual.alcove.\"a/b\"]"),
            "ritual.alcove.a/b",
            "a/b",
        ),
        (
            PARENT.replace("[ritual.summon.implement]", "[ritual.summon.\"im/pl\"]"),
            "ritual.summon.im/pl",
            "im/pl",
        ),
        (
            format!("{PARENT}[ritual.runtime.\"r/t\"]\ncapabilities = []\n"),
            "ritual.runtime.r/t",
            "r/t",
        ),
        (
            format!(
                "{FILL}[ritual.group.\"g/h\"]\nmembers = [\"compile\"]\noutcomes.pass = {{ all = \"pass\" }}\n"
            ),
            "ritual.group.g/h",
            "g/h",
        ),
    ];
    for (text, location, offending) in cases {
        assert_refused(
            &text,
            location,
            &DefinitionErrorKind::SlashInComposingName(name(offending)),
        );
    }
}

#[test]
fn reserved_member_names_are_refused_in_contracts_and_alcoves() {
    for member in ["state", "iteration", "disposition"] {
        let text = PARENT.replace("output.artifacts", &format!("output.{member}"));
        assert_refused(
            &text,
            &format!("ritual.alcove.build.output.{member}"),
            &DefinitionErrorKind::ReservedConsumerSlot(name(member)),
        );
        let text = FILL.replace(
            "input.source = { kind",
            &format!("input.{member} = {{ kind"),
        );
        assert_refused(
            &text,
            &format!("ritual.contract.input.{member}"),
            &DefinitionErrorKind::ReservedConsumerSlot(name(member)),
        );
    }
}

#[test]
fn a_fill_claims_the_contract_producer_name() {
    let text =
        format!("{FILL}[ritual.summon.contract]\ncommand = [\"true\"]\nafter = [\"compile\"]\n");
    assert_refused(
        &text,
        "ritual.summon.contract",
        &DefinitionErrorKind::ReservedConsumerName(name("contract")),
    );
}

#[test]
fn a_conflict_error_renders_a_message_for_every_new_kind() {
    for kind in [
        DefinitionErrorKind::ConflictingComposition,
        DefinitionErrorKind::CompositionRequiresFills,
        DefinitionErrorKind::NonTreeContractInput(SlotKind::File),
        DefinitionErrorKind::CollectionContractOutput,
        DefinitionErrorKind::InvalidStandaloneSource("x.y".to_owned()),
        DefinitionErrorKind::InvalidAlcoveSource("bad".to_owned()),
        DefinitionErrorKind::SlashInComposingName(name("a/b")),
        DefinitionErrorKind::InvalidFill("bad".to_owned()),
    ] {
        assert_ne!(kind.to_string(), "");
    }
}

#[test]
fn the_plain_ritual_parser_refuses_composition_declarations() {
    let value: toml::Value = toml::from_str::<toml::Table>(PARENT)
        .map(toml::Value::Table)
        .unwrap();
    let error = crate::ConsumerRitual::from_authored(&value["ritual"], "ritual").unwrap_err();
    assert_eq!(error.kind(), &DefinitionErrorKind::CompositionRequiresFills);
}
