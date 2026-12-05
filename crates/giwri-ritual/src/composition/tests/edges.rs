//! The less travelled paths of each refusal: every reference role the
//! fill-local and parent checks see, each binding mismatch, and each part
//! of a refusal's rendering.

use super::*;

#[test]
fn a_refusal_of_any_layer_renders_its_message() {
    let unparsable = refused("not toml =", &[]);
    assert_ne!(unparsable.message(), "");
    let metadata = format!("{PARENT}[metadata]\nstarted_at = 2026-08-23T10:00:00Z\n");
    let normalization = refused(&metadata, &[("build", BUILD)]);
    assert!(
        code(&normalization).starts_with("normalization:"),
        "{normalization}"
    );
    assert_ne!(normalization.message(), "");
    let admission = refused(
        &BUILD.replace("entries = [\"compile\"]", "entries = [\"x\"]"),
        &[],
    );
    assert!(code(&admission).starts_with("admission:"), "{admission}");
    assert_ne!(admission.message(), "");
}

#[test]
fn a_fill_may_not_name_contract_as_a_producer_anywhere() {
    for (text, location) in [
        (
            BUILD.replace(
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { evidence-from = \"contract.source\", target = \"/e\", access = \"read\" }]",
            ),
            "ritual.summon.compile.input[1].evidence-from",
        ),
        (
            BUILD.replace(
                "[ritual.summon.compile]\ncommand = [\"make\"]\n",
                "[ritual.summon.compile]\ncommand = [\"make\"]\nwhen = { producer = \"contract\", outcome = \"x\" }\n",
            ),
            "ritual.summon.compile.when",
        ),
        (
            BUILD.replace(
                "[ritual.summon.compile]\ncommand = [\"make\"]\n",
                "[ritual.summon.compile]\ncommand = [\"make\"]\nwhen = { exhausted = \"contract\" }\n",
            ),
            "ritual.summon.compile.when",
        ),
    ] {
        assert_ne!(text, BUILD);
        assert_eq!(
            located(&refused(&text, &[])),
            ("invalid_contract".to_owned(), Component::Root, location.to_owned()),
            "{text}"
        );
    }
}

#[test]
fn a_parent_may_not_build_a_construct_from_an_alcove() {
    let grouped = format!(
        "{PARENT}[ritual.group.both]\nmembers = [\"build\", \"ship\"]\noutcomes.ok = {{ all = \"pass\" }}\n"
    );
    assert_eq!(
        code(&refused(&grouped, &[("build", BUILD)])),
        "invalid_alcove_reference"
    );
    // A construct of the parent's own nodes is kept as written.
    let own = format!(
        "{PARENT}[ritual.group.both]\nmembers = [\"implement\", \"ship\"]\noutcomes.ok = {{ all = \"pass\" }}\n"
    );
    let refusal = Composition::compose(&own, &fills(&[("build", BUILD)])).err();
    assert!(refusal.is_none_or(|refusal| code(&refusal) != "invalid_alcove_reference"));
    // A slashed name that names no Alcove is the parent's own spelling,
    // which the validator then finds undeclared.
    let elsewhere = PARENT.replace(
        "when = { producer = \"build\", outcome = \"pass\" }",
        "when = { producer = \"build\", outcome = \"pass\" }\nafter = [\"nowhere/x\"]",
    );
    assert!(code(&refused(&elsewhere, &[("build", BUILD)])).starts_with("admission:"));
}

#[test]
fn an_alcove_admission_may_not_reach_into_a_fill() {
    for admission in [
        "when = { producer = \"build/compile\", outcome = \"pass\" }\n",
        "after = [\"build/compile\"]\n",
    ] {
        let text = two_alcoves().replace(
            "[ritual.alcove.test]\nwhen = { producer = \"build\", outcome = \"pass\" }\n",
            &format!("[ritual.alcove.test]\n{admission}"),
        );
        assert_eq!(
            code(&refused(&text, &[("build", BUILD), ("test", TEST)])),
            "invalid_alcove_reference",
            "{admission}"
        );
    }
}

#[test]
fn an_alcove_input_may_not_reach_into_a_fill() {
    let text = two_alcoves().replace(
        "input.artifacts = { kind = \"tree\", from = \"build.artifacts\" }",
        "input.artifacts = { kind = \"tree\", from = \"build/compile.dist\" }",
    );
    let refusal = refused(&text, &[("build", BUILD), ("test", TEST)]);
    assert_eq!(
        located(&refusal),
        (
            "invalid_alcove_reference".to_owned(),
            Component::Root,
            "ritual.alcove.test.input.artifacts.from".to_owned()
        )
    );
}

#[test]
fn a_shape_mismatch_names_the_shapes() {
    let shaped = PARENT.replace(
        "output.log = { kind = \"file\" }",
        "output.log = { kind = \"json\", shape = { type = \"string\", max_bytes = 8 } }",
    );
    let refusal = refused(&shaped, &[("build", BUILD)]);
    assert_eq!(code(&refusal), "contract_mismatch");
    assert!(refusal.message().contains("shape"), "{refusal}");
}

#[test]
fn an_alcove_input_must_be_bound_to_a_tree() {
    let with_log = PARENT.replace(
        "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
        "slots.work = { path = \"/out/work\", kind = \"tree\" }\nslots.log = { path = \"/out/log\", kind = \"file\" }\n",
    );
    for source in [
        "implement.log",
        "implement.disposition",
        "nowhere.disposition",
    ] {
        let text = with_log.replace(
            "input.source = { kind = \"tree\", from = \"implement.work\" }",
            &format!("input.source = {{ kind = \"tree\", from = \"{source}\" }}"),
        );
        assert_eq!(
            code(&refused(&text, &[("build", BUILD)])),
            "alcove_binding_mismatch",
            "{source}"
        );
    }
}

#[test]
fn a_parent_summons_refusal_stays_in_the_parent() {
    let text = PARENT.replace(
        "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]",
        "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }, { from = \"implement.nope\", target = \"/in/n\", access = \"read\" }]",
    );
    let refusal = refused(&text, &[("build", BUILD)]);
    assert_eq!(refusal.component(), &Component::Root);
    assert!(
        refusal.location().starts_with("ritual.summon.ship"),
        "{refusal}"
    );
}
