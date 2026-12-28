//! The directory a Gather's consumer reads.
//!
//! `docs/mapped-expansion-runtime-semantics.md`, "What a Gather's consumer
//! reads", fixes the layout: `index.json`, and one numbered folder per member
//! holding its `member-slot` value when it has one. The directory is an
//! ordinary immutable tree computed from the population and that slot alone.

use crate::GatherPopulation;
use crate::gather_population::{PopulationMember, names_value};
use crate::record_encoding::{body_with_schema, member};
use giwri_domain::{
    CanonicalJson, ContentDigest, DigestDomain, Disposition, TreeEntry, TreeEntryKind, TreeRecord,
};
use giwri_grammar::Name;
use giwri_store::{ContentStore, PhysicalObjectStore, Preserved, StoreResult};

/// The layout version `index.json` states.
const INDEX_SCHEMA: i32 = 1;
const INDEX: &str = "index.json";
const VALUE: &str = "value";

/// Preserve the directory `population` is read as, with each member's value
/// of `member_slot`.
///
/// # Errors
///
/// Returns a storage failure, including one member value that is not in the
/// store.
pub fn preserve_gather_delivery<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    population: &GatherPopulation,
    member_slot: &Name,
) -> StoreResult<Preserved> {
    let mut members: Vec<&PopulationMember> = population.members().iter().collect();
    members.sort_by(|left, right| left.key.cmp(&right.key));
    let mut index = Vec::with_capacity(members.len());
    let mut nodes = Vec::with_capacity(members.len() + 1);
    for (position, one) in members.into_iter().enumerate() {
        let folder = format!("{:04}", position + 1);
        // A retained candidate of a member that did not resolve is evidence,
        // which this projection does not deliver.
        let value = one
            .slots
            .get(member_slot)
            .copied()
            .flatten()
            .filter(|_| one.fate.disposition() == Disposition::Resolved);
        index.push(entry(one, &folder, value.is_some()));
        let held = value
            .map(|value| delivered_value(content, value))
            .transpose()?;
        let entries = held
            .into_iter()
            .map(|(kind, proof)| (VALUE.to_owned(), kind, proof))
            .collect();
        let directory = preserve_directory(content, entries)?;
        nodes.push((folder, TreeEntryKind::Directory, directory));
    }
    let index = body_with_schema(
        INDEX_SCHEMA,
        vec![
            member("n", count(index.len())),
            member("members", CanonicalJson::array(index)),
            member("outcomes", names_value(population.outcomes())),
        ],
    );
    nodes.push((
        INDEX.to_owned(),
        TreeEntryKind::File,
        content.preserve(DigestDomain::FileContent, &index)?,
    ));
    preserve_directory(content, nodes)
}

fn entry(one: &PopulationMember, folder: &str, delivered: bool) -> CanonicalJson {
    let value = if delivered {
        CanonicalJson::string(format!("{folder}/{VALUE}"))
    } else {
        CanonicalJson::null()
    };
    CanonicalJson::object_of_distinct_members(vec![
        member("detail", one.fate.detail_value()),
        member(
            "disposition",
            CanonicalJson::string(one.fate.disposition().key()),
        ),
        member("folder", CanonicalJson::string(folder)),
        member("key", CanonicalJson::string(&one.key)),
        member("outcomes", one.fate.outcomes_value()),
        member("value", value),
    ])
}

fn count(value: usize) -> CanonicalJson {
    CanonicalJson::saturating_integer(i128::try_from(value).unwrap_or(i128::MAX))
}

/// One member's value as the node its folder holds: a subtree as it is, and
/// anything else as a regular file of its canonical bytes.
fn delivered_value<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    value: ContentDigest,
) -> StoreResult<(TreeEntryKind, Preserved)> {
    let bytes = content.load(&value)?;
    let (kind, domain) = if value.domain() == DigestDomain::Tree {
        (TreeEntryKind::Directory, DigestDomain::Tree)
    } else {
        (TreeEntryKind::File, DigestDomain::FileContent)
    };
    Ok((kind, content.preserve(domain, &bytes)?))
}

