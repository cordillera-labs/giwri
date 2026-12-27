//! Serialized arbitration between a fail-fast group's stop and its running
//! members' settlements (plan §4.8, revisions 8.6–8.7).
//!
//! Every competing claim on one group occurrence is decided under that
//! occurrence's own mutex — never a group-wide or global lock — and becomes a
//! fact by being admitted while the mutex is held. The first admitted claim
//! wins; the loser never writes one:
//!
//! - a **stop** is the `GroupStop` and, in the same registry transaction, a
//!   stop claim for every launched member that has not yet won a settlement
//!   (each naming the stable `cancelled` fate it closes with) and a cancel
//!   claim with its fate for every member still queued. After it, no member
//!   of the occurrence admits a Waking (Y3) or a settlement;
//! - a **settlement** claim is admitted by a runner whose candidate output is
//!   already durable in private staging, unless a stop claim on its member
//!   came first. Once admitted, no stop claim is ever issued for that member.
//!
//! The order the mutex establishes is the order of admission, so a crash can
//! never leave two winners: whatever was admitted is the winner, and what was
//! not was never a claim.

use crate::{ConsumerFactWrite, GroupStopKey, MemberClaimRecord, record_consumer_fact};
use giwri_domain::{RecordId, RecordKind};
use giwri_sandbox::StopRequest;
use giwri_store::{ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, StoreError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Where one member's arbitration stands.
#[derive(Debug, Clone)]
enum MemberState {
    /// The launch claim is recorded and nothing is running: before the first
    /// Waking is admitted, or between attempts.
    Dispatched,
    /// The Waking is admitted and the process may be running.
    Running(StopRequest),
    /// The member's settlement claim won.
    Settled,
    /// The member's stop claim won; it closes `cancelled` with this fate.
    Stopped(RecordId),
}

#[derive(Debug, Default)]
struct Occurrence {
    stopped: bool,
    members: HashMap<RecordId, MemberState>,
}

/// Whether a member's Waking was admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WakingAdmission<T> {
    /// It was, with what the admission answered.
    Admitted(T),
    /// A stop claim won first; the member closes `cancelled` with this fate
    /// and never starts.
    Stopped(RecordId),
}

/// How a member's finished attempt fared against a stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettlementArbitration {
    /// The attempt's own write was admitted first: its settlement claim, or
    /// the result that leaves its member open.
    Won,
    /// A stop claim was admitted first: the member closes `cancelled` with
    /// this fate, and its staging is discarded.
    Lost(RecordId),
}

/// The per-occurrence arbitration of one coordinator.
#[derive(Debug, Default)]
pub struct GroupArbiter {
    occurrences: Mutex<HashMap<GroupStopKey, Arc<Mutex<Occurrence>>>>,
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl GroupArbiter {
    /// An arbiter that has seen no occurrence.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn occurrence(&self, key: &GroupStopKey) -> Arc<Mutex<Occurrence>> {
        Arc::clone(held(&self.occurrences).entry(key.clone()).or_default())
    }

    /// Notes that `member`'s launch claim is recorded (at dispatch).
    pub fn dispatched(&self, key: &GroupStopKey, member: RecordId) {
        let occurrence = self.occurrence(key);
        held(&occurrence)
            .members
            .insert(member, MemberState::Dispatched);
    }

    /// Whether `member`'s launch claim is recorded in this run.
    #[must_use]
    pub fn launched(&self, key: &GroupStopKey, member: RecordId) -> bool {
        held(&self.occurrence(key)).members.contains_key(&member)
    }

    /// The `cancelled` fate `member`'s stop claim names, when its stop claim
    /// won.
    #[must_use]
    pub fn stopped_fate(&self, key: &GroupStopKey, member: RecordId) -> Option<RecordId> {
        match held(&self.occurrence(key)).members.get(&member) {
            Some(MemberState::Stopped(cancelled)) => Some(*cancelled),
            _ => None,
        }
    }

    /// Whether the occurrence has stopped.
    #[must_use]
    pub fn is_stopped(&self, key: &GroupStopKey) -> bool {
        held(&self.occurrence(key)).stopped
    }

    /// Runs `admit` — the Waking's admission — unless a stop claim on
    /// `member` came first, holding the occurrence's mutex throughout so
    /// that no stop can be decided between the check and the admission
    /// (Y3). An admitted member is stopped through `stop` from then on.
    ///
    /// # Errors
    ///
    /// Returns what `admit` refused with; nothing changes then.
    pub fn admit_waking<T, E>(
        &self,
        key: &GroupStopKey,
        member: RecordId,
        stop: &StopRequest,
        admit: impl FnOnce() -> Result<T, E>,
    ) -> Result<WakingAdmission<T>, E> {
        let occurrence = self.occurrence(key);
        let mut occurrence = held(&occurrence);
        if let Some(MemberState::Stopped(cancelled)) = occurrence.members.get(&member) {
            return Ok(WakingAdmission::Stopped(*cancelled));
        }
        let admitted = admit()?;
        occurrence
            .members
            .insert(member, MemberState::Running(stop.clone()));
        Ok(WakingAdmission::Admitted(admitted))
    }

