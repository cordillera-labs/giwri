use giwri_ritual::AdmissionSkeleton;
use std::collections::BTreeSet;

fn set(values: &[&'static str]) -> BTreeSet<&'static str> {
    values.iter().copied().collect()
}

#[test]
fn removes_only_strict_ancestors_and_keeps_parallel_requirements() {
    let graph = AdmissionSkeleton::new(
        set(&["a", "b", "c", "d"]),
        &[("a", "b"), ("a", "c"), ("b", "d"), ("c", "d")],
    )
    .unwrap();
    assert_eq!(
        graph.frontier(&set(&["a", "b", "c"])).unwrap(),
        set(&["b", "c"])
    );
    assert_eq!(
        graph.frontier(&set(&["a", "b", "c", "d"])).unwrap(),
        set(&["d"])
    );
}

#[test]
fn decision_point_uses_atoms_without_previous_state() {
    let graph = AdmissionSkeleton::new(
        set(&["review", "decide", "fold"]),
        &[("review", "decide"), ("decide", "fold")],
    )
    .unwrap();
    let frontiers = graph
        .again_frontiers(&set(&["decide"]), &set(&["fold"]))
        .unwrap();
    assert_eq!(frontiers.decision, set(&["decide"]));
    assert_eq!(frontiers.admission, set(&["fold"]));
}

#[test]
fn rejects_cycles_and_unknown_nodes() {
    assert!(AdmissionSkeleton::new(set(&["a", "b"]), &[("a", "b"), ("b", "a")]).is_err());
    assert!(AdmissionSkeleton::new(set(&["a"]), &[("a", "b")]).is_err());
    let graph = AdmissionSkeleton::new(set(&["a"]), &[]).unwrap();
    assert!(graph.frontier(&set(&["missing"])).is_err());
    assert!(graph.frontier(&BTreeSet::new()).unwrap().is_empty());
}

#[test]
fn an_edge_naming_an_undeclared_node_is_refused() {
    use giwri_ritual::SkeletonError;
    assert_eq!(
        AdmissionSkeleton::new(set(&["a"]), &[("a", "b")]),
        Err(SkeletonError::UnknownNode("b"))
    );
    assert_eq!(
        AdmissionSkeleton::new(set(&["b"]), &[("a", "b")]),
        Err(SkeletonError::UnknownNode("a"))
    );
}

#[test]
fn an_acyclic_skeleton_keeps_every_reachable_descendant() {
    let graph = AdmissionSkeleton::new(set(&["a", "b", "c"]), &[("a", "b"), ("b", "c")]).unwrap();
    assert_eq!(graph.frontier(&set(&["a", "c"])).unwrap(), set(&["c"]));
}
