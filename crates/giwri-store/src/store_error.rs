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

use crate::durability::{FailPoint, RegistryFailPoint};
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
    /// Preserve was asked of a physical adapter that does not claim to keep
    /// acknowledged bytes across a crash. A successful Preserve *means* the
    /// value is durable, so an adapter without that promise cannot complete
    /// one; refusing here is what keeps a `Preserved` proof unforgeable by a
    /// backend that merely returned from a write.
    DurabilityNotClaimed,
    /// No preserved value is stored under this content identity.
    MissingContent,
    /// The bytes stored under a content identity are not the bytes that
    /// identity names. Content-addressed storage that fails to verify is an
    /// integrity failure, never ordinary convergence, and never a value the
    /// engine may silently accept.
    ContentDigestMismatch,
    /// A durability observer stopped a registry transaction at a named
    /// boundary. As with an interrupted insertion, the transaction is
    /// interrupted rather than failed: what survives is exactly what a crash at
    /// that boundary would have left.
    TransactionInterrupted(RegistryFailPoint),
    /// The registry refused a read of its own durable state.
    UnreadableRecordRegistry(String),
    /// The registry refused a write, a transaction, or a finalization.
    UnwritableRecordRegistry(String),
    /// One durable record identity is already associated with a different
    /// record body. Two admitters may converge on one identity naming identical
    /// immutable information; nothing may re-point an identity at other
    /// content.
    RecordIdentityConflict,
    /// A transaction referenced a record body whose Preserve has not completed.
    /// Registered authority whose required content the CAS cannot provide is
    /// the one recovered state the durability contract calls invalid, so it is
    /// refused before finalization rather than discovered afterwards.
    UnpreservedRecordBody,
    /// The registry holds an admission its own encoding does not define.
    /// Enumeration that cannot say what it found cannot claim completeness, and
    /// history that cannot be enumerated completely cannot be verified.
    UnexpectedRegistryEntry(String),
    /// Bytes preserved under a tree digest are not a valid v1 tree record:
    /// malformed encoding syntax, or content [`giwri_domain::TreeRecord::new`]
    /// itself refuses (unsorted entries, a duplicate name, an unknown entry
    /// kind, or a child digest in the wrong domain). Loading re-validates
    /// through that one constructor rather than trusting stored bytes, so a
    /// forged or corrupted tree is rejected the same way a hand-built one
    /// would be.
    MalformedTreeRecord(String),
}