    /// Admits `member`'s settlement claim through `claim`, unless its stop
    /// claim came first.
    ///
    /// # Errors
    ///
    /// Returns what `claim` refused with; the member is then still open.
    pub fn settle<E>(
        &self,
        key: &GroupStopKey,
        member: RecordId,
        claim: impl FnOnce() -> Result<(), E>,
    ) -> Result<SettlementArbitration, E> {
        self.arbitrate(key, member, MemberState::Settled, claim)
    }

    /// Runs `record` — the admission of a result another attempt of `member`
    /// may follow — unless its stop claim came first, and leaves the member
    /// open: launched, with nothing running, and stopped by whatever stop
    /// comes next.
    ///
    /// # Errors
    ///
    /// Returns what `record` refused with; nothing changes then.
    pub fn leave_open<E>(
        &self,
        key: &GroupStopKey,
        member: RecordId,
        record: impl FnOnce() -> Result<(), E>,
    ) -> Result<SettlementArbitration, E> {
        self.arbitrate(key, member, MemberState::Dispatched, record)
    }

    /// Moves `member` to `next` once `write` is admitted, holding the
    /// occurrence's mutex throughout, unless its stop claim came first.
    fn arbitrate<E>(
        &self,
        key: &GroupStopKey,
        member: RecordId,
        next: MemberState,
        write: impl FnOnce() -> Result<(), E>,
    ) -> Result<SettlementArbitration, E> {
        let occurrence = self.occurrence(key);
        let mut occurrence = held(&occurrence);
        if let Some(MemberState::Stopped(cancelled)) = occurrence.members.get(&member) {
            return Ok(SettlementArbitration::Lost(*cancelled));
        }
        write()?;
        occurrence.members.insert(member, next);
        Ok(SettlementArbitration::Won)
    }

    /// Stops the occurrence once: `record` is handed every launched member
    /// that has not won a settlement, and admits the `GroupStop` with their
    /// stop claims — answering each one's `cancelled` fate, in the same
    /// order — in one transaction. Only after that admission is each running
    /// member's stop request delivered.
    ///
    /// Returns the members stopped and their fates, or nothing when the
    /// occurrence had already stopped.
    ///
    /// # Errors
    ///
    /// Returns what `record` refused with; the occurrence is then not
    /// stopped and nothing is delivered.
    ///
    /// # Panics
    ///
    /// When `record` answers a different number of fates than it was handed
    /// members, which is a caller's defect.
    pub fn stop<E>(
        &self,
        key: &GroupStopKey,
        record: impl FnOnce(&[RecordId]) -> Result<Vec<RecordId>, E>,
    ) -> Result<Vec<(RecordId, RecordId)>, E> {
        let occurrence = self.occurrence(key);
        let mut occurrence = held(&occurrence);
        if occurrence.stopped {
            return Ok(Vec::new());
        }
        let mut open: Vec<RecordId> = occurrence
            .members
            .iter()
            .filter(|(_, state)| matches!(state, MemberState::Dispatched | MemberState::Running(_)))
            .map(|(member, _)| *member)
            .collect();
        open.sort_by_key(ToString::to_string);
        let fates = record(&open)?;
        assert_eq!(
            fates.len(),
            open.len(),
            "a stop names one cancelled fate per open member"
        );
        occurrence.stopped = true;
        let stopped: Vec<(RecordId, RecordId)> = open.into_iter().zip(fates).collect();
        for (member, cancelled) in &stopped {
            let previous = occurrence
                .members
                .insert(*member, MemberState::Stopped(*cancelled));
            if let Some(MemberState::Running(request)) = previous {
                request.request();
            }
        }
        Ok(stopped)
    }
}

/// One fail-fast member's [`crate::SettlementGate`]: its arbitration in
/// `arbiter`, and the settlement claim it admits — by `owner`, in `content`
/// and `registry` — when its runner's staged output is durable.
#[derive(Debug)]
pub struct MemberGate<'a, P: PhysicalObjectStore, R: RecordRegistry> {
    arbiter: &'a GroupArbiter,
    key: GroupStopKey,
    member: RecordId,
    owner: RecordId,
    stop: StopRequest,
    content: &'a ContentStore<P>,
    registry: &'a R,
}

