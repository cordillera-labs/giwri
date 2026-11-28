//! Finishing a fail-fast group's arbitration after a crash (plan §4.8).
//!
//! The coordinator's claims are the authority; everything after a claim is
//! deterministic work recovery can redo. So recovery reads every recorded
//! [`MemberClaimRecord`] of a branch and, for each member:
//!
//! - a **settlement** claim whose `WakingResult` and fate are not both
//!   admitted is finished by publishing exactly the bound objects from the
//!   member's staging, idempotently. Staging that is missing or does not
//!   verify is *held for repair*: the settlement stays authoritative and is
//!   never turned into a cancellation or a different result;
//! - a **stop** claim whose `cancelled` fate is not admitted gets that fate,
//!   built by [`stopped_member_fate`] — a pure function of the claim — so the
//!   runner, recovery, and any replica write the same bytes;
//! - and the claims are cross-checked against each other and against the
//!   recorded fates: one final claim per member, no fate but the one its
//!   claim names, and no stopped occurrence with a launched member left
//!   unclaimed. Any contradiction is an integrity failure, never resolved by
//!   picking a winner.
//!
//! Staging no settlement claim names is not authority, and recovery leaves
//! it alone: a concurrent run in the same project may own it.

use crate::consumer_record_writes::{ConsumerFactWrite, record_consumer_fact};
use crate::exec_records::publish_staged_terminal;
use crate::settlement_staging::SettlementStaging;
use crate::{
    ActivationResolutionFacts, GroupStopKey, GroupStopRecord, MemberClaim, MemberClaimRecord,
    TerminalDisposition,
};
use giwri_domain::{
    ActivationId, ClockQuality, Disposition, ExecutionContinuationId, ObservationTimestamp,
    RecordId, RecordKind,
};
use giwri_store::{
    ContentStore, PhysicalObjectStore, RecordRegistry, RegisteredRecord, StoreError,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The `cancelled` fate of a launched member whose stop claim won, as the
/// claim determines it.
///
/// Its `observed_at` is the instant the fate's identity was minted — the
/// stop's decision — read from that `UUIDv7` with [`ClockQuality::Unknown`],
/// so the same claim always yields the same body.
///
/// # Panics
///
/// Never: a `TerminalDisposition` id is a `UUIDv7`, and an Activation record
/// id is an [`ActivationId`].
#[must_use]
pub fn stopped_member_fate(
    fate: RecordId,
    member: RecordId,
    continuation: ExecutionContinuationId,
) -> TerminalDisposition {
    let (seconds, nanos) = fate
        .as_uuid()
        .get_timestamp()
        .expect("a record id is a UUIDv7")
        .to_unix();
    let millis = i64::try_from(seconds)
        .expect("a UUIDv7 timestamp fits in 48 bits")
        .saturating_mul(1000)
        .saturating_add(i64::from(nanos / 1_000_000));
    TerminalDisposition::new_at(
        fate,
        ActivationId::from_uuid(member.as_uuid()).expect("an Activation id is an ActivationId"),
        Disposition::Cancelled,
        ObservationTimestamp::new(millis, ClockQuality::Unknown),
    )
    .in_continuation(continuation)
}

/// What recovery did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberRecovery {
    /// Members whose won settlement recovery published.
    pub published: Vec<RecordId>,
    /// Members whose `cancelled` fate recovery admitted.
    pub closed: Vec<RecordId>,
}

impl MemberRecovery {
    /// Whether recovery wrote anything, so a reader must reselect.
    #[must_use]
    pub fn wrote(&self) -> bool {
        !self.published.is_empty() || !self.closed.is_empty()
    }
}

/// Why a branch's group arbitration could not be finished.
#[derive(Debug)]
pub enum MemberRecoveryError {
    /// The recorded claims or fates contradict each other.
    Integrity(String),
    /// A won settlement's staging is missing or does not verify; it stays
    /// authoritative and waits for repair.
    HeldForRepair {
        /// The member whose settlement is held.
        member: RecordId,
        /// What is wrong with its staging.
        detail: String,
    },
    /// A storage failure kept recovery from reading or writing.
    Storage(StoreError),
}

