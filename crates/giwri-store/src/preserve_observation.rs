//! Ephemeral, per-operation observations for content preservation.
//!
//! These observations are deliberately not records in GIWRI history. They are
//! an opt-in measurement seam for benchmarks and local experiments, so callers
//! can compare a store's logical deduplication behaviour without making
//! measurements part of semantic identity or durable state.

use crate::object_store::PutOutcome;
use giwri_domain::ContentDigest;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Measurements for one successfully acknowledged [`ContentStore::preserve`]
/// operation.
///
/// [`ContentStore::preserve`]: crate::ContentStore::preserve
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreserveObservation {
    digest: ContentDigest,
    logical_bytes_submitted: usize,
    newly_retained_payload_bytes: usize,
    outcome: PutOutcome,
    hashing_duration: Duration,
    adapter_duration: Duration,
    preserve_duration: Duration,
}

impl PreserveObservation {
    /// The identity named by this operation.
    #[must_use]
    pub const fn digest(self) -> ContentDigest {
        self.digest
    }

    /// The input payload size, whether it was new or already present.
    #[must_use]
    pub const fn logical_bytes_submitted(self) -> usize {
        self.logical_bytes_submitted
    }

    /// Payload bytes newly retained under a content identity by this operation.
    ///
    /// This is the payload length when the adapter reports [`PutOutcome::Stored`]
    /// and zero when it reports [`PutOutcome::AlreadyPresent`]. It is not a
    /// measurement of physical I/O: an adapter may write staging data, metadata,
    /// or duplicate bytes even when the logical object was already present.
    #[must_use]
    pub const fn newly_retained_payload_bytes(self) -> usize {
        self.newly_retained_payload_bytes
    }

    /// The physical adapter's immutable-object installation result.
    #[must_use]
    pub const fn outcome(self) -> PutOutcome {
        self.outcome
    }

    /// Time spent computing the content digest.
    #[must_use]
    pub const fn hashing_duration(self) -> Duration {
        self.hashing_duration
    }

    /// Time spent in the physical adapter's `put_if_absent`, including any
    /// staging and durability work performed by that adapter.
    #[must_use]
    pub const fn adapter_duration(self) -> Duration {
        self.adapter_duration
    }

    /// Elapsed time for the complete successful `preserve` call, excluding this
    /// observer callback.
    #[must_use]
    pub const fn preserve_duration(self) -> Duration {
        self.preserve_duration
    }

    pub(crate) const fn new(
        digest: ContentDigest,
        logical_bytes_submitted: usize,
        newly_retained_payload_bytes: usize,
        outcome: PutOutcome,
        hashing_duration: Duration,
        adapter_duration: Duration,
        preserve_duration: Duration,
    ) -> Self {
        Self {
            digest,
            logical_bytes_submitted,
            newly_retained_payload_bytes,
            outcome,
            hashing_duration,
            adapter_duration,
            preserve_duration,
        }
    }
}

/// Receives ephemeral measurements of successfully acknowledged Preserve calls.
///
/// The callback runs synchronously immediately before `preserve` returns. It
/// has no error result, but a panic will unwind after the object has been
/// retained and before the caller receives its `Preserved` proof. A slow
/// callback also adds latency to the caller; benchmark observers should keep
/// their work small. Failed or interrupted calls do not emit an observation.
pub trait PreserveObserver: Send + Sync {
    /// Reports one successfully acknowledged Preserve operation.
    fn preserved(&self, observation: PreserveObservation);
}

/// A shared observer handle kept separate from storage semantics.
#[derive(Clone)]
pub(crate) struct PreserveObservationHandle(Arc<dyn PreserveObserver>);

impl PreserveObservationHandle {
    pub(crate) fn by(observer: Arc<dyn PreserveObserver>) -> Self {
        Self(observer)
    }

    pub(crate) fn preserved(&self, observation: PreserveObservation) {
        self.0.preserved(observation);
    }
}

impl fmt::Debug for PreserveObservationHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreserveObservationHandle")
    }
}

