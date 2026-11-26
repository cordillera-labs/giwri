//! Cohort outcome analysis over member-result classes.

use giwri_domain::CountThreshold;
use giwri_grammar::{CohortOutcome, FailFast, Name};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

/// The labels one member can contribute to a cohort: several authored outcomes
/// at once, or the one engine disposition it ended with.
pub type MemberResult = BTreeSet<Name>;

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
    pub results: BTreeMap<MemberResult, u64>,
    pub stopped: bool,
}

/// Exclusivity failures and coverage information for a cohort gate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CohortAnalysis {
    pub overlaps: BTreeSet<CohortOverlap>,
    pub gaps: Vec<CohortGap>,
    /// The gap report is incomplete. It is a coverage report, never a refusal;
    /// `overlaps` is always exact.
    pub gaps_truncated: bool,
    /// Every feasible membership satisfies some outcome.
    pub exhaustive: bool,
    pub uncounted: BTreeSet<MemberResult>,
    pub vacuous_at_zero: BTreeSet<Name>,
}

const MAX_GAPS: usize = 10_000;
const MAX_GAP_DISTRIBUTIONS: usize = 100_000;

/// Analyze each feasible membership against the member-result alphabet.
///
/// Each member is counted once by a form that names any of its labels, however
/// many it names. Stopped and empty outcomes have the same precedence as
/// runtime selection, so neither can overlap a count form.
#[must_use]
pub fn analyze_cohort_outcomes(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    members: RangeInclusive<u64>,
    alphabet: &BTreeSet<MemberResult>,
    fail_fast: Option<&FailFast>,
) -> CohortAnalysis {
    let mut report = CohortAnalysis::default();
    let mut classes = BTreeMap::<Vec<bool>, MemberResult>::new();
    for result in alphabet {
        let mut signature: Vec<_> = outcomes.values().map(|rule| counts(rule, result)).collect();
        signature.push(stops(fail_fast, result));
        if !signature.iter().any(|counted| *counted) {
            report.uncounted.insert(result.clone());
        }
        classes.entry(signature).or_insert_with(|| result.clone());
    }
    if members.contains(&0) {
        for (name, rule) in outcomes {
            if count_holds(rule, 0, 0) == Some(true) {
                report.vacuous_at_zero.insert(name.clone());
            }
        }
    }
    let rules: Vec<_> = outcomes.iter().collect();
    let empty_declared = outcomes
        .values()
        .any(|rule| matches!(rule, CohortOutcome::Empty));
    for (index, (first, first_rule)) in rules.iter().enumerate() {
        for (second, second_rule) in &rules[index + 1..] {
            let pair = PairClasses::new(first_rule, second_rule, alphabet, fail_fast);
            let overlapping = members
                .clone()
                .filter(|&n| !(n == 0 && empty_declared) && pair.can_both_hold(n, fail_fast));
            report
                .overlaps
                .extend(overlapping.map(|members| CohortOverlap {
                    members,
                    first: (*first).clone(),
                    second: (*second).clone(),
                }));
        }
    }
    collect_gaps(
        outcomes,
        members,
        &classes.into_iter().collect::<Vec<_>>(),
        fail_fast,
        &mut report,
    );
    report.exhaustive = (report.gaps.is_empty() && !report.gaps_truncated)
        || (complementary(outcomes) && (fail_fast.is_none() || declares_stopped(outcomes)));
    report
}

fn declares_stopped(outcomes: &BTreeMap<Name, CohortOutcome>) -> bool {
    outcomes
        .values()
        .any(|rule| matches!(rule, CohortOutcome::Stopped))
}

