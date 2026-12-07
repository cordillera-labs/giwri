//! Flattening a parent and its fills into one Ritual (plan 1.4).

use super::*;
use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValuePath, ConsumerInputSource, ReportKind,
    ReportQualifier,
};

fn source(ritual: &ConsumerRitual, summon: &str, input: usize) -> String {
    match &ritual.summons[&name(summon)].control.inputs[input].source {
        ConsumerInputSource::Semantic(path) => path.to_string(),
        ConsumerInputSource::Evidence(slot) => format!("evidence {slot}"),
    }
}

#[test]
fn fill_constructs_and_runtimes_are_namespaced_under_their_alcove() {
    let ritual = flattened(PARENT, &[("build", BUILD)]);
    assert_eq!(
        ritual.summons.keys().map(Name::as_str).collect::<Vec<_>>(),
        ["build/compile", "implement", "ship"]
    );
    assert_eq!(
        ritual.runtimes.keys().map(Name::as_str).collect::<Vec<_>>(),
        ["agent", "build/busybox"]
    );
    assert_eq!(ritual.name, name("sdlc"));
    assert_eq!(ritual.entries, vec![name("implement")]);
    assert_eq!(ritual.default_runtime, Some(name("agent")));
}

#[test]
fn a_fill_command_summon_selects_its_own_default_runtime_explicitly() {
    let ritual = flattened(PARENT, &[("build", BUILD)]);
    let compile = &ritual.summons[&name("build/compile")];
    assert_eq!(compile.runtime, Some(name("build/busybox")));
    assert_eq!(compile.diagnostic_capture, Some(DiagnosticCapture::Retain));
    let declared = BUILD.replace(
        "[ritual.summon.compile]\ncommand = [\"make\"]\n",
        "[ritual.runtime.other]\ncapabilities = []\n[ritual.summon.compile]\ncommand = [\"make\"]\nruntime = \"other\"\n",
    );
    let ritual = flattened(PARENT, &[("build", &declared)]);
    assert_eq!(
        ritual.summons[&name("build/compile")].runtime,
        Some(name("build/other"))
    );
}

/// A fill whose Capture Summon is an entry: anchored by the Alcove's `after`.
fn capturing() -> String {
    BUILD.replace(
        "entries = [\"compile\"]",
        "entries = [\"compile\", \"snap\"]",
    ) + "[ritual.summon.snap]\ncapture = { source = \"src/\" }\nslots.tree = { kind = \"tree\" }\n"
}

#[test]
fn a_boundary_summon_receives_neither_default() {
    let parent = PARENT.replace(
        "[ritual.alcove.build]\n",
        "[ritual.alcove.build]\nafter = [\"implement\"]\n",
    );
    let ritual = flattened(&parent, &[("build", &capturing())]);
    let snap = &ritual.summons[&name("build/snap")];
    assert!(snap.boundary.is_some());
    assert_eq!((&snap.runtime, &snap.diagnostic_capture), (&None, &None));
    assert_eq!(snap.control.after, vec![name("implement")]);
    assert_eq!(
        ritual.summons[&name("build/compile")].control.after,
        vec![name("implement")]
    );
}

#[test]
fn a_capture_entry_is_anchored_by_the_alcove_when() {
    let parent = PARENT.replace(
        "[ritual.alcove.build]\n",
        "[ritual.alcove.build]\nwhen = { producer = \"implement\", disposition = \"resolved\" }\n",
    );
    let ritual = flattened(&parent, &[("build", &capturing())]);
    let snap = &ritual.summons[&name("build/snap")];
    assert_eq!(
        snap.control.when,
        Some(AdmissionPredicate::Atom(AdmissionAtom::Disposition {
            producer: name("implement"),
            disposition: giwri_grammar::Disposition::Resolved,
            detail: None,
            attempt: None,
        }))
    );
    assert_eq!(snap.control.after, Vec::<Name>::new());
}

#[test]
fn a_fill_declared_diagnostic_capture_is_pushed_down() {
    let declared = BUILD.replace(
        "default-runtime = \"busybox\"\n",
        "default-runtime = \"busybox\"\ndiagnostic_capture = \"discard\"\n",
    );
    let ritual = flattened(PARENT, &[("build", &declared)]);
    assert_eq!(
        ritual.summons[&name("build/compile")].diagnostic_capture,
        Some(DiagnosticCapture::Discard)
    );
}

#[test]
fn the_parent_diagnostic_capture_never_reaches_a_fill() {
    let parent = PARENT.replace(
        "default-runtime = \"agent\"\n",
        "default-runtime = \"agent\"\ndiagnostic_capture = \"discard\"\n",
    );
    let ritual = flattened(&parent, &[("build", BUILD)]);
    assert_eq!(
        ritual.summons[&name("build/compile")].diagnostic_capture,
        Some(DiagnosticCapture::Retain),
        "the fill's own derived default, not the parent's value"
    );
    assert_eq!(ritual.diagnostic_capture, Some(DiagnosticCapture::Discard));
}

