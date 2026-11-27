//! §4.7 count outcomes: one vocabulary for cohort gates. Exact rational arithmetic.
//!
//! Since the 2026-11-26 amendment (`agent-plans/2026-11-26-set-valued-cohort-outcomes.md`)
//! a settled cohort reports **every** declared outcome that holds, as a set.
//! Overlap is accepted, and no outcome holding resolves with the empty set.
//!
//! A member result is the sorted list of names a criterion can match: a
//! resolved member carries `resolved` and each of its authored labels, any
//! other member exactly its one disposition. Disposition spellings are
//! reserved as outcome names, so a criterion's typed atom
//! `{ disposition = "x" }` and a bare label `"x"` can share this one list
//! without ambiguity: a criterion names a disposition by its spelling.

use std::collections::{BTreeMap, BTreeSet};

use crate::ritual::FailFast;

/// Every disposition spelling, reserved as an outcome name on every Summon
/// and cohort. The model's own `Disp` has only the dispositions it explores;
/// production derives this list from its domain `Disposition` enum.
pub const DISPOSITION_NAMES: [&str; 8] = [
    "resolved",
    "execution_failed",
    "contract_failed",
    "input_conflicted",
    "publish_ambiguous",
    "abandoned",
    "skipped",
    "cancelled",
];

