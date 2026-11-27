//! Cohort results are every outcome that holds over complete,
//! order-independent member results.
use giwri_domain::{CohortForm, CountThreshold, select_cohort_outcomes};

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
    let approve: &[&str] = &["approve", "resolved"];
    let crash: &[&str] = &["execution_failed"];
    for results in [
        [approve, crash, approve],
        [crash, approve, approve],
        [approve, approve, crash],
    ] {
        assert_eq!(select_cohort_outcomes(&choices, &results, false), [0]);
    }
    assert_eq!(
        select_cohort_outcomes(&choices, &[approve, crash, &["contract_failed"]], false),
        [1]
    );
}

#[test]
fn a_stop_selects_only_stopped_and_vacuous_co_holds() {
    let choices = [
        CohortForm::AtLeast {
            threshold: CountThreshold::fraction(1, 1).unwrap(),
            of: &["pass"],
        },
        CohortForm::FewerThan {
            threshold: CountThreshold::fraction(1, 1).unwrap(),
            of: &["pass"],
        },
        CohortForm::Vacuous,
        CohortForm::Stopped,
    ];
    let pass: &[&str] = &["pass", "resolved"];
    assert_eq!(
        select_cohort_outcomes(&choices, &[], false),
        [1, 2],
        "a fraction is false at n = 0, so the rejection path holds beside vacuous"
    );
    assert_eq!(
        select_cohort_outcomes(&choices, &[pass, &["cancelled"]], true),
        [3]
    );
    assert_eq!(
        select_cohort_outcomes(&choices[..2], &[pass], true),
        [] as [usize; 0],
        "a stop with stopped undeclared selects nothing"
    );
}

#[test]
fn overlapping_outcomes_all_hold_and_none_holding_is_empty() {
    let choices = [
        CohortForm::AtLeast {
            threshold: CountThreshold::count(2),
            of: &["pass"],
        },
        CohortForm::AtLeast {
            threshold: CountThreshold::count(1),
            of: &["pass", "execution_failed"],
        },
    ];
    let pass: &[&str] = &["pass", "resolved"];
    assert_eq!(
        select_cohort_outcomes(&choices, &[&["fail", "resolved"]], false),
        [] as [usize; 0]
    );
    assert_eq!(
        select_cohort_outcomes(&choices, &[pass, pass], false),
        [0, 1]
    );
    assert_eq!(
        select_cohort_outcomes(&choices, &[&["execution_failed"]], false),
        [1]
    );
}

#[test]
fn a_member_with_several_matching_names_counts_once() {
    let two = [CohortForm::AtLeast {
        threshold: CountThreshold::count(2),
        of: &["auth", "api"],
    }];
    let both: &[&str] = &["api", "auth", "resolved"];
    assert_eq!(
        select_cohort_outcomes(&two, &[both], false),
        [] as [usize; 0]
    );
    assert_eq!(
        select_cohort_outcomes(&two, &[both, &["api", "resolved"]], false),
        [0]
    );
}
