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

fn replace_member(value: &CanonicalJson, name: &str, replacement: CanonicalJson) -> CanonicalJson {
    let mut members = value.members().expect("a record object").to_vec();
    if let Some((_, value)) = members.iter_mut().find(|(member, _)| member == name) {
        *value = replacement;
    } else {
        members.push((name.to_owned(), replacement));
    }
    CanonicalJson::object_of_distinct_members(members)
}

fn rewrite_first_carry(
    record: &LoopVisitRecord,
    rewrite: impl FnOnce(&CanonicalJson) -> CanonicalJson,
) -> Vec<u8> {
    let body = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let carries = body
        .members()
        .unwrap()
        .iter()
        .find(|(name, _)| name == "carries")
        .unwrap()
        .1
        .items()
        .unwrap();
    let mut carries = carries.to_vec();
    carries[0] = rewrite(&carries[0]);
    replace_member(&body, "carries", CanonicalJson::array(carries)).to_canonical_bytes()
}

fn assert_wrong_shape(bytes: &[u8], expected_member: &str) {
    assert!(matches!(
        LoopVisitRecord::decode(bytes),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == expected_member
    ));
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
fn schema_two_visits_persist_root_and_parent_and_round_trip() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let root = LoopVisitRecord::first_at_with_parent(
        record_id(RecordKind::LoopVisit, "31"),
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        None,
        4,
        vec![first_carry(
            instance.id(),
            instance.admission_capture(),
            instance.admission_tree(),
        )],
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap();
    let parent_id = record_id(RecordKind::LoopVisit, "30");
    let nested = LoopVisitRecord::first_at_with_parent(
        record_id(RecordKind::LoopVisit, "32"),
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        Some(parent_id),
        4,
        vec![first_carry(
            instance.id(),
            instance.admission_capture(),
            instance.admission_tree(),
        )],
        ObservationTimestamp::new(1_759_500_000_124, ClockQuality::Unknown),
    )
    .unwrap();

    assert!(
        String::from_utf8(root.to_canonical_bytes())
            .unwrap()
            .contains(r#""parent":null"#)
    );
    assert!(
        String::from_utf8(nested.to_canonical_bytes())
            .unwrap()
            .contains(&format!(r#""parent":"{parent_id}""#))
    );
    assert_eq!(
        LoopVisitRecord::decode(&root.to_canonical_bytes()).unwrap(),
        root
    );
    assert_eq!(
        LoopVisitRecord::decode(&nested.to_canonical_bytes()).unwrap(),
        nested
    );
    assert_ne!(root.causal_key(), nested.causal_key());
    assert!(first_visit().causal_key().is_legacy_unqualified());
    assert_ne!(first_visit().causal_key(), root.causal_key());

    let next_carry = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::Tree, b"parent-qualified next plan"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "33"),
            slot: Name::new("plan").unwrap(),
            visit: nested.id(),
        }),
    );
    let next = LoopVisitRecord::next_at(
        record_id(RecordKind::LoopVisit, "34"),
        &nested,
        record_id(RecordKind::RouteDecision, "35"),
        vec![next_carry],
        ObservationTimestamp::new(1_759_500_000_125, ClockQuality::Unknown),
    )
    .unwrap();
    assert_eq!(next.parent(), nested.parent());
    assert_eq!(next.causal_key().parent_visit(), Some(parent_id));
    assert_eq!(
        LoopVisitRecord::decode(&next.to_canonical_bytes()).unwrap(),
        next
    );
}

