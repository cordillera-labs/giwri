//! The durability boundary, and the named places an interruption can happen.
//!
//! > **Successful Preserve means the immutable content is durable.**
//!
//! That promise is only as good as the evidence behind it, and durability is a
//! backend conformance property rather than something an ordinary unit test can
//! observe. The substrate therefore names every boundary its write sequence
//! crosses as a [`FailPoint`] and offers a [`DurabilityObserver`] that may stop
//! the operation at any of them. Interrupting at a named point is how a test
//! reproduces a crash there without a crash, and the recovered state it leaves
//! is exactly the state the operating system would have left.
//!
//! The observer is always compiled. A durability boundary that only exists in
//! a test build is a boundary the shipped build is not obliged to honour, and
//! the failpoint sequence is part of the storage contract rather than test
//! scaffolding. The default observer proceeds through every point, so an
//! unobserved store pays one non-virtual call per boundary and nothing else.
//!
//! The barrier primitives here are the other half: [`synchronize_file`] and
//! [`synchronize_directory`] are the only two places the substrate forces
//! written state to durable media, so an adapter's acknowledgement can be
//! traced to one call rather than to a convention.

use crate::store_error::{LocatedIo, StoreError, StoreErrorKind, StoreResult};
use std::fmt;
use std::fs::File;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// A named boundary within one durable insertion.
///
/// The order below is the order a physical insertion crosses them, and is the
/// order the durability contract requires an implementation to test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FailPoint {
    /// Nothing has been written yet.
    BeforePhysicalWrite,
    /// The bytes exist somewhere physical but nothing has been forced to
    /// durable media and nothing is installed under its identity.
    MidPhysicalWrite,
    /// The written bytes are durable but not yet reachable under their
    /// identity.
    BeforeLogicalInstall,
    /// The identity now names the bytes, but the containing directory entry is
    /// not yet durable.
    AfterLogicalInstall,
    /// Immediately before the barrier that makes the installation survive
    /// power loss.
    BeforeDurabilityBarrier,
    /// The installation is durable. A crash from here on cannot lose it.
    AfterDurabilityBarrier,
    /// Everything required is durable but the caller has not been told. A
    /// crash here is the asymmetric case: no acknowledgement is not evidence
    /// that the operation did not complete.
    BeforeAcknowledgement,
}

impl FailPoint {
    /// Every boundary, in the order one durable insertion crosses them.
    pub const ALL: [Self; 7] = [
        Self::BeforePhysicalWrite,
        Self::MidPhysicalWrite,
        Self::BeforeLogicalInstall,
        Self::AfterLogicalInstall,
        Self::BeforeDurabilityBarrier,
        Self::AfterDurabilityBarrier,
        Self::BeforeAcknowledgement,
    ];

    /// The stable machine name of this boundary.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BeforePhysicalWrite => "before_physical_write",
            Self::MidPhysicalWrite => "mid_physical_write",
            Self::BeforeLogicalInstall => "before_logical_install",
            Self::AfterLogicalInstall => "after_logical_install",
            Self::BeforeDurabilityBarrier => "before_durability_barrier",
            Self::AfterDurabilityBarrier => "after_durability_barrier",
            Self::BeforeAcknowledgement => "before_acknowledgement",
        }
    }

    /// This boundary as it reads inside a sentence.
    #[must_use]
    pub const fn described(self) -> &'static str {
        match self {
            Self::BeforePhysicalWrite => "before the physical write",
            Self::MidPhysicalWrite => "mid physical write",
            Self::BeforeLogicalInstall => "before the logical install",
            Self::AfterLogicalInstall => "after the logical install",
            Self::BeforeDurabilityBarrier => "before the durability barrier",
            Self::AfterDurabilityBarrier => "after the durability barrier",
            Self::BeforeAcknowledgement => "before acknowledgement",
        }
    }
}

impl fmt::Display for FailPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.described())
    }
}

/// A named boundary within one registry transaction.
///
/// The registry's boundaries are a different sequence from the CAS's, not a
/// longer one. A physical insertion has no notion of a transaction to be mid-way
/// through, and a transaction has no logical install; giving each layer its own
/// enumeration keeps `ALL` meaning *the boundaries one operation of this kind
/// crosses, in order*, which is exactly the property the ordering tests assert.
/// The two sequences are still watched by one observer and recorded in one
/// interleaved order, because a cross-layer interruption is a real case and the
/// order between the layers is what makes it interesting.
///
/// The order below is the order a transaction crosses them, and is the order the
/// durability contract requires an implementation to test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegistryFailPoint {
    /// No transaction has been opened yet.
    BeforeTransaction,
    /// A transaction is open and an admission has joined it. Nothing about it
    /// is authoritative and nothing is durable.
    MidTransaction,
    /// Every admission has been validated and staged, and the barrier that
    /// makes the whole group survive power loss has not run.
    BeforeFinalizationBarrier,
    /// The group is durable and atomically visible. A crash from here on cannot
    /// lose it, and cannot expose a subset of it.
    AfterFinalizationBarrier,
    /// Everything required is durable but the caller has not been told. A crash
    /// here is the asymmetric case: no acknowledgement is not evidence that the
    /// transaction did not finalize.
    BeforeAcknowledgement,
}

