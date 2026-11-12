//! §4.7 count outcomes: one vocabulary for cohort gates. Exact rational arithmetic.

use std::collections::{BTreeMap, BTreeSet};

use crate::ritual::FailFast;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Threshold {
    Count(u64),
    /// `num/den` percent, e.g. `66.5%` is `665/10`.
    Percent {
        num: u64,
        den: u64,
    },
}

impl Threshold {
    /// `"98%"`, `"66.5%"`, or `"2"`.
    #[must_use]
    pub fn parse(s: &str) -> Self {
        if let Some(p) = s.strip_suffix('%') {
            let (int, frac) = p.split_once('.').unwrap_or((p, ""));
            let den = 10u64.pow(u32::try_from(frac.len()).unwrap());
            let num = int.parse::<u64>().unwrap() * den
                + if frac.is_empty() {
                    0
                } else {
                    frac.parse::<u64>().unwrap()
                };
            Threshold::Percent { num, den }
        } else {
            Threshold::Count(s.parse().unwrap())
        }
    }
    /// `count ≥ N` or `count ≥ P·n/100`.
    #[must_use]
    pub fn at_least(&self, count: u64, n: u64) -> bool {
        match self {
            Threshold::Count(k) => count >= *k,
            Threshold::Percent { num, den } => {
                u128::from(count) * 100 * u128::from(*den) >= u128::from(*num) * u128::from(n)
            }
        }
    }
    /// §4.8 tolerance: `count > N` or `count > P·n/100`.
    #[must_use]
    pub fn exceeded(&self, count: u64, n: u64) -> bool {
        match self {
            Threshold::Count(k) => count > *k,
            Threshold::Percent { num, den } => {
                u128::from(count) * 100 * u128::from(*den) > u128::from(*num) * u128::from(n)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CohortForm {
    AtLeast(Threshold, Vec<String>),
    FewerThan(Threshold, Vec<String>),
    Empty,
    Stopped,
    /// Revision 2 only (removed in revision 3).
    AtMost(Threshold, Vec<String>),
    /// Revision 2 only: every member settled, whatever its result.
    Completed,
}

#[must_use]
pub fn all(r: &str) -> CohortForm {
    CohortForm::AtLeast(Threshold::Percent { num: 100, den: 1 }, vec![r.into()])
}
#[must_use]
pub fn any_of(r: &str) -> CohortForm {
    CohortForm::AtLeast(Threshold::Count(1), vec![r.into()])
}
#[must_use]
pub fn at_least(t: &str, of: &[&str]) -> CohortForm {
    CohortForm::AtLeast(
        Threshold::parse(t),
        of.iter().map(|s| (*s).to_string()).collect(),
    )
}
#[must_use]
pub fn fewer_than(t: &str, of: &[&str]) -> CohortForm {
    CohortForm::FewerThan(
        Threshold::parse(t),
        of.iter().map(|s| (*s).to_string()).collect(),
    )
}
#[must_use]
pub fn at_most(t: &str, of: &[&str]) -> CohortForm {
    CohortForm::AtMost(
        Threshold::parse(t),
        of.iter().map(|s| (*s).to_string()).collect(),
    )
}

impl CohortForm {
    /// Raw truth over full result-label sets. Each member contributes at
    /// most **one** vote to any criterion even if several labels match.
    #[must_use]
    pub fn holds_members(&self, results: &[Vec<String>], stopped: bool) -> bool {
        let n = results.len() as u64;
        let count = |of: &[String]| results.iter().filter(|r| r.iter().any(|label| of.contains(label))).count() as u64;
        match self {
            CohortForm::AtLeast(t, of) => t.at_least(count(of), n),
            CohortForm::FewerThan(t, of) => !t.at_least(count(of), n),
            CohortForm::AtMost(t, of) => match t {
                Threshold::Count(k) => count(of) <= *k,
                Threshold::Percent { num, den } => {
                    u128::from(count(of)) * 100 * u128::from(*den)
                        <= u128::from(*num) * u128::from(n)
                }
            },
            CohortForm::Completed => results.iter().all(|r| !r.iter().any(|label| label == "cancelled")),
            CohortForm::Empty => n == 0,
            CohortForm::Stopped => stopped,
        }
    }
    /// Compatibility wrapper for historical scalar-member fixtures.
    #[must_use]
    pub fn holds(&self, results: &[String], stopped: bool) -> bool {
        self.holds_members(&results.iter().cloned().map(|r| vec![r]).collect::<Vec<_>>(), stopped)
    }
    #[must_use]
    pub fn is_count_form(&self) -> bool {
        !matches!(self, CohortForm::Empty | CohortForm::Stopped)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Eval {
    Outcome(usize),
    Unmatched,
    Overlap(Vec<usize>),
}

/// §4.7 evaluation with precedence: `"stopped"`, then `"empty"` at n = 0,
/// then the count forms over complete results.
#[must_use]
pub fn evaluate_members(outcomes: &[(String, CohortForm)], results: &[Vec<String>], stopped: bool) -> Eval {
    if stopped {
        return outcomes
            .iter()
            .position(|(_, f)| *f == CohortForm::Stopped)
            .map_or(Eval::Unmatched, Eval::Outcome);
    }
    if results.is_empty() {
        if let Some(i) = outcomes.iter().position(|(_, f)| *f == CohortForm::Empty) {
            return Eval::Outcome(i);
        }
    }
    let hits: Vec<usize> = outcomes
        .iter()
        .enumerate()
        .filter(|(_, (_, f))| f.is_count_form() && f.holds_members(results, false))
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        0 => Eval::Unmatched,
        1 => Eval::Outcome(hits[0]),
        _ => Eval::Overlap(hits),
    }
}

/// Historical scalar result wrapper; new engine paths use members directly.
#[must_use]
pub fn evaluate(outcomes: &[(String, CohortForm)], results: &[String], stopped: bool) -> Eval {
    evaluate_members(outcomes, &results.iter().cloned().map(|r| vec![r]).collect::<Vec<_>>(), stopped)
}

/// Whether a stop fires over completed member sets. Each member votes once.
#[must_use]
pub fn stop_fires_members(ff: &FailFast, results: &[Vec<String>], n: u64) -> bool {
    let c = results.iter().filter(|r| r.iter().any(|label| ff.stop_on.contains(label))).count() as u64;
    ff.tolerate.exceeded(c, n)
}

/// Scalar compatibility for the original corpus.
#[must_use]
pub fn stop_fires(ff: &FailFast, results: &[String], n: u64) -> bool {
    stop_fires_members(ff, &results.iter().cloned().map(|r| vec![r]).collect::<Vec<_>>(), n)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Validation {
    /// (n, outcome a, outcome b): both hold for some complete result vector.
    pub overlaps: Vec<(u64, String, String)>,
    /// Outcomes (other than `"empty"`) that hold vacuously at n = 0.
    pub vacuous_at_zero: Vec<String>,
    /// (n, a result vector as counts) matched by no outcome and no stop.
    pub gaps: Vec<(u64, BTreeMap<String, u64>)>,
    /// Revision-2 forms present when they are not allowed.
    pub removed: Vec<String>,
    /// Member results counted by no outcome and named in no `stop-on`.
    pub uncounted: Vec<String>,
}

/// §4.7 validation for every feasible n.
#[must_use]
pub fn validate_members(
    outcomes: &[(String, CohortForm)],
    ns: &[u64],
    alphabet: &[Vec<String>],
    ff: Option<&FailFast>,
    allow_rev2: bool,
) -> Validation {
    let mut v = Validation::default();
    for (name, f) in outcomes {
        if matches!(f, CohortForm::AtMost(..) | CohortForm::Completed) && !allow_rev2 {
            v.removed.push(name.clone());
        }
    }
    // Partition the alphabet into classes that no form or stop-on distinguishes.
    let mut sets: Vec<Vec<String>> = outcomes
        .iter()
        .filter_map(|(_, f)| match f {
            CohortForm::AtLeast(_, of)
            | CohortForm::FewerThan(_, of)
            | CohortForm::AtMost(_, of) => Some(of.clone()),
            _ => None,
        })
        .collect();
    if let Some(ff) = ff {
        sets.push(ff.stop_on.clone());
    }
    let mut classes: BTreeMap<Vec<bool>, Vec<Vec<String>>> = BTreeMap::new();
    for r in alphabet {
        classes
            .entry(sets.iter().map(|s| r.iter().any(|label| s.contains(label))).collect())
            .or_default()
            .push(r.clone());
    }
    for r in alphabet {
        let counted = sets.iter().any(|s| r.iter().any(|label| s.contains(label)));
        if !counted
            && outcomes
                .iter()
                .all(|(_, f)| !matches!(f, CohortForm::Completed))
        {
            v.uncounted.push(r.join("+"));
        }
    }
    let reps: Vec<Vec<String>> = classes.values().map(|c| c[0].clone()).collect();
    let k = reps.len();
    let mut seen_overlap = BTreeSet::new();
    for &n in ns {
        let mut counts = vec![0u64; k];
        compositions(n, k, 0, &mut counts, &mut |c| {
            let results: Vec<Vec<String>> = reps
                .iter()
                .zip(c)
                .flat_map(|(r, &m)| std::iter::repeat_n(r.clone(), m as usize))
                .collect();
            let stopped = ff.is_some_and(|ff| stop_fires_members(ff, &results, n));
            match evaluate_members(outcomes, &results, stopped) {
                Eval::Overlap(hits) => {
                    for (i, &a) in hits.iter().enumerate() {
                        for &b in &hits[i + 1..] {
                            if seen_overlap.insert((n, a, b)) {
                                v.overlaps
                                    .push((n, outcomes[a].0.clone(), outcomes[b].0.clone()));
                            }
                        }
                    }
                }
                Eval::Unmatched => {
                    if v.gaps.len() < 10_000 {
                        let mut m = BTreeMap::new();
                        for (r, &cnt) in reps.iter().zip(c) {
                            if cnt > 0 {
                                m.insert(r.join("+"), cnt);
                            }
                        }
                        v.gaps.push((n, m));
                    }
                }
                Eval::Outcome(_) => {}
            }
        });
    }
    if ns.contains(&0) {
        for (name, f) in outcomes {
            if f.is_count_form() && f.holds_members(&[], false) {
                v.vacuous_at_zero.push(name.clone());
            }
        }
    }
    v
}

/// Scalar compatibility for the original reference-model alphabet.
#[must_use]
pub fn validate(
    outcomes: &[(String, CohortForm)],
    ns: &[u64],
    alphabet: &[String],
    ff: Option<&FailFast>,
    allow_rev2: bool,
) -> Validation {
    validate_members(
        outcomes,
        ns,
        &alphabet.iter().cloned().map(|r| vec![r]).collect::<Vec<_>>(),
        ff,
        allow_rev2,
    )
}

fn compositions(n: u64, k: usize, i: usize, counts: &mut Vec<u64>, f: &mut dyn FnMut(&[u64])) {
    if k == 0 {
        if n == 0 {
            f(&[]);
        }
        return;
    }
    if i == k - 1 {
        counts[i] = n;
        f(counts);
        return;
    }
    for c in 0..=n {
        counts[i] = c;
        compositions(n - c, k, i + 1, counts, f);
    }
}

/// Symmetry-reduced exploration of one fail-fast (or plain) cohort of `n`
/// interchangeable members, for a fixed oracle multiset (result → count).
/// Returns every cohort outcome reachable over all settlement orders and all
/// cancellation choices, plus the number of distinct reduced states visited.
#[must_use]
pub fn symmetric_outcomes_members(
    outcomes: &[(String, CohortForm)],
    ff: Option<&FailFast>,
    oracle: &BTreeMap<Vec<String>, u64>,
) -> (BTreeSet<Eval>, usize) {
    // Reduced state: per *member label set*, (pending with oracle outcome,
    // settled, cancelled), plus whether a stop fired. Multiple labels are
    // not additional members, even under reduced interleaving exploration.
    let keys: Vec<Vec<String>> = oracle.keys().cloned().collect();
    let n: u64 = oracle.values().sum();
    type S = (Vec<u64>, Vec<u64>, Vec<u64>, bool);
    let init: S = (
        keys.iter().map(|k| oracle[k]).collect(),
        vec![0; keys.len()],
        vec![0; keys.len()],
        false,
    );
    let mut seen: BTreeSet<S> = BTreeSet::new();
    let mut out = BTreeSet::new();
    let mut stack = vec![init];
    while let Some((pend, set, can, stopped)) = stack.pop() {
        if !seen.insert((pend.clone(), set.clone(), can.clone(), stopped)) {
            continue;
        }
        let settled: Vec<Vec<String>> = keys
            .iter()
            .zip(&set)
            .flat_map(|(k, &c)| std::iter::repeat_n(k.clone(), c as usize))
            .collect();
        let stop_now = stopped || ff.is_some_and(|ff| stop_fires_members(ff, &settled, n));
        if pend.iter().all(|&p| p == 0) {
            let mut results = settled.clone();
            results.extend(std::iter::repeat_n(
                vec!["cancelled".to_string()],
                can.iter().sum::<u64>() as usize,
            ));
            out.insert(evaluate_members(outcomes, &results, stop_now));
            continue;
        }
        for i in 0..keys.len() {
            if pend[i] == 0 {
                continue;
            }
            let mut p2 = pend.clone();
            p2[i] -= 1;
            let mut s2 = set.clone();
            s2[i] += 1;
            stack.push((p2.clone(), s2, can.clone(), stop_now));
            if stop_now {
                let mut c2 = can.clone();
                c2[i] += 1;
                stack.push((p2, set.clone(), c2, stop_now));
            }
        }
    }
    (out, seen.len())
}


/// Compatibility wrapper: the historical explorer supplies scalar result
/// names, which are singleton member label sets in the new semantics.
#[must_use]
pub fn symmetric_outcomes(
    outcomes: &[(String, CohortForm)],
    ff: Option<&FailFast>,
    oracle: &BTreeMap<String, u64>,
) -> (BTreeSet<Eval>, usize) {
    let members: BTreeMap<Vec<String>, u64> =
        oracle.iter().map(|(key, n)| (vec![key.clone()], *n)).collect();
    symmetric_outcomes_members(outcomes, ff, &members)
}
