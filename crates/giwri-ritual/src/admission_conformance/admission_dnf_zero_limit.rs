use giwri_ritual::{AdmissionPredicate as P, normalize_admission};

#[test]
fn false_conjunction_fits_a_zero_alternative_budget() {
    let predicate = P::<&str>::All(vec![P::Any(vec![])]);
    assert_eq!(
        normalize_admission(&predicate, 0).unwrap(),
        Vec::<Vec<&str>>::new()
    );
}

#[test]
fn true_conjunction_exceeds_a_zero_alternative_budget() {
    assert!(normalize_admission(&P::<&str>::All(vec![]), 0).is_err());
}