impl RegistryFailPoint {
    /// Every boundary, in the order one transaction crosses them.
    pub const ALL: [Self; 5] = [
        Self::BeforeTransaction,
        Self::MidTransaction,
        Self::BeforeFinalizationBarrier,
        Self::AfterFinalizationBarrier,
        Self::BeforeAcknowledgement,
    ];

    /// The stable machine name of this boundary.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BeforeTransaction => "before_transaction",
            Self::MidTransaction => "mid_transaction",
            Self::BeforeFinalizationBarrier => "before_finalization_barrier",
            Self::AfterFinalizationBarrier => "after_finalization_barrier",
            Self::BeforeAcknowledgement => "before_registry_acknowledgement",
        }
    }

    /// This boundary as it reads inside a sentence.
    #[must_use]
    pub const fn described(self) -> &'static str {
        match self {
            Self::BeforeTransaction => "before the transaction",
            Self::MidTransaction => "mid transaction",
            Self::BeforeFinalizationBarrier => "before the finalization barrier",
            Self::AfterFinalizationBarrier => "after the finalization barrier",
            Self::BeforeAcknowledgement => "before the transaction acknowledged",
        }
    }
}

impl fmt::Display for RegistryFailPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.described())
    }
}

/// One boundary of either durability layer, in the order it was reached.
///
/// A recorder keeps this rather than two separate lists so that an interruption
/// straddling Preserve and Record can be read as one sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DurabilityPoint {
    /// A boundary of one physical insertion into the content-addressed store.
    Content(FailPoint),
    /// A boundary of one registry transaction.
    Registry(RegistryFailPoint),
}

impl fmt::Display for DurabilityPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Content(point) => point.fmt(f),
            Self::Registry(point) => point.fmt(f),
        }
    }
}

/// Whether an observed operation may carry on past a boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Continue {
    /// Carry on to the next boundary.
    Proceed,
    /// Stop here, exactly as an interruption at this boundary would.
    Abort,
}

/// Something watching the durability boundaries of one storage backend.
///
/// The default implementation proceeds everywhere, so an observer that only
/// wants to record, or to stop at one point, implements only what it cares
/// about.
pub trait DurabilityObserver: Send + Sync {
    /// Reports that a physical insertion has reached `point`.
    fn reach(&self, point: FailPoint) -> Continue {
        let _ = point;
        Continue::Proceed
    }

    /// Reports that a registry transaction has reached `point`.
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        let _ = point;
        Continue::Proceed
    }
}

/// The observer of a store that nobody is watching.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnobservedDurability;

impl DurabilityObserver for UnobservedDurability {}

/// A shared handle to whichever observer a store was built with.
///
/// Stores hold this rather than a generic parameter so one recorder can watch a
/// physical adapter and the logical store above it and see one ordered sequence
/// across both layers, which is what the failpoint ordering actually is.
#[derive(Clone)]
pub struct DurabilityObservation(Arc<dyn DurabilityObserver>);

impl DurabilityObservation {
    /// An observation nobody is watching.
    #[must_use]
    pub fn unobserved() -> Self {
        Self(Arc::new(UnobservedDurability))
    }

    /// An observation watched by `observer`.
    #[must_use]
    pub fn by(observer: Arc<dyn DurabilityObserver>) -> Self {
        Self(observer)
    }

    /// Reports that a physical insertion has reached `point`.
    #[must_use]
    pub fn reach(&self, point: FailPoint) -> Continue {
        self.0.reach(point)
    }