impl std::fmt::Display for MemberRecoveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Integrity(detail) => write!(f, "group arbitration integrity failure: {detail}"),
            Self::HeldForRepair { member, detail } => write!(
                f,
                "the won settlement of {member} is held for repair, not cancelled: {detail}"
            ),
            Self::Storage(error) => write!(f, "group arbitration could not be recovered: {error}"),
        }
    }
}

impl std::error::Error for MemberRecoveryError {}

impl From<StoreError> for MemberRecoveryError {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

fn integrity(detail: String) -> MemberRecoveryError {
    MemberRecoveryError::Integrity(detail)
}

/// Every final record recorded for each Activation among `records`.
fn recorded_fates<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    records: &[RegisteredRecord],
) -> Result<HashMap<RecordId, HashSet<RecordId>>, MemberRecoveryError> {
    let mut fates: HashMap<RecordId, HashSet<RecordId>> = HashMap::new();
    for record in records {
        let activation = match record.kind() {
            RecordKind::TerminalDisposition => {
                TerminalDisposition::decode(&content.load(&record.digest())?)
                    .map_err(|error| integrity(error.to_string()))?
                    .activation()
            }
            RecordKind::ActivationResolution => {
                ActivationResolutionFacts::decode(&content.load(&record.digest())?)
                    .map_err(|error| integrity(error.to_string()))?
                    .activation()
            }
            _ => continue,
        };
        let member = RecordId::new(RecordKind::Activation, activation.as_uuid())
            .expect("an ActivationId is a UUIDv7");
        fates.entry(member).or_default().insert(record.id());
    }
    Ok(fates)
}

