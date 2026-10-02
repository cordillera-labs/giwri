//! Resolution and recovery for concise content references.
//!
//! A bare id is an ergonomic lookup spelling, never identity authority. A hit
//! is checked against the immutable store. A miss probes the deterministic
//! whole-object placement in every known digest domain, verifies any candidate,
//! and repairs the index. Recovery can rebuild the table from the enumerable
//! local object layout for the same reason.
//!
//! Reopening recovery ([`recover_local_content_index`]) distinguishes the two
//! ways an index can disagree with the layout, because they mean different
//! things. An index that is merely *behind* — every entry it holds agrees with
//! the deterministic placement, and some placements are unindexed — is exactly
//! the residue an interruption between object install and index install
//! leaves, so recovery rebuilds it. An index that *asserts* something the
//! layout contradicts is not crash residue at all; recovery leaves it in place
//! for [`verify_local_content_index`] to report as a metadata defect, because
//! silently rewriting a contradicted claim would hide the evidence that
//! something other than a crash wrote it.

use crate::content::{ContentStore, digest_from_physical_identity};
use crate::content_index::{ContentDescriptor, ContentIndex};
use crate::local_objects::LocalObjectStore;
use crate::object_store::PhysicalObjectStore;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{ContentDigest, ContentRef, DigestDomain};
use std::collections::BTreeMap;

/// Resolves an operator-facing reference to its canonical descriptor.
///
/// # Errors
///
/// Returns `missing_content` when no immutable value exists, the ordinary
/// content-integrity failure when stored bytes do not verify, an immutable
/// identity conflict if the same 256 bits resolve in more than one domain, or
/// the index/storage failure that prevented a truthful answer.
pub fn resolve_content_ref<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    index: &dyn ContentIndex,
    reference: ContentRef,
) -> StoreResult<ContentDescriptor> {
    if let Some(digest) = reference.canonical() {
        content.load(&digest)?;
        let descriptor = ContentDescriptor::whole(digest);
        index.install_best_effort(&descriptor)?;
        return Ok(descriptor);
    }

    let key = reference.bare_hex();
    let mut stale = false;
    if let Some(descriptor) = index.lookup(&key)? {
        // A hit is lookup metadata, never authority. A descriptor whose
        // content no longer loads degrades to the deterministic-placement
        // probe below rather than becoming a wrong answer; a value the probe
        // then proves present under a different canonical digest displaces
        // the stale entry.
        if content.load(&descriptor.digest()).is_ok() {
            return Ok(descriptor);
        }
        stale = true;
    }

    let mut found = Vec::new();
    for domain in DigestDomain::ALL {
        let candidate = ContentDigest::from_blake3_bytes(domain, *reference.bytes());
        match content.load(&candidate) {
            Ok(_) => found.push(ContentDescriptor::whole(candidate)),
            Err(error) if error.kind() == &StoreErrorKind::MissingContent => {}
            Err(error) => return Err(error),
        }
    }

    adopt_probe_outcome(&key, stale, &found, index)
}

/// Adopts what the deterministic-placement probe proved about one bare key.
///
/// Split from [`resolve_content_ref`] so the collision refusal is a body a
/// test can reach directly: two verified values sharing 256 identical bits
/// under two derivation contexts is a state honest hashing cannot stage, and
/// a refusal that cannot be shown to fire has not been tested.
fn adopt_probe_outcome(
    key: &str,
    stale: bool,
    found: &[ContentDescriptor],
    index: &dyn ContentIndex,
) -> StoreResult<ContentDescriptor> {
    match found {
        [] => {
            if stale {
                // The caller proved the indexed descriptor's content does not
                // load and every placement holds nothing under these bits:
                // the entry is dead, not merely momentarily unavailable, and
                // keeping it would re-run the full probe on every lookup.
                index.discard_best_effort(key);
            }
            Err(StoreError::new(key, StoreErrorKind::MissingContent))
        }
        [descriptor] => {
            if stale {
                index.discard_best_effort(key);
            }
            index.install_best_effort(descriptor)?;
            Ok(descriptor.clone())
        }
        _ => Err(StoreError::new(key, StoreErrorKind::ObjectIdentityConflict)),
    }
}

