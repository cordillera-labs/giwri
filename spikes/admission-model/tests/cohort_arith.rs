//! Property 8: cohort arithmetic for every feasible n.

use std::collections::{BTreeMap, BTreeSet};

use admission_model::cohort::{
    all, any_of, at_least, at_most, evaluate, fewer_than, stop_fires, symmetric_outcomes, validate,
    CohortForm, Eval, Threshold,
};
use admission_model::ritual::{fail_fast, FailFast};

fn results(spec: &[(&str, u64)]) -> Vec<String> {
    spec.iter()
        .flat_map(|(r, k)| std::iter::repeat_n((*r).to_string(), *k as usize))
        .collect()
}

#[test]
fn at_least_and_fewer_than_are_exact_complements_for_every_n() {
    let mut thresholds: Vec<Threshold> = (0..=12).map(Threshold::Count).collect();
    for p in [0, 1, 2, 10, 33, 50, 66, 67, 75, 98, 99, 100] {
        thresholds.push(Threshold::Percent { num: p, den: 1 });
    }
    thresholds.push(Threshold::parse("66.5%"));
    thresholds.push(Threshold::parse("33.333%"));
    for t in &thresholds {
        for n in 0..=200u64 {
            for count in 0..=n {
                let r = results(&[("yes", count), ("no", n - count)]);
                let a = CohortForm::AtLeast(t.clone(), vec!["yes".into()]).holds(&r, false);
                let f = CohortForm::FewerThan(t.clone(), vec!["yes".into()]).holds(&r, false);
                assert!(
                    a ^ f,
                    "{t:?} n={n} count={count}: at-least {a} fewer-than {f}"
                );
            }
        }
    }
}

#[test]
fn tolerate_two_percent_boundaries() {
    let t = Threshold::parse("2%");
    assert!(
        !t.exceeded(2, 100) && t.exceeded(3, 100),
        "n=100: the third stops it"
    );
    assert!(
        !t.exceeded(1, 50) && t.exceeded(2, 50),
        "n=50: the second does"
    );
    assert!(
        !t.exceeded(0, 10) && t.exceeded(1, 10),
        "n=10: the first does"
    );
    assert!(!t.exceeded(0, 0));
}

#[test]
fn exact_rational_boundaries_three_members() {
    // 66% of 3 is 1.98 → 2 needed; 67% of 3 is 2.01 → 3 needed.
    assert!(Threshold::parse("66%").at_least(2, 3));
    assert!(!Threshold::parse("67%").at_least(2, 3));
    assert!(Threshold::parse("67%").at_least(3, 3));
    assert!(Threshold::parse("66.5%").at_least(2, 3));
    assert!(!Threshold::parse("66.7%").at_least(2, 3));
}

#[test]
fn precedence_stopped_then_empty_then_counts() {
    let o = vec![
        ("pass".to_string(), all("pass")),
        ("none".to_string(), CohortForm::Empty),
        ("fail".to_string(), CohortForm::Stopped),
    ];
    assert_eq!(
        evaluate(&o, &[], false),
        Eval::Outcome(1),
        "empty takes precedence at n = 0"
    );
    assert_eq!(
        evaluate(&o, &results(&[("pass", 2)]), true),
        Eval::Outcome(2),
        "stopped first"
    );
    assert_eq!(
        evaluate(&o, &results(&[("pass", 2)]), false),
        Eval::Outcome(0)
    );
    let no_empty = vec![
        ("pass".to_string(), all("pass")),
        ("fail".to_string(), CohortForm::Stopped),
    ];
    assert_eq!(
        evaluate(&no_empty, &[], false),
        Eval::Outcome(0),
        "`all` holds vacuously at n = 0"
    );
}

#[test]
fn all_and_any_at_zero() {
    assert!(all("x").holds(&[], false));
    assert!(!any_of("x").holds(&[], false));
    assert!(
        !fewer_than("100%", &["x"]).holds(&[], false),
        "code_review_results: changes is false at n = 0"
    );
}

#[test]
fn specimen_cohorts_are_exclusive_for_every_feasible_n() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    // §2.4 reviewers, n = 3.
    let reviewers = vec![
        ("approve".into(), at_least("2", &["approve"])),
        ("changes".into(), fewer_than("2", &["approve"])),
    ];
    let v = validate(
        &reviewers,
        &[3],
        &s(&["approve", "changes", "execution_failed"]),
        None,
        false,
    );
    assert!(v.overlaps.is_empty() && v.gaps.is_empty(), "{v:?}");
    // §2.4 votes, n = 0..=100.
    let ns: Vec<u64> = (0..=100).collect();
    let votes = vec![
        ("accept".into(), at_least("75%", &["yes"])),
        ("reject".into(), fewer_than("75%", &["yes"])),
    ];
    let v = validate(
        &votes,
        &ns,
        &s(&["yes", "no", "execution_failed"]),
        None,
        false,
    );
    assert!(v.overlaps.is_empty() && v.gaps.is_empty(), "{v:?}");
    // §2.3 code_review_results, n = 0..=ceiling.
    let crr = vec![
        ("approved".into(), all("approve")),
        ("changes".into(), fewer_than("100%", &["approve"])),
    ];
    let v = validate(
        &crr,
        &ns,
        &s(&["approve", "changes", "execution_failed"]),
        None,
        false,
    );
    assert!(v.overlaps.is_empty() && v.gaps.is_empty(), "{v:?}");
    assert_eq!(
        v.vacuous_at_zero,
        vec!["approved".to_string()],
        "reported, not refused"
    );
    // §2.4 shards with fail-fast tolerance.
    let ff = fail_fast(
        &["fail", "execution_failed", "contract_failed"],
        Threshold::parse("2%"),
    )
    .unwrap();
    let shards = vec![
        ("pass".into(), at_least("98%", &["pass"])),
        ("fail".into(), CohortForm::Stopped),
    ];
    let v = validate(
        &shards,
        &ns,
        &s(&["pass", "fail", "execution_failed", "input_conflicted"]),
        Some(&ff),
        false,
    );
    assert!(v.overlaps.is_empty(), "{v:?}");
}

