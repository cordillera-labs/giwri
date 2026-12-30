//! The one logical universe of immutable content.
//!
//! Files, trees, normalized definitions, retained evidence, population values,
//! and the canonical bodies of authority-bearing records are all the same kind
//! of thing here: bytes named by a [`ContentDigest`], preserved once, verified
//! on the way out. Nothing above this layer knows where they physically went.
//!
//! Two operations carry the weight:
//!
//! - **Preserve** returns only after the backend's durability barrier has
//!   completed, so a returned [`Preserved`] means the value survives process
//!   crash, operating-system crash, reset, and power loss for as long as the
//!   storage stack honours the primitives the adapter relies on.
//! - **Load** verifies the bytes against the identity that named them before
//!   returning them. A mismatch is an integrity failure and is reported as one;
//!   the store never substitutes different bytes under a digest and never
//!   quietly repairs one.
//!
//! [`Preserved`] is the reason those two operations are enough. It is an
//! unforgeable token: nothing outside this module can build one, and the only
//! way to obtain one is a Preserve that completed durably. When the record
//! registry arrives it will accept `Preserved` — not a bare digest — for every
//! newly referenced value, which turns *Preserve before Record* from a rule
//! somebody has to remember into a rule the compiler enforces.
//!
//! Physical naming lives here too, in [`physical_identity`], because the
//! mapping from logical identity to physical identity belongs to the layer that
//! owns logical identity. Adapters receive an opaque identity and are free to
//! store it however they like; what they must never do is let their storage
//! arrangement become part of what a `ContentDigest` means.

use crate::content_index::{ContentDescriptor, ContentIndex};
use crate::durability::{DurabilityObservation, FailPoint};
use crate::object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore,
};
use crate::preserve_observation::{
    PreserveObservation, PreserveObservationHandle, PreserveObserver,
};
use crate::record_registry::PreservedContent;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, ContentRef, DigestDomain, StorageObjectId, render_bare_hex};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Hex characters in the shard segment of a deterministic placement.
const PLACEMENT_SHARD_HEX: usize = 2;
/// Hex characters in the remainder segment of a deterministic placement.
const PLACEMENT_REMAINDER_HEX: usize = 64 - PLACEMENT_SHARD_HEX;

/// The physical identity under which a logical value is stored.
///
/// The name is the digest's domain, then the first byte of the digest, then the
/// rest: three segments that a filesystem adapter can turn into a shallow tree
/// and that an adapter with no notion of directories can use whole. The split
/// is a physical-naming convenience and carries no semantics. Nothing derives
/// meaning from it, nothing parses it back, and changing it would change where
/// objects live without changing what any `ContentDigest` identifies.
///
/// # Panics
///
/// Cannot panic in practice: a rendered digest is a non-empty run of lowercase
/// hexadecimal, slashes, and the domain's own stable name, so it always
/// satisfies identifier canonicality. The assertion is kept rather than
/// silently coerced because a violation would mean a core identity type had
/// changed underneath the storage layer.
#[must_use]
pub fn physical_identity(digest: &ContentDigest) -> StorageObjectId {
    let hex = render_bare_hex(digest.bytes());
    let (shard, remainder) = hex.split_at(PLACEMENT_SHARD_HEX);
    let rendered = format!("{}/{shard}/{remainder}", digest.domain().as_str());
    StorageObjectId::new(rendered).expect("a rendered content digest is a canonical identifier")
}

/// The inverse of [`physical_identity`]: the logical identity one deterministic
/// whole-object placement names.
///
/// The `<domain>/<shard>/<remainder>` split is read back here, beside the one
/// place it is written, so the two directions can never drift apart: the
/// domain parse accepts only a domain's own stable name, the bare parse
/// accepts only the one lowercase rendering [`render_bare_hex`] produces, and
/// re-joining what they accepted reproduces the placement byte for byte. An
/// identity that is not such a placement is reported as an unexpected store
/// entry rather than guessed at.
///
/// # Errors
///
/// Returns [`StoreErrorKind::UnexpectedStoreEntry`] when `object` does not
/// have the canonical deterministic whole-object placement shape, or when its
/// domain/digest spelling is not recognized.
pub fn digest_from_physical_identity(object: &StorageObjectId) -> StoreResult<ContentDigest> {
    let mut parts = object.as_str().split('/');
    let domain_text = parts.next().unwrap_or_default();
    let shard = parts.next().unwrap_or_default();
    let remainder = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || shard.len() != PLACEMENT_SHARD_HEX
        || remainder.len() != PLACEMENT_REMAINDER_HEX
    {
        return Err(unexpected_object(object));
    }
    let domain: DigestDomain = domain_text.parse().map_err(|_| unexpected_object(object))?;
    let bare: ContentRef = format!("{shard}{remainder}")
        .parse()
        .map_err(|_| unexpected_object(object))?;
    Ok(ContentDigest::from_blake3_bytes(domain, *bare.bytes()))
}

