//! Located rejections the Ritual-history facade can report.
//!
//! The facade sits above two taxonomies that already exist and are already
//! exhaustive: [`giwri_store::StoreError`] answers "the disk could not do
//! that", and [`giwri_history::HistoryError`] answers "that history would be
//! false". Neither is flattened into a string here, and neither is restated:
//! [`LoreErrorKind::Storage`] and [`LoreErrorKind::History`] carry them whole
//! and delegate their stable machine codes, so one invariant has one code
//! whichever layer refused it.
//!
//! What remains in this enumeration is only what the *domain facade* itself
//! decides: whether a project binding exists, whether a working document has an
//! identity to compare, whether an author meant to record identical content,
//! what a named selection expectation resolved to, and — for the one-way
//! importer alone — whether the retired M1 layout could be read at all.
//!
//! The house style matches [`giwri_definition::DefinitionError`]: location and
//! kind are carried separately and rendered as `"{location}: {kind}"`.

use giwri_definition::IdentityError;
use giwri_definition::grammar::documents::PROJECT_MANIFEST;
use giwri_definition::grammar::project_config::ritual_binding::TABLE as RITUAL_BINDING;
use giwri_history::HistoryError;
use giwri_store::StoreError;
use std::fmt;

/// What was wrong at one location.
#[derive(Debug, Clone, PartialEq)]
pub enum LoreErrorKind {
    /// No history store has been created beneath the engine-private root yet.
    StoreNotInitialized,
    /// The working text is not a Ritual root document, so it has no identity to
    /// record or compare.
    UnidentifiableDocument(IdentityError),
    /// No project binding tracks this document, so there is no Grimoire to
    /// record against.
    RitualNotTracked(String),
    /// The project binding names no default Bloodline, so an operation that
    /// needs a maintained continuation has none to use.
    NoDefaultBloodline(String),
    /// The bound Bloodline exists but has recorded no selection at all, so
    /// there is no Scion to build on.
    BloodlineUnselected,
    /// A named selection expectation is not what this Bloodline selects.
    ExpectedScionMismatch {
        expected: String,
        found: Vec<String>,
    },
    /// The working definition is byte-identical to the revision the Bloodline
    /// selects, and recording that authoring event must be explicit.
    IdenticalContent,
    /// The retired M1 layout is not present beneath this engine-private root.
    LegacyStoreAbsent,
    /// The retired M1 layout could not be read.
    UnreadableLegacyStore(String),
    /// The retired M1 layout holds an entry it never defined.
    UnexpectedLegacyEntry(String),
    /// A retired M1 record's bytes are not one of that layout's records.
    MalformedLegacyRecord(String),
    /// A retired M1 record's embedded identity disagrees with the storage key
    /// that named it.
    LegacyStorageKeyMismatch { expected: String, found: String },
    /// A retired M1 preserved definition is absent.
    MissingLegacyDefinition,
    /// A retired M1 preserved definition is not the bytes its content digest
    /// names.
    LegacyDefinitionDigestMismatch,
    /// The rebuildable content index diverges from the immutable object
    /// layout. A metadata defect only: the content itself is verified
    /// separately, and this kind never claims anything about it.
    ContentIndexDefect(String),
    /// The storage substrate refused, or could not answer.
    Storage(StoreError),
    /// The history domain refused: this record would make the history false.
    History(HistoryError),
}

impl LoreErrorKind {
    /// The stable machine name of this rejection.
    ///
    /// Wrapped rejections delegate rather than re-spelling a code, which is
    /// what keeps `cross_grimoire_parent` one code rather than two.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::StoreNotInitialized => "store_not_initialized",
            Self::UnidentifiableDocument(_) => "unidentifiable_document",
            Self::RitualNotTracked(_) => "ritual_not_tracked",
            Self::NoDefaultBloodline(_) => "no_default_bloodline",
            Self::BloodlineUnselected => "bloodline_unselected",
            Self::ExpectedScionMismatch { .. } => "expected_head_mismatch",
            Self::IdenticalContent => "identical_content",
            Self::LegacyStoreAbsent => "legacy_store_absent",
            Self::UnreadableLegacyStore(_) => "unreadable_legacy_store",
            Self::UnexpectedLegacyEntry(_) => "unexpected_legacy_entry",
            Self::MalformedLegacyRecord(_) => "malformed_legacy_record",
            Self::LegacyStorageKeyMismatch { .. } => "storage_key_mismatch",
            Self::MissingLegacyDefinition => "missing_snapshot_payload",
            Self::LegacyDefinitionDigestMismatch => "snapshot_digest_mismatch",
            Self::ContentIndexDefect(_) => "content_index_defect",
            Self::Storage(error) => error.kind().code(),
            Self::History(error) => error.code(),
        }
    }
}

