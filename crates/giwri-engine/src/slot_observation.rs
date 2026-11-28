//! Reading a Summon's declared result contract off the terminal execution view.
//!
//! `docs/authored-surface-schema.md`:
//!
//! > A **slot is a definition-local named semantic output in a producer's
//! > result contract**. […] `path` and `kind` describe **how the shell result
//! > is observed and validated**. They do not make `(snapshot, path)` the
//! > identity of the slot value.
//!
//! and the rule this module's shape exists for:
//!
//! > Slot observation is per slot. If a required slot path is absent, has the
//! > wrong kind, or fails its semantic adapter/validation (for example
//! > malformed collection JSON), that output contract can make the Waking
//! > `contract_failed`. Other declared slots may nevertheless have valid
//! > candidate values from the same attempt.
//!
//! Every slot is therefore observed, always, and one slot's failure is a value
//! rather than an early return. That is what lets a `contract_failed` Waking
//! still carry the candidate a downstream `evidence-from` binding will ask for
//! — a diagnosis Summon consuming the workspace of an implementation Summon
//! whose report slot was never written is the representative case, and it only
//! works if the workspace was observed anyway.
//!
//! # Semantic adapters need not retain the raw file-byte digest
//!
//! `file` and `tree` resolve to the canonical immutable value at the declared
//! path. `collection` does not: the path is an *adapter input*, the content
//! must be a single RFC 8259 JSON array, and what is preserved is the canonical
//! JCS encoding of that array under [`DigestDomain::CollectionValue`]. The
//! collection slot's identity therefore need not equal — and usually will not
//! equal — the raw file-byte digest of the JSON the producer wrote. JSONL is
//! not accepted: it is a concatenation of documents rather than one value, and
//! [`CanonicalJson::parse`] refuses trailing content for exactly that reason.
//! A `json` slot likewise preserves canonical JSON bytes, under its own
//! `JsonValue` domain, after checking the optional pinned shape.
//!
//! # Absent is not unreadable
//!
//! A slot whose path is not there is [`SlotFailure::Missing`] — an ordinary
//! contract outcome a consumer may declare. A slot whose path is there and
//! cannot be read is not: the engine failed to observe, which is
//! infrastructure, and [`SlotObservationError`] carries it out rather than
//! letting it masquerade as a declared output the workflow simply did not
//! produce.

use crate::execution_view::ExecutionView;
use crate::record_encoding::member;
use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::{Adapter, JsonShape, Name, SlotKind, SummonSlot};
use giwri_store::{ContentStore, PhysicalObjectStore, Preserved, StoreError};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};

use crate::capture_walk::{CaptureError, WholeRoot, preserve_root};

/// Why one declared slot yielded no candidate value.
///
/// The three variants are the three contract-failure codes the frozen detail
/// registry names, and there is no fourth: an engine that could not observe at
/// all is [`SlotObservationError`] instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotFailure {
    /// The declared path is not in the terminal view.
    Missing,
    /// The declared path is there and is something the declared kind is not.
    KindMismatch,
    /// The declared path is there and is the right kind, and the slot's
    /// semantic adapter refused its content.
    AdapterRefused(String),
}

impl fmt::Display for SlotFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("the declared path is not in the terminal view"),
            Self::KindMismatch => f.write_str("the declared path is not of the declared kind"),
            Self::AdapterRefused(detail) => write!(f, "the slot adapter refused: {detail}"),
        }
    }
}

/// The stable keyword each failure is recorded as.
impl SlotFailure {
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::KindMismatch => "kind_mismatch",
            Self::AdapterRefused(_) => "adapter_refused",
        }
    }

    /// The recorded keyword `value` names, or `None` when it names none.
    ///
    /// This answers with the keyword rather than with a [`SlotFailure`]
    /// because a recorded body states the keyword alone: the detail an
    /// adapter refusal carries is never written, so returning a
    /// [`Self::AdapterRefused`] would mean inventing prose no attempt
    /// produced. Derived from [`Self::keyword`] so the two spellings cannot
    /// drift.
    #[must_use]
    pub fn recorded_keyword(value: &str) -> Option<&'static str> {
        [
            Self::Missing,
            Self::KindMismatch,
            Self::AdapterRefused(String::new()),
        ]
        .into_iter()
        .map(|failure| failure.keyword())
        .find(|keyword| *keyword == value)
    }
}

/// One declared slot's observed candidate value.
///
/// A candidate is what the attempt produced for that slot. Whether it becomes
/// a downstream output is a separate question the `ActivationResolution`
/// answers, and a candidate from a failed attempt is retained evidence rather
/// than an output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotCandidate {
    slot: Name,
    kind: SlotKind,
    value: ContentDigest,
}

impl SlotCandidate {
    /// The candidate `value` observed for `slot` through its `kind` adapter.
    #[must_use]
    pub const fn new(slot: Name, kind: SlotKind, value: ContentDigest) -> Self {
        Self { slot, kind, value }
    }

    #[must_use]
    pub const fn slot(&self) -> &Name {
        &self.slot
    }

    #[must_use]
    pub const fn kind(&self) -> SlotKind {
        self.kind
    }