fn unexpected_object(object: &StorageObjectId) -> StoreError {
    StoreError::new(
        object.to_string(),
        StoreErrorKind::UnexpectedStoreEntry(object.to_string()),
    )
}

/// Proof that Preserve completed durably for one content identity.
///
/// A value of this type can only come from a successful
/// [`ContentStore::preserve`]. It is not constructible anywhere else, including
/// elsewhere in this crate, so a caller cannot assemble one from a digest it
/// merely happens to know. Nor can a store mint one over an adapter that does
/// not claim [`ObjectStoreProperty::DurableAfterAck`]: Preserve refuses first,
/// so the proof is only ever produced behind a durability barrier the adapter
/// has promised to cross.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Preserved(ContentDigest);

impl Preserved {
    /// The content identity whose durable preservation this proves.
    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.0
    }

    /// A token for a value whose Preserve never happened.
    ///
    /// This exists so that the registry's defensive existence check can be
    /// tested at all. The structural guarantee makes the state it produces
    /// unreachable through the public API, and a defence that cannot be reached
    /// cannot be shown to work; forging the token from inside the crate is the
    /// only way to put a durable adapter in front of a body that is not there.
    /// It is compiled out of every shipped build.
    #[cfg(test)]
    pub(crate) const fn forged_for(digest: ContentDigest) -> Self {
        Self(digest)
    }
}

/// Refuses, before any byte is written, a Preserve of `digest` through an
/// adapter whose `capabilities` do not claim
/// [`ObjectStoreProperty::DurableAfterAck`].
///
/// # Errors
///
/// Returns [`StoreErrorKind::DurabilityNotClaimed`] located at `digest`.
fn require_durability_claim(
    capabilities: ObjectStoreCapabilities,
    digest: &ContentDigest,
) -> StoreResult<()> {
    if capabilities.claims(ObjectStoreProperty::DurableAfterAck) {
        Ok(())
    } else {
        Err(StoreError::new(
            digest.to_string(),
            StoreErrorKind::DurabilityNotClaimed,
        ))
    }
}

/// The logical content-addressed store, over one physical adapter.
#[derive(Debug)]
pub struct ContentStore<P: PhysicalObjectStore> {
    objects: P,
    observation: DurabilityObservation,
    preserve_observer: Option<PreserveObservationHandle>,
    index: Option<Arc<dyn ContentIndex>>,
}

impl<P: PhysicalObjectStore> ContentStore<P> {
    /// A content store over `objects` that nobody is watching.
    #[must_use]
    pub fn new(objects: P) -> Self {
        Self::observed_by(objects, DurabilityObservation::unobserved())
    }

    /// A content store over `objects` whose acknowledgement boundary
    /// `observation` watches.
    ///
    /// Passing the same observation to the physical adapter makes one recorder
    /// see the whole insertion, from the first physical byte to the moment the
    /// caller is told it is durable.
    #[must_use]
    pub fn observed_by(objects: P, observation: DurabilityObservation) -> Self {
        Self {
            objects,
            observation,
            preserve_observer: None,
            index: None,
        }
    }

    /// Attaches an ephemeral observer for successfully acknowledged Preserve
    /// operations.
    ///
    /// The observer is called once per successful operation with the submitted
    /// logical bytes, payload bytes newly retained under a content identity,
    /// and timing measurements. The retained-payload count is not a measure of
    /// physical writes or allocated disk space. No observation is persisted.
    #[must_use]
    pub fn with_preserve_observer(mut self, observer: Arc<dyn PreserveObserver>) -> Self {
        self.preserve_observer = Some(PreserveObservationHandle::by(observer));
        self
    }

