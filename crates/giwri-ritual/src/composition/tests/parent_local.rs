//! Recording a shared parent where no fill is bound (plan §5, review 2 N6,
//! review 3 N10): the parent-local checks, with each Alcove standing in as
//! an abstract producer of its contract.

use super::*;

fn checked(text: &str) -> Result<crate::DocumentIdentity, CompositionRefusal> {
    Composition::check_parent(text)
}

#[test]
fn a_parent_passes_its_parent_local_checks_without_a_fill() {
    let references = PARENT.replace(
        "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
        concat!(
            "after = [\"build\"]\n",
            "input = [\n",
            "  { from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" },\n",
            "  { from = \"build.disposition\", target = \"/in/build.json\", access = \"read\" },\n",
            "]\n",
            "[ritual.summon.retry]\ncommand = [\"true\"]\n",
            "when = { producer = \"build\", outcome = \"fail\" }\n",
        ),
    ) + "[ritual.acknowledge]\nbuild = { unhandled_failure = [\"execution_failed\"] }\n";
    let identity = checked(&references).unwrap_or_else(|refusal| panic!("{refusal}"));
    let (expected, _) = crate::DocumentIdentity::compute(&references).unwrap();
    assert_eq!(identity, expected);
    let two = two_alcoves();
    checked(&two).unwrap_or_else(|refusal| panic!("{refusal}"));
}

#[test]
fn a_root_that_declares_no_alcove_is_composed_as_it_stands() {
    assert_eq!(
        checked(BUILD).unwrap(),
        crate::DocumentIdentity::compute(BUILD).unwrap().0
    );
    assert_eq!(
        code(&checked(&BUILD.replace("result = \"compile\"", "result = \"x\"")).unwrap_err()),
        "invalid_contract"
    );
}

#[test]
fn parent_local_errors_are_refused_without_a_fill() {
    let cases = [
        (
            PARENT.replace("from = \"build.artifacts\"", "from = \"build.state.x\""),
            "invalid_alcove_reference",
            "ritual.summon.ship.input[0].from",
        ),
        (
            PARENT.replace("from = \"build.artifacts\"", "from = \"build.nope\""),
            "invalid_alcove_reference",
            "ritual.summon.ship.input[0].from",
        ),
        (
            PARENT
                .replace("from = \"implement.work\" }", "from = \"invocation.tree\" }")
                .replace(
                    "[ritual.runtime.agent]",
                    "[ritual.argument.tree]\nkind = \"json\"\ndefault = \"x\"\n[ritual.runtime.agent]",
                ),
            "alcove_binding_mismatch",
            "ritual.alcove.build.input.source",
        ),
        (
            format!("{PARENT}[ritual.acknowledge]\nbuild = {{ unhandled_outcome = [\"nope\"] }}\n"),
            "invalid_alcove_reference",
            "ritual.acknowledge.build.unhandled_outcome",
        ),
    ];
    for (text, expected, location) in cases {
        let refusal = checked(&text).unwrap_err();
        assert_eq!(
            located(&refusal),
            (expected.to_owned(), Component::Root, location.to_owned()),
            "{refusal}"
        );
    }
}

#[test]
fn routing_on_an_outcome_outside_the_contract_is_refused() {
    let text = PARENT.replace(
        "when = { producer = \"build\", outcome = \"pass\" }",
        "when = { producer = \"build\", outcome = \"nope\" }",
    );
    let refusal = checked(&text).unwrap_err();
    assert!(code(&refusal).starts_with("admission:"), "{refusal}");
    assert_eq!(refusal.component(), &Component::Root);
}

#[test]
fn an_alcove_admission_naming_nothing_is_located_at_the_alcove() {
    let text = PARENT.replace(
        "[ritual.alcove.build]\n",
        "[ritual.alcove.build]\nafter = [\"nowhere\"]\n",
    );
    let refusal = checked(&text).unwrap_err();
    assert_eq!(refusal.component(), &Component::Root);
    assert!(
        refusal.location() == "ritual" || refusal.location().starts_with("ritual.alcove.build"),
        "{refusal}"
    );
}

#[test]
fn a_stand_in_refusal_is_located_at_its_alcove() {
    let text = PARENT.replace(
        "[ritual.alcove.build]\n",
        "[ritual.alcove.build]\nwhen = { producer = \"implement\", outcome = \"nope\" }\n",
    );
    let refusal = checked(&text).unwrap_err();
    assert_eq!(refusal.component(), &Component::Root);
    assert!(
        refusal.location().starts_with("ritual.alcove.build"),
        "{refusal}"
    );
}

#[test]
fn a_parent_unparsable_or_with_no_runtime_is_refused_in_the_root() {
    let unparsable = PARENT.replace("[ritual]", "[ritual]\ncolour = 1");
    assert!(code(&checked(&unparsable).unwrap_err()).starts_with("definition:"));
    let runtimeless = PARENT
        .replace("default-runtime = \"agent\"\n", "")
        .replace("[ritual.runtime.agent]\ncapabilities = []\n", "")
        .replace(
            "[ritual.summon.implement]\ncommand = [\"true\"]\n",
            "[ritual.summon.implement]\ncapture = { source = \"src/\" }\nslots.work = { kind = \"tree\" }\n",
        )
        .replace(
            "binding = [{ kind = \"create\", path = \"/out/\" }]\nslots.work = { path = \"/out/work\", kind = \"tree\" }\n",
            "",
        )
        .replace(
            "[ritual.summon.ship]\ncommand = [\"true\"]\n",
            "[ritual.summon.ship]\npublish = { from = \"build.artifacts\", destination = \"out/\" }\n",
        )
        .replace(
            "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
            "",
        );
    checked(&runtimeless).unwrap_or_else(|refusal| panic!("{refusal}"));
}
