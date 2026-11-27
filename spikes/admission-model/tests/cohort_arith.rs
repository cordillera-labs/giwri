//! Property 8: cohort arithmetic for every feasible n.

use std::collections::{BTreeMap, BTreeSet};

use admission_model::cohort::{
    all, any_of, at_least, at_most, evaluate, fewer_than, stop_fires, symmetric_outcomes, validate,
    CohortForm, Eval, Threshold,
};

fn set(v: &[&str]) -> Eval {
    v.iter().map(|x| (*x).to_string()).collect()
}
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
fn a_stop_forces_stopped_and_vacuous_co_holds_with_counts() {
    let o = vec![
        ("pass".to_string(), all("pass")),
        ("short".to_string(), fewer_than("100%", &["pass"])),
        ("none".to_string(), CohortForm::Vacuous),
        ("fail".to_string(), CohortForm::Stopped),
    ];
    assert_eq!(
        evaluate(&o, &[], false),
        set(&["none", "short"]),
        "vacuous holds alongside the rejection path at n = 0"
    );
    assert_eq!(
        evaluate(&o, &results(&[("pass", 2)]), true),
        set(&["fail"]),
        "after a stop only stopped holds; count forms are not evaluated"
    );
    assert_eq!(
        evaluate(&o, &results(&[("pass", 2)]), false),
        set(&["pass"])
    );
    let no_stopped = vec![
        ("pass".to_string(), all("pass")),
        ("none".to_string(), CohortForm::Vacuous),
    ];
    assert_eq!(
        evaluate(&no_stopped, &results(&[("pass", 2)]), true),
        set(&[]),
        "a stop with stopped undeclared resolves with the empty set"
    );
    assert_eq!(
        evaluate(&no_stopped[..1], &[], false),
        set(&[]),
        "`all` no longer holds vacuously at n = 0"
    );
}

#[test]
fn all_and_any_at_zero() {
    assert!(
        !all("x").holds(&[], false),
        "all implies at least one member"
    );
    assert!(!any_of("x").holds(&[], false));
    assert!(
        fewer_than("100%", &["x"]).holds(&[], false),
        "code_review_results: changes is true at n = 0"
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
    assert!(v.gaps.is_empty(), "{v:?}");
    assert_eq!(
        v.sets,
        BTreeSet::from([set(&["approve"]), set(&["changes"])])
    );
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
    assert!(v.gaps.is_empty(), "{v:?}");
    assert_eq!(v.sets, BTreeSet::from([set(&["accept"]), set(&["reject"])]));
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
    assert!(v.gaps.is_empty(), "{v:?}");
    assert_eq!(
        v.sets,
        BTreeSet::from([set(&["approved"]), set(&["changes"])]),
        "n = 0 takes the rejection path, not a vacuous approval"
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
    assert_eq!(
        v.sets,
        BTreeSet::from([set(&[]), set(&["fail"]), set(&["pass"])]),
        "an input conflict below the stop's tolerance resolves with no label"
    );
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
        ("fail+resolved".to_string(), 2),
        ("input_conflicted".to_string(), 1),
        ("pass+resolved".to_string(), 97),
    ]);
    assert!(
        v.gaps.iter().any(|(n, g)| *n == 100 && *g == gap),
        "the plan's own example gap: {:?}",
        &v.gaps[..v.gaps.len().min(5)]
    );
}