impl StoreErrorKind {
    /// The stable machine name of this rejection.
    ///
    /// It lives beside the variant rather than in a consumer's lookup table so
    /// one storage invariant has exactly one code, whichever traversal — an
    /// ordinary read, absorption, or exhaustive verification — discovered it.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnreadableObjectStore(_) => "unreadable_object_store",
            Self::UnwritableObjectStore(_) => "unwritable_object_store",
            Self::UnsafeObjectIdentity => "unsafe_object_identity",
            Self::UnexpectedStoreEntry(_) => "unexpected_store_entry",
            Self::ObjectIdentityConflict => "object_identity_conflict",
            Self::DurabilityInterrupted(_) => "durability_interrupted",
            Self::DurabilityNotClaimed => "durability_not_claimed",
            Self::MissingContent => "missing_content",
            Self::ContentDigestMismatch => "content_digest_mismatch",
            Self::TransactionInterrupted(_) => "transaction_interrupted",
            Self::UnreadableRecordRegistry(_) => "unreadable_record_registry",
            Self::UnwritableRecordRegistry(_) => "unwritable_record_registry",
            Self::RecordIdentityConflict => "record_identity_conflict",
            Self::UnpreservedRecordBody => "unpreserved_record_body",
            Self::UnexpectedRegistryEntry(_) => "unexpected_registry_entry",
            Self::MalformedTreeRecord(_) => "malformed_tree_record",
        }
    }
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
            Self::DurabilityNotClaimed => f.write_str(
                "the physical adapter does not claim durability after acknowledgement, so it cannot complete a Preserve",
            ),
            Self::MissingContent => {
                f.write_str("no preserved value is stored under this content identity")
            }
            Self::ContentDigestMismatch => f.write_str(
                "the stored bytes are not the bytes their content digest names",
            ),
            Self::TransactionInterrupted(point) => {
                write!(f, "the durability observer stopped the transaction {point}")
            }
            Self::UnreadableRecordRegistry(message) => {
                write!(f, "could not read the record registry: {message}")
            }
            Self::UnwritableRecordRegistry(message) => {
                write!(f, "could not write the record registry: {message}")
            }
            Self::RecordIdentityConflict => f.write_str(
                "this record identity is already associated with a different record body; an admitted identity is never re-pointed",
            ),
            Self::UnpreservedRecordBody => f.write_str(
                "the record body this admission names was never durably preserved",
            ),
            Self::UnexpectedRegistryEntry(entry) => write!(
                f,
                "the registry encoding does not define an admission written as '{entry}'"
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

    /// The stable machine name of the rejection.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.kind.code()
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

/// The one translation from a registry backend's own failure to a located store
/// rejection.
///
/// It is deliberately generic over anything a backend can render rather than
/// over one backend's error type: the adapter converts at its own boundary and
/// no backend type reaches this module, which is what keeps the integrity
/// taxonomy the same whichever adapter answered.
pub(crate) trait LocatedRegistry<T> {
    /// Locates a failed registry read at `location`.
    fn registry_read(self, location: &str) -> StoreResult<T>;

    /// Locates a failed registry write, transaction, or finalization at
    /// `location`.
    fn registry_write(self, location: &str) -> StoreResult<T>;
}

impl<T, E: fmt::Display> LocatedRegistry<T> for Result<T, E> {
    fn registry_read(self, location: &str) -> StoreResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(StoreError::new(
                location,
                StoreErrorKind::UnreadableRecordRegistry(error.to_string()),
            )),
        }
    }

    fn registry_write(self, location: &str) -> StoreResult<T> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(StoreError::new(
                location,
                StoreErrorKind::UnwritableRecordRegistry(error.to_string()),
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

    /// One storage invariant, one machine code, stated once here rather than in
    /// each consumer that has to branch on it.
    #[test]
    fn every_storage_invariant_has_a_stable_machine_code() {
        let cases = [
            (
                StoreErrorKind::UnreadableObjectStore(String::new()),
                "unreadable_object_store",
            ),
            (
                StoreErrorKind::UnwritableObjectStore(String::new()),
                "unwritable_object_store",
            ),
            (
                StoreErrorKind::UnsafeObjectIdentity,
                "unsafe_object_identity",
            ),
            (
                StoreErrorKind::UnexpectedStoreEntry(String::new()),
                "unexpected_store_entry",
            ),
            (
                StoreErrorKind::ObjectIdentityConflict,
                "object_identity_conflict",
            ),
            (
                StoreErrorKind::DurabilityInterrupted(FailPoint::BeforePhysicalWrite),
                "durability_interrupted",
            ),
            (
                StoreErrorKind::DurabilityNotClaimed,
                "durability_not_claimed",
            ),
            (StoreErrorKind::MissingContent, "missing_content"),
            (
                StoreErrorKind::ContentDigestMismatch,
                "content_digest_mismatch",
            ),
            (
                StoreErrorKind::TransactionInterrupted(RegistryFailPoint::MidTransaction),
                "transaction_interrupted",
            ),
            (
                StoreErrorKind::UnreadableRecordRegistry(String::new()),
                "unreadable_record_registry",
            ),
            (
                StoreErrorKind::UnwritableRecordRegistry(String::new()),
                "unwritable_record_registry",
            ),
            (
                StoreErrorKind::RecordIdentityConflict,
                "record_identity_conflict",
            ),
            (
                StoreErrorKind::UnpreservedRecordBody,
                "unpreserved_record_body",
            ),
            (
                StoreErrorKind::UnexpectedRegistryEntry(String::new()),
                "unexpected_registry_entry",
            ),
            (
                StoreErrorKind::MalformedTreeRecord(String::new()),
                "malformed_tree_record",
            ),
        ];
        for (kind, code) in cases {
            assert_eq!((kind.code(), &kind), (code, &kind));
        }
        assert_eq!(
            StoreError::new("anywhere", StoreErrorKind::MissingContent).code(),
            "missing_content",
            "a located rejection delegates to its kind"
        );
    }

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
                StoreErrorKind::DurabilityNotClaimed,
                "the physical adapter does not claim durability after acknowledgement, so it cannot complete a Preserve".to_owned(),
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
                StoreErrorKind::TransactionInterrupted(
                    RegistryFailPoint::BeforeFinalizationBarrier,
                ),
                "the durability observer stopped the transaction before the finalization barrier"
                    .to_owned(),
            ),
            (
                StoreErrorKind::UnreadableRecordRegistry("locked".to_owned()),
                "could not read the record registry: locked".to_owned(),
            ),
            (
                StoreErrorKind::UnwritableRecordRegistry("read-only".to_owned()),
                "could not write the record registry: read-only".to_owned(),
            ),
            (
                StoreErrorKind::RecordIdentityConflict,
                "this record identity is already associated with a different record body; an admitted identity is never re-pointed".to_owned(),
            ),
            (
                StoreErrorKind::UnpreservedRecordBody,
                "the record body this admission names was never durably preserved".to_owned(),
            ),
            (
                StoreErrorKind::UnexpectedRegistryEntry("grimoire:nonsense".to_owned()),
                "the registry encoding does not define an admission written as 'grimoire:nonsense'"
                    .to_owned(),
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
    fn registry_backend_failures_become_located_rejections() {
        let unreadable = Result::<(), _>::Err("simulated table read")
            .registry_read("registry/admissions")
            .expect_err("a failed registry read is located");
        assert_eq!(unreadable.location(), "registry/admissions");
        assert_eq!(
            unreadable.kind(),
            &StoreErrorKind::UnreadableRecordRegistry("simulated table read".to_owned())
        );

        let unwritable = Result::<(), _>::Err("simulated finalization")
            .registry_write("registry/transaction")
            .expect_err("a failed registry write is located");
        assert_eq!(unwritable.location(), "registry/transaction");
        assert_eq!(
            unwritable.kind(),
            &StoreErrorKind::UnwritableRecordRegistry("simulated finalization".to_owned())
        );

        assert_eq!(Result::<_, &str>::Ok(3).registry_read("anywhere"), Ok(3));
        assert_eq!(Result::<_, &str>::Ok(5).registry_write("anywhere"), Ok(5));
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
