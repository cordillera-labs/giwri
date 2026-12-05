//! A fill on its own is an ordinary Ritual (plan 1.7; review 2 N4).

use super::*;

#[test]
fn a_standalone_fill_reads_the_project_capture_and_keeps_its_entries() {
    let composition = composed(BUILD, &[]);
    assert_eq!(composition.mode(), CompositionMode::Standalone);
    let ritual = composition.ritual().ritual();
    assert_eq!(ritual.entries, vec![name("compile")]);
    assert_eq!(ritual.name, name("build"));
    assert!(ritual.summons.contains_key(&name("compile")));
    assert_eq!(
        format!(
            "{:?}",
            ritual.summons[&name("compile")].control.inputs[0].source
        ),
        format!(
            "{:?}",
            giwri_grammar::ConsumerInputSource::Semantic(
                giwri_grammar::AdmissionValuePath::parse("project.capture").unwrap()
            )
        )
    );
    assert_eq!(composition.component_of(&name("compile")), Component::Root);
    assert_ne!(
        composition.flattened_definition(),
        composition.root_identity().normalized_definition(),
        "the substituted Ritual is not the authored document"
    );
}

#[test]
fn a_standalone_capture_reading_root_must_be_an_entry() {
    let waiting = BUILD.replace("entries = [\"compile\"]", "entries = [\"tidy\"]")
        + "[ritual.summon.tidy]\ncommand = [\"true\"]\n";
    let refusal = refused(&waiting, &[]);
    assert_eq!(code(&refusal), "admission:InvalidEntry");
    assert_eq!(refusal.component(), &Component::Root);
}

#[test]
fn fill_local_rules_hold_standalone() {
    let cases = [
        (
            BUILD.replace("result = \"compile\"", "result = \"nothing\""),
            "invalid_contract",
            "ritual.contract.result",
        ),
        (
            BUILD.replace("from = \"compile.log\"", "from = \"compile.nothing\""),
            "invalid_contract",
            "ritual.contract.output.log.from",
        ),
        (
            BUILD.replace(
                "[ritual.summon.compile]\ncommand = [\"make\"]\n",
                "[ritual.summon.compile]\ncommand = [\"make\"]\nwhen = { value = \"contract.source.x\", eq = true }\n",
            ),
            "invalid_contract",
            "ritual.summon.compile.when",
        ),
        (
            BUILD.replace("access = \"read\" }]", "access = \"read\", optional = true }]"),
            "invalid_contract",
            "ritual.summon.compile.input[0].from",
        ),
        (
            BUILD.replace(
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { from = \"project.capture\", target = \"/all/\", access = \"read\" }]",
            ),
            "read_beyond_contract",
            "ritual.summon.compile.input[1].from",
        ),
    ];
    for (text, expected, location) in cases {
        assert_eq!(
            located(&refused(&text, &[])),
            (expected.to_owned(), Component::Root, location.to_owned()),
            "{text}"
        );
    }
}

#[test]
fn a_standalone_fill_with_fills_names_no_alcove() {
    assert_eq!(code(&refused(BUILD, &[("x", BUILD)])), "unknown_alcove");
}
