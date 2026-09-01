//! Resolution and recovery for concise content references.
//!
//! A bare id is an ergonomic lookup spelling, never identity authority. A hit
//! is checked against the immutable store. A miss probes the deterministic
//! whole-object placement in every known digest domain, verifies any candidate,
//! and repairs the index. Recovery can rebuild the table from the enumerable
//! local object layout for the same reason.

use crate::content::{ContentStore, digest_from_physical_identity};
use crate::content_index::{ContentDescriptor, ContentIndex};
use crate::local_objects::LocalObjectStore;
use crate::object_store::PhysicalObjectStore;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_core::{ContentDigest, ContentRef, DigestDomain};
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
        index.install(&descriptor)?;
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

    match found.as_slice() {
        [] => Err(StoreError::new(key, StoreErrorKind::MissingContent)),
        [descriptor] => {
            if stale {
                index.discard(&key)?;
            }
            index.install(descriptor)?;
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

fn descriptors_from_local_objects(
    content: &ContentStore<LocalObjectStore>,
) -> StoreResult<Vec<ContentDescriptor>> {
    let mut descriptors = Vec::new();
    for object in content.physical_objects().stored_identities()? {
        let digest = digest_from_physical_identity(&object)?;
        content.load(&digest)?;
        descriptors.push(ContentDescriptor::whole(digest));
    }
    descriptors.sort_by_key(ContentDescriptor::key);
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
        assert!(index.enumerate().unwrap().is_empty());
    }

    #[test]
    fn rebuild_after_object_only_preserve_matches_incremental_repair() {
        let (root, content) = project();
        let file = content
            .preserve(DigestDomain::FileContent, b"file")
            .unwrap();
        let tree = content
            .preserve_tree(&giwri_core::TreeRecord::new(vec![]).unwrap(), &[])
            .unwrap();
        let index = DurableContentIndex::create(root.path()).unwrap();

        assert_eq!(rebuild_local_content_index(&content, &index).unwrap(), 2);
        let indexed = index.enumerate().unwrap();
        assert_eq!(indexed.len(), 2);
        assert!(indexed.iter().any(|entry| entry.digest() == file.digest()));
        assert!(indexed.iter().any(|entry| entry.digest() == tree.digest()));
        assert!(
            verify_local_content_index(&content, &index)
                .unwrap()
                .is_empty()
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
}
