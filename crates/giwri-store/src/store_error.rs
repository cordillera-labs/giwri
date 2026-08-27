//! Located rejections the storage substrate can report.
//!
//! The substrate keeps content that authoritative history will later name, so
//! "storage is broken" is never an acceptable diagnosis. Every rejection names
//! the exact place that failed — a store-relative path, or the content identity
//! whose value could not be trusted — beside a kind that says what was wrong.
//! The house style matches the definition-revision store's `LoreError`:
//! location and kind are carried separately and rendered as
//! `"{location}: {kind}"`.
//!
//! There is one kind per storage invariant, and both ordinary reads and any
//! later exhaustive verification report the same kind for the same fault, so a
//! machine consumer sees one integrity taxonomy regardless of which traversal
//! discovered the fault.
//!
//! Operating-system failures reach this module through [`LocatedIo`], which is
//! the one place an [`io::Error`] becomes a located store rejection. Callers
//! never build that translation themselves, so every path that touches the
//! filesystem reports the same two kinds with the same wording.

use crate::durability::FailPoint;
use std::fmt;
use std::io;

/// What was wrong at one storage location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreErrorKind {
    /// The operating system refused a read of a physical object.
    UnreadableObjectStore(String),
    /// The operating system refused a write, install, or directory creation.
    UnwritableObjectStore(String),
    /// A storage identity cannot be turned into a portable physical location.
    /// Physical adapters accept only identities whose segments are safe
    /// filenames; nothing else may reach the filesystem.
    UnsafeObjectIdentity,
    /// A store directory holds an entry the object layout does not define.
    /// Enumeration that cannot say what it found cannot claim completeness.
    UnexpectedStoreEntry(String),
    /// Different bytes are already stored under this physical identity.
    /// Concurrent writers may converge on identical immutable information;
    /// they may never replace existing information.
    ObjectIdentityConflict,
    /// A durability observer stopped the operation at a named boundary. The
    /// operation is interrupted, not failed: whatever durable state exists is
    /// exactly the state a crash at that boundary would have left.
    DurabilityInterrupted(FailPoint),
    /// No preserved value is stored under this content identity.
    MissingContent,
    /// The bytes stored under a content identity are not the bytes that
    /// identity names. Content-addressed storage that fails to verify is an
    /// integrity failure, never ordinary convergence, and never a value the
    /// engine may silently accept.
    ContentDigestMismatch,
    /// Bytes preserved under a tree digest are not a valid v1 tree record:
    /// malformed encoding syntax, or content [`giwri_core::TreeRecord::new`]
    /// itself refuses (unsorted entries, a duplicate name, an unknown entry
    /// kind, or a child digest in the wrong domain). Loading re-validates
    /// through that one constructor rather than trusting stored bytes, so a
    /// forged or corrupted tree is rejected the same way a hand-built one
    /// would be.
    MalformedTreeRecord(String),
}

impl fmt::Display for StoreErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnreadableObjectStore(message) => {
                write!(f, "could not read the object store: {message}")
            }
            Self::UnwritableObjectStore(message) => {
                write!(f, "could not write the object store: {message}")
            }
            Self::UnsafeObjectIdentity => f.write_str(
                "the storage identity cannot name a portable physical location",
            ),
            Self::UnexpectedStoreEntry(name) => write!(
                f,
                "the object layout does not define an entry named '{name}'"
            ),
            Self::ObjectIdentityConflict => f.write_str(
                "different bytes are already stored under this physical identity; immutable objects are never replaced",
            ),
            Self::DurabilityInterrupted(point) => {
                write!(f, "the durability observer stopped the operation {point}")
            }
            Self::MissingContent => {
                f.write_str("no preserved value is stored under this content identity")
            }
            Self::ContentDigestMismatch => f.write_str(
                "the stored bytes are not the bytes their content digest names",
            ),
            Self::MalformedTreeRecord(reason) => {
                write!(f, "the stored bytes are not a valid tree record: {reason}")
            }
        }
    }
}

/// The outcome of any storage operation.
pub type StoreResult<T> = std::result::Result<T, StoreError>;

/// A rejection of a storage operation, located at the store-relative path or
/// content identity that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError {
    location: String,
    kind: StoreErrorKind,
}

