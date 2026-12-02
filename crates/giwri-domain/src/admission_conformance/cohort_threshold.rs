//! Exact threshold boundaries used by groups and Gathers.
use giwri_domain::CountThreshold;

#[test]
fn percentages_use_the_full_membership_for_stop_tolerance() {
    let two_percent = CountThreshold::fraction(2, 100).unwrap();
    for (n, tolerated, stopping) in [(100, 2, 3), (50, 1, 2), (10, 0, 1)] {
        assert!(!two_percent.exceeded(tolerated, n));
        assert!(two_percent.exceeded(stopping, n));
    }
}

#[test]
fn fractions_are_exact_and_complementary_at_boundaries() {
    let sixty_six = CountThreshold::fraction(66, 100).unwrap();
    let sixty_seven = CountThreshold::fraction(67, 100).unwrap();
    assert!(sixty_six.at_least(2, 3));
    assert!(!sixty_seven.at_least(2, 3));
    for n in [0, 1, 3, u64::MAX] {
        for count in [0, n / 2, n] {
            assert_ne!(
                sixty_seven.at_least(count, n),
                sixty_seven.fewer_than(count, n)
            );
        }
    }
}

#[test]
fn integer_thresholds_and_invalid_fractions() {
    let two = CountThreshold::count(2);
    assert!(!two.at_least(1, 10));
    assert!(two.at_least(2, 10));
    assert!(!two.exceeded(2, 10));
    assert!(two.exceeded(3, 10));
    assert!(CountThreshold::fraction(1, 0).is_none());
    assert!(!CountThreshold::fraction(101, 100).unwrap().at_least(3, 3));
}

#[test]
fn products_are_exact_at_the_u64_limit() {
    let almost_all = CountThreshold::fraction(u64::MAX - 1, u64::MAX).unwrap();
    assert!(almost_all.at_least(u64::MAX - 1, u64::MAX));
    assert!(!almost_all.exceeded(u64::MAX - 1, u64::MAX));
    assert!(almost_all.exceeded(u64::MAX, u64::MAX));
    assert!(!almost_all.at_least(u64::MAX - 2, u64::MAX));
}

#[test]
fn decimal_percent_handles_large_membership_and_zero_exactly() {
    let hundred = CountThreshold::percentage("100.000000000000000000000%").unwrap();
    assert!(hundred.at_least(u64::MAX, u64::MAX));
    assert!(!hundred.at_least(u64::MAX - 1, u64::MAX));
    assert!(!hundred.exceeded(0, 0));
    let tiny = CountThreshold::percentage("0.000000000000000000000000001%").unwrap();
    assert!(!tiny.at_least(0, u64::MAX));
    assert!(tiny.at_least(1, u64::MAX));
    assert!(CountThreshold::percentage("1.2.3%").is_none());
}

#[test]
fn a_share_of_an_empty_cohort_never_holds_and_its_complement_always_does() {
    for share in [
        CountThreshold::fraction(1, 1).unwrap(),
        CountThreshold::fraction(1, 3).unwrap(),
        CountThreshold::percentage("75%").unwrap(),
        CountThreshold::percentage("0.5%").unwrap(),
    ] {
        assert!(!share.at_least(0, 0));
        assert!(share.fewer_than(0, 0));
    }
    assert!(!CountThreshold::count(1).at_least(0, 0));
    assert!(
        CountThreshold::count(0).at_least(0, 0),
        "a count does not imply a member"
    );
}

#[test]
fn zero_thresholds_are_recognised_in_every_spelling() {
    for zero in [
        CountThreshold::count(0),
        CountThreshold::fraction(0, 7).unwrap(),
        CountThreshold::percentage("0%").unwrap(),
        CountThreshold::percentage("0.000%").unwrap(),
    ] {
        assert!(zero.is_zero());
    }
    for nonzero in [
        CountThreshold::count(1),
        CountThreshold::fraction(1, 7).unwrap(),
        CountThreshold::percentage("0.001%").unwrap(),
    ] {
        assert!(!nonzero.is_zero());
    }
}