    /// Attaches a rebuildable content-index collaborator.
    ///
    /// The index never joins the durability contract: Preserve acknowledges
    /// exactly as it does without one, and the descriptor install is a
    /// best-effort follow-on after the barrier. A store with no index, or
    /// with one that cannot answer, differs only in how quickly a bare-hex
    /// lookup later finds the value. The one exception is a same-hex
    /// collision between distinct canonical digests, which is an integrity
    /// failure Preserve surfaces rather than swallows.
    #[must_use]
    pub fn with_index(mut self, index: Arc<dyn ContentIndex>) -> Self {
        self.index = Some(index);
        self
    }

    /// The physical adapter underneath.
    ///
    /// This is the unverified seam: bytes obtained through it have not been
    /// checked against any content identity. Ordinary engine semantics use
    /// [`Self::load`], which does. Administrative maintenance, forensics, and
    /// tests that need to arrange physical damage use this.
    #[must_use]
    pub const fn physical_objects(&self) -> &P {
        &self.objects
    }

    /// Preserves `bytes` as a canonical value of `domain`, returning only once
    /// the value is durable.
    ///
    /// Preserving the same value twice converges: the second call returns the
    /// same identity without disturbing the stored object.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::DurabilityNotClaimed`], before any byte is
    /// written, when the physical adapter does not claim
    /// [`ObjectStoreProperty::DurableAfterAck`]: an adapter that cannot
    /// promise the bytes survive a crash cannot complete a Preserve, whatever
    /// its write returned. Otherwise returns whatever storage failure prevented
    /// the value from becoming durable, or
    /// [`StoreErrorKind::DurabilityInterrupted`] when an observer stopped the
    /// insertion at a named boundary.
    pub fn preserve(&self, domain: DigestDomain, bytes: &[u8]) -> StoreResult<Preserved> {
        let preserve_started = self.preserve_observer.as_ref().map(|_| Instant::now());
        let hashing_started = self.preserve_observer.as_ref().map(|_| Instant::now());
        let digest = ContentDigest::compute(domain, bytes);
        let hashing_duration = hashing_started.map_or(Duration::ZERO, |started| started.elapsed());
        require_durability_claim(self.objects.capabilities(), &digest)?;
        let adapter_started = self.preserve_observer.as_ref().map(|_| Instant::now());
        let outcome = self
            .objects
            .put_if_absent(&physical_identity(&digest), bytes)?;
        let adapter_duration = adapter_started.map_or(Duration::ZERO, |started| started.elapsed());
        self.observation
            .pass(FailPoint::BeforeAcknowledgement, &digest.to_string())?;
        if let Some(index) = &self.index {
            // Best-effort follow-on the acknowledgement law does not wait on:
            // the value is durable and merely unindexed on an ordinary index
            // failure, and the next bare-hex resolution repairs it from
            // deterministic placement. Only the identity-conflict exception
            // [`ContentIndex::install_best_effort`] keeps can surface here.
            index.install_best_effort(&ContentDescriptor::whole(digest))?;
        }
        if let (Some(observer), Some(started)) = (&self.preserve_observer, preserve_started) {
            let logical_bytes_submitted = bytes.len();
            let newly_retained_payload_bytes = if outcome.stored() {
                logical_bytes_submitted
            } else {
                0
            };
            observer.preserved(PreserveObservation::new(
                digest,
                logical_bytes_submitted,
                newly_retained_payload_bytes,
                outcome,
                hashing_duration,
                adapter_duration,
                started.elapsed(),
            ));
        }
        Ok(Preserved(digest))
    }

