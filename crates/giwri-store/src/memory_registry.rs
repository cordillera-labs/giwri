//! A record registry that keeps its admissions in memory.
//!
//! This adapter exists so that the admission seam has a second implementation
//! from the beginning. One implementation cannot demonstrate that the contract
//! is free of its backend's shape; two can, and the shared conformance suite
//! runs against both unchanged. Everything here is ordinary maps and one
//! mutex — no transaction log, no barrier, no file — and the identity law,
//! atomic grouping, abandonment, and index rebuilding all still hold, which is
//! the evidence that none of those properties came from a database.
//!
//! It is the honest reference for an adapter that declines durability. It
//! claims idempotent convergence, conflict rejection, atomic groups, invisible
//! abandonment, read-after-finalization, kind-scoped discovery, rebuildable
//! indexes, and concurrent safety, and it claims neither durability nor the
//! defensive Preserve-before-Record check, because it survives nothing and
//! consults no content store. The structural half of the ordering law still
//! binds it: [`admit`](RecordTransaction::admit) takes a
//! [`Preserved`] token here as everywhere else.
//!
//! Nothing here is a test double. It is a real adapter with a small honest set
//! of promises, which is what the capability descriptor is for.

use crate::content::Preserved;
use crate::durability::{DurabilityObservation, RegistryFailPoint};
use crate::record_registry::{
    Finalized, RecordRegistry, RecordTransaction, RegisteredRecord, RegistryCapabilities,
    RegistryProperty,
};
use crate::store_error::{StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{RecordId, RecordKind};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

/// What a registry that lives only as long as the process can honestly promise.
const MEMORY_REGISTRY_CAPABILITIES: RegistryCapabilities = RegistryCapabilities::claiming(&[
    RegistryProperty::IdempotentAdmission,
    RegistryProperty::IdentityConflictRejected,
    RegistryProperty::AtomicGroup,
    RegistryProperty::AbandonedTransactionIsInvisible,
    RegistryProperty::ReadAfterFinalization,
    RegistryProperty::KindScopedEnumeration,
    RegistryProperty::RebuildableIndexes,
    RegistryProperty::ConcurrentTransactionSafe,
]);

/// The admissions, and the one rebuildable structure over them.
#[derive(Debug, Default)]
struct Admissions {
    /// The canonical association, keyed by the record identity's canonical
    /// rendering. This is the authority; everything else is derived from it.
    registered: BTreeMap<String, RegisteredRecord>,
    /// Kind-scoped discovery. Derived, discardable, and rebuildable from
    /// `registered` alone.
    by_kind: BTreeMap<&'static str, BTreeSet<String>>,
}

impl Admissions {
    fn index(&mut self, record: &RegisteredRecord) {
        self.by_kind
            .entry(record.kind().keyword())
            .or_default()
            .insert(record.key());
    }
}

/// Authoritative admissions held in memory for the lifetime of the registry.
#[derive(Debug, Default)]
pub struct MemoryRecordRegistry {
    admissions: Mutex<Admissions>,
    observation: DurabilityObservation,
}

impl MemoryRecordRegistry {
    /// A registry that has admitted nothing and that nobody is watching.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry whose transaction boundaries `observation` watches.
    #[must_use]
    pub fn observed_by(observation: DurabilityObservation) -> Self {
        Self {
            admissions: Mutex::new(Admissions::default()),
            observation,
        }
    }

    /// How many admissions the registry holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.admissions().registered.len()
    }

    /// Whether the registry has admitted nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.admissions().registered.is_empty()
    }

    /// Regenerates the kind-scoped index from the admitted associations,
    /// reporting how many admissions it indexed.
    ///
    /// The index is a lookup convenience and never canonical identity, so
    /// rebuilding it is always possible and can never change what the registry
    /// says is authoritative.
    pub fn rebuild_kind_index(&self) -> usize {
        let mut admissions = self.admissions();
        admissions.by_kind = BTreeMap::new();
        let records: Vec<RegisteredRecord> = admissions.registered.values().copied().collect();
        for record in &records {
            admissions.index(record);
        }
        records.len()
    }

    /// Discards the kind-scoped index without touching one admission.
    ///
    /// Losing an index is losing an optimisation. The test that proves it
    /// reaches this; ordinary operation has no reason to.
    #[cfg(test)]
    pub(crate) fn discard_kind_index(&self) {
        self.admissions().by_kind = BTreeMap::new();
    }

    /// The one place the admissions are taken.
    ///
    /// A writer that panicked while holding them cannot have left a partial
    /// group: a transaction applies its whole staged set under this one guard.
    /// Refusing to serve sound history because of an unrelated panic would
    /// discard authoritative facts, so the map is taken back rather than
    /// abandoned.
    fn admissions(&self) -> MutexGuard<'_, Admissions> {
        match self.admissions.lock() {
            Ok(admissions) => admissions,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl RecordRegistry for MemoryRecordRegistry {
    type Transaction<'registry> = MemoryTransaction<'registry>;

    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
        Ok(self.admissions().registered.get(&id.to_string()).copied())
    }

    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>> {
        let admissions = self.admissions();
        let Some(kind) = kind else {
            return Ok(admissions.registered.values().copied().collect());
        };
        let Some(keys) = admissions.by_kind.get(kind.keyword()) else {
            return Ok(Vec::new());
        };
        Ok(keys
            .iter()
            .filter_map(|key| admissions.registered.get(key).copied())
            .collect())
    }

    fn begin(&self) -> StoreResult<Self::Transaction<'_>> {
        self.observation
            .pass_registry(RegistryFailPoint::BeforeTransaction, "registry/memory")?;
        Ok(MemoryTransaction {
            registry: self,
            staged: BTreeMap::new(),
        })
    }

    fn capabilities(&self) -> RegistryCapabilities {
        MEMORY_REGISTRY_CAPABILITIES
    }
}

