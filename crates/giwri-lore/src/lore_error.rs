//! Located rejections the definition-revision store can report.
//!
//! The store keeps durable historical facts, so "the store is broken" is never
//! an acceptable diagnosis. Every rejection names the exact place that failed —
//! a store-relative file path, and where the failure is inside a record, the
//! record member that carried it — beside a kind that says what was wrong.
//! The house style matches [`giwri_definition::DefinitionError`]: location and
//! kind are carried separately and rendered as `"{location}: {kind}"`.

use crate::revision_records::ProvenanceNoteError;
use giwri_core::{
    DefinitionRevisionId, DigestDomain, DigestError, LogicalPathError, ObservationIdError,
};
use giwri_definition::{IdentityError, NameError};
use std::fmt;

/// What was wrong at one store location.
#[derive(Debug, Clone, PartialEq)]
pub enum LoreErrorKind {
    /// No lore store has been created beneath the engine-private root yet.
    StoreNotInitialized,
    /// The operating system refused a read of a store path.
    UnreadableStore(String),
    /// The operating system refused a write, rename, or directory creation.
    UnwritableStore(String),
    /// A store directory holds an entry the layout does not define.
    UnexpectedStoreEntry(String),
    /// A durable record's bytes are not a well-formed store record.
    MalformedRecordBytes(String),
    /// A record declares the same member twice, which I-JSON forbids.
    DuplicateRecordMember(String),
    /// A record declares a member no reader of this record kind claims. The
    /// record surface is closed: unknown members are never ignored.
    UnknownRecordMember(String),
    /// A member this record kind requires is absent.
    MissingRecordMember,
    /// A member that is only defined for a different record shape is present.
    MisplacedRecordMember(String),
    /// A member holds a value of the wrong JSON shape.
    UnexpectedMemberShape {
        expected: &'static str,
        found: &'static str,
    },
    /// The record was written by a store format this build does not read.
    UnsupportedRecordSchema(String),
    /// A member holds a word outside its closed vocabulary.
    UnknownVocabulary {
        value: String,
        expected: &'static str,
    },
    /// A member that must name an observation identity does not.
    MalformedObservationIdentity(ObservationIdError),
    /// A member that must name a content digest does not.
    MalformedDigest(DigestError),
    /// A digest is well-formed but belongs to another identity domain, so it
    /// cannot be the identity this member carries.
    UnexpectedDigestDomain {
        expected: DigestDomain,
        found: DigestDomain,
    },
    /// A member that must name a Ritual does not hold a valid authored name.
    MalformedRitualName(NameError),
    /// A member that must name the tracked document does not hold a portable
    /// project-relative path.
    MalformedTrackedPath(LogicalPathError),
    /// A provenance note holds text the store cannot preserve exactly.
    MalformedProvenanceNote(ProvenanceNoteError),
    /// A keyed record's embedded identity does not agree with the storage key
    /// that located it. A revision record stored under key `R1` must carry
    /// `revision == R1`; a registration stored under key `L1` must carry
    /// `lineage == L1`. Disagreement is a storage integrity failure.
    StorageKeyMismatch { expected: String, found: String },
    /// The bytes stored under a snapshot digest are not the bytes that digest
    /// names. Content-addressed storage that fails to verify is an integrity
    /// failure, never ordinary convergence.
    SnapshotDigestMismatch,
    /// A revision names a snapshot whose preserved bytes are absent. Execution
    /// may proceed with unbound lineage; it may not proceed without the
    /// definition.
    MissingSnapshotPayload,
    /// A revision identity already names different durable bytes. Revision
    /// records are immutable: copies merge idempotently, rewrites do not.
    ConflictingRevisionRecord,
    /// A record declares an identity the definition it names does not actually
    /// compute to. Every identity a revision record carries is derivable from
    /// the definition, so a copied record's claims are recomputed rather than
    /// believed.
    RecordedIdentityMismatch(String),
    /// A document is already tracked at this path.
    RitualAlreadyTracked(String),
    /// No tracked Ritual is registered at this path.
    RitualNotTracked(String),
    /// The head moved between reading it and writing against it. Concurrent
    /// authors produce sibling revisions; they never overwrite each other.
    ExpectedHeadMismatch {
        expected: DefinitionRevisionId,
        found: DefinitionRevisionId,
    },
    /// A revision was created against a parent identity the store never saw.
    UnknownParentRevision(DefinitionRevisionId),
    /// A pointer names a revision record that is not in the store.
    MissingRevisionRecord(DefinitionRevisionId),
    /// A revision participates in a parent-reference cycle. History must be
    /// acyclic: a revision cannot be its own ancestor.
    RevisionParentCycle(DefinitionRevisionId),
    /// The working text is byte-identical to the head revision. An authoring
    /// event for identical content is legal, but it must be deliberate.
    IdenticalContent,
    /// The working text is not a document, so it has no identity to record.
    UnidentifiableDocument(IdentityError),
}

