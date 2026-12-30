use super::reference_walk::{
    checked_payload_total, plan_from_candidates, verified_local_inventory_from,
};
use super::*;
use crate::{
    EffectiveConfigurationSnapshot, EntrySelectionSource, ExecutionContinuationRecord,
    GraphInstanceRecord, GraphInstanceSource, admit_execution_root,
};
use giwri_domain::{
    ClockQuality, ContentDigest, DigestDomain, ObservationTimestamp, RecordId, RecordKind,
    TreeEntry, TreeEntryKind, TreeRecord,
};
use giwri_store::{
    ContentDescriptor, ContentIndex, ContentStore, LocalObjectStore, MemoryContentIndex,
    MemoryRecordRegistry, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind, StoreResult,
};
use std::path::PathBuf;
use std::sync::Mutex;
use tempfile::TempDir;

fn project() -> (TempDir, ContentStore<LocalObjectStore>) {
    let root = TempDir::new().expect("a local fixture");
    let objects = LocalObjectStore::create(root.path()).expect("creates local CAS");
    (root, ContentStore::new(objects))
}

fn digest(domain: DigestDomain, bytes: &[u8]) -> ContentDigest {
    ContentDigest::compute(domain, bytes)
}

fn graph_instance(tree: ContentDigest, source_text: &[u8]) -> GraphInstanceRecord {
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    graph_instance_with_configuration(tree, source_text, configuration.digest())
}

fn graph_instance_with_configuration(
    tree: ContentDigest,
    source_text: &[u8],
    configuration: ContentDigest,
) -> GraphInstanceRecord {
    GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        digest(DigestDomain::DefinitionText, source_text),
        digest(DigestDomain::NormalizedDefinition, b"identity only: ritual"),
        Some(digest(
            DigestDomain::NormalizedFaultOverlay,
            b"identity only: overlay",
        )),
        Some(digest(
            DigestDomain::NormalizedRunMetadata,
            b"identity only: metadata",
        )),
        configuration,
        RecordId::generate(RecordKind::Capture),
        tree,
        GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from("/external/ritual.toml")),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        "fixture-profile",
        "0.1.0",
        None,
    )
    .expect("the fixture root is well-typed")
}

#[test]
fn v2_configuration_keeps_its_typed_invocation_value_reachable() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let (tree, _) = tree_with_nested_files(&content);
    let source_text = b"pinned invocation ritual";
    let argument = giwri_grammar::Name::new("model_tier").unwrap();
    let declarations = std::collections::BTreeMap::from([(
        argument,
        crate::ArgumentDeclaration::new(None, Some(giwri_domain::CanonicalJson::string("mid")))
            .unwrap(),
    )]);
    let values =
        crate::InvocationValues::resolve(&declarations, &std::collections::BTreeMap::new())
            .unwrap();
    values.preserve(&content).unwrap();
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &[],
        EntrySelectionSource::AutomaticSoleEntry,
        &values,
        None,
    );
    let instance = graph_instance_with_configuration(tree, source_text, configuration.digest());
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .unwrap();
    let invocation = crate::InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &instance,
        &continuation,
        &configuration,
    )
    .unwrap();
    crate::admit_execution_root_with_invocation(
        &content,
        &registry,
        &instance,
        &continuation,
        source_text,
        &configuration,
        &values,
        &invocation,
        &std::collections::BTreeMap::new(),
    )
    .unwrap();

    assert_eq!(
        registry
            .enumerate(Some(RecordKind::InvocationValues))
            .unwrap()
            .len(),
        1
    );

    let plan = plan_local_cas_reclamation(&content, &registry).unwrap();
    assert_eq!(plan.candidates(), []);
    assert_eq!(
        values.values()[0].digest().domain(),
        DigestDomain::JsonValue
    );
}