/// One group of admissions staged against an in-memory registry.
///
/// Staging is the whole abandonment story: an unfinalized transaction holds its
/// admissions and nothing else, so dropping it releases nothing and exposes
/// nothing.
#[derive(Debug)]
pub struct MemoryTransaction<'registry> {
    registry: &'registry MemoryRecordRegistry,
    staged: BTreeMap<String, RegisteredRecord>,
}

impl RecordTransaction for MemoryTransaction<'_> {
    fn admit(&mut self, id: RecordId, body: Preserved) -> StoreResult<()> {
        self.registry
            .observation
            .pass_registry(RegistryFailPoint::MidTransaction, &id.to_string())?;
        let record = RegisteredRecord::new(id, body.digest());
        let key = record.key();
        converges(self.staged.get(&key), &record)?;
        converges(self.registry.admissions().registered.get(&key), &record)?;
        self.staged.insert(key, record);
        Ok(())
    }

    fn finalize(self) -> StoreResult<Finalized> {
        let admitted: Vec<RegisteredRecord> = self.staged.into_values().collect();
        self.registry.observation.pass_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
            "registry/memory",
        )?;

        {
            let mut admissions = self.registry.admissions();
            for record in &admitted {
                converges(admissions.registered.get(&record.key()), record)?;
            }
            for record in &admitted {
                admissions.registered.insert(record.key(), *record);
                admissions.index(record);
            }
        }

        self.registry.observation.pass_registry(
            RegistryFailPoint::AfterFinalizationBarrier,
            "registry/memory",
        )?;
        self.registry
            .observation
            .pass_registry(RegistryFailPoint::BeforeAcknowledgement, "registry/memory")?;
        Ok(Finalized::of(admitted))
    }
}

