//! The physical object adapter seam, and the properties an adapter claims.
//!
//! Everything immutable GIWRI keeps eventually becomes bytes under a
//! [`StorageObjectId`], and this trait is the entire vocabulary the layers
//! above use to put them there. It is deliberately small: five operations and a
//! statement of what the backend can actually promise. A filesystem, an
//! embedded database, a machine-local service, and a remote object store should
//! all be reachable through it without any of them leaking into semantic
//! identity.
//!
//! The one invariant that is not negotiable is:
//!
//! > **`put_if_absent` may converge with an identical concurrent write; it must
//! > never replace different existing bytes under the same identity.**
//!
//! Concurrent execution races to add identical immutable information all the
//! time. It must never race to clobber existing authoritative information.
//!
//! Backends do not have identical guarantees and the abstraction refuses to
//! pretend otherwise. Each adapter declares [`ObjectStoreCapabilities`], and
//! the shared conformance suite runs exactly the cases the adapter claims and
//! records the rest as skipped. Claiming a property and failing its case is a
//! hard failure; declining to claim one is an honest answer.

use crate::store_error::StoreResult;
use giwri_domain::StorageObjectId;
use std::fmt;

/// One property a physical object adapter may claim.
///
/// These are the executable form of the backend guarantees the storage
/// semantics require an adapter to be validated against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjectStoreProperty {
    /// Installing an object under an unused identity is one indivisible step;
    /// concurrent writers cannot both believe they created it.
    AtomicCreateIfAbsent,
    /// An installed object is never replaced through this interface.
    NoOverwrite,
    /// A successful write is visible to the next read.
    ReadAfterWrite,
    /// A successful write has crossed its durability barrier before it
    /// acknowledges.
    DurableAfterAck,
    /// Independent writers may use the store concurrently without corrupting
    /// each other's objects.
    ConcurrentWriterSafe,
    /// The backend itself verifies object integrity on read. The logical CAS
    /// verifies content identity regardless, so this is an optimisation
    /// opportunity rather than a requirement.
    VerifiesIntegrity,
    /// Objects can be written and read without holding them whole in memory.
    Streaming,
    /// Objects can be removed by administrative authority.
    SupportsRemove,
}

impl ObjectStoreProperty {
    /// Every property an adapter may claim.
    pub const ALL: [Self; 8] = [
        Self::AtomicCreateIfAbsent,
        Self::NoOverwrite,
        Self::ReadAfterWrite,
        Self::DurableAfterAck,
        Self::ConcurrentWriterSafe,
        Self::VerifiesIntegrity,
        Self::Streaming,
        Self::SupportsRemove,
    ];

    /// The stable machine name of this property.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AtomicCreateIfAbsent => "atomic_create_if_absent",
            Self::NoOverwrite => "no_overwrite",
            Self::ReadAfterWrite => "read_after_write",
            Self::DurableAfterAck => "durable_after_ack",
            Self::ConcurrentWriterSafe => "concurrent_writer_safe",
            Self::VerifiesIntegrity => "verifies_integrity",
            Self::Streaming => "streaming",
            Self::SupportsRemove => "supports_remove",
        }
    }

    const fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

impl fmt::Display for ObjectStoreProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What one physical object adapter promises.
///
/// Capabilities are a claim the adapter makes about itself and the conformance
/// suite then holds it to. They are carried as a set of named properties rather
/// than a row of booleans so that a suite can iterate them, report which ones no
/// case exercises, and never silently gain an unchecked field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectStoreCapabilities {
    claimed: u16,
    max_object_bytes: Option<u64>,
}

