//! One rejection taxonomy for the history authority family.
//!
//! Every refusal this crate can make is one of these kinds, located at the
//! record — or the record member — that failed. Three bands live in the same
//! enumeration on purpose, because a caller that must fail closed should not
//! have to join three taxonomies to learn that it must:
//!
//! - **encoding** faults, raised when canonical record bytes are not the closed
//!   shape a history body may take;
//! - **closure** faults, raised by the one shared validation path when a record
//!   contradicts the history it is being absorbed into;
//! - **direct-authoring** faults, raised only by the local authoring checks that
//!   `history-authority-record-shape-sketch.md` §16.13 calls local invariants.
//!
//! The third band is deliberately separate in *authority* even though it shares
//! this enumeration. A same-name Bloodline or a stale observed frontier is a
//! write an ordinary local operation must refuse and a converged history must
//! nevertheless be able to hold. Absorption therefore never raises them.

use giwri_domain::{DigestDomain, RecordId, RecordKind};
use std::fmt;

/// Why one history operation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryErrorKind {
    /// The bytes are not the closed canonical shape a record body may take.
    MalformedRecordBytes(String),
    /// A member the record family requires is absent.
    MissingRecordMember,
    /// A member no reader of this family claims is present.
    UnknownRecordMember(String),
    /// One member name appears twice, which I-JSON forbids.
    DuplicateRecordMember(String),
    /// A member is present with a shape this family does not spell.
    UnexpectedMemberShape {
        expected: &'static str,
        found: &'static str,
    },
    /// A member has the right shape and a value the family cannot interpret.
    MalformedMemberValue(String),
    /// A wall-clock reading too extreme for a canonical JSON number.
    UnencodableTimestamp(i64),
    /// A record identity names a family outside the history authority set.
    NotAHistoryRecord(RecordKind),
    /// A record identity names a different record family than the field needs.
    RecordKindMismatch {
        expected: RecordKind,
        found: RecordKind,
    },
    /// A content digest was taken in a different identity domain.
    DigestDomainMismatch {
        expected: DigestDomain,
        found: DigestDomain,
    },
    /// An asserted parent set carries no parents.
    EmptyParentSet,
    /// An asserted parent set names one revision twice.
    DuplicateParent,
    /// An observed frontier is not the canonical sorted, duplicate-free array.
    FrontierNotCanonical,
    /// A human-facing name or label is not recordable text.
    MalformedName(String),
    /// A record names a record the closure has not absorbed.
    UnknownReferent(RecordId),
    /// One record identity is already absorbed with a different body.
    DivergentRecordBody(RecordId),
    /// A revision's asserted parent belongs to a different Grimoire.
    CrossGrimoireParent,
    /// A second affirmative Root was asserted for one Grimoire.
    MultipleGrimoireRoots,
    /// A tether targets a revision whose intrinsic ancestry is not `Unresolved`.
    TetherSubjectNotUnresolved,
    /// The composed effective ancestry would contain a cycle.
    AncestryCycle,
    /// An advance targets a revision outside its Bloodline's Grimoire.
    AdvanceTargetOutsideGrimoire,
    /// An advance targets a revision with no root-connected ancestry.
    AdvanceTargetUntethered,
    /// An observed frontier names an advance of a different Bloodline.
    ForeignFrontierAdvance,
    /// A selection is neither one of its observed frontier's targets nor a
    /// descendant of one.
    NonMonotonicAdvance,
    /// A fork names one Grimoire as both source and destination.
    DerivationWithinOneGrimoire,
    /// A fork's destination revision is not an affirmative Root.
    DerivationDestinationNotRoot,
    /// Local authoring refused a second Bloodline of one name in one Grimoire.
    DuplicateBloodlineName(String),
    /// Local authoring refused an advance whose observed frontier is not the
    /// Bloodline's complete current frontier.
    StaleObservedFrontier,
    /// The establishing revision is not the new Grimoire's own affirmative
    /// Root.
    EstablishmentRevisionNotOwnRoot,
    /// One Grimoire holds several Bloodlines of this name after convergence.
    AmbiguousBloodlineName(String),
    /// No Bloodline of this name exists in the Grimoire.
    UnknownBloodlineName(String),
    /// A Bloodline has rival Scion claimants and does not resolve to one
    /// revision until its succession is explicitly reconciled.
    DivergentBloodline,
}