/// Rebuilds a content index from the deterministic local whole-object layout.
///
/// The operation reads and verifies every object before replacing lookup
/// metadata. No record admission is consulted and no historical authority is
/// changed.
///
/// # Errors
///
/// Returns a store-integrity failure if enumeration finds an identity that is
/// not one of the deterministic content placements, if content fails to verify,
/// or if the index cannot be replaced.
pub fn rebuild_local_content_index(
    content: &ContentStore<LocalObjectStore>,
    index: &dyn ContentIndex,
) -> StoreResult<usize> {
    let descriptors = descriptors_from_local_objects(content)?;
    index.clear()?;
    for descriptor in &descriptors {
        index.install(descriptor)?;
    }
    Ok(descriptors.len())
}

/// Compares rebuildable index metadata with the local immutable object set.
///
/// The returned strings are metadata defects only. Content verification errors
/// still return as errors because those are failures of the immutable store,
/// not merely of its lookup accelerator.
///
/// # Errors
///
/// Returns a store-integrity failure when enumeration finds an identity that
/// is not a deterministic content placement, when stored content fails to
/// verify, or when the index cannot be read.
pub fn verify_local_content_index(
    content: &ContentStore<LocalObjectStore>,
    index: &dyn ContentIndex,
) -> StoreResult<Vec<String>> {
    let expected = descriptors_from_local_objects(content)?;
    let expected: BTreeMap<String, ContentDescriptor> = expected
        .into_iter()
        .map(|descriptor| (descriptor.key(), descriptor))
        .collect();
    let actual = index.enumerate()?;
    let actual: BTreeMap<String, ContentDescriptor> = actual
        .into_iter()
        .map(|descriptor| (descriptor.key(), descriptor))
        .collect();

    let mut defects = Vec::new();
    for (key, expected) in &expected {
        match actual.get(key) {
            None => defects.push(format!("content index is missing {key}")),
            Some(actual) if actual != expected => defects.push(format!(
                "content index descriptor for {key} disagrees with immutable storage"
            )),
            Some(_) => {}
        }
    }
    for key in actual.keys() {
        if !expected.contains_key(key) {
            defects.push(format!("content index contains stale entry {key}"));
        }
    }
    Ok(defects)
}

/// What reopening recovery found the rebuildable index to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentIndexRecovery {
    /// Every deterministic placement is indexed and every entry agrees.
    Validated {
        /// How many entries the validated index holds.
        entries: usize,
    },
    /// The index held nothing the layout contradicts but had not learned
    /// every placement — the residue an interruption between object install
    /// and index install leaves — so it was rebuilt from the verified layout.
    Rebuilt {
        /// How many entries the rebuilt index holds.
        entries: usize,
    },
    /// The index asserts something the layout contradicts, or holds metadata
    /// this build cannot decode. That is not crash residue, so recovery
    /// touches nothing and leaves the evidence for
    /// [`verify_local_content_index`] to report.
    Diverged {
        /// How many deterministic placements the layout holds.
        placements: usize,
    },
}

/// Recovers the rebuildable content index of a reopened local store.
///
/// Validation is against the deterministic placement alone and reads no
/// object bytes: the index is lookup metadata, never evidence about content,
/// and content verification stays where it lives — the ordinary verified
/// [`ContentStore::load`] and the exhaustive walks composed over it. Only a
/// rebuild reads values, because replacing metadata is only done from objects
/// that verify.
///
/// # Errors
///
/// Returns a store-integrity failure when enumeration finds an identity that
/// is not a deterministic content placement, when a rebuild's read finds
/// content that does not verify, or when the index backend cannot answer.
pub fn recover_local_content_index(
    content: &ContentStore<LocalObjectStore>,
    index: &dyn ContentIndex,
) -> StoreResult<ContentIndexRecovery> {
    let expected = placement_descriptors(content)?;
    let actual = match index.enumerate() {
        Ok(actual) => actual,
        Err(error) if matches!(error.kind(), StoreErrorKind::UnexpectedRegistryEntry(_)) => {
            return Ok(ContentIndexRecovery::Diverged {
                placements: expected.len(),
            });
        }
        Err(error) => return Err(error),
    };
    let known: BTreeMap<String, &ContentDescriptor> = expected
        .iter()
        .map(|descriptor| (descriptor.key(), descriptor))
        .collect();
    if actual
        .iter()
        .any(|entry| known.get(&entry.key()) != Some(&entry))
    {
        return Ok(ContentIndexRecovery::Diverged {
            placements: expected.len(),
        });
    }
    if actual.len() == expected.len() {
        return Ok(ContentIndexRecovery::Validated {
            entries: expected.len(),
        });
    }
    let entries = rebuild_local_content_index(content, index)?;
    Ok(ContentIndexRecovery::Rebuilt { entries })
}