    /// The canonical immutable value this slot resolved to.
    #[must_use]
    pub const fn value(&self) -> ContentDigest {
        self.value
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string(self.kind.keyword())),
            member("value", CanonicalJson::string(self.value.to_string())),
        ])
    }
}

/// What one declared slot was observed to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotObservation {
    /// The adapter produced a candidate value.
    Satisfied(SlotCandidate),
    /// The adapter produced none, for a reason the contract names.
    Unsatisfied {
        /// The declared slot.
        slot: Name,
        /// Why it was not satisfied.
        failure: SlotFailure,
    },
}

impl SlotObservation {
    /// The observation `candidate` is.
    #[must_use]
    pub const fn satisfied(candidate: SlotCandidate) -> Self {
        Self::Satisfied(candidate)
    }

    /// The observation that `slot` was not satisfied, because of `failure`.
    #[must_use]
    pub const fn unsatisfied_by(slot: Name, failure: SlotFailure) -> Self {
        Self::Unsatisfied { slot, failure }
    }

    /// The declared slot this observes, satisfied or not.
    #[must_use]
    pub const fn slot(&self) -> &Name {
        match self {
            Self::Satisfied(candidate) => &candidate.slot,
            Self::Unsatisfied { slot, .. } => slot,
        }
    }

    /// The candidate value, when there is one.
    #[must_use]
    pub const fn candidate(&self) -> Option<&SlotCandidate> {
        match self {
            Self::Satisfied(candidate) => Some(candidate),
            Self::Unsatisfied { .. } => None,
        }
    }

    /// The slot and the reason, when this slot was not satisfied.
    #[must_use]
    pub const fn unsatisfied(&self) -> Option<(&Name, &SlotFailure)> {
        match self {
            Self::Satisfied(_) => None,
            Self::Unsatisfied { slot, failure } => Some((slot, failure)),
        }
    }

    /// The canonical rendering of this observation, keyed by slot name.
    #[must_use]
    pub fn to_canonical_member(&self) -> (String, CanonicalJson) {
        let value = match self {
            Self::Satisfied(candidate) => candidate.to_canonical_value(),
            Self::Unsatisfied { failure, .. } => {
                CanonicalJson::object_of_distinct_members(vec![member(
                    "unsatisfied",
                    CanonicalJson::string(failure.keyword()),
                )])
            }
        };
        member(self.slot().as_str(), value)
    }
}

/// The engine could not observe, which is never a contract outcome.
#[derive(Debug)]
pub enum SlotObservationError {
    /// A declared slot's path is there and could not be read.
    Unreadable {
        /// The declared slot.
        slot: Name,
        /// Where the view put it.
        path: PathBuf,
        /// What the operating system said.
        source: io::Error,
    },
    /// A slot's observed value could not be preserved.
    Storage(StoreError),
    /// A `tree` slot's directory could not be walked or preserved.
    Unwalkable {
        /// The declared slot.
        slot: Name,
        /// What the walk reported.
        source: Box<CaptureError>,
    },
}

impl fmt::Display for SlotObservationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { slot, path, source } => write!(
                f,
                "slot '{slot}' at {} could not be read: {source}",
                path.display()
            ),
            Self::Storage(error) => write!(f, "a slot value could not be preserved: {error}"),
            Self::Unwalkable { slot, source } => {
                write!(f, "slot '{slot}' could not be observed as a tree: {source}")
            }
        }
    }
}

impl std::error::Error for SlotObservationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable { source, .. } => Some(source),
            Self::Storage(error) => Some(error),
            Self::Unwalkable { source, .. } => Some(source.as_ref()),
        }
    }
}

impl From<StoreError> for SlotObservationError {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

/// Observes every declared **path** slot against the terminal view, in declared
/// order.
///
/// Every slot is observed whatever the others did. Classification — which reads
/// the observations — is somewhere else entirely.
///
/// A slot that adapts a *stream* is deliberately not observed here and is
/// absent from the result: its value was never in the view at all, and it comes
/// from [`observe_stream`] instead, which is handed the bytes its reader
/// captured. That is why the adapter is matched rather than unwrapped — the
/// absent path is a real state of a valid Summon now, not an invariant to
/// assert.
///
/// # Errors
///
/// Returns [`SlotObservationError`] only when the engine could not observe: a
/// path that is there and unreadable, a tree that could not be walked, or a
/// value that could not be preserved. A slot the contract simply did not
/// satisfy is a [`SlotFailure`] in the returned observations, never an error.
///
/// # Panics
///
/// Panics only if an invalid command Summon reaches execution with a slot that
/// declares neither adapter; definition validation excludes that state.
pub fn observe_slots<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    view: &ExecutionView,
    slots: &BTreeMap<Name, SummonSlot>,
) -> Result<Vec<SlotObservation>, SlotObservationError> {
    let mut observed = Vec::with_capacity(slots.len());
    for (name, slot) in slots {
        match &slot.adapter {
            Some(Adapter::Path(path)) => {
                let host = view.host_path(path);
                observed.push(observe_one(store, name, slot, &host)?);
            }
            Some(Adapter::Stream(_)) => {}
            None => panic!("a command Summon slot declares one adapter"),
        }
    }
    Ok(observed)
}