impl StoreError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: StoreErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The store-relative path, or content identity, that failed.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &StoreErrorKind {
        &self.kind
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for StoreError {}

/// The one translation from an operating-system failure to a located store
/// rejection.
///
/// Physical adapters call `reading` or `writing` on every fallible operating
/// system call, so the wording of a storage failure is decided once rather than
/// at each of the two dozen places the substrate touches a filesystem.
pub(crate) trait LocatedIo<T> {
    /// Locates a failed read at `location`.
    fn reading(self, location: &str) -> StoreResult<T>;

    /// Locates a failed write, install, removal, or directory creation at
    /// `location`.
    fn writing(self, location: &str) -> StoreResult<T>;
}

impl<T> LocatedIo<T> for io::Result<T> {
    fn reading(self, location: &str) -> StoreResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(StoreError::new(
                location,
                StoreErrorKind::UnreadableObjectStore(error.to_string()),
            )),
        }
    }

    fn writing(self, location: &str) -> StoreResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(StoreError::new(
                location,
                StoreErrorKind::UnwritableObjectStore(error.to_string()),
            )),
        }
    }
}

/// Asserts a rejection's kind without depending on a payload the operating
/// system chose, so the assertion still names the exact kind it expects.
#[cfg(test)]
#[track_caller]
pub(crate) fn assert_kind(error: &StoreError, expected: &StoreErrorKind) {
    let found = error.kind().to_string();
    assert_eq!(
        std::mem::discriminant(error.kind()),
        std::mem::discriminant(expected),
        "expected {expected}, found {found}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_storage_invariant_has_a_stable_message() {
        let cases = [
            (
                StoreErrorKind::UnreadableObjectStore("no such file".to_owned()),
                "could not read the object store: no such file".to_owned(),
            ),
            (
                StoreErrorKind::UnwritableObjectStore("read-only".to_owned()),
                "could not write the object store: read-only".to_owned(),
            ),
            (
                StoreErrorKind::UnsafeObjectIdentity,
                "the storage identity cannot name a portable physical location".to_owned(),
            ),
            (
                StoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned()),
                "the object layout does not define an entry named 'notes.txt'".to_owned(),
            ),
            (
                StoreErrorKind::ObjectIdentityConflict,
                "different bytes are already stored under this physical identity; immutable objects are never replaced".to_owned(),
            ),
            (
                StoreErrorKind::DurabilityInterrupted(FailPoint::BeforeDurabilityBarrier),
                "the durability observer stopped the operation before the durability barrier"
                    .to_owned(),
            ),
            (
                StoreErrorKind::MissingContent,
                "no preserved value is stored under this content identity".to_owned(),
            ),
            (
                StoreErrorKind::ContentDigestMismatch,
                "the stored bytes are not the bytes their content digest names".to_owned(),
            ),
            (
                StoreErrorKind::MalformedTreeRecord("bad news".to_owned()),
                "the stored bytes are not a valid tree record: bad news".to_owned(),
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    #[test]
    fn errors_render_their_location_beside_their_kind() {
        let error = StoreError::new(
            "store/objects/tree/ab/cd",
            StoreErrorKind::ObjectIdentityConflict,
        );

        assert_eq!(error.location(), "store/objects/tree/ab/cd");
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert!(
            error
                .to_string()
                .starts_with("store/objects/tree/ab/cd: different bytes are already stored")
        );
        assert_eq!(error.clone(), error);
        assert!(format!("{error:?}").contains("ObjectIdentityConflict"));
    }

    #[test]
    fn operating_system_failures_become_located_rejections() {
        let unreadable: StoreError = io::Result::<()>::Err(io::Error::other("simulated read"))
            .reading("store/objects/tree/ab/cd")
            .expect_err("a failed read is located");
        assert_eq!(unreadable.location(), "store/objects/tree/ab/cd");
        assert_eq!(
            unreadable.kind(),
            &StoreErrorKind::UnreadableObjectStore("simulated read".to_owned())
        );

        let unwritable: StoreError = io::Result::<()>::Err(io::Error::other("simulated write"))
            .writing("store/incoming/7-0")
            .expect_err("a failed write is located");
        assert_eq!(unwritable.location(), "store/incoming/7-0");
        assert_eq!(
            unwritable.kind(),
            &StoreErrorKind::UnwritableObjectStore("simulated write".to_owned())
        );

        assert_eq!(io::Result::Ok(7).reading("anywhere"), Ok(7));
        assert_eq!(io::Result::Ok(9).writing("anywhere"), Ok(9));
    }
}
