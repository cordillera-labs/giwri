//! Cohort outcome analysis over member-result classes.

use giwri_domain::CountThreshold;
use giwri_grammar::{CohortOutcome, Criterion, FailFast, Name};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

/// The labels one member can contribute to a cohort: several authored outcomes
/// at once, or the one engine disposition it ended with.
pub type MemberResult = BTreeSet<Name>;

/// One representative distribution that no outcome handles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CohortGap {
    pub members: u64,
    pub results: BTreeMap<MemberResult, u64>,
    pub stopped: bool,
}

/// The outcome sets and coverage information of a cohort gate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CohortAnalysis {
    /// Every outcome set some feasible membership settles with: the cohort's
    /// result alphabet. Exact when every distribution fits the enumeration
    /// budget; otherwise a sound over-approximation (see
    /// [`analyze_cohort_outcomes`]).
    pub outcome_sets: BTreeSet<BTreeSet<Name>>,
    /// Distributions for which no declared outcome holds, so the cohort
    /// resolves with no label. A coverage report, never a refusal.
    pub gaps: Vec<CohortGap>,
    /// The gap report is incomplete.
    pub gaps_truncated: bool,
    /// Every feasible membership satisfies some outcome.
    pub exhaustive: bool,
    /// Member results named by no outcome or `stop-on`, reported only while
    /// a gap can exist: they then only ever count as a non-match.
    pub uncounted: BTreeSet<MemberResult>,
}

const MAX_GAPS: usize = 10_000;
const MAX_GAP_DISTRIBUTIONS: usize = 100_000;
/// Over-approximated outcome sets beyond this are not generated: the result
/// alphabet refuses them as too large anyway.
const MAX_OUTCOME_SETS: usize = crate::MAX_RESULT_CLASSES;

/// The member-result names a criterion matches: each authored label, and
/// each disposition by its reserved spelling.
pub(crate) fn criterion_names(criterion: &Criterion) -> BTreeSet<Name> {
    criterion
        .iter()
        .map(|atom| Name::new(atom.spelling()).expect("a criterion atom spells a name"))
        .collect()
}

/// Analyze each feasible membership against the member-result alphabet.
///
/// Each member is counted once by a form that names any of its labels, however
/// many it names. Every distribution of members over the alphabet's classes
/// is enumerated for every feasible size while that fits
/// `MAX_GAP_DISTRIBUTIONS`, giving the exact outcome sets. Beyond it the sets
/// are over-approximated soundly: every set of count-form labels each pair of
/// which can hold together, the empty set unless the outcomes are provably
/// exhaustive, and the stopped set whenever a stop can fire. That can only
/// make the reachable-state analysis refuse more.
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
    let complete = collect_distributions(
        outcomes,
        members.clone(),
        &classes.into_iter().collect::<Vec<_>>(),
        fail_fast,
        &mut report,
    );
    report.exhaustive = (report.gaps.is_empty() && complete)
        || (complementary(outcomes) && (fail_fast.is_none() || declares_stopped(outcomes)));
    if !complete {
        over_approximate(outcomes, members, alphabet, fail_fast, &mut report);
    }
    if report.exhaustive {
        report.uncounted.clear();
    }
    report
}

/// Every set of count-form labels whose members can pairwise hold together,
/// the empty set unless provably exhaustive, and the stop's set.
fn over_approximate(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    members: RangeInclusive<u64>,
    alphabet: &BTreeSet<MemberResult>,
    fail_fast: Option<&FailFast>,
    report: &mut CohortAnalysis,
) {
    let counted: Vec<(&Name, &CohortOutcome)> = outcomes
        .iter()
        .filter(|(_, rule)| rule.criterion().is_some())
        .collect();
    let together = |a: usize, b: usize| {
        let pair = PairClasses::new(counted[a].1, counted[b].1, alphabet, fail_fast);
        members.clone().any(|n| pair.can_both_hold(n, fail_fast))
    };
    let compatible: Vec<Vec<bool>> = (0..counted.len())
        .map(|a| (0..counted.len()).map(|b| together(a, b)).collect())
        .collect();
    let labels: Vec<&Name> = counted.iter().map(|(name, _)| *name).collect();
    extend_cliques(
        &labels,
        &compatible,
        0,
        &mut Vec::new(),
        &mut report.outcome_sets,
    );
    if !report.exhaustive {
        report.outcome_sets.insert(BTreeSet::new());
    }
    if alphabet.iter().any(|result| stops(fail_fast, result)) {
        report.outcome_sets.insert(stopped_set(outcomes));
    }
}

