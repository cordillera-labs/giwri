use super::*;
use giwri_domain::{ClockQuality, ContentDigest};
use std::path::PathBuf;

fn record_id(kind: RecordKind, suffix: &str) -> RecordId {
    format!(
        "{}:01890f3e-7c00-7000-8000-0000000000{suffix}",
        kind.keyword()
    )
    .parse()
    .unwrap()
}

fn graph_instance() -> GraphInstanceRecord {
    GraphInstanceRecord::new(
        record_id(RecordKind::GraphInstance, "01"),
        ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
        None,
        None,
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
        record_id(RecordKind::Capture, "14"),
        ContentDigest::compute(DigestDomain::Tree, b"immutable plan"),
        crate::GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual")),
        ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
        "test",
        "0.1",
        None,
    )
    .unwrap()
}

fn root_continuation(graph_instance: RecordId) -> ExecutionContinuationRecord {
    ExecutionContinuationRecord::root(
        record_id(RecordKind::ExecutionContinuation, "02"),
        graph_instance,
    )
    .unwrap()
}

fn at(ms: i64) -> ObservationTimestamp {
    ObservationTimestamp::new(1_759_500_000_000 + ms, ClockQuality::Unknown)
}

fn visit(parent: Option<RecordId>) -> LoopVisitRecord {
    let instance = graph_instance();
    let continuation = root_continuation(instance.id());
    LoopVisitRecord::first(
        record_id(RecordKind::LoopVisit, "03"),
        &instance,
        &continuation,
        continuation.id(),
        Name::new("review").unwrap(),
        parent,
        4,
        at(123),
    )
    .unwrap()
}

fn next(previous: &LoopVisitRecord, suffix: &str) -> LoopVisitRecord {
    LoopVisitRecord::next(
        record_id(RecordKind::LoopVisit, suffix),
        previous.continuation(),
        previous,
        record_id(RecordKind::AdmissionDecision, "90"),
        at(200),
    )
    .unwrap()
}

/// A root visit, for other modules' transaction tests.
pub(super) fn root_visit() -> LoopVisitRecord {
    let instance = graph_instance();
    let continuation = root_continuation(instance.id());
    LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &instance,
        &continuation,
        continuation.id(),
        Name::new("attempt").unwrap(),
        None,
        3,
        at(123),
    )
    .unwrap()
}

fn body(record: &LoopVisitRecord) -> CanonicalJson {
    CanonicalJson::parse(&record.to_canonical_bytes()).unwrap()
}