/// An in-memory recorder for short benchmarks and experiments.
///
/// It retains one entry for each successful Preserve call and is never written
/// into CAS content, registries, or provenance. Its memory use therefore grows
/// with the number of observed calls; use a bounded/custom [`PreserveObserver`]
/// for long-running processes.
#[derive(Debug, Default)]
pub struct RecordingPreserveObserver {
    observations: Mutex<Vec<PreserveObservation>>,
}

impl RecordingPreserveObserver {
    /// A recorder with no observations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A snapshot of observations in callback arrival order.
    #[must_use]
    pub fn observations(&self) -> Vec<PreserveObservation> {
        match self.observations.lock() {
            Ok(observations) => observations.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

impl PreserveObserver for RecordingPreserveObserver {
    fn preserved(&self, observation: PreserveObservation) {
        match self.observations.lock() {
            Ok(mut observations) => observations.push(observation),
            Err(poisoned) => poisoned.into_inner().push(observation),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::{ContentDigest, DigestDomain};

    #[test]
    fn observations_expose_logical_retained_and_timing_fields() {
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"value");
        let observation = PreserveObservation::new(
            digest,
            5,
            5,
            PutOutcome::Stored,
            Duration::from_nanos(1),
            Duration::from_nanos(2),
            Duration::from_nanos(3),
        );

        assert_eq!(observation.digest(), digest);
        assert_eq!(observation.logical_bytes_submitted(), 5);
        assert_eq!(observation.newly_retained_payload_bytes(), 5);
        assert_eq!(observation.outcome(), PutOutcome::Stored);
        assert_eq!(observation.hashing_duration(), Duration::from_nanos(1));
        assert_eq!(observation.adapter_duration(), Duration::from_nanos(2));
        assert_eq!(observation.preserve_duration(), Duration::from_nanos(3));
    }

    #[test]
    fn recorder_returns_a_snapshot_without_exposing_its_lock() {
        let recorder = RecordingPreserveObserver::new();
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"value");
        let observation = PreserveObservation::new(
            digest,
            5,
            0,
            PutOutcome::AlreadyPresent,
            Duration::ZERO,
            Duration::ZERO,
            Duration::ZERO,
        );

        recorder.preserved(observation);
        let snapshot = recorder.observations();
        assert_eq!(snapshot, vec![observation]);
        let second = PreserveObservation::new(
            digest,
            5,
            0,
            PutOutcome::AlreadyPresent,
            Duration::ZERO,
            Duration::ZERO,
            Duration::ZERO,
        );
        recorder.preserved(second);
        assert_eq!(
            snapshot,
            vec![observation],
            "the returned vector is a snapshot"
        );
        assert_eq!(recorder.observations(), vec![observation, second]);
    }

    #[test]
    fn recorder_recovers_observations_after_its_lock_is_poisoned() {
        let recorder = Arc::new(RecordingPreserveObserver::new());
        let poisoned = Arc::clone(&recorder);
        let panic = std::thread::spawn(move || {
            let _guard = poisoned
                .observations
                .lock()
                .expect("the fresh recorder lock is available");
            panic!("poison the recorder lock for this recovery test");
        })
        .join();
        assert!(panic.is_err(), "the child poisons the lock on purpose");

        assert_eq!(recorder.observations(), [] as [PreserveObservation; 0]);
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"recovered");
        let observation = PreserveObservation::new(
            digest,
            9,
            9,
            PutOutcome::Stored,
            Duration::ZERO,
            Duration::ZERO,
            Duration::ZERO,
        );
        recorder.preserved(observation);
        assert_eq!(recorder.observations(), vec![observation]);
    }

    #[test]
    fn preserve_observation_handle_has_a_stable_debug_label() {
        let observer: Arc<dyn PreserveObserver> = Arc::new(RecordingPreserveObserver::new());
        let handle = PreserveObservationHandle::by(observer);

        assert_eq!(format!("{handle:?}"), "PreserveObservationHandle");
    }
}