/// Insert every non-empty set of pairwise compatible labels from `from` on
/// that extends `chosen`, until the cap.
fn extend_cliques(
    labels: &[&Name],
    compatible: &[Vec<bool>],
    from: usize,
    chosen: &mut Vec<usize>,
    sets: &mut BTreeSet<BTreeSet<Name>>,
) {
    for next in from..labels.len() {
        if sets.len() > MAX_OUTCOME_SETS {
            return;
        }
        if !compatible[next][next] || chosen.iter().any(|&seen| !compatible[seen][next]) {
            continue;
        }
        chosen.push(next);
        sets.insert(chosen.iter().map(|&index| labels[index].clone()).collect());
        extend_cliques(labels, compatible, next + 1, chosen, sets);
        chosen.pop();
    }
}

/// What is known of one count of members before all of them have ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Count {
    /// It can still go either way, after this many members counted.
    Open(u64),
    Met,
    #[default]
    Missed,
}

/// The members of a static cohort that have ended, counted only as far as
/// some outcome or the stop can still tell the counts apart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct CohortTally {
    ended: u64,
    outcomes: Vec<Count>,
    stop: Count,
}

/// The rules one static cohort counts its members by.
pub(crate) struct CohortCounts<'a> {
    outcomes: &'a BTreeMap<Name, CohortOutcome>,
    fail_fast: Option<&'a FailFast>,
    members: u64,
    /// Per outcome, the counts it holds for.
    holds: Vec<Option<(u64, u64)>>,
}

impl<'a> CohortCounts<'a> {
    pub(crate) fn new(
        outcomes: &'a BTreeMap<Name, CohortOutcome>,
        fail_fast: Option<&'a FailFast>,
        members: u64,
    ) -> Self {
        Self {
            outcomes,
            fail_fast,
            members,
            holds: outcomes
                .values()
                .map(|rule| interval(rule, members))
                .collect(),
        }
    }

    pub(crate) fn none_ended(&self) -> CohortTally {
        CohortTally {
            ended: 0,
            outcomes: self
                .holds
                .iter()
                .map(|&holds| Self::outcome(holds, 0, self.members))
                .collect(),
            stop: self.stop(0, self.members),
        }
    }

    /// The tally after one more member, which ended with `result`, or without
    /// one that counts.
    pub(crate) fn after(&self, tally: &CohortTally, result: Option<&MemberResult>) -> CohortTally {
        let ended = tally.ended + 1;
        let left = self.members - ended;
        let counted = |counts: bool| u64::from(counts);
        let stop = match tally.stop {
            Count::Open(count) => {
                let stops = result.is_some_and(|result| stops(self.fail_fast, result));
                self.stop(count + counted(stops), left)
            }
            known => known,
        };
        let outcomes = self
            .outcomes
            .values()
            .zip(&self.holds)
            .zip(&tally.outcomes)
            .map(|((rule, &holds), &before)| match before {
                // Nothing but the stop counts once it has fired.
                _ if stop == Count::Met => Count::Missed,
                Count::Open(count) => {
                    let counts = result.is_some_and(|result| counts(rule, result));
                    Self::outcome(holds, count + counted(counts), left)
                }
                known => known,
            })
            .collect();
        CohortTally {
            ended,
            outcomes,
            stop,
        }
    }

