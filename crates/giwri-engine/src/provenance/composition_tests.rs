//! Schema 3 of the effective configuration: a composed run pins every fill
//! text and its flattened-definition identity (plan §4, 1.9).

use super::{
    EffectiveConfigurationSnapshot, ExecutionContinuationRecord, GraphInstanceRecord,
    GraphInstanceSource, PinnedComposition, PinnedFill,
};
use crate::EntrySelectionSource;
use giwri_domain::{
    CanonicalJson, ClockQuality, ContentDigest, DigestDomain, ObservationTimestamp, RecordId,
    RecordKind,
};
use giwri_grammar::Name;
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(crate) const PARENT: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"sdlc\"\nentries = [\"implement\"]\ndefault-runtime = \"agent\"\n",
    "[ritual.runtime.agent]\ncapabilities = []\n",
    "[ritual.summon.implement]\ncommand = [\"true\"]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.work = { path = \"/out/work\", kind = \"tree\" }\n",
    "[ritual.alcove.build]\n",
    "input.source = { kind = \"tree\", from = \"implement.work\" }\n",
    "outcomes = [\"pass\", \"fail\"]\n",
);

pub(crate) const BUILD: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"build\"\nentries = [\"compile\"]\ndefault-runtime = \"busybox\"\n",
    "[ritual.runtime.busybox]\ncapabilities = []\n",
    "[ritual.summon.compile]\ncommand = [\"true\"]\n",
    "input = [{ from = \"contract.source\", target = \"/src/\", access = \"read\" }]\n",
    "outcomes.pass = { exit = 0 }\noutcomes.fail = { exit = 1 }\n",
    "[ritual.contract]\n",
    "input.source = { kind = \"tree\", standalone = \"project.capture\" }\n",
    "outcomes = [\"pass\", \"fail\"]\nresult = \"compile\"\n",
);

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

/// The composition `PARENT` and `BUILD` pin.
pub(crate) fn pinned() -> PinnedComposition {
    let composition =
        giwri_ritual::Composition::compose(PARENT, &BTreeMap::from([(name("build"), BUILD)]))
            .unwrap();
    PinnedComposition::new(
        composition.flattened_definition(),
        vec![PinnedFill::new(
            name("build"),
            ContentDigest::compute(DigestDomain::DefinitionText, BUILD.as_bytes()),
        )],
    )
    .unwrap()
}

fn values() -> crate::InvocationValues {
    let declarations = BTreeMap::from([(
        name("tier"),
        crate::ArgumentDeclaration::new(None, Some(CanonicalJson::string("mid"))).unwrap(),
    )]);
    crate::InvocationValues::resolve(&declarations, &BTreeMap::new()).unwrap()
}

fn composed() -> EffectiveConfigurationSnapshot {
    EffectiveConfigurationSnapshot::with_invocation_values(
        &[name("implement")],
        EntrySelectionSource::AutomaticSoleEntry,
        &values(),
        Some(pinned()),
    )
}

#[test]
fn a_schema_three_snapshot_round_trips_its_composition() {
    let snapshot = composed();
    let text = String::from_utf8(snapshot.canonical_bytes().to_vec()).unwrap();
    assert!(text.contains("\"schema\":3"), "{text}");
    assert!(
        text.contains("\"composition\":{\"fills\":[{\"alcove\":\"build\""),
        "{text}"
    );
    let decoded = EffectiveConfigurationSnapshot::decode(snapshot.canonical_bytes()).unwrap();
    assert_eq!(decoded, snapshot);
    assert_eq!(decoded.composition(), Some(&pinned()));
    assert_eq!(
        decoded.composition().unwrap().fills()[0].alcove(),
        &name("build")
    );
}

#[test]
fn a_non_canonical_schema_three_spelling_is_refused() {
    let text = String::from_utf8(composed().canonical_bytes().to_vec()).unwrap();
    for spoiled in [
        text.replace("\"schema\":3", "\"schema\":2"),
        text.replace("\"alcove\":\"build\"", "\"alcove\":\"a.b\""),
        text.replace(
            "\"definition_text\":\"definition-text",
            "\"definition_text\":\"tree",
        ),
        text.replace(
            "\"flattened_definition\":\"normalized-definition",
            "\"flattened_definition\":\"tree",
        ),
        text.replace("\"composition\":{", "\"composition\":{\"extra\":1,"),
        text.replace("\"schema\":3", "\"schema\":4"),
    ] {
        assert!(
            EffectiveConfigurationSnapshot::decode(spoiled.as_bytes()).is_err(),
            "{spoiled}"
        );
    }
    let without = EffectiveConfigurationSnapshot::with_invocation_values(
        &[name("implement")],
        EntrySelectionSource::AutomaticSoleEntry,
        &values(),
        None,
    );
    let plain = String::from_utf8(without.canonical_bytes().to_vec()).unwrap();
    let grafted = text.replace("\"schema\":3", "\"schema\":3");
    assert_ne!(plain, grafted);
    assert!(
        EffectiveConfigurationSnapshot::decode(
            plain.replace("\"schema\":2", "\"schema\":3").as_bytes()
        )
        .is_err(),
        "schema 3 requires a composition"
    );
}