    /// Reports that a registry transaction has reached `point`.
    #[must_use]
    pub fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        self.0.reach_registry(point)
    }

    /// Crosses `point`, stopping the operation if the observer says so.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::DurabilityInterrupted`] located at `location`
    /// when the observer answers [`Continue::Abort`].
    pub fn pass(&self, point: FailPoint, location: &str) -> StoreResult<()> {
        match self.reach(point) {
            Continue::Proceed => Ok(()),
            Continue::Abort => Err(StoreError::new(
                location,
                StoreErrorKind::DurabilityInterrupted(point),
            )),
        }
    }

    /// Crosses a registry `point`, stopping the transaction if the observer
    /// says so.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::TransactionInterrupted`] located at `location`
    /// when the observer answers [`Continue::Abort`].
    pub fn pass_registry(&self, point: RegistryFailPoint, location: &str) -> StoreResult<()> {
        match self.reach_registry(point) {
            Continue::Proceed => Ok(()),
            Continue::Abort => Err(StoreError::new(
                location,
                StoreErrorKind::TransactionInterrupted(point),
            )),
        }
    }
}

impl Default for DurabilityObservation {
    fn default() -> Self {
        Self::unobserved()
    }
}

impl fmt::Debug for DurabilityObservation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DurabilityObservation")
    }
}

/// An observer that remembers the boundaries it saw, in order, and may stop the
/// operation at one of them.
///
/// This is the instrument the durability contract's conformance requirement
/// asks for, so it ships with the substrate rather than being rebuilt by every
/// backend that has to prove its own acknowledgement behaviour.
/// Both layers are recorded into one sequence, so a caller may ask for the
/// physical boundaries alone, the registry boundaries alone, or the interleaving
/// that a cross-layer operation actually produced.
#[derive(Debug, Default)]
pub struct RecordingDurability {
    reached: Mutex<Vec<DurabilityPoint>>,
    abort_at: Option<DurabilityPoint>,
}

impl RecordingDurability {
    /// An observer that records every boundary and stops nothing.
    #[must_use]
    pub fn watching() -> Self {
        Self::default()
    }

    /// An observer that records every boundary and stops the operation the
    /// first time it reaches a physical `point`.
    #[must_use]
    pub fn aborting_at(point: FailPoint) -> Self {
        Self::stopping_at(DurabilityPoint::Content(point))
    }

    /// An observer that records every boundary and stops the transaction the
    /// first time it reaches a registry `point`.
    #[must_use]
    pub fn aborting_at_registry(point: RegistryFailPoint) -> Self {
        Self::stopping_at(DurabilityPoint::Registry(point))
    }

    fn stopping_at(point: DurabilityPoint) -> Self {
        Self {
            reached: Mutex::new(Vec::new()),
            abort_at: Some(point),
        }
    }

    /// The physical boundaries reached so far, in the order they were reached.
    #[must_use]
    pub fn reached(&self) -> Vec<FailPoint> {
        self.points()
            .into_iter()
            .filter_map(|point| match point {
                DurabilityPoint::Content(point) => Some(point),
                DurabilityPoint::Registry(_) => None,
            })
            .collect()
    }

    /// The registry boundaries reached so far, in the order they were reached.
    #[must_use]
    pub fn registry_reached(&self) -> Vec<RegistryFailPoint> {
        self.points()
            .into_iter()
            .filter_map(|point| match point {
                DurabilityPoint::Registry(point) => Some(point),
                DurabilityPoint::Content(_) => None,
            })
            .collect()
    }