#[test]
fn a_secret_bearing_fill_runtime_keeps_discarding_under_a_retaining_fill() {
    let secret = BUILD
        .replace(
            "default-runtime = \"busybox\"\n",
            "default-runtime = \"busybox\"\ndiagnostic_capture = \"retain\"\n",
        )
        .replace(
            "[ritual.runtime.busybox]\ncapabilities = []\n",
            "[ritual.runtime.busybox]\ncapabilities = []\nsecrets = [{ ref = \"token\", env = \"TOKEN\" }]\n",
        );
    let ritual = flattened(PARENT, &[("build", &secret)]);
    assert_eq!(
        ritual.summons[&name("build/compile")].diagnostic_capture,
        Some(DiagnosticCapture::Discard),
        "standalone it discards, so composed it must too"
    );
}

#[test]
fn parent_references_to_an_alcove_are_aliased_to_the_fill() {
    let parent = format!(
        "{}{}",
        PARENT.replace(
            "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
            "after = [\"build\"]\ninput = [\n  { from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" },\n  { from = \"build.disposition\", target = \"/in/build.json\", access = \"read\" },\n]\n",
        ),
        "[ritual.acknowledge]\nbuild = { unhandled_failure = [\"execution_failed\"] }\n",
    );
    let ritual = flattened(&parent, &[("build", BUILD)]);
    let ship = &ritual.summons[&name("ship")];
    assert_eq!(source(&ritual, "ship", 0), "build/compile.dist");
    assert_eq!(source(&ritual, "ship", 1), "build/compile.disposition");
    assert_eq!(ship.control.after, vec![name("build/compile")]);
    assert_eq!(
        ship.control.when,
        Some(AdmissionPredicate::Atom(AdmissionAtom::Outcome {
            producer: name("build/compile"),
            outcome: name("pass"),
        }))
    );
    assert_eq!(
        ritual.acknowledge[&name("build/compile")][&ReportKind::UnhandledFailure],
        [ReportQualifier::Named("execution_failed".to_owned())].into()
    );
}

#[test]
fn a_contract_input_is_substituted_with_its_bound_source() {
    let ritual = flattened(PARENT, &[("build", BUILD)]);
    assert_eq!(source(&ritual, "build/compile", 0), "implement.work");
}

#[test]
fn a_contract_input_bound_to_another_alcoves_output_reads_that_fill() {
    let ritual = flattened(&two_alcoves(), &[("build", BUILD), ("test", TEST)]);
    assert_eq!(source(&ritual, "test/unit", 0), "build/compile.dist");
    assert_eq!(
        ritual.summons[&name("test/unit")].control.when,
        Some(AdmissionPredicate::Atom(AdmissionAtom::Outcome {
            producer: name("build/compile"),
            outcome: name("pass"),
        }))
    );
}

/// A fill with a second entry that reads nothing, and a non-entry.
///
/// An entry whose only fill dependency is an optional read cannot exist: in a
/// fill, which has no loops, such a read of a producer outside the reader's
/// causal history is refused as undeliverable. So the pushed-down admission
/// reaching every entry is what anchors one that reads no contract input.
const FANNED: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"fan\"\nentries = [\"a\", \"b\"]\ndefault-runtime = \"busybox\"\n",
    "[ritual.runtime.busybox]\ncapabilities = []\n",
    "[ritual.summon.a]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]\n",
    "slots.log = { stream = \"stderr\", kind = \"file\" }\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.summon.b]\ncommand = [\"true\"]\n",
    "[ritual.summon.c]\ncommand = [\"true\"]\n",
    "input = [{ from = \"a.log\", target = \"/log\", access = \"read\" }]\n",
    "[ritual.contract]\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.log = { kind = \"file\", from = \"a.log\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "result = \"a\"\n",
);

#[test]
fn the_alcove_admission_is_pushed_down_onto_exactly_the_fill_entries() {
    let parent = PARENT
        .replace(
            "[ritual.alcove.build]\n",
            "[ritual.alcove.build]\nwhen = { producer = \"implement\", disposition = \"resolved\" }\nafter = [\"implement\"]\n",
        )
        .replace("output.artifacts = { kind = \"tree\" }\n", "")
        .replace(
            "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
            "",
        );
    let ritual = flattened(&parent, &[("build", FANNED)]);
    for entry in ["build/a", "build/b"] {
        let control = &ritual.summons[&name(entry)].control;
        assert!(control.when.is_some(), "{entry}");
        assert_eq!(control.after, vec![name("implement")], "{entry}");
    }
    let c = &ritual.summons[&name("build/c")].control;
    assert!(c.when.is_none());
    assert_eq!(c.after, Vec::<Name>::new());
    assert_eq!(source(&ritual, "build/c", 0), "build/a.log");
}