    /// The value `digest` names, verified against `digest` before it is
    /// returned.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::MissingContent`] when nothing is preserved
    /// under this identity, [`StoreErrorKind::ContentDigestMismatch`] when the
    /// stored bytes are not the bytes it names, or the underlying storage
    /// failure when the adapter could not answer.
    pub fn load(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>> {
        match self.objects.get(&physical_identity(digest))? {
            None => Err(StoreError::new(
                digest.to_string(),
                StoreErrorKind::MissingContent,
            )),
            Some(bytes) if digest.verifies(&bytes) => Ok(bytes),
            Some(_) => Err(StoreError::new(
                digest.to_string(),
                StoreErrorKind::ContentDigestMismatch,
            )),
        }
    }

    /// Whether anything is stored under `digest`.
    ///
    /// Presence is not preservation and not authority. This answers that some
    /// bytes exist under the identity; it does not promise they are durable,
    /// does not verify them, and never establishes that anything historical
    /// was recorded.
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the adapter cannot answer.
    pub fn contains(&self, digest: &ContentDigest) -> StoreResult<bool> {
        self.objects.contains(&physical_identity(digest))
    }

    /// How many bytes are stored under `digest`, or `None` when nothing is.
    ///
    /// Like [`Self::contains`], this verifies nothing: it is what a listing
    /// says of a value without reading it.
    ///
    /// # Errors
    ///
    /// Returns the underlying storage failure when the adapter cannot answer.
    pub fn size(&self, digest: &ContentDigest) -> StoreResult<Option<u64>> {
        let stat = self.objects.stat(&physical_identity(digest))?;
        Ok(stat.map(ObjectStat::size_bytes))
    }
}

impl<P: PhysicalObjectStore + Send + Sync> PreservedContent for ContentStore<P> {
    fn preserve_body(&self, domain: DigestDomain, bytes: &[u8]) -> StoreResult<Preserved> {
        self.preserve(domain, bytes)
    }

    fn holds_body(&self, digest: &ContentDigest) -> StoreResult<bool> {
        self.contains(digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assumed_durable::AssumedDurable;
    use crate::durability::RecordingDurability;
    use crate::local_objects::LocalObjectStore;
    use crate::memory_objects::MemoryObjectStore;
    use crate::object_store::{
        ObjectStat, ObjectStoreCapabilities, PhysicalObjectStore, PutOutcome,
    };
    use crate::preserve_observation::RecordingPreserveObserver;
    use crate::store_error::assert_kind;
    use std::sync::Arc;
    use tempfile::TempDir;

    use crate::content_index::MemoryContentIndex;

    /// The fast semantic fixture: memory, with durability *assumed* so that
    /// Preserve can be exercised at all. Nothing here is evidence about crash
    /// survival; the tests over `observed_local` are.
    fn memory() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// The seam the durability contract becomes load-bearing at: an adapter
    /// that does not claim `DurableAfterAck` cannot complete a Preserve, so
    /// no `Preserved` — and therefore no registry admission — can ever rest
    /// on `MemoryObjectStore` as it honestly defines itself.
    #[test]
    fn an_adapter_that_does_not_claim_durability_cannot_mint_a_preserved_proof() {
        let store = ContentStore::new(MemoryObjectStore::new());
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"never durable");

        let refused = store
            .preserve(DigestDomain::FileContent, b"never durable")
            .expect_err("a non-durable adapter cannot complete a Preserve");
        assert_eq!(refused.kind(), &StoreErrorKind::DurabilityNotClaimed);
        assert_eq!(refused.location(), digest.to_string());
        assert!(
            !store.contains(&digest).expect("answers"),
            "the refusal happens before any byte is written"
        );
        assert!(
            store.physical_objects().is_empty(),
            "nothing reached the adapter"
        );

        let through_the_trait: &dyn PreservedContent = &store;
        assert_eq!(
            through_the_trait
                .preserve_body(DigestDomain::FileContent, b"never durable")
                .expect_err("the registry-facing view refuses identically")
                .kind(),
            &StoreErrorKind::DurabilityNotClaimed
        );
        assert!(
            !through_the_trait.holds_body(&digest).expect("answers"),
            "and holds nothing, because nothing was ever written"
        );
        assert_eq!(
            store
                .load(&digest)
                .expect_err("reading what was refused is an ordinary miss")
                .kind(),
            &StoreErrorKind::MissingContent
        );
    }

    #[test]
    fn an_attached_index_learns_each_acknowledged_descriptor() {
        let index = Arc::new(MemoryContentIndex::new());
        let store = memory().with_index(index.clone());

        let preserved = store
            .preserve(DigestDomain::FileContent, b"indexed on the way out")
            .expect("preserves");

        let descriptor = ContentDescriptor::whole(preserved.digest());
        assert_eq!(
            index.lookup(&descriptor.key()).expect("answers"),
            Some(descriptor),
            "the acknowledged value's descriptor reaches the collaborator"
        );
    }

    #[test]
    fn an_index_that_cannot_answer_never_touches_the_acknowledgement() {
        /// An index that refuses everything, so best-effort means what it
        /// says: the Preserve acknowledgement owes this collaborator nothing.
        #[derive(Debug)]
        struct RefusingIndex;

        impl ContentIndex for RefusingIndex {
            fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
                Err(StoreError::new(
                    descriptor.key(),
                    StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
                ))
            }

            fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
                Err(StoreError::new(
                    key.to_owned(),
                    StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
                ))
            }

            fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
                Err(StoreError::new(
                    "content-index",
                    StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
                ))
            }

