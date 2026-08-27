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
    /// Reports that the operation has reached `point`.
    fn reach(&self, point: FailPoint) -> Continue {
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

    /// Reports that the operation has reached `point`.
    #[must_use]
    pub fn reach(&self, point: FailPoint) -> Continue {
        self.0.reach(point)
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
#[derive(Debug, Default)]
pub struct RecordingDurability {
    reached: Mutex<Vec<FailPoint>>,
    abort_at: Option<FailPoint>,
}

impl RecordingDurability {
    /// An observer that records every boundary and stops nothing.
    #[must_use]
    pub fn watching() -> Self {
        Self::default()
    }

    /// An observer that records every boundary and stops the operation the
    /// first time it reaches `point`.
    #[must_use]
    pub fn aborting_at(point: FailPoint) -> Self {
        Self {
            reached: Mutex::new(Vec::new()),
            abort_at: Some(point),
        }
    }

    /// The boundaries reached so far, in the order they were reached.
    #[must_use]
    pub fn reached(&self) -> Vec<FailPoint> {
        match self.reached.lock() {
            Ok(reached) => reached.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

impl DurabilityObserver for RecordingDurability {
    fn reach(&self, point: FailPoint) -> Continue {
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
}
