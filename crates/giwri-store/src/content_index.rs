//! Rebuildable lookup metadata from concise content ids to canonical content.
//!
//! The content index is deliberately not authority. Its key is the 64 lowercase
//! hexadecimal digest bytes used by [`giwri_domain::ContentRef`]; its value keeps
//! the full canonical [`ContentDigest`], a coarse logical kind used for
//! dispatch, and a versioned physical-representation descriptor. Losing this
//! structure loses lookup speed only: canonical digests and immutable objects
//! remain sufficient to reconstruct it.

use crate::content::physical_identity;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, DigestDomain, StorageObjectId};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};

/// Current encoding version of one index descriptor.
pub const CONTENT_DESCRIPTOR_VERSION: u64 = 1;

/// Coarse logical shape used by operator-side dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ContentKind {
    File,
    Tree,
    Record,
    Other,
}

impl ContentKind {
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Tree => "tree",
            Self::Record => "record",
            Self::Other => "other",
        }
    }

    #[must_use]
    pub const fn for_domain(domain: DigestDomain) -> Self {
        match domain {
            DigestDomain::FileContent => Self::File,
            DigestDomain::Tree => Self::Tree,
            DigestDomain::HistoryGrimoire
            | DigestDomain::HistoryRitualRevision
            | DigestDomain::HistoryTetherResolution
            | DigestDomain::HistoryBloodline
            | DigestDomain::HistoryBloodlineAdvance
            | DigestDomain::HistoryGrimoireDerivation
            | DigestDomain::GraphInstance
            | DigestDomain::InvocationValues
            | DigestDomain::LoopVisit
            | DigestDomain::RouteDecision
            | DigestDomain::EdgeObligation
            | DigestDomain::JoinDecision
            | DigestDomain::TerminalOccurrence
            | DigestDomain::ExecutionContinuation
            | DigestDomain::Activation
            | DigestDomain::ResolvedInputSet
            | DigestDomain::InputConflict
            | DigestDomain::RuntimeResolution
            | DigestDomain::RuntimeResolutionResult
            | DigestDomain::Waking
            | DigestDomain::WakingResult
            | DigestDomain::ActivationResolution
            | DigestDomain::TerminalDisposition
            | DigestDomain::Capture
            | DigestDomain::PublishAttempt
            | DigestDomain::BoundaryFailure
            | DigestDomain::StdioFragment
            | DigestDomain::ReuseDecision
            | DigestDomain::AdmissionDecision
            | DigestDomain::Exhaustion
            | DigestDomain::GroupStop
            | DigestDomain::GroupResult
            | DigestDomain::MemberClaim => Self::Record,
            DigestDomain::DefinitionText
            | DigestDomain::NormalizedDefinition
            | DigestDomain::NormalizedFaultOverlay
            | DigestDomain::NormalizedRunMetadata
            | DigestDomain::ElaboratedGraph
            | DigestDomain::RuntimeDefinition
            | DigestDomain::EffectiveConfiguration
            | DigestDomain::CollectionValue
            | DigestDomain::JsonValue
            | DigestDomain::GatherPopulation
            // A key is a claim about a program rather than a record or a
            // workflow value: it names no bytes the store ever holds.
            | DigestDomain::ReuseKey => Self::Other,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "file" => Some(Self::File),
            "tree" => Some(Self::Tree),
            "record" => Some(Self::Record),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

impl fmt::Display for ContentKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The physical representation currently used for one logical value.
///
/// V1 deliberately has one member. A future chunked representation extends
/// this enum rather than changing `ContentDigest` or the index key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentRepresentation {
    WholeV1 { object: StorageObjectId },
}

impl ContentRepresentation {
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::WholeV1 { .. } => "whole-v1",
        }
    }

    #[must_use]
    pub const fn object(&self) -> &StorageObjectId {
        match self {
            Self::WholeV1 { object } => object,
        }
    }
}

/// One rebuildable content-index value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentDescriptor {
    digest: ContentDigest,
    kind: ContentKind,
    representation: ContentRepresentation,
}

impl ContentDescriptor {
    /// Descriptor for today's whole-object physical representation.
    #[must_use]
    pub fn whole(digest: ContentDigest) -> Self {
        Self {
            digest,
            kind: ContentKind::for_domain(digest.domain()),
            representation: ContentRepresentation::WholeV1 {
                object: physical_identity(&digest),
            },
        }
    }