            fn discard(&self, key: &str) -> StoreResult<()> {
                Err(StoreError::new(
                    key.to_owned(),
                    StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
                ))
            }

            fn clear(&self) -> StoreResult<()> {
                Err(StoreError::new(
                    "content-index",
                    StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
                ))
            }
        }

        let store = memory().with_index(Arc::new(RefusingIndex));

        let preserved = store
            .preserve(DigestDomain::FileContent, b"acknowledged regardless")
            .expect("the acknowledgement law does not wait on lookup metadata");
        assert_eq!(
            store.load(&preserved.digest()).expect("loads"),
            b"acknowledged regardless"
        );

        // The refusals themselves, so the helper's honesty is evidence
        // rather than assumption.
        assert!(RefusingIndex.lookup("00").is_err());
        assert!(RefusingIndex.enumerate().is_err());
        assert!(RefusingIndex.discard("00").is_err());
        assert!(RefusingIndex.clear().is_err());
    }

    #[test]
    fn a_same_hex_collision_in_the_index_is_surfaced_not_swallowed() {
        let index = Arc::new(MemoryContentIndex::new());
        let store = memory().with_index(index.clone());

        // The same 256 bits under another domain: exactly the collision the
        // descriptor semantics refuse to resolve by picking one.
        let file = ContentDigest::compute(DigestDomain::FileContent, b"colliding bits");
        let imposter = ContentDigest::from_blake3_bytes(DigestDomain::Tree, *file.bytes());
        index
            .install(&ContentDescriptor::whole(imposter))
            .expect("seeds the conflicting descriptor");

        let surfaced = store
            .preserve(DigestDomain::FileContent, b"colliding bits")
            .expect_err("a collision is an integrity failure, not a lookup inconvenience");
        assert_eq!(surfaced.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(
            store
                .load(&file)
                .expect("the value itself is already durable"),
            b"colliding bits"
        );
    }

    /// A content store on disk, beside the observer watching it.
    fn observed_local(
        root: &TempDir,
        observer: &Arc<RecordingDurability>,
    ) -> ContentStore<LocalObjectStore> {
        let observation = DurabilityObservation::by(observer.clone());
        let objects = LocalObjectStore::observed_by(root.path(), observation.clone())
            .expect("creates the object layout");
        ContentStore::observed_by(objects, observation)
    }

    #[test]
    fn a_value_preserved_in_any_domain_loads_back_exactly() {
        let store = memory();

        for domain in DigestDomain::ALL {
            let bytes = format!("a value of the {domain} domain").into_bytes();
            let preserved = store.preserve(domain, &bytes).expect("preserves");

            assert_eq!(preserved.digest().domain(), domain);
            assert_eq!(store.load(&preserved.digest()).expect("loads"), bytes);
            assert!(store.contains(&preserved.digest()).expect("answers"));
        }

        assert_eq!(
            store.physical_objects().len(),
            DigestDomain::ALL.len(),
            "each domain's value is a distinct physical object"
        );
    }

    #[test]
    fn preserve_observer_distinguishes_submitted_from_newly_retained_payload() {
        let observer = Arc::new(RecordingPreserveObserver::new());
        let store = memory().with_preserve_observer(observer.clone());

        let first = store
            .preserve(DigestDomain::FileContent, b"same bytes")
            .expect("first call preserves");
        let second = store
            .preserve(DigestDomain::FileContent, b"same bytes")
            .expect("repeat converges");
        let third = store
            .preserve(DigestDomain::FileContent, b"other")
            .expect("distinct call preserves");

        assert_eq!(first.digest(), second.digest());
        assert_ne!(first.digest(), third.digest());

        let observations = observer.observations();
        assert_eq!(observations.len(), 3);
        assert_eq!(observations[0].digest(), first.digest());
        assert_eq!(observations[0].logical_bytes_submitted(), 10);
        assert_eq!(observations[0].newly_retained_payload_bytes(), 10);
        assert_eq!(observations[0].outcome(), PutOutcome::Stored);
        assert_eq!(observations[1].digest(), second.digest());
        assert_eq!(observations[1].logical_bytes_submitted(), 10);
        assert_eq!(observations[1].newly_retained_payload_bytes(), 0);
        assert_eq!(observations[1].outcome(), PutOutcome::AlreadyPresent);
        assert_eq!(observations[2].logical_bytes_submitted(), 5);
        assert_eq!(observations[2].newly_retained_payload_bytes(), 5);
        assert_eq!(observations[2].outcome(), PutOutcome::Stored);
    }

    #[test]
    fn preserve_observer_does_not_report_a_call_interrupted_before_acknowledgement() {
        let durability = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeAcknowledgement,
        ));
        let metrics = Arc::new(RecordingPreserveObserver::new());
        let store = ContentStore::observed_by(
            AssumedDurable::new(MemoryObjectStore::new()),
            DurabilityObservation::by(durability),
        )
        .with_preserve_observer(metrics.clone());
        let digest =
            ContentDigest::compute(DigestDomain::FileContent, b"durable but unacknowledged");

        assert_eq!(
            store
                .preserve(DigestDomain::FileContent, b"durable but unacknowledged")
                .expect_err("the injected interruption stops acknowledgement")
                .kind(),
            &StoreErrorKind::DurabilityInterrupted(FailPoint::BeforeAcknowledgement)
        );
        assert!(store.contains(&digest).expect("answers"));
        assert_eq!(
            metrics.observations(),
            [] as [crate::PreserveObservation; 0]
        );
    }

    #[test]
    fn preserving_the_same_value_twice_converges_on_one_identity() {
        let store = memory();

        let first = store
            .preserve(DigestDomain::FileContent, b"the bones remember")
            .expect("preserves");
        let second = store
            .preserve(DigestDomain::FileContent, b"the bones remember")
            .expect("converges");

        assert_eq!(first, second);
        assert_eq!(first.digest(), second.digest());
        assert_eq!(store.physical_objects().len(), 1);
        assert!(format!("{first:?}").contains("Preserved"));
    }

    #[test]
    fn equal_bytes_in_different_domains_never_share_a_physical_object() {
        let store = memory();

        let file = store
            .preserve(DigestDomain::FileContent, b"identical bytes")
            .expect("preserves");
        let tree = store
            .preserve(DigestDomain::Tree, b"identical bytes")
            .expect("preserves");

        assert_ne!(file.digest(), tree.digest());
        assert_ne!(
            physical_identity(&file.digest()),
            physical_identity(&tree.digest())
        );
        assert_eq!(store.physical_objects().len(), 2);
        assert!(
            !store
                .contains(&ContentDigest::compute(
                    DigestDomain::CollectionValue,
                    b"identical bytes"
                ))
                .expect("answers"),
            "a digest of a domain nothing was preserved in names nothing"
        );
    }

    #[test]
    fn an_identity_nothing_was_preserved_under_is_missing_content() {
        let store = memory();
        let never = ContentDigest::compute(DigestDomain::Tree, b"never preserved");

        assert!(!store.contains(&never).expect("answers"));
        let missing = store.load(&never).expect_err("nothing is stored here");
        assert_eq!(missing.location(), never.to_string());
        assert_eq!(missing.kind(), &StoreErrorKind::MissingContent);
    }

    #[test]
    fn bytes_that_do_not_verify_are_an_integrity_failure_not_a_substitution() {
        let store = memory();
        let claimed = ContentDigest::compute(DigestDomain::FileContent, b"the honest value");
        store
            .physical_objects()
            .put_if_absent(&physical_identity(&claimed), b"a different value")
            .expect("plants damaged bytes at the honest identity");

        assert!(
            store.contains(&claimed).expect("answers"),
            "presence must be established, or absence would explain the failure"
        );
        let corrupted = store
            .load(&claimed)
            .expect_err("bytes are verified before they are returned");
        assert_eq!(corrupted.location(), claimed.to_string());
        assert_eq!(corrupted.kind(), &StoreErrorKind::ContentDigestMismatch);
    }

    #[test]
    fn physical_names_are_a_shallow_tree_that_carries_no_meaning() {
        let digest = ContentDigest::compute(DigestDomain::NormalizedDefinition, b"a definition");
        let rendered = physical_identity(&digest);
        let segments: Vec<&str> = rendered.as_str().split('/').collect();

        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0], "normalized-definition");
        assert_eq!(segments[1].len(), 2);
        assert_eq!(segments[2].len(), 62);
        let hex: String = segments[1..].concat();
        assert!(hex.chars().all(|character| character.is_ascii_hexdigit()));
        assert!(hex.chars().all(|character| !character.is_ascii_uppercase()));
        assert!(
            digest.to_string().ends_with(&hex),
            "the name renders the same digest bytes the identity does"
        );
    }

    #[test]
    fn a_physical_name_that_is_not_a_deterministic_placement_is_refused() {
        let remainder = "a".repeat(PLACEMENT_REMAINDER_HEX);
        for name in [
            "file-content".to_owned(),
            "file-content/ab".to_owned(),
            format!("file-content/ab/{remainder}/extra"),
            format!("file-content/abc/{}", "a".repeat(61)),
            format!("gruel/ab/{remainder}"),
            format!("file-content/ab/{}", "z".repeat(PLACEMENT_REMAINDER_HEX)),
            format!("file-content/AB/{remainder}"),
        ] {
            let object = StorageObjectId::new(name.clone()).expect("a nameable entry");
            let refused = digest_from_physical_identity(&object)
                .expect_err("an identity that is not a placement is never guessed at");
            assert_eq!(
                refused.kind(),
                &StoreErrorKind::UnexpectedStoreEntry(name.clone()),
                "{name}"
            );
            assert_eq!(refused.location(), name);
        }

        let digest = ContentDigest::compute(DigestDomain::Tree, b"a placement that reads back");
        assert_eq!(
            digest_from_physical_identity(&physical_identity(&digest)).expect("reads back"),
            digest,
            "the inverse map reproduces exactly the identity the forward map rendered"
        );
    }

    #[test]
    fn one_preserve_crosses_every_durability_boundary_in_order() {
        let root = TempDir::new().expect("a temporary directory");
        let observer = Arc::new(RecordingDurability::watching());
        let store = observed_local(&root, &observer);

        let preserved = store
            .preserve(DigestDomain::FileContent, b"durable bytes")
            .expect("preserves");

        assert_eq!(
            observer.reached(),
            FailPoint::ALL.to_vec(),
            "the insertion must cross every named boundary, in the contract's order"
        );
        assert_eq!(
            store.load(&preserved.digest()).expect("loads"),
            b"durable bytes"
        );
    }

    #[test]
    fn a_converging_preserve_acknowledges_only_after_the_barrier() {
        let root = TempDir::new().expect("a temporary directory");
        let observer = Arc::new(RecordingDurability::watching());
        let store = observed_local(&root, &observer);
        store
            .preserve(DigestDomain::FileContent, b"durable bytes")
            .expect("preserves");

        let converged = store
            .preserve(DigestDomain::FileContent, b"durable bytes")
            .expect("converges");

        assert_eq!(
            observer.reached().split_off(FailPoint::ALL.len()),
            vec![
                FailPoint::BeforeDurabilityBarrier,
                FailPoint::AfterDurabilityBarrier,
                FailPoint::BeforeAcknowledgement,
            ],
            "a Preserve that converges is still durable before it acknowledges"
        );
        assert_eq!(
            store.load(&converged.digest()).expect("loads"),
            b"durable bytes"
        );
    }

    #[test]
    fn an_interruption_at_any_boundary_leaves_a_state_that_is_never_half_an_object() {
        for point in FailPoint::ALL {
            let root = TempDir::new().expect("a temporary directory");
            let observer = Arc::new(RecordingDurability::aborting_at(point));
            let digest = {
                let store = observed_local(&root, &observer);
                let interrupted = store
                    .preserve(DigestDomain::FileContent, b"interrupted bytes")
                    .expect_err("the observer stops the insertion");
                assert_eq!(
                    interrupted.kind(),
                    &StoreErrorKind::DurabilityInterrupted(point),
                    "the interruption must name the boundary it happened at"
                );
                assert_eq!(
                    observer.reached().last(),
                    Some(&point),
                    "nothing may happen after the boundary that stopped the insertion"
                );
                ContentDigest::compute(DigestDomain::FileContent, b"interrupted bytes")
            };

            // Whatever survived, a store opened fresh over the same directory
            // must classify it as one of exactly two valid recovered states.
            let recovered = ContentStore::new(
                LocalObjectStore::create(root.path()).expect("reopens the object layout"),
            );
            let installed = point >= FailPoint::AfterLogicalInstall;
            assert_eq!(
                recovered.contains(&digest).expect("answers"),
                installed,
                "an insertion stopped {point} leaves the value {installed} present"
            );
            if installed {
                assert_eq!(
                    recovered
                        .load(&digest)
                        .expect("the recovered value verifies"),
                    b"interrupted bytes",
                    "a value that survived must verify; a half-object is never valid"
                );
            } else {
                assert_eq!(
                    recovered
                        .load(&digest)
                        .expect_err("nothing is stored")
                        .kind(),
                    &StoreErrorKind::MissingContent,
                    "an absent value is absent, not corrupt"
                );
            }
        }
    }

    #[test]
    fn an_interruption_after_the_barrier_leaves_a_value_that_was_already_durable() {
        let root = TempDir::new().expect("a temporary directory");
        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeAcknowledgement,
        ));
        let store = observed_local(&root, &observer);

        let interrupted = store
            .preserve(DigestDomain::Tree, b"acknowledged to nobody")
            .expect_err("the caller is never told");
        assert_eq!(
            interrupted.kind(),
            &StoreErrorKind::DurabilityInterrupted(FailPoint::BeforeAcknowledgement)
        );

        let digest = ContentDigest::compute(DigestDomain::Tree, b"acknowledged to nobody");
        let recovered =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("reopens the layout"));
        assert_eq!(
            recovered.load(&digest).expect("the value is durable"),
            b"acknowledged to nobody",
            "no acknowledgement is not evidence that the operation did not complete"
        );
    }

    #[test]
    fn a_storage_failure_beneath_the_content_store_reaches_the_caller() {
        /// An adapter that refuses everything, so the content store's own
        /// propagation is exercised rather than inferred.
        struct RefusingObjectStore;

        impl PhysicalObjectStore for RefusingObjectStore {
            fn put_if_absent(
                &self,
                id: &StorageObjectId,
                _bytes: &[u8],
            ) -> StoreResult<PutOutcome> {
                Err(StoreError::new(
                    id.as_str(),
                    StoreErrorKind::UnwritableObjectStore("refused".to_owned()),
                ))
            }

            fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
                Err(StoreError::new(
                    id.as_str(),
                    StoreErrorKind::UnreadableObjectStore("refused".to_owned()),
                ))
            }

            fn contains(&self, id: &StorageObjectId) -> StoreResult<bool> {
                Err(StoreError::new(
                    id.as_str(),
                    StoreErrorKind::UnreadableObjectStore("refused".to_owned()),
                ))
            }

            fn stat(&self, _id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
                Ok(None)
            }

            fn remove(&self, _id: &StorageObjectId) -> StoreResult<bool> {
                Ok(false)
            }

            fn capabilities(&self) -> ObjectStoreCapabilities {
                // It claims durability so the refusal reached is the write's
                // own rather than the missing-claim refusal ahead of it.
                ObjectStoreCapabilities::claiming(&[ObjectStoreProperty::DurableAfterAck])
            }
        }

        let store = ContentStore::new(RefusingObjectStore);
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"unreachable");

        assert_kind(
            &store
                .preserve(DigestDomain::FileContent, b"unreachable")
                .expect_err("the refusal propagates"),
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
        assert_kind(
            &store.load(&digest).expect_err("the refusal propagates"),
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );
        assert_kind(
            &store.contains(&digest).expect_err("the refusal propagates"),
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );
        assert_eq!(
            RefusingObjectStore.capabilities(),
            ObjectStoreCapabilities::claiming(&[ObjectStoreProperty::DurableAfterAck]),
            "an adapter that refuses everything promises only what lets the refusal be reached"
        );
        assert_eq!(
            RefusingObjectStore.stat(&physical_identity(&digest)),
            Ok(None)
        );
        assert_eq!(
            RefusingObjectStore.remove(&physical_identity(&digest)),
            Ok(false)
        );
    }
}
