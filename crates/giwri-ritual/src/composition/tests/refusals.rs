//! Every composition refusal, located in the file whose text is wrong
//! (plan 1.5).

use super::*;

fn root(location: &str) -> (Component, String) {
    (Component::Root, location.to_owned())
}

fn fill(alcove: &str, location: &str) -> (Component, String) {
    (Component::Fill(name(alcove)), location.to_owned())
}

fn assert_refusal(refusal: &CompositionRefusal, code: &str, at: (Component, String)) {
    assert_eq!(located(refusal), (code.to_owned(), at.0, at.1), "{refusal}");
}

#[test]
fn an_alcove_without_a_fill_is_missing_in_the_parent() {
    let refusal = refused(PARENT, &[]);
    assert_refusal(&refusal, "missing_fill", root("ritual.alcove.build"));
    assert!(refusal.message().contains("'build'"));
}

#[test]
fn a_fill_naming_no_alcove_is_unknown() {
    let refusal = refused(PARENT, &[("build", BUILD), ("lint", BUILD)]);
    assert_refusal(&refusal, "unknown_alcove", root("ritual.alcove"));
    assert!(refusal.message().contains("'lint'"));
    let plain = plain_root();
    let refusal = refused(&plain, &[("lint", BUILD)]);
    assert_refusal(&refusal, "unknown_alcove", root("ritual.alcove"));
}

fn plain_root() -> String {
    concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n",
        "[ritual.runtime.local]\ncapabilities = []\n",
        "[ritual.summon.a]\ncommand = [\"true\"]\n",
    )
    .to_owned()
}

#[test]
fn a_contract_that_differs_from_its_alcove_is_refused_in_the_fill() {
    let kind = BUILD.replace(
        "output.log = { kind = \"file\", from = \"compile.log\" }",
        "output.log = { kind = \"tree\", from = \"compile.dist\" }",
    );
    assert_refusal(
        &refused(PARENT, &[("build", &kind)]),
        "contract_mismatch",
        fill("build", "ritual.contract.output.log"),
    );
    let added = BUILD.replace(
        "result = \"compile\"\n",
        "result = \"compile\"\noutput.extra = { kind = \"file\", from = \"compile.log\" }\n",
    );
    assert_refusal(
        &refused(PARENT, &[("build", &added)]),
        "contract_mismatch",
        fill("build", "ritual.contract.output.extra"),
    );
    let relabelled = BUILD
        .replace(
            "outcomes = [\"pass\", \"fail\"]",
            "outcomes = [\"pass\", \"broken\"]",
        )
        .replace(
            "outcomes.fail = { exit = 1 }",
            "outcomes.broken = { exit = 1 }",
        )
        .replace(
            "unhandled_outcome = [\"fail\"]",
            "unhandled_outcome = [\"broken\"]",
        );
    assert_refusal(
        &refused(PARENT, &[("build", &relabelled)]),
        "contract_mismatch",
        fill("build", "ritual.contract.outcomes"),
    );
    let parent = PARENT.replace(
        "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
        "input.source = { kind = \"tree\", from = \"implement.work\" }\ninput.extra = { kind = \"tree\", from = \"implement.work\" }\n",
    );
    assert_refusal(
        &refused(&parent, &[("build", BUILD)]),
        "contract_mismatch",
        fill("build", "ritual.contract.input.extra"),
    );
}

#[test]
fn a_fill_that_restates_no_contract_is_a_mismatch() {
    let uncontracted = &BUILD[..BUILD.find("[ritual.contract]").unwrap()]
        .replace("contract.source", "compile.log");
    let refusal = refused(PARENT, &[("build", uncontracted)]);
    assert_eq!(
        (code(&refusal), refusal.component().clone()),
        (
            "contract_mismatch".to_owned(),
            Component::Fill(name("build"))
        )
    );
}

#[test]
fn an_alcove_input_bound_to_a_non_tree_source_is_refused_in_the_parent() {
    let disposition = PARENT.replace(
        "from = \"implement.work\" }",
        "from = \"implement.disposition\" }",
    );
    assert_refusal(
        &refused(&disposition, &[("build", BUILD)]),
        "alcove_binding_mismatch",
        root("ritual.alcove.build.input.source"),
    );
    let invocation = PARENT
        .replace(
            "from = \"implement.work\" }",
            "from = \"invocation.tree\" }",
        )
        .replace(
            "[ritual.runtime.agent]",
            "[ritual.argument.tree]\nkind = \"json\"\ndefault = \"x\"\n[ritual.runtime.agent]",
        );
    assert_refusal(
        &refused(&invocation, &[("build", BUILD)]),
        "alcove_binding_mismatch",
        root("ritual.alcove.build.input.source"),
    );
}