#[test]
fn an_alcove_when_is_conjoined_onto_an_entry_that_has_its_own() {
    let guarded = FANNED.replace(
        "[ritual.summon.b]\ncommand = [\"true\"]\n",
        "[ritual.summon.b]\ncommand = [\"true\"]\nwhen = { producer = \"a\", disposition = \"resolved\" }\n",
    ).replace("entries = [\"a\", \"b\"]", "entries = [\"a\"]");
    let parent = PARENT
        .replace(
            "[ritual.alcove.build]\n",
            "[ritual.alcove.build]\nwhen = { producer = \"implement\", disposition = \"resolved\" }\n",
        )
        .replace("output.artifacts = { kind = \"tree\" }\n", "")
        .replace(
            "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
            "",
        );
    let ritual = flattened(&parent, &[("build", &guarded)]);
    assert!(matches!(
        ritual.summons[&name("build/a")].control.when,
        Some(AdmissionPredicate::Atom(_))
    ));
    assert!(
        ritual.summons[&name("build/b")].control.when.is_some(),
        "a non-entry keeps its own guard and receives nothing"
    );
    assert!(matches!(
        ritual.summons[&name("build/b")].control.when,
        Some(AdmissionPredicate::Atom(AdmissionAtom::Disposition { .. }))
    ));
}

#[test]
fn a_tree_state_source_may_be_bound_to_a_contract_input() {
    let parent = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"loop\"\nentries = [\"implement\"]\ndefault-runtime = \"agent\"\n",
        "[ritual.runtime.agent]\ncapabilities = []\n",
        "[ritual.argument.rounds]\nkind = \"json\"\nshape = { type = \"integer\", min = 1, max = 3 }\ndefault = 2\n",
        "[ritual.summon.implement]\ncommand = [\"true\"]\n",
        "max_visits = { from = \"invocation.rounds\" }\n",
        "again = { producer = \"build\", outcome = \"fail\" }\n",
        "state.work = { kind = \"tree\", initial = \"project.capture\", previous = \"implement.work\" }\n",
        "input = [{ from = \"implement.state.work\", target = \"/in/work\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
        "[ritual.alcove.build]\n",
        "after = [\"implement\"]\n",
        "input.source = { kind = \"tree\", from = \"implement.state.work\" }\n",
        "output.artifacts = { kind = \"tree\" }\n",
        "output.log = { kind = \"file\" }\n",
        "outcomes = [\"pass\", \"fail\"]\n",
    );
    let ritual = flattened(parent, &[("build", BUILD)]);
    assert_eq!(source(&ritual, "build/compile", 0), "implement.state.work");
}

#[test]
fn two_alcoves_filled_by_one_text_are_disjoint_node_sets() {
    let parent = format!(
        "{PARENT}{}",
        concat!(
            "[ritual.alcove.rebuild]\n",
            "after = [\"ship\"]\n",
            "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
            "output.artifacts = { kind = \"tree\" }\n",
            "output.log = { kind = \"file\" }\n",
            "outcomes = [\"pass\", \"fail\"]\n",
        )
    );
    let composition = composed(&parent, &[("build", BUILD), ("rebuild", BUILD)]);
    let ritual = composition.ritual().ritual();
    assert!(ritual.summons.contains_key(&name("build/compile")));
    assert!(ritual.summons.contains_key(&name("rebuild/compile")));
    assert_eq!(
        composition.component_of(&name("rebuild/compile")),
        Component::Fill(name("rebuild"))
    );
}

/// A fill whose fail-fast group is its result, and whose summary reads a
/// member's report optionally: a timing-dependent read it acknowledges.
pub(in crate::composition::tests) const SHARDED: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"shards\"\nentries = [\"unit\", \"e2e\"]\ndefault-runtime = \"busybox\"\n",
    "[ritual.runtime.busybox]\ncapabilities = []\n",
    "[ritual.summon.unit]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.summon.e2e]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.group.shards]\nmembers = [\"unit\", \"e2e\"]\n",
    "fail-fast = { stop-on = [\"fail\", { disposition = [\"execution_failed\", \"contract_failed\"] }] }\n",
    "outcomes.pass = { all = \"pass\" }\noutcomes.fail = \"stopped\"\n",
    "[ritual.summon.summary]\ncommand = [\"true\"]\nafter = [\"shards\"]\n",
    "input = [{ from = \"unit.report\", target = \"/unit.txt\", access = \"read\", optional = true }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/summary.txt\", kind = \"file\" }\n",
    "[ritual.contract]\n",
    "input.artifacts = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.report = { kind = \"file\", from = \"unit.report\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "result = \"shards\"\n",
    "[ritual.acknowledge]\n",
    "summary = { timing_dependent_input = [\"unit.report\"] }\n",
);

