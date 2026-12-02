use giwri_ritual::{AdmissionSkeleton, SkeletonError};
use std::collections::BTreeSet;

#[test]
fn required_skeleton_rejects_a_self_dependency() {
    assert_eq!(
        AdmissionSkeleton::new(BTreeSet::from(["summon"]), &[("summon", "summon")]),
        Err(SkeletonError::Cycle("summon")),
    );
}
