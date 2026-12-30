//! `[ritual.acknowledge.<node>]`: the §7.3 reports of one node that the
//! Ritual's author accepts.
//!
//! An accepted Ritual still carries reports: an unhandled failure, an
//! exhaustion nothing claims, a timing-dependent read. Whether one matters
//! is particular to the Ritual, so its author says which do not, naming
//! each by its report code and by the subject the report names: the node
//! (a Summon, group, Gather or expansion site, by its producer name), and
//! within it the disposition, outcome label, member result, or the
//! reference a timing-dependent input reads. The acknowledgement is a statement about the whole Ritual, not
//! about the node, so it sits beside the constructs rather than in them: a
//! node still names none of its consumers. It changes no admission; it only
//! marks reports, and validation refuses one that names no report.
//!
//! ```toml
//! [ritual.acknowledge.greet]
//! unhandled_failure = ["contract_failed", "execution_failed"]
//! [ritual.acknowledge.prep]
//! unhandled_exhaustion = true
//! [ritual.acknowledge.escalate]
//! timing_dependent_input = ["unit_tests.report"]
//! ```

use crate::Name;
use crate::error::DefinitionErrorKind;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::acknowledge as authored;
use std::collections::{BTreeMap, BTreeSet};

/// Every report an accepted consumer-declared Ritual can carry, by stable
/// name. The variants are in the order of their codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReportKind {
    CohortCoverageGap,
    CohortCoverageUnexamined,
    CohortUncountedResult,
    ContinuationOnlyOnFinalVisit,
    SideBranchPerVisit,
    TimingDependentInput,
    UnhandledExhaustion,
    UnhandledFailure,
    UnhandledOutcome,
    UnstatedAmbiguousRetry,
}

/// What, within its node, one report is about.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReportQualifier {
    /// The node's one report of its kind.
    Whole,
    /// A disposition, an outcome label, a member result as the report
    /// spells it (`approve+changes`), or the reference a timing-dependent
    /// input reads (`unit_tests.report`).
    Named(String),
}

/// What one acknowledgement accepts within its node.
pub type Acknowledged = BTreeMap<ReportKind, BTreeSet<ReportQualifier>>;

/// Every acknowledgement of a Ritual, by node.
pub type Acknowledgements = BTreeMap<Name, Acknowledged>;

impl ReportKind {
    /// Every kind, in order.
    pub const ALL: [Self; 10] = [
        Self::CohortCoverageGap,
        Self::CohortCoverageUnexamined,
        Self::CohortUncountedResult,
        Self::ContinuationOnlyOnFinalVisit,
        Self::SideBranchPerVisit,
        Self::TimingDependentInput,
        Self::UnhandledExhaustion,
        Self::UnhandledFailure,
        Self::UnhandledOutcome,
        Self::UnstatedAmbiguousRetry,
    ];

    /// The stable code.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::CohortCoverageGap => authored::COHORT_COVERAGE_GAP,
            Self::CohortCoverageUnexamined => authored::COHORT_COVERAGE_UNEXAMINED,
            Self::CohortUncountedResult => authored::COHORT_UNCOUNTED_RESULT,
            Self::ContinuationOnlyOnFinalVisit => authored::CONTINUATION_ONLY_ON_FINAL_VISIT,
            Self::SideBranchPerVisit => authored::SIDE_BRANCH_PER_VISIT,
            Self::TimingDependentInput => authored::TIMING_DEPENDENT_INPUT,
            Self::UnhandledExhaustion => authored::UNHANDLED_EXHAUSTION,
            Self::UnhandledFailure => authored::UNHANDLED_FAILURE,
            Self::UnhandledOutcome => authored::UNHANDLED_OUTCOME,
            Self::UnstatedAmbiguousRetry => authored::UNSTATED_AMBIGUOUS_RETRY,
        }
    }

    /// The kind a code names.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }
}

/// Reads `[ritual.acknowledge]`.
pub(crate) fn parse_acknowledgements(value: &ValueReader<'_>) -> Result<Acknowledgements> {
    let mut acknowledgements = BTreeMap::new();
    for (node, entry) in value.table()?.entries() {
        let node = Name::new(node)
            .map_err(|error| entry.error(DefinitionErrorKind::InvalidName(error)))?;
        let reports = entry.table()?.entries();
        if reports.is_empty() {
            return Err(invalid(&entry, "it acknowledges no report"));
        }
        let mut acknowledged = BTreeMap::new();
        for (code, entry) in reports {
            let kind = ReportKind::of_keyword(code)
                .ok_or_else(|| entry.error(DefinitionErrorKind::UnknownKey(code.to_owned())))?;
            acknowledged.insert(kind, qualifiers(kind, &entry)?);
        }
        acknowledgements.insert(node, acknowledged);
    }
    Ok(acknowledgements)
}

/// One kind's qualifiers: `true` for a kind a node has at most one of, or
/// the distinct names its reports are about.
fn qualifiers(kind: ReportKind, entry: &ValueReader<'_>) -> Result<BTreeSet<ReportQualifier>> {
    if !matches!(
        kind,
        ReportKind::CohortUncountedResult
            | ReportKind::TimingDependentInput
            | ReportKind::UnhandledFailure
            | ReportKind::UnhandledOutcome
    ) {
        return if entry.value().as_bool() == Some(true) {
            Ok(BTreeSet::from([ReportQualifier::Whole]))
        } else {
            Err(invalid(
                entry,
                "a node has one such report; acknowledge it with `true`",
            ))
        };
    }
    let mut qualifiers = BTreeSet::new();
    for entry in entry.non_empty_array()? {
        if !qualifiers.insert(ReportQualifier::Named(entry.string()?.to_owned())) {
            return Err(invalid(&entry, "this report is already acknowledged"));
        }
    }
    Ok(qualifiers)
}

fn invalid(value: &ValueReader<'_>, message: &str) -> crate::DefinitionError {
    value.error(DefinitionErrorKind::InvalidAcknowledgement(
        message.to_owned(),
    ))
}

#[cfg(test)]
mod tests;