/// Whether two count forms are exact complements: one always holds where a
/// count form is evaluated at all.
fn complementary(outcomes: &BTreeMap<Name, CohortOutcome>) -> bool {
    let least = |rule: &CohortOutcome| match rule {
        CohortOutcome::AtLeast { threshold, of } => Some((threshold.effective(), of.clone())),
        CohortOutcome::All(name) => {
            CountThreshold::percentage("100%").map(|all| (all, BTreeSet::from([name.clone()])))
        }
        CohortOutcome::Any(name) => {
            Some((CountThreshold::count(1), BTreeSet::from([name.clone()])))
        }
        _ => None,
    };
    let below: Vec<_> = outcomes
        .values()
        .filter_map(|rule| match rule {
            CohortOutcome::FewerThan { threshold, of } => Some((threshold.effective(), of.clone())),
            _ => None,
        })
        .collect();
    outcomes
        .values()
        .filter_map(least)
        .any(|form| below.contains(&form))
}

fn stops(fail_fast: Option<&FailFast>, result: &MemberResult) -> bool {
    fail_fast.is_some_and(|rule| !rule.stop_on.is_disjoint(result))
}

fn stop_fires(fail_fast: Option<&FailFast>, count: u64, n: u64) -> bool {
    fail_fast.is_some_and(|rule| {
        rule.tolerate
            .as_ref()
            .map_or_else(
                || CountThreshold::count(0),
                giwri_grammar::CohortThreshold::effective,
            )
            .exceeded(count, n)
    })
}

/// Member classes as one pair of count forms tells them apart.
struct PairClasses<'a> {
    first: &'a CohortOutcome,
    second: &'a CohortOutcome,
    /// Indexed by `[counted by first][counted by second]`: whether the class
    /// exists without, and only with, a result that counts toward the stop.
    free: [[bool; 2]; 2],
    stopping: [[bool; 2]; 2],
}

impl<'a> PairClasses<'a> {
    fn new(
        first: &'a CohortOutcome,
        second: &'a CohortOutcome,
        alphabet: &BTreeSet<MemberResult>,
        fail_fast: Option<&FailFast>,
    ) -> Self {
        let mut free = [[false; 2]; 2];
        let mut stopping = [[false; 2]; 2];
        for result in alphabet {
            let class = if stops(fail_fast, result) {
                &mut stopping
            } else {
                &mut free
            };
            class[usize::from(counts(first, result))][usize::from(counts(second, result))] = true;
        }
        Self {
            first,
            second,
            free,
            stopping,
        }
    }

    /// Whether some membership of size `n` makes both forms hold without
    /// firing the stop.
    ///
    /// Count forms are intervals of their count, so once the number of members
    /// counted by both is fixed, the rest is a bounded sum: take the least of
    /// each remaining class, then fill up to `n`, spending stop results last.
    fn can_both_hold(&self, n: u64, fail_fast: Option<&FailFast>) -> bool {
        let (Some(first), Some(second)) = (interval(self.first, n), interval(self.second, n))
        else {
            return false;
        };
        let exists = |a: usize, b: usize| self.free[a][b] || self.stopping[a][b];
        let costs = |a: usize, b: usize| !self.free[a][b];
        // Members counted by both forms, when no member is counted by one alone.
        let least = u64::max(
            if exists(1, 0) { 0 } else { first.0 },
            if exists(0, 1) { 0 } else { second.0 },
        );
        let most = if exists(1, 1) {
            first.1.min(second.1)
        } else {
            0
        };
        (least..=most).any(|both| {
            // Members counted only by the first, only by the second, by neither.
            let bounds = [
                (
                    first.0.saturating_sub(both),
                    first.1.checked_sub(both),
                    1,
                    0,
                ),
                (
                    second.0.saturating_sub(both),
                    second.1.checked_sub(both),
                    0,
                    1,
                ),
                (0, Some(n), 0, 0),
            ];
            let mut left = n - both;
            let mut stopped = if costs(1, 1) { both } else { 0 };
            let mut spare = Vec::new();
            for (least, most, a, b) in bounds {
                let Some(most) = most else { return false };
                let most = if exists(a, b) { most } else { 0 };
                if least > most || least > left {
                    return false;
                }
                left -= least;
                if costs(a, b) {
                    stopped += least;
                }
                spare.push((costs(a, b), most - least));
            }
            spare.sort_unstable();
            for (stopping, room) in spare {
                let taken = room.min(left);
                left -= taken;
                if stopping {
                    stopped += taken;
                }
            }
            left == 0 && !stop_fires(fail_fast, stopped, n)
        })
    }
}