/// Every descriptor the deterministic local whole-object layout implies, in
/// key order, derived from placement alone without reading any value.
fn placement_descriptors(
    content: &ContentStore<LocalObjectStore>,
) -> StoreResult<Vec<ContentDescriptor>> {
    let mut descriptors = Vec::new();
    for object in content.physical_objects().stored_identities()? {
        let digest = digest_from_physical_identity(&object)?;
        descriptors.push(ContentDescriptor::whole(digest));
    }
    descriptors.sort_by_key(ContentDescriptor::key);
    Ok(descriptors)
}

/// As [`placement_descriptors`], with every value read through the one
/// verified load before its descriptor is trusted for replacement metadata.
fn descriptors_from_local_objects(
    content: &ContentStore<LocalObjectStore>,
) -> StoreResult<Vec<ContentDescriptor>> {
    let descriptors = placement_descriptors(content)?;
    for descriptor in &descriptors {
        content.load(&descriptor.digest())?;
    }
    Ok(descriptors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_index::{ContentDescriptor, MemoryContentIndex, render_hex};
    use crate::durability::{DurabilityObservation, FailPoint, RecordingDurability};
    use crate::{ContentKind, DurableContentIndex};
    use std::sync::Arc;
    use tempfile::TempDir;

    fn project() -> (TempDir, ContentStore<LocalObjectStore>) {
        let root = TempDir::new().unwrap();
        let objects = LocalObjectStore::create(root.path()).unwrap();
        (root, ContentStore::new(objects))
    }

    #[test]
    fn miss_is_repaired_from_deterministic_placement() {
        let (root, content) = project();
        let preserved = content
            .preserve(DigestDomain::FileContent, b"review round")
            .unwrap();
        let reference: ContentRef = render_hex(preserved.digest().bytes()).parse().unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();

        assert_eq!(index.lookup(&reference.bare_hex()).unwrap(), None);
        let resolved = resolve_content_ref(&content, &index, reference).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());
        assert_eq!(resolved.kind(), ContentKind::File);
        assert_eq!(index.lookup(&resolved.key()).unwrap(), Some(resolved));
    }

    #[test]
    fn a_crash_between_object_install_and_index_install_repairs_on_the_next_lookup() {
        let root = TempDir::new().unwrap();
        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeAcknowledgement,
        ));
        let observation = DurabilityObservation::by(observer);
        let objects = LocalObjectStore::observed_by(root.path(), observation.clone()).unwrap();
        let index = Arc::new(MemoryContentIndex::new());
        let content = ContentStore::observed_by(objects, observation).with_index(index.clone());

        content
            .preserve(DigestDomain::FileContent, b"durable but unindexed")
            .expect_err("the interruption lands after the barrier, before the index");

        let digest = ContentDigest::compute(DigestDomain::FileContent, b"durable but unindexed");
        assert_eq!(content.load(&digest).unwrap(), b"durable but unindexed");
        assert!(
            index.enumerate().unwrap().is_empty(),
            "the crash window leaves a durable value that is merely unindexed"
        );

        let reference: ContentRef = render_hex(digest.bytes()).parse().unwrap();
        let repaired = resolve_content_ref(&content, index.as_ref(), reference).unwrap();
        assert_eq!(repaired.digest(), digest);
        assert_eq!(index.lookup(&repaired.key()).unwrap(), Some(repaired));
    }

    #[test]
    fn a_stale_hit_degrades_to_the_placement_probe_and_is_repaired() {
        let (_root, content) = project();
        let preserved = content.preserve(DigestDomain::Tree, b"stale hit").unwrap();
        let bytes = *preserved.digest().bytes();
        let index = MemoryContentIndex::new();
        let stale = ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
            DigestDomain::FileContent,
            bytes,
        ));
        index.install(&stale).unwrap();

        let reference: ContentRef = render_hex(&bytes).parse().unwrap();
        let resolved = resolve_content_ref(&content, &index, reference).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());
        assert_eq!(resolved.kind(), ContentKind::Tree);
        assert_eq!(index.lookup(&resolved.key()).unwrap(), Some(resolved));
    }

    #[test]
    fn a_stale_durable_hit_is_repaired_in_place() {
        let (root, content) = project();
        let preserved = content
            .preserve(DigestDomain::Tree, b"durable stale hit")
            .unwrap();
        let bytes = *preserved.digest().bytes();
        let index = DurableContentIndex::create(root.path()).unwrap();
        let stale = ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
            DigestDomain::FileContent,
            bytes,
        ));
        index.install(&stale).unwrap();

        let reference: ContentRef = render_hex(&bytes).parse().unwrap();
        let resolved = resolve_content_ref(&content, &index, reference).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());
        assert_eq!(index.lookup(&resolved.key()).unwrap(), Some(resolved));
    }

    #[test]
    fn absent_bare_reference_is_not_invented() {
        let (root, content) = project();
        let absent = ContentDigest::compute(DigestDomain::FileContent, b"absent");
        let reference: ContentRef = render_hex(absent.bytes()).parse().unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();
        let error = resolve_content_ref(&content, &index, reference).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::MissingContent);
        assert_eq!(index.enumerate().unwrap(), [] as [ContentDescriptor; 0]);
    }

    /// An index that answers reads from an inner memory index but refuses
    /// every write, so the best-effort law is exercised where it matters: a
    /// resolution already proven against the immutable store must not fail on
    /// lookup metadata.
    #[derive(Debug, Default)]
    struct WriteRefusingIndex {
        entries: MemoryContentIndex,
    }

    impl ContentIndex for WriteRefusingIndex {
        fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
            Err(StoreError::new(
                descriptor.key(),
                StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
            ))
        }

        fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
            self.entries.lookup(key)
        }

        fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
            self.entries.enumerate()
        }

        fn discard(&self, key: &str) -> StoreResult<()> {
            Err(StoreError::new(
                key.to_owned(),
                StoreErrorKind::UnwritableRecordRegistry("refused".to_owned()),
            ))
        }

        fn clear(&self) -> StoreResult<()> {
            self.entries.clear()
        }
    }

    #[test]
    fn a_canonical_resolution_survives_an_index_that_cannot_take_the_memo() {
        let (_root, content) = project();
        let preserved = content
            .preserve(DigestDomain::FileContent, b"proven regardless")
            .unwrap();
        let index = WriteRefusingIndex::default();

        let resolved =
            resolve_content_ref(&content, &index, ContentRef::from(preserved.digest())).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());
    }

    #[test]
    fn a_probe_repair_survives_an_index_that_cannot_take_the_memo() {
        let (_root, content) = project();
        let preserved = content
            .preserve(DigestDomain::FileContent, b"repaired regardless")
            .unwrap();
        let index = WriteRefusingIndex::default();

        let reference: ContentRef = render_hex(preserved.digest().bytes()).parse().unwrap();
        let resolved = resolve_content_ref(&content, &index, reference).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());
    }

    #[test]
    fn a_stale_memo_that_cannot_be_discarded_does_not_outrank_a_proven_answer() {
        let (_root, content) = project();
        let preserved = content
            .preserve(DigestDomain::Tree, b"stale but proven")
            .unwrap();
        let bytes = *preserved.digest().bytes();
        let index = WriteRefusingIndex::default();
        index
            .entries
            .install(&ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
                DigestDomain::FileContent,
                bytes,
            )))
            .unwrap();

        let reference: ContentRef = render_hex(&bytes).parse().unwrap();
        let resolved = resolve_content_ref(&content, &index, reference).unwrap();
        assert_eq!(resolved.digest(), preserved.digest());

        // The stub's read delegations, exercised directly: reads answer from
        // the inner memory index, so the swallowed refusals above can only
        // have come from the write surfaces.
        assert_eq!(index.enumerate().unwrap().len(), 1);
        index.clear().unwrap();
        assert_eq!(index.enumerate().unwrap(), [] as [ContentDescriptor; 0]);
    }

    #[test]
    fn a_canonical_resolution_still_surfaces_an_identity_conflict() {
        let (_root, content) = project();
        let preserved = content
            .preserve(DigestDomain::FileContent, b"conflicted memo")
            .unwrap();
        let index = MemoryContentIndex::new();
        index
            .install(&ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
                DigestDomain::Tree,
                *preserved.digest().bytes(),
            )))
            .unwrap();

        let error = resolve_content_ref(&content, &index, ContentRef::from(preserved.digest()))
            .unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
    }

    #[test]
    fn a_provably_dead_stale_entry_is_discarded_on_a_missing_probe() {
        let (_root, content) = project();
        let absent = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
        let index = MemoryContentIndex::new();
        index.install(&ContentDescriptor::whole(absent)).unwrap();

        let reference: ContentRef = render_hex(absent.bytes()).parse().unwrap();
        let error = resolve_content_ref(&content, &index, reference).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::MissingContent);
        assert_eq!(
            index.lookup(&render_hex(absent.bytes())).unwrap(),
            None,
            "an entry every placement contradicts is dead, not merely stale"
        );
    }

    #[test]
    fn rebuild_after_object_only_preserve_matches_incremental_repair() {
        let (root, content) = project();
        let file = content
            .preserve(DigestDomain::FileContent, b"file")
            .unwrap();
        let tree = content
            .preserve_tree(&giwri_domain::TreeRecord::new(vec![]).unwrap(), &[])
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();

        assert_eq!(rebuild_local_content_index(&content, &index).unwrap(), 2);
        let indexed = index.enumerate().unwrap();
        assert_eq!(indexed.len(), 2);
        assert!(indexed.iter().any(|entry| entry.digest() == file.digest()));
        assert!(indexed.iter().any(|entry| entry.digest() == tree.digest()));
        assert_eq!(
            verify_local_content_index(&content, &index).unwrap(),
            [] as [std::string::String; 0]
        );
    }

    #[test]
    fn verify_calls_missing_index_state_metadata_not_content_damage() {
        let (root, content) = project();
        content
            .preserve(DigestDomain::FileContent, b"file")
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();

        let defects = verify_local_content_index(&content, &index).unwrap();
        assert_eq!(defects.len(), 1);
        assert!(defects[0].starts_with("content index is missing "));
        content
            .load(&ContentDigest::compute(DigestDomain::FileContent, b"file"))
            .expect("the immutable content still verifies");
    }

    #[test]
    fn recovery_validates_an_index_that_agrees_with_the_layout() {
        let (root, content) = project();
        let index = DurableContentIndex::create(root.path()).unwrap();
        assert_eq!(
            recover_local_content_index(&content, &index).unwrap(),
            ContentIndexRecovery::Validated { entries: 0 },
            "an empty layout and an empty index already agree"
        );

        let preserved = content
            .preserve(DigestDomain::FileContent, b"indexed on preserve")
            .unwrap();
        index
            .install(&ContentDescriptor::whole(preserved.digest()))
            .unwrap();
        assert_eq!(
            recover_local_content_index(&content, &index).unwrap(),
            ContentIndexRecovery::Validated { entries: 1 }
        );
    }

    #[test]
    fn recovery_rebuilds_the_index_a_crash_between_object_and_index_install_left() {
        let root = TempDir::new().unwrap();
        let index: Arc<DurableContentIndex> =
            Arc::new(DurableContentIndex::create(root.path()).unwrap());
        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeAcknowledgement,
        ));
        let observation = DurabilityObservation::by(observer);
        let objects = LocalObjectStore::observed_by(root.path(), observation.clone()).unwrap();
        let interrupted = ContentStore::observed_by(objects, observation).with_index(index.clone());
        interrupted
            .preserve(DigestDomain::FileContent, b"durable but unindexed")
            .expect_err("the interruption lands after the barrier, before the index");
        assert!(
            index.enumerate().unwrap().is_empty(),
            "the crash window leaves a durable value the index never learned"
        );

        let reopened = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        assert_eq!(
            recover_local_content_index(&reopened, index.as_ref()).unwrap(),
            ContentIndexRecovery::Rebuilt { entries: 1 }
        );
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"durable but unindexed");
        assert_eq!(
            index.lookup(&render_hex(digest.bytes())).unwrap(),
            Some(ContentDescriptor::whole(digest))
        );
        assert!(
            verify_local_content_index(&reopened, index.as_ref())
                .unwrap()
                .is_empty(),
            "the rebuilt index agrees with the layout"
        );
    }

    #[test]
    fn recovery_leaves_a_contradicted_entry_for_verify_to_report() {
        let (root, content) = project();
        let preserved = content
            .preserve(DigestDomain::Tree, b"contradicted")
            .unwrap();
        let imposter = ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
            DigestDomain::FileContent,
            *preserved.digest().bytes(),
        ));
        let index = DurableContentIndex::create(root.path()).unwrap();
        index.install(&imposter).unwrap();

        assert_eq!(
            recover_local_content_index(&content, &index).unwrap(),
            ContentIndexRecovery::Diverged { placements: 1 }
        );
        assert_eq!(
            index.lookup(&imposter.key()).unwrap(),
            Some(imposter.clone()),
            "recovery rewrote nothing: a contradicted claim is evidence, not residue"
        );
        let defects = verify_local_content_index(&content, &index).unwrap();
        assert_eq!(defects.len(), 1, "{defects:?}");
        assert!(
            defects[0].contains("disagrees with immutable storage"),
            "{defects:?}"
        );
        content
            .load(&preserved.digest())
            .expect("the content itself still verifies; only its lookup metadata lies");
    }

    #[test]
    fn recovery_leaves_a_stale_entry_for_verify_to_report() {
        let (root, content) = project();
        let kept = content
            .preserve(DigestDomain::FileContent, b"kept")
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();
        index
            .install(&ContentDescriptor::whole(kept.digest()))
            .unwrap();
        let stale = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"never preserved here",
        ));
        index.install(&stale).unwrap();

        assert_eq!(
            recover_local_content_index(&content, &index).unwrap(),
            ContentIndexRecovery::Diverged { placements: 1 }
        );
        let defects = verify_local_content_index(&content, &index).unwrap();
        assert_eq!(defects.len(), 1, "{defects:?}");
        assert!(defects[0].contains("stale entry"), "{defects:?}");
    }

    #[test]
    fn recovery_reports_undecodable_index_metadata_as_divergence() {
        let (root, content) = project();
        content
            .preserve(DigestDomain::FileContent, b"sound value")
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();
        index
            .corrupt_raw(&"a".repeat(64), "{\"descriptor_version\":999}")
            .unwrap();

        assert_eq!(
            recover_local_content_index(&content, &index).unwrap(),
            ContentIndexRecovery::Diverged { placements: 1 },
            "metadata this build cannot decode is divergence, never something to read past"
        );
    }

    #[test]
    fn recovery_propagates_an_index_that_cannot_be_read_at_all() {
        /// An index whose enumeration refuses outright, so the propagation of
        /// a backend failure is exercised rather than inferred.
        #[derive(Debug)]
        struct UnreadableIndex;

        impl ContentIndex for UnreadableIndex {
            fn install(&self, _descriptor: &ContentDescriptor) -> StoreResult<()> {
                Ok(())
            }

            fn lookup(&self, _key: &str) -> StoreResult<Option<ContentDescriptor>> {
                Ok(None)
            }

            fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
                Err(StoreError::new(
                    "content-index",
                    StoreErrorKind::UnreadableRecordRegistry("refused".to_owned()),
                ))
            }

            fn discard(&self, _key: &str) -> StoreResult<()> {
                Ok(())
            }

            fn clear(&self) -> StoreResult<()> {
                Ok(())
            }
        }

        let (_root, content) = project();
        let refused = recover_local_content_index(&content, &UnreadableIndex).unwrap_err();
        assert!(
            matches!(refused.kind(), StoreErrorKind::UnreadableRecordRegistry(_)),
            "{refused}"
        );

        // The stub's inert surfaces are part of what the assertion above
        // relies on: everything except enumeration answers without effect,
        // so the refusal can only have come from the enumeration itself.
        let inert =
            ContentDescriptor::whole(ContentDigest::compute(DigestDomain::FileContent, b"inert"));
        UnreadableIndex.install(&inert).unwrap();
        assert_eq!(UnreadableIndex.lookup(&inert.key()).unwrap(), None);
        UnreadableIndex.discard(&inert.key()).unwrap();
        UnreadableIndex.clear().unwrap();
    }

    #[test]
    fn a_probe_error_that_is_not_absence_reaches_the_caller() {
        let (root, content) = project();
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"the honest value");
        content
            .physical_objects()
            .put_if_absent(
                &crate::content::physical_identity(&digest),
                b"planted damage",
            )
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();

        let reference: ContentRef = render_hex(digest.bytes()).parse().unwrap();
        let error = resolve_content_ref(&content, &index, reference).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ContentDigestMismatch);
        assert!(
            index.enumerate().unwrap().is_empty(),
            "a probe that could not verify installs nothing"
        );
    }

    #[test]
    fn two_verified_domains_for_one_key_are_an_identity_conflict_not_a_choice() {
        let index = MemoryContentIndex::new();
        let file = ContentDigest::compute(DigestDomain::FileContent, b"colliding bits");
        let found = vec![
            ContentDescriptor::whole(file),
            ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
                DigestDomain::Tree,
                *file.bytes(),
            )),
        ];

        let error =
            adopt_probe_outcome(&render_hex(file.bytes()), false, &found, &index).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert!(
            index.enumerate().unwrap().is_empty(),
            "a collision is surfaced, never settled by installing one claimant"
        );
    }
}