/// Observes the one stream slot `name` declares, from the `bytes` its reader
/// captured.
///
/// The two kinds a stream slot may declare differ in exactly one place, and the
/// difference is deliberate. An **empty** capture is a value in both:
///
/// - `file` resolves to the empty file value, which is what an empty file
///   always resolves to;
/// - `collection` resolves to the empty collection `[]` — and *only* for the
///   stream adapter. The path adapter keeps its existing rule, where an
///   existing empty file is [`SlotFailure::AdapterRefused`]. The asymmetry is
///   intended: a file that exists and holds nothing is a producer that wrote
///   something wrong, while a command that printed nothing is a command that
///   found nothing, and those are different facts about the world.
///
/// A malformed collection is the one and only [`SlotFailure`] a stream slot
/// produces. It cannot be `Missing` — the stream was there — and it cannot be
/// `KindMismatch`, because a stream has no node kind to mismatch.
///
/// # Errors
///
/// Returns [`SlotObservationError::Storage`] when the value could not be
/// preserved, which is the engine failing to observe rather than the contract
/// failing to be satisfied.
pub fn observe_stream<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    kind: SlotKind,
    bytes: &[u8],
) -> Result<SlotObservation, SlotObservationError> {
    observe_stream_value(store, name, kind, None, bytes)
}

/// Observe a stream under its complete authored slot contract, including a
/// JSON shape when one is declared.
pub fn observe_stream_slot<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    slot: &SummonSlot,
    bytes: &[u8],
) -> Result<SlotObservation, SlotObservationError> {
    observe_stream_value(store, name, slot.kind, slot.shape.as_ref(), bytes)
}

fn observe_stream_value<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    kind: SlotKind,
    shape: Option<&JsonShape>,
    bytes: &[u8],
) -> Result<SlotObservation, SlotObservationError> {
    match kind {
        SlotKind::File => {
            let preserved = store.preserve(DigestDomain::FileContent, bytes)?;
            Ok(candidate(name, SlotKind::File, &preserved))
        }
        SlotKind::Collection => {
            // Zero bytes is the empty collection. Parsing "" would refuse, and
            // refusing it would make "the command found nothing" a contract
            // failure — which is the one thing this adapter exists to
            // distinguish from "the command wrote something wrong".
            let parsed = if bytes.is_empty() {
                CanonicalJson::array(std::iter::empty())
            } else {
                match CanonicalJson::parse(bytes) {
                    Ok(parsed) if parsed.items().is_some() => parsed,
                    Ok(_) => {
                        return Ok(adapter_refused(
                            name,
                            "a collection is one JSON array, and this stream is not one".to_owned(),
                        ));
                    }
                    Err(error) => return Ok(adapter_refused(name, error.to_string())),
                }
            };
            let preserved =
                store.preserve(DigestDomain::CollectionValue, &parsed.to_canonical_bytes())?;
            Ok(candidate(name, SlotKind::Collection, &preserved))
        }
        SlotKind::Json => observe_json_bytes(store, name, shape, bytes),
        // Definition validation refuses `kind = "tree"` on a stream slot: a
        // byte stream has no directory structure to be observed as one. The
        // arm exists because the vocabulary is closed, and it says what it
        // would mean rather than pretending it could happen.
        SlotKind::Tree => Ok(adapter_refused(
            name,
            "a byte stream has no directory structure to be observed as a tree".to_owned(),
        )),
    }
}

/// Observes the one slot `name` declares at `host`.
fn observe_one<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    slot: &SummonSlot,
    host: &Path,
) -> Result<SlotObservation, SlotObservationError> {
    // The node itself is inspected rather than what it might point at: a
    // symlink is not a file and is not a directory, and following it would
    // let a slot claim a value from outside the scope that declared it.
    let metadata = match std::fs::symlink_metadata(host) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(SlotObservation::unsatisfied_by(
                name.clone(),
                SlotFailure::Missing,
            ));
        }
        Err(source) => {
            return Err(SlotObservationError::Unreadable {
                slot: name.clone(),
                path: host.to_path_buf(),
                source,
            });
        }
    };

    match slot.kind {
        SlotKind::File => observe_file(store, name, host, &metadata),
        SlotKind::Tree => observe_tree(store, name, host, &metadata),
        SlotKind::Collection => observe_collection(store, name, host, &metadata),
        SlotKind::Json => observe_json(store, name, slot.shape.as_ref(), host, &metadata),
    }
}

/// A `file` slot resolves to the canonical value of the bytes at its path.
// clone-accepted: the is_file check and read_declared prelude are repeated in observe_collection so each slot kind reads as one straight function from metadata to value; a shared file-shaped prelude would split file and collection around four lines
fn observe_file<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    host: &Path,
    metadata: &Metadata,
) -> Result<SlotObservation, SlotObservationError> {
    if !metadata.is_file() {
        return Ok(kind_mismatch(name));
    }
    let bytes = read_declared(name, host)?;
    let preserved = store.preserve(DigestDomain::FileContent, &bytes)?;
    Ok(candidate(name, SlotKind::File, &preserved))
}

