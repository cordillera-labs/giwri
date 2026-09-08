//! A physical object adapter that keeps everything in memory.
//!
//! This adapter exists so that the storage seam has a second implementation
//! from the beginning. One implementation cannot demonstrate that physical
//! layout stays out of semantic identity; two can, and the shared conformance
//! suite runs against both. It is also the honest reference for what an adapter
//! that declines the durability claim looks like: it satisfies create-if-absent,
//! no-overwrite, read-after-write, and concurrent-writer safety, and it does not
//! claim to survive anything at all.
//!
//! Nothing here is a test double. It is a real adapter with a small honest set
//! of promises, which is exactly what the capability descriptor is for.

use crate::object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore, PutOutcome,
};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::StorageObjectId;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

/// What an in-memory adapter can honestly promise.
const MEMORY_CAPABILITIES: ObjectStoreCapabilities = ObjectStoreCapabilities::claiming(&[
    ObjectStoreProperty::AtomicCreateIfAbsent,
    ObjectStoreProperty::NoOverwrite,
    ObjectStoreProperty::ReadAfterWrite,
    ObjectStoreProperty::ConcurrentWriterSafe,
    ObjectStoreProperty::SupportsRemove,
]);

/// Immutable objects held in memory for the lifetime of the store.
#[derive(Debug, Default)]
pub struct MemoryObjectStore {
    objects: Mutex<BTreeMap<StorageObjectId, Vec<u8>>>,
}

impl MemoryObjectStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many objects the store holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.objects().len()
    }

    /// Whether the store holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects().is_empty()
    }

    /// Every identity the store holds, in identity order.
    ///
    /// This is the complete enumeration a reclamation or verification walk
    /// needs. It cannot fail: there is no iterator underneath it that could
    /// stop halfway and leave the walk unable to claim completeness.
    #[must_use]
    pub fn stored_identities(&self) -> Vec<StorageObjectId> {
        self.objects().keys().cloned().collect()
    }

    /// The one place the store's map is taken.
    ///
    /// A writer that panicked while holding the map poisoned it but cannot have
    /// left a partly written object: every mutation here is one map operation.
    /// The stored objects are therefore still exactly what they were, and
    /// refusing to serve them would discard sound state over an unrelated
    /// panic.
    fn objects(&self) -> MutexGuard<'_, BTreeMap<StorageObjectId, Vec<u8>>> {
        match self.objects.lock() {
            Ok(objects) => objects,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl PhysicalObjectStore for MemoryObjectStore {
    fn put_if_absent(&self, id: &StorageObjectId, bytes: &[u8]) -> StoreResult<PutOutcome> {
        let mut objects = self.objects();
        match objects.get(id) {
            None => {
                objects.insert(id.clone(), bytes.to_vec());
                Ok(PutOutcome::Stored)
            }
            Some(stored) if stored == bytes => Ok(PutOutcome::AlreadyPresent),
            Some(_) => Err(StoreError::new(
                id.as_str(),
                StoreErrorKind::ObjectIdentityConflict,
            )),
        }
    }

    fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
        Ok(self.objects().get(id).cloned())
    }

    fn contains(&self, id: &StorageObjectId) -> StoreResult<bool> {
        Ok(self.objects().contains_key(id))
    }

    fn stat(&self, id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
        Ok(self
            .objects()
            .get(id)
            .map(|bytes| ObjectStat::of_size(u64::try_from(bytes.len()).unwrap_or(u64::MAX))))
    }

    fn remove(&self, id: &StorageObjectId) -> StoreResult<bool> {
        Ok(self.objects().remove(id).is_some())
    }

    fn capabilities(&self) -> ObjectStoreCapabilities {
        MEMORY_CAPABILITIES
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::run_object_store_conformance;
    use std::sync::Arc;

    fn identity(name: &str) -> StorageObjectId {
        StorageObjectId::new(name).expect("a canonical identity")
    }

    #[test]
    fn the_in_memory_adapter_conforms_to_everything_it_claims() {
        let report = run_object_store_conformance(&MemoryObjectStore::new);

        assert!(
            report.is_clean(),
            "the in-memory adapter must honour its claims: {report}"
        );
        assert!(
            report
                .skipped()
                .any(|case| case.name() == "acknowledged_bytes_survive_reopen"),
            "an adapter that does not claim durability must have that case skipped, not passed"
        );
        assert_eq!(
            report.passed().count(),
            6,
            "a report of nothing but skips would not be evidence"
        );
    }

    #[test]
    fn an_empty_store_holds_and_reports_nothing() {
        let store = MemoryObjectStore::new();

        assert!(store.is_empty());
        assert_eq!(store.len(), 0);
        assert_eq!(store.stored_identities(), Vec::new());
        assert!(format!("{store:?}").contains("MemoryObjectStore"));
    }

    #[test]
    fn stored_identities_enumerate_everything_in_identity_order() {
        let store = MemoryObjectStore::new();
        for name in ["tree/cc/03", "tree/aa/01", "tree/bb/02"] {
            store
                .put_if_absent(&identity(name), name.as_bytes())
                .expect("stores");
        }

        assert_eq!(
            store.stored_identities(),
            vec![
                identity("tree/aa/01"),
                identity("tree/bb/02"),
                identity("tree/cc/03")
            ]
        );
        assert_eq!(store.len(), 3);
        assert!(!store.is_empty());
    }

    #[test]
    fn a_conflict_is_located_at_the_identity_that_is_already_taken() {
        let store = MemoryObjectStore::new();
        let id = identity("tree/aa/01");
        store.put_if_absent(&id, b"first").expect("stores");

        let conflict = store
            .put_if_absent(&id, b"second")
            .expect_err("different bytes never replace an installed object");
        assert_eq!(conflict.location(), "tree/aa/01");
        assert_eq!(conflict.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(store.get(&id).expect("reads"), Some(b"first".to_vec()));
    }

    #[test]
    fn the_adapter_claims_only_what_memory_can_promise() {
        let capabilities = MemoryObjectStore::new().capabilities();

        assert!(capabilities.claims(ObjectStoreProperty::AtomicCreateIfAbsent));
        assert!(capabilities.claims(ObjectStoreProperty::NoOverwrite));
        assert!(capabilities.claims(ObjectStoreProperty::ReadAfterWrite));
        assert!(capabilities.claims(ObjectStoreProperty::ConcurrentWriterSafe));
        assert!(capabilities.claims(ObjectStoreProperty::SupportsRemove));
        assert!(
            !capabilities.claims(ObjectStoreProperty::DurableAfterAck),
            "memory survives nothing and must not say otherwise"
        );
        assert!(!capabilities.claims(ObjectStoreProperty::VerifiesIntegrity));
        assert!(!capabilities.claims(ObjectStoreProperty::Streaming));
        assert_eq!(capabilities.max_object_bytes(), None);
    }

    #[test]
    fn a_poisoned_store_still_serves_the_objects_it_holds() {
        let store = Arc::new(MemoryObjectStore::new());
        let id = identity("tree/aa/01");
        store.put_if_absent(&id, b"sound bytes").expect("stores");

        let poisoner = store.clone();
        let panicked = std::thread::spawn(move || {
            let _held = poisoner.objects.lock().expect("takes the map");
            panic!("a writer died holding the map");
        })
        .join();

        assert!(panicked.is_err(), "the writer must actually have died");
        assert_eq!(
            store.get(&id).expect("reads"),
            Some(b"sound bytes".to_vec()),
            "an unrelated panic does not make sound objects unreadable"
        );
        assert_eq!(
            store.stat(&id).expect("stats").map(ObjectStat::size_bytes),
            Some(11)
        );
    }
}
