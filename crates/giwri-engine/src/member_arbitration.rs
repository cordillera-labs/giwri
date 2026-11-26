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

use crate::GroupStopKey;
use giwri_domain::RecordId;
use giwri_sandbox::StopRequest;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Where one member's arbitration stands.
#[derive(Debug, Clone)]
enum MemberState {
    /// The launch claim is recorded; no Waking is admitted yet.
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

/// How a member's settlement claim fared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettlementArbitration {
    /// The settlement claim was admitted first: the staged result is final.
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
        let occurrence = self.occurrence(key);
        let mut occurrence = held(&occurrence);
        if let Some(MemberState::Stopped(cancelled)) = occurrence.members.get(&member) {
            return Ok(SettlementArbitration::Lost(*cancelled));
        }
        claim()?;
        occurrence.members.insert(member, MemberState::Settled);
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
            .filter(|(_, state)| {
                matches!(state, MemberState::Dispatched | MemberState::Running(_))
            })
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

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::RecordKind;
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
        assert_eq!(arbiter.stop(&key, |_| Err::<Vec<RecordId>, _>("full")), Err("full"));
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
            assert_eq!(stopped.len(), 1, "a launched member is stopped either way");
            match admitted {
                WakingAdmission::Admitted(()) => assert!(request.is_requested()),
                WakingAdmission::Stopped(fate) => {
                    assert_eq!(fate, stopped[0].1);
                    assert!(!request.is_requested());
                }
            }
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
