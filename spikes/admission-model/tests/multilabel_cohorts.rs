//! Multi-label cohort soundness: one member contributes at most one vote.
//! The legacy scalar result corpus is preserved through compatibility APIs.
use admission_model::cohort::{
    at_least, evaluate, evaluate_members, fewer_than, stop_fires_members,
    symmetric_outcomes_members, validate_members, CohortForm, Eval, Threshold,
};

fn set(v: &[&str]) -> Eval {
    v.iter().map(|x| (*x).to_string()).collect()
}
use admission_model::ritual::{Disp, FailFast, ResultSpec};

fn successful(labels: &[&str]) -> ResultSpec {
    ResultSpec {
        disp: Disp::Resolved,
        outcome: None,
        outcomes: labels.iter().map(|s| (*s).into()).collect(),
        detail: None,
        slots: vec![],
        evidence: vec![],
    }
}

fn cases() -> Vec<(String, CohortForm)> {
    vec![
        (
            "two".into(),
            at_least("2", &["auth_changed", "api_changed"]),
        ),
        (
            "fewer".into(),
            fewer_than("2", &["auth_changed", "api_changed"]),
        ),
    ]
}

#[test]
fn two_labels_on_one_member_are_one_vote() {
    let a = successful(&["auth_changed", "api_changed"]).member_labels();
    let b = successful(&[]).member_labels();
    assert_eq!(evaluate_members(&cases(), &[a, b], false), set(&["fewer"]));
    // Compare two distinct members, each with one matching label.
    let a = successful(&["auth_changed"]).member_labels();
    let b = successful(&["api_changed"]).member_labels();
    assert_eq!(evaluate_members(&cases(), &[a, b], false), set(&["two"]));
}

#[test]
fn one_member_with_matching_labels_cannot_trip_tolerance_of_one() {
    let ff = FailFast {
        stop_on: vec!["auth_changed".into(), "api_changed".into()],
        tolerate: Threshold::Count(1),
    };
    let one_member = vec![successful(&["auth_changed", "api_changed"]).member_labels()];
    assert!(!stop_fires_members(&ff, &one_member, 2));
    let two_members = vec![
        successful(&["auth_changed", "api_changed"]).member_labels(),
        successful(&["api_changed"]).member_labels(),
    ];
    assert!(stop_fires_members(&ff, &two_members, 2));
}

#[test]
fn validation_checks_actual_set_memberships_not_joined_label_strings() {
    let alphabet = vec![
        successful(&["auth_changed", "api_changed"]).member_labels(),
        successful(&[]).member_labels(),
        successful(&["auth_changed"]).member_labels(),
        successful(&["api_changed"]).member_labels(),
    ];
    let v = validate_members(&cases(), &[0, 1, 2, 3], &alphabet, None, false);
    assert_eq!(
        v.sets,
        std::collections::BTreeSet::from([set(&["fewer"]), set(&["two"])])
    );
    assert!(v.gaps.is_empty(), "{:?}", v.gaps);
}

#[test]
fn disposition_is_not_an_outcome_and_failure_cannot_vote_as_resolved() {
    let mut failure = successful(&["auth_changed"]);
    failure.disp = Disp::ExecutionFailed;
    assert_eq!(failure.member_labels(), vec!["execution_failed"]);
    assert_eq!(
        successful(&["auth_changed"]).member_labels(),
        vec!["auth_changed", "resolved"],
        "a resolved member also carries its disposition"
    );
    let values = vec![failure.member_labels(), successful(&[]).member_labels()];
    let rules = vec![
        ("failure".into(), at_least("1", &["execution_failed"])),
        ("no-failure".into(), fewer_than("1", &["execution_failed"])),
    ];
    assert_eq!(evaluate_members(&rules, &values, false), set(&["failure"]));
    assert_eq!(evaluate_members(&cases(), &values, false), set(&["fewer"]));
}

#[test]
fn scalar_cohorts_remain_unchanged() {
    let scalar = vec!["auth_changed".to_string(), "resolved".to_string()];
    let set = scalar.iter().map(|r| vec![r.clone()]).collect::<Vec<_>>();
    assert_eq!(
        evaluate(&cases(), &scalar, false),
        evaluate_members(&cases(), &set, false)
    );
}

#[test]
fn symmetry_reduced_settlement_order_does_not_double_count_multilabel_member() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut oracle = BTreeMap::new();
    oracle.insert(
        successful(&["auth_changed", "api_changed"]).member_labels(),
        1,
    );
    oracle.insert(successful(&[]).member_labels(), 1);
    let (outcomes, visited) = symmetric_outcomes_members(&cases(), None, &oracle);
    assert!(visited >= 2, "must explore distinct settlement states");
    assert_eq!(outcomes, BTreeSet::from([set(&["fewer"])]));
}