/// Finishes every claim recorded among `records` (a branch's selected
/// records) in `content` and `registry`, with staging beneath `engine_root`.
///
/// # Errors
///
/// [`MemberRecoveryError`]: an integrity failure among the claims, a won
/// settlement held for repair, or a storage failure.
///
/// # Panics
///
/// Never: a claim's owner is an `ExecutionContinuation` record.
pub fn recover_group_members<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    engine_root: &Path,
    records: &[RegisteredRecord],
) -> Result<MemberRecovery, MemberRecoveryError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut stopped: HashSet<GroupStopKey> = HashSet::new();
    let mut claims: HashMap<(GroupStopKey, RecordId), Vec<MemberClaimRecord>> = HashMap::new();
    for record in records {
        match record.kind() {
            RecordKind::GroupStop => {
                let stop = GroupStopRecord::decode(&content.load(&record.digest())?)
                    .map_err(|error| integrity(error.to_string()))?;
                stopped.insert(stop.key().clone());
            }
            RecordKind::MemberClaim => {
                let claim = MemberClaimRecord::decode(&content.load(&record.digest())?)
                    .map_err(|error| integrity(error.to_string()))?;
                claims
                    .entry((claim.key().clone(), claim.member()))
                    .or_default()
                    .push(claim);
            }
            _ => {}
        }
    }
    let fates = recorded_fates(content, records)?;
    let mut recovery = MemberRecovery::default();
    // Members in a stable order, so what recovery reports and the order it
    // writes in do not depend on hashing.
    let mut claims: Vec<_> = claims.into_iter().collect();
    claims.sort_by_key(|((_, member), _)| member.to_string());
    for ((occurrence, member), recorded) in &claims {
        let finals: Vec<&MemberClaimRecord> = recorded
            .iter()
            .filter(|claim| claim.claim() != MemberClaim::Launch)
            .collect();
        let Some(&decided) = finals.first() else {
            if stopped.contains(occurrence) {
                return Err(integrity(format!(
                    "{member} was launched into a stopped occurrence and has no stop or \
                     settlement claim"
                )));
            }
            continue;
        };
        if let Some(other) = finals
            .iter()
            .find(|claim| !claim.same_semantic_body_as(decided))
        {
            return Err(integrity(format!(
                "{member} has incompatible final claims {} and {}",
                decided.id(),
                other.id()
            )));
        }
        let recorded_fates = fates.get(member).cloned().unwrap_or_default();
        let named = if let Some(binding) = decided.settlement_binding() {
            Some(binding.fate().0)
        } else {
            decided.cancelled_fate()
        };
        if let Some(named) = named
            && let Some(stray) = recorded_fates.iter().find(|fate| **fate != named)
        {
            return Err(integrity(format!(
                "{member}'s claim {} names fate {named}, but {stray} is recorded",
                decided.id()
            )));
        }
        if let Some(binding) = decided.settlement_binding() {
            let admitted = [binding.result(), binding.fate()]
                .iter()
                .map(|(id, body)| match registry.lookup(*id)? {
                    Some(found) if found.digest() != *body => Err(integrity(format!(
                        "{id} is admitted with a body its settlement claim did not bind"
                    ))),
                    found => Ok(found.is_some()),
                })
                .collect::<Result<Vec<_>, _>>()?;
            if admitted.contains(&false) {
                let held = |detail: String| MemberRecoveryError::HeldForRepair {
                    member: *member,
                    detail,
                };
                let staging = SettlementStaging::open(engine_root, binding.waking())
                    .map_err(|error| held(error.to_string()))?
                    .ok_or_else(|| held("its staging is missing".to_owned()))?;
                publish_staged_terminal(content, staging.content(), registry, binding)
                    .map_err(|error| held(error.to_string()))?;
                recovery.published.push(*member);
            }
            SettlementStaging::discard_for(engine_root, binding.waking())?;
        } else if let Some(cancelled) = decided.cancelled_fate()
            && registry.lookup(cancelled)?.is_none()
        {
            let continuation = ExecutionContinuationId::from_uuid(decided.owner().as_uuid())
                .expect("a claim's owner is an ExecutionContinuation");
            record_consumer_fact(
                content,
                registry,
                ConsumerFactWrite::Closure(&stopped_member_fate(cancelled, *member, continuation)),
            )?;
            recovery.closed.push(*member);
        }
    }
    Ok(recovery)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GroupStopRecord;
    use giwri_domain::{ContentDigest, DigestDomain, WakingId};
    use giwri_grammar::Name;
    use giwri_store::{
        AssumedDurable, MemoryObjectStore, MemoryRecordRegistry, RecordTransaction as _,
    };

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    struct History {
        content: Store,
        registry: MemoryRecordRegistry,
        owner: RecordId,
        key: GroupStopKey,
        member: RecordId,
    }

    fn history() -> History {
        let owner = RecordId::generate(RecordKind::ExecutionContinuation);
        History {
            content: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
            registry: MemoryRecordRegistry::new(),
            owner,
            key: GroupStopKey::new(
                owner,
                Name::new("suites").unwrap(),
                Vec::new(),
                vec![RecordId::generate(RecordKind::Activation)],
            )
            .unwrap(),
            member: RecordId::generate(RecordKind::Activation),
        }
    }

    impl History {
        fn admit(&self, id: RecordId, domain: DigestDomain, bytes: &[u8]) {
            let body = self.content.preserve(domain, bytes).unwrap();
            let mut transaction = self.registry.begin().unwrap();
            transaction.admit(id, body).unwrap();
            transaction.finalize().unwrap();
        }

        fn claim(&self, claim: &MemberClaimRecord) {
            self.admit(
                claim.id(),
                MemberClaimRecord::DOMAIN,
                &claim.to_canonical_bytes(),
            );
        }

        fn launched(&self) {
            self.claim(
                &MemberClaimRecord::new(
                    RecordId::generate(RecordKind::MemberClaim),
                    self.owner,
                    self.key.clone(),
                    self.member,
                    MemberClaim::Launch,
                )
                .unwrap(),
            );
        }

        fn stopped(&self) {
            let stop = GroupStopRecord::new(
                RecordId::generate(RecordKind::GroupStop),
                self.owner,
                self.key.clone(),
            )
            .unwrap();
            self.admit(
                stop.id(),
                DigestDomain::GroupStop,
                &stop.to_canonical_bytes(),
            );
        }

        fn stop_claim(&self, fate: RecordId) -> MemberClaimRecord {
            MemberClaimRecord::stop(
                RecordId::generate(RecordKind::MemberClaim),
                self.owner,
                self.key.clone(),
                self.member,
                fate,
            )
            .unwrap()
        }

        fn recover(&self) -> Result<MemberRecovery, MemberRecoveryError> {
            self.recover_from(&self.registry.enumerate(None).unwrap())
        }

        fn recover_from(
            &self,
            records: &[RegisteredRecord],
        ) -> Result<MemberRecovery, MemberRecoveryError> {
            let engine = tempfile::tempdir().unwrap();
            recover_group_members(&self.content, &self.registry, engine.path(), records)
        }

        fn continuation(&self) -> ExecutionContinuationId {
            ExecutionContinuationId::from_uuid(self.owner.as_uuid()).unwrap()
        }
    }

    fn integrity_failure(outcome: Result<MemberRecovery, MemberRecoveryError>, says: &str) {
        let error = outcome.unwrap_err();
        assert!(
            matches!(error, MemberRecoveryError::Integrity(_)),
            "{error}"
        );
        assert!(error.to_string().contains(says), "{error}");
    }

    #[test]
    fn a_stopped_members_fate_is_a_pure_function_of_its_claim() {
        let h = history();
        let fate = RecordId::generate(RecordKind::TerminalDisposition);
        let once = stopped_member_fate(fate, h.member, h.continuation());
        std::thread::sleep(std::time::Duration::from_millis(3));
        let again = stopped_member_fate(fate, h.member, h.continuation());
        assert_eq!(once.to_canonical_bytes(), again.to_canonical_bytes());
        assert_eq!(once.disposition(), Disposition::Cancelled);
        assert_eq!(
            once.observed_at().unwrap().clock(),
            ClockQuality::Unknown,
            "the instant is the stop's, not a fresh reading"
        );
    }

    /// Crash after the stop transaction, before the runner closed its
    /// member: recovery admits exactly the fate the stop claim named, once.
    #[test]
    fn recovery_closes_a_stop_won_member_with_the_fate_its_claim_named() {
        let h = history();
        h.launched();
        h.stopped();
        let fate = RecordId::generate(RecordKind::TerminalDisposition);
        h.claim(&h.stop_claim(fate));
        let recovered = h.recover().unwrap();
        assert_eq!(recovered.closed, [h.member]);
        let admitted = h.registry.lookup(fate).unwrap().unwrap();
        let expected = stopped_member_fate(fate, h.member, h.continuation());
        assert_eq!(
            h.content.load(&admitted.digest()).unwrap(),
            expected.to_canonical_bytes()
        );
        assert!(!h.recover().unwrap().wrote(), "the closure is not repeated");
    }

    /// Crash after the stop won, while the stopped member had already
    /// staged partial output: recovery closes the member `cancelled` and
    /// publishes nothing of that staging, because no settlement claim names
    /// it. The partial output stays out of the logical CAS across the crash,
    /// and the staging is left alone, since it is not authority.
    #[test]
    fn a_stop_won_members_partial_staging_never_reaches_the_cas() {
        let h = history();
        h.launched();
        h.stopped();
        let fate = RecordId::generate(RecordKind::TerminalDisposition);
        h.claim(&h.stop_claim(fate));
        let engine = tempfile::tempdir().unwrap();
        let waking = giwri_domain::WakingId::generate();
        let staging = SettlementStaging::create(engine.path(), waking).unwrap();
        let partial = staging
            .content()
            .preserve(giwri_domain::DigestDomain::FileContent, b"half a report")
            .unwrap()
            .digest();
        drop(staging);

        let records = h.registry.enumerate(None).unwrap();
        let recovered =
            recover_group_members(&h.content, &h.registry, engine.path(), &records).unwrap();
        assert_eq!(recovered.closed, [h.member]);
        assert_eq!(recovered.published, Vec::<RecordId>::new());
        assert!(
            !h.content.contains(&partial).unwrap(),
            "cancelled partial output never reaches the CAS"
        );
        let fate_body = h.registry.lookup(fate).unwrap().unwrap();
        assert_eq!(
            TerminalDisposition::decode(&h.content.load(&fate_body.digest()).unwrap())
                .unwrap()
                .disposition(),
            Disposition::Cancelled
        );
        assert!(
            SettlementStaging::directory_for(engine.path(), waking).exists(),
            "unclaimed staging is left alone"
        );
        let again = recover_group_members(
            &h.content,
            &h.registry,
            engine.path(),
            &h.registry.enumerate(None).unwrap(),
        )
        .unwrap();
        assert!(!again.wrote());
        assert!(!h.content.contains(&partial).unwrap());
    }

    /// Refuses every registry transaction once armed.
    #[derive(Debug, Default)]
    struct Refusing(std::sync::atomic::AtomicBool);

    impl giwri_store::DurabilityObserver for Refusing {
        fn reach_registry(&self, _: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
            if self.0.load(std::sync::atomic::Ordering::SeqCst) {
                giwri_store::Continue::Abort
            } else {
                giwri_store::Continue::Proceed
            }
        }
    }

    /// A closure recovery cannot admit is a storage failure, not a silent
    /// skip; the member stays open for the next recovery.
    #[test]
    fn a_closure_recovery_cannot_admit_is_reported() {
        let refusing = std::sync::Arc::new(Refusing::default());
        let mut h = history();
        h.registry = MemoryRecordRegistry::observed_by(giwri_store::DurabilityObservation::by(
            refusing.clone(),
        ));
        h.launched();
        h.stopped();
        let fate = RecordId::generate(RecordKind::TerminalDisposition);
        h.claim(&h.stop_claim(fate));
        refusing.0.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(h.recover(), Err(MemberRecoveryError::Storage(_))));
        assert!(h.registry.lookup(fate).unwrap().is_none());
    }

    #[test]
    fn a_launched_member_is_left_open_until_its_occurrence_stops() {
        let h = history();
        h.launched();
        assert_eq!(h.recover().unwrap(), MemberRecovery::default());
        h.stopped();
        integrity_failure(h.recover(), "has no stop or settlement claim");
    }

    /// Merged histories whose claims or fates contradict each other are an
    /// integrity failure, never settled by picking one.
    #[test]
    fn contradictory_claims_and_fates_are_integrity_failures() {
        let h = history();
        h.claim(&h.stop_claim(RecordId::generate(RecordKind::TerminalDisposition)));
        h.claim(&h.stop_claim(RecordId::generate(RecordKind::TerminalDisposition)));
        integrity_failure(h.recover(), "incompatible final claims");

        let h = history();
        let named = RecordId::generate(RecordKind::TerminalDisposition);
        h.claim(&h.stop_claim(named));
        let stray = stopped_member_fate(
            RecordId::generate(RecordKind::TerminalDisposition),
            h.member,
            h.continuation(),
        );
        h.admit(
            stray.id(),
            TerminalDisposition::DOMAIN,
            &stray.to_canonical_bytes(),
        );
        integrity_failure(h.recover(), "is recorded");

        // A result admitted under a body its settlement did not bind.
        let h = history();
        let result = RecordId::generate(RecordKind::WakingResult);
        let fate = RecordId::generate(RecordKind::TerminalDisposition);
        let bound = ContentDigest::compute(DigestDomain::WakingResult, b"bound");
        let fate_body = ContentDigest::compute(DigestDomain::TerminalDisposition, b"fate");
        h.admit(result, DigestDomain::WakingResult, b"something else");
        let binding = crate::SettlementBinding::new(
            WakingId::generate(),
            (result, bound),
            (fate, fate_body),
            [bound, fate_body],
        )
        .unwrap();
        h.claim(
            &MemberClaimRecord::settlement(
                RecordId::generate(RecordKind::MemberClaim),
                h.owner,
                h.key.clone(),
                h.member,
                binding,
            )
            .unwrap(),
        );
        integrity_failure(h.recover(), "did not bind");
    }

    /// Records that do not decode, or whose bodies are absent, stop recovery
    /// with the failure rather than being skipped.
    #[test]
    fn unreadable_records_stop_recovery() {
        let h = history();
        let garbage = h
            .content
            .preserve(DigestDomain::FileContent, b"{}")
            .unwrap()
            .digest();
        for kind in [
            RecordKind::GroupStop,
            RecordKind::MemberClaim,
            RecordKind::TerminalDisposition,
            RecordKind::ActivationResolution,
        ] {
            let record = RegisteredRecord::new(RecordId::generate(kind), garbage);
            integrity_failure(h.recover_from(&[record]), "integrity failure");
        }
        let absent = RegisteredRecord::new(
            RecordId::generate(RecordKind::GroupStop),
            ContentDigest::compute(DigestDomain::GroupStop, b"never stored"),
        );
        let error = h.recover_from(&[absent]).unwrap_err();
        assert!(matches!(error, MemberRecoveryError::Storage(_)), "{error}");
        assert!(error.to_string().contains("could not be recovered"));
    }
}