/// A `tree` slot resolves to the canonical Merkle value of the directory at its
/// path, through the one canonical filesystem walk.
fn observe_tree<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    host: &Path,
    metadata: &Metadata,
) -> Result<SlotObservation, SlotObservationError> {
    if !metadata.is_dir() {
        return Ok(kind_mismatch(name));
    }
    // A slot declares a whole subtree with no boundary of its own: the
    // boundary that mattered was the binding algebra, which already decided
    // what is in the view at all.
    let preserved = preserve_root(store, host, WholeRoot).map_err(|source| {
        SlotObservationError::Unwalkable {
            slot: name.clone(),
            source: Box::new(source),
        }
    })?;
    Ok(candidate(name, SlotKind::Tree, &preserved))
}

/// A `collection` slot's path is an adapter input, and the value it resolves to
/// is the canonical encoding of the one JSON array it holds.
// clone-accepted: same metadata check and read as observe_file; the collection path diverges immediately into the adapter parse and is kept whole
fn observe_collection<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    host: &Path,
    metadata: &Metadata,
) -> Result<SlotObservation, SlotObservationError> {
    if !metadata.is_file() {
        return Ok(kind_mismatch(name));
    }
    let bytes = read_declared(name, host)?;
    let parsed = match CanonicalJson::parse(&bytes) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(adapter_refused(name, error.to_string())),
    };
    if parsed.items().is_none() {
        return Ok(adapter_refused(
            name,
            "a collection is one JSON array, and this document is not one".to_owned(),
        ));
    }
    let preserved = store.preserve(DigestDomain::CollectionValue, &parsed.to_canonical_bytes())?;
    Ok(candidate(name, SlotKind::Collection, &preserved))
}

fn observe_json<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    shape: Option<&JsonShape>,
    host: &Path,
    metadata: &Metadata,
) -> Result<SlotObservation, SlotObservationError> {
    if !metadata.is_file() {
        return Ok(kind_mismatch(name));
    }
    let bytes = read_declared(name, host)?;
    observe_json_bytes(store, name, shape, &bytes)
}

fn observe_json_bytes<P: PhysicalObjectStore>(
    store: &ContentStore<P>,
    name: &Name,
    shape: Option<&JsonShape>,
    bytes: &[u8],
) -> Result<SlotObservation, SlotObservationError> {
    let parsed = match CanonicalJson::parse(bytes) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(adapter_refused(name, error.to_string())),
    };
    if let Some(shape) = shape
        && let Err(violation) = shape.validate(&parsed)
    {
        return Ok(adapter_refused(
            name,
            format!("JSON shape violation: {violation:?}"),
        ));
    }
    let preserved = store.preserve(DigestDomain::JsonValue, &parsed.to_canonical_bytes())?;
    Ok(candidate(name, SlotKind::Json, &preserved))
}

/// Reads a declared path that is known to be there and of the right kind, so
/// anything that goes wrong now is the engine's rather than the contract's.
fn read_declared(name: &Name, host: &Path) -> Result<Vec<u8>, SlotObservationError> {
    std::fs::read(host).map_err(|source| SlotObservationError::Unreadable {
        slot: name.clone(),
        path: host.to_path_buf(),
        source,
    })
}

fn candidate(name: &Name, kind: SlotKind, preserved: &Preserved) -> SlotObservation {
    SlotObservation::satisfied(SlotCandidate::new(name.clone(), kind, preserved.digest()))
}

fn kind_mismatch(name: &Name) -> SlotObservation {
    SlotObservation::unsatisfied_by(name.clone(), SlotFailure::KindMismatch)
}

