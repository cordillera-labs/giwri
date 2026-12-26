//! A read-only view of one registry's admissions, fixed when it was taken.
//!
//! Two kinds of reader want one. Recovery and inspection that must see a
//! single admission view hold the vector one `enumerate(None)` returned, so
//! that a sibling fact admitted midway through a read cannot appear in one
//! projection and not in the next. And a reader of a project another
//! invocation is writing — `giwri why`, `giwri status` — cannot open the
//! registry file at all, because its writer holds the backend's exclusive
//! lock for as long as it runs; [`RegistrySnapshot::read`] copies the file
//! between two of that writer's writes and reads the copy instead.
//!
//! Either way the view is a [`RecordRegistry`] that refuses every write. Its
//! type says so, rather than a convention: an admission into a copy would be
//! lost silently, so there is no transaction to begin.

use crate::content::Preserved;
use crate::record_registry::{
    Finalized, RecordRegistry, RecordTransaction, RegisteredRecord, RegistryCapabilities,
};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{RecordId, RecordKind};
use std::path::Path;

/// Read-only authority over one already enumerated admission vector.
///
/// Exhaustive verification and promised-state classification run against it
/// with their ordinary trusted behavior, while every registry read observes
/// exactly the admissions it was built from.
#[derive(Debug)]
pub struct RegistrySnapshot {
    admissions: Vec<RegisteredRecord>,
}

impl RegistrySnapshot {
    /// A snapshot of exactly `admissions`, in the order given.
    #[must_use]
    pub fn new(admissions: Vec<RegisteredRecord>) -> Self {
        Self { admissions }
    }

    /// Every admission the durable registry beneath `project_root` holds,
    /// read without opening the registry file and without creating,
    /// repairing or changing anything in the project.
    ///
    /// The file's bytes are copied while its writer, if there is one, is
    /// between two writes — the state a killed writer would leave — and the
    /// copy is recovered in memory by the backend's own checksums. Every
    /// finalized group is therefore wholly present or wholly absent, and an
    /// active run's unfinished work is simply not there yet. An absent
    /// registry is an empty history.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::UnreadableRecordRegistry`] when the registry
    /// or its lock file cannot be read, when the copy is not a registry the
    /// backend can open, or when a stored admission does not decode.
    pub fn read(project_root: &Path) -> StoreResult<Self> {
        crate::durable_registry::admissions_between_writes(project_root).map(Self::new)
    }

    /// Every admission this snapshot holds, in the order it was built from.
    #[must_use]
    pub fn admissions(&self) -> &[RegisteredRecord] {
        &self.admissions
    }
}

impl RecordRegistry for RegistrySnapshot {
    type Transaction<'registry>
        = SnapshotTransaction
    where
        Self: 'registry;

    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
        Ok(self
            .admissions
            .iter()
            .copied()
            .find(|registered| registered.id() == id))
    }

    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>> {
        Ok(self
            .admissions
            .iter()
            .copied()
            .filter(|registered| kind.is_none_or(|kind| registered.kind() == kind))
            .collect())
    }

    fn begin(&self) -> StoreResult<Self::Transaction<'_>> {
        Err(snapshot_is_read_only())
    }

    fn capabilities(&self) -> RegistryCapabilities {
        RegistryCapabilities::none()
    }
}

/// A transaction type that can never be opened from a [`RegistrySnapshot`],
/// and that admits and finalizes nothing even when built directly.
#[derive(Debug)]
pub struct SnapshotTransaction;

impl RecordTransaction for SnapshotTransaction {
    fn admit(&mut self, _id: RecordId, _body: Preserved) -> StoreResult<()> {
        Err(snapshot_is_read_only())
    }

    fn finalize(self) -> StoreResult<Finalized> {
        Err(snapshot_is_read_only())
    }
}

fn snapshot_is_read_only() -> StoreError {
    StoreError::new(
        "registry-snapshot",
        StoreErrorKind::UnwritableRecordRegistry("a registry snapshot is read-only".to_owned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{ContentDigest, DigestDomain};

    fn admitted(kind: RecordKind, body: &[u8]) -> RegisteredRecord {
        RegisteredRecord::new(
            RecordId::generate(kind),
            ContentDigest::compute(DigestDomain::FileContent, body),
        )
    }

    #[test]
    fn a_snapshot_reads_only_its_admissions_and_refuses_all_writes() {
        let instance = admitted(RecordKind::GraphInstance, b"an instance body");
        let waking = admitted(RecordKind::Waking, b"a waking body");
        let admissions = vec![instance, waking];
        let snapshot = RegistrySnapshot::new(admissions.clone());

        assert_eq!(snapshot.admissions(), admissions.as_slice());
        assert_eq!(snapshot.lookup(instance.id()), Ok(Some(instance)));
        assert_eq!(
            snapshot.lookup(RecordId::generate(RecordKind::Waking)),
            Ok(None),
            "an absent identity remains absent"
        );
        assert_eq!(snapshot.enumerate(None), Ok(admissions));
        assert_eq!(
            snapshot.enumerate(Some(RecordKind::GraphInstance)),
            Ok(vec![instance]),
            "kind-scoped enumeration is filtered from the immutable view"
        );
        assert_eq!(
            snapshot.enumerate(Some(RecordKind::Capture)),
            Ok(Vec::new()),
            "an empty kind projection stays empty"
        );
        assert_eq!(snapshot.capabilities(), RegistryCapabilities::none());

        assert!(matches!(
            snapshot.begin(),
            Err(error) if error == snapshot_is_read_only()
        ));
        let mut transaction = SnapshotTransaction;
        assert_eq!(
            transaction.admit(
                RecordId::generate(RecordKind::Capture),
                Preserved::forged_for(waking.digest()),
            ),
            Err(snapshot_is_read_only()),
            "even a directly constructed snapshot transaction cannot admit"
        );
        assert_eq!(
            SnapshotTransaction
                .finalize()
                .expect_err("finalize is impossible"),
            snapshot_is_read_only(),
            "direct finalization is also refused"
        );
        assert!(format!("{transaction:?}").contains("SnapshotTransaction"));
        assert!(format!("{snapshot:?}").contains("RegistrySnapshot"));
    }
}
