//! Exact percentage boundaries from the consumer cohort count rules.
use giwri_domain::CountThreshold;

#[test]
fn seventy_five_percent_uses_exact_full_membership_arithmetic() {
    let threshold = CountThreshold::percentage("75%").expect("valid authored percentage");

    // At n = 4, three is exactly 75%; two is below it.
    assert!(threshold.at_least(3, 4));
    assert!(!threshold.at_least(2, 4));
    assert!(threshold.fewer_than(2, 4));
    assert!(!threshold.fewer_than(3, 4));

    // At n = 3, 75% is 2.25 members: no rounding admits two, while three clears it.
    assert!(!threshold.at_least(2, 3));
    assert!(threshold.at_least(3, 3));
    assert!(threshold.fewer_than(2, 3));
    assert!(!threshold.fewer_than(3, 3));
}
