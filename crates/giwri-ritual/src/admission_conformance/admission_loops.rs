use giwri_ritual::{AdmissionSkeleton, LoopDeclaration, LoopForestError, compute_loop_forest};
use std::collections::BTreeSet;

fn set(values: &[&'static str]) -> BTreeSet<&'static str> {
    values.iter().copied().collect()
}
fn declaration(entry: &'static str, back: &[&'static str]) -> LoopDeclaration<&'static str> {
    LoopDeclaration {
        entry,
        back_producers: set(back),
    }
}

#[test]
fn nested_membership_includes_inner_continuation_only_branch() {
    let graph = AdmissionSkeleton::new(
        set(&["outer", "inner", "gate", "fold", "outgate"]),
        &[
            ("outer", "inner"),
            ("inner", "gate"),
            ("gate", "fold"),
            ("gate", "outgate"),
        ],
    )
    .unwrap();
    let loops = compute_loop_forest(
        &graph,
        &[
            declaration("outer", &["outgate"]),
            declaration("inner", &["fold"]),
        ],
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(
        loops[0].members,
        set(&["outer", "inner", "gate", "fold", "outgate"])
    );
    assert_eq!(loops[1].members, set(&["inner", "gate", "fold"]));
    assert_eq!(loops[1].parent, Some("outer"));
}

#[test]
fn accepts_sequential_siblings_and_refuses_parallel_siblings() {
    let nodes = set(&["a", "a_end", "b", "b_end"]);
    let sequential = AdmissionSkeleton::new(
        nodes.clone(),
        &[("a", "a_end"), ("a_end", "b"), ("b", "b_end")],
    )
    .unwrap();
    let declarations = [declaration("a", &["a_end"]), declaration("b", &["b_end"])];
    assert!(compute_loop_forest(&sequential, &declarations, &BTreeSet::new()).is_ok());
    let parallel = AdmissionSkeleton::new(nodes, &[("a", "a_end"), ("b", "b_end")]).unwrap();
    assert!(matches!(
        compute_loop_forest(&parallel, &declarations, &BTreeSet::new()),
        Err(LoopForestError::ParallelSiblings { .. })
    ));
}

#[test]
fn refuses_unreachable_back_producers_and_missing_back_edges() {
    let graph = AdmissionSkeleton::new(set(&["entry", "outside"]), &[]).unwrap();
    assert!(matches!(
        compute_loop_forest(
            &graph,
            &[declaration("entry", &["outside"])],
            &BTreeSet::new()
        ),
        Err(LoopForestError::BackProducerOutside { .. })
    ));
    assert!(matches!(
        compute_loop_forest(&graph, &[declaration("entry", &[])], &BTreeSet::new()),
        Err(LoopForestError::NoBackDependency { .. })
    ));
}

#[test]
fn refuses_overlapping_non_nested_loops_and_duplicate_entries() {
    let graph = AdmissionSkeleton::new(
        set(&["a", "b", "shared", "a_end", "b_end"]),
        &[
            ("a", "shared"),
            ("b", "shared"),
            ("shared", "a_end"),
            ("shared", "b_end"),
        ],
    )
    .unwrap();
    let overlapping = [declaration("a", &["a_end"]), declaration("b", &["b_end"])];
    assert!(matches!(
        compute_loop_forest(&graph, &overlapping, &BTreeSet::new()),
        Err(LoopForestError::Overlapping { .. })
    ));
    let duplicate = [declaration("a", &["a_end"]), declaration("a", &["a_end"])];
    assert!(matches!(
        compute_loop_forest(&graph, &duplicate, &BTreeSet::new()),
        Err(LoopForestError::DuplicateEntry("a"))
    ));
}

#[test]
fn optional_forward_edges_do_not_expand_required_skeleton_membership() {
    let nodes = set(&["entry", "gate", "optional_producer"]);
    let required = AdmissionSkeleton::new(
        nodes.clone(),
        &[("entry", "gate"), ("entry", "optional_producer")],
    )
    .unwrap();
    let full = AdmissionSkeleton::new(
        nodes,
        &[
            ("entry", "gate"),
            ("entry", "optional_producer"),
            ("optional_producer", "gate"),
        ],
    )
    .unwrap();
    let loops = giwri_ritual::compute_loop_forest_from_skeletons(
        &required,
        &full,
        &[declaration("entry", &["gate"])],
        &BTreeSet::new(),
    )
    .unwrap();
    assert_eq!(loops[0].members, set(&["entry", "gate"]));
}

#[test]
fn rejects_inconsistent_required_and_final_skeletons() {
    let required = AdmissionSkeleton::new(set(&["a", "b"]), &[("a", "b")]).unwrap();
    let final_graph = AdmissionSkeleton::new(set(&["a", "b"]), &[]).unwrap();
    assert!(matches!(
        giwri_ritual::compute_loop_forest_from_skeletons(
            &required,
            &final_graph,
            &[],
            &BTreeSet::new()
        ),
        Err(LoopForestError::InconsistentSkeletons)
    ));
}

#[test]
fn a_declaration_naming_an_unknown_node_is_refused() {
    let graph = AdmissionSkeleton::new(set(&["entry", "body"]), &[("entry", "body")]).unwrap();
    for (declarations, unknown) in [
        (vec![declaration("missing", &["body"])], "missing"),
        (vec![declaration("entry", &["missing"])], "missing"),
    ] {
        assert_eq!(
            compute_loop_forest(&graph, &declarations, &BTreeSet::new()),
            Err(LoopForestError::UnknownNode(unknown))
        );
    }
}
