//! Fixtures for the pre-Waking dataflow tests.
//!
//! Every helper here builds a *real* value through the ordinary path: content
//! is preserved into a real store, trees are canonical [`TreeRecord`]s, and a
//! resolution is decided by [`resolve_inputs`] rather than assembled by hand.
//! A fixture that fabricated a `ResolvedInputSet` directly would let a test pass
//! without the algebra ever having agreed to it.

use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, RecordId, RecordKind, TreeEntry, TreeEntryKind,
    TreeRecord,
};
use giwri_grammar::{AccessMode, Name, ViewPath};
use giwri_ritual::{EdgeBinding, ValueSource};
use giwri_store::{
    AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry, PhysicalObjectStore,
};

use crate::input_resolution::{BoundInput, PredecessorValue, ResolvedInputSet, resolve_inputs};
use crate::projection::ImmutableValue;

pub(crate) fn store() -> (
    ContentStore<AssumedDurable<MemoryObjectStore>>,
    MemoryRecordRegistry,
) {
    (
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
        MemoryRecordRegistry::new(),
    )
}

/// Preserves one file payload and returns its content identity.
pub(crate) fn file<P: PhysicalObjectStore>(store: &ContentStore<P>, bytes: &[u8]) -> ContentDigest {
    store
        .preserve(DigestDomain::FileContent, bytes)
        .expect("a payload preserves")
        .digest()
}

/// Preserves one canonical directory over already-preserved children.
///
/// A child's own domain says what kind of entry it is, so a fixture never has
/// to state a kind that could disagree with the digest beside it.
pub(crate) fn tree<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    entries: &[(&str, ContentDigest)],
) -> ContentDigest {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    let record = TreeRecord::new(sorted.iter().map(|(name, child)| {
        let kind = if child.domain() == DigestDomain::Tree {
            TreeEntryKind::Directory
        } else {
            TreeEntryKind::File
        };
        TreeEntry::new(*name, kind, *child).expect("a canonical entry")
    }))
    .expect("a canonical tree");

    // Every child is already preserved; `preserve_tree` wants that proof.
    let children: Vec<_> = sorted
        .iter()
        .map(|(_, child)| {
            store
                .preserve(
                    child.domain(),
                    &store.load(child).expect("the child is preserved"),
                )
                .expect("re-preserving identical bytes converges")
        })
        .collect();
    store
        .preserve_tree(&record, &children)
        .expect("a tree preserves")
        .digest()
}

pub(crate) fn tree_value(content: ContentDigest) -> ImmutableValue {
    ImmutableValue::tree(content).expect("a tree value")
}

pub(crate) fn file_value(content: ContentDigest) -> ImmutableValue {
    ImmutableValue::file(content).expect("a file value")
}

pub(crate) fn name(value: &str) -> Name {
    Name::new(value).expect("a valid name")
}

pub(crate) fn binding(slot: &str, target: &str, source: ValueSource) -> EdgeBinding {
    EdgeBinding {
        slot: name(slot),
        source,
        target: ViewPath::new(target).expect("a valid view path"),
        access: AccessMode::Read,
    }
}

/// A fresh `ActivationResolution` identity standing in for one recorded
/// predecessor.
pub(crate) fn provenance() -> RecordId {
    RecordId::generate(RecordKind::ActivationResolution)
}

/// One binding paired with the value a fresh predecessor supplies for it.
pub(crate) fn bound(slot: &str, target: &str, value: ImmutableValue) -> BoundInput {
    bound_from(provenance(), slot, target, value)
}

/// The same, with the predecessor's recorded identity pinned by the caller.
pub(crate) fn bound_from(
    provenance: RecordId,
    slot: &str,
    target: &str,
    value: ImmutableValue,
) -> BoundInput {
    BoundInput::new(
        binding(slot, target, ValueSource::Resolution),
        PredecessorValue::new(ValueSource::Resolution, provenance, name(slot), value)
            .expect("a resolution value"),
    )
    .expect("the binding declares exactly this value")
}

/// The set a resolution produces, or `None` when its targets overlap.
pub(crate) fn resolved_set(bound: &[BoundInput]) -> Option<ResolvedInputSet> {
    reading(bound, None)
}

/// The same, additionally resolving one payload standard input.
pub(crate) fn reading(
    bound: &[BoundInput],
    stdin: Option<crate::input_resolution::ResolvedStdin>,
) -> Option<ResolvedInputSet> {
    reading_at(ActivationId::generate(), bound, stdin)
}

/// The set a named Activation's resolution produces, for a caller that has to
/// name the Activation because a later record will name it too.
pub(crate) fn resolved_set_at(
    activation: ActivationId,
    bound: &[BoundInput],
) -> Option<ResolvedInputSet> {
    reading_at(activation, bound, None)
}

/// The one place a resolution's answer is turned into an option, so no caller
/// states the disjoint-or-not distinction a second time.
pub(crate) fn reading_at(
    activation: ActivationId,
    bound: &[BoundInput],
    stdin: Option<crate::input_resolution::ResolvedStdin>,
) -> Option<ResolvedInputSet> {
    resolve_inputs(activation, bound, stdin).ok()
}