impl fmt::Display for LoreErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StoreNotInitialized => {
                f.write_str("no definition-revision store has been initialized here")
            }
            Self::UnreadableStore(message) => write!(f, "could not read the store: {message}"),
            Self::UnwritableStore(message) => write!(f, "could not write the store: {message}"),
            Self::UnexpectedStoreEntry(name) => write!(
                f,
                "the store layout does not define an entry named '{name}'"
            ),
            Self::MalformedRecordBytes(reason) => {
                write!(f, "the durable record is malformed: {reason}")
            }
            Self::DuplicateRecordMember(name) => {
                write!(f, "the record declares the member '{name}' twice")
            }
            Self::UnknownRecordMember(name) => write!(
                f,
                "unknown record member '{name}'; the record surface is closed and does not ignore extras"
            ),
            Self::MissingRecordMember => f.write_str("required record member is missing"),
            Self::MisplacedRecordMember(name) => write!(
                f,
                "record member '{name}' is not defined for this record's shape"
            ),
            Self::UnexpectedMemberShape { expected, found } => {
                write!(f, "expected {expected}, found {found}")
            }
            Self::UnsupportedRecordSchema(schema) => write!(
                f,
                "record schema '{schema}' was written by a store format this build does not read"
            ),
            Self::UnknownVocabulary { value, expected } => {
                write!(f, "unknown value '{value}'; expected {expected}")
            }
            Self::MalformedObservationIdentity(error) => write!(f, "{error}"),
            Self::MalformedDigest(error) => write!(f, "{error}"),
            Self::UnexpectedDigestDomain { expected, found } => write!(
                f,
                "expected a digest in the '{expected}' domain, found one in '{found}'"
            ),
            Self::MalformedRitualName(error) => write!(f, "{error}"),
            Self::MalformedTrackedPath(error) => write!(f, "{error}"),
            Self::MalformedProvenanceNote(error) => write!(f, "{error}"),
            Self::StorageKeyMismatch { expected, found } => write!(
                f,
                "the record's embedded identity ({found}) does not match its storage key ({expected})"
            ),
            Self::SnapshotDigestMismatch => f.write_str(
                "the preserved snapshot bytes are not the bytes their content digest names",
            ),
            Self::MissingSnapshotPayload => {
                f.write_str("the revision's preserved definition text is missing from the store")
            }
            Self::ConflictingRevisionRecord => f.write_str(
                "a different record is already stored under this revision identity; revisions are immutable",
            ),
            Self::RecordedIdentityMismatch(member) => write!(
                f,
                "the record's '{member}' is not what the definition it names computes to; a revision record's identities are derived, never taken on trust"
            ),
            Self::RitualAlreadyTracked(path) => {
                write!(f, "a Ritual is already tracked at '{path}'")
            }
            Self::RitualNotTracked(path) => write!(f, "no Ritual is tracked at '{path}'"),
            Self::ExpectedHeadMismatch { expected, found } => write!(
                f,
                "the tracked head is {found}, not the expected {expected}; re-read the head and create a sibling revision"
            ),
            Self::UnknownParentRevision(revision) => {
                write!(f, "the store holds no revision {revision} to build on")
            }
            Self::MissingRevisionRecord(revision) => {
                write!(f, "the store holds no record for revision {revision}")
            }
            Self::RevisionParentCycle(revision) => write!(
                f,
                "revision {revision} participates in a parent-reference cycle; history must be acyclic"
            ),
            Self::IdenticalContent => f.write_str(
                "the working definition is byte-identical to the head revision; recording an authoring event for identical content must be explicit",
            ),
            Self::UnidentifiableDocument(error) => {
                write!(f, "the working definition has no identity to record: {error}")
            }
        }
    }
}