    /// Every boundary of either layer, in one order.
    #[must_use]
    pub fn points(&self) -> Vec<DurabilityPoint> {
        match self.reached.lock() {
            Ok(reached) => reached.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Records `point` and answers whether the operation may carry on.
    fn record(&self, point: DurabilityPoint) -> Continue {
        match self.reached.lock() {
            Ok(mut reached) => reached.push(point),
            Err(poisoned) => poisoned.into_inner().push(point),
        }
        if self.abort_at == Some(point) {
            Continue::Abort
        } else {
            Continue::Proceed
        }
    }
}

impl DurabilityObserver for RecordingDurability {
    fn reach(&self, point: FailPoint) -> Continue {
        self.record(DurabilityPoint::Content(point))
    }

    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        self.record(DurabilityPoint::Registry(point))
    }
}

/// Forces `file`'s written bytes to durable media.
///
/// # Errors
///
/// Returns [`StoreErrorKind::UnwritableObjectStore`] located at `location` when
/// the operating system cannot complete the barrier.
pub fn synchronize_file(file: &File, location: &str) -> StoreResult<()> {
    file.sync_all().writing(location)
}

/// Forces the directory entries of `directory` to durable media, so that a name
/// installed inside it survives power loss.
///
/// # Errors
///
/// Returns [`StoreErrorKind::UnwritableObjectStore`] located at `location` when
/// the directory cannot be opened or the barrier cannot complete.
pub fn synchronize_directory(directory: &Path, location: &str) -> StoreResult<()> {
    let opened = File::open(directory).writing(location)?;
    opened.sync_all().writing(location)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store_error::assert_kind;
    use tempfile::TempDir;

    #[test]
    fn boundaries_are_ordered_and_named() {
        let expected = [
            (FailPoint::BeforePhysicalWrite, "before_physical_write"),
            (FailPoint::MidPhysicalWrite, "mid_physical_write"),
            (FailPoint::BeforeLogicalInstall, "before_logical_install"),
            (FailPoint::AfterLogicalInstall, "after_logical_install"),
            (
                FailPoint::BeforeDurabilityBarrier,
                "before_durability_barrier",
            ),
            (
                FailPoint::AfterDurabilityBarrier,
                "after_durability_barrier",
            ),
            (FailPoint::BeforeAcknowledgement, "before_acknowledgement"),
        ];

        assert_eq!(expected.len(), FailPoint::ALL.len());
        for (index, (point, name)) in expected.into_iter().enumerate() {
            assert_eq!(FailPoint::ALL[index], point);
            assert_eq!(point.as_str(), name);
            assert_eq!(point.to_string(), point.described());
        }

        let mut ordered = FailPoint::ALL;
        ordered.sort_unstable();
        assert_eq!(
            ordered,
            FailPoint::ALL,
            "declaration order is the order an insertion crosses the boundaries"
        );
        assert!(format!("{:?}", FailPoint::MidPhysicalWrite).contains("MidPhysicalWrite"));
    }

    #[test]
    fn an_unobserved_store_proceeds_through_every_boundary() {
        let observation = DurabilityObservation::default();

        for point in FailPoint::ALL {
            assert_eq!(observation.reach(point), Continue::Proceed);
            assert_eq!(observation.pass(point, "store/objects/x"), Ok(()));
        }

        assert_eq!(
            UnobservedDurability.reach(FailPoint::BeforeAcknowledgement),
            Continue::Proceed
        );
        assert_eq!(
            DurabilityObservation::default().reach(FailPoint::BeforePhysicalWrite),
            UnobservedDurability.reach(FailPoint::BeforePhysicalWrite)
        );
        assert!(format!("{observation:?}").contains("DurabilityObservation"));
        assert!(format!("{UnobservedDurability:?}").contains("UnobservedDurability"));
    }

    #[test]
    fn an_aborting_observer_stops_the_operation_where_it_said_it_would() {
        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::MidPhysicalWrite,
        ));
        let observation = DurabilityObservation::by(observer.clone());