/// Review 1 B1: a reclaim keeps every fill text a composed run pins, which
/// only its effective configuration names.
#[test]
fn a_composed_configuration_keeps_its_pinned_fill_texts_reachable() {
    use crate::provenance::composition_tests::{BUILD, PARENT, pinned};
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let (tree, _) = tree_with_nested_files(&content);
    let values = crate::InvocationValues::resolve(
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
    )
    .unwrap();
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &[],
        EntrySelectionSource::AutomaticSoleEntry,
        &values,
        Some(pinned()),
    );
    let instance =
        graph_instance_with_configuration(tree, PARENT.as_bytes(), configuration.digest());
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .unwrap();
    let invocation = crate::InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &instance,
        &continuation,
        &configuration,
    )
    .unwrap();
    crate::admit_execution_root_with_invocation(
        &content,
        &registry,
        &instance,
        &continuation,
        PARENT.as_bytes(),
        &configuration,
        &values,
        &invocation,
        &std::collections::BTreeMap::from([(giwri_grammar::Name::new("build").unwrap(), BUILD)]),
    )
    .unwrap();
    let fill = digest(DigestDomain::DefinitionText, BUILD.as_bytes());
    assert_eq!(content.load(&fill).unwrap(), BUILD.as_bytes());
    let plan = plan_local_cas_reclamation(&content, &registry).unwrap();
    assert_eq!(
        plan.candidates(),
        [],
        "the fill text is reachable, so it is no reclamation candidate"
    );
}

#[test]
fn malformed_reachable_configuration_refuses_reclamation_before_deletion() {
    let (_root, content) = project();
    let mut registry = MemoryRecordRegistry::new();
    let (tree, _) = tree_with_nested_files(&content);
    let source_text = b"pinned definition";
    content
        .preserve(DigestDomain::DefinitionText, source_text)
        .unwrap();
    let invalid = content
        .preserve(DigestDomain::EffectiveConfiguration, b"{}")
        .unwrap();
    let instance = graph_instance_with_configuration(tree, source_text, invalid.digest());
    admit_untyped_record(
        &content,
        &registry,
        instance.id(),
        GraphInstanceRecord::DOMAIN,
        &instance.to_canonical_bytes(),
    );
    let orphan = content
        .preserve(DigestDomain::FileContent, b"do not sweep")
        .unwrap();

    let error = apply_local_cas_reclamation(&content, &mut registry, &MemoryContentIndex::new())
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot traverse effective configuration")
    );
    assert!(matches!(
        error,
        LocalCasReclamationError::MalformedEffectiveConfiguration(_)
    ));
    assert!(content.load(&orphan.digest()).is_ok());
}

fn tree_with_nested_files(
    content: &ContentStore<LocalObjectStore>,
) -> (ContentDigest, Vec<ContentDigest>) {
    let nested_file = content
        .preserve(DigestDomain::FileContent, b"nested live payload")
        .expect("preserves the nested file");
    let nested =
        TreeRecord::new([
            TreeEntry::new("nested.txt", TreeEntryKind::File, nested_file.digest())
                .expect("a valid leaf"),
        ])
        .expect("a valid nested tree");
    let nested_file_digest = nested_file.digest();
    let nested_tree = content
        .preserve_tree(&nested, &[nested_file])
        .expect("preserves the nested tree");

    let root_file = content
        .preserve(DigestDomain::FileContent, b"root live payload")
        .expect("preserves the root file");
    let root = TreeRecord::new([
        TreeEntry::new("direct.txt", TreeEntryKind::File, root_file.digest())
            .expect("a valid leaf"),
        TreeEntry::new("nested", TreeEntryKind::Directory, nested_tree.digest())
            .expect("a valid subtree"),
    ])
    .expect("a valid root tree");
    let nested_tree_digest = nested_tree.digest();
    let root_file_digest = root_file.digest();
    let preserved_root = content
        .preserve_tree(&root, &[root_file, nested_tree])
        .expect("preserves the root tree");

    (
        preserved_root.digest(),
        vec![nested_file_digest, nested_tree_digest, root_file_digest],
    )
}

fn admit_untyped_record(
    content: &ContentStore<LocalObjectStore>,
    registry: &MemoryRecordRegistry,
    id: RecordId,
    body_domain: DigestDomain,
    bytes: &[u8],
) {
    let body = content
        .preserve(body_domain, bytes)
        .expect("preserves a fixture record body");
    let mut transaction = registry.begin().expect("opens an admission");
    transaction.admit(id, body).expect("stages the record");
    transaction.finalize().expect("admits the record");
}

#[derive(Debug)]
enum DiscardAction {
    Fail,
    Remove(PathBuf),
    ReplaceWithDirectory(PathBuf),
}

#[derive(Debug)]
struct ActionIndex {
    inner: MemoryContentIndex,
    action: Mutex<Option<DiscardAction>>,
}

impl ActionIndex {
    fn new(action: DiscardAction) -> Self {
        Self {
            inner: MemoryContentIndex::new(),
            action: Mutex::new(Some(action)),
        }
    }
}

