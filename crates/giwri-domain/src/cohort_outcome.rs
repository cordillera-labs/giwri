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
    /// The cohort has no members.
    Vacuous,
    Stopped,
}

/// Every outcome that holds over the complete final member results, by
/// index in the supplied list, ascending.
///
/// Each member result lists the names a criterion can match: a resolved
/// member's labels and `resolved`, or another member's one disposition. A
/// member counts at most once per form. The caller must wait for every
/// member's final record before calling this, including after a stop, so the
/// slice defines full membership. After a stop only [`CohortForm::Stopped`]
/// holds: cancelled members have no result to count. Otherwise every count
/// form that holds does, with [`CohortForm::Vacuous`] beside them at n = 0.
/// An empty selection is a valid result.
///
/// # Panics
///
/// Panics if a cohort has more than `u64::MAX` members on a target whose
/// address space permits such a slice.
#[must_use]
pub fn select_cohort_outcomes(
    outcomes: &[CohortForm<'_>],
    results: &[&[&str]],
    stopped: bool,
) -> Vec<usize> {
    let membership = u64::try_from(results.len()).expect("cohort membership fits in u64");
    outcomes
        .iter()
        .enumerate()
        .filter(|(_, form)| {
            let (threshold, of, at_least) = match form {
                CohortForm::Stopped => return stopped,
                _ if stopped => return false,
                CohortForm::Vacuous => return membership == 0,
                CohortForm::AtLeast { threshold, of } => (threshold, *of, true),
                CohortForm::FewerThan { threshold, of } => (threshold, *of, false),
            };
            let count = u64::try_from(
                results
                    .iter()
                    .filter(|result| result.iter().any(|name| of.contains(name)))
                    .count(),
            )
            .expect("member count fits in u64");
            threshold.at_least(count, membership) == at_least
        })
        .map(|(index, _)| index)
        .collect()
}