/// Whether a criterion name is a typed disposition atom.
#[must_use]
pub fn is_disposition(name: &str) -> bool {
    DISPOSITION_NAMES.contains(&name)
}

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
    /// `count ≥ N`, or `n > 0` and `count ≥ P·n/100`: a percentage implies
    /// at least one member (decision 4).
    #[must_use]
    pub fn at_least(&self, count: u64, n: u64) -> bool {
        match self {
            Threshold::Count(k) => count >= *k,
            Threshold::Percent { num, den } => {
                n > 0
                    && u128::from(count) * 100 * u128::from(*den)
                        >= u128::from(*num) * u128::from(n)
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
    /// `0` or `"0%"`: a count outcome with it says nothing a plain
    /// dependency does not (decision 6).
    #[must_use]
    pub fn is_trivial(&self) -> bool {
        matches!(
            self,
            Threshold::Count(0) | Threshold::Percent { num: 0, .. }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CohortForm {
    AtLeast(Threshold, Vec<String>),
    FewerThan(Threshold, Vec<String>),
    /// `"vacuous"`: n = 0 (renamed from `"empty"`). Co-holds with count forms.
    Vacuous,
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

/// One scalar result of the historical corpus as a member result: an engine
/// disposition stands alone, anything else is a resolved member's label.
#[must_use]
pub fn scalar_member(r: &str) -> Vec<String> {
    if is_disposition(r) {
        vec![r.to_string()]
    } else {
        let mut v = vec!["resolved".to_string(), r.to_string()];
        v.sort();
        v
    }
}

fn scalar_members(results: &[String]) -> Vec<Vec<String>> {
    results.iter().map(|r| scalar_member(r)).collect()
}

impl CohortForm {
    /// The criterion a count form counts members by.
    #[must_use]
    pub fn criterion(&self) -> Option<&[String]> {
        match self {
            CohortForm::AtLeast(_, of)
            | CohortForm::FewerThan(_, of)
            | CohortForm::AtMost(_, of) => Some(of),
            _ => None,
        }
    }
    /// Raw truth over full member results. Each member contributes at most
    /// **one** vote to any criterion even if several of its names match.
    #[must_use]
    pub fn holds_members(&self, results: &[Vec<String>], stopped: bool) -> bool {
        let n = results.len() as u64;
        let count = |of: &[String]| {
            results
                .iter()
                .filter(|r| r.iter().any(|label| of.contains(label)))
                .count() as u64
        };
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
            CohortForm::Completed => results
                .iter()
                .all(|r| !r.iter().any(|label| label == "cancelled")),
            CohortForm::Vacuous => n == 0,
            CohortForm::Stopped => stopped,
        }
    }
    /// Compatibility wrapper for historical scalar-member fixtures.
    #[must_use]
    pub fn holds(&self, results: &[String], stopped: bool) -> bool {
        self.holds_members(&scalar_members(results), stopped)
    }
    #[must_use]
    pub fn is_count_form(&self) -> bool {
        !matches!(self, CohortForm::Vacuous | CohortForm::Stopped)
    }
}

/// A settled cohort's outcome set: the names of every declared outcome that
/// holds.
pub type Eval = BTreeSet<String>;

/// §4.7 selection (§3.3 of the amendment). After a stop, only `"stopped"`
/// holds, and count forms are not evaluated: cancelled members have no
/// result. Otherwise every count form that holds, plus `"vacuous"` at n = 0.
#[must_use]
pub fn evaluate_members(
    outcomes: &[(String, CohortForm)],
    results: &[Vec<String>],
    stopped: bool,
) -> Eval {
    outcomes
        .iter()
        .filter(|(_, f)| {
            if stopped {
                *f == CohortForm::Stopped
            } else {
                *f != CohortForm::Stopped && f.holds_members(results, false)
            }
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Historical scalar result wrapper; new engine paths use members directly.
#[must_use]
pub fn evaluate(outcomes: &[(String, CohortForm)], results: &[String], stopped: bool) -> Eval {
    evaluate_members(outcomes, &scalar_members(results), stopped)
}

/// Whether a stop fires over completed member sets. Each member votes once.
#[must_use]
pub fn stop_fires_members(ff: &FailFast, results: &[Vec<String>], n: u64) -> bool {
    let c = results
        .iter()
        .filter(|r| r.iter().any(|label| ff.stop_on.contains(label)))
        .count() as u64;
    ff.tolerate.exceeded(c, n)
}

/// Scalar compatibility for the original corpus.
#[must_use]
pub fn stop_fires(ff: &FailFast, results: &[String], n: u64) -> bool {
    stop_fires_members(ff, &scalar_members(results), n)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Validation {
    /// Every outcome set some feasible n and complete member-result
    /// distribution settles with: the cohort's result alphabet.
    pub sets: BTreeSet<Eval>,
    /// (n, a result vector as counts) for which no declared outcome holds,
    /// so the cohort resolves with no label. Reported, not refused.
    pub gaps: Vec<(u64, BTreeMap<String, u64>)>,
    /// Revision-2 forms present when they are not allowed.
    pub removed: Vec<String>,
    /// Member results counted by no outcome and named in no `stop-on`,
    /// reported only when a gap exists.
    pub uncounted: Vec<String>,
    /// Outcomes with a trivial threshold (`0` or `"0%"`).
    pub trivial: Vec<String>,
    /// Outcomes (or `stop-on`) whose criterion names `cancelled`.
    pub cancelled: Vec<String>,
    /// Criterion labels no member can produce.
    pub unproducible: Vec<String>,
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
        if let CohortForm::AtLeast(t, _) | CohortForm::FewerThan(t, _) = f {
            if t.is_trivial() {
                v.trivial.push(name.clone());
            }
        }
    }
    let named: Vec<(String, &[String])> = outcomes
        .iter()
        .filter_map(|(name, f)| f.criterion().map(|of| (name.clone(), of)))
        .chain(ff.map(|ff| ("stop-on".to_string(), &ff.stop_on[..])))
        .collect();
    let producible: BTreeSet<&String> = alphabet.iter().flatten().collect();
    for (name, of) in &named {
        if of.iter().any(|x| x == "cancelled") {
            v.cancelled.push(name.clone());
        }
        for label in of.iter().filter(|x| !is_disposition(x)) {
            if !producible.contains(label) && !v.unproducible.contains(label) {
                v.unproducible.push(label.clone());
            }
        }
    }
    // Partition the alphabet into classes that no form or stop-on distinguishes.
    let sets: Vec<&[String]> = named.iter().map(|(_, of)| *of).collect();
    let mut classes: BTreeMap<Vec<bool>, Vec<Vec<String>>> = BTreeMap::new();
    for r in alphabet {
        classes
            .entry(
                sets.iter()
                    .map(|s| r.iter().any(|label| s.contains(label)))
                    .collect(),
            )
            .or_default()
            .push(r.clone());
    }
    let mut uncounted = vec![];
    for r in alphabet {
        let counted = sets.iter().any(|s| r.iter().any(|label| s.contains(label)));
        if !counted
            && outcomes
                .iter()
                .all(|(_, f)| !matches!(f, CohortForm::Completed))
        {
            uncounted.push(r.join("+"));
        }
    }
    let reps: Vec<Vec<String>> = classes.values().map(|c| c[0].clone()).collect();
    let k = reps.len();
    for &n in ns {
        let mut counts = vec![0u64; k];
        compositions(n, k, 0, &mut counts, &mut |c| {
            let results: Vec<Vec<String>> = reps
                .iter()
                .zip(c)
                .flat_map(|(r, &m)| std::iter::repeat_n(r.clone(), m as usize))
                .collect();
            let stopped = ff.is_some_and(|ff| stop_fires_members(ff, &results, n));
            let set = evaluate_members(outcomes, &results, stopped);
            if set.is_empty() && v.gaps.len() < 10_000 {
                let mut m = BTreeMap::new();
                for (r, &cnt) in reps.iter().zip(c) {
                    if cnt > 0 {
                        m.insert(r.join("+"), cnt);
                    }
                }
                v.gaps.push((n, m));
            }
            v.sets.insert(set);
        });
    }
    if !v.gaps.is_empty() {
        v.uncounted = uncounted;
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
    validate_members(outcomes, ns, &scalar_members(alphabet), ff, allow_rev2)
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
    let members: BTreeMap<Vec<String>, u64> = oracle
        .iter()
        .map(|(key, n)| (scalar_member(key), *n))
        .collect();
    symmetric_outcomes_members(outcomes, ff, &members)
}
