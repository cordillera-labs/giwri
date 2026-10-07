use super::*;
use crate::record_encoding::member;
use giwri_domain::ClockQuality;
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
    let admission_tree = ContentDigest::compute(DigestDomain::Tree, b"immutable plan");
    GraphInstanceRecord::new(
        record_id(RecordKind::GraphInstance, "01"),
        ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
        record_id(RecordKind::Capture, "14"),
        admission_tree,
        crate::GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual")),
        ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
        "test",
        "0.1",
        None,
    )
    .unwrap()
}

fn continuation(graph_instance: RecordId) -> ExecutionContinuationRecord {
    ExecutionContinuationRecord::root(
        record_id(RecordKind::ExecutionContinuation, "02"),
        graph_instance,
    )
    .unwrap()
}

fn first_carry(
    graph_instance: RecordId,
    capture: RecordId,
    value: ContentDigest,
) -> LoopCarryValueReference {
    LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        value,
        LoopCarryOrigin::first(LoopCarryValueOrigin::ProjectCapture {
            graph_instance,
            capture,
        }),
    )
}

fn first_visit() -> LoopVisitRecord {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    LoopVisitRecord::first_at(
        record_id(RecordKind::LoopVisit, "03"),
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        4,
        vec![first_carry(
            instance.id(),
            instance.admission_capture(),
            instance.admission_tree(),
        )],
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap()
}

#[test]
fn first_visit_has_a_closed_canonical_v1_encoding() {
    let record = first_visit();
    let digest = record.carries()[0].value();
    let expected = format!(
        r#"{{"budget":4,"carries":[{{"name":"plan","origin":{{"source":{{"capture":"capture:01890f3e-7c00-7000-8000-000000000014","graph_instance":"graph_instance:01890f3e-7c00-7000-8000-000000000001","kind":"project_capture"}},"stage":"first"}},"value":"{digest}"}}],"continuation":"execution_continuation:01890f3e-7c00-7000-8000-000000000002","cycle_entry":"review","id":"loop_visit:01890f3e-7c00-7000-8000-000000000003","observed_at":{{"clock":"unknown","utc_ms":1759500000123}},"ordinal":1,"schema":1,"scope_continuation":"execution_continuation:01890f3e-7c00-7000-8000-000000000002"}}"#
    );
    assert_eq!(record.to_canonical_bytes(), expected.as_bytes());
    assert_eq!(
        LoopVisitRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
}

#[test]
fn loop_visit_causal_key_excludes_uuid_and_timestamp() {
    let original = first_visit();
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let repeated_claim = LoopVisitRecord::first_at(
        record_id(RecordKind::LoopVisit, "07"),
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        4,
        vec![first_carry(
            instance.id(),
            instance.admission_capture(),
            instance.admission_tree(),
        )],
        ObservationTimestamp::new(1_759_500_000_789, ClockQuality::Unknown),
    )
    .unwrap();
    assert_ne!(original.id(), repeated_claim.id());
    assert_ne!(original.observed_at(), repeated_claim.observed_at());
    assert_eq!(original.causal_key(), repeated_claim.causal_key());
    assert_eq!(original.causal_key().ordinal(), 1);
    assert_eq!(original.causal_key().cycle_entry().as_str(), "review");
}

#[test]
fn next_visit_names_the_immediate_prior_visit_and_back_edge_decision() {
    let previous = first_visit();
    let resolution = record_id(RecordKind::ActivationResolution, "04");
    let carry = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"next plan"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
            resolution,
            slot: Name::new("plan").unwrap(),
            visit: previous.id(),
        }),
    );
    let next = LoopVisitRecord::next_at(
        record_id(RecordKind::LoopVisit, "05"),
        &previous,
        record_id(RecordKind::RouteDecision, "06"),
        vec![carry],
        ObservationTimestamp::new(1_759_500_000_456, ClockQuality::Unknown),
    )
    .unwrap();
    assert_eq!(next.ordinal(), 2);
    assert_eq!(next.previous().unwrap().visit(), previous.id());
    assert_eq!(
        next.previous().unwrap().back_edge_decision(),
        record_id(RecordKind::RouteDecision, "06")
    );
    assert_eq!(
        LoopVisitRecord::decode(&next.to_canonical_bytes()).unwrap(),
        next
    );
}

#[test]
fn resumed_visit_keeps_the_cycle_scope_and_increments_the_same_budget() {
    let previous = first_visit();
    let graph = graph_instance();
    let child = ExecutionContinuationRecord::child(
        record_id(RecordKind::ExecutionContinuation, "15"),
        graph.id(),
        previous.continuation(),
        vec![],
    )
    .unwrap();
    let carry = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"resumed visit plan"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "16"),
            slot: Name::new("plan").unwrap(),
            visit: previous.id(),
        }),
    );
    let next = LoopVisitRecord::next_on_continuation(
        record_id(RecordKind::LoopVisit, "17"),
        &child,
        &previous,
        record_id(RecordKind::RouteDecision, "18"),
        vec![carry],
    )
    .unwrap();

    assert_eq!(next.continuation(), child.id());
    assert_eq!(next.scope_continuation(), previous.scope_continuation());
    assert_eq!(next.ordinal(), previous.ordinal() + 1);
    assert_eq!(next.budget(), previous.budget());
    assert_eq!(
        next.causal_key().scope_continuation(),
        previous.continuation()
    );
    assert_eq!(
        LoopVisitRecord::decode(&next.to_canonical_bytes()).unwrap(),
        next
    );
}