#[test]
fn schema_two_decoder_rejects_a_visit_as_its_own_parent() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let id = record_id(RecordKind::LoopVisit, "36");
    let record = LoopVisitRecord::first_at_with_parent(
        id,
        &instance,
        &continuation,
        Name::new("review").unwrap(),
        None,
        2,
        Vec::new(),
        ObservationTimestamp::new(1_759_500_000_126, ClockQuality::Unknown),
    )
    .unwrap();
    let body = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let tampered = replace_member(&body, "parent", CanonicalJson::string(id.to_string()));

    assert!(matches!(
        LoopVisitRecord::decode(&tampered.to_canonical_bytes()),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "parent"
    ));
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
fn a_structurally_valid_visit_at_the_maximum_ordinal_cannot_overflow() {
    let mut maximum = first_visit();
    // A previous record can only reach this ordinal after a long-running
    // valid cycle; set it directly here to exercise the bounded arithmetic.
    maximum.ordinal = u32::MAX;
    maximum.budget = u32::MAX;

    assert!(
        LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit, "21"),
            &maximum,
            record_id(RecordKind::RouteDecision, "22"),
            Vec::new(),
        )
        .is_err()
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
    let ordinal = members
        .iter_mut()
        .find(|(name, _)| name == "ordinal")
        .unwrap();
    ordinal.1 = CanonicalJson::integer(-1);
    let out_of_range = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(LoopVisitRecord::decode(&out_of_range).is_err());

    let mut members = parsed.members().unwrap().to_vec();
    members.push(member("future_member", CanonicalJson::boolean(true)));
    let unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        LoopVisitRecord::decode(&unknown),
        Err(RecordDecodeError::UnclaimedMember(name)) if name == "future_member"
    ));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one canonical LoopVisit witness is corrupted at independent scope, lineage and carry boundaries"
)]
fn decoder_rejects_incoherent_scope_lineage_and_carry_shapes() {
    let first = first_visit();
    let body = CanonicalJson::parse(&first.to_canonical_bytes()).unwrap();

    let wrong_scope = replace_member(
        &body,
        "scope_continuation",
        CanonicalJson::string(record_id(RecordKind::ExecutionContinuation, "25").to_string()),
    );
    assert_wrong_shape(&wrong_scope.to_canonical_bytes(), "scope_continuation");
    let wrong_scope_family = replace_member(
        &body,
        "scope_continuation",
        CanonicalJson::string(record_id(RecordKind::Capture, "25").to_string()),
    );
    assert!(matches!(
        LoopVisitRecord::decode(&wrong_scope_family.to_canonical_bytes()),
        Err(RecordDecodeError::UnreadableValue { member, .. })
            if member == "scope_continuation"
    ));

    let previous = CanonicalJson::object_of_distinct_members(vec![
        member(
            "visit",
            CanonicalJson::string(record_id(RecordKind::LoopVisit, "26").to_string()),
        ),
        member(
            "back_edge_decision",
            CanonicalJson::string(record_id(RecordKind::RouteDecision, "27").to_string()),
        ),
    ]);
    let first_with_previous = replace_member(&body, "previous", previous);
    assert_wrong_shape(&first_with_previous.to_canonical_bytes(), "previous");

    let over_budget = replace_member(&body, "budget", CanonicalJson::integer(101));
    assert_wrong_shape(&over_budget.to_canonical_bytes(), "budget");

    let carry = body
        .members()
        .unwrap()
        .iter()
        .find(|(name, _)| name == "carries")
        .unwrap()
        .1
        .items()
        .unwrap()[0]
        .clone();
    let duplicate_carries = replace_member(
        &body,
        "carries",
        CanonicalJson::array([carry.clone(), carry]),
    );
    assert_wrong_shape(&duplicate_carries.to_canonical_bytes(), "carries");

    let wrong_value_domain = rewrite_first_carry(&first, |carry| {
        replace_member(
            carry,
            "value",
            CanonicalJson::string(
                ContentDigest::compute(DigestDomain::DefinitionText, b"not a carry value")
                    .to_string(),
            ),
        )
    });
    assert_wrong_shape(&wrong_value_domain, "carries.value");

    let wrong_stage = rewrite_first_carry(&first, |carry| {
        let origin = carry
            .members()
            .unwrap()
            .iter()
            .find_map(|(name, value)| (name == "origin").then_some(value))
            .unwrap();
        replace_member(
            carry,
            "origin",
            replace_member(origin, "stage", CanonicalJson::string("next")),
        )
    });
    assert_wrong_shape(&wrong_stage, "carries.origin.stage");

    let wrong_invocation_family = rewrite_first_carry(&first, |carry| {
        let source = CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("invocation_argument")),
            member(
                "invocation_values",
                CanonicalJson::string(record_id(RecordKind::Capture, "43").to_string()),
            ),
            member("argument", CanonicalJson::string("tier")),
        ]);
        let origin = CanonicalJson::object_of_distinct_members(vec![
            member("stage", CanonicalJson::string("first")),
            member("source", source),
        ]);
        replace_member(carry, "origin", origin)
    });
    assert!(matches!(
        LoopVisitRecord::decode(&wrong_invocation_family),
        Err(RecordDecodeError::UnreadableValue { member, .. })
            if member == "invocation_values"
    ));

    let unknown_source = rewrite_first_carry(&first, |carry| {
        let origin = carry
            .members()
            .unwrap()
            .iter()
            .find_map(|(name, value)| (name == "origin").then_some(value))
            .unwrap();
        let source = origin
            .members()
            .unwrap()
            .iter()
            .find_map(|(name, value)| (name == "source").then_some(value))
            .unwrap();
        let unknown_source = replace_member(source, "kind", CanonicalJson::string("future_source"));
        replace_member(
            carry,
            "origin",
            replace_member(origin, "source", unknown_source),
        )
    });
    assert!(matches!(
        LoopVisitRecord::decode(&unknown_source),
        Err(RecordDecodeError::UnreadableValue { member, value })
            if member == "carries.origin.source.kind" && value == "future_source"
    ));

    let previous_visit = first_visit();
    let next = LoopVisitRecord::next(
        record_id(RecordKind::LoopVisit, "28"),
        &previous_visit,
        record_id(RecordKind::RouteDecision, "29"),
        Vec::new(),
    )
    .unwrap();
    let next_body = CanonicalJson::parse(&next.to_canonical_bytes()).unwrap();
    let wrong_back_edge = CanonicalJson::object_of_distinct_members(vec![
        member(
            "visit",
            CanonicalJson::string(previous_visit.id().to_string()),
        ),
        member(
            "back_edge_decision",
            CanonicalJson::string(record_id(RecordKind::Capture, "30").to_string()),
        ),
    ]);
    let bad_back_edge = replace_member(&next_body, "previous", wrong_back_edge);
    let error = LoopVisitRecord::decode(&bad_back_edge.to_canonical_bytes()).unwrap_err();
    assert!(
        matches!(
            error,
            RecordDecodeError::UnreadableValue { ref member, .. }
                if member == "back_edge_decision"
        ),
        "unexpected decode error: {error:?}"
    );

    let mut noncanonical = first.to_canonical_bytes();
    noncanonical.push(b' ');
    assert!(matches!(
        LoopVisitRecord::decode(&noncanonical),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "loop_visit"
    ));
}

