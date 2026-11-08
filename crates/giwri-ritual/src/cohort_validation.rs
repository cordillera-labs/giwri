//! Exhaustive cohort outcome analysis over result equivalence classes.

use giwri_domain::CountThreshold;
use giwri_grammar::{CohortOutcome, FailFast, Name};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

/// A pair of outcomes simultaneously true for a feasible membership.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CohortOverlap {
    pub members: u64,
    pub first: Name,
    pub second: Name,
}

/// One representative distribution that no outcome handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CohortGap {
    pub members: u64,
    pub results: BTreeMap<Name, u64>,
    pub stopped: bool,
}

/// Exclusivity failures and coverage information for a cohort gate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CohortAnalysis {
    pub overlaps: BTreeSet<CohortOverlap>,
    pub gaps: Vec<CohortGap>,
    /// More gap examples existed than the report retained.
    pub gaps_truncated: bool,
    pub uncounted: BTreeSet<Name>,
    pub vacuous_at_zero: BTreeSet<Name>,
}

const MAX_GAPS: usize = 10_000;

/// Analyze each feasible membership against the complete member-result alphabet.
///
/// Results with identical membership in every count and stop set share one
/// representative; every distribution of those representatives is examined.
/// Stopped and empty outcomes have the same precedence as runtime selection.
#[must_use]
pub fn analyze_cohort_outcomes(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    members: RangeInclusive<u64>,
    alphabet: &BTreeSet<Name>,
    fail_fast: Option<&FailFast>,
) -> CohortAnalysis {
    let names: Vec<_> = outcomes.keys().collect();
    let rules: Vec<_> = outcomes.values().collect();
    let mut classes = BTreeMap::<Vec<bool>, Name>::new();
    let mut report = CohortAnalysis::default();
    for result in alphabet {
        let mut signature: Vec<_> = rules.iter().map(|rule| counts(rule, result)).collect();
        let stopped = fail_fast.is_some_and(|ff| ff.stop_on.contains(result));
        if !stopped && !signature.iter().any(|counted| *counted) {
            report.uncounted.insert(result.clone());
        }
        signature.push(stopped);
        classes.entry(signature).or_insert_with(|| result.clone());
    }
    let classes: Vec<_> = classes.into_iter().collect();
    if members.contains(&0) {
        for (name, rule) in outcomes {
            if count_holds(rule, 0, 0) == Some(true) {
                report.vacuous_at_zero.insert(name.clone());
            }
        }
    }
    let mut visit = |n, distribution: &[u64]| {
        let stopped_count = classes
            .iter()
            .zip(distribution)
            .filter(|((signature, _), _)| signature[rules.len()])
            .map(|(_, count)| count)
            .sum();
        let stopped = fail_fast.is_some_and(|ff| {
            ff.tolerate
                .as_ref()
                .map_or_else(
                    || CountThreshold::count(0),
                    giwri_grammar::CohortThreshold::effective,
                )
                .exceeded(stopped_count, n)
        });
        let matches: Vec<usize> = if stopped {
            rules
                .iter()
                .position(|rule| matches!(rule, CohortOutcome::Stopped))
                .into_iter()
                .collect()
        } else if n == 0
            && rules
                .iter()
                .any(|rule| matches!(rule, CohortOutcome::Empty))
        {
            rules
                .iter()
                .position(|rule| matches!(rule, CohortOutcome::Empty))
                .into_iter()
                .collect()
        } else {
            rules
                .iter()
                .enumerate()
                .filter_map(|(index, rule)| {
                    let count = classes
                        .iter()
                        .zip(distribution)
                        .filter(|((signature, _), _)| signature[index])
                        .map(|(_, count)| count)
                        .sum();
                    (count_holds(rule, count, n) == Some(true)).then_some(index)
                })
                .collect()
        };
        if matches.is_empty() {
            if report.gaps.len() < MAX_GAPS {
                let results = classes
                    .iter()
                    .zip(distribution)
                    .filter(|(_, count)| **count > 0)
                    .map(|((_, result), count)| (result.clone(), *count))
                    .collect();
                report.gaps.push(CohortGap {
                    members: n,
                    results,
                    stopped,
                });
            } else {
                report.gaps_truncated = true;
            }
        }
        for (i, first) in matches.iter().enumerate() {
            for second in matches.iter().skip(i + 1) {
                report.overlaps.insert(CohortOverlap {
                    members: n,
                    first: names[*first].clone(),
                    second: names[*second].clone(),
                });
            }
        }
    };
    for n in members {
        let mut distribution = vec![0; classes.len()];
        compositions(n, 0, &mut distribution, &mut |counts| visit(n, counts));
    }
    report
}

fn counts(rule: &CohortOutcome, result: &Name) -> bool {
    match rule {
        CohortOutcome::AtLeast { of, .. } | CohortOutcome::FewerThan { of, .. } => {
            of.contains(result)
        }
        CohortOutcome::All(name) | CohortOutcome::Any(name) => name == result,
        CohortOutcome::Empty | CohortOutcome::Stopped => false,
    }
}

fn count_holds(rule: &CohortOutcome, count: u64, n: u64) -> Option<bool> {
    match rule {
        CohortOutcome::AtLeast { threshold, .. } => Some(threshold.effective().at_least(count, n)),
        CohortOutcome::FewerThan { threshold, .. } => {
            Some(threshold.effective().fewer_than(count, n))
        }
        CohortOutcome::All(_) => Some(count == n),
        CohortOutcome::Any(_) => Some(count > 0),
        CohortOutcome::Empty | CohortOutcome::Stopped => None,
    }
}

fn compositions(remaining: u64, index: usize, counts: &mut [u64], visit: &mut impl FnMut(&[u64])) {
    if index == counts.len() {
        if remaining == 0 {
            visit(counts);
        }
        return;
    }
    if index + 1 == counts.len() {
        counts[index] = remaining;
        visit(counts);
        return;
    }
    for value in 0..=remaining {
        counts[index] = value;
        compositions(remaining - value, index + 1, counts, visit);
    }
}