fn replace_member(value: &CanonicalJson, name: &str, replacement: CanonicalJson) -> CanonicalJson {
    let mut members = value.members().expect("a record object").to_vec();
    if let Some((_, value)) = members.iter_mut().find(|(member, _)| member == name) {
        *value = replacement;
    } else {
        members.push((name.to_owned(), replacement));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn without_member(value: &CanonicalJson, name: &str) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(
        value
            .members()
            .unwrap()
            .iter()
            .filter(|(member, _)| member != name)
            .cloned()
            .collect(),
    )
}

fn assert_wrong_shape(bytes: &[u8], expected_member: &str) {
    let decoded = LoopVisitRecord::decode(bytes);
    assert!(
        matches!(
            &decoded,
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == expected_member
        ),
        "{decoded:?}"
    );
}

#[test]
fn a_first_visit_has_a_closed_canonical_encoding() {
    let record = visit(None);
    assert_eq!(
        String::from_utf8(record.to_canonical_bytes()).unwrap(),
        concat!(
            r#"{"budget":4,"continuation":"execution_continuation:01890f3e-7c00-7000-8000-000000000002","#,
            r#""cycle_entry":"review","id":"loop_visit:01890f3e-7c00-7000-8000-000000000003","#,
            r#""observed_at":{"clock":"unknown","utc_ms":1759500000123},"ordinal":1,"parent":null,"#,
            r#""schema":2,"scope_continuation":"execution_continuation:01890f3e-7c00-7000-8000-000000000002"}"#
        )
    );
    assert_eq!(
        LoopVisitRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
    assert_eq!(record.parent(), LoopVisitParent::Root);
    assert_eq!(record.budget(), 4);
    assert_eq!(record.observed_at(), at(123));
    assert_eq!(record.previous(), None);
}

#[test]
fn a_nested_visit_persists_its_parent_and_round_trips() {
    let parent = record_id(RecordKind::LoopVisit, "09");
    let record = visit(Some(parent));
    assert_eq!(record.parent(), LoopVisitParent::Visit(parent));
    assert_eq!(record.causal_key().parent_visit(), Some(parent));
    assert_eq!(
        LoopVisitRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
    assert_eq!(visit(None).causal_key().parent_visit(), None);
}

/// Plan §5.5: a visit's key names the lineage's first continuation. A first
/// visit minted after a resume (an inner loop's visit 1 in a later outer
/// visit) is owned by the child continuation and keyed under the root, and
/// that body decodes.
#[test]
fn a_first_visit_minted_after_a_resume_is_keyed_under_the_lineage_root() {
    let instance = graph_instance();
    let root = root_continuation(instance.id());
    let child = ExecutionContinuationRecord::child(
        record_id(RecordKind::ExecutionContinuation, "05"),
        instance.id(),
        root.id(),
        Vec::new(),
    )
    .unwrap();
    let inner = LoopVisitRecord::first(
        record_id(RecordKind::LoopVisit, "06"),
        &instance,
        &child,
        root.id(),
        Name::new("inner").unwrap(),
        Some(record_id(RecordKind::LoopVisit, "07")),
        2,
        at(300),
    )
    .unwrap();
    assert_eq!(inner.continuation(), child.id());
    assert_eq!(inner.scope_continuation(), root.id());
    assert_eq!(inner.causal_key().scope_continuation(), root.id());
    assert_eq!(
        LoopVisitRecord::decode(&inner.to_canonical_bytes()).unwrap(),
        inner
    );
}

#[test]
fn the_causal_key_excludes_identity_owner_and_timestamp() {
    let record = visit(None);
    let mut other = record.clone();
    other.id = record_id(RecordKind::LoopVisit, "33");
    other.continuation = record_id(RecordKind::ExecutionContinuation, "34");
    other.observed_at = at(999);
    assert_eq!(record.causal_key(), other.causal_key());
    let key = record.causal_key();
    assert_eq!(key.cycle_entry().as_str(), "review");
    assert_eq!(key.ordinal(), 1);
    assert_eq!(
        key,
        LoopVisitKey::new(
            record.scope_continuation(),
            Name::new("review").unwrap(),
            None,
            1
        )
    );
    assert_ne!(key, next(&record, "35").causal_key());
}

#[test]
fn a_later_visit_names_its_previous_visit_and_the_again_decision() {
    let first = visit(Some(record_id(RecordKind::LoopVisit, "09")));
    let resumed = record_id(RecordKind::ExecutionContinuation, "36");
    let decision = record_id(RecordKind::AdmissionDecision, "37");
    let second = LoopVisitRecord::next(
        record_id(RecordKind::LoopVisit, "38"),
        resumed,
        &first,
        decision,
        at(400),
    )
    .unwrap();
    assert_eq!(second.ordinal(), 2);
    assert_eq!(second.continuation(), resumed);
    assert_eq!(second.scope_continuation(), first.scope_continuation());
    assert_eq!(second.parent(), first.parent());
    assert_eq!(second.budget(), first.budget());
    assert_eq!(second.cycle_entry(), first.cycle_entry());
    let previous = second.previous().unwrap();
    assert_eq!(previous.visit(), first.id());
    assert_eq!(previous.decision(), decision);
    assert_eq!(
        LoopVisitRecord::decode(&second.to_canonical_bytes()).unwrap(),
        second
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "each constructor refusal stands beside the record it refuses"
)]
fn constructors_refuse_wrong_families_foreign_owners_and_spent_budgets() {
    let instance = graph_instance();
    let continuation = root_continuation(instance.id());
    let first = |id, scope, parent, budget| {
        LoopVisitRecord::first(
            id,
            &instance,
            &continuation,
            scope,
            Name::new("review").unwrap(),
            parent,
            budget,
            at(1),
        )
    };
    let visit_id = record_id(RecordKind::LoopVisit, "40");
    for (refused, member) in [
        (
            first(
                record_id(RecordKind::Activation, "41"),
                continuation.id(),
                None,
                2,
            ),
            "id",
        ),
        (
            first(visit_id, record_id(RecordKind::Capture, "42"), None, 2),
            "scope_continuation",
        ),
        (first(visit_id, continuation.id(), None, 0), "budget"),
        (
            first(visit_id, continuation.id(), None, MAX_LOOP_VISITS + 1),
            "budget",
        ),
        (
            first(visit_id, continuation.id(), Some(visit_id), 2),
            "parent_visit",
        ),
        (
            first(
                visit_id,
                continuation.id(),
                Some(record_id(RecordKind::Activation, "43")),
                2,
            ),
            "parent_visit",
        ),
    ] {
        assert!(
            matches!(&refused, Err(RecordDecodeError::UnexpectedShape { member: found, .. }) if found == member),
            "{refused:?}"
        );
    }
    let foreign = ExecutionContinuationRecord::root(
        record_id(RecordKind::ExecutionContinuation, "44"),
        record_id(RecordKind::GraphInstance, "45"),
    )
    .unwrap();
    assert!(matches!(
        LoopVisitRecord::first(
            visit_id,
            &instance,
            &foreign,
            foreign.id(),
            Name::new("review").unwrap(),
            None,
            2,
            at(1),
        ),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "continuation.graph_instance"
    ));

    let one = visit(None);
    let decision = record_id(RecordKind::AdmissionDecision, "46");
    for (id, owner, decision, member) in [
        (
            record_id(RecordKind::Activation, "47"),
            one.continuation(),
            decision,
            "id",
        ),
        (
            visit_id,
            record_id(RecordKind::Capture, "48"),
            decision,
            "continuation",
        ),
        (
            visit_id,
            one.continuation(),
            record_id(RecordKind::Capture, "49"),
            "previous.decision",
        ),
    ] {
        assert!(matches!(
            LoopVisitRecord::next(id, owner, &one, decision, at(2)),
            Err(RecordDecodeError::UnexpectedShape { member: found, .. }) if found == member
        ));
    }
    let mut spent = one;
    spent.ordinal = spent.budget;
    assert!(matches!(
        LoopVisitRecord::next(visit_id, spent.continuation(), &spent, decision, at(3)),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "ordinal"
    ));
    // The bounded arithmetic cannot overflow at the largest ordinal.
    spent.ordinal = u32::MAX;
    spent.budget = u32::MAX;
    assert!(
        LoopVisitRecord::next(visit_id, spent.continuation(), &spent, decision, at(4)).is_err()
    );
}

#[test]
fn the_decoder_refuses_incoherent_or_noncanonical_bodies() {
    let first = visit(None);
    let first_body = body(&first);
    let second = next(&first, "50");
    let second_body = body(&second);

    assert_wrong_shape(
        &replace_member(&first_body, "budget", CanonicalJson::integer(0)).to_canonical_bytes(),
        "budget",
    );
    assert_wrong_shape(
        &replace_member(&first_body, "ordinal", CanonicalJson::integer(-1)).to_canonical_bytes(),
        "ordinal",
    );
    assert_wrong_shape(
        &without_member(&second_body, "previous").to_canonical_bytes(),
        "ordinal/previous",
    );
    assert_wrong_shape(
        &replace_member(&second_body, "ordinal", CanonicalJson::integer(5)).to_canonical_bytes(),
        "ordinal/previous",
    );
    let previous = |decision: RecordId| {
        CanonicalJson::object_of_distinct_members(vec![
            member("decision", CanonicalJson::string(decision.to_string())),
            member("visit", CanonicalJson::string(first.id().to_string())),
        ])
    };
    assert_wrong_shape(
        &replace_member(
            &first_body,
            "previous",
            previous(record_id(RecordKind::AdmissionDecision, "53")),
        )
        .to_canonical_bytes(),
        "previous",
    );
    assert!(
        LoopVisitRecord::decode(
            &replace_member(
                &second_body,
                "previous",
                previous(record_id(RecordKind::Capture, "51"))
            )
            .to_canonical_bytes()
        )
        .is_err()
    );
    assert!(
        LoopVisitRecord::decode(
            &replace_member(
                &first_body,
                "scope_continuation",
                CanonicalJson::string(record_id(RecordKind::Activation, "54").to_string()),
            )
            .to_canonical_bytes()
        )
        .is_err(),
        "a visit is keyed only under a continuation"
    );
    for parent in [
        CanonicalJson::integer(7),
        CanonicalJson::string(record_id(RecordKind::Activation, "52").to_string()),
        CanonicalJson::string(first.id().to_string()),
    ] {
        assert_wrong_shape(
            &replace_member(&first_body, "parent", parent).to_canonical_bytes(),
            "parent",
        );
    }
    assert_eq!(
        LoopVisitRecord::decode(
            &replace_member(&first_body, "parent", CanonicalJson::string("not-an-id"))
                .to_canonical_bytes()
        ),
        Err(RecordDecodeError::UnreadableValue {
            member: "parent".to_owned(),
            value: "not-an-id".to_owned(),
        })
    );
    assert!(matches!(
        LoopVisitRecord::decode(
            &replace_member(&first_body, "future_member", CanonicalJson::boolean(true))
                .to_canonical_bytes()
        ),
        Err(RecordDecodeError::UnclaimedMember(name)) if name == "future_member"
    ));
    assert!(matches!(
        LoopVisitRecord::decode(
            &replace_member(&first_body, "schema", CanonicalJson::integer(1)).to_canonical_bytes()
        ),
        Err(RecordDecodeError::UnsupportedSchema(1))
    ));
    let mut spaced = first.to_canonical_bytes();
    spaced.insert(1, b' ');
    assert!(LoopVisitRecord::decode(&spaced).is_err());
}