impl ObjectStoreCapabilities {
    /// An adapter that claims nothing.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            claimed: 0,
            max_object_bytes: None,
        }
    }

    /// An adapter that claims exactly `properties`.
    #[must_use]
    pub const fn claiming(properties: &[ObjectStoreProperty]) -> Self {
        let mut claimed = 0;
        let mut index = 0;
        while index < properties.len() {
            claimed |= properties[index].bit();
            index += 1;
        }
        Self {
            claimed,
            max_object_bytes: None,
        }
    }

    /// The same claims plus `property`, everything else unchanged.
    #[must_use]
    pub const fn also_claiming(self, property: ObjectStoreProperty) -> Self {
        Self {
            claimed: self.claimed | property.bit(),
            ..self
        }
    }

    /// The same claim, with a practical largest object size declared.
    #[must_use]
    pub const fn within(self, max_object_bytes: u64) -> Self {
        Self {
            max_object_bytes: Some(max_object_bytes),
            ..self
        }
    }

    /// Whether this adapter claims `property`.
    #[must_use]
    pub const fn claims(self, property: ObjectStoreProperty) -> bool {
        self.claimed & property.bit() != 0
    }

    /// The largest object this adapter is prepared to hold, where it declares
    /// one. `None` means the adapter declares no practical limit of its own.
    #[must_use]
    pub const fn max_object_bytes(self) -> Option<u64> {
        self.max_object_bytes
    }
}

impl fmt::Display for ObjectStoreCapabilities {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for property in ObjectStoreProperty::ALL {
            if self.claims(property) {
                if !first {
                    f.write_str(", ")?;
                }
                f.write_str(property.as_str())?;
                first = false;
            }
        }
        if first {
            f.write_str("nothing claimed")?;
        }
        match self.max_object_bytes {
            Some(limit) => write!(f, "; at most {limit} bytes per object"),
            None => Ok(()),
        }
    }
}

/// What one `put_if_absent` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutOutcome {
    /// This call installed the object.
    Stored,
    /// The identity already named these exact bytes. Two writers converging on
    /// identical immutable information is ordinary, not an error.
    AlreadyPresent,
}

impl PutOutcome {
    /// Whether this call is the one that installed the object.
    #[must_use]
    pub const fn stored(self) -> bool {
        matches!(self, Self::Stored)
    }
}

/// What an adapter knows about a stored object without reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectStat {
    size_bytes: u64,
}

impl ObjectStat {
    #[must_use]
    pub const fn of_size(size_bytes: u64) -> Self {
        Self { size_bytes }
    }

    #[must_use]
    pub const fn size_bytes(self) -> u64 {
        self.size_bytes
    }
}

/// A store of immutable physical objects addressed by [`StorageObjectId`].
///
/// Implementations must never make physical representation visible to the
/// layers above: identity in, bytes out, and nothing about how or where.
pub trait PhysicalObjectStore {
    /// Installs `bytes` under `id` unless the identity is already taken.
    ///
    /// # Errors
    ///
    /// Returns [`crate::StoreErrorKind::ObjectIdentityConflict`] when `id`
    /// already names different bytes, or a storage failure when the backend
    /// cannot complete the insertion.
    fn put_if_absent(&self, id: &StorageObjectId, bytes: &[u8]) -> StoreResult<PutOutcome>;

    /// The bytes stored under `id`, or `None` when nothing is stored there.
    ///
    /// # Errors
    ///
    /// Returns a storage failure when the backend cannot answer.
    fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>>;

    /// Whether anything is stored under `id`.
    ///
    /// Presence is not preservation and not authority: it answers only that
    /// some bytes exist here.
    ///
    /// # Errors
    ///
    /// Returns a storage failure when the backend cannot answer.
    fn contains(&self, id: &StorageObjectId) -> StoreResult<bool>;

    /// What the backend knows about `id` without reading the object.
    ///
    /// # Errors
    ///
    /// Returns a storage failure when the backend cannot answer.
    fn stat(&self, id: &StorageObjectId) -> StoreResult<Option<ObjectStat>>;

    /// Removes the object stored under `id`, reporting whether anything was
    /// there.
    ///
    /// This is administrative authority only. Nothing in ordinary execution
    /// removes immutable objects; reclamation of unreferenced residue is a
    /// maintenance operation that reaches the store through this seam.
    ///
    /// # Errors
    ///
    /// Returns a storage failure when the backend cannot complete the removal.
    fn remove(&self, id: &StorageObjectId) -> StoreResult<bool>;

