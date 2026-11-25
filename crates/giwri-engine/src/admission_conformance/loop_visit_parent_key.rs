use giwri_domain::{RecordId, RecordKind};
use giwri_engine::LoopVisitKey;
use giwri_grammar::Name;

fn id(kind: RecordKind, suffix: &str) -> RecordId {
    format!(
        "{}:01890f3e-7c00-7000-8000-0000000000{suffix}",
        kind.keyword()
    )
    .parse()
    .unwrap()
}

#[test]
fn same_inner_loop_ordinal_under_distinct_parent_visits_has_distinct_keys() {
    let scope = id(RecordKind::ExecutionContinuation, "02");
    let parent_a = id(RecordKind::LoopVisit, "23");
    let parent_b = id(RecordKind::LoopVisit, "24");
    let entry = Name::new("review").unwrap();
    let under_a = LoopVisitKey::new(scope, entry.clone(), Some(parent_a), 1);
    let under_b = LoopVisitKey::new(scope, entry, Some(parent_b), 1);

    assert_ne!(under_a, under_b);
    assert_eq!(under_a.parent_visit(), Some(parent_a));
    assert_eq!(under_b.parent_visit(), Some(parent_b));
    assert_eq!(
        under_a,
        LoopVisitKey::new(scope, Name::new("review").unwrap(), Some(parent_a), 1)
    );
    let root = LoopVisitKey::new(scope, Name::new("review").unwrap(), None, 1);
    assert_ne!(root, under_a);
    assert_eq!(root.parent_visit(), None);
    assert!(!root.is_legacy_unqualified());
}