#[test]
fn a_pinned_composition_lists_each_alcove_once_in_order() {
    let digest = ContentDigest::compute(DigestDomain::DefinitionText, b"x");
    let flattened = ContentDigest::compute(DigestDomain::NormalizedDefinition, b"x");
    assert!(
        PinnedComposition::new(
            flattened,
            vec![
                PinnedFill::new(name("b"), digest),
                PinnedFill::new(name("a"), digest),
            ],
        )
        .is_err()
    );
    assert!(
        PinnedComposition::new(
            flattened,
            vec![
                PinnedFill::new(name("a"), digest),
                PinnedFill::new(name("a"), digest)
            ],
        )
        .is_err()
    );
    assert!(
        PinnedComposition::new(digest, vec![PinnedFill::new(name("a"), digest)]).is_err(),
        "the flattened identity is a normalized definition"
    );
    assert!(
        PinnedComposition::new(flattened, vec![PinnedFill::new(name("a"), flattened)]).is_err(),
        "a fill is pinned by its definition text"
    );
    assert!(PinnedComposition::new(flattened, Vec::new()).is_err());
}

#[test]
fn schema_two_bytes_are_unchanged_without_a_composition() {
    let snapshot = EffectiveConfigurationSnapshot::with_invocation_values(
        &[],
        EntrySelectionSource::AutomaticSoleEntry,
        &values(),
        None,
    );
    let text = String::from_utf8(snapshot.canonical_bytes().to_vec()).unwrap();
    assert!(text.contains("\"schema\":2"));
    assert!(!text.contains("composition"));
    assert_eq!(snapshot.composition(), None);
}

#[test]
fn content_references_are_argument_values_and_fill_texts_only() {
    let snapshot = composed();
    let references = snapshot.content_references();
    let argument = snapshot.arguments().unwrap()[0].value();
    let fill = ContentDigest::compute(DigestDomain::DefinitionText, BUILD.as_bytes());
    assert_eq!(references, vec![argument, fill]);
    assert!(!references.contains(&pinned().flattened_definition()));
    let legacy = EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::Explicit);
    assert!(legacy.content_references().is_empty());
}

fn instance_for(configuration: &EffectiveConfigurationSnapshot) -> GraphInstanceRecord {
    let (identity, _) = giwri_ritual::DocumentIdentity::compute(PARENT).unwrap();
    GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        identity.definition_text(),
        identity.normalized_definition(),
        None,
        None,
        configuration.digest(),
        RecordId::generate(RecordKind::Capture),
        ContentDigest::compute(DigestDomain::Tree, b"tree"),
        GraphInstanceSource::ExternalLocalPath(PathBuf::from("/fixture/sdlc.ritual.toml")),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        "linux-namespaces",
        "0.1.0",
        None,
    )
    .unwrap()
}

/// Admits `configuration` with `fills`, into a fresh store.
fn admit(
    configuration: &EffectiveConfigurationSnapshot,
    fills: &BTreeMap<Name, &str>,
) -> (
    Result<giwri_store::Finalized, giwri_store::StoreError>,
    ContentStore<AssumedDurable<MemoryObjectStore>>,
) {
    let instance = instance_for(configuration);
    let root = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .unwrap();
    let invocation = crate::InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &instance,
        &root,
        configuration,
    )
    .unwrap();
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let registry = MemoryRecordRegistry::new();
    let result = super::admit_execution_root_with_invocation(
        &content,
        &registry,
        &instance,
        &root,
        PARENT.as_bytes(),
        configuration,
        &values(),
        &invocation,
        fills,
    );
    (result, content)
}

#[test]
fn a_schema_three_root_is_admitted_with_its_fill_texts_preserved() {
    let configuration = composed();
    let (result, content) = admit(&configuration, &BTreeMap::from([(name("build"), BUILD)]));
    result.unwrap();
    let fill = ContentDigest::compute(DigestDomain::DefinitionText, BUILD.as_bytes());
    assert_eq!(content.load(&fill).unwrap(), BUILD.as_bytes());
}

#[test]
fn admission_refuses_fill_texts_that_disagree_with_the_snapshot() {
    let configuration = composed();
    let edited = BUILD.replace("command = [\"true\"]", "command = [\"false\"]");
    for fills in [
        BTreeMap::new(),
        BTreeMap::from([(name("build"), edited.as_str())]),
        BTreeMap::from([(name("build"), BUILD), (name("extra"), BUILD)]),
    ] {
        assert!(admit(&configuration, &fills).0.is_err(), "{fills:?}");
    }
    let plain = EffectiveConfigurationSnapshot::with_invocation_values(
        &[name("implement")],
        EntrySelectionSource::AutomaticSoleEntry,
        &values(),
        None,
    );
    assert!(
        admit(&plain, &BTreeMap::from([(name("build"), BUILD)]))
            .0
            .is_err(),
        "a plain snapshot pins no fill"
    );
}

#[test]
fn admission_refuses_a_flattened_identity_the_texts_do_not_compose_to() {
    let wrong = PinnedComposition::new(
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"another"),
        pinned().fills().to_vec(),
    )
    .unwrap();
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &[name("implement")],
        EntrySelectionSource::AutomaticSoleEntry,
        &values(),
        Some(wrong),
    );
    assert!(
        admit(&configuration, &BTreeMap::from([(name("build"), BUILD)]))
            .0
            .is_err()
    );
}