#[test]
fn rev2_at_most_overlaps_and_leaves_gaps() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let o = vec![
        ("approve".into(), at_least("50%", &["yes"])),
        ("reject".into(), at_most("50%", &["yes"])),
    ];
    let ns: Vec<u64> = (0..=10).collect();
    let v = validate(&o, &ns, &s(&["yes", "no"]), None, true);
    assert!(
        v.sets.contains(&set(&["approve", "reject"])),
        "both hold at exactly 50%: {v:?}"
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
        ("other".into(), CohortForm::Vacuous),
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
            set(&["pass"]),
        ),
        (
            BTreeMap::from([("pass".into(), 97), ("fail".into(), 3)]),
            set(&["fail"]),
        ),
        (
            BTreeMap::from([
                ("pass".into(), 97),
                ("fail".into(), 2),
                ("input_conflicted".into(), 1),
            ]),
            set(&[]),
        ),
        (BTreeMap::from([("pass".into(), 100)]), set(&["pass"])),
        (BTreeMap::from([("fail".into(), 100)]), set(&["fail"])),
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
    assert_eq!(g50, BTreeSet::from([set(&["fail"])]));
    let (g10, _) = symmetric_outcomes(
        &o,
        Some(&ff),
        &BTreeMap::from([("pass".into(), 9), ("fail".into(), 1)]),
    );
    assert_eq!(g10, BTreeSet::from([set(&["fail"])]));
}

/// Decision 4 of the 2026-11-26 amendment: a percentage `at-least` implies at
/// least one member, and `fewer-than` takes the rejection path at n = 0.
#[test]
fn percentages_at_zero_members_reject_and_stay_complements() {
    for p in [
        "1%", "33.333%", "50%", "66.5%", "75%", "98%", "100%", "150%",
    ] {
        let t = Threshold::parse(p);
        assert!(!t.at_least(0, 0), "{p}: at-least is false at n = 0");
        assert!(!at_least(p, &["yes"]).holds(&[], false), "{p}");
        assert!(fewer_than(p, &["yes"]).holds(&[], false), "{p}");
        for n in 0..=200u64 {
            for count in 0..=n {
                let r = results(&[("yes", count), ("no", n - count)]);
                let a = at_least(p, &["yes"]).holds(&r, false);
                let f = fewer_than(p, &["yes"]).holds(&r, false);
                assert!(
                    a ^ f,
                    "{p} n={n} count={count}: at-least {a} fewer-than {f}"
                );
            }
        }
    }
    // A count threshold is unaffected: `at-least 1` is false at n = 0 anyway.
    assert!(!at_least("1", &["yes"]).holds(&[], false));
    assert!(fewer_than("1", &["yes"]).holds(&[], false));
}

/// Decision 6: `0` and `"0%"` thresholds are trivial and refused.
#[test]
fn trivial_thresholds_are_reported() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let o = vec![
        ("a".into(), at_least("0", &["yes"])),
        ("b".into(), at_least("0%", &["yes"])),
        ("c".into(), fewer_than("0", &["yes"])),
        ("d".into(), fewer_than("0.0%", &["yes"])),
        ("e".into(), at_least("1", &["yes"])),
        ("f".into(), fewer_than("0.5%", &["yes"])),
    ];
    let v = validate(&o, &[2], &s(&["yes", "no"]), None, false);
    assert_eq!(v.trivial, s(&["a", "b", "c", "d"]));
}

/// Typed disposition atoms: `{ disposition = "resolved" }` counts every
/// resolved member whatever its labels, a disposition atom never matches a
/// resolved member, and `cancelled` or an unproducible label in a criterion is
/// reported.
#[test]
fn typed_atoms_count_dispositions_apart_from_labels() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();
    let o = vec![
        ("done".into(), all("resolved")),
        ("broken".into(), any_of("execution_failed")),
    ];
    assert_eq!(evaluate(&o, &s(&["yes", "no"]), false), set(&["done"]));
    assert_eq!(
        evaluate(&o, &s(&["yes", "execution_failed"]), false),
        set(&["broken"])
    );
    let bad = vec![
        ("x".into(), any_of("cancelled")),
        ("y".into(), any_of("maybe")),
    ];
    let ff = fail_fast(&["cancelled"], Threshold::Count(0)).unwrap();
    let v = validate(
        &bad,
        &[2],
        &s(&["yes", "execution_failed"]),
        Some(&ff),
        false,
    );
    assert_eq!(v.cancelled, s(&["x", "stop-on"]));
    assert_eq!(v.unproducible, s(&["maybe"]));
}