#[test]
fn tampered_closed_body_is_refused() {
    let record = first_visit();
    let bytes = record.to_canonical_bytes();
    let parsed = CanonicalJson::parse(&bytes).unwrap();
    let mut members = parsed.members().unwrap().to_vec();
    let ordinal = members
        .iter_mut()
        .find(|(name, _)| name == "ordinal")
        .unwrap();
    ordinal.1 = CanonicalJson::integer(0);
    let tampered = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(LoopVisitRecord::decode(&tampered).is_err());

    let mut members = parsed.members().unwrap().to_vec();
    members.push(member("future_member", CanonicalJson::boolean(true)));
    let unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        LoopVisitRecord::decode(&unknown),
        Err(RecordDecodeError::UnclaimedMember(name)) if name == "future_member"
    ));
}

#[test]
fn invalid_budget_lineage_and_carry_origin_are_refused() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    assert!(
        LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit, "07"),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            101,
            vec![],
        )
        .is_err()
    );

    let cycle_entry_output = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"self-sourced first value"),
        LoopCarryOrigin::first(LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "15"),
            slot: Name::new("plan").unwrap(),
            visit: record_id(RecordKind::LoopVisit, "16"),
        }),
    );
    assert!(
        LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit, "17"),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            4,
            vec![cycle_entry_output],
        )
        .is_err()
    );

    let mut previous = first_visit();
    previous.ordinal = previous.budget;
    assert!(
        LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit, "08"),
            &previous,
            record_id(RecordKind::RouteDecision, "09"),
            vec![],
        )
        .is_err()
    );

    let previous = first_visit();
    let stale_carry = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"wrong origin"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "10"),
            slot: Name::new("plan").unwrap(),
            visit: record_id(RecordKind::LoopVisit, "11"),
        }),
    );
    assert!(
        LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit, "12"),
            &previous,
            record_id(RecordKind::RouteDecision, "13"),
            vec![stale_carry],
        )
        .is_err()
    );
}

#[test]
fn project_capture_origin_must_match_the_pinned_graph_instance() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let mismatched = first_carry(
        instance.id(),
        record_id(RecordKind::Capture, "18"),
        instance.admission_tree(),
    );
    assert!(
        LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit, "19"),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            4,
            vec![mismatched],
        )
        .is_err()
    );
}

#[test]
fn carry_codec_covers_invocation_project_and_prior_resolution_origins() {
    let instance = graph_instance();
    let carries = [
        LoopCarryValueReference::new(
            Name::new("from_project").unwrap(),
            instance.admission_tree(),
            LoopCarryOrigin::first(LoopCarryValueOrigin::ProjectCapture {
                graph_instance: instance.id(),
                capture: instance.admission_capture(),
            }),
        ),
        LoopCarryValueReference::new(
            Name::new("from_argument").unwrap(),
            ContentDigest::compute(DigestDomain::JsonValue, b"argument"),
            LoopCarryOrigin::first(LoopCarryValueOrigin::InvocationArgument {
                invocation_values: record_id(RecordKind::InvocationValues, "20"),
                argument: Name::new("tier").unwrap(),
            }),
        ),
        LoopCarryValueReference::new(
            Name::new("from_previous").unwrap(),
            ContentDigest::compute(DigestDomain::Tree, b"previous output"),
            LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
                resolution: record_id(RecordKind::ActivationResolution, "21"),
                slot: Name::new("plan").unwrap(),
                visit: record_id(RecordKind::LoopVisit, "22"),
            }),
        ),
    ];
    for carry in carries {
        let value = carry_value(&carry);
        let reader = BodyReader::test_item("carry", &value).unwrap();
        assert_eq!(decode_carry(&reader).unwrap(), carry);
    }
}

#[test]
fn loop_visit_and_carry_accessors_describe_first_and_next_origins() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let first = LoopVisitRecord::first(
        record_id(RecordKind::LoopVisit, "23"),
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        3,
        vec![first_carry(
            instance.id(),
            instance.admission_capture(),
            instance.admission_tree(),
        )],
    )
    .unwrap();
    assert_eq!(first.id().kind(), RecordKind::LoopVisit);
    assert_eq!(first.continuation(), continuation.id());
    assert_eq!(first.cycle_entry().as_str(), "review");
    assert_eq!(first.ordinal(), 1);
    assert_eq!(first.previous(), None);
    assert_eq!(first.budget(), 3);
    assert!(first.observed_at().utc_ms() > 0);
    assert_eq!(first.content_references().count(), 1);
    let carry = &first.carries()[0];
    assert_eq!(carry.name().as_str(), "plan");
    assert_eq!(carry.value(), instance.admission_tree());
    assert_eq!(carry.origin().stage(), LoopCarryStage::First);
    assert!(matches!(
        carry.origin().source(),
        LoopCarryValueOrigin::ProjectCapture { graph_instance, capture }
            if *graph_instance == instance.id() && *capture == instance.admission_capture()
    ));

    let next_carry = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"next"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "24"),
            slot: Name::new("plan").unwrap(),
            visit: first.id(),
        }),
    );
    let next = LoopVisitRecord::next(
        record_id(RecordKind::LoopVisit, "25"),
        &first,
        record_id(RecordKind::RouteDecision, "26"),
        vec![next_carry],
    )
    .unwrap();
    assert_eq!(next.ordinal(), 2);
    assert_eq!(next.previous().unwrap().visit(), first.id());
    assert_eq!(
        next.previous().unwrap().back_edge_decision().kind(),
        RecordKind::RouteDecision
    );
    assert_eq!(next.carries()[0].origin().stage(), LoopCarryStage::Next);
    for stage in [LoopCarryStage::First, LoopCarryStage::Next] {
        assert_eq!(LoopCarryStage::from_keyword(stage.keyword()), Some(stage));
    }
    assert_eq!(LoopCarryStage::from_keyword("other"), None);
}