impl HistoryErrorKind {
    /// The stable machine name of this rejection.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::MalformedRecordBytes(_) => "malformed_record_bytes",
            Self::MissingRecordMember => "missing_record_member",
            Self::UnknownRecordMember(_) => "unknown_record_member",
            Self::DuplicateRecordMember(_) => "duplicate_record_member",
            Self::UnexpectedMemberShape { .. } => "unexpected_member_shape",
            Self::MalformedMemberValue(_) => "malformed_member_value",
            Self::UnencodableTimestamp(_) => "unencodable_timestamp",
            Self::NotAHistoryRecord(_) => "not_a_history_record",
            Self::RecordKindMismatch { .. } => "record_kind_mismatch",
            Self::DigestDomainMismatch { .. } => "digest_domain_mismatch",
            Self::EmptyParentSet => "empty_parent_set",
            Self::DuplicateParent => "duplicate_parent",
            Self::FrontierNotCanonical => "frontier_not_canonical",
            Self::MalformedName(_) => "malformed_name",
            Self::UnknownReferent(_) => "unknown_referent",
            Self::DivergentRecordBody(_) => "divergent_record_body",
            Self::CrossGrimoireParent => "cross_grimoire_parent",
            Self::MultipleGrimoireRoots => "multiple_grimoire_roots",
            Self::TetherSubjectNotUnresolved => "tether_subject_not_unresolved",
            Self::AncestryCycle => "ancestry_cycle",
            Self::AdvanceTargetOutsideGrimoire => "advance_target_outside_grimoire",
            Self::AdvanceTargetUntethered => "advance_target_untethered",
            Self::ForeignFrontierAdvance => "foreign_frontier_advance",
            Self::NonMonotonicAdvance => "non_monotonic_advance",
            Self::DerivationWithinOneGrimoire => "derivation_within_one_grimoire",
            Self::DerivationDestinationNotRoot => "derivation_destination_not_root",
            Self::DuplicateBloodlineName(_) => "duplicate_bloodline_name",
            Self::StaleObservedFrontier => "stale_observed_frontier",
            Self::EstablishmentRevisionNotOwnRoot => "establishment_revision_not_own_root",
            Self::AmbiguousBloodlineName(_) => "ambiguous_bloodline_name",
            Self::UnknownBloodlineName(_) => "unknown_bloodline_name",
            Self::DivergentBloodline => "divergent_bloodline",
        }
    }
}