impl fmt::Display for LoreErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StoreNotInitialized => {
                f.write_str("no Ritual history store has been initialized here")
            }
            Self::UnidentifiableDocument(error) => {
                write!(f, "the working definition has no identity to record: {error}")
            }
            Self::RitualNotTracked(path) => write!(
                f,
                "no project binding tracks '{path}'; a Grimoire is consumed through a \
                 [{RITUAL_BINDING}.<alias>] table in {PROJECT_MANIFEST}"
            ),
            Self::NoDefaultBloodline(alias) => write!(
                f,
                "the binding '{alias}' names no default_bloodline, and this operation maintains a continuation"
            ),
            Self::BloodlineUnselected => f.write_str(
                "this Bloodline has recorded no selection, so it nominates no Scion to build on",
            ),
            Self::ExpectedScionMismatch { expected, found } => write!(
                f,
                "this Bloodline selects {}, not the expected {expected}; re-read the Scion and record against it",
                render_list(found)
            ),
            Self::IdenticalContent => f.write_str(
                "the working definition is byte-identical to the Scion; recording an authoring event for identical content must be explicit",
            ),
            Self::LegacyStoreAbsent => {
                f.write_str("no retired M1 definition-revision layout is present here")
            }
            Self::UnreadableLegacyStore(message) => {
                write!(f, "could not read the retired M1 layout: {message}")
            }
            Self::UnexpectedLegacyEntry(name) => write!(
                f,
                "the retired M1 layout does not define an entry named '{name}'"
            ),
            Self::MalformedLegacyRecord(reason) => {
                write!(f, "the retired M1 record is malformed: {reason}")
            }
            Self::LegacyStorageKeyMismatch { expected, found } => write!(
                f,
                "the record's embedded identity ({found}) does not match its storage key ({expected})"
            ),
            Self::MissingLegacyDefinition => f.write_str(
                "the revision's preserved definition text is missing from the retired M1 layout",
            ),
            Self::LegacyDefinitionDigestMismatch => f.write_str(
                "the preserved definition bytes are not the bytes their content digest names",
            ),
            Self::ContentIndexDefect(defect) => write!(
                f,
                "the rebuildable content index diverges from immutable storage: {defect}"
            ),
            Self::Storage(error) => error.fmt(f),
            Self::History(error) => error.fmt(f),
        }
    }
}

/// Renders a claimant list so one rival and several read the same way.
fn render_list(values: &[String]) -> String {
    if values.is_empty() {
        return "nothing".to_owned();
    }
    values.join(", ")
}

/// A rejection, located at the thing that failed.
///
/// A wrapped [`StoreError`] or [`HistoryError`] already carries its own
/// location; this one names the facade operation's subject — the tracked path,
/// the binding alias, the engine-private root — so a caller can say which
/// request it refused as well as why.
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

    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &LoreErrorKind {
        &self.kind
    }

    /// The stable machine name of the rejection.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.kind.code()
    }
}

impl fmt::Display for LoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for LoreError {}

impl From<StoreError> for LoreError {
    fn from(error: StoreError) -> Self {
        Self::new(error.location().to_owned(), LoreErrorKind::Storage(error))
    }
}

impl From<HistoryError> for LoreError {
    fn from(error: HistoryError) -> Self {
        Self::new(error.location().to_owned(), LoreErrorKind::History(error))
    }
}

impl From<giwri_history::HistoryOperationError> for LoreError {
    fn from(error: giwri_history::HistoryOperationError) -> Self {
        match error {
            giwri_history::HistoryOperationError::Storage(error) => error.into(),
            giwri_history::HistoryOperationError::History(error) => error.into(),
        }
    }
}

