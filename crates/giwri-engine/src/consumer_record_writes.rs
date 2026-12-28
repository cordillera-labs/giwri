//! The registry transactions of the consumer-declared runtime.
//!
//! Every body is preserved in the CAS first; then the facts of one decision
//! become authoritative in one registry transaction
//! (`docs/conditional-admission-record-freeze.md` §4). A crash before the
//! transaction leaves only unreferenced content; a crash after it leaves the
//! whole decision. No partial admission (an Activation without its input set
//! or decision, a visit without its entry) is representable.

use crate::{
    ActivationRecord, AdmissionRecord, ExhaustionRecord, ExpansionInstanceRecord,
    GatherResolutionRecord, GroupResultRecord, GroupStopRecord, LoopVisitRecord,
    MappedOccurrenceRecord, MemberClaimRecord, ResolvedInputSet, TerminalDisposition,
};
use giwri_domain::{DigestDomain, RecordId};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};

/// One admitted consumer: its decision, Activation, input set, and minted
/// visit.
#[derive(Debug, Clone)]
pub struct ConsumerAdmissionWrite<'a> {
    /// The decision.
    pub decision: &'a AdmissionRecord,
    /// The Activation it admits.
    pub activation: &'a ActivationRecord,
    /// The inputs that Activation runs against.
    pub inputs: &'a ResolvedInputSet,
    /// A loop entry's new visit.
    pub visit: Option<&'a LoopVisitRecord>,
}