impl fmt::Display for HistoryErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedRecordBytes(reason) => {
                write!(f, "the record bytes are not a canonical history body: {reason}")
            }
            Self::MissingRecordMember => f.write_str("this record family requires this member"),
            Self::UnknownRecordMember(name) => {
                write!(f, "no reader of this record family claims the member '{name}'")
            }
            Self::DuplicateRecordMember(name) => {
                write!(f, "the record declares the member '{name}' twice")
            }
            Self::UnexpectedMemberShape { expected, found } => {
                write!(f, "this member must be {expected}, and is {found}")
            }
            Self::MalformedMemberValue(reason) => write!(f, "this member is not recordable: {reason}"),
            Self::UnencodableTimestamp(utc_ms) => write!(
                f,
                "the wall-clock reading {utc_ms} has no exact canonical JSON number"
            ),
            Self::NotAHistoryRecord(kind) => write!(
                f,
                "the record family {kind} is not part of the history authority set"
            ),
            Self::RecordKindMismatch { expected, found } => write!(
                f,
                "this field names a {expected} record and was given a {found} record"
            ),
            Self::DigestDomainMismatch { expected, found } => write!(
                f,
                "this field names a {expected} value and was given a {found} value"
            ),
            Self::EmptyParentSet => {
                f.write_str("asserted parentage must name at least one parent revision")
            }
            Self::DuplicateParent => f.write_str("asserted parentage names one revision twice"),
            Self::FrontierNotCanonical => f.write_str(
                "an observed frontier is persisted as a sorted, duplicate-free array of advance identities",
            ),
            Self::MalformedName(reason) => write!(f, "this name is not recordable: {reason}"),
            Self::UnknownReferent(id) => {
                write!(f, "this history does not hold the record {id}")
            }
            Self::DivergentRecordBody(id) => write!(
                f,
                "the record {id} is already absorbed with a different record body"
            ),
            Self::CrossGrimoireParent => {
                f.write_str("RitualRevision ancestry never crosses a Grimoire boundary")
            }
            Self::MultipleGrimoireRoots => {
                f.write_str("a Grimoire has exactly one affirmative Root revision")
            }
            Self::TetherSubjectNotUnresolved => f.write_str(
                "a tether may resolve only a revision recorded with ancestry Unresolved",
            ),
            Self::AncestryCycle => {
                f.write_str("the composed effective ancestry would descend from itself")
            }
            Self::AdvanceTargetOutsideGrimoire => {
                f.write_str("a Bloodline selects only revisions of its own Grimoire")
            }
            Self::AdvanceTargetUntethered => f.write_str(
                "a Bloodline selects only revisions with root-connected ancestry",
            ),
            Self::ForeignFrontierAdvance => {
                f.write_str("an observed frontier names advances of its own Bloodline")
            }
            Self::NonMonotonicAdvance => f.write_str(
                "a selection continues its observed frontier: the target is one of that frontier's targets or descends from one",
            ),
            Self::DerivationWithinOneGrimoire => {
                f.write_str("a fork derives one Grimoire from another, never from itself")
            }
            Self::DerivationDestinationNotRoot => {
                f.write_str("a fork's destination revision must be its Grimoire's affirmative Root")
            }
            Self::DuplicateBloodlineName(name) => write!(
                f,
                "this Grimoire already maintains a Bloodline named '{name}'"
            ),
            Self::StaleObservedFrontier => f.write_str(
                "this Bloodline's current frontier is not the frontier this selection observed",
            ),
            Self::EstablishmentRevisionNotOwnRoot => f.write_str(
                "a Grimoire is established only with its own affirmative Root revision",
            ),
            Self::AmbiguousBloodlineName(name) => write!(
                f,
                "several Bloodlines of this Grimoire are named '{name}'; name a BloodlineId instead"
            ),
            Self::UnknownBloodlineName(name) => {
                write!(f, "this Grimoire maintains no Bloodline named '{name}'")
            }
            Self::DivergentBloodline => f.write_str(
                "the bloodline has rival scions; its succession must be settled before invocation",
            ),
        }
    }
}

/// One located rejection.
///
/// The location names the record, or the member within it, that failed, so a
/// caller reports which historical fact it refused rather than only that it
/// refused something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryError {
    location: String,
    kind: HistoryErrorKind,
}

