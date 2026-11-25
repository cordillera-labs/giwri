//! Order-independent selection over a settled cohort.

use crate::CountThreshold;

/// One declared cohort outcome. `of` names the member results it counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortForm<'a> {
    AtLeast {
        threshold: CountThreshold,
        of: &'a [&'a str],
    },
    FewerThan {
        threshold: CountThreshold,
        of: &'a [&'a str],
    },
    Empty,
    Stopped,
}

/// Selection refers to the index in the supplied outcome list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortSelection {
    Matched(usize),
    Unmatched,
    /// Invalid definitions can have multiple count forms matching the same results.
    Overlapping(Vec<usize>),
}

/// Selects an outcome from the complete final member results.
///
/// The caller must wait for every member's final record before calling this,
/// including after a stop. The member list therefore defines full membership.
/// `stopped` takes precedence over every other form; `Empty` takes precedence
/// over count forms when membership is zero. The validator must reject
/// overlapping declarations before runtime.
///
/// # Panics
///
/// Panics if a cohort has more than `u64::MAX` members on a target whose
/// address space permits such a slice.
#[must_use]
// clone-accepted: preserve the historical scalar-member evaluator separately from 0.6 set-valued cohorts so the existing record interpretation stays intact.
pub fn select_cohort_outcome(
    outcomes: &[CohortForm<'_>],
    results: &[&str],
    stopped: bool,
) -> CohortSelection {
    if stopped {
        return outcomes
            .iter()
            .position(|form| *form == CohortForm::Stopped)
            .map_or(CohortSelection::Unmatched, CohortSelection::Matched);
    }
    if results.is_empty()
        && let Some(index) = outcomes.iter().position(|form| *form == CohortForm::Empty)
    {
        return CohortSelection::Matched(index);
    }
    let membership = u64::try_from(results.len()).expect("cohort membership fits in u64");
    let matches: Vec<_> = outcomes
        .iter()
        .enumerate()
        .filter_map(|(index, form)| {
            let (threshold, of, at_least) = match form {
                CohortForm::AtLeast { threshold, of } => (threshold, *of, true),
                CohortForm::FewerThan { threshold, of } => (threshold, *of, false),
                CohortForm::Empty | CohortForm::Stopped => return None,
            };
            let count = u64::try_from(results.iter().filter(|result| of.contains(result)).count())
                .expect("member count fits in u64");
            (threshold.at_least(count, membership) == at_least).then_some(index)
        })
        .collect();
    match matches.as_slice() {
        [] => CohortSelection::Unmatched,
        [index] => CohortSelection::Matched(*index),
        _ => CohortSelection::Overlapping(matches),
    }
}

/// Select a cohort outcome from set-valued member results in the 0.6 model.
///
/// Each complete member contributes at most one vote to each criterion,
/// irrespective of how many of the named labels that member satisfies.
/// Failed or cancelled members contribute their own terminal disposition label,
/// and remain in the full population denominator. The caller must provide
/// every final member occurrence before invoking this function.
///
/// This preserves the legacy scalar selector without reinterpreting old
/// outcomes or counting individual labels as additional members.
///
/// # Panics
///
/// Panics only if the platform can hold more than `u64::MAX` members.
#[must_use]
// clone-accepted: set-valued cohorts count each member once by label intersection; a distinct entrypoint avoids changing scalar-member semantics during migration.
pub fn select_cohort_outcome_members(
    outcomes: &[CohortForm<'_>],
    members: &[&[&str]],
    stopped: bool,
) -> CohortSelection {
    if stopped {
        return outcomes
            .iter()
            .position(|form| *form == CohortForm::Stopped)
            .map_or(CohortSelection::Unmatched, CohortSelection::Matched);
    }
    if members.is_empty()
        && let Some(index) = outcomes.iter().position(|form| *form == CohortForm::Empty)
    {
        return CohortSelection::Matched(index);
    }
    let membership = u64::try_from(members.len()).expect("cohort membership fits in u64");
    let matches: Vec<_> = outcomes
        .iter()
        .enumerate()
        .filter_map(|(index, form)| {
            let (threshold, of, at_least) = match form {
                CohortForm::AtLeast { threshold, of } => (threshold, *of, true),
                CohortForm::FewerThan { threshold, of } => (threshold, *of, false),
                CohortForm::Empty | CohortForm::Stopped => return None,
            };
            let count = u64::try_from(
                members
                    .iter()
                    .filter(|member| member.iter().any(|label| of.contains(label)))
                    .count(),
            )
            .expect("member count fits in u64");
            (threshold.at_least(count, membership) == at_least).then_some(index)
        })
        .collect();
    match matches.as_slice() {
        [] => CohortSelection::Unmatched,
        [index] => CohortSelection::Matched(*index),
        _ => CohortSelection::Overlapping(matches),
    }
}