impl ContentIndex for ActionIndex {
    fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
        self.inner.install(descriptor)
    }

    fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
        self.inner.lookup(key)
    }

    fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
        self.inner.enumerate()
    }

    fn discard(&self, key: &str) -> StoreResult<()> {
        if let Some(action) = self.action.lock().expect("action lock is healthy").take() {
            match action {
                DiscardAction::Fail => {
                    return Err(StoreError::new(
                        key,
                        StoreErrorKind::UnwritableRecordRegistry("fixture refusal".to_owned()),
                    ));
                }
                DiscardAction::Remove(path) => {
                    std::fs::remove_file(path).expect("simulates a concurrent disappearance");
                }
                DiscardAction::ReplaceWithDirectory(path) => {
                    std::fs::remove_file(&path).expect("removes the candidate before replacement");
                    std::fs::create_dir(path).expect("installs a removal-resistant entry");
                }
            }
        }
        self.inner.discard(key)
    }

    fn clear(&self) -> StoreResult<()> {
        self.inner.clear()
    }
}

fn local_object_path(root: &TempDir, digest: &ContentDigest) -> PathBuf {
    root.path()
        .join(".giwri/store/objects")
        .join(giwri_store::physical_identity(digest).as_str())
}

#[test]
fn plan_keeps_registered_bodies_and_transitive_tree_values_but_finds_orphan() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let (tree, tree_values) = tree_with_nested_files(&content);
    let source_text = b"the exact definition snapshot";
    let instance = graph_instance(tree, source_text);
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .expect("a root continuation");
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    admit_execution_root(
        &content,
        &registry,
        &instance,
        &continuation,
        source_text,
        &configuration,
    )
    .expect("admits the run root and its continuation");

    let orphan = content
        .preserve(DigestDomain::FileContent, b"unreferenced residue")
        .expect("preserves valid unreferenced residue");

    let plan = plan_local_cas_reclamation(&content, &registry)
        .expect("all admitted roots and trees decode");

    assert_eq!(
        plan.candidates()
            .iter()
            .map(LocalCasReclamationCandidate::digest)
            .collect::<Vec<_>>(),
        vec![orphan.digest()],
        "the hash walk must keep every admitted record body, exact source/configuration bytes, \
         the GraphInstance tree pin, and each nested file while ignoring identity-only graph \
         digests that are not stored CAS values"
    );
    assert_eq!(
        plan.candidates()[0].payload_bytes(),
        b"unreferenced residue".len() as u64
    );
    for digest in tree_values {
        content
            .load(&digest)
            .expect("every nested tree value stays resident");
    }
}

#[test]
fn shared_tree_children_are_visited_once_and_remain_reachable() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let shared_file = content
        .preserve(DigestDomain::FileContent, b"one value at two paths")
        .expect("preserves one shared leaf");
    let tree = TreeRecord::new([
        TreeEntry::new("first.txt", TreeEntryKind::File, shared_file.digest())
            .expect("the first reference is a valid leaf"),
        TreeEntry::new("second.txt", TreeEntryKind::File, shared_file.digest())
            .expect("the second path may share the same immutable value"),
    ])
    .expect("the shared tree is canonical");
    let tree = content
        .preserve_tree(&tree, &[shared_file])
        .expect("preserves the shared tree and its one leaf");
    let source_text = b"definition with shared tree paths";
    let instance = graph_instance(tree.digest(), source_text);
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .expect("a root continuation");
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    admit_execution_root(
        &content,
        &registry,
        &instance,
        &continuation,
        source_text,
        &configuration,
    )
    .expect("admits the graph root and continuation");

    let plan = plan_local_cas_reclamation(&content, &registry)
        .expect("a duplicated edge does not confuse the visited set");

    assert_eq!(plan.candidates(), []);
    assert!(plan.reachable_count() >= 5);
}