/// Decides what an identity that is already spoken for means: convergence when
/// it names the same record body, and an integrity failure otherwise.
///
/// This is the one place the identity law is decided for this adapter, so the
/// answer cannot differ between the check an admission makes and the check
/// finalization makes.
fn converges(existing: Option<&RegisteredRecord>, admitted: &RegisteredRecord) -> StoreResult<()> {
    match existing {
        Some(existing) if existing.digest() != admitted.digest() => Err(StoreError::new(
            admitted.key(),
            StoreErrorKind::RecordIdentityConflict,
        )),
        Some(_) | None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assumed_durable::AssumedDurable;
    use crate::content::ContentStore;
    use crate::memory_objects::MemoryObjectStore;
    use crate::record_registry::PreservedContent;
    use crate::registry_conformance::run_record_registry_conformance;
    use giwri_domain::DigestDomain;
    use std::sync::Arc;

    fn bodies() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn body(store: &ContentStore<AssumedDurable<MemoryObjectStore>>, bytes: &[u8]) -> Preserved {
        store
            .preserve_body(DigestDomain::FileContent, bytes)
            .expect("preserves a record body")
    }

    #[test]
    fn the_in_memory_registry_conforms_to_everything_it_claims() {
        let report = run_record_registry_conformance(&MemoryRecordRegistry::new, &bodies());

        assert!(
            report.is_clean(),
            "the in-memory registry must honour its claims: {report}"
        );
        assert!(
            report
                .skipped()
                .any(|case| case.name() == "finalized_admissions_survive_reopen"),
            "an adapter that does not claim durability must have that case skipped, not passed"
        );
        assert!(
            report.passed().count() >= 6,
            "a report of nothing but skips would not be evidence: {report}"
        );
    }

    #[test]
    fn an_empty_registry_holds_and_reports_nothing() {
        let registry = MemoryRecordRegistry::new();
        let absent = RecordId::generate(RecordKind::Waking);

        assert!(registry.is_empty());
        assert_eq!(registry.len(), 0);
        assert_eq!(registry.lookup(absent), Ok(None));
        assert_eq!(registry.enumerate(None), Ok(Vec::new()));
        assert_eq!(registry.enumerate(Some(RecordKind::Waking)), Ok(Vec::new()));
        assert!(format!("{registry:?}").contains("MemoryRecordRegistry"));
    }

    #[test]
    fn an_abandoned_transaction_leaves_no_trace_of_itself() {
        let store = bodies();
        let registry = MemoryRecordRegistry::new();
        let id = RecordId::generate(RecordKind::Grimoire);

        {
            let mut transaction = registry.begin().expect("opens a transaction");
            transaction
                .admit(id, body(&store, b"an abandoned grimoire"))
                .expect("admits");
            assert!(format!("{transaction:?}").contains("MemoryTransaction"));
        }

        assert_eq!(registry.lookup(id), Ok(None));
        assert!(registry.is_empty());
    }

    #[test]
    fn the_kind_index_is_rebuildable_and_is_never_the_authority() {
        let store = bodies();
        let registry = MemoryRecordRegistry::new();
        let grimoire = RecordId::generate(RecordKind::Grimoire);
        let revision = RecordId::generate(RecordKind::RitualRevision);
        let mut transaction = registry.begin().expect("opens a transaction");
        transaction
            .admit(grimoire, body(&store, b"a grimoire body"))
            .expect("admits");
        transaction
            .admit(revision, body(&store, b"a revision body"))
            .expect("admits");
        transaction.finalize().expect("finalizes");
        let indexed = registry
            .enumerate(Some(RecordKind::Grimoire))
            .expect("enumerates");
        let everything = registry.enumerate(None).expect("enumerates");

        registry.discard_kind_index();

        assert_eq!(
            registry.lookup(grimoire).expect("looks up").map(|r| r.id()),
            Some(grimoire),
            "an identity survives the loss of an index: the index is not identity"
        );
        assert_eq!(
            registry.enumerate(None).expect("enumerates"),
            everything,
            "complete enumeration reads the admissions, never the index"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Grimoire))
                .expect("enumerates"),
            Vec::new(),
            "the discarded index must really be gone, or the rebuild proves nothing"
        );

        assert_eq!(registry.rebuild_kind_index(), 2);
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Grimoire))
                .expect("enumerates"),
            indexed,
            "a rebuilt index answers exactly what the original one did"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::RitualRevision))
                .expect("enumerates")
                .iter()
                .map(RegisteredRecord::id)
                .collect::<Vec<RecordId>>(),
            vec![revision]
        );
    }

    #[test]
    fn the_adapter_claims_only_what_memory_can_promise() {
        let capabilities = MemoryRecordRegistry::new().capabilities();

        for claimed in [
            RegistryProperty::IdempotentAdmission,
            RegistryProperty::IdentityConflictRejected,
            RegistryProperty::AtomicGroup,
            RegistryProperty::AbandonedTransactionIsInvisible,
            RegistryProperty::ReadAfterFinalization,
            RegistryProperty::KindScopedEnumeration,
            RegistryProperty::RebuildableIndexes,
            RegistryProperty::ConcurrentTransactionSafe,
        ] {
            assert!(capabilities.claims(claimed), "claims {claimed}");
        }
        assert!(
            !capabilities.claims(RegistryProperty::DurableAfterFinalization),
            "memory survives nothing and must not say otherwise"
        );
        assert!(
            !capabilities.claims(RegistryProperty::PreserveBeforeRecord),
            "an adapter with no content store cannot check that a body is there"
        );
        assert_eq!(capabilities.max_group_admissions(), None);
    }

    #[test]
    fn a_poisoned_registry_still_serves_the_history_it_holds() {
        let store = bodies();
        let registry = Arc::new(MemoryRecordRegistry::new());
        let id = RecordId::generate(RecordKind::Capture);
        let mut transaction = registry.begin().expect("opens a transaction");
        transaction
            .admit(id, body(&store, b"a sound capture"))
            .expect("admits");
        transaction.finalize().expect("finalizes");

        let poisoner = registry.clone();
        let panicked = std::thread::spawn(move || {
            let _held = poisoner.admissions.lock().expect("takes the admissions");
            panic!("a writer died holding the admissions");
        })
        .join();

        assert!(panicked.is_err(), "the writer must actually have died");
        assert_eq!(
            registry.lookup(id).expect("looks up").map(|r| r.id()),
            Some(id),
            "an unrelated panic does not make authoritative history unreadable"
        );
        assert_eq!(registry.len(), 1);
        assert!(!registry.is_empty());
    }

    #[test]
    fn a_transaction_stopped_at_a_boundary_admits_nothing() {
        use crate::durability::RecordingDurability;

        let store = bodies();
        for point in RegistryFailPoint::ALL {
            let observer = Arc::new(RecordingDurability::aborting_at_registry(point));
            let registry =
                MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));
            let id = RecordId::generate(RecordKind::Waking);

            let interrupted = match registry.begin() {
                Err(error) => error,
                Ok(mut transaction) => match transaction.admit(id, body(&store, b"a waking")) {
                    Err(error) => error,
                    Ok(()) => transaction
                        .finalize()
                        .expect_err("the observer stops the transaction"),
                },
            };
            assert_eq!(
                interrupted.kind(),
                &StoreErrorKind::TransactionInterrupted(point),
                "the interruption must name the boundary it happened at"
            );
            assert_eq!(
                observer.registry_reached().last(),
                Some(&point),
                "nothing may happen after the boundary that stopped the transaction"
            );

            let admitted = point >= RegistryFailPoint::AfterFinalizationBarrier;
            assert_eq!(
                registry.lookup(id).expect("looks up").is_some(),
                admitted,
                "a transaction stopped {point} leaves the admission {admitted} visible"
            );
        }
    }
}
