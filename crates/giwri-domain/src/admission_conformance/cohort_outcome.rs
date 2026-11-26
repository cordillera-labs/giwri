//! Cohort results are chosen over complete, order-independent member results.
use giwri_domain::{CohortForm, CohortSelection, CountThreshold, select_cohort_outcome};

#[test]
fn quorum_ignores_failures_and_is_independent_of_completion_order() {
    let choices = [
        CohortForm::AtLeast {
            threshold: CountThreshold::count(2),
            of: &["approve"],
        },
        CohortForm::FewerThan {
            threshold: CountThreshold::count(2),
            of: &["approve"],
        },
    ];
    for results in [
        ["approve", "execution_failed", "approve"],
        ["execution_failed", "approve", "approve"],
        ["approve", "approve", "execution_failed"],
    ] {
        assert_eq!(
            select_cohort_outcome(&choices, &results, false),
            CohortSelection::Matched(0)
        );
    }
    assert_eq!(
        select_cohort_outcome(
            &choices,
            &["approve", "execution_failed", "contract_failed"],
            false
        ),
        CohortSelection::Matched(1)
    );
}

#[test]
fn stop_and_empty_take_precedence_over_count_forms() {
    let choices = [
        CohortForm::AtLeast {
            threshold: CountThreshold::fraction(1, 1).unwrap(),
            of: &["pass"],
        },
        CohortForm::Empty,
        CohortForm::Stopped,
    ];
    assert_eq!(
        select_cohort_outcome(&choices, &[], false),
        CohortSelection::Matched(1)
    );
    assert_eq!(
        select_cohort_outcome(&choices, &["pass", "cancelled"], true),
        CohortSelection::Matched(2)
    );
    assert_eq!(
        select_cohort_outcome(&choices[..2], &["pass"], true),
        CohortSelection::Unmatched
    );
    assert_eq!(
        select_cohort_outcome(&choices[..1], &[], false),
        CohortSelection::Matched(0)
    );
}

#[test]
fn unmatched_and_overlapping_outcomes_remain_distinct() {
    let choices = [
        CohortForm::AtLeast {
            threshold: CountThreshold::count(2),
            of: &["pass"],
        },
        CohortForm::AtLeast {
            threshold: CountThreshold::count(1),
            of: &["pass"],
        },
    ];
    assert_eq!(
        select_cohort_outcome(&choices, &["fail"], false),
        CohortSelection::Unmatched
    );
    assert_eq!(
        select_cohort_outcome(&choices, &["pass", "pass"], false),
        CohortSelection::Overlapping(vec![0, 1])
    );
}

#[test]
fn special_forms_hold_only_on_their_own_condition() {
    let forms = [
        CohortForm::Empty,
        CohortForm::Stopped,
        CohortForm::AtLeast {
            threshold: CountThreshold::count(1),
            of: &["approve"],
        },
    ];
    assert_eq!(
        select_cohort_outcome(&forms, &["approve"], false),
        CohortSelection::Matched(2)
    );
    assert_eq!(
        select_cohort_outcome(&forms, &["reject"], false),
        CohortSelection::Unmatched
    );
    assert_eq!(
        select_cohort_outcome(&forms, &[], false),
        CohortSelection::Matched(0)
    );
    assert_eq!(
        select_cohort_outcome(&forms, &["approve"], true),
        CohortSelection::Matched(1)
    );
}