#[test]
fn apply_recomputes_then_discards_index_entries_before_removing_only_candidates() {
    let (_root, content) = project();
    let mut registry = MemoryRecordRegistry::new();
    let empty_tree = TreeRecord::new([]).expect("an empty tree is canonical");
    let tree = content
        .preserve_tree(&empty_tree, &[])
        .expect("preserves a root tree");
    let source_text = b"definition";
    let instance = graph_instance(tree.digest(), source_text);
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .expect("a root continuation");
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    admit_execution_root(
        &content,
        &registry,
        &instance,
        &continuation,
        source_text,
        &configuration,
    )
    .expect("admits root records");
    let orphan = content
        .preserve(DigestDomain::FileContent, b"orphan")
        .expect("preserves residue");
    let index = MemoryContentIndex::new();
    index
        .install(&ContentDescriptor::whole(orphan.digest()))
        .expect("indexes the candidate");

    let report = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect("recomputes and removes only unreachable local objects");

    assert_eq!(report.removed_count(), 1);
    assert_eq!(report.removed_payload_bytes(), b"orphan".len() as u64);
    assert!(
        !content
            .physical_objects()
            .contains(&giwri_store::physical_identity(&orphan.digest()))
            .expect("checks the removed object")
    );
    assert_eq!(
        index
            .lookup(&ContentDescriptor::whole(orphan.digest()).key())
            .expect("reads the updated lookup metadata"),
        None,
        "an index entry is discarded before its physical object is removed"
    );
    content
        .load(&tree.digest())
        .expect("the registered tree root remains resident");
    assert_eq!(
        plan_local_cas_reclamation(&content, &registry)
            .expect("the recomputed inventory is complete")
            .candidates(),
        []
    );
}

#[test]
fn unsupported_admitted_record_family_refuses_before_deleting_any_object() {
    let (_root, content) = project();
    let mut registry = MemoryRecordRegistry::new();
    let candidate = content
        .preserve(DigestDomain::FileContent, b"must survive refusal")
        .expect("preserves an unrelated candidate");
    admit_untyped_record(
        &content,
        &registry,
        RecordId::generate(RecordKind::Interment),
        DigestDomain::HistoryGrimoire,
        b"unknown historical body",
    );
    let index = MemoryContentIndex::new();

    let error = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect_err("an unsupported record family is not skippable");

    assert!(error.to_string().contains("interment"), "{error}");
    assert!(
        content.load(&candidate.digest()).is_ok(),
        "no candidate is removed until every record family is understood"
    );
}

#[test]
fn a_record_body_that_disagrees_with_its_registry_identity_refuses_the_plan() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let actual = graph_instance(digest(DigestDomain::Tree, b"tree identity"), b"definition");
    let wrong_identity = RecordId::generate(RecordKind::GraphInstance);
    assert_ne!(actual.id(), wrong_identity);
    admit_untyped_record(
        &content,
        &registry,
        wrong_identity,
        GraphInstanceRecord::DOMAIN,
        &actual.to_canonical_bytes(),
    );

    let error = plan_local_cas_reclamation(&content, &registry)
        .expect_err("the body cannot be adopted under a different record identity");

    assert!(error.to_string().contains("identity"), "{error}");
}

#[test]
fn a_registered_graph_with_a_missing_tree_pin_refuses_before_any_sweep() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let orphan = content
        .preserve(
            DigestDomain::FileContent,
            b"must not be swept on a partial walk",
        )
        .expect("preserves candidate bytes");
    let instance = graph_instance(
        digest(DigestDomain::Tree, b"tree bytes that were never stored"),
        b"definition",
    );
    let body = content
        .preserve(GraphInstanceRecord::DOMAIN, &instance.to_canonical_bytes())
        .expect("preserves the authoritative body");
    let mut transaction = registry.begin().expect("opens an admission");
    transaction
        .admit(instance.id(), body)
        .expect("stages the run root");
    transaction.finalize().expect("admits the run root");

    let error = plan_local_cas_reclamation(&content, &registry)
        .expect_err("a missing root must not be mistaken for unreachable content");

    assert!(error.to_string().contains("missing"), "{error}");
    assert!(content.load(&orphan.digest()).is_ok());
}

