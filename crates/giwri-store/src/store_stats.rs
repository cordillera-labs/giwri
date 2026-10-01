//! Current local content-inventory statistics.

use crate::object_store::PhysicalObjectStore;
use crate::recovery::EnumeratesContent;
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};

/// Current complete content inventory statistics, measured on demand.
///
/// Enumeration and per-object stat calls are not one transactional snapshot:
/// concurrent insertions may be seen on a later query, and an enumerated
/// object that disappears before it can be statted makes collection fail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentInventoryStats {
    object_count: usize,
    retained_payload_bytes: u64,
}

impl ContentInventoryStats {
    /// Measures one complete inventory and each object's retained payload size.
    ///
    /// # Errors
    ///
    /// Returns the underlying enumeration or stat error, refuses an object
    /// that disappears after enumeration, and rejects totals that exceed
    /// `u64`.
    pub fn collect<P: PhysicalObjectStore + EnumeratesContent>(objects: &P) -> StoreResult<Self> {
        let identities = objects.stored_identities()?;
        let mut retained_payload_bytes = 0_u64;
        for identity in &identities {
            let Some(stat) = objects.stat(identity)? else {
                return Err(StoreError::new(
                    identity.to_string(),
                    StoreErrorKind::UnreadableObjectStore(
                        "object disappeared while collecting the content inventory".to_owned(),
                    ),
                ));
            };
            retained_payload_bytes = retained_payload_bytes
                .checked_add(stat.size_bytes())
                .ok_or_else(|| {
                    StoreError::new(
                        identity.to_string(),
                        StoreErrorKind::UnreadableObjectStore(
                            "retained payload byte total exceeds u64".to_owned(),
                        ),
                    )
                })?;
        }
        Ok(Self {
            object_count: identities.len(),
            retained_payload_bytes,
        })
    }

    /// Number of currently retained immutable objects.
    #[must_use]
    pub const fn object_count(self) -> usize {
        self.object_count
    }

    /// Sum of object payload sizes, not physical I/O or allocated disk space.
    #[must_use]
    pub const fn retained_payload_bytes(self) -> u64 {
        self.retained_payload_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object_store::{
        ObjectStat, ObjectStoreCapabilities, PhysicalObjectStore, PutOutcome,
    };
    use crate::recovery::EnumeratesContent;
    use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
    use giwri_domain::StorageObjectId;

    #[derive(Debug)]
    struct InventoryFixture {
        identities: Vec<StorageObjectId>,
        sizes: Vec<u64>,
        refuse_enumeration: bool,
        missing_last_object: bool,
        fail_stat: bool,
    }

    impl PhysicalObjectStore for InventoryFixture {
        fn put_if_absent(&self, _id: &StorageObjectId, _bytes: &[u8]) -> StoreResult<PutOutcome> {
            Err(unused_operation())
        }

        fn get(&self, _id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
            Err(unused_operation())
        }

        fn contains(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            Err(unused_operation())
        }

        fn stat(&self, id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
            if self.fail_stat {
                return Err(unused_operation());
            }
            let index = self
                .identities
                .iter()
                .position(|candidate| candidate == id)
                .expect("the inventory only asks about its own identities");
            if self.missing_last_object && index + 1 == self.identities.len() {
                return Ok(None);
            }
            Ok(Some(ObjectStat::of_size(self.sizes[index])))
        }

        fn remove(&self, _id: &StorageObjectId) -> StoreResult<bool> {
            Err(unused_operation())
        }

        fn capabilities(&self) -> ObjectStoreCapabilities {
            ObjectStoreCapabilities::none()
        }
    }

    impl EnumeratesContent for InventoryFixture {
        fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
            if self.refuse_enumeration {
                Err(StoreError::new(
                    "fixture",
                    StoreErrorKind::UnreadableObjectStore("enumeration refused".to_owned()),
                ))
            } else {
                Ok(self.identities.clone())
            }
        }
    }