fn adapter_refused(name: &Name, detail: String) -> SlotObservation {
    SlotObservation::unsatisfied_by(name.clone(), SlotFailure::AdapterRefused(detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execution_view::ResolvedScope;
    use giwri_grammar::{BindingKind, ViewPath};
    use giwri_store::AssumedDurable;
    use giwri_store::MemoryObjectStore;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical slot name")
    }

    fn view_path(value: &str) -> ViewPath {
        ViewPath::new(value).expect("an absolute view path")
    }

    /// A view whose one scope is the whole of `root`, so a declared slot path
    /// resolves to an ordinary path beneath it.
    fn view(root: &Path) -> ExecutionView {
        ExecutionView::new(
            root.to_path_buf(),
            vec![ResolvedScope::new(
                ViewPath::root(),
                BindingKind::Create,
                root.to_path_buf(),
            )],
            Vec::new(),
        )
    }

    /// A `tree` slot observes the whole subtree the binding algebra already
    /// carved. It takes no project Capture grant, and the boundary it does
    /// take says so by name rather than by whatever a `Default` happened to
    /// mean — which, under the allowlist, would be "capture nothing".
    #[test]
    fn a_tree_slot_observes_the_whole_subtree_it_was_pointed_at() {
        let store = store();
        let root = tempfile::TempDir::new().expect("a temporary root");
        fs::create_dir(root.path().join("nested")).expect("the fixture directory");
        fs::write(root.path().join("nested/leaf"), b"leaf\n").expect("written");
        fs::write(root.path().join("top"), b"top\n").expect("written");

        let metadata = fs::metadata(root.path()).expect("the fixture root is readable");
        let observed = observe_tree(&store, &name("snapshot"), root.path(), &metadata)
            .expect("the tree slot observes");
        let candidate = observed
            .candidate()
            .expect("a readable directory is a candidate value");
        let listed: Vec<String> = store
            .load_tree(&candidate.value())
            .expect("the preserved tree loads")
            .entries()
            .iter()
            .map(|entry| entry.name().to_owned())
            .collect();
        assert_eq!(listed, vec!["nested".to_owned(), "top".to_owned()]);
    }

    fn slots(declared: &[(&str, &str, SlotKind)]) -> BTreeMap<Name, SummonSlot> {
        declared
            .iter()
            .map(|(slot, path, kind)| {
                (
                    name(slot),
                    SummonSlot {
                        adapter: Some(giwri_grammar::Adapter::Path(view_path(path))),
                        kind: *kind,
                        shape: None,
                    },
                )
            })
            .collect()
    }

    fn observe(
        store: &Store,
        root: &Path,
        declared: &[(&str, &str, SlotKind)],
    ) -> Vec<SlotObservation> {
        observe_slots(store, &view(root), &slots(declared)).expect("the engine could observe")
    }

    fn failure_of(observations: &[SlotObservation], slot: &str) -> SlotFailure {
        observations
            .iter()
            .find(|observation| observation.slot().as_str() == slot)
            .expect("the slot was observed")
            .unsatisfied()
            .expect("the slot was not satisfied")
            .1
            .clone()
    }

    fn value_of(observations: &[SlotObservation], slot: &str) -> ContentDigest {
        observations
            .iter()
            .find(|observation| observation.slot().as_str() == slot)
            .expect("the slot was observed")
            .candidate()
            .expect("the slot was satisfied")
            .value()
    }

    #[test]
    fn a_file_slot_resolves_to_the_canonical_value_of_its_bytes() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        fs::write(scratch.path().join("report.txt"), b"the report").unwrap();

        let observed = observe(
            &store,
            scratch.path(),
            &[("report", "/report.txt", SlotKind::File)],
        );
        assert_eq!(observed.len(), 1);
        let candidate = observed[0].candidate().expect("the file is there");
        assert_eq!(candidate.slot(), &name("report"));
        assert_eq!(candidate.kind(), SlotKind::File);
        assert_eq!(
            candidate.value(),
            ContentDigest::compute(DigestDomain::FileContent, b"the report")
        );
        assert!(store.contains(&candidate.value()).unwrap());
        assert_eq!(observed[0].unsatisfied(), None);
    }

    #[test]
    fn a_tree_slot_resolves_to_the_canonical_merkle_value_of_its_directory() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        let workspace = scratch.path().join("workspace");
        fs::create_dir_all(workspace.join("nested")).unwrap();
        fs::write(workspace.join("nested/one.txt"), b"one").unwrap();

        let observed = observe(
            &store,
            scratch.path(),
            &[("workspace", "/workspace", SlotKind::Tree)],
        );
        let candidate = observed[0].candidate().expect("the directory is there");
        assert_eq!(candidate.kind(), SlotKind::Tree);
        assert!(store.load_tree(&candidate.value()).is_ok());

        // The whole view is an ordinary tree slot, and nothing about that is a
        // second mechanism.
        let whole = observe(&store, scratch.path(), &[("all", "/", SlotKind::Tree)]);
        assert!(whole[0].candidate().is_some());
    }

    /// The collection adapter's identity is the canonical array, not the bytes
    /// the producer happened to write.
    #[test]
    fn a_collection_slot_resolves_to_the_canonical_array_rather_than_its_bytes() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        let authored = b"[ 2, 1, {\"b\":1,\"a\":2} ]\n";
        fs::write(scratch.path().join("items.json"), authored).unwrap();

        let observed = observe(
            &store,
            scratch.path(),
            &[("items", "/items.json", SlotKind::Collection)],
        );
        let candidate = observed[0].candidate().expect("the document is an array");
        assert_eq!(candidate.kind(), SlotKind::Collection);
        assert_eq!(
            candidate.value(),
            ContentDigest::compute(DigestDomain::CollectionValue, br#"[2,1,{"a":2,"b":1}]"#),
            "the slot value is the canonical collection, in the collection domain"
        );
        assert_ne!(
            candidate.value(),
            ContentDigest::compute(DigestDomain::FileContent, authored),
            "and is deliberately not the raw file-byte digest"
        );

        // Two producers writing the same array with different whitespace and
        // member order converge on one identity.
        fs::write(scratch.path().join("other.json"), br#"[2,1,{"a":2,"b":1}]"#).unwrap();
        let other = observe(
            &store,
            scratch.path(),
            &[("items", "/other.json", SlotKind::Collection)],
        );
        assert_eq!(value_of(&other, "items"), candidate.value());
    }

    #[test]
    fn a_collection_that_is_not_one_json_array_is_an_adapter_refusal() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        let cases = [
            ("jsonl.json", "{\"a\":1}\n{\"a\":2}\n"),
            ("truncated.json", "[1, 2"),
            ("object.json", "{\"a\":1}"),
            ("scalar.json", "7"),
            ("string.json", "\"not an array\""),
            ("null.json", "null"),
            ("empty.json", ""),
            ("repeated.json", "[{\"a\":1,\"a\":2}]"),
        ];
        for (file, content) in cases {
            fs::write(scratch.path().join(file), content).unwrap();
        }

        for (file, content) in cases {
            let declared = format!("/{file}");
            let observed = observe(
                &store,
                scratch.path(),
                &[("items", &declared, SlotKind::Collection)],
            );
            let failure = failure_of(&observed, "items");
            assert_eq!(
                failure.keyword(),
                "adapter_refused",
                "{content:?} is not a collection and must be refused as one"
            );
            assert!(
                failure.to_string().contains("the slot adapter refused: "),
                "and the refusal says what was wrong"
            );
        }

        // The one that is a collection, to prove the assertions above can fail.
        fs::write(scratch.path().join("good.json"), "[]").unwrap();
        let good = observe(
            &store,
            scratch.path(),
            &[("items", "/good.json", SlotKind::Collection)],
        );
        assert!(
            good[0].candidate().is_some(),
            "an empty array is a collection"
        );
    }

    #[test]
    fn a_declared_path_that_is_not_there_is_missing_for_every_kind() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        for kind in [
            SlotKind::File,
            SlotKind::Tree,
            SlotKind::Collection,
            SlotKind::Json,
        ] {
            let observed = observe(&store, scratch.path(), &[("absent", "/nowhere", kind)]);
            assert_eq!(
                failure_of(&observed, "absent"),
                SlotFailure::Missing,
                "for {kind}"
            );
        }
    }

    /// The kind is where the file-or-directory truth lives, so a path is
    /// checked against what it declared rather than against how it is spelled.
    #[test]
    fn a_declared_path_of_another_kind_is_a_mismatch_rather_than_a_value() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        fs::create_dir(scratch.path().join("directory")).unwrap();
        fs::write(scratch.path().join("file.txt"), b"[]").unwrap();
        std::os::unix::fs::symlink("file.txt", scratch.path().join("link")).unwrap();

        let cases = [
            ("/directory", SlotKind::File),
            ("/directory", SlotKind::Collection),
            ("/directory", SlotKind::Json),
            ("/file.txt", SlotKind::Tree),
            // A symlink is neither, however it resolves: following it would
            // let a slot claim a value from outside its declared scope.
            ("/link", SlotKind::File),
            ("/link", SlotKind::Tree),
            ("/link", SlotKind::Collection),
        ];
        for (path, kind) in cases {
            let observed = observe(&store, scratch.path(), &[("slot", path, kind)]);
            assert_eq!(
                failure_of(&observed, "slot"),
                SlotFailure::KindMismatch,
                "for {path} as {kind}"
            );
        }
    }

    /// The load-bearing independence rule: one slot failing never stops
    /// another from yielding the candidate a consumer of the failure will bind.
    #[test]
    fn one_slots_failure_leaves_every_other_slots_candidate_intact() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        let workspace = scratch.path().join("workspace");
        fs::create_dir(&workspace).unwrap();
        fs::write(workspace.join("source.rs"), b"fn main() {}").unwrap();
        fs::write(scratch.path().join("items.json"), b"[1]").unwrap();
        fs::create_dir(scratch.path().join("wrong")).unwrap();

        let observed = observe(
            &store,
            scratch.path(),
            &[
                ("items", "/items.json", SlotKind::Collection),
                ("report", "/report.txt", SlotKind::File),
                ("shape", "/wrong", SlotKind::File),
                ("workspace", "/workspace", SlotKind::Tree),
            ],
        );

        assert_eq!(observed.len(), 4, "every declared slot is observed");
        assert_eq!(failure_of(&observed, "report"), SlotFailure::Missing);
        assert_eq!(failure_of(&observed, "shape"), SlotFailure::KindMismatch);
        assert!(
            store.contains(&value_of(&observed, "workspace")).unwrap(),
            "the workspace candidate is preserved despite the report never being written"
        );
        assert!(store.contains(&value_of(&observed, "items")).unwrap());
    }

    /// A path that is there and cannot be read is the engine's failure, never
    /// a contract outcome a consumer could declare.
    #[test]
    fn an_unreadable_declared_path_is_infrastructure_rather_than_a_contract_outcome() {
        let scratch = tempfile::tempdir().unwrap();
        let store = store();
        let secret = scratch.path().join("secret.json");
        fs::write(&secret, b"[1]").unwrap();
        fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();
        // A privileged test runner can read it anyway; the assertions below
        // would then be vacuous, so fail loudly rather than pass quietly.
        assert!(
            fs::read(&secret).is_err(),
            "this test requires a runner that cannot read a mode-000 file"
        );

        for kind in [SlotKind::File, SlotKind::Collection] {
            let error = observe_slots(
                &store,
                &view(scratch.path()),
                &slots(&[("secret", "/secret.json", kind)]),
            )
            .expect_err("the engine could not observe");
            assert!(
                matches!(error, SlotObservationError::Unreadable { .. }),
                "an unreadable path is not a contract outcome: {error}"
            );
            assert!(error.to_string().contains(&format!(
                "slot 'secret' at {} could not be read",
                secret.display()
            )));
            assert!(std::error::Error::source(&error).is_some());
        }

        // A path GIWRI cannot even ask about is the same failure one step
        // earlier: the node is not absent, the engine simply cannot see it.
        let opaque = scratch.path().join("opaque");
        fs::create_dir(&opaque).unwrap();
        fs::write(opaque.join("report.txt"), b"unreachable").unwrap();
        fs::set_permissions(&opaque, fs::Permissions::from_mode(0o000)).unwrap();
        let unstattable = observe_slots(
            &store,
            &view(scratch.path()),
            &slots(&[("report", "/opaque/report.txt", SlotKind::File)]),
        )
        .expect_err("the engine could not ask about the path at all");
        assert!(
            matches!(unstattable, SlotObservationError::Unreadable { .. }),
            "an unaskable path is not a missing one: {unstattable}"
        );
        fs::set_permissions(&opaque, fs::Permissions::from_mode(0o755)).unwrap();

        let unwalkable = scratch.path().join("closed");
        fs::create_dir(&unwalkable).unwrap();
        fs::write(unwalkable.join("inside"), b"x").unwrap();
        fs::set_permissions(&unwalkable, fs::Permissions::from_mode(0o000)).unwrap();
        let error = observe_slots(
            &store,
            &view(scratch.path()),
            &slots(&[("closed", "/closed", SlotKind::Tree)]),
        )
        .expect_err("the walk could not enter");
        assert!(matches!(error, SlotObservationError::Unwalkable { .. }));
        assert!(
            error
                .to_string()
                .contains("could not be observed as a tree")
        );
        assert!(std::error::Error::source(&error).is_some());
        fs::set_permissions(&unwalkable, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_summon_declaring_no_slots_observes_nothing_rather_than_failing() {
        let scratch = tempfile::tempdir().unwrap();
        assert_eq!(
            observe(&store(), scratch.path(), &[]),
            [] as [crate::slot_observation::SlotObservation; 0]
        );
    }

    #[test]
    fn every_observation_renders_as_a_member_keyed_by_its_slot_name() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"value");
        let satisfied =
            SlotObservation::satisfied(SlotCandidate::new(name("report"), SlotKind::File, digest));
        let (key, value) = satisfied.to_canonical_member();
        assert_eq!(key, "report");
        assert_eq!(
            String::from_utf8(value.to_canonical_bytes()).unwrap(),
            format!(r#"{{"kind":"file","value":"{digest}"}}"#)
        );

        for (failure, keyword) in [
            (SlotFailure::Missing, "missing"),
            (SlotFailure::KindMismatch, "kind_mismatch"),
            (
                SlotFailure::AdapterRefused("not an array".to_owned()),
                "adapter_refused",
            ),
        ] {
            assert_eq!(failure.keyword(), keyword);
            assert_ne!(failure.to_string(), "");
            let (key, value) =
                SlotObservation::unsatisfied_by(name("report"), failure).to_canonical_member();
            assert_eq!(key, "report");
            assert_eq!(
                String::from_utf8(value.to_canonical_bytes()).unwrap(),
                format!(r#"{{"unsatisfied":"{keyword}"}}"#)
            );
        }

        assert!(format!("{satisfied:?}").contains("Satisfied"));
        assert_eq!(satisfied.clone(), satisfied);
    }

    #[test]
    fn a_storage_failure_while_preserving_a_slot_value_is_infrastructure() {
        let error = SlotObservationError::from(StoreError::new(
            "a-content-identity",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        assert!(matches!(error, SlotObservationError::Storage(_)));
        assert!(error.to_string().contains("could not be preserved"));
        assert!(std::error::Error::source(&error).is_some());
    }

    /// The stream adapter's own rules, which differ from the path adapter's in
    /// exactly one place and say so.
    #[test]
    fn a_stream_slot_observes_its_bytes_by_its_declared_kind() {
        let store = store();

        let value = observe_stream(&store, &name("said"), SlotKind::File, b"the value")
            .expect("the engine observed it");
        assert_eq!(
            store.load(&value.candidate().unwrap().value()).unwrap(),
            b"the value"
        );

        let empty_file = observe_stream(&store, &name("said"), SlotKind::File, b"")
            .expect("the engine observed it");
        assert_eq!(
            store
                .load(&empty_file.candidate().unwrap().value())
                .unwrap(),
            b"",
            "an empty stream is the empty file value"
        );

        let empty_collection = observe_stream(&store, &name("said"), SlotKind::Collection, b"")
            .expect("the engine observed it");
        assert_eq!(
            store
                .load(&empty_collection.candidate().unwrap().value())
                .unwrap(),
            b"[]",
            "a command that printed nothing found nothing, which is the empty collection"
        );

        let array = observe_stream(&store, &name("said"), SlotKind::Collection, b"[2, 1]")
            .expect("the engine observed it");
        assert_eq!(
            store.load(&array.candidate().unwrap().value()).unwrap(),
            b"[2,1]",
            "and a collection is recorded canonically"
        );

        // The only `SlotFailure` a stream produces, in both of its shapes.
        for malformed in [b"not an array".as_slice(), b"{\"a\":1}".as_slice()] {
            let refused = observe_stream(&store, &name("said"), SlotKind::Collection, malformed)
                .expect("the engine observed it");
            assert_eq!(
                refused.unsatisfied().map(|(_, failure)| failure.keyword()),
                Some(SlotFailure::AdapterRefused(String::new()).keyword()),
                "for {malformed:?}"
            );
        }

        // Definition validation refuses this, and the arm still says what it
        // would mean rather than pretending it could happen.
        let treeless = observe_stream(&store, &name("said"), SlotKind::Tree, b"anything")
            .expect("the engine observed it");
        assert_eq!(
            treeless.unsatisfied().map(|(_, failure)| failure.keyword()),
            Some(SlotFailure::AdapterRefused(String::new()).keyword())
        );
    }

    #[test]
    fn json_slots_canonicalize_and_check_the_same_shape_for_path_and_stream() {
        let store = store();
        let shape = JsonShape::Object {
            fields: BTreeMap::from([(
                name("verdict"),
                JsonShape::Enum {
                    values: ["done".to_owned(), "revise".to_owned()].into(),
                },
            )]),
        };
        let stream_slot = SummonSlot {
            adapter: Some(Adapter::Stream(giwri_grammar::StreamSlot {
                stream: giwri_grammar::StreamName::Stdout,
                limit: None,
            })),
            kind: SlotKind::Json,
            shape: Some(shape.clone()),
        };
        let stream = observe_stream_slot(
            &store,
            &name("assessment"),
            &stream_slot,
            br#"{ "verdict" : "done" }"#,
        )
        .unwrap();
        let digest = stream.candidate().unwrap().value();
        assert_eq!(digest.domain(), DigestDomain::JsonValue);
        assert_eq!(store.load(&digest).unwrap(), br#"{"verdict":"done"}"#);
        assert_ne!(
            digest,
            ContentDigest::compute(DigestDomain::CollectionValue, br#"{"verdict":"done"}"#),
        );

        let root = tempfile::TempDir::new().unwrap();
        fs::write(
            root.path().join("assessment.json"),
            br#"{"verdict":"done"}"#,
        )
        .unwrap();
        let path_slot = SummonSlot {
            adapter: Some(Adapter::Path(view_path("/assessment.json"))),
            kind: SlotKind::Json,
            shape: Some(shape),
        };
        let path = observe_slots(
            &store,
            &view(root.path()),
            &BTreeMap::from([(name("assessment"), path_slot)]),
        )
        .unwrap();
        assert_eq!(path[0].candidate().unwrap().value(), digest);

        for bad in [
            b"".as_slice(),
            br#"{"verdict":"unknown"}"#.as_slice(),
            br#"{"other":"done"}"#.as_slice(),
        ] {
            let refused =
                observe_stream_slot(&store, &name("assessment"), &stream_slot, bad).unwrap();
            assert!(matches!(
                refused.unsatisfied(),
                Some((_, SlotFailure::AdapterRefused(_)))
            ));
        }
    }

    /// A command Summon slot declares one adapter, and definition validation
    /// refuses one that declares neither. The arm says so rather than
    /// inventing a path.
    #[test]
    #[should_panic(expected = "a command Summon slot declares one adapter")]
    fn a_command_slot_with_no_adapter_is_a_state_validation_excludes() {
        let store = store();
        let scratch = tempfile::tempdir().unwrap();
        let view = ExecutionView::new(scratch.path().to_path_buf(), Vec::new(), Vec::new());
        let mut slots = BTreeMap::new();
        slots.insert(
            name("said"),
            SummonSlot {
                adapter: None,
                kind: SlotKind::File,
                shape: None,
            },
        );
        drop(observe_slots(&store, &view, &slots));
    }

    /// A stream slot is absent from the path-slot observations: its value was
    /// never in the view at all.
    #[test]
    fn a_stream_slot_is_not_observed_against_the_terminal_view() {
        let store = store();
        let scratch = tempfile::tempdir().unwrap();
        let view = ExecutionView::new(scratch.path().to_path_buf(), Vec::new(), Vec::new());
        let mut slots = BTreeMap::new();
        slots.insert(
            name("said"),
            SummonSlot {
                adapter: Some(Adapter::Stream(giwri_grammar::StreamSlot {
                    stream: giwri_grammar::StreamName::Stdout,
                    limit: None,
                })),
                kind: SlotKind::File,
                shape: None,
            },
        );
        assert_eq!(
            observe_slots(&store, &view, &slots).expect("nothing was there to fail"),
            [] as [crate::slot_observation::SlotObservation; 0]
        );
    }
}