#[test]
fn a_corrupt_referenced_tree_refuses_before_any_candidate_is_removed() {
    let (_root, content) = project();
    let mut registry = MemoryRecordRegistry::new();
    let source_text = b"the pinned definition";
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    let tree = content
        .preserve(DigestDomain::Tree, b"not a canonical tree body")
        .expect("stores bytes whose Tree-domain digest is internally consistent");
    let instance = graph_instance(tree.digest(), source_text);
    content
        .preserve(DigestDomain::DefinitionText, source_text)
        .expect("preserves the exact pinned source text");
    content
        .preserve(
            DigestDomain::EffectiveConfiguration,
            configuration.canonical_bytes(),
        )
        .expect("preserves the effective configuration snapshot");
    let body = content
        .preserve(GraphInstanceRecord::DOMAIN, &instance.to_canonical_bytes())
        .expect("preserves the admitted root body");
    let orphan = content
        .preserve(
            DigestDomain::FileContent,
            b"must survive corrupt-tree refusal",
        )
        .expect("preserves a candidate that must not be swept");
    let mut transaction = registry.begin().expect("opens an admission");
    transaction
        .admit(instance.id(), body)
        .expect("stages the graph root");
    transaction.finalize().expect("admits the graph root");

    let error = apply_local_cas_reclamation(&content, &mut registry, &MemoryContentIndex::new())
        .expect_err("a reachable Tree must pass its canonical decoder before any sweep");

    assert!(matches!(error, LocalCasReclamationError::Storage(_)));
    assert!(error.to_string().contains("tree"), "{error}");
    assert!(content.load(&orphan.digest()).is_ok());
}

#[test]
fn non_content_physical_identity_refuses_the_complete_plan() {
    let (_root, content) = project();
    let unknown = giwri_domain::StorageObjectId::new("not-a-content-placement")
        .expect("a safe but non-content storage name");
    content
        .physical_objects()
        .put_if_absent(&unknown, b"not a CAS value")
        .expect("places an unexpected object");

    let error = plan_local_cas_reclamation(&content, &MemoryRecordRegistry::new())
        .expect_err("an unrecognized layout is not silently swept");

    assert!(error.to_string().contains("does not define"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_the_object_layout_refuses_apply_without_touching_its_target() {
    use std::os::unix::fs::symlink;

    let (root, content) = project();
    let outside = TempDir::new().expect("an outside target");
    let victim = outside.path().join("victim");
    std::fs::write(&victim, b"must remain untouched").expect("writes a victim sentinel");
    let object_root = root.path().join(".giwri/store/objects");
    symlink(outside.path(), object_root.join("outside-link"))
        .expect("places a link in the enumerated namespace");

    let mut registry = MemoryRecordRegistry::new();
    let index = MemoryContentIndex::new();
    let error = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect_err("the complete inventory refuses a symlink entry");

    assert_ne!(error.to_string(), "");
    assert_eq!(
        std::fs::read(&victim).expect("the outside sentinel remains"),
        b"must remain untouched"
    );
}

#[test]
fn inventory_disappearance_after_enumeration_is_reported_as_changed() {
    let (_root, content) = project();
    let payload = content
        .preserve(
            DigestDomain::FileContent,
            b"disappears between inventory and stat",
        )
        .expect("preserves an object");
    let identities = content
        .physical_objects()
        .stored_identities()
        .expect("enumerates the physical object");
    assert_eq!(identities.len(), 1);
    content
        .physical_objects()
        .remove(&identities[0])
        .expect("simulates an external removal");

    let error = verified_local_inventory_from(&content, &identities)
        .expect_err("a disappeared identity invalidates the inventory snapshot");

    assert!(matches!(
        error,
        LocalCasReclamationError::InventoryChanged(_)
    ));
    assert!(error.to_string().contains("inventory changed"));
    assert_eq!(
        identities[0],
        giwri_store::physical_identity(&payload.digest())
    );
}

#[test]
fn candidate_payload_total_rejects_u64_overflow() {
    let error = checked_payload_total([u64::MAX, 1]).expect_err("overflow is not saturating");

    assert!(matches!(
        error,
        LocalCasReclamationError::PayloadSizeOverflow
    ));
    assert!(error.to_string().contains("overflowed"));

    let candidates = vec![
        LocalCasReclamationCandidate::new(
            digest(DigestDomain::FileContent, b"large candidate"),
            u64::MAX,
        ),
        LocalCasReclamationCandidate::new(
            digest(DigestDomain::FileContent, b"one-byte candidate"),
            1,
        ),
    ];
    assert!(matches!(
        plan_from_candidates(0, 2, 0, candidates),
        Err(LocalCasReclamationError::PayloadSizeOverflow)
    ));
}

#[test]
fn index_discard_failure_refuses_before_removing_any_candidate() {
    let (_root, content) = project();
    let candidate = content
        .preserve(DigestDomain::FileContent, b"preserve on metadata refusal")
        .expect("preserves residue");
    let mut registry = MemoryRecordRegistry::new();
    let index = ActionIndex::new(DiscardAction::Fail);

    let error = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect_err("index metadata must be discardable before physical deletion");

    assert!(matches!(error, LocalCasReclamationError::IndexDiscard(_)));
    assert!(content.load(&candidate.digest()).is_ok());
}

#[test]
fn disappearance_during_removal_reports_a_zero_length_completed_prefix() {
    let (root, content) = project();
    let candidate = content
        .preserve(DigestDomain::FileContent, b"concurrent deletion")
        .expect("preserves residue");
    let mut registry = MemoryRecordRegistry::new();
    let index = ActionIndex::new(DiscardAction::Remove(local_object_path(
        &root,
        &candidate.digest(),
    )));

    let error = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect_err("the physical removal detects the disappeared candidate");

    match error {
        LocalCasReclamationError::RemovalInterrupted {
            removed_count,
            removed_payload_bytes,
            detail,
            ..
        } => {
            assert_eq!(removed_count, 0);
            assert_eq!(removed_payload_bytes, 0);
            assert!(detail.contains("disappeared"));
        }
        other => panic!("expected an interrupted removal, got {other}"),
    }
}

#[test]
fn physical_removal_error_reports_the_successful_prefix() {
    let (root, content) = project();
    let first = content
        .preserve(DigestDomain::FileContent, b"first candidate")
        .expect("preserves first residue");
    let second = content
        .preserve(DigestDomain::FileContent, b"second candidate")
        .expect("preserves second residue");
    let mut registry = MemoryRecordRegistry::new();
    let candidates = plan_local_cas_reclamation(&content, &registry)
        .expect("both valid objects are candidates")
        .candidates()
        .to_vec();
    assert_eq!(candidates.len(), 2);
    let first_candidate_bytes = candidates[0].payload_bytes();
    let target = local_object_path(&root, &candidates[1].digest());
    let index = ActionIndex::new(DiscardAction::ReplaceWithDirectory(target.clone()));

    let error = apply_local_cas_reclamation(&content, &mut registry, &index)
        .expect_err("removal refuses an unexpected directory at a candidate location");

    match error {
        LocalCasReclamationError::RemovalInterrupted {
            removed_count,
            removed_payload_bytes,
            detail,
            ..
        } => {
            assert_eq!(removed_count, 1);
            assert_eq!(removed_payload_bytes, first_candidate_bytes);
            assert_ne!(detail, "");
        }
        other => panic!("expected an interrupted removal, got {other}"),
    }
    assert!(
        std::fs::metadata(target)
            .expect("the injected directory remains")
            .is_dir()
    );
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.digest() == first.digest())
    );
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate.digest() == second.digest())
    );
}