#[test]
fn a_timing_qualifier_is_rewritten_with_the_reference_it_names() {
    let ritual = flattened(&two_alcoves(), &[("build", BUILD), ("test", SHARDED)]);
    assert!(ritual.groups.contains_key(&name("test/shards")));
    assert_eq!(
        ritual.groups[&name("test/shards")].members,
        [name("test/e2e"), name("test/unit")].into()
    );
    assert_eq!(
        ritual.acknowledge[&name("test/summary")][&ReportKind::TimingDependentInput],
        [ReportQualifier::Named("test/unit.report".to_owned())].into()
    );
}

#[test]
fn the_flattened_ritual_validates_as_one_graph() {
    let composition = composed(&two_alcoves(), &[("build", BUILD), ("test", TEST)]);
    assert!(
        composition
            .ritual()
            .topology()
            .nodes
            .iter()
            .any(|node| node.id == "test/unit")
    );
}

#[test]
fn the_visitor_namespaces_every_construct_kind_and_reference() {
    let fill = ConsumerRitualDocument::parse(concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"f\"\nentries = [\"s\"]\n",
        "[ritual.summon.s]\ncommand = [\"true\"]\nstdin = { from = \"contract.source\" }\n",
        "max_visits = { from = \"invocation.n\" }\n",
        "again = { all = [{ producer = \"g\", outcome = \"x\" }, { value = \"s.v.ok\", eq = true }, { exhausted = \"s\" }] }\n",
        "state.t = { kind = \"tree\", initial = \"contract.source\", previous = \"s.out\" }\n",
        "input = [{ evidence-from = \"s.out\", target = \"/e\", access = \"read\" }, { from = \"s.iteration.number\", env = \"N\", when = { producer = \"s\", disposition = \"resolved\" } }]\n",
        "[ritual.expansion.e]\ntemplate = \"s\"\ncollection = \"s.items\"\nkey = \"k\"\n",
        "[ritual.gather.g]\nexpansion = \"e\"\nmember-slot = \"out\"\nslots.population = { kind = \"collection\" }\n",
        "[ritual.group.h]\nmembers = [\"s\"]\noutcomes.x = { all = \"x\" }\n",
        "[ritual.summon.p]\npublish = { from = \"s.out\", destination = \"out/\" }\n",
        "[ritual.contract]\noutcomes = []\nresult = \"s\"\n",
        "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
        "[ritual.acknowledge]\ns = { side_branch_per_visit = true, timing_dependent_input = [\"s.out\", \"not a path\"] }\n",
    ))
    .unwrap();
    let source = AdmissionValuePath::parse("implement.work").unwrap();
    let renamed = rename::namespaced_fill(
        &name("a"),
        fill.ritual(),
        &BTreeMap::from([(name("source"), source.clone())]),
    );
    let s = &renamed.summons[&name("a/s")];
    assert_eq!(s.control.stdin.as_ref().unwrap().source, source);
    assert_eq!(s.control.state[&name("t")].initial, source);
    assert_eq!(s.control.state[&name("t")].previous.to_string(), "a/s.out");
    let rendered = format!("{:?}", s.control.again);
    for spelled in ["\"a/g\"", "\"a/s\"", "a/s"] {
        assert!(rendered.contains(spelled), "{rendered}");
    }
    assert!(matches!(
        &s.control.inputs[0].source,
        ConsumerInputSource::Evidence(slot) if slot.to_string() == "a/s.out"
    ));
    assert!(format!("{:?}", s.control.inputs[1]).contains("a/s"));
    assert_eq!(renamed.expansions[&name("a/e")].template, name("a/s"));
    assert_eq!(
        renamed.expansions[&name("a/e")].collection.to_string(),
        "a/s.items"
    );
    assert_eq!(renamed.gathers[&name("a/g")].expansion, name("a/e"));
    assert_eq!(renamed.groups[&name("a/h")].members, [name("a/s")].into());
    assert_eq!(
        renamed.summons[&name("a/p")]
            .boundary
            .as_ref()
            .unwrap()
            .publish()
            .unwrap()
            .from
            .to_string(),
        "a/s.out"
    );
    assert_eq!(
        renamed.acknowledge[&name("a/s")][&ReportKind::TimingDependentInput],
        [
            ReportQualifier::Named("a/s.out".to_owned()),
            ReportQualifier::Named("not a path".to_owned()),
        ]
        .into()
    );
    assert!(renamed.acknowledge[&name("a/s")].contains_key(&ReportKind::SideBranchPerVisit));
}
