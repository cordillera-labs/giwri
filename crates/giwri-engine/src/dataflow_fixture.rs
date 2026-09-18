//! Fixtures for the pre-Waking dataflow tests.
//!
//! Every helper here builds a *real* value through the ordinary path: content
//! is preserved into a real store, trees are canonical [`TreeRecord`]s, and a
//! resolution is decided by [`resolve_inputs`] rather than assembled by hand.
//! A fixture that fabricated a `ResolvedInputSet` directly would let a test pass
//! without the algebra ever having agreed to it.

use giwri_grammar::{AccessMode, Name, ViewPath};
use giwri_ritual::{EdgeBinding, ValueSource};
use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, RecordId, RecordKind, TreeEntry, TreeEntryKind,
    TreeRecord,
};
use giwri_store::{
    AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry, PhysicalObjectStore,
};

use crate::input_conflict::InputConflictFact;
use crate::input_resolution::{
    PredecessorValue, Resolution, ResolvedInputSet, RoutedInput, resolve_inputs,
};
use crate::projection::{Coherence, ImmutableValue, Overlap, Projection, compose};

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

pub(crate) fn projection(target: &str, value: ImmutableValue) -> Projection {
    Projection::new(
        ViewPath::new(target).expect("a valid view path"),
        value,
        AccessMode::Read,
    )
}

/// The overlap two projections produce, or `None` when they cohere.
///
/// Every arm of every fixture verdict is total and reachable, so a test that
/// asserts a contradiction and a test that asserts its absence use one helper
/// and neither can pass by never having been evaluated.
pub(crate) fn contradiction<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    first: &Projection,
    second: &Projection,
) -> Option<Overlap> {
    match compose(store, first, second).expect("composes") {
        Coherence::Contradict(overlap) => Some(overlap),
        Coherence::Agree | Coherence::Disjoint => None,
    }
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
pub(crate) fn routed(slot: &str, target: &str, value: ImmutableValue) -> RoutedInput {
    routed_from(provenance(), slot, target, value)
}

/// The same, with the predecessor's recorded identity pinned by the caller.
pub(crate) fn routed_from(
    provenance: RecordId,
    slot: &str,
    target: &str,
    value: ImmutableValue,
) -> RoutedInput {
    RoutedInput::new(
        binding(slot, target, ValueSource::Resolution),
        PredecessorValue::new(ValueSource::Resolution, provenance, name(slot), value)
            .expect("a resolution value"),
    )
    .expect("the binding declares exactly this value")
}

fn resolve<P: PhysicalObjectStore>(store: &ContentStore<P>, routed: &[RoutedInput]) -> Resolution {
    resolve_inputs(store, ActivationId::generate(), routed, None).expect("the store answers")
}

/// The set a resolution produces, or `None` when it conflicted instead.
pub(crate) fn coherent<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    routed: &[RoutedInput],
) -> Option<ResolvedInputSet> {
    reading(store, routed, None)
}

/// The same, additionally resolving one payload standard input.
pub(crate) fn reading<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    routed: &[RoutedInput],
    stdin: Option<crate::input_resolution::ResolvedStdin>,
) -> Option<ResolvedInputSet> {
    reading_at(store, ActivationId::generate(), routed, stdin)
}

/// The set a named Activation's resolution produces, for a caller that has to
/// name the Activation because a later record will name it too.
pub(crate) fn coherent_at<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    activation: ActivationId,
    routed: &[RoutedInput],
) -> Option<ResolvedInputSet> {
    reading_at(store, activation, routed, None)
}

/// The one place a resolution's two answers are turned into an option, so no
/// caller states the coherent-or-not distinction a second time.
pub(crate) fn reading_at<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    activation: ActivationId,
    routed: &[RoutedInput],
    stdin: Option<crate::input_resolution::ResolvedStdin>,
) -> Option<ResolvedInputSet> {
    match resolve_inputs(store, activation, routed, stdin).expect("the store answers") {
        Resolution::Coherent(set) => Some(set),
        Resolution::Conflicted(_) => None,
    }
}

/// The fact a resolution produces, or `None` when it cohered instead.
pub(crate) fn conflicted<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    routed: &[RoutedInput],
) -> Option<InputConflictFact> {
    match resolve(store, routed) {
        Resolution::Conflicted(fact) => Some(fact),
        Resolution::Coherent(_) => None,
    }
}

/// The smallest genuine contradiction: a broad tree and a narrower file that
/// disagrees with what the tree already holds there.
pub(crate) fn simple_conflict<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
) -> InputConflictFact {
    let held = file(store, b"{}");
    let other = file(store, b"{\"changed\":true}");
    let workspace = tree(store, &[("config.json", held)]);
    conflicted(
        store,
        &[
            routed("workspace", "/app", tree_value(workspace)),
            routed("config", "/app/config.json", file_value(other)),
        ],
    )
    .expect("a narrow value the broad tree contradicts")
}