    #[must_use]
    pub const fn descriptor_version(&self) -> u64 {
        CONTENT_DESCRIPTOR_VERSION
    }

    #[must_use]
    pub const fn digest(&self) -> ContentDigest {
        self.digest
    }

    #[must_use]
    pub const fn kind(&self) -> ContentKind {
        self.kind
    }

    #[must_use]
    pub const fn representation(&self) -> &ContentRepresentation {
        &self.representation
    }

    /// The concise 64-hex lookup key.
    #[must_use]
    pub fn key(&self) -> String {
        render_hex(self.digest.bytes())
    }

    /// Metadata encoding stored in the rebuildable index table.
    #[must_use]
    pub fn encode(&self) -> String {
        json!({
            "descriptor_version": CONTENT_DESCRIPTOR_VERSION,
            "digest": self.digest.to_string(),
            "kind": self.kind.keyword(),
            "representation": {
                "whole-v1": {
                    "object": self.representation.object().as_str(),
                }
            }
        })
        .to_string()
    }

    /// Decodes and validates one stored descriptor.
    ///
    /// # Errors
    ///
    /// Returns a registry-metadata defect when the stored descriptor is
    /// malformed, forward-versioned, internally inconsistent, or does not
    /// match `key`. The content itself remains independently verifiable.
    pub fn decode(key: &str, encoded: &str) -> StoreResult<Self> {
        let value: Value = serde_json::from_str(encoded)
            .map_err(|error| malformed_index(key, format!("descriptor is not JSON: {error}")))?;
        let object = value
            .as_object()
            .ok_or_else(|| malformed_index(key, "descriptor is not an object"))?;
        if object.get("descriptor_version").and_then(Value::as_u64)
            != Some(CONTENT_DESCRIPTOR_VERSION)
        {
            return Err(malformed_index(key, "unsupported descriptor_version"));
        }
        let digest_text = object
            .get("digest")
            .and_then(Value::as_str)
            .ok_or_else(|| malformed_index(key, "missing digest"))?;
        let digest: ContentDigest = digest_text
            .parse()
            .map_err(|_| malformed_index(key, "digest is not canonical"))?;
        if render_hex(digest.bytes()) != key {
            return Err(malformed_index(
                key,
                "digest bytes do not match the lookup key",
            ));
        }
        let kind_text = object
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| malformed_index(key, "missing kind"))?;
        let kind =
            ContentKind::parse(kind_text).ok_or_else(|| malformed_index(key, "unknown kind"))?;
        if kind != ContentKind::for_domain(digest.domain()) {
            return Err(malformed_index(key, "kind disagrees with digest domain"));
        }
        let physical = object
            .get("representation")
            .and_then(Value::as_object)
            .and_then(|value| value.get("whole-v1"))
            .and_then(Value::as_object)
            .and_then(|value| value.get("object"))
            .and_then(Value::as_str)
            .ok_or_else(|| malformed_index(key, "missing whole-v1 object"))?;
        let stored_object: StorageObjectId = physical
            .parse()
            .map_err(|_| malformed_index(key, "whole-v1 object is not a storage identity"))?;
        let expected = physical_identity(&digest);
        if stored_object != expected {
            return Err(malformed_index(
                key,
                "whole-v1 object disagrees with deterministic placement",
            ));
        }
        Ok(Self {
            digest,
            kind,
            representation: ContentRepresentation::WholeV1 {
                object: stored_object,
            },
        })
    }
}

/// Backend-neutral rebuildable content-index operations.
pub trait ContentIndex: Send + Sync + fmt::Debug {
    /// Installs a descriptor idempotently. A same-key/different-digest collision
    /// is an integrity failure and uses the existing immutable-identity
    /// conflict class rather than being treated as ambiguity.
    ///
    /// # Errors
    ///
    /// Returns the immutable-identity conflict for a same-key collision
    /// between distinct canonical digests, or the backend failure that
    /// prevented the metadata write.
    fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()>;

    /// Looks up one bare 64-hex key.
    ///
    /// # Errors
    ///
    /// Returns an index-defect rejection for a stored descriptor that does
    /// not decode, or the backend failure that prevented an answer.
    fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>>;

    /// Enumerates every descriptor in key order.
    ///
    /// # Errors
    ///
    /// Returns an index-defect rejection for a stored descriptor that does
    /// not decode, or the backend failure that prevented the enumeration.
    fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>>;

