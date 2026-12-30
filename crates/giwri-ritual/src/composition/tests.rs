//! The composer's contract, by behavior: flattening, refusals located per
//! file, acknowledgements across the boundary, and standalone fills.

use super::*;
use giwri_grammar::{ConsumerRitual, ConsumerRitualDocument, DiagnosticCapture};
use std::collections::BTreeMap;

mod acknowledgements;
mod authoring;
mod edges;
mod happy;
mod parent_local;
mod refusals;
mod standalone;
mod visitor;

pub(super) fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

/// A parent with one Alcove, `build`, bound to `implement.work`, and a
/// consumer of its pass-only artifacts.
pub(super) const PARENT: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"sdlc\"\nentries = [\"implement\"]\ndefault-runtime = \"agent\"\n",
    "[ritual.runtime.agent]\ncapabilities = []\n",
    "[ritual.summon.implement]\ncommand = [\"true\"]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
    "[ritual.alcove.build]\n",
    "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
    "output.artifacts = { kind = \"tree\" }\n",
    "output.log = { kind = \"file\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "[ritual.summon.ship]\ncommand = [\"true\"]\n",
    "when = { producer = \"build\", outcome = \"pass\" }\n",
    "input = [{ from = \"build.artifacts\", target = \"/in/dist\", access = \"read\" }]\n",
);

/// A one-Summon build fill: strict-clean standalone because it acknowledges
/// its result's unrouted `fail`.
pub(super) const BUILD: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"build\"\nentries = [\"compile\"]\ndefault-runtime = \"busybox\"\n",
    "[ritual.runtime.busybox]\ncapabilities = []\n",
    "[ritual.summon.compile]\ncommand = [\"make\"]\n",
    "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.dist = { path = \"/dist/\", kind = \"tree\" }\n",
    "slots.log = { stream = \"stderr\", kind = \"file\" }\n",
    "outcomes.pass = { exit = 0, slots = [\"dist\"] }\n",
    "outcomes.fail = { exit = 1 }\n",
    "[ritual.contract]\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.artifacts = { kind = \"tree\", from = \"compile.dist\" }\n",
    "output.log = { kind = \"file\", from = \"compile.log\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "result = \"compile\"\n",
    "[ritual.acknowledge]\n",
    "compile = { unhandled_outcome = [\"fail\"] }\n",
);

/// A test fill whose input is another Alcove's output.
pub(super) const TEST: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"test\"\nentries = [\"unit\"]\ndefault-runtime = \"busybox\"\n",
    "[ritual.runtime.busybox]\ncapabilities = []\n",
    "[ritual.summon.unit]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.artifacts\", target = \"/dist/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.contract]\n",
    "input.artifacts = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "output.report = { kind = \"file\", from = \"unit.report\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
    "result = \"unit\"\n",
);

/// [`PARENT`] with a second Alcove, `test`, reading the first's output.
pub(super) fn two_alcoves() -> String {
    format!(
        "{PARENT}{}",
        concat!(
            "[ritual.alcove.test]\n",
            "when = { producer = \"build\", outcome = \"pass\" }\n",
            "input.artifacts = { kind = \"tree\", from = \"build.artifacts\" }\n",
            "output.report = { kind = \"file\" }\n",
            "outcomes = [\"pass\", \"fail\"]\n",
        )
    )
}

pub(super) fn fills<'a>(pairs: &[(&str, &'a str)]) -> BTreeMap<Name, &'a str> {
    pairs
        .iter()
        .map(|(alcove, text)| (name(alcove), *text))
        .collect()
}

pub(super) fn composed(root: &str, pairs: &[(&str, &str)]) -> Composition {
    Composition::compose(root, &fills(pairs)).unwrap_or_else(|refusal| panic!("{refusal}"))
}

pub(super) fn refused(root: &str, pairs: &[(&str, &str)]) -> CompositionRefusal {
    match Composition::compose(root, &fills(pairs)) {
        Ok(_) => panic!("the composition was admitted"),
        Err(refusal) => refusal,
    }
}