#[test]
fn carry_origins_refuse_wrong_record_families() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let value = instance.admission_tree();
    let capture_origin = |graph_instance, capture| {
        LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            value,
            LoopCarryOrigin::first(LoopCarryValueOrigin::ProjectCapture {
                graph_instance,
                capture,
            }),
        )
    };
    let invocation_origin = |invocation_values| {
        LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            ContentDigest::compute(DigestDomain::JsonValue, b"tier"),
            LoopCarryOrigin::first(LoopCarryValueOrigin::InvocationArgument {
                invocation_values,
                argument: Name::new("tier").unwrap(),
            }),
        )
    };
    let resolution_origin = |resolution| {
        LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            value,
            LoopCarryOrigin::next(LoopCarryValueOrigin::ActivationResolution {
                resolution,
                slot: Name::new("plan").unwrap(),
                visit: record_id(RecordKind::LoopVisit, "31"),
            }),
        )
    };

    for invalid in [
        capture_origin(
            record_id(RecordKind::Capture, "32"),
            instance.admission_capture(),
        ),
        capture_origin(instance.id(), record_id(RecordKind::GraphInstance, "33")),
        invocation_origin(record_id(RecordKind::Capture, "34")),
    ] {
        assert!(
            LoopVisitRecord::first(
                record_id(RecordKind::LoopVisit, "35"),
                &instance,
                &continuation,
                Name::new("review").unwrap(),
                4,
                vec![invalid],
            )
            .is_err()
        );
    }

    let previous = first_visit();
    let invalid_resolution = resolution_origin(record_id(RecordKind::Capture, "36"));
    assert!(
        LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit, "37"),
            &previous,
            record_id(RecordKind::RouteDecision, "38"),
            vec![invalid_resolution],
        )
        .is_err()
    );

    let invocation_from_wrong_visit = LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        ContentDigest::compute(DigestDomain::JsonValue, b"next invocation argument"),
        LoopCarryOrigin::next(LoopCarryValueOrigin::InvocationArgument {
            invocation_values: record_id(RecordKind::InvocationValues, "44"),
            argument: Name::new("tier").unwrap(),
        }),
    );
    assert!(
        LoopVisitRecord::next(
            record_id(RecordKind::LoopVisit, "45"),
            &previous,
            record_id(RecordKind::RouteDecision, "46"),
            vec![invocation_from_wrong_visit],
        )
        .is_err()
    );
}