        assert_eq!(
            observation.pass(FailPoint::BeforePhysicalWrite, "store/objects/x"),
            Ok(())
        );
        let interrupted = observation
            .pass(FailPoint::MidPhysicalWrite, "store/objects/x")
            .expect_err("the observer stops the operation here");
        assert_eq!(interrupted.location(), "store/objects/x");
        assert_eq!(
            interrupted.kind(),
            &StoreErrorKind::DurabilityInterrupted(FailPoint::MidPhysicalWrite)
        );
        assert_eq!(
            observer.reached(),
            vec![FailPoint::BeforePhysicalWrite, FailPoint::MidPhysicalWrite]
        );
        assert!(format!("{observer:?}").contains("RecordingDurability"));
    }

    #[test]
    fn a_recording_observer_survives_a_poisoned_recording() {
        let observer = Arc::new(RecordingDurability::watching());
        let poisoner = observer.clone();

        let panicked = std::thread::spawn(move || {
            let _held = poisoner.reached.lock().expect("takes the recording");
            panic!("a writer died holding the recording");
        })
        .join();

        assert!(panicked.is_err(), "the writer must actually have died");
        assert_eq!(
            observer.reach(FailPoint::AfterLogicalInstall),
            Continue::Proceed
        );
        assert_eq!(observer.reached(), vec![FailPoint::AfterLogicalInstall]);
    }

    #[test]
    fn barriers_report_the_place_they_could_not_make_durable() {
        let root = TempDir::new().expect("a temporary directory");
        let file_path = root.path().join("object");
        let file = File::create(&file_path).expect("creates a file");
        assert_eq!(synchronize_file(&file, "store/objects/x"), Ok(()));
        assert_eq!(synchronize_directory(root.path(), "store/objects"), Ok(()));

        let missing = root.path().join("absent");
        let error = synchronize_directory(&missing, "store/objects/absent")
            .expect_err("a directory that is not there cannot be made durable");
        assert_eq!(error.location(), "store/objects/absent");
        assert_kind(
            &error,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );

        let barrier = synchronize_file(&File::open(root.path()).expect("opens the directory"), "d");
        assert_eq!(barrier, Ok(()), "a directory handle is a valid barrier");
    }

    #[test]
    fn registry_boundaries_are_ordered_and_named() {
        let expected = [
            (RegistryFailPoint::BeforeTransaction, "before_transaction"),
            (RegistryFailPoint::MidTransaction, "mid_transaction"),
            (
                RegistryFailPoint::BeforeFinalizationBarrier,
                "before_finalization_barrier",
            ),
            (
                RegistryFailPoint::AfterFinalizationBarrier,
                "after_finalization_barrier",
            ),
            (
                RegistryFailPoint::BeforeAcknowledgement,
                "before_registry_acknowledgement",
            ),
        ];

        assert_eq!(expected.len(), RegistryFailPoint::ALL.len());
        for (index, (point, name)) in expected.into_iter().enumerate() {
            assert_eq!(RegistryFailPoint::ALL[index], point);
            assert_eq!(point.as_str(), name);
            assert_eq!(point.to_string(), point.described());
            assert_eq!(
                DurabilityPoint::Registry(point).to_string(),
                point.described(),
                "a recorded boundary reads the same as the boundary itself"
            );
        }

        let mut ordered = RegistryFailPoint::ALL;
        ordered.sort_unstable();
        assert_eq!(
            ordered,
            RegistryFailPoint::ALL,
            "declaration order is the order a transaction crosses the boundaries"
        );
        assert!(format!("{:?}", RegistryFailPoint::MidTransaction).contains("MidTransaction"));
        assert_eq!(
            DurabilityPoint::Content(FailPoint::MidPhysicalWrite).to_string(),
            FailPoint::MidPhysicalWrite.described()
        );
        assert_ne!(
            DurabilityPoint::Content(FailPoint::BeforeAcknowledgement),
            DurabilityPoint::Registry(RegistryFailPoint::BeforeAcknowledgement),
            "the two layers name their own boundaries and never collide"
        );
    }

    #[test]
    fn an_unobserved_registry_proceeds_through_every_boundary() {
        let observation = DurabilityObservation::default();

        for point in RegistryFailPoint::ALL {
            assert_eq!(observation.reach_registry(point), Continue::Proceed);
            assert_eq!(observation.pass_registry(point, "registry"), Ok(()));
            assert_eq!(
                UnobservedDurability.reach_registry(point),
                Continue::Proceed
            );
        }
    }

    #[test]
    fn an_observer_aborting_at_a_registry_boundary_stops_only_there() {
        let observer = Arc::new(RecordingDurability::aborting_at_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
        ));
        let observation = DurabilityObservation::by(observer.clone());

        assert_eq!(
            observation.pass_registry(RegistryFailPoint::BeforeTransaction, "registry"),
            Ok(())
        );
        assert_eq!(
            observation.pass(FailPoint::BeforeAcknowledgement, "store/objects/x"),
            Ok(()),
            "a registry abort point does not stop a physical insertion"
        );
        let interrupted = observation
            .pass_registry(RegistryFailPoint::BeforeFinalizationBarrier, "registry")
            .expect_err("the observer stops the transaction here");
        assert_eq!(interrupted.location(), "registry");
        assert_eq!(
            interrupted.kind(),
            &StoreErrorKind::TransactionInterrupted(RegistryFailPoint::BeforeFinalizationBarrier)
        );
    }

    #[test]
    fn one_recorder_reads_both_layers_separately_and_in_one_order() {
        let observer = Arc::new(RecordingDurability::watching());
        let observation = DurabilityObservation::by(observer.clone());

        observation
            .pass(FailPoint::BeforeAcknowledgement, "store/objects/x")
            .expect("proceeds");
        observation
            .pass_registry(RegistryFailPoint::BeforeTransaction, "registry")
            .expect("proceeds");
        observation
            .pass_registry(RegistryFailPoint::MidTransaction, "registry")
            .expect("proceeds");

        assert_eq!(
            observer.reached(),
            vec![FailPoint::BeforeAcknowledgement],
            "the physical view reports only physical boundaries"
        );
        assert_eq!(
            observer.registry_reached(),
            vec![
                RegistryFailPoint::BeforeTransaction,
                RegistryFailPoint::MidTransaction
            ],
            "the registry view reports only registry boundaries"
        );
        assert_eq!(
            observer.points(),
            vec![
                DurabilityPoint::Content(FailPoint::BeforeAcknowledgement),
                DurabilityPoint::Registry(RegistryFailPoint::BeforeTransaction),
                DurabilityPoint::Registry(RegistryFailPoint::MidTransaction),
            ],
            "Preserve before Record is visible as one ordered cross-layer sequence"
        );
    }
}