/// The outcome of any store operation.
pub type LoreResult<T> = std::result::Result<T, LoreError>;

/// A rejection of a store operation, located at the store path — and where
/// applicable the record member — that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct LoreError {
    location: String,
    kind: LoreErrorKind,
}

impl LoreError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: LoreErrorKind) -> Self {
        Self {
            location: location.into(),
            kind,
        }
    }

    /// The store-relative path, and where applicable the record member, that
    /// failed.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &LoreErrorKind {
        &self.kind
    }
}

impl fmt::Display for LoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for LoreError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::revision_records::ProvenanceNote;
    use giwri_core::{ContentDigest, LogicalPath};
    use giwri_definition::{DocumentIdentity, Name};
    use std::str::FromStr as _;

    /// A stable pair of revision identities to render into messages.
    fn revisions() -> (DefinitionRevisionId, DefinitionRevisionId) {
        let expected = DefinitionRevisionId::generate();
        let found = DefinitionRevisionId::generate();
        assert_ne!(expected, found, "generated identities must be distinct");
        (expected, found)
    }

    fn malformed_identity() -> ObservationIdError {
        DefinitionRevisionId::from_str("not-a-uuid").expect_err("rejects a non-UUID")
    }

    fn malformed_digest() -> DigestError {
        ContentDigest::from_str("not-a-digest").expect_err("rejects a non-digest")
    }

    fn malformed_name() -> NameError {
        Name::new("").expect_err("rejects an empty name")
    }

    fn malformed_path() -> LogicalPathError {
        LogicalPath::new("/absolute").expect_err("rejects an absolute path")
    }

    fn malformed_note() -> ProvenanceNoteError {
        ProvenanceNote::new("").expect_err("rejects an empty note")
    }

    fn unidentifiable() -> IdentityError {
        DocumentIdentity::compute("this is not a document").expect_err("rejects non-documents")
    }

    #[test]
    fn every_layout_and_record_kind_has_a_stable_message() {
        let cases = [
            (
                LoreErrorKind::StoreNotInitialized,
                "no definition-revision store has been initialized here".to_owned(),
            ),
            (
                LoreErrorKind::UnreadableStore("no such file".to_owned()),
                "could not read the store: no such file".to_owned(),
            ),
            (
                LoreErrorKind::UnwritableStore("read-only".to_owned()),
                "could not write the store: read-only".to_owned(),
            ),
            (
                LoreErrorKind::UnexpectedStoreEntry("notes.txt".to_owned()),
                "the store layout does not define an entry named 'notes.txt'".to_owned(),
            ),
            (
                LoreErrorKind::MalformedRecordBytes("expected '{'".to_owned()),
                "the durable record is malformed: expected '{'".to_owned(),
            ),
            (
                LoreErrorKind::DuplicateRecordMember("lineage".to_owned()),
                "the record declares the member 'lineage' twice".to_owned(),
            ),
            (
                LoreErrorKind::UnknownRecordMember("mood".to_owned()),
                "unknown record member 'mood'; the record surface is closed and does not ignore extras".to_owned(),
            ),
            (
                LoreErrorKind::MissingRecordMember,
                "required record member is missing".to_owned(),
            ),
            (
                LoreErrorKind::MisplacedRecordMember("recovered_origin".to_owned()),
                "record member 'recovered_origin' is not defined for this record's shape".to_owned(),
            ),
            (
                LoreErrorKind::UnexpectedMemberShape {
                    expected: "a string",
                    found: "an array",
                },
                "expected a string, found an array".to_owned(),
            ),
            (
                LoreErrorKind::UnsupportedRecordSchema("lore/v9".to_owned()),
                "record schema 'lore/v9' was written by a store format this build does not read"
                    .to_owned(),
            ),
            (
                LoreErrorKind::UnknownVocabulary {
                    value: "loose".to_owned(),
                    expected: "'bound' or 'unbound'",
                },
                "unknown value 'loose'; expected 'bound' or 'unbound'".to_owned(),
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    #[test]
    fn every_content_and_operation_kind_has_a_stable_message() {
        let (expected, found) = revisions();
        let cases = [
            (
                LoreErrorKind::MalformedObservationIdentity(malformed_identity()),
                malformed_identity().to_string(),
            ),
            (
                LoreErrorKind::MalformedDigest(malformed_digest()),
                malformed_digest().to_string(),
            ),
            (
                LoreErrorKind::UnexpectedDigestDomain {
                    expected: DigestDomain::DefinitionText,
                    found: DigestDomain::NormalizedDefinition,
                },
                "expected a digest in the 'definition-text' domain, found one in 'normalized-definition'".to_owned(),
            ),
            (
                LoreErrorKind::MalformedRitualName(malformed_name()),
                malformed_name().to_string(),
            ),
            (
                LoreErrorKind::MalformedTrackedPath(malformed_path()),
                malformed_path().to_string(),
            ),
            (
                LoreErrorKind::MalformedProvenanceNote(malformed_note()),
                malformed_note().to_string(),
            ),
            (
                LoreErrorKind::StorageKeyMismatch {
                    expected: "abc".to_owned(),
                    found: "xyz".to_owned(),
                },
                "the record's embedded identity (xyz) does not match its storage key (abc)"
                    .to_owned(),
            ),
            (
                LoreErrorKind::SnapshotDigestMismatch,
                "the preserved snapshot bytes are not the bytes their content digest names"
                    .to_owned(),
            ),
            (
                LoreErrorKind::MissingSnapshotPayload,
                "the revision's preserved definition text is missing from the store".to_owned(),
            ),
            (
                LoreErrorKind::ConflictingRevisionRecord,
                "a different record is already stored under this revision identity; revisions are immutable".to_owned(),
            ),
            (
                LoreErrorKind::RecordedIdentityMismatch("normalized_definition".to_owned()),
                "the record's 'normalized_definition' is not what the definition it names computes to; a revision record's identities are derived, never taken on trust".to_owned(),
            ),
            (
                LoreErrorKind::RitualAlreadyTracked("ci.toml".to_owned()),
                "a Ritual is already tracked at 'ci.toml'".to_owned(),
            ),
            (
                LoreErrorKind::RitualNotTracked("ci.toml".to_owned()),
                "no Ritual is tracked at 'ci.toml'".to_owned(),
            ),
            (
                LoreErrorKind::ExpectedHeadMismatch { expected, found },
                format!(
                    "the tracked head is {found}, not the expected {expected}; re-read the head and create a sibling revision"
                ),
            ),
            (
                LoreErrorKind::UnknownParentRevision(expected),
                format!("the store holds no revision {expected} to build on"),
            ),
            (
                LoreErrorKind::MissingRevisionRecord(expected),
                format!("the store holds no record for revision {expected}"),
            ),
            (
                LoreErrorKind::RevisionParentCycle(expected),
                format!(
                    "revision {expected} participates in a parent-reference cycle; history must be acyclic"
                ),
            ),
            (
                LoreErrorKind::IdenticalContent,
                "the working definition is byte-identical to the head revision; recording an authoring event for identical content must be explicit".to_owned(),
            ),
            (
                LoreErrorKind::UnidentifiableDocument(unidentifiable()),
                format!(
                    "the working definition has no identity to record: {}",
                    unidentifiable()
                ),
            ),
        ];

        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    #[test]
    fn errors_render_their_location_beside_their_kind() {
        let error = LoreError::new(
            "lore/rituals/head",
            LoreErrorKind::RitualNotTracked("ci.toml".to_owned()),
        );

        assert_eq!(error.location(), "lore/rituals/head");
        assert_eq!(
            error.kind(),
            &LoreErrorKind::RitualNotTracked("ci.toml".to_owned())
        );
        assert_eq!(
            error.to_string(),
            "lore/rituals/head: no Ritual is tracked at 'ci.toml'"
        );
        assert_eq!(error.clone(), error);
        assert!(format!("{error:?}").contains("RitualNotTracked"));
    }
}