/// The inclusive range of counts for which a count form holds at size `n`.
fn interval(rule: &CohortOutcome, n: u64) -> Option<(u64, u64)> {
    // Every form is monotone in its count, so one boundary decides it.
    let holds = |count: u64| count_holds(rule, count, n);
    let boundary = |changed: &dyn Fn(u64) -> bool| {
        let (mut low, mut high) = (0, n + 1);
        while low < high {
            let middle = low + (high - low) / 2;
            if changed(middle) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        low
    };
    let (least, end) = if holds(n)? {
        (boundary(&|count| holds(count) == Some(true)), n + 1)
    } else {
        (0, boundary(&|count| holds(count) != Some(true)))
    };
    (least < end).then(|| (least, end - 1))
}

fn counts(rule: &CohortOutcome, result: &MemberResult) -> bool {
    match rule {
        CohortOutcome::AtLeast { of, .. } | CohortOutcome::FewerThan { of, .. } => {
            !of.is_disjoint(result)
        }
        CohortOutcome::All(name) | CohortOutcome::Any(name) => result.contains(name),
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

/// How many members ended with each result.
pub(crate) type MemberTally<'a> = [(&'a MemberResult, u64)];

fn tally(results: &MemberTally<'_>, matches: impl Fn(&MemberResult) -> bool) -> u64 {
    results
        .iter()
        .filter(|(result, _)| matches(result))
        .map(|(_, members)| members)
        .sum()
}

/// The outcomes a complete set of member results satisfies, by position in
/// `outcomes`. Validated cohorts satisfy at most one; none is unmatched.
pub(crate) fn satisfied_outcomes(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    results: &MemberTally<'_>,
    fail_fast: Option<&FailFast>,
) -> Vec<usize> {
    let n = tally(results, |_| true);
    let position = |wanted: &CohortOutcome| {
        outcomes
            .values()
            .position(|outcome| outcome == wanted)
            .into_iter()
            .collect::<Vec<_>>()
    };
    if stop_fires(
        fail_fast,
        tally(results, |result| stops(fail_fast, result)),
        n,
    ) {
        return position(&CohortOutcome::Stopped);
    }
    let empty = position(&CohortOutcome::Empty);
    if n == 0 && !empty.is_empty() {
        return empty;
    }
    outcomes
        .values()
        .enumerate()
        .filter(|(_, rule)| {
            count_holds(rule, tally(results, |result| counts(rule, result)), n) == Some(true)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Whether the fail-fast stop has fired over the members settled so far.
pub(crate) fn stopped_over(fail_fast: &FailFast, settled: &MemberTally<'_>, members: u64) -> bool {
    let count = tally(settled, |result| stops(Some(fail_fast), result));
    stop_fires(Some(fail_fast), count, members)
}

/// The declared outcomes one complete group occurrence satisfies, as the
/// runtime reads them: the `stopped` outcome when its `GroupStop` was
/// recorded, otherwise the count forms over the members' final results. This
/// is the validator's own evaluation, so a validated cohort yields at most one
/// name and none is the unmatched result.
#[must_use]
pub fn settle_cohort(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    results: &[MemberResult],
    fail_fast: Option<&FailFast>,
    stopped: bool,
) -> Vec<Name> {
    let names: Vec<&Name> = outcomes.keys().collect();
    let tallied = member_tally(results);
    satisfied_outcomes(outcomes, &tallied, fail_fast.filter(|_| stopped))
        .into_iter()
        .map(|index| names[index].clone())
        .collect()
}

/// Whether the members settled so far fire the fail-fast stop of a group
/// of `members` members.
#[must_use]
pub fn fail_fast_fires(fail_fast: &FailFast, settled: &[MemberResult], members: u64) -> bool {
    stopped_over(fail_fast, &member_tally(settled), members)
}

fn member_tally(results: &[MemberResult]) -> Vec<(&MemberResult, u64)> {
    let mut tallied: Vec<(&MemberResult, u64)> = Vec::new();
    for result in results {
        match tallied.iter_mut().find(|(seen, _)| *seen == result) {
            Some((_, count)) => *count += 1,
            None => tallied.push((result, 1)),
        }
    }
    tallied
}

fn collect_gaps(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    members: RangeInclusive<u64>,
    classes: &[(Vec<bool>, MemberResult)],
    fail_fast: Option<&FailFast>,
    report: &mut CohortAnalysis,
) {
    let mut budget = MAX_GAP_DISTRIBUTIONS;
    for n in members {
        let mut distribution = vec![0; classes.len()];
        let complete = compositions(n, 0, &mut distribution, &mut budget, &mut |counts| {
            let results: Vec<(&MemberResult, u64)> = classes
                .iter()
                .zip(counts)
                .filter(|(_, count)| **count > 0)
                .map(|((_, result), count)| (result, *count))
                .collect();
            if !satisfied_outcomes(outcomes, &results, fail_fast).is_empty() {
                return;
            }
            if report.gaps.len() == MAX_GAPS {
                report.gaps_truncated = true;
                return;
            }
            let stopped = tally(&results, |result| stops(fail_fast, result));
            report.gaps.push(CohortGap {
                members: n,
                results: results
                    .iter()
                    .map(|(result, count)| ((*result).clone(), *count))
                    .collect(),
                stopped: stop_fires(fail_fast, stopped, n),
            });
        });
        if !complete {
            report.gaps_truncated = true;
            return;
        }
    }
}

/// Visit every way to distribute `remaining` members over the classes, until
/// the budget is spent. Returns whether every distribution was visited.
fn compositions(
    remaining: u64,
    index: usize,
    counts: &mut [u64],
    budget: &mut usize,
    visit: &mut impl FnMut(&[u64]),
) -> bool {
    if *budget == 0 {
        return false;
    }
    if index == counts.len() {
        if remaining == 0 {
            *budget -= 1;
            visit(counts);
        }
        return true;
    }
    if index + 1 == counts.len() {
        counts[index] = remaining;
        *budget -= 1;
        visit(counts);
        return true;
    }
    (0..=remaining).all(|value| {
        counts[index] = value;
        compositions(remaining - value, index + 1, counts, budget, visit)
    })
}

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn the_runtime_settles_a_cohort_through_the_validator_evaluation() {
        let name = |text: &str| Name::new(text).unwrap();
        let result = |labels: &[&str]| {
            labels
                .iter()
                .map(|label| name(label))
                .collect::<MemberResult>()
        };
        let approve = BTreeSet::from([name("approve")]);
        let outcomes = BTreeMap::from([
            (
                name("approve"),
                CohortOutcome::AtLeast {
                    threshold: giwri_grammar::CohortThreshold::Count(2),
                    of: approve.clone(),
                },
            ),
            (
                name("changes"),
                CohortOutcome::FewerThan {
                    threshold: giwri_grammar::CohortThreshold::Count(2),
                    of: approve,
                },
            ),
            (name("stopped"), CohortOutcome::Stopped),
        ]);
        let members = [
            result(&["approve"]),
            result(&["approve"]),
            result(&["execution_failed"]),
        ];
        assert_eq!(
            settle_cohort(&outcomes, &members, None, false),
            vec![name("approve")]
        );
        let fail_fast = FailFast {
            stop_on: BTreeSet::from([name("execution_failed")]),
            tolerate: None,
        };
        assert_eq!(
            settle_cohort(&outcomes, &members, Some(&fail_fast), true),
            vec![name("stopped")]
        );
        assert!(fail_fast_fires(&fail_fast, &members[2..], 3));
        assert!(!fail_fast_fires(&fail_fast, &members[..2], 3));
    }
}