    fn stop(&self, count: u64, left: u64) -> Count {
        if stop_fires(self.fail_fast, count, self.members) {
            Count::Met
        } else if stop_fires(self.fail_fast, count + left, self.members) {
            Count::Open(count)
        } else {
            Count::Missed
        }
    }

    /// Whether a count can still end inside the range an outcome holds for.
    fn outcome(holds: Option<(u64, u64)>, count: u64, left: u64) -> Count {
        match holds {
            Some((least, most)) if count >= least && count + left <= most => Count::Met,
            Some((least, most)) if count + left >= least && count <= most => Count::Open(count),
            _ => Count::Missed,
        }
    }

    pub(crate) const fn can_stop(&self) -> bool {
        self.fail_fast.is_some()
    }

    pub(crate) fn stopped(tally: &CohortTally) -> bool {
        tally.stop == Count::Met
    }

    /// The outcomes that hold once every member has ended.
    pub(crate) fn outcome_set(&self, tally: &CohortTally) -> BTreeSet<Name> {
        if Self::stopped(tally) {
            return stopped_set(self.outcomes);
        }
        self.outcomes
            .iter()
            .zip(&tally.outcomes)
            .filter(|((_, rule), count)| {
                **count == Count::Met
                    || (matches!(rule, CohortOutcome::Vacuous) && self.members == 0)
            })
            .map(|((name, _), _)| name.clone())
            .collect()
    }
}

fn stopped_set(outcomes: &BTreeMap<Name, CohortOutcome>) -> BTreeSet<Name> {
    outcomes
        .iter()
        .filter(|(_, rule)| matches!(rule, CohortOutcome::Stopped))
        .map(|(name, _)| name.clone())
        .collect()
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
        CohortOutcome::All(of) => CountThreshold::percentage("100%").map(|all| (all, of.clone())),
        CohortOutcome::Any(of) => Some((CountThreshold::count(1), of.clone())),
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
    fail_fast.is_some_and(|rule| matched(&rule.stop_on, result))
}

/// Whether a member result satisfies a criterion: any atom matches.
fn matched(criterion: &Criterion, result: &MemberResult) -> bool {
    criterion
        .iter()
        .any(|atom| result.iter().any(|name| name.as_str() == atom.spelling()))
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
    rule.criterion()
        .is_some_and(|criterion| matched(criterion, result))
}

