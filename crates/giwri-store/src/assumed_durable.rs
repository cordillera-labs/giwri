//! A physical adapter whose durability is *assumed* rather than promised.
//!
//! [`ContentStore::preserve`](crate::ContentStore::preserve) refuses an adapter
//! that does not claim [`ObjectStoreProperty::DurableAfterAck`], because a
//! successful Preserve means the bytes survive a crash and an adapter that
//! cannot promise that cannot complete one. That is the right law for the
//! engine and the wrong ergonomics for the hundreds of semantic tests that
//! exercise dataflow, history, and recovery *logic* over
//! [`MemoryObjectStore`](crate::MemoryObjectStore) and never ask whether
//! anything survived a power cut.
//!
//! [`AssumedDurable`] is that distinction made visible in the type. It forwards
//! every operation to the adapter it wraps and adds exactly one claim,
//! `DurableAfterAck`, on the wrapped adapter's behalf. The claim is an
//! assumption stated by the fixture that chose the wrapper, never evidence
//! gathered from the adapter: a test over `AssumedDurable<MemoryObjectStore>`
//! is a fast semantic fixture and may be cited for nothing about durability.
//! Tests that claim crash or power-loss behaviour use
//! [`LocalObjectStore`](crate::LocalObjectStore), whose claim the conformance
//! and crash suites actually exercise.
//!
//! Nothing in engine code constructs one. It is exported so fixtures in other
//! crates can name the assumption where they make it, instead of the
//! assumption living silently inside the store.

use crate::object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore, PutOutcome,
};
use crate::recovery::EnumeratesContent;
use crate::store_error::StoreResult;
use giwri_domain::StorageObjectId;
use std::ops::Deref;

/// `P`, plus a `DurableAfterAck` claim the fixture makes on its behalf.
#[derive(Debug, Default)]
pub struct AssumedDurable<P> {
    inner: P,
}

impl<P> AssumedDurable<P> {
    /// Wraps `inner`, asserting — not establishing — that what it acknowledges
    /// is durable.
    #[must_use]
    pub const fn new(inner: P) -> Self {
        Self { inner }
    }

    /// The adapter underneath, exactly as it is.
    #[must_use]
    pub const fn inner(&self) -> &P {
        &self.inner
    }
}

impl<P> Deref for AssumedDurable<P> {
    type Target = P;

    fn deref(&self) -> &P {
        &self.inner
    }
}

impl<P: PhysicalObjectStore> PhysicalObjectStore for AssumedDurable<P> {
    fn put_if_absent(&self, id: &StorageObjectId, bytes: &[u8]) -> StoreResult<PutOutcome> {
        self.inner.put_if_absent(id, bytes)
    }

    fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
        self.inner.get(id)
    }

    fn contains(&self, id: &StorageObjectId) -> StoreResult<bool> {
        self.inner.contains(id)
    }

    fn stat(&self, id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
        self.inner.stat(id)
    }

    fn remove(&self, id: &StorageObjectId) -> StoreResult<bool> {
        self.inner.remove(id)
    }

    fn capabilities(&self) -> ObjectStoreCapabilities {
        self.inner
            .capabilities()
            .also_claiming(ObjectStoreProperty::DurableAfterAck)
    }
}

impl<P: EnumeratesContent> EnumeratesContent for AssumedDurable<P> {
    fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
        self.inner.stored_identities()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory_objects::MemoryObjectStore;

    fn identity(name: &str) -> StorageObjectId {
        StorageObjectId::new(name).expect("a canonical identity")
    }

    /// The wrapper adds exactly one claim and changes nothing else about what
    /// the adapter promises.
    #[test]
    fn the_wrapper_adds_exactly_the_durability_claim() {
        let plain = MemoryObjectStore::new();
        let assumed = AssumedDurable::new(MemoryObjectStore::new());

        assert!(
            !plain
                .capabilities()
                .claims(ObjectStoreProperty::DurableAfterAck)
        );
        assert!(
            assumed
                .capabilities()
                .claims(ObjectStoreProperty::DurableAfterAck)
        );
        for property in ObjectStoreProperty::ALL {
            if property != ObjectStoreProperty::DurableAfterAck {
                assert_eq!(
                    plain.capabilities().claims(property),
                    assumed.capabilities().claims(property),
                    "{property:?} is the wrapped adapter's own answer"
                );
            }
        }
        assert!(format!("{assumed:?}").contains("AssumedDurable"));
        assert!(AssumedDurable::<MemoryObjectStore>::default().is_empty());
    }

    /// Every operation reaches the wrapped adapter unchanged, and the adapter
    /// is reachable both through `inner` and by dereference.
    #[test]
    fn every_operation_is_forwarded_to_the_wrapped_adapter() {
        let assumed = AssumedDurable::new(MemoryObjectStore::new());
        let id = identity("objects/aa/bb");

        assert_eq!(
            assumed.put_if_absent(&id, b"bytes").unwrap(),
            PutOutcome::Stored
        );
        assert_eq!(
            assumed.put_if_absent(&id, b"bytes").unwrap(),
            PutOutcome::AlreadyPresent
        );
        assert_eq!(assumed.get(&id).unwrap(), Some(b"bytes".to_vec()));
        assert!(assumed.contains(&id).unwrap());
        assert_eq!(assumed.stat(&id).unwrap(), Some(ObjectStat::of_size(5)));
        assert_eq!(assumed.stored_identities().unwrap(), vec![id.clone()]);
        assert_eq!(assumed.inner().len(), 1);
        assert_eq!(
            assumed.len(),
            1,
            "dereference reaches the adapter's own API"
        );
        assert!(assumed.remove(&id).unwrap());
        assert!(assumed.inner().is_empty());
        assert_eq!(assumed.get(&id).unwrap(), None);
    }
}