#[test]
fn contract_uses_outside_an_input_from_are_invalid_in_the_fill() {
    let cases = [
        (
            BUILD.replace("from = \"contract.source\"", "from = \"contract.nothing\""),
            "ritual.summon.compile.input[0].from",
        ),
        (
            BUILD.replace("result = \"compile\"", "result = \"nothing\""),
            "ritual.contract.result",
        ),
        (
            BUILD.replace("from = \"compile.log\"", "from = \"compile.nothing\""),
            "ritual.contract.output.log.from",
        ),
        (
            BUILD.replace("from = \"compile.log\"", "from = \"compile.dist\""),
            "ritual.contract.output.log.from",
        ),
        (
            BUILD.replace(
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { evidence-from = \"contract.source\", target = \"/e\", access = \"read\" }]",
            ),
            "ritual.summon.compile.input[1].evidence-from",
        ),
        (
            format!(
                "{BUILD}[ritual.summon.push]\npublish = {{ from = \"contract.source\", destination = \"out/\" }}\n"
            ),
            "ritual.summon.push.publish.from",
        ),
        (
            BUILD.replace("from = \"contract.source\"", "from = \"contract.disposition\""),
            "ritual.summon.compile.input[0].from",
        ),
        (
            BUILD.replace("from = \"contract.source\"", "from = \"contract.state.x\""),
            "ritual.summon.compile.input[0].from",
        ),
        (
            BUILD.replace(
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
                "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { from = \"contract.iteration.number\", env = \"N\" }]",
            ),
            "ritual.summon.compile.input[1].from",
        ),
        (
            BUILD.replace(
                "access = \"read\" }]",
                "access = \"read\", optional = true }]",
            ),
            "ritual.summon.compile.input[0].from",
        ),
        (
            BUILD.replace(
                "[ritual.summon.compile]\ncommand = [\"make\"]\n",
                "[ritual.summon.compile]\ncommand = [\"make\"]\nwhen = { value = \"contract.source.x\", eq = true }\n",
            ),
            "ritual.summon.compile.when",
        ),
    ];
    for (text, location) in cases {
        assert_refusal(
            &refused(PARENT, &[("build", &text)]),
            "invalid_contract",
            fill("build", location),
        );
    }
}

#[test]
fn a_result_whose_labels_differ_from_the_contract_is_invalid() {
    let unlabelled = format!(
        "{}{}",
        BUILD.replace("result = \"compile\"", "result = \"tidy\""),
        "[ritual.summon.tidy]\ncommand = [\"true\"]\nafter = [\"compile\"]\n",
    );
    assert_refusal(
        &refused(PARENT, &[("build", &unlabelled)]),
        "invalid_contract",
        fill("build", "ritual.contract.result"),
    );
}

#[test]
fn parent_reaches_into_an_alcove_are_refused_in_the_parent() {
    let cases = [
        (
            PARENT.replace(
                "when = { producer = \"build\", outcome = \"pass\" }",
                "when = { exhausted = \"build\" }",
            ),
            "ritual.summon.ship.when",
        ),
        (
            PARENT.replace("from = \"build.artifacts\"", "from = \"build.state.x\""),
            "ritual.summon.ship.input[0].from",
        ),
        (
            PARENT.replace(
                "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]",
                "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }, { from = \"build.iteration.number\", env = \"N\" }]",
            ),
            "ritual.summon.ship.input[1].from",
        ),
        (
            PARENT.replace("from = \"build.artifacts\"", "from = \"build/compile.log\""),
            "ritual.summon.ship.input[0].from",
        ),
        (
            PARENT.replace("from = \"build.artifacts\"", "from = \"build.nope\""),
            "ritual.summon.ship.input[0].from",
        ),
    ];
    for (text, location) in cases {
        assert_refusal(
            &refused(&text, &[("build", BUILD)]),
            "invalid_alcove_reference",
            root(location),
        );
    }
}

#[test]
fn a_fill_reading_beyond_its_contract_is_refused_in_the_fill() {
    let invocation = BUILD
        .replace(
            "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
            "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { from = \"invocation.x\", env = \"X\" }]",
        );
    assert_refusal(
        &refused(PARENT, &[("build", &invocation)]),
        "read_beyond_contract",
        fill("build", "ritual.summon.compile.input[1].from"),
    );
    let capture = BUILD.replace(
        "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]",
        "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }, { from = \"project.capture\", target = \"/all/\", access = \"read\" }]",
    );
    assert_refusal(
        &refused(PARENT, &[("build", &capture)]),
        "read_beyond_contract",
        fill("build", "ritual.summon.compile.input[1].from"),
    );
}

#[test]
fn a_fill_naming_a_parent_producer_is_unknown_in_the_fill() {
    let reaching = BUILD.replace(
        "[ritual.summon.compile]\ncommand = [\"make\"]\n",
        "[ritual.summon.compile]\ncommand = [\"make\"]\nafter = [\"implement\"]\n",
    );
    let refusal = refused(PARENT, &[("build", &reaching)]);
    assert_eq!(
        (code(&refusal), refusal.component().clone()),
        (
            "admission:UnknownProducer".to_owned(),
            Component::Fill(name("build"))
        ),
        "{refusal}"
    );
}

#[test]
fn an_entry_left_waiting_for_nothing_is_an_unanchored_imported_summon() {
    let capturing = BUILD.replace(
        "entries = [\"compile\"]",
        "entries = [\"compile\", \"snap\"]",
    ) + "[ritual.summon.snap]\ncapture = { source = \"src/\" }\nslots.tree = { kind = \"tree\" }\n";
    assert_refusal(
        &refused(PARENT, &[("build", &capturing)]),
        "unanchored_imported_summon",
        fill("build", "ritual.summon.snap"),
    );
    let captured = PARENT.replace(
        "from = \"implement.work\" }",
        "from = \"project.capture\" }",
    );
    assert_refusal(
        &refused(&captured, &[("build", BUILD)]),
        "unanchored_imported_summon",
        fill("build", "ritual.summon.compile"),
    );
}

#[test]
fn unsupported_fill_shapes_are_refused() {
    let nested = format!("{PARENT}[ritual.alcove.inner]\noutcomes = []\n");
    let arguments = BUILD.replace(
        "[ritual.runtime.busybox]",
        "[ritual.argument.n]\nkind = \"json\"\ndefault = 1\n[ritual.runtime.busybox]",
    );
    let overlay = format!(
        "{BUILD}[fault_overlay]\nroot_seed = \"b\"\nderivation = \"giwri-fault-prng-v1\"\n"
    );
    let metadata = format!("{BUILD}[metadata]\nowner = \"x\"\n");
    for (text, location) in [
        (nested.as_str(), "ritual.alcove"),
        (arguments.as_str(), "ritual.argument"),
        (overlay.as_str(), "fault_overlay"),
        (metadata.as_str(), "metadata"),
    ] {
        assert_refusal(
            &refused(PARENT, &[("build", text)]),
            "unsupported_composition",
            fill("build", location),
        );
    }
}

#[test]
fn a_fill_invalid_on_its_own_is_refused_with_its_own_code() {
    let defaultless = BUILD.replace("default-runtime = \"busybox\"\n", "");
    let refusal = refused(PARENT, &[("build", &defaultless)]);
    assert_eq!(
        located(&refusal),
        (
            "admission:UnselectedRuntime".to_owned(),
            Component::Fill(name("build")),
            "ritual.summon.compile".to_owned()
        ),
        "the parent's default must not leak in: {refusal}"
    );
    let unparsable = BUILD.replace("[ritual]", "[ritual]\ncolour = 1");
    let refusal = refused(PARENT, &[("build", &unparsable)]);
    assert_eq!(
        (
            code(&refusal).starts_with("definition:"),
            refusal.component()
        ),
        (true, &Component::Fill(name("build")))
    );
}

#[test]
fn a_validator_refusal_inside_a_fill_is_located_in_the_fill() {
    let rebound = format!(
        "{BUILD}[ritual.summon.tidy]\ncommand = [\"true\"]\nafter = [\"compile\"]\nruntime = \"nowhere\"\n"
    );
    let refusal = refused(PARENT, &[("build", &rebound)]);
    assert_eq!(refusal.component(), &Component::Fill(name("build")));
    assert!(
        refusal.location().starts_with("ritual.summon.tidy"),
        "{refusal}"
    );
    assert!(!refusal.location().contains("build/"));
}

#[test]
fn a_parent_refusal_stays_in_the_parent() {
    let broken = PARENT.replace("entries = [\"implement\"]", "entries = [\"nothing\"]");
    assert_refusal(
        &refused(&broken, &[("build", BUILD)]),
        "admission:InvalidEntry",
        root("ritual.entries"),
    );
    let unparsable = PARENT.replace("[ritual]", "[ritual]\ncolour = 1");
    assert_eq!(refused(&unparsable, &[]).component(), &Component::Root);
}