/// The refusal's code: a composition code's keyword, or the layer and code
/// of the refusal it carries.
pub(super) fn code(refusal: &CompositionRefusal) -> String {
    match refusal.error() {
        CompositionError::Composition { code, .. } => code.keyword().to_owned(),
        CompositionError::Admission(error) => format!("admission:{:?}", error.code()),
        CompositionError::Definition(error) => format!("definition:{:?}", error.kind()),
        CompositionError::Normalization(error) => format!("normalization:{error}"),
    }
}

/// The refusal's code, component and location, for one comparison.
pub(super) fn located(refusal: &CompositionRefusal) -> (String, Component, String) {
    (
        code(refusal),
        refusal.component().clone(),
        refusal.location().to_owned(),
    )
}

pub(super) fn flattened(root: &str, pairs: &[(&str, &str)]) -> ConsumerRitual {
    composed(root, pairs).ritual().ritual().clone()
}

pub(super) fn plain(text: &str) -> ConsumerRitual {
    ConsumerRitualDocument::parse(text)
        .unwrap()
        .into_plain()
        .unwrap()
}

#[test]
fn a_plain_composition_is_the_parse_and_its_normalized_identity() {
    let text = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n",
        "[ritual.runtime.local]\ncapabilities = []\n",
        "[ritual.summon.a]\ncommand = [\"true\"]\n",
    );
    let composition = composed(text, &[]);
    assert_eq!(composition.mode(), CompositionMode::Plain);
    assert_eq!(composition.ritual().ritual(), &plain(text));
    assert_eq!(
        composition.flattened_definition(),
        composition.root_identity().normalized_definition()
    );
    assert!(composition.fill_identities().is_empty());
    assert_eq!(composition.component_of(&name("a")), Component::Root);
}

#[test]
fn a_composed_identity_is_the_flattened_record_and_names_its_parts() {
    let composition = composed(PARENT, &[("build", BUILD)]);
    assert_eq!(composition.mode(), CompositionMode::Composed);
    assert_ne!(
        composition.flattened_definition(),
        composition.root_identity().normalized_definition()
    );
    let (identity, _) = crate::DocumentIdentity::compute(BUILD).unwrap();
    assert_eq!(
        composition.fill_identities(),
        &BTreeMap::from([(name("build"), identity)])
    );
    assert_eq!(composition.alcoves(), &[name("build")].into());
    assert_eq!(
        composition.component_of(&name("build/compile")),
        Component::Fill(name("build"))
    );
    assert_eq!(
        composition.component_of(&name("implement")),
        Component::Root
    );
    assert_eq!(
        composition.component_of(&name("other/x")),
        Component::Root,
        "a prefix that names no Alcove is the parent's own spelling"
    );
}

#[test]
fn refusals_render_their_location_and_message() {
    let refusal = refused(PARENT, &[]);
    assert_eq!(
        refusal.to_string(),
        format!("{}: {}", refusal.location(), refusal.message())
    );
    let moved = refusal.relocated(Component::Project, "ritual.sdlc");
    assert_eq!(
        located(&moved),
        (
            "missing_fill".to_owned(),
            Component::Project,
            "ritual.sdlc".to_owned()
        )
    );
}

/// The DB-04 regression oracle (plan 1.8): the shipped composed example
/// flattens to exactly the parse of its hand-written inline twin. The twin
/// encodes the composer's spelling choices; the independent evidence is the
/// execution trace both produce (`giwri-cli`'s composed example test).
#[test]
fn the_composed_example_flattens_to_its_inline_twin() {
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/composed-feature-loop/rituals");
    let read = |file: &str| std::fs::read_to_string(example.join(file)).unwrap();
    let (parent, build, test, inline) = (
        read("sdlc.ritual.toml"),
        read("build.ritual.toml"),
        read("test.ritual.toml"),
        read("inline.ritual.toml"),
    );
    let ritual = flattened(&parent, &[("build", &build), ("test", &test)]);
    assert_eq!(ritual, plain(&inline));
}