    /// Discards one lookup entry so a verified replacement can be installed.
    ///
    /// Repair machinery only: resolution calls this after the stored
    /// descriptor's content failed to load or verify, never to settle a live
    /// identity conflict between values that both verify. Discard is
    /// idempotent: a missing key is already discarded.
    ///
    /// # Errors
    ///
    /// Returns the backend failure that prevented the entry from being
    /// discarded.
    fn discard(&self, key: &str) -> StoreResult<()>;

    /// Discards all lookup metadata. Canonical content and record authority are
    /// unaffected by construction.
    ///
    /// # Errors
    ///
    /// Returns the backend failure that prevented the metadata from being
    /// discarded.
    fn clear(&self) -> StoreResult<()>;

    /// Installs a descriptor as the best-effort follow-on it is once the
    /// content is already proven present and verified.
    ///
    /// The index is lookup metadata, never authority: a backend that cannot
    /// take the memo costs the next bare-hex lookup a deterministic-placement
    /// probe, not a wrong answer, so an ordinary install failure is swallowed
    /// here. A same-key collision between distinct canonical digests is the
    /// one exception — an integrity failure the system must surface, never
    /// resolve by picking one claimant. Recovery and rebuild keep using the
    /// bare [`ContentIndex::install`], because replacing metadata wholesale
    /// must fail loudly.
    ///
    /// # Errors
    ///
    /// Returns only [`StoreErrorKind::ObjectIdentityConflict`].
    fn install_best_effort(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
        match self.install(descriptor) {
            Err(error) if error.kind() == &StoreErrorKind::ObjectIdentityConflict => Err(error),
            _ => Ok(()),
        }
    }

    /// Discards a provably-stale entry without letting the discard's own
    /// failure outrank an answer already in hand.
    ///
    /// A stale memo that cannot be removed costs repeated probing for one
    /// key; failing a proven resolution over it would make lookup metadata
    /// authority.
    fn discard_best_effort(&self, key: &str) {
        // justification: best-effort by contract — the entry stays stale and
        // the next resolution probes again, which is the cost the name states.
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        let _ = self.discard(key);
    }
}

/// In-memory implementation used to prove the role is independent of redb.
#[derive(Debug, Default)]
pub struct MemoryContentIndex {
    entries: Mutex<BTreeMap<String, ContentDescriptor>>,
}

impl MemoryContentIndex {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn entries(&self) -> MutexGuard<'_, BTreeMap<String, ContentDescriptor>> {
        match self.entries.lock() {
            Ok(entries) => entries,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl ContentIndex for MemoryContentIndex {
    fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
        let key = descriptor.key();
        let mut entries = self.entries();
        match entries.get(&key) {
            Some(existing) if existing.digest() != descriptor.digest() => {
                Err(StoreError::new(key, StoreErrorKind::ObjectIdentityConflict))
            }
            Some(_) => Ok(()),
            None => {
                entries.insert(key, descriptor.clone());
                Ok(())
            }
        }
    }

    fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
        Ok(self.entries().get(key).cloned())
    }

    fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
        Ok(self.entries().values().cloned().collect())
    }

    fn discard(&self, key: &str) -> StoreResult<()> {
        self.entries().remove(key);
        Ok(())
    }

    fn clear(&self) -> StoreResult<()> {
        self.entries().clear();
        Ok(())
    }
}

fn malformed_index(key: &str, reason: impl Into<String>) -> StoreError {
    StoreError::new(
        format!("content-index/{key}"),
        StoreErrorKind::UnexpectedRegistryEntry(reason.into()),
    )
}