impl<'a, P: PhysicalObjectStore, R: RecordRegistry> MemberGate<'a, P, R> {
    /// The gate of `member` of the occurrence `key`, written by `owner`.
    #[must_use]
    pub fn new(
        arbiter: &'a GroupArbiter,
        key: GroupStopKey,
        member: RecordId,
        owner: RecordId,
        content: &'a ContentStore<P>,
        registry: &'a R,
    ) -> Self {
        Self {
            arbiter,
            key,
            member,
            owner,
            stop: StopRequest::new(),
            content,
            registry,
        }
    }
}

impl<P, R> crate::SettlementGate for MemberGate<'_, P, R>
where
    P: PhysicalObjectStore + Sync,
    R: RecordRegistry + Sync,
{
    fn admit_waking(
        &self,
        admit: &mut dyn FnMut() -> Result<Finalized, crate::ExecutionRecordError>,
    ) -> Result<WakingAdmission<Finalized>, crate::ExecutionRecordError> {
        self.arbiter
            .admit_waking(&self.key, self.member, &self.stop, admit)
    }

    fn stop_request(&self) -> &StopRequest {
        &self.stop
    }

    fn claim_settlement(
        &self,
        binding: &crate::SettlementBinding,
    ) -> Result<SettlementArbitration, StoreError> {
        self.arbiter.settle(&self.key, self.member, || {
            let claim = MemberClaimRecord::settlement(
                RecordId::generate(RecordKind::MemberClaim),
                self.owner,
                self.key.clone(),
                self.member,
                binding.clone(),
            )
            .expect("a gate's owner, member and binding are of their families");
            record_consumer_fact(
                self.content,
                self.registry,
                ConsumerFactWrite::Claim(&claim),
            )
            .map(drop)
        })
    }

    fn record_open(
        &self,
        record: &mut dyn FnMut() -> Result<(), StoreError>,
    ) -> Result<SettlementArbitration, StoreError> {
        self.arbiter.leave_open(&self.key, self.member, record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::Name;
    use std::sync::Barrier;

    fn key() -> GroupStopKey {
        GroupStopKey::new(
            RecordId::generate(RecordKind::ExecutionContinuation),
            Name::new("suites").unwrap(),
            Vec::new(),
            vec![RecordId::generate(RecordKind::Activation)],
        )
        .unwrap()
    }

    fn member() -> RecordId {
        RecordId::generate(RecordKind::Activation)
    }

    /// What a loser would have written; asserting it is never reached is
    /// asserting the arbitration's answer, below.
    fn never() -> Result<(), ()> {
        Err(())
    }

    #[test]
    fn the_loser_s_write_would_have_failed_the_assertions() {
        assert_eq!(never(), Err(()));
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "it stands in for the stop's record writer, which can fail"
    )]
    fn fates(open: &[RecordId]) -> Result<Vec<RecordId>, ()> {
        Ok(open
            .iter()
            .map(|_| RecordId::generate(RecordKind::TerminalDisposition))
            .collect())
    }

    #[test]
    fn a_settlement_admitted_first_is_final_and_never_stopped() {
        let arbiter = GroupArbiter::new();
        let key = key();
        let (settles, runs) = (member(), member());
        let (quiet, running) = (StopRequest::new(), StopRequest::new());
        for (member, request) in [(settles, &quiet), (runs, &running)] {
            arbiter.dispatched(&key, member);
            assert_eq!(
                arbiter.admit_waking(&key, member, request, || Ok::<_, ()>(7)),
                Ok(WakingAdmission::Admitted(7))
            );
        }
        assert_eq!(
            arbiter.settle(&key, settles, || Ok::<_, ()>(())),
            Ok(SettlementArbitration::Won)
        );
        let stopped = arbiter.stop(&key, fates).unwrap();
        assert_eq!(stopped.len(), 1, "only the running member is stopped");
        assert_eq!(stopped[0].0, runs);
        assert!(running.is_requested(), "delivered after its claim");
        assert_eq!(arbiter.stopped_fate(&key, runs), Some(stopped[0].1));
        assert_eq!(arbiter.stopped_fate(&key, settles), None);
        assert!(!quiet.is_requested(), "a settled member is never stopped");
        assert!(arbiter.is_stopped(&key));
        assert_eq!(
            arbiter.settle(&key, runs, never),
            Ok(SettlementArbitration::Lost(stopped[0].1))
        );
        assert!(
            arbiter.stop(&key, fates).unwrap().is_empty(),
            "an occurrence stops once"
        );
    }

    #[test]
    fn no_waking_is_admitted_after_the_stop() {
        let arbiter = GroupArbiter::new();
        let key = key();
        let late = member();
        arbiter.dispatched(&key, late);
        let stopped = arbiter.stop(&key, fates).unwrap();
        assert_eq!(stopped[0].0, late);
        assert_eq!(
            arbiter.admit_waking(&key, late, &StopRequest::new(), never),
            Ok(WakingAdmission::Stopped(stopped[0].1))
        );
    }

    /// A failed attempt another may follow keeps its member open: a stop
    /// before its next attempt claims it, and one that came first refuses
    /// the record.
    #[test]
    fn a_member_between_attempts_stays_open_to_a_stop() {
        let arbiter = GroupArbiter::new();
        let key = key();
        let retried = member();
        assert!(!arbiter.launched(&key, retried));
        arbiter.dispatched(&key, retried);
        assert!(arbiter.launched(&key, retried));
        let request = StopRequest::new();
        arbiter
            .admit_waking(&key, retried, &request, || Ok::<_, ()>(()))
            .unwrap();
        assert_eq!(
            arbiter.leave_open(&key, retried, || Err("full")),
            Err("full")
        );
        assert_eq!(
            arbiter.leave_open(&key, retried, || Ok::<_, ()>(())),
            Ok(SettlementArbitration::Won)
        );
        let stopped = arbiter.stop(&key, fates).unwrap();
        assert_eq!(stopped[0].0, retried);
        assert!(
            !request.is_requested(),
            "its finished attempt is not stopped"
        );
        assert_eq!(
            arbiter.leave_open(&key, retried, never),
            Ok(SettlementArbitration::Lost(stopped[0].1))
        );
    }

    #[test]
    fn a_refused_write_changes_nothing() {
        let arbiter = GroupArbiter::new();
        let key = key();
        let only = member();
        arbiter.dispatched(&key, only);
        assert_eq!(
            arbiter.admit_waking(&key, only, &StopRequest::new(), || Err::<(), _>("full")),
            Err("full")
        );
        assert_eq!(
            arbiter.stop(&key, |_| Err::<Vec<RecordId>, _>("full")),
            Err("full")
        );
        assert!(!arbiter.is_stopped(&key));
        assert_eq!(arbiter.settle(&key, only, || Err("full")), Err("full"));
        assert_eq!(
            arbiter.settle(&key, only, || Ok::<_, ()>(())),
            Ok(SettlementArbitration::Won)
        );
    }

    /// The check and the admission are one step: forcing a stop to race a
    /// worker's admission many times always yields exactly one of the two
    /// orders, never a Waking admitted after its member was stopped.
    #[test]
    fn a_racing_stop_and_admission_are_serialized() {
        for _ in 0..200 {
            let arbiter = GroupArbiter::new();
            let key = key();
            let racer = member();
            arbiter.dispatched(&key, racer);
            let barrier = Barrier::new(2);
            let request = StopRequest::new();
            let (admitted, stopped) = std::thread::scope(|scope| {
                let admitting = scope.spawn(|| {
                    barrier.wait();
                    arbiter.admit_waking(&key, racer, &request, || Ok::<_, ()>(()))
                });
                barrier.wait();
                let stopped = arbiter.stop(&key, fates).unwrap();
                (admitting.join().unwrap().unwrap(), stopped)
            });
            one_order_held(&admitted, &stopped, &request);
        }
    }

    /// What either serialization of a stop and an admission leaves behind.
    /// The race above cannot choose which order it gets, so the serial test
    /// below drives both through this same check.
    fn one_order_held(
        admitted: &WakingAdmission<()>,
        stopped: &[(RecordId, RecordId)],
        request: &StopRequest,
    ) {
        assert_eq!(stopped.len(), 1, "a launched member is stopped either way");
        match admitted {
            WakingAdmission::Admitted(()) => assert!(request.is_requested()),
            WakingAdmission::Stopped(fate) => {
                assert_eq!(*fate, stopped[0].1);
                assert!(!request.is_requested());
            }
        }
    }

    #[test]
    fn both_serial_orders_satisfy_the_race_check() {
        for stop_first in [false, true] {
            let arbiter = GroupArbiter::new();
            let key = key();
            let racer = member();
            arbiter.dispatched(&key, racer);
            let request = StopRequest::new();
            let admit = || {
                arbiter
                    .admit_waking(&key, racer, &request, || Ok::<_, ()>(()))
                    .unwrap()
            };
            let (admitted, stopped) = if stop_first {
                let stopped = arbiter.stop(&key, fates).unwrap();
                (admit(), stopped)
            } else {
                let admitted = admit();
                (admitted, arbiter.stop(&key, fates).unwrap())
            };
            assert_eq!(matches!(admitted, WakingAdmission::Stopped(_)), stop_first);
            one_order_held(&admitted, &stopped, &request);
        }
    }

    #[test]
    #[should_panic(expected = "one cancelled fate per open member")]
    fn a_stop_must_name_every_open_member() {
        let arbiter = GroupArbiter::new();
        let key = key();
        arbiter.dispatched(&key, member());
        let _ = arbiter.stop(&key, |_| Ok::<_, ()>(Vec::new()));
    }
}