fn count_holds(rule: &CohortOutcome, count: u64, n: u64) -> Option<bool> {
    match rule {
        CohortOutcome::AtLeast { threshold, .. } => Some(threshold.effective().at_least(count, n)),
        CohortOutcome::FewerThan { threshold, .. } => {
            Some(threshold.effective().fewer_than(count, n))
        }
        // `all` is `at-least "100%"`, which implies at least one member.
        CohortOutcome::All(_) => Some(n > 0 && count == n),
        CohortOutcome::Any(_) => Some(count > 0),
        CohortOutcome::Vacuous | CohortOutcome::Stopped => None,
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
/// `outcomes`. After a stop only `"stopped"` holds: count forms are evaluated
/// only over complete results, and cancelled members have none. Otherwise
/// every count form that holds, and `"vacuous"` when there are no members.
pub(crate) fn satisfied_outcomes(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    results: &MemberTally<'_>,
    fail_fast: Option<&FailFast>,
) -> Vec<usize> {
    let n = tally(results, |_| true);
    let stopped = stop_fires(
        fail_fast,
        tally(results, |result| stops(fail_fast, result)),
        n,
    );
    outcomes
        .values()
        .enumerate()
        .filter(|(_, rule)| match rule {
            CohortOutcome::Stopped => stopped,
            _ if stopped => false,
            CohortOutcome::Vacuous => n == 0,
            _ => count_holds(rule, tally(results, |result| counts(rule, result)), n) == Some(true),
        })
        .map(|(index, _)| index)
        .collect()
}

/// The names of the outcomes `satisfied_outcomes` selects.
pub(crate) fn outcome_set(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    results: &MemberTally<'_>,
    fail_fast: Option<&FailFast>,
) -> BTreeSet<Name> {
    let names: Vec<&Name> = outcomes.keys().collect();
    satisfied_outcomes(outcomes, results, fail_fast)
        .into_iter()
        .map(|index| names[index].clone())
        .collect()
}

/// Whether the fail-fast stop has fired over the members settled so far.
pub(crate) fn stopped_over(fail_fast: &FailFast, settled: &MemberTally<'_>, members: u64) -> bool {
    let count = tally(settled, |result| stops(Some(fail_fast), result));
    stop_fires(Some(fail_fast), count, members)
}

/// The outcome set one complete group occurrence settles with, as the
/// runtime reads it: the `stopped` outcome alone when its `GroupStop` was
/// recorded (none when undeclared), otherwise every count form that holds over
/// the members' final results. This is the validator's own evaluation; an
/// empty set is a valid, resolved result.
#[must_use]
pub fn settle_cohort(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    results: &[MemberResult],
    stopped: bool,
) -> BTreeSet<Name> {
    if stopped {
        return stopped_set(outcomes);
    }
    outcome_set(outcomes, &member_tally(results), None)
}

/// Whether one member's final result matches its group's `stop-on`
/// criterion: what makes it count toward the fail-fast stop.
#[must_use]
pub fn matches_stop_on(fail_fast: &FailFast, result: &MemberResult) -> bool {
    stops(Some(fail_fast), result)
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

/// Enumerate distributions within the budget, recording each outcome set and
/// each gap. Returns whether every distribution was visited.
fn collect_distributions(
    outcomes: &BTreeMap<Name, CohortOutcome>,
    members: RangeInclusive<u64>,
    classes: &[(Vec<bool>, MemberResult)],
    fail_fast: Option<&FailFast>,
    report: &mut CohortAnalysis,
) -> bool {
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
            let set = outcome_set(outcomes, &results, fail_fast);
            let gap = set.is_empty();
            report.outcome_sets.insert(set);
            if !gap {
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
            return false;
        }
    }
    true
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
    use giwri_grammar::CriterionAtom;

    #[test]
    fn the_runtime_settles_a_cohort_through_the_validator_evaluation() {
        let name = |text: &str| Name::new(text).unwrap();
        let result = |labels: &[&str]| {
            labels
                .iter()
                .map(|label| name(label))
                .collect::<MemberResult>()
        };
        let approve = BTreeSet::from([CriterionAtom::Label(name("approve"))]);
        let crash = BTreeSet::from([CriterionAtom::Disposition(
            giwri_domain::Disposition::ExecutionFailed,
        )]);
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
            (name("broken"), CohortOutcome::Any(crash.clone())),
            (name("stopped"), CohortOutcome::Stopped),
        ]);
        let members = [
            result(&["approve", "resolved"]),
            result(&["approve", "resolved"]),
            result(&["execution_failed"]),
        ];
        assert_eq!(
            settle_cohort(&outcomes, &members, false),
            BTreeSet::from([name("approve"), name("broken")])
        );
        assert_eq!(
            settle_cohort(&outcomes, &members, true),
            BTreeSet::from([name("stopped")])
        );
        assert_eq!(
            settle_cohort(&outcomes, &members[..1], false),
            BTreeSet::from([name("changes")])
        );
        let fail_fast = FailFast {
            stop_on: crash,
            tolerate: None,
        };
        assert!(fail_fast_fires(&fail_fast, &members[2..], 3));
        assert!(!fail_fast_fires(&fail_fast, &members[..2], 3));
        // One member's result counts toward the stop exactly when it
        // matches `stop-on`, whatever the tolerance.
        assert!(matches_stop_on(&fail_fast, &members[2]));
        assert!(!matches_stop_on(&fail_fast, &members[0]));
    }

    #[test]
    fn a_special_outcome_has_no_count_interval() {
        for special in [CohortOutcome::Vacuous, CohortOutcome::Stopped] {
            assert_eq!(interval(&special, 3), None);
        }
    }
}