    fn unused_operation() -> StoreError {
        StoreError::new(
            "fixture",
            StoreErrorKind::UnreadableObjectStore("unused fixture operation".to_owned()),
        )
    }

    fn identity(value: &str) -> StorageObjectId {
        StorageObjectId::new(value).expect("a fixture identity is canonical")
    }

    fn fixture(sizes: &[u64]) -> InventoryFixture {
        InventoryFixture {
            identities: (0..sizes.len())
                .map(|index| identity(&format!("file/object-{index}")))
                .collect(),
            sizes: sizes.to_vec(),
            refuse_enumeration: false,
            missing_last_object: false,
            fail_stat: false,
        }
    }

    #[test]
    fn the_inventory_fixture_refuses_every_unneeded_physical_operation() {
        let store = fixture(&[]);
        let id = identity("file/aa/unused");

        assert!(store.put_if_absent(&id, b"unused").is_err());
        assert!(store.get(&id).is_err());
        assert!(store.contains(&id).is_err());
        assert!(store.remove(&id).is_err());
        assert_eq!(store.capabilities(), ObjectStoreCapabilities::none());
    }

    #[test]
    fn inventory_reports_object_count_and_retained_payload_bytes() {
        let store = fixture(&[7, 11]);

        let stats = ContentInventoryStats::collect(&store).expect("the inventory is complete");

        assert_eq!(stats.object_count(), 2);
        assert_eq!(stats.retained_payload_bytes(), 18);
    }

    #[test]
    fn duplicate_preserves_count_one_retained_object_but_each_put_submits_payload() {
        let root = tempfile::tempdir().expect("a temporary project");
        let store = crate::LocalObjectStore::create(root.path()).expect("the local store opens");
        let first = identity("file/aa/first");
        let second = identity("file/bb/second");

        assert_eq!(
            store.put_if_absent(&first, b"first"),
            Ok(PutOutcome::Stored)
        );
        assert_eq!(
            store.put_if_absent(&first, b"first"),
            Ok(PutOutcome::AlreadyPresent)
        );
        assert_eq!(
            store.put_if_absent(&second, b"second!"),
            Ok(PutOutcome::Stored)
        );

        let stats = ContentInventoryStats::collect(&store).expect("the inventory is complete");

        assert_eq!(stats.object_count(), 2);
        assert_eq!(stats.retained_payload_bytes(), 12);
    }

    #[test]
    fn an_empty_complete_inventory_reports_zero() {
        let store = fixture(&[]);

        let stats = ContentInventoryStats::collect(&store).expect("the inventory is empty");

        assert_eq!(stats.object_count(), 0);
        assert_eq!(stats.retained_payload_bytes(), 0);
    }

    #[test]
    fn an_incomplete_inventory_is_an_error_not_a_partial_total() {
        let mut store = fixture(&[7]);
        store.refuse_enumeration = true;

        let error = ContentInventoryStats::collect(&store).expect_err("enumeration refused");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(message) if message == "enumeration refused"
        ));
    }

    #[test]
    fn a_disappeared_object_is_not_silently_omitted_from_the_total() {
        let mut store = fixture(&[7, 11]);
        store.missing_last_object = true;

        let error = ContentInventoryStats::collect(&store).expect_err("one stat missed");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(message)
                if message.contains("disappeared")
        ));
    }

    #[test]
    fn a_failed_stat_is_propagated_without_reporting_a_partial_total() {
        let mut store = fixture(&[7]);
        store.fail_stat = true;

        let error = ContentInventoryStats::collect(&store).expect_err("stat refused");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(message)
                if message == "unused fixture operation"
        ));
    }

    #[test]
    fn a_total_that_cannot_fit_the_public_counter_is_refused() {
        let store = fixture(&[u64::MAX, 1]);

        let error = ContentInventoryStats::collect(&store).expect_err("the total overflows");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(message)
                if message.contains("exceeds u64")
        ));
    }
}