fn preserve_directory<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    nodes: Vec<(String, TreeEntryKind, Preserved)>,
) -> StoreResult<Preserved> {
    let entries = nodes.iter().map(|(name, kind, proof)| {
        TreeEntry::new(name.clone(), *kind, proof.digest())
            .expect("a layout name with a child of its kind's own domain")
    });
    let record = TreeRecord::new(entries).expect("the layout's names are distinct");
    let children: Vec<Preserved> = nodes.into_iter().map(|(_, _, proof)| proof).collect();
    content.preserve_tree(&record, &children)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DispositionDetail, MemberFate};
    use giwri_store::{AssumedDurable, MemoryObjectStore, StoreErrorKind};
    use std::collections::BTreeMap;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn one(key: &str, fate: MemberFate, value: Option<ContentDigest>) -> PopulationMember {
        PopulationMember {
            key: key.to_owned(),
            item: CanonicalJson::null(),
            fate,
            slots: BTreeMap::from([(name("report"), value)]),
        }
    }

    fn resolved(key: &str, value: ContentDigest) -> PopulationMember {
        one(key, MemberFate::Resolved(vec![name("pass")]), Some(value))
    }

    fn preserved(content: &Store, domain: DigestDomain, bytes: &[u8]) -> ContentDigest {
        content.preserve(domain, bytes).unwrap().digest()
    }

    fn delivered(
        content: &Store,
        members: Vec<PopulationMember>,
        outcomes: Vec<Name>,
    ) -> TreeRecord {
        let population = GatherPopulation::new(members, outcomes).unwrap();
        let tree = preserve_gather_delivery(content, &population, &name("report")).unwrap();
        content.load_tree(&tree.digest()).unwrap()
    }

    fn file(content: &Store, tree: &TreeRecord, path: &str) -> String {
        let entry = path.split('/').fold(None::<TreeEntry>, |found, segment| {
            let within = found.map_or_else(
                || tree.clone(),
                |entry| content.load_tree(entry.child()).unwrap(),
            );
            Some(within.lookup(segment).unwrap().clone())
        });
        let entry = entry.unwrap();
        assert_eq!(entry.kind(), TreeEntryKind::File, "{path}");
        String::from_utf8(content.load(entry.child()).unwrap()).unwrap()
    }

    #[test]
    fn every_member_has_a_folder_and_an_index_entry_in_key_order() {
        let content = store();
        let first = preserved(&content, DigestDomain::JsonValue, br#"{"score":3}"#);
        let retained = preserved(&content, DigestDomain::FileContent, b"half a report");
        let tree = delivered(
            &content,
            vec![
                one("c", MemberFate::Cancelled { started: true }, None),
                one(
                    "b",
                    MemberFate::Failed(DispositionDetail::nonzero_exit(2)),
                    Some(retained),
                ),
                resolved("a", first),
            ],
            vec![name("enough")],
        );
        let names: Vec<_> = tree.entries().iter().map(TreeEntry::name).collect();
        assert_eq!(names, ["0001", "0002", "0003", "index.json"]);
        assert_eq!(file(&content, &tree, "0001/value"), r#"{"score":3}"#);
        for empty in ["0002", "0003"] {
            let folder = content
                .load_tree(tree.lookup(empty).unwrap().child())
                .unwrap();
            assert!(folder.entries().is_empty(), "{empty}");
        }
        assert_eq!(
            file(&content, &tree, "index.json"),
            concat!(
                r#"{"members":["#,
                r#"{"detail":null,"disposition":"resolved","folder":"0001","key":"a","#,
                r#""outcomes":["pass"],"value":"0001/value"},"#,
                r#"{"detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":2}},"#,
                r#""disposition":"execution_failed","folder":"0002","key":"b","#,
                r#""outcomes":null,"value":null},"#,
                r#"{"detail":{"code":"group_stop","terminal_evidence":{"started":true}},"#,
                r#""disposition":"cancelled","folder":"0003","key":"c","#,
                r#""outcomes":null,"value":null}],"#,
                r#""n":3,"outcomes":["enough"],"schema":1}"#
            )
        );
    }

    #[test]
    fn a_value_is_delivered_in_its_own_kind() {
        let content = store();
        let note = content
            .preserve(DigestDomain::FileContent, b"note")
            .unwrap();
        let inner =
            TreeRecord::new([
                TreeEntry::new("note.txt", TreeEntryKind::File, note.digest()).unwrap(),
            ])
            .unwrap();
        let workspace = content.preserve_tree(&inner, &[note]).unwrap();
        let list = preserved(&content, DigestDomain::CollectionValue, b"[1,2]");
        let tree = delivered(
            &content,
            vec![
                resolved("tree", workspace.digest()),
                resolved("list", list),
                resolved("file", note.digest()),
            ],
            Vec::new(),
        );
        assert_eq!(file(&content, &tree, "0001/value"), "note");
        assert_eq!(file(&content, &tree, "0002/value"), "[1,2]");
        assert_eq!(file(&content, &tree, "0003/value/note.txt"), "note");
    }

    #[test]
    fn an_empty_population_is_an_index_alone() {
        let content = store();
        let tree = delivered(&content, Vec::new(), Vec::new());
        assert_eq!(tree.entries().len(), 1);
        assert_eq!(
            file(&content, &tree, "index.json"),
            r#"{"members":[],"n":0,"outcomes":[],"schema":1}"#
        );
    }

    #[test]
    fn a_member_value_the_store_lacks_is_a_storage_failure() {
        let content = store();
        let absent = ContentDigest::compute(DigestDomain::FileContent, b"gone");
        let population = GatherPopulation::new(vec![resolved("a", absent)], Vec::new()).unwrap();
        let error = preserve_gather_delivery(&content, &population, &name("report")).unwrap_err();
        assert_eq!(*error.kind(), StoreErrorKind::MissingContent);
    }
}
