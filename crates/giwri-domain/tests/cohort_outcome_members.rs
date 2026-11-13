//! A multi-label member is one occurrence, not a bag of independent votes.
use giwri_domain::{
    CohortForm, CohortSelection, CountThreshold, select_cohort_outcome_members,
};

fn cases<'a>() -> [CohortForm<'a>; 2] {
    [
        CohortForm::AtLeast {
            threshold: CountThreshold::count(2),
            of: &["auth_changed", "api_changed"],
        },
        CohortForm::FewerThan {
            threshold: CountThreshold::count(2),
            of: &["auth_changed", "api_changed"],
        },
    ]
}

#[test]
fn one_double_labelled_member_still_casts_only_one_vote() {
    let both: &[&str] = &["api_changed", "auth_changed"];
    assert_eq!(
        select_cohort_outcome_members(&cases(), &[both], false),
        CohortSelection::Matched(1),
    );
}

#[test]
fn two_members_count_two_even_when_one_has_both_labels() {
    let both: &[&str] = &["api_changed", "auth_changed"];
    let api: &[&str] = &["api_changed"];
    let failed: &[&str] = &["execution_failed"];
    assert_eq!(
        select_cohort_outcome_members(&cases(), &[both, api, failed], false),
        CohortSelection::Matched(0),
    );
    assert_eq!(
        select_cohort_outcome_members(&cases(), &[failed, both, api], false),
        CohortSelection::Matched(0),
    );
}

#[test]
fn failure_and_successful_empty_outcomes_are_distinct_members_in_denominator() {
    let both: &[&str] = &["api_changed", "auth_changed"];
    let empty: &[&str] = &[];
    let failed: &[&str] = &["contract_failed"];
    assert_eq!(
        select_cohort_outcome_members(&cases(), &[both, empty, failed], false),
        CohortSelection::Matched(1),
    );
}

#[test]
fn stopped_and_empty_population_keep_existing_precedence() {
    let forms = [
        CohortForm::AtLeast {
            threshold: CountThreshold::count(0),
            of: &["pass"],
        },
        CohortForm::Empty,
        CohortForm::Stopped,
    ];
    let none: &[&str] = &[];
    assert_eq!(
        select_cohort_outcome_members(&forms, &[], false),
        CohortSelection::Matched(1),
    );
    assert_eq!(
        select_cohort_outcome_members(&forms, &[none], true),
        CohortSelection::Matched(2),
    );
}