impl HistoryError {
    #[must_use]
    pub fn new(location: impl Into<String>, kind: HistoryErrorKind) -> Self {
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
    pub const fn kind(&self) -> &HistoryErrorKind {
        &self.kind
    }

    /// The stable machine name of the rejection.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.kind.code()
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for HistoryError {}

/// The result of any history operation that can be refused.
pub type HistoryResult<T> = Result<T, HistoryError>;

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::RecordId;

    /// Every kind this crate can raise, one instance each. The list is the
    /// enumeration's own inventory: a new kind that is not added here has no
    /// pinned machine code and no pinned sentence.
    fn every_kind() -> Vec<HistoryErrorKind> {
        vec![
            HistoryErrorKind::MalformedRecordBytes("expected '{'".to_owned()),
            HistoryErrorKind::MissingRecordMember,
            HistoryErrorKind::UnknownRecordMember("mood".to_owned()),
            HistoryErrorKind::DuplicateRecordMember("grimoire".to_owned()),
            HistoryErrorKind::UnexpectedMemberShape {
                expected: "a string",
                found: "an array",
            },
            HistoryErrorKind::MalformedMemberValue("unknown record kind keyword".to_owned()),
            HistoryErrorKind::UnencodableTimestamp(i64::MAX),
            HistoryErrorKind::NotAHistoryRecord(RecordKind::Waking),
            HistoryErrorKind::RecordKindMismatch {
                expected: RecordKind::Grimoire,
                found: RecordKind::Bloodline,
            },
            HistoryErrorKind::DigestDomainMismatch {
                expected: DigestDomain::DefinitionText,
                found: DigestDomain::Tree,
            },
            HistoryErrorKind::EmptyParentSet,
            HistoryErrorKind::DuplicateParent,
            HistoryErrorKind::FrontierNotCanonical,
            HistoryErrorKind::MalformedName("must not be empty".to_owned()),
            HistoryErrorKind::UnknownReferent(RecordId::generate(RecordKind::Grimoire)),
            HistoryErrorKind::DivergentRecordBody(RecordId::generate(RecordKind::Bloodline)),
            HistoryErrorKind::CrossGrimoireParent,
            HistoryErrorKind::MultipleGrimoireRoots,
            HistoryErrorKind::TetherSubjectNotUnresolved,
            HistoryErrorKind::AncestryCycle,
            HistoryErrorKind::AdvanceTargetOutsideGrimoire,
            HistoryErrorKind::AdvanceTargetUntethered,
            HistoryErrorKind::ForeignFrontierAdvance,
            HistoryErrorKind::NonMonotonicAdvance,
            HistoryErrorKind::DerivationWithinOneGrimoire,
            HistoryErrorKind::DerivationDestinationNotRoot,
            HistoryErrorKind::DuplicateBloodlineName("stable".to_owned()),
            HistoryErrorKind::StaleObservedFrontier,
            HistoryErrorKind::EstablishmentRevisionNotOwnRoot,
            HistoryErrorKind::AmbiguousBloodlineName("stable".to_owned()),
            HistoryErrorKind::UnknownBloodlineName("stable".to_owned()),
            HistoryErrorKind::DivergentBloodline,
        ]
    }

    #[test]
    fn every_rejection_has_its_own_machine_code_and_a_sentence_that_explains_it() {
        let kinds = every_kind();
        let mut codes: Vec<&'static str> = kinds.iter().map(HistoryErrorKind::code).collect();

        let before = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), before, "no two rejections may share a code");

        for kind in &kinds {
            let sentence = kind.to_string();
            let code = kind.code();
            assert!(!sentence.is_empty(), "{code} has no sentence");
            assert!(
                sentence.chars().next().is_some_and(char::is_lowercase)
                    || sentence.starts_with("RitualRevision"),
                "{code} reads as a clause: {sentence}"
            );
        }
    }

    #[test]
    fn a_rejection_names_the_record_member_that_failed() {
        let error = HistoryError::new(
            "ritual_revision body:grimoire",
            HistoryErrorKind::MissingRecordMember,
        );

        assert_eq!(error.location(), "ritual_revision body:grimoire");
        assert_eq!(error.kind(), &HistoryErrorKind::MissingRecordMember);
        assert_eq!(error.code(), "missing_record_member");
        assert_eq!(
            error.to_string(),
            "ritual_revision body:grimoire: this record family requires this member"
        );
        assert_eq!(error, error.clone());
        assert!(format!("{error:?}").contains("HistoryError"));

        let as_error: &dyn std::error::Error = &error;
        assert!(as_error.to_string().contains("requires this member"));
    }

    #[test]
    fn each_rejection_renders_the_detail_it_carries() {
        let rendered: Vec<String> = every_kind().iter().map(ToString::to_string).collect();

        assert!(rendered[0].contains("expected '{'"));
        assert!(rendered[2].contains("'mood'"));
        assert!(rendered[3].contains("'grimoire'"));
        assert!(rendered[4].contains("must be a string, and is an array"));
        assert!(rendered[5].contains("unknown record kind keyword"));
        assert!(rendered[6].contains(&i64::MAX.to_string()));
        assert!(rendered[7].contains("waking"));
        assert!(rendered[8].contains("grimoire") && rendered[8].contains("bloodline"));
        assert!(rendered[9].contains("definition-text") && rendered[9].contains("tree"));
        assert!(rendered[13].contains("must not be empty"));
        assert!(rendered[14].contains("grimoire:"));
        assert!(rendered[15].contains("bloodline:"));
        assert!(rendered[26].contains("'stable'"));
        assert!(rendered[29].contains("'stable'"));
        assert!(rendered[30].contains("'stable'"));
    }
}