#[test]
fn coverage_report_names_input_conflicted_gap() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let ff = fail_fast(
        &["fail", "execution_failed", "contract_failed"],
        Threshold::parse("2%"),
    )
    .unwrap();
    let shards = vec![
        ("pass".into(), at_least("98%", &["pass"])),
        ("fail".into(), CohortForm::Stopped),
    ];
    let v = validate(
        &shards,
        &[100],
        &s(&["pass", "fail", "input_conflicted"]),
        Some(&ff),
        false,
    );
    assert!(
        v.uncounted.contains(&"input_conflicted".to_string()),
        "{v:?}"
    );
    let gap = BTreeMap::from([
        ("fail".to_string(), 2),
        ("input_conflicted".to_string(), 1),
        ("pass".to_string(), 97),
    ]);
    assert!(
        v.gaps.iter().any(|(n, g)| *n == 100 && *g == gap),
        "the plan's own example gap: {:?}",
        &v.gaps[..v.gaps.len().min(5)]
    );
}

#[test]
fn rev2_at_most_overlaps_at_zero_and_leaves_gaps() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let o = vec![
        ("approve".into(), at_least("50%", &["yes"])),
        ("reject".into(), at_most("50%", &["yes"])),
    ];
    let ns: Vec<u64> = (0..=10).collect();
    let v = validate(&o, &ns, &s(&["yes", "no"]), None, true);
    assert!(
        v.overlaps.iter().any(|(n, _, _)| *n == 0),
        "overlap at n = 0: {v:?}"
    );
    let o2 = vec![
        ("approve".into(), at_least("50%", &["yes"])),
        ("reject".into(), at_most("49%", &["yes"])),
    ];
    let v2 = validate(&o2, &[200], &s(&["yes", "no"]), None, true);
    assert!(!v2.gaps.is_empty(), "gap at n = 200, count 99: {v2:?}");
    let v3 = validate(&o, &ns, &s(&["yes", "no"]), None, false);
    assert_eq!(
        v3.removed,
        vec!["reject".to_string()],
        "revision 3 refuses at-most"
    );
}

#[test]
fn rev2_completed_passes_contract_failed() {
    let r = results(&[("approve", 2), ("contract_failed", 1)]);
    assert!(
        CohortForm::Completed.holds(&r, false),
        "\"completed\" passed a contract_failed member"
    );
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let o = vec![
        ("done".into(), CohortForm::Completed),
        ("other".into(), CohortForm::Empty),
    ];
    assert_eq!(
        validate(&o, &[3], &s(&["approve"]), None, false).removed,
        vec!["done".to_string()]
    );
}

#[test]
fn stop_fires_against_full_membership() {
    let ff: FailFast = fail_fast(&["fail"], Threshold::parse("2%")).unwrap();
    assert!(!stop_fires(
        &ff,
        &results(&[("fail", 2), ("pass", 10)]),
        100
    ));
    assert!(
        stop_fires(&ff, &results(&[("fail", 3)]), 100),
        "n is the full membership, not the settled count"
    );
}

#[test]
fn symmetric_fail_fast_at_100_is_order_free() {
    let ff = fail_fast(
        &["fail", "execution_failed", "contract_failed"],
        Threshold::parse("2%"),
    )
    .unwrap();
    let o = vec![
        ("pass".into(), at_least("98%", &["pass"])),
        ("fail".into(), CohortForm::Stopped),
    ];
    let cases: Vec<(BTreeMap<String, u64>, Eval)> = vec![
        (
            BTreeMap::from([("pass".into(), 98), ("fail".into(), 2)]),
            Eval::Outcome(0),
        ),
        (
            BTreeMap::from([("pass".into(), 97), ("fail".into(), 3)]),
            Eval::Outcome(1),
        ),
        (
            BTreeMap::from([
                ("pass".into(), 97),
                ("fail".into(), 2),
                ("input_conflicted".into(), 1),
            ]),
            Eval::Unmatched,
        ),
        (BTreeMap::from([("pass".into(), 100)]), Eval::Outcome(0)),
        (BTreeMap::from([("fail".into(), 100)]), Eval::Outcome(1)),
    ];
    for (oracle, want) in cases {
        let (got, states) = symmetric_outcomes(&o, Some(&ff), &oracle);
        eprintln!("symmetric {oracle:?}: {states} reduced states");
        assert_eq!(got, BTreeSet::from([want.clone()]), "{oracle:?}");
    }
    // n = 50 and n = 10 boundaries.
    let (g50, _) = symmetric_outcomes(
        &o,
        Some(&ff),
        &BTreeMap::from([("pass".into(), 48), ("fail".into(), 2)]),
    );
    assert_eq!(g50, BTreeSet::from([Eval::Outcome(1)]));
    let (g10, _) = symmetric_outcomes(
        &o,
        Some(&ff),
        &BTreeMap::from([("pass".into(), 9), ("fail".into(), 1)]),
    );
    assert_eq!(g10, BTreeSet::from([Eval::Outcome(1)]));
}