/// One consumer-declared fact other than an admission.
#[derive(Debug, Clone, Copy)]
pub enum ConsumerFactWrite<'a> {
    /// A loop's exhaustion.
    Exhaustion(&'a ExhaustionRecord),
    /// A group occurrence's fail-fast stop.
    Stop(&'a GroupStopRecord),
    /// A group occurrence's result.
    Result(&'a GroupResultRecord),
    /// A claim on one fail-fast member.
    Claim(&'a MemberClaimRecord),
    /// A member cancelled before launch: its cancel claim and its
    /// `cancelled` fate, which are authoritative together or not at all.
    Cancellation {
        /// The cancel claim.
        claim: &'a MemberClaimRecord,
        /// The member's fate.
        terminal: &'a TerminalDisposition,
    },
    /// A group occurrence's stop and every claim it makes, in one
    /// transaction (plan §4.8): a stop claim for each launched member that
    /// has not won its settlement, and a cancel claim with its `cancelled`
    /// fate for each member still queued. No crash can leave a stop whose
    /// open members are unclaimed.
    Stopping {
        /// The occurrence's `GroupStop`.
        stop: &'a GroupStopRecord,
        /// The stop and cancel claims.
        claims: &'a [MemberClaimRecord],
        /// The queued members' fates.
        cancelled: &'a [TerminalDisposition],
    },
    /// A stopped launched member's `cancelled` fate: the stable identity its
    /// stop claim named, written by its runner or by fenced recovery.
    Closure(&'a TerminalDisposition),
    /// One expansion visit and every member it recorded, authoritative
    /// together: no crash can leave a membership with a member missing.
    Expansion {
        /// The visit.
        instance: &'a ExpansionInstanceRecord,
        /// Its occurrences, none when it failed.
        occurrences: &'a [MappedOccurrenceRecord],
    },
    /// A Gather's resolution over one settled expansion.
    Gather(&'a GatherResolutionRecord),
}

fn admit_all<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    bodies: &[(RecordId, DigestDomain, Vec<u8>)],
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = bodies
        .iter()
        .map(|(id, domain, bytes)| Ok((*id, content.preserve(*domain, bytes)?)))
        .collect::<Result<Vec<_>, StoreError>>()?;
    let mut transaction = registry.begin()?;
    for (id, body) in preserved {
        transaction.admit(id, body)?;
    }
    transaction.finalize()
}

/// Make one admission authoritative, atomically.
///
/// # Errors
///
/// Returns the storage failure; nothing is admitted unless all is.
pub fn record_consumer_admission<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    write: &ConsumerAdmissionWrite<'_>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut bodies = Vec::with_capacity(4);
    if let Some(visit) = write.visit {
        bodies.push((
            visit.id(),
            LoopVisitRecord::DOMAIN,
            visit.to_canonical_bytes(),
        ));
    }
    bodies.push((
        write.inputs.id(),
        ResolvedInputSet::DOMAIN,
        write.inputs.to_canonical_bytes(),
    ));
    bodies.push((
        write.activation.id(),
        ActivationRecord::DOMAIN,
        write.activation.to_canonical_bytes(),
    ));
    bodies.push((
        write.decision.id(),
        AdmissionRecord::DOMAIN,
        write.decision.to_canonical_bytes(),
    ));
    admit_all(content, registry, &bodies)
}

/// Make one non-admission fact authoritative.
///
/// # Errors
///
/// Returns the storage failure.
pub fn record_consumer_fact<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    fact: ConsumerFactWrite<'_>,
) -> Result<Finalized, StoreError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let bodies = match fact {
        ConsumerFactWrite::Exhaustion(record) => vec![(
            record.id(),
            DigestDomain::Exhaustion,
            record.to_canonical_bytes(),
        )],
        ConsumerFactWrite::Stop(record) => vec![(
            record.id(),
            DigestDomain::GroupStop,
            record.to_canonical_bytes(),
        )],
        ConsumerFactWrite::Result(record) => vec![(
            record.id(),
            GroupResultRecord::DOMAIN,
            record.to_canonical_bytes(),
        )],
        ConsumerFactWrite::Claim(record) => vec![(
            record.id(),
            MemberClaimRecord::DOMAIN,
            record.to_canonical_bytes(),
        )],
        ConsumerFactWrite::Cancellation { claim, terminal } => vec![
            (
                claim.id(),
                MemberClaimRecord::DOMAIN,
                claim.to_canonical_bytes(),
            ),
            (
                terminal.id(),
                TerminalDisposition::DOMAIN,
                terminal.to_canonical_bytes(),
            ),
        ],
        ConsumerFactWrite::Stopping {
            stop,
            claims,
            cancelled,
        } => std::iter::once((
            stop.id(),
            DigestDomain::GroupStop,
            stop.to_canonical_bytes(),
        ))
        .chain(claims.iter().map(|claim| {
            (
                claim.id(),
                MemberClaimRecord::DOMAIN,
                claim.to_canonical_bytes(),
            )
        }))
        .chain(cancelled.iter().map(|terminal| {
            (
                terminal.id(),
                TerminalDisposition::DOMAIN,
                terminal.to_canonical_bytes(),
            )
        }))
        .collect(),
        ConsumerFactWrite::Expansion {
            instance,
            occurrences,
        } => std::iter::once((
            instance.id(),
            ExpansionInstanceRecord::DOMAIN,
            instance.to_canonical_bytes(),
        ))
        .chain(occurrences.iter().map(|occurrence| {
            (
                occurrence.id(),
                MappedOccurrenceRecord::DOMAIN,
                occurrence.to_canonical_bytes(),
            )
        }))
        .collect(),
        ConsumerFactWrite::Gather(record) => vec![(
            record.id(),
            GatherResolutionRecord::DOMAIN,
            record.to_canonical_bytes(),
        )],
        ConsumerFactWrite::Closure(terminal) => vec![(
            terminal.id(),
            TerminalDisposition::DOMAIN,
            terminal.to_canonical_bytes(),
        )],
    };
    admit_all(content, registry, &bodies)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AdmissionKind, AdmissionParts, AdmissionRecordKey, GroupStopKey, MemberClaim};
    use giwri_domain::{ActivationId, RecordKind};
    use giwri_grammar::Name;
    use giwri_store::{
        AssumedDurable, Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore,
        MemoryRecordRegistry, ObjectStat, ObjectStoreCapabilities, PhysicalObjectStore, PutOutcome,
        RegistryFailPoint, StoreError, StoreErrorKind,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Debug)]
    struct CrashMidTransaction(AtomicBool);

    #[derive(Debug)]
    struct RefusesObjectWrites(MemoryObjectStore);

    impl PhysicalObjectStore for RefusesObjectWrites {
        fn put_if_absent(
            &self,
            _id: &giwri_domain::StorageObjectId,
            _bytes: &[u8],
        ) -> giwri_store::StoreResult<PutOutcome> {
            Err(StoreError::new(
                "objects/test",
                StoreErrorKind::UnwritableObjectStore("fixture refusal".to_owned()),
            ))
        }

        fn get(
            &self,
            id: &giwri_domain::StorageObjectId,
        ) -> giwri_store::StoreResult<Option<Vec<u8>>> {
            self.0.get(id)
        }

        fn contains(&self, id: &giwri_domain::StorageObjectId) -> giwri_store::StoreResult<bool> {
            self.0.contains(id)
        }

        fn stat(
            &self,
            id: &giwri_domain::StorageObjectId,
        ) -> giwri_store::StoreResult<Option<ObjectStat>> {
            self.0.stat(id)
        }

        fn remove(&self, id: &giwri_domain::StorageObjectId) -> giwri_store::StoreResult<bool> {
            self.0.remove(id)
        }

        fn capabilities(&self) -> ObjectStoreCapabilities {
            self.0.capabilities()
        }
    }

    impl DurabilityObserver for CrashMidTransaction {
        fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
            if point == RegistryFailPoint::MidTransaction && self.0.swap(false, Ordering::SeqCst) {
                Continue::Abort
            } else {
                Continue::Proceed
            }
        }
    }

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn admission() -> (AdmissionRecord, ActivationRecord, ResolvedInputSet) {
        let activation_id = ActivationId::generate();
        let activation_record =
            RecordId::new(RecordKind::Activation, activation_id.as_uuid()).unwrap();
        let continuation = id(RecordKind::ExecutionContinuation);
        let inputs = crate::dataflow_fixture::reading_at(activation_id, &[], None)
            .expect("an empty set cannot overlap");
        let decision = AdmissionRecord::new(
            id(RecordKind::AdmissionDecision),
            AdmissionParts {
                owner: continuation,
                key: AdmissionRecordKey::new(
                    continuation,
                    Name::new("join").unwrap(),
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap(),
                kind: AdmissionKind::When,
                alternative: Vec::new(),
                evidence: Vec::new(),
                activation: activation_record,
                resolved_inputs: inputs.id(),
                visit: None,
            },
        )
        .unwrap();
        let activation = ActivationRecord::admitted(
            activation_record,
            continuation,
            Name::new("join").unwrap(),
            decision.id(),
            None,
            crate::record_encoding::current_timestamp(),
        )
        .unwrap();
        (decision, activation, inputs)
    }

    #[test]
    fn an_admission_is_all_or_nothing_across_a_crash() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let (decision, activation, inputs) = admission();
        let write = ConsumerAdmissionWrite {
            decision: &decision,
            activation: &activation,
            inputs: &inputs,
            visit: None,
        };
        let crashing = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            std::sync::Arc::new(CrashMidTransaction(AtomicBool::new(true))),
        ));
        assert!(record_consumer_admission(&content, &crashing, &write).is_err());
        assert!(
            crashing.enumerate(None).unwrap().is_empty(),
            "a crash cut admits nothing"
        );
        // The bodies preserved before the cut are inert; the retry admits all.
        record_consumer_admission(&content, &crashing, &write).unwrap();
        let admitted = crashing.enumerate(None).unwrap();
        assert_eq!(admitted.len(), 3);
        for record in [decision.id(), activation.id(), inputs.id()] {
            assert!(admitted.iter().any(|entry| entry.id() == record));
        }
        let decoded = ActivationRecord::decode(
            &content
                .load(
                    &admitted
                        .iter()
                        .find(|entry| entry.id() == activation.id())
                        .unwrap()
                        .digest(),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(decoded, activation);
        assert!(
            ActivationRecord::admitted(
                activation.id(),
                activation.continuation(),
                Name::new("join").unwrap(),
                id(RecordKind::Capture),
                None,
                crate::record_encoding::current_timestamp(),
            )
            .is_err()
        );
        assert!(
            ActivationRecord::admitted(
                activation.id(),
                activation.continuation(),
                Name::new("join").unwrap(),
                decision.id(),
                Some(id(RecordKind::Activation)),
                crate::record_encoding::current_timestamp(),
            )
            .is_err()
        );
    }

    #[test]
    fn a_content_preserve_failure_admits_no_consumer_records() {
        let objects = RefusesObjectWrites(MemoryObjectStore::new());
        let probe = giwri_domain::StorageObjectId::new("probe")
            .expect("a fixture object identity is valid");
        assert_eq!(objects.get(&probe).unwrap(), None);
        assert!(!objects.contains(&probe).unwrap());
        assert_eq!(objects.stat(&probe).unwrap(), None);
        assert!(!objects.remove(&probe).unwrap());
        assert_eq!(objects.capabilities(), objects.0.capabilities());

        let content = ContentStore::new(AssumedDurable::new(objects));
        let registry = MemoryRecordRegistry::new();
        let (decision, activation, inputs) = admission();
        let write = ConsumerAdmissionWrite {
            decision: &decision,
            activation: &activation,
            inputs: &inputs,
            visit: None,
        };

        let error = record_consumer_admission(&content, &registry, &write)
            .expect_err("content must be preserved before any consumer authority is admitted");
        assert!(error.to_string().contains("fixture refusal"), "{error}");
        assert_eq!(
            registry.enumerate(None).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }

    #[test]
    fn every_other_consumer_fact_is_admitted_on_its_own() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let continuation = id(RecordKind::ExecutionContinuation);
        let key = GroupStopKey::new(
            continuation,
            Name::new("suites").unwrap(),
            Vec::new(),
            vec![id(RecordKind::Activation)],
        )
        .unwrap();
        let exhaustion = ExhaustionRecord::new(
            id(RecordKind::Exhaustion),
            continuation,
            continuation,
            Name::new("attempt").unwrap(),
            id(RecordKind::LoopVisit),
        )
        .unwrap()
        .with_decision_point(vec![id(RecordKind::Activation)])
        .unwrap();
        let stop =
            GroupStopRecord::new(id(RecordKind::GroupStop), continuation, key.clone()).unwrap();
        let member = id(RecordKind::Activation);
        let result = GroupResultRecord::new(
            id(RecordKind::GroupResult),
            continuation,
            key.clone(),
            vec![member],
            Vec::new(),
            Some(stop.id()),
        )
        .unwrap();
        let claim = MemberClaimRecord::new(
            id(RecordKind::MemberClaim),
            continuation,
            key,
            member,
            MemberClaim::Cancel,
        )
        .unwrap();
        for fact in [
            ConsumerFactWrite::Exhaustion(&exhaustion),
            ConsumerFactWrite::Stop(&stop),
            ConsumerFactWrite::Result(&result),
            ConsumerFactWrite::Claim(&claim),
        ] {
            record_consumer_fact(&content, &registry, fact).unwrap();
        }
        assert_eq!(registry.enumerate(None).unwrap().len(), 4);

        // A cancellation's claim and fate cross one crash cut together.
        let terminal = TerminalDisposition::new(
            id(RecordKind::TerminalDisposition),
            ActivationId::from_uuid(member.as_uuid()).unwrap(),
            giwri_domain::Disposition::Cancelled,
        );
        let cancellation = ConsumerFactWrite::Cancellation {
            claim: &claim,
            terminal: &terminal,
        };
        let crashing = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            std::sync::Arc::new(CrashMidTransaction(AtomicBool::new(true))),
        ));
        assert!(record_consumer_fact(&content, &crashing, cancellation).is_err());
        assert_eq!(crashing.enumerate(None).unwrap().len(), 0);
        record_consumer_fact(&content, &crashing, cancellation).unwrap();
        assert_eq!(crashing.enumerate(None).unwrap().len(), 2);
    }

    #[test]
    fn a_minted_visit_joins_its_entry_admission() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let (decision, activation, inputs) = admission();
        let visit_bytes = crate::loop_visit_record::tests_support_visit();
        let write = ConsumerAdmissionWrite {
            decision: &decision,
            activation: &activation,
            inputs: &inputs,
            visit: Some(&visit_bytes),
        };
        record_consumer_admission(&content, &registry, &write).unwrap();
        assert_eq!(registry.enumerate(None).unwrap().len(), 4);
    }

    #[test]
    fn a_stop_and_every_claim_it_makes_cross_one_crash_cut_together() {
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let continuation = id(RecordKind::ExecutionContinuation);
        let key = GroupStopKey::new(
            continuation,
            Name::new("suites").unwrap(),
            Vec::new(),
            vec![id(RecordKind::Activation)],
        )
        .unwrap();
        let stop =
            GroupStopRecord::new(id(RecordKind::GroupStop), continuation, key.clone()).unwrap();
        let (running, queued) = (id(RecordKind::Activation), id(RecordKind::Activation));
        let closing = TerminalDisposition::new(
            id(RecordKind::TerminalDisposition),
            ActivationId::from_uuid(running.as_uuid()).unwrap(),
            giwri_domain::Disposition::Cancelled,
        );
        let queued_fate = TerminalDisposition::new(
            id(RecordKind::TerminalDisposition),
            ActivationId::from_uuid(queued.as_uuid()).unwrap(),
            giwri_domain::Disposition::Cancelled,
        );
        let claims = [
            MemberClaimRecord::stop(
                id(RecordKind::MemberClaim),
                continuation,
                key.clone(),
                running,
                closing.id(),
            )
            .unwrap(),
            MemberClaimRecord::new(
                id(RecordKind::MemberClaim),
                continuation,
                key,
                queued,
                MemberClaim::Cancel,
            )
            .unwrap(),
        ];
        let stopping = ConsumerFactWrite::Stopping {
            stop: &stop,
            claims: &claims,
            cancelled: std::slice::from_ref(&queued_fate),
        };
        let crashing = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
            std::sync::Arc::new(CrashMidTransaction(AtomicBool::new(true))),
        ));
        assert!(record_consumer_fact(&content, &crashing, stopping).is_err());
        assert_eq!(crashing.enumerate(None).unwrap().len(), 0);
        assert_eq!(
            record_consumer_fact(&content, &crashing, stopping)
                .unwrap()
                .len(),
            4
        );
        assert_eq!(
            record_consumer_fact(&content, &crashing, ConsumerFactWrite::Closure(&closing))
                .unwrap()
                .len(),
            1
        );
    }
}