#[test]
fn reclamation_error_display_and_source_are_complete() {
    use std::error::Error as _;

    let record = RecordId::generate(RecordKind::GraphInstance);
    let other_record = RecordId::generate(RecordKind::GraphInstance);
    let digest = digest(DigestDomain::FileContent, b"typed fixture");
    let identity = giwri_store::physical_identity(&digest);
    let storage_error = StoreError::new(
        "fixture",
        StoreErrorKind::UnwritableRecordRegistry("fixture refusal".to_owned()),
    );
    let converted: LocalCasReclamationError = storage_error.clone().into();
    assert!(matches!(converted, LocalCasReclamationError::Storage(_)));
    let errors = [
        LocalCasReclamationError::Storage(storage_error.clone()),
        LocalCasReclamationError::MalformedRecordBody {
            kind: RecordKind::GraphInstance,
            detail: "invalid body".to_owned(),
        },
        LocalCasReclamationError::BodyIdentityMismatch {
            admission: record,
            body: other_record,
        },
        LocalCasReclamationError::BodyDomainMismatch {
            record,
            expected: DigestDomain::GraphInstance,
            actual: DigestDomain::Activation,
        },
        LocalCasReclamationError::UnsupportedRecordFamily(RecordKind::Interment),
        LocalCasReclamationError::MissingReferencedObject(digest),
        LocalCasReclamationError::InventoryChanged(identity.clone()),
        LocalCasReclamationError::PayloadSizeOverflow,
        LocalCasReclamationError::IndexDiscard(storage_error),
        LocalCasReclamationError::RemovalInterrupted {
            identity,
            removed_count: 1,
            removed_payload_bytes: 7,
            detail: "filesystem refused removal".to_owned(),
        },
    ];

    for error in errors {
        assert_ne!(error.to_string(), "");
        if matches!(
            error,
            LocalCasReclamationError::Storage(_) | LocalCasReclamationError::IndexDiscard(_)
        ) {
            assert!(error.source().is_some());
        } else {
            assert!(error.source().is_none());
        }
    }
}