/// The result of any facade operation that can be refused.
pub type LoreResult<T> = Result<T, LoreError>;

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_definition::DocumentIdentity;
    use giwri_history::{HistoryErrorKind, HistoryOperationError};
    use giwri_store::StoreErrorKind;

    fn unidentifiable() -> IdentityError {
        DocumentIdentity::compute("not a document").expect_err("that text has no identity")
    }

    /// Every facade rejection this crate decides for itself renders exactly.
    #[test]
    fn every_facade_kind_has_a_stable_message() {
        let cases = [
            (
                LoreErrorKind::StoreNotInitialized,
                "no Ritual history store has been initialized here".to_owned(),
            ),
            (
                LoreErrorKind::UnidentifiableDocument(unidentifiable()),
                format!(
                    "the working definition has no identity to record: {}",
                    unidentifiable()
                ),
            ),
            (
                LoreErrorKind::RitualNotTracked("ci.toml".to_owned()),
                concat!(
                    "no project binding tracks 'ci.toml'; a Grimoire is consumed through a ",
                    "[ritual.<alias>] table in giwri.toml"
                )
                .to_owned(),
            ),
            (
                LoreErrorKind::NoDefaultBloodline("ci".to_owned()),
                concat!(
                    "the binding 'ci' names no default_bloodline, and this operation maintains ",
                    "a continuation"
                )
                .to_owned(),
            ),
            (
                LoreErrorKind::BloodlineUnselected,
                "this Bloodline has recorded no selection, so it nominates no Scion to build on"
                    .to_owned(),
            ),
            (
                LoreErrorKind::ExpectedScionMismatch {
                    expected: "R1".to_owned(),
                    found: vec!["R2".to_owned(), "R3".to_owned()],
                },
                concat!(
                    "this Bloodline selects R2, R3, not the expected R1; re-read the Scion and ",
                    "record against it"
                )
                .to_owned(),
            ),
            (
                LoreErrorKind::IdenticalContent,
                concat!(
                    "the working definition is byte-identical to the Scion; recording an ",
                    "authoring event for identical content must be explicit"
                )
                .to_owned(),
            ),
            (
                LoreErrorKind::ContentIndexDefect(
                    "content index contains stale entry aa".to_owned(),
                ),
                concat!(
                    "the rebuildable content index diverges from immutable storage: ",
                    "content index contains stale entry aa"
                )
                .to_owned(),
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// A Bloodline that resolves to nothing still renders a sentence rather
    /// than an empty gap where the claimants would be.
    #[test]
    fn an_expectation_against_a_bloodline_that_selects_nothing_still_reads() {
        assert_eq!(
            LoreErrorKind::ExpectedScionMismatch {
                expected: "R1".to_owned(),
                found: Vec::new(),
            }
            .to_string(),
            "this Bloodline selects nothing, not the expected R1; re-read the Scion and record against it"
        );
    }

    /// The one-way importer's own rejections. They are separate from the
    /// facade's because they describe a layout nothing writes any more.
    #[test]
    fn every_retired_layout_kind_has_a_stable_message() {
        let cases = [
            (
                LoreErrorKind::LegacyStoreAbsent,
                "no retired M1 definition-revision layout is present here",
            ),
            (
                LoreErrorKind::UnreadableLegacyStore("no such file".to_owned()),
                "could not read the retired M1 layout: no such file",
            ),
            (
                LoreErrorKind::UnexpectedLegacyEntry("notes.txt".to_owned()),
                "the retired M1 layout does not define an entry named 'notes.txt'",
            ),
            (
                LoreErrorKind::MalformedLegacyRecord("expected '{'".to_owned()),
                "the retired M1 record is malformed: expected '{'",
            ),
            (
                LoreErrorKind::LegacyStorageKeyMismatch {
                    expected: "A".to_owned(),
                    found: "B".to_owned(),
                },
                "the record's embedded identity (B) does not match its storage key (A)",
            ),
            (
                LoreErrorKind::MissingLegacyDefinition,
                "the revision's preserved definition text is missing from the retired M1 layout",
            ),
            (
                LoreErrorKind::LegacyDefinitionDigestMismatch,
                "the preserved definition bytes are not the bytes their content digest names",
            ),
        ];
        for (kind, message) in cases {
            assert_eq!(kind.to_string(), message);
        }
    }

    /// A wrapped rejection is carried whole: it keeps the other taxonomy's own
    /// words and its own code, rather than being restated here.
    #[test]
    fn a_wrapped_rejection_keeps_the_taxonomy_that_owns_it() {
        let storage = StoreError::new("store/objects/ab", StoreErrorKind::MissingContent);
        let history = HistoryError::new("grimoire:x", HistoryErrorKind::CrossGrimoireParent);

        let from_storage = LoreError::from(storage.clone());
        assert_eq!(from_storage.location(), "store/objects/ab");
        assert_eq!(from_storage.code(), "missing_content");
        assert_eq!(
            from_storage.to_string(),
            format!("store/objects/ab: {storage}")
        );

        let from_history = LoreError::from(history.clone());
        assert_eq!(from_history.location(), "grimoire:x");
        assert_eq!(from_history.code(), "cross_grimoire_parent");
        assert_eq!(from_history.to_string(), format!("grimoire:x: {history}"));

        // A composed history operation carries both possibilities, and each
        // reaches the taxonomy it belongs to unchanged.
        assert_eq!(
            LoreError::from(HistoryOperationError::Storage(storage)).code(),
            "missing_content"
        );
        assert_eq!(
            LoreError::from(HistoryOperationError::History(history)).code(),
            "cross_grimoire_parent"
        );
    }

    #[test]
    fn errors_render_their_location_beside_their_kind() {
        let error = LoreError::new("ci.toml", LoreErrorKind::IdenticalContent);
        assert_eq!(error.location(), "ci.toml");
        assert_eq!(error.kind(), &LoreErrorKind::IdenticalContent);
        assert_eq!(error.code(), "identical_content");
        assert!(error.to_string().starts_with("ci.toml: "));
        assert_eq!(error.clone(), error);
        assert!(format!("{error:?}").contains("IdenticalContent"));
        // It is an ordinary error, so `?` and reporting machinery work on it.
        let boxed: Box<dyn std::error::Error> = Box::new(error);
        assert!(boxed.to_string().contains("byte-identical"));
    }
}