#[test]
fn previous_visit_rejects_wrong_record_reference_families() {
    assert!(matches!(
        validate_ordinal(
            2,
            4,
            Some(PreviousLoopVisit {
                visit: record_id(RecordKind::Capture, "39"),
                back_edge_decision: record_id(RecordKind::RouteDecision, "40"),
            }),
        ),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "previous.visit"
    ));
    assert!(matches!(
        validate_ordinal(
            2,
            4,
            Some(PreviousLoopVisit {
                visit: record_id(RecordKind::LoopVisit, "41"),
                back_edge_decision: record_id(RecordKind::Capture, "42"),
            }),
        ),
        Err(RecordDecodeError::UnexpectedShape { member, .. })
            if member == "previous.back_edge_decision"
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

    let unsorted = ["zeta", "alpha"].map(|name| {
        LoopCarryValueReference::new(
            Name::new(name).unwrap(),
            instance.admission_tree(),
            LoopCarryOrigin::first(LoopCarryValueOrigin::ProjectCapture {
                graph_instance: instance.id(),
                capture: instance.admission_capture(),
            }),
        )
    });
    assert!(
        LoopVisitRecord::first(
            record_id(RecordKind::LoopVisit, "20"),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            4,
            unsorted.into(),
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
fn visit_constructors_validate_typed_ids_and_first_visit_ownership() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let other_instance = GraphInstanceRecord::new(
        record_id(RecordKind::GraphInstance, "22"),
        ContentDigest::compute(DigestDomain::DefinitionText, b"other ritual"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"other normalized"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"other graph"),
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"other config"),
        record_id(RecordKind::Capture, "23"),
        ContentDigest::compute(DigestDomain::Tree, b"other tree"),
        crate::GraphInstanceSource::ExternalLocalPath("/other/ritual".into()),
        ObservationTimestamp::new(2, ClockQuality::Unknown),
        "test",
        "0.1",
        None,
    )
    .unwrap();
    assert!(
        LoopVisitRecord::first_at(
            record_id(RecordKind::LoopVisit, "24"),
            &other_instance,
            &continuation,
            Name::new("review").unwrap(),
            2,
            Vec::new(),
            ObservationTimestamp::new(3, ClockQuality::Unknown),
        )
        .is_err()
    );

    let previous = first_visit();
    assert!(
        LoopVisitRecord::next_on_continuation_at(
            record_id(RecordKind::LoopVisit, "25"),
            &previous,
            record_id(RecordKind::GraphInstance, "26"),
            record_id(RecordKind::RouteDecision, "27"),
            Vec::new(),
            ObservationTimestamp::new(4, ClockQuality::Unknown),
        )
        .is_err()
    );
    assert!(
        LoopVisitRecord::next_on_continuation_at(
            record_id(RecordKind::LoopVisit, "28"),
            &previous,
            continuation.id(),
            record_id(RecordKind::Capture, "29"),
            Vec::new(),
            ObservationTimestamp::new(5, ClockQuality::Unknown),
        )
        .is_err()
    );
}

#[test]
fn carry_contract_rejects_wrong_digest_stage_and_lineage_origin() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let first =
        |value, origin| LoopCarryValueReference::new(Name::new("plan").unwrap(), value, origin);
    for invalid in [
        first(
            ContentDigest::compute(DigestDomain::DefinitionText, b"not a value"),
            LoopCarryOrigin::first(LoopCarryValueOrigin::ProjectCapture {
                graph_instance: instance.id(),
                capture: instance.admission_capture(),
            }),
        ),
        first(
            instance.admission_tree(),
            LoopCarryOrigin::next(LoopCarryValueOrigin::ProjectCapture {
                graph_instance: instance.id(),
                capture: instance.admission_capture(),
            }),
        ),
    ] {
        assert!(
            LoopVisitRecord::first(
                record_id(RecordKind::LoopVisit, "30"),
                &instance,
                &continuation,
                Name::new("review").unwrap(),
                3,
                vec![invalid],
            )
            .is_err()
        );
    }

    let previous = first_visit();
    let invalid_next_origins = [
        LoopCarryValueOrigin::ProjectCapture {
            graph_instance: instance.id(),
            capture: instance.admission_capture(),
        },
        LoopCarryValueOrigin::InvocationArgument {
            invocation_values: record_id(RecordKind::InvocationValues, "31"),
            argument: Name::new("seed").unwrap(),
        },
        LoopCarryValueOrigin::ActivationResolution {
            resolution: record_id(RecordKind::ActivationResolution, "32"),
            slot: Name::new("plan").unwrap(),
            visit: record_id(RecordKind::LoopVisit, "33"),
        },
    ];
    for (index, origin) in invalid_next_origins.into_iter().enumerate() {
        let carry = first(
            ContentDigest::compute(DigestDomain::Tree, b"next value"),
            LoopCarryOrigin::next(origin),
        );
        assert!(
            LoopVisitRecord::next(
                record_id(RecordKind::LoopVisit, &format!("3{index}")),
                &previous,
                record_id(RecordKind::RouteDecision, "34"),
                vec![carry],
            )
            .is_err()
        );
    }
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

#[test]
fn an_admission_minted_visit_round_trips_only_on_schema_two() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let first = LoopVisitRecord::first_at_with_parent(
        record_id(RecordKind::LoopVisit, "71"),
        &instance,
        &continuation,
        Name::new("attempt").unwrap(),
        None,
        3,
        Vec::new(),
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap();
    let decision = record_id(RecordKind::AdmissionDecision, "72");
    let next = LoopVisitRecord::next_admitted(
        record_id(RecordKind::LoopVisit, "73"),
        continuation.id(),
        &first,
        decision,
        ObservationTimestamp::new(1_759_500_000_124, ClockQuality::Unknown),
    )
    .unwrap();
    assert_eq!(next.ordinal(), 2);
    assert_eq!(next.previous().unwrap().back_edge_decision(), decision);
    assert_eq!(
        LoopVisitRecord::decode(&next.to_canonical_bytes()).unwrap(),
        next
    );
    assert!(
        LoopVisitRecord::next_admitted(
            record_id(RecordKind::LoopVisit, "74"),
            continuation.id(),
            &first,
            record_id(RecordKind::RouteDecision, "75"),
            ObservationTimestamp::new(1_759_500_000_125, ClockQuality::Unknown),
        )
        .is_err()
    );
    // A schema-1 visit cannot be advanced by an admission, either when it is
    // built or when such a body is read.
    let legacy = first_visit();
    assert!(
        LoopVisitRecord::next_admitted(
            record_id(RecordKind::LoopVisit, "76"),
            continuation.id(),
            &legacy,
            decision,
            ObservationTimestamp::new(1_759_500_000_126, ClockQuality::Unknown),
        )
        .is_err()
    );
    let routed = LoopVisitRecord::next(
        record_id(RecordKind::LoopVisit, "77"),
        &legacy,
        record_id(RecordKind::RouteDecision, "78"),
        Vec::new(),
    )
    .unwrap();
    let text = String::from_utf8(routed.to_canonical_bytes()).unwrap();
    let tampered = text.replace(
        &record_id(RecordKind::RouteDecision, "78").to_string(),
        &decision.to_string(),
    );
    assert!(LoopVisitRecord::decode(tampered.as_bytes()).is_err());
    let text = String::from_utf8(next.to_canonical_bytes()).unwrap();
    let wrong = text.replace(
        &decision.to_string(),
        &record_id(RecordKind::Capture, "79").to_string(),
    );
    assert!(LoopVisitRecord::decode(wrong.as_bytes()).is_err());
    assert!(matches!(
        validate_ordinal(
            2,
            4,
            Some(PreviousLoopVisit {
                visit: record_id(RecordKind::LoopVisit, "80"),
                back_edge_decision: decision,
            }),
        ),
        Ok(())
    ));
}

/// A schema-2 root visit, for other modules' transaction tests.
pub(super) fn schema_two_root_visit() -> LoopVisitRecord {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    LoopVisitRecord::first_at_with_parent(
        RecordId::generate(RecordKind::LoopVisit),
        &instance,
        &continuation,
        Name::new("attempt").unwrap(),
        None,
        3,
        Vec::new(),
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap()
}

#[test]
fn a_parent_must_be_a_distinct_loop_visit_when_built_or_decoded() {
    let instance = graph_instance();
    let continuation = continuation(instance.id());
    let id = record_id(RecordKind::LoopVisit, "37");
    let build = |parent| {
        LoopVisitRecord::first_at_with_parent(
            id,
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            Some(parent),
            2,
            Vec::new(),
            ObservationTimestamp::new(1_759_500_000_127, ClockQuality::Unknown),
        )
    };
    for parent in [id, record_id(RecordKind::Activation, "38")] {
        assert!(matches!(
            build(parent),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "parent_visit"
        ));
    }
    assert!(matches!(
        LoopVisitRecord::first_at_with_parent(
            record_id(RecordKind::Activation, "41"),
            &instance,
            &continuation,
            Name::new("review").unwrap(),
            None,
            2,
            Vec::new(),
            ObservationTimestamp::new(1_759_500_000_127, ClockQuality::Unknown),
        ),
        Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "id"
    ));
    let record = build(record_id(RecordKind::LoopVisit, "39")).unwrap();
    let body = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    for parent in [
        CanonicalJson::integer(7),
        CanonicalJson::string(record_id(RecordKind::Activation, "40").to_string()),
    ] {
        assert_wrong_shape(
            &replace_member(&body, "parent", parent).to_canonical_bytes(),
            "parent",
        );
    }
    assert_eq!(
        LoopVisitRecord::decode(
            &replace_member(&body, "parent", CanonicalJson::string("not-an-id"))
                .to_canonical_bytes()
        ),
        Err(RecordDecodeError::UnreadableValue {
            member: "parent".to_owned(),
            value: "not-an-id".to_owned(),
        })
    );
}