fn group_key() -> crate::GroupStopKey {
    crate::GroupStopKey::new(
        RecordId::generate(RecordKind::ExecutionContinuation),
        giwri_grammar::Name::new("suites").unwrap(),
        Vec::new(),
        vec![RecordId::generate(RecordKind::Activation)],
    )
    .unwrap()
}

/// A settlement claim whose staged objects were published, beside a
/// result: every bound object stays reachable, and only true residue is a
/// candidate. The same claim with its objects still in staging refuses the
/// whole plan rather than leave a dangling reference.
#[test]
fn a_settlement_claim_keeps_what_it_published_and_refuses_while_still_staged() {
    let (_root, content) = project();
    let registry = MemoryRecordRegistry::new();
    let key = group_key();
    let owner = key.scope_continuation();
    let slot = content
        .preserve(DigestDomain::FileContent, b"a published slot")
        .unwrap()
        .digest();
    let result_body = digest(DigestDomain::WakingResult, b"staged result body");
    let fate_body = digest(DigestDomain::ActivationResolution, b"staged fate body");
    let binding = crate::SettlementBinding::new(
        giwri_domain::WakingId::generate(),
        (RecordId::generate(RecordKind::WakingResult), result_body),
        (
            RecordId::generate(RecordKind::ActivationResolution),
            fate_body,
        ),
        [slot, result_body, fate_body],
    )
    .unwrap();
    let member = RecordId::generate(RecordKind::Activation);
    let claim = crate::MemberClaimRecord::settlement(
        RecordId::generate(RecordKind::MemberClaim),
        owner,
        key.clone(),
        member,
        binding,
    )
    .unwrap();
    let result = crate::GroupResultRecord::new(
        RecordId::generate(RecordKind::GroupResult),
        owner,
        key,
        vec![member],
        Vec::new(),
        None,
    )
    .unwrap();
    for (id, domain, bytes) in [
        (
            claim.id(),
            DigestDomain::MemberClaim,
            claim.to_canonical_bytes(),
        ),
        (
            result.id(),
            DigestDomain::GroupResult,
            result.to_canonical_bytes(),
        ),
    ] {
        admit_untyped_record(&content, &registry, id, domain, &bytes);
    }

    let pending = plan_local_cas_reclamation(&content, &registry).unwrap_err();
    assert!(
        matches!(pending, LocalCasReclamationError::PendingSettlement(id) if id == claim.id()),
        "{pending}"
    );
    assert!(pending.to_string().contains("resume the run first"));
    assert!(std::error::Error::source(&pending).is_none());

    // Publication puts the bound bodies in the CAS; now nothing is missing.
    for (domain, bytes) in [
        (DigestDomain::WakingResult, &b"staged result body"[..]),
        (DigestDomain::ActivationResolution, &b"staged fate body"[..]),
    ] {
        content.preserve(domain, bytes).unwrap();
    }
    let orphan = content
        .preserve(DigestDomain::FileContent, b"residue")
        .unwrap()
        .digest();
    let plan = plan_local_cas_reclamation(&content, &registry).unwrap();
    assert_eq!(
        plan.candidates()
            .iter()
            .map(LocalCasReclamationCandidate::digest)
            .collect::<Vec<_>>(),
        vec![orphan],
        "the published slot and both bound bodies stay reachable"
    );
}

#[test]
fn malformed_consumer_records_refuse_the_plan() {
    for (kind, domain) in [
        (RecordKind::GroupResult, DigestDomain::GroupResult),
        (RecordKind::MemberClaim, DigestDomain::MemberClaim),
        (
            RecordKind::ExpansionInstance,
            DigestDomain::ExpansionInstance,
        ),
        (RecordKind::MappedOccurrence, DigestDomain::MappedOccurrence),
        (RecordKind::GatherResolution, DigestDomain::GatherResolution),
    ] {
        let (_root, content) = project();
        let registry = MemoryRecordRegistry::new();
        admit_untyped_record(&content, &registry, RecordId::generate(kind), domain, b"{}");
        assert!(matches!(
            plan_local_cas_reclamation(&content, &registry),
            Err(LocalCasReclamationError::MalformedRecordBody { kind: found, .. }) if found == kind
        ));
    }
}