    /// What this adapter promises.
    fn capabilities(&self) -> ObjectStoreCapabilities;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_property_has_a_stable_name_and_its_own_bit() {
        let expected = [
            (
                ObjectStoreProperty::AtomicCreateIfAbsent,
                "atomic_create_if_absent",
            ),
            (ObjectStoreProperty::NoOverwrite, "no_overwrite"),
            (ObjectStoreProperty::ReadAfterWrite, "read_after_write"),
            (ObjectStoreProperty::DurableAfterAck, "durable_after_ack"),
            (
                ObjectStoreProperty::ConcurrentWriterSafe,
                "concurrent_writer_safe",
            ),
            (ObjectStoreProperty::VerifiesIntegrity, "verifies_integrity"),
            (ObjectStoreProperty::Streaming, "streaming"),
            (ObjectStoreProperty::SupportsRemove, "supports_remove"),
        ];

        assert_eq!(expected.len(), ObjectStoreProperty::ALL.len());
        let mut bits = Vec::new();
        for (index, (property, name)) in expected.into_iter().enumerate() {
            assert_eq!(ObjectStoreProperty::ALL[index], property);
            assert_eq!(property.as_str(), name);
            assert_eq!(property.to_string(), name);
            bits.push(property.bit());
        }
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(
            bits.len(),
            ObjectStoreProperty::ALL.len(),
            "no two properties may share a bit"
        );
    }

    #[test]
    fn a_claim_answers_for_every_property_it_did_and_did_not_make() {
        let claimed = ObjectStoreCapabilities::claiming(&[
            ObjectStoreProperty::NoOverwrite,
            ObjectStoreProperty::ReadAfterWrite,
        ]);

        for property in ObjectStoreProperty::ALL {
            let expected = matches!(
                property,
                ObjectStoreProperty::NoOverwrite | ObjectStoreProperty::ReadAfterWrite
            );
            assert_eq!(claimed.claims(property), expected, "for {property}");
        }

        assert_eq!(claimed.max_object_bytes(), None);
        assert_eq!(claimed.within(4096).max_object_bytes(), Some(4096));
        assert_eq!(
            claimed.to_string(),
            "no_overwrite, read_after_write",
            "properties render in declaration order"
        );
        assert_eq!(
            claimed.within(4096).to_string(),
            "no_overwrite, read_after_write; at most 4096 bytes per object"
        );
    }

    #[test]
    fn an_adapter_that_claims_nothing_says_so() {
        let nothing = ObjectStoreCapabilities::none();

        for property in ObjectStoreProperty::ALL {
            assert!(!nothing.claims(property), "for {property}");
        }
        assert_eq!(nothing, ObjectStoreCapabilities::claiming(&[]));
        assert_eq!(nothing.to_string(), "nothing claimed");
        assert_eq!(
            nothing.within(16).to_string(),
            "nothing claimed; at most 16 bytes per object"
        );
        assert!(format!("{nothing:?}").contains("ObjectStoreCapabilities"));
    }

    #[test]
    fn outcomes_and_statistics_report_what_the_backend_did() {
        assert!(PutOutcome::Stored.stored());
        assert!(!PutOutcome::AlreadyPresent.stored());
        assert_eq!(PutOutcome::Stored, PutOutcome::Stored);
        assert!(format!("{:?}", PutOutcome::AlreadyPresent).contains("AlreadyPresent"));

        let stat = ObjectStat::of_size(19);
        assert_eq!(stat.size_bytes(), 19);
        assert_eq!(stat, ObjectStat::of_size(19));
        assert!(format!("{stat:?}").contains("ObjectStat"));
    }

    #[test]
    fn also_claiming_adds_one_property_and_keeps_the_rest() {
        let base = ObjectStoreCapabilities::claiming(&[ObjectStoreProperty::NoOverwrite]).within(7);
        let widened = base.also_claiming(ObjectStoreProperty::DurableAfterAck);

        assert!(widened.claims(ObjectStoreProperty::NoOverwrite));
        assert!(widened.claims(ObjectStoreProperty::DurableAfterAck));
        assert!(!widened.claims(ObjectStoreProperty::SupportsRemove));
        assert_eq!(widened.max_object_bytes(), Some(7));
        assert_eq!(
            widened.also_claiming(ObjectStoreProperty::DurableAfterAck),
            widened,
            "claiming a property twice is one claim"
        );
    }
}