/// Lowercase hexadecimal for a digest's raw bytes.
///
/// A thin delegation: [`giwri_domain::render_bare_hex`] is the one rendering of
/// digest bytes, and this spelling survives only as the store's established
/// name for it (re-exported as `render_content_id`).
#[must_use]
pub fn render_hex(bytes: &[u8; 32]) -> String {
    giwri_domain::render_bare_hex(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An index whose writes all refuse, so the best-effort defaults can be
    /// shown to swallow exactly the failures they claim to.
    #[derive(Debug)]
    struct RefusingWrites;

    impl ContentIndex for RefusingWrites {
        fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
            Err(StoreError::new(
                descriptor.key(),
                StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
            ))
        }

        fn lookup(&self, _key: &str) -> StoreResult<Option<ContentDescriptor>> {
            Ok(None)
        }

        fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
            Ok(Vec::new())
        }

        fn discard(&self, key: &str) -> StoreResult<()> {
            Err(StoreError::new(
                key.to_owned(),
                StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
            ))
        }

        fn clear(&self) -> StoreResult<()> {
            Ok(())
        }
    }

    #[test]
    fn best_effort_install_swallows_refusal_takes_the_memo_and_surfaces_conflict() {
        let descriptor = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"one memo",
        ));

        // An ordinary backend refusal is swallowed: metadata, never authority.
        RefusingWrites.install_best_effort(&descriptor).unwrap();

        // A backend that can take the memo takes it.
        let index = MemoryContentIndex::new();
        index.install_best_effort(&descriptor).unwrap();
        assert_eq!(
            index.lookup(&descriptor.key()).unwrap(),
            Some(descriptor.clone())
        );

        // The one exception: a same-key collision between distinct canonical
        // digests is an integrity failure, and it alone propagates.
        let imposter = ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
            DigestDomain::Tree,
            *descriptor.digest().bytes(),
        ));
        let error = index.install_best_effort(&imposter).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
    }

    #[test]
    fn best_effort_discard_removes_what_it_can_and_fails_nothing() {
        let descriptor = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"a stale memo",
        ));
        let index = MemoryContentIndex::new();
        index.install(&descriptor).unwrap();

        index.discard_best_effort(&descriptor.key());
        assert_eq!(index.lookup(&descriptor.key()).unwrap(), None);

        // A discard the backend refuses is swallowed the same way.
        RefusingWrites.discard_best_effort(&descriptor.key());

        // The stub's inert read surfaces, exercised directly: everything
        // except its writes answers without effect, so the swallowed
        // refusals above can only have come from install and discard.
        assert_eq!(RefusingWrites.lookup("00").unwrap(), None);
        assert_eq!(
            RefusingWrites.enumerate().unwrap(),
            [] as [ContentDescriptor; 0]
        );
        RefusingWrites.clear().unwrap();
    }

    #[test]
    fn descriptor_round_trips_and_keeps_the_logical_and_physical_layers_distinct() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"hello");
        let descriptor = ContentDescriptor::whole(digest);
        let encoded = descriptor.encode();
        let decoded = ContentDescriptor::decode(&descriptor.key(), &encoded).unwrap();

        assert_eq!(decoded, descriptor);
        assert_eq!(descriptor.descriptor_version(), 1);
        assert_eq!(descriptor.kind(), ContentKind::File);
        assert_eq!(descriptor.representation().keyword(), "whole-v1");
        assert_eq!(
            descriptor.representation().object(),
            &physical_identity(&digest)
        );
        assert_eq!(descriptor.key().len(), 64);
    }

    #[test]
    fn domain_implies_the_dispatch_kind() {
        assert_eq!(
            ContentKind::for_domain(DigestDomain::FileContent),
            ContentKind::File
        );
        assert_eq!(
            ContentKind::for_domain(DigestDomain::Tree),
            ContentKind::Tree
        );
        assert_eq!(
            ContentKind::for_domain(DigestDomain::Waking),
            ContentKind::Record
        );
        assert_eq!(
            ContentKind::for_domain(DigestDomain::CollectionValue),
            ContentKind::Other
        );
    }

    #[test]
    fn in_memory_insertion_is_idempotent_and_a_hash_collision_is_not_ambiguity() {
        let index = MemoryContentIndex::new();
        let descriptor = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"same descriptor",
        ));
        index.install(&descriptor).unwrap();
        index.install(&descriptor).unwrap();
        assert_eq!(index.enumerate().unwrap(), vec![descriptor.clone()]);

        let conflicting_digest =
            ContentDigest::from_blake3_bytes(DigestDomain::Tree, *descriptor.digest().bytes());
        let conflicting = ContentDescriptor::whole(conflicting_digest);
        let error = index.install(&conflicting).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(index.lookup(&descriptor.key()).unwrap(), Some(descriptor));
    }

    #[test]
    fn every_domain_round_trips_through_its_descriptor_and_dispatch_kind() {
        for domain in DigestDomain::ALL {
            let descriptor = ContentDescriptor::whole(ContentDigest::compute(domain, b"one value"));
            let decoded =
                ContentDescriptor::decode(&descriptor.key(), &descriptor.encode()).unwrap();
            assert_eq!(decoded, descriptor);
            assert_eq!(decoded.kind(), ContentKind::for_domain(domain), "{domain}");
        }
    }

    #[test]
    fn every_rejected_descriptor_shape_names_its_own_defect() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"decoded");
        let key = render_hex(digest.bytes());
        let other = ContentDigest::compute(DigestDomain::FileContent, b"a different value");
        let canonical = digest.to_string();
        let cases = [
            ("not json".to_owned(), "descriptor is not JSON"),
            ("[]".to_owned(), "descriptor is not an object"),
            (
                json!({"descriptor_version": 2}).to_string(),
                "unsupported descriptor_version",
            ),
            (
                json!({"descriptor_version": 1}).to_string(),
                "missing digest",
            ),
            (
                json!({"descriptor_version": 1, "digest": "gruel"}).to_string(),
                "digest is not canonical",
            ),
            (
                json!({"descriptor_version": 1, "digest": other.to_string()}).to_string(),
                "digest bytes do not match the lookup key",
            ),
            (
                json!({"descriptor_version": 1, "digest": canonical}).to_string(),
                "missing kind",
            ),
            (
                json!({"descriptor_version": 1, "digest": canonical, "kind": "gruel"}).to_string(),
                "unknown kind",
            ),
            (
                json!({"descriptor_version": 1, "digest": canonical, "kind": "tree"}).to_string(),
                "kind disagrees with digest domain",
            ),
            (
                json!({"descriptor_version": 1, "digest": canonical, "kind": "file"}).to_string(),
                "missing whole-v1 object",
            ),
            (
                json!({
                    "descriptor_version": 1,
                    "digest": canonical,
                    "kind": "file",
                    "representation": {"whole-v1": {"object": ""}},
                })
                .to_string(),
                "whole-v1 object is not a storage identity",
            ),
            (
                json!({
                    "descriptor_version": 1,
                    "digest": canonical,
                    "kind": "file",
                    "representation": {"whole-v1": {"object": physical_identity(&other).as_str()}},
                })
                .to_string(),
                "whole-v1 object disagrees with deterministic placement",
            ),
        ];

        for (encoded, reason) in cases {
            let error = ContentDescriptor::decode(&key, &encoded).unwrap_err();
            assert!(
                matches!(error.kind(), StoreErrorKind::UnexpectedRegistryEntry(defect)
                    if defect.starts_with(reason)),
                "'{reason}' must be an index defect for {encoded}, not {error}"
            );
            assert_eq!(error.location(), format!("content-index/{key}"));
        }
    }

    #[test]
    fn clearing_the_memory_index_discards_every_entry() {
        let index = MemoryContentIndex::new();
        let descriptor =
            ContentDescriptor::whole(ContentDigest::compute(DigestDomain::Tree, b"cleared"));
        index.install(&descriptor).unwrap();

        index.clear().unwrap();

        assert_eq!(index.enumerate().unwrap(), Vec::new());
        assert_eq!(index.lookup(&descriptor.key()).unwrap(), None);
    }

    #[test]
    fn a_poisoned_lock_still_answers_from_the_entries_it_protects() {
        let index = std::sync::Arc::new(MemoryContentIndex::new());
        let descriptor = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"survives poison",
        ));
        index.install(&descriptor).unwrap();

        let poisoner = std::sync::Arc::clone(&index);
        std::thread::spawn(move || {
            let _held = poisoner.entries.lock().unwrap();
            panic!("poison the lock while holding it");
        })
        .join()
        .expect_err("the panicking holder poisons the lock");

        assert_eq!(
            index.lookup(&descriptor.key()).unwrap(),
            Some(descriptor),
            "lookup metadata behind a poisoned lock is still lookup metadata"
        );
    }

    #[test]
    fn malformed_metadata_is_reported_as_an_index_defect() {
        let digest = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let key = render_hex(digest.bytes());
        let malformed = format!(
            "{{\"descriptor_version\":1,\"digest\":\"{digest}\",\"kind\":\"file\",\"representation\":{{\"whole-v1\":{{\"object\":\"{}\"}}}}}}",
            physical_identity(&digest)
        );
        let error = ContentDescriptor::decode(&key, &malformed).unwrap_err();
        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnexpectedRegistryEntry(_)
        ));
    }
}
