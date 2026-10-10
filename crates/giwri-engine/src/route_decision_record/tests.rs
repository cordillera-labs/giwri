use super::*;
use crate::input_conflict::TerminalDisposition;
use crate::provenance::{ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource};
use crate::record_encoding::member;
use crate::{
    ActivationResolution, Basis, EdgeObligationOrigin, EdgeObligationRecord, record_route_admission,
};
use giwri_domain::{
    ClockQuality, DetailCode, Disposition, ExecutionContinuationId, SecretUnavailable, SetupStage,
    SetupStep, UnavailableReason, WakingId,
};
use giwri_grammar::{
    ClassifiedTest, OutputPath, RouteAttempt, RouteComparison, RouteDetail, RouteDetailEvidence,
    RouteRule, RouteWhen, ValuePath,
};
use giwri_ritual::normalized_route_rule_identity;
use giwri_store::{
    AssumedDurable, ContentStore, Continue, DurabilityObservation, DurabilityObserver,
    MemoryObjectStore, MemoryRecordRegistry, RecordRegistry, RegistryFailPoint,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

fn record_id(kind: RecordKind) -> RecordId {
    RecordId::generate(kind)
}

fn graph_and_continuation() -> (GraphInstanceRecord, ExecutionContinuationRecord) {
    let instance = GraphInstanceRecord::new(
        record_id(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"ritual"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"ritual identity"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
        record_id(RecordKind::Capture),
        ContentDigest::compute(DigestDomain::Tree, b"admission tree"),
        GraphInstanceSource::ExternalLocalPath(PathBuf::from("/outside/ritual")),
        ObservationTimestamp::new(1_759_500_000_001, ClockQuality::Unknown),
        "test",
        "0.1",
        None,
    )
    .unwrap();
    let continuation = ExecutionContinuationRecord::root(
        record_id(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .unwrap();
    (instance, continuation)
}

fn continuation() -> ExecutionContinuationRecord {
    graph_and_continuation().1
}

fn activation(continuation: RecordId, summon: &str) -> ActivationRecord {
    let activation_id = record_id(RecordKind::Activation);
    let bytes = crate::record_encoding::body(vec![
        member("id", CanonicalJson::string(activation_id.to_string())),
        member(
            "continuation",
            CanonicalJson::string(continuation.to_string()),
        ),
        member("summon", CanonicalJson::string(summon)),
        member(
            "origin",
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("entry")),
                member("selected", CanonicalJson::boolean(true)),
                member("selection", CanonicalJson::string("automatic_sole_entry")),
            ]),
        ),
    ]);
    ActivationRecord::decode(&bytes).unwrap()
}

fn resolved_fate(source: &ActivationRecord) -> ActivationFate {
    let continuation = ExecutionContinuationId::from_uuid(source.continuation().as_uuid()).unwrap();
    ActivationFate::Resolved(
        ActivationResolution::new_at(
            record_id(RecordKind::ActivationResolution),
            source.activation_id(),
            Basis::Waking(WakingId::generate()),
            vec![],
            ObservationTimestamp::new(1_759_500_000_010, ClockQuality::Unknown),
        )
        .in_continuation(continuation),
    )
}

fn ordinary_rule(target: &str) -> CanonicalRouteRuleIdentity {
    let rule = RouteRule {
        when: RouteWhen::Output {
            path: OutputPath {
                slot: Name::new("assessment").unwrap(),
                fields: vec![Name::new("verdict").unwrap()],
            },
            comparison: RouteComparison::Eq(CanonicalJson::string("done")),
        },
        targets: BTreeSet::from([Name::new(target).unwrap()]),
    };
    CanonicalRouteRuleIdentity::from_rule_identity(&normalized_route_rule_identity(&rule).unwrap())
        .unwrap()
}

fn fallback_rule() -> CanonicalRouteRuleIdentity {
    let rule = RouteRule {
        when: RouteWhen::Otherwise,
        targets: BTreeSet::from([Name::new("recover").unwrap()]),
    };
    CanonicalRouteRuleIdentity::from_rule_identity(&normalized_route_rule_identity(&rule).unwrap())
        .unwrap()
}

fn normalized_rule(when: RouteWhen) -> CanonicalRouteRuleIdentity {
    let rule = RouteRule {
        when,
        targets: BTreeSet::from([Name::new("report").unwrap()]),
    };
    CanonicalRouteRuleIdentity::from_rule_identity(&normalized_route_rule_identity(&rule).unwrap())
        .unwrap()
}

fn object(fields: &[(&str, CanonicalJson)]) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(
        fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect(),
    )
}

struct AbortMidTransaction;

impl DurabilityObserver for AbortMidTransaction {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        if point == RegistryFailPoint::MidTransaction {
            Continue::Abort
        } else {
            Continue::Proceed
        }
    }
}

fn fixture() -> RouteDecisionRecord {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    RouteDecisionRecord::new_at(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::Rules(vec![ordinary_rule("report")]),
        vec![Name::new("report").unwrap()],
        vec![Name::new("report").unwrap()],
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap()
}

#[test]
fn route_decision_has_a_closed_canonical_v2_encoding() {
    let record = fixture();
    assert_eq!(
        RouteDecisionRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
    assert_eq!(
        record.causal_key().source_activation(),
        record.source_activation()
    );
    assert_eq!(record.causal_key().route_site(), record.route_site());
    assert_eq!(record.content_references().count(), 0);
}

#[test]
fn route_decision_records_typed_value_paths_and_fork_cohort() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let invocation = record_id(RecordKind::InvocationValues);
    let resolution = record_id(RecordKind::ActivationResolution);
    let facts = vec![
        EvaluatedRouteFact::Value(RouteValueSelector::Invocation {
            invocation_values: invocation,
            argument: Name::new("tier").unwrap(),
            fields: vec![],
        }),
        EvaluatedRouteFact::Value(RouteValueSelector::Resolution {
            resolution,
            slot: Name::new("assessment").unwrap(),
            fields: vec![Name::new("score").unwrap()],
        }),
    ];
    assert!(facts.windows(2).all(|pair| pair[0] < pair[1]));
    let record = RouteDecisionRecord::new(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        Some(record_id(RecordKind::RouteDecision)),
        None,
        facts,
        RouteDecisionMatch::Fallback(fallback_rule()),
        vec![Name::new("recover").unwrap()],
        vec![Name::new("recover").unwrap()],
    )
    .unwrap();
    let decoded = RouteDecisionRecord::decode(&record.to_canonical_bytes()).unwrap();
    assert_eq!(decoded.cohort(), record.cohort());
    assert_eq!(decoded.admitted_targets(), &[Name::new("recover").unwrap()]);
    assert_eq!(decoded.evaluated_facts(), record.evaluated_facts());
}

#[test]
fn route_decision_rejects_mismatched_fates_typed_refs_and_sets() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let other_source = activation(continuation.id(), "other");
    let wrong_fate = resolved_fate(&other_source);
    let input_fate = TerminalDisposition::new(
        record_id(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::InputConflicted,
    );
    assert!(
        RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &source,
            &wrong_fate,
            None,
            None,
            None,
            vec![],
            RouteDecisionMatch::NoMatch,
            vec![],
            vec![],
        )
        .is_err()
    );
    assert!(
        RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &source,
            &ActivationFate::Terminal(input_fate),
            None,
            None,
            None,
            vec![EvaluatedRouteFact::Attempt {
                waking_result: record_id(RecordKind::WakingResult),
            }],
            RouteDecisionMatch::NoMatch,
            vec![],
            vec![],
        )
        .is_err()
    );
    let fate = resolved_fate(&source);
    assert!(
        RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &source,
            &fate,
            None,
            None,
            None,
            vec![],
            RouteDecisionMatch::Fallback(fallback_rule()),
            vec![Name::new("report").unwrap()],
            vec![],
        )
        .is_err()
    );
    assert!(
        RouteDecisionRecord::new(
            record_id(RecordKind::RouteDecision),
            &source,
            &fate,
            None,
            None,
            None,
            vec![],
            RouteDecisionMatch::Fallback(fallback_rule()),
            vec![Name::new("recover").unwrap()],
            vec![Name::new("absent").unwrap()],
        )
        .is_err()
    );
}

#[test]
fn route_decision_validator_rejects_incoherent_typed_facts_and_scopes() {
    let base = fixture();

    let mut invalid = base.clone();
    invalid.terminal_fate = record_id(RecordKind::InvocationValues);
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.visit = Some(record_id(RecordKind::InvocationValues));
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.cohort = Some(invalid.id);
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.waking_result = Some(record_id(RecordKind::InvocationValues));
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid
        .evaluated_facts
        .push(invalid.evaluated_facts[0].clone());
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.evaluated_facts = vec![EvaluatedRouteFact::Disposition {
        fate: record_id(RecordKind::TerminalDisposition),
    }];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.evaluated_facts = vec![EvaluatedRouteFact::TerminalDetail {
        source: record_id(RecordKind::InvocationValues),
        member: None,
    }];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.evaluated_facts = vec![EvaluatedRouteFact::Attempt {
        waking_result: record_id(RecordKind::WakingResult),
    }];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.evaluated_facts = vec![EvaluatedRouteFact::Value(RouteValueSelector::Invocation {
        invocation_values: record_id(RecordKind::ActivationResolution),
        argument: Name::new("tier").unwrap(),
        fields: vec![],
    })];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.visit = Some(record_id(RecordKind::LoopVisit));
    invalid.evaluated_facts = vec![EvaluatedRouteFact::Value(RouteValueSelector::Visit {
        visit: record_id(RecordKind::LoopVisit),
        value: VisitValueSelector::Number,
        fields: vec![],
    })];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.evaluated_facts = vec![EvaluatedRouteFact::Value(RouteValueSelector::Resolution {
        resolution: record_id(RecordKind::InvocationValues),
        slot: Name::new("result").unwrap(),
        fields: vec![],
    })];
    assert!(invalid.validate(None).is_err());

    let mut invalid = base.clone();
    invalid.admitted_targets = vec![Name::new("not-requested").unwrap()];
    assert!(invalid.validate(None).is_err());
}

#[test]
fn route_decision_validator_accepts_scoped_visit_and_skipped_detail_facts() {
    let base = fixture();

    let visit = record_id(RecordKind::LoopVisit);
    let mut scoped = base.clone();
    scoped.visit = Some(visit);
    scoped.evaluated_facts = vec![EvaluatedRouteFact::Value(RouteValueSelector::Visit {
        visit,
        value: VisitValueSelector::Number,
        fields: vec![],
    })];
    assert!(scoped.validate(None).is_ok());

    let skipped = TerminalDisposition::new(
        record_id(RecordKind::TerminalDisposition),
        base.source_activation(),
        Disposition::Skipped,
    );
    let mut detail = base;
    detail.terminal_fate = skipped.id();
    detail.evaluated_facts = vec![EvaluatedRouteFact::TerminalDetail {
        source: skipped.id(),
        member: None,
    }];
    assert!(detail.validate(None).is_ok());
}

#[test]
fn route_decision_validator_refuses_missing_or_wrong_typed_physical_facts() {
    let base = fixture();

    let mut wrong_continuation = base.clone();
    wrong_continuation.continuation = record_id(RecordKind::InvocationValues);
    assert!(wrong_continuation.validate(None).is_err());

    let mut missing_physical_result = base.clone();
    missing_physical_result.waking_result = Some(record_id(RecordKind::WakingResult));
    assert!(missing_physical_result.validate(None).is_err());

    let mut wrong_attempt_family = base;
    wrong_attempt_family.evaluated_facts = vec![EvaluatedRouteFact::Attempt {
        waking_result: record_id(RecordKind::InvocationValues),
    }];
    assert!(wrong_attempt_family.validate(None).is_err());

    let mut wrong_visit_family = fixture();
    wrong_visit_family.visit = Some(record_id(RecordKind::LoopVisit));
    wrong_visit_family.evaluated_facts =
        vec![EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit: record_id(RecordKind::InvocationValues),
            value: VisitValueSelector::Number,
            fields: vec![],
        })];
    assert!(wrong_visit_family.validate(None).is_err());

    assert!(validate_matching(&RouteDecisionMatch::Rules(vec![fallback_rule()])).is_err());
    assert!(validate_matching(&RouteDecisionMatch::Fallback(ordinary_rule("report"))).is_err());
}

#[test]
fn route_decision_source_validation_refuses_foreign_capture_and_visit_facts() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let mut record = fixture();
    record.continuation = source.continuation();
    record.source_activation = source.activation_id();
    record.route_site = source.summon().clone();
    record.terminal_fate = fate.id();
    record.evaluated_facts = vec![EvaluatedRouteFact::Disposition { fate: fate.id() }];
    let (instance, continuation_for_visit) = graph_and_continuation();
    let visit = LoopVisitRecord::first(
        record_id(RecordKind::LoopVisit),
        &instance,
        &continuation_for_visit,
        Name::new("cycle_entry").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    assert!(
        record
            .validate(Some((&source, &fate, Some(&visit))))
            .is_err()
    );

    let config = giwri_grammar::ProjectConfig::parse(
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"src/\"]\n",
    )
    .unwrap();
    let capture = crate::CaptureRecord::new(
        giwri_domain::CaptureObservationId::generate(),
        ContentDigest::compute(DigestDomain::Tree, b"foreign boundary capture"),
        crate::capture::SourceRootEvidence::new(
            "/project",
            &config,
            &giwri_grammar::ReservedPaths::from(&config),
        ),
        None,
        giwri_domain::AuthorityContext::new(
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            giwri_domain::PrincipalCandidates::none().select(),
            giwri_domain::InvocationCause::Direct {
                interface: giwri_domain::Interface::Cli,
            },
            crate::attribution_fixture::fixture_project(),
        ),
    );
    let capture_fate = ActivationFate::Capture {
        activation: source.activation_id(),
        record: Box::new(capture),
    };
    record.terminal_fate = capture_fate.id();
    record.evaluated_facts = vec![EvaluatedRouteFact::Disposition {
        fate: capture_fate.id(),
    }];
    assert!(
        record
            .validate(Some((&source, &capture_fate, None)))
            .is_err()
    );
}

#[test]
fn classified_route_codec_accepts_each_typed_test_and_signal_evidence() {
    let comparison = object(&[
        ("operator", CanonicalJson::string("eq")),
        ("value", CanonicalJson::string("high")),
    ]);
    let value_test = object(&[
        ("kind", CanonicalJson::string("value")),
        ("source", CanonicalJson::string("invocation.tier")),
        ("comparison", comparison),
    ]);
    let detail_test = object(&[
        ("kind", CanonicalJson::string("detail")),
        (
            "detail",
            object(&[
                ("code", CanonicalJson::string("signalled")),
                ("signal", CanonicalJson::integer(9)),
            ]),
        ),
    ]);
    let attempt_test = object(&[
        ("kind", CanonicalJson::string("attempt")),
        (
            "attempt",
            object(&[("kind", CanonicalJson::string("timed_out"))]),
        ),
    ]);
    for (disposition, test) in [
        ("resolved", value_test),
        ("execution_failed", detail_test),
        ("execution_failed", attempt_test),
    ] {
        let predicate = object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string(disposition)),
            ("test", test),
        ]);
        assert!(validate_classified_predicate(&predicate).is_ok());
    }
}

#[test]
fn classified_route_codec_refuses_shape_drift_and_incompatible_attempts() {
    let comparison = object(&[
        ("operator", CanonicalJson::string("eq")),
        ("value", CanonicalJson::string("high")),
    ]);
    let value_test = object(&[
        ("kind", CanonicalJson::string("value")),
        ("source", CanonicalJson::string("invocation.tier")),
        ("comparison", comparison),
        ("future", CanonicalJson::boolean(true)),
    ]);
    let malformed_detail = object(&[
        ("kind", CanonicalJson::string("detail")),
        (
            "detail",
            object(&[("code", CanonicalJson::string("unknown_detail"))]),
        ),
    ]);
    let malformed_attempt = object(&[
        ("kind", CanonicalJson::string("attempt")),
        (
            "attempt",
            object(&[
                ("kind", CanonicalJson::string("exited")),
                ("code", CanonicalJson::string("not-an-integer")),
            ]),
        ),
    ]);
    for (disposition, test) in [
        ("resolved", value_test),
        ("execution_failed", malformed_detail),
        ("execution_failed", malformed_attempt),
    ] {
        let predicate = object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string(disposition)),
            ("test", test),
        ]);
        assert!(validate_classified_predicate(&predicate).is_err());
    }

    let incompatible_attempt = object(&[
        ("kind", CanonicalJson::string("classified")),
        ("disposition", CanonicalJson::string("resolved")),
        (
            "test",
            object(&[
                ("kind", CanonicalJson::string("attempt")),
                (
                    "attempt",
                    object(&[("kind", CanonicalJson::string("timed_out"))]),
                ),
            ]),
        ),
    ]);
    assert!(validate_classified_predicate(&incompatible_attempt).is_err());
}

#[test]
fn route_decision_decoder_rejects_tampering_and_unknown_members() {
    let record = fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    members.push(member("future_member", CanonicalJson::boolean(true)));
    let unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        RouteDecisionRecord::decode(&unknown),
        Err(RecordDecodeError::UnclaimedMember(name)) if name == "future_member"
    ));

    let mut members = value.members().unwrap().to_vec();
    let admitted = members
        .iter_mut()
        .find(|(name, _)| name == "admitted_targets")
        .unwrap();
    admitted.1 = CanonicalJson::array([CanonicalJson::string("stranger")]);
    let divergent = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(RouteDecisionRecord::decode(&divergent).is_err());

    let mut members = value.members().unwrap().to_vec();
    let malformed_rule = CanonicalJson::object_of_distinct_members(vec![
        member(
            "to",
            CanonicalJson::array([CanonicalJson::string("report")]),
        ),
        member(
            "when",
            CanonicalJson::object_of_distinct_members(vec![
                member("kind", CanonicalJson::string("output")),
                member("unknown", CanonicalJson::boolean(true)),
            ]),
        ),
    ]);
    let matching = CanonicalJson::object_of_distinct_members(vec![
        member("kind", CanonicalJson::string("rules")),
        member("rules", CanonicalJson::array([malformed_rule])),
    ]);
    let matching_member = members
        .iter_mut()
        .find(|(name, _)| name == "matching")
        .unwrap();
    matching_member.1 = matching;
    let invalid_rule = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(RouteDecisionRecord::decode(&invalid_rule).is_err());

    let mut members = value.members().unwrap().to_vec();
    let invalid_fact = object(&[
        ("kind", CanonicalJson::string("terminal_detail")),
        (
            "source",
            CanonicalJson::string(record_id(RecordKind::WakingResult).to_string()),
        ),
        ("member", CanonicalJson::string("unregistered")),
    ]);
    let evaluated_facts = members
        .iter_mut()
        .find(|(name, _)| name == "evaluated_facts")
        .unwrap();
    evaluated_facts.1 = CanonicalJson::array([invalid_fact]);
    let invalid_member = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        RouteDecisionRecord::decode(&invalid_member),
        Err(RecordDecodeError::UnreadableValue { member, .. })
            if member == "evaluated_facts.member"
    ));

    for (fact, expected_member) in [
        (
            object(&[("kind", CanonicalJson::string("future_fact"))]),
            "evaluated_facts.kind",
        ),
        (
            object(&[
                ("kind", CanonicalJson::string("visit_value")),
                (
                    "visit",
                    CanonicalJson::string(record_id(RecordKind::LoopVisit).to_string()),
                ),
                (
                    "selector",
                    object(&[("kind", CanonicalJson::string("future_value"))]),
                ),
                ("fields", CanonicalJson::array([])),
            ]),
            "evaluated_facts.selector.kind",
        ),
    ] {
        let mut members = value.members().unwrap().to_vec();
        members
            .iter_mut()
            .find(|(name, _)| name == "evaluated_facts")
            .unwrap()
            .1 = CanonicalJson::array([fact]);
        let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(matches!(
            RouteDecisionRecord::decode(&malformed),
            Err(RecordDecodeError::UnreadableValue { member, .. }) if member == expected_member
        ));
    }

}

#[test]
fn route_decision_decoder_refuses_wrong_invocation_reference_family() {
    let record = fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    members
        .iter_mut()
        .find(|(name, _)| name == "evaluated_facts")
        .unwrap()
        .1 = CanonicalJson::array([object(&[
        ("kind", CanonicalJson::string("invocation_value")),
        (
            "invocation_values",
            CanonicalJson::string(record_id(RecordKind::ActivationResolution).to_string()),
        ),
        ("argument", CanonicalJson::string("tier")),
        ("fields", CanonicalJson::array([])),
    ])]);
    let wrong_invocation_family =
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(RouteDecisionRecord::decode(&wrong_invocation_family).is_err());
}

#[test]
fn route_decision_decoder_refuses_noncanonical_bytes_and_wrong_optional_families() {
    let record = fixture();
    let canonical = record.to_canonical_bytes();
    let spaced = format!(" {}", String::from_utf8(canonical.clone()).unwrap());
    assert!(RouteDecisionRecord::decode(spaced.as_bytes()).is_err());

    let root = CanonicalJson::parse(&canonical).unwrap();
    for (member_name, wrong_kind) in [
        ("visit", RecordKind::InvocationValues),
        ("cohort", RecordKind::InvocationValues),
        ("waking_result", RecordKind::InvocationValues),
    ] {
        let mut members = root.members().unwrap().to_vec();
        let value = CanonicalJson::string(record_id(wrong_kind).to_string());
        if let Some((_, member_value)) = members.iter_mut().find(|(name, _)| name == member_name) {
            *member_value = value;
        } else {
            members.push((member_name.to_owned(), value));
        }
        let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(
            RouteDecisionRecord::decode(&malformed).is_err(),
            "accepted wrong family for optional {member_name}"
        );
    }

    let mut members = root.members().unwrap().to_vec();
    members
        .iter_mut()
        .find(|(name, _)| name == "terminal_fate")
        .expect("the canonical body has a terminal fate")
        .1 = CanonicalJson::string(record_id(RecordKind::InvocationValues).to_string());
    let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(RouteDecisionRecord::decode(&malformed).is_err());

    let mut members = root.members().unwrap().to_vec();
    members
        .iter_mut()
        .find(|(name, _)| name == "matching")
        .expect("the canonical body has a matching member")
        .1 = object(&[("kind", CanonicalJson::string("future_match"))]);
    let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        RouteDecisionRecord::decode(&malformed),
        Err(RecordDecodeError::UnreadableValue { member, .. }) if member == "matching.kind"
    ));
}

#[test]
fn route_rule_identity_refuses_noncanonical_encoded_bytes() {
    let identity = ordinary_rule("report");
    let spaced = format!(
        " {}",
        String::from_utf8(identity.as_bytes().to_vec()).unwrap()
    );
    assert!(CanonicalRouteRuleIdentity::from_canonical_bytes(spaced.as_bytes()).is_err());
}

#[test]
fn route_decision_decoder_rejects_noncanonical_rule_match_sets() {
    let encoded = CanonicalJson::parse(&fixture().to_canonical_bytes()).unwrap();
    let encoded_identity = |identity: CanonicalRouteRuleIdentity| {
        CanonicalJson::string(String::from_utf8(identity.as_bytes().to_vec()).unwrap())
    };
    let cases = [
        // A Rules match denotes one or more ordinary rules, never an empty set.
        CanonicalJson::array([]),
        // Fallback is represented by its own match variant, not mixed into Rules.
        CanonicalJson::array([encoded_identity(fallback_rule())]),
        // Rule identities are a canonical set, so their serialized order is strict.
        CanonicalJson::array([
            encoded_identity(ordinary_rule("zzz")),
            encoded_identity(ordinary_rule("aaa")),
        ]),
        // Repeated identities are not a set, even if their targets would deduplicate.
        CanonicalJson::array([
            encoded_identity(ordinary_rule("report")),
            encoded_identity(ordinary_rule("report")),
        ]),
    ];

    for rules in cases {
        let mut members = encoded.members().unwrap().to_vec();
        let matching = members
            .iter_mut()
            .find(|(name, _)| name == "matching")
            .unwrap();
        matching.1 = object(&[("kind", CanonicalJson::string("rules")), ("rules", rules)]);
        let malformed = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(
            RouteDecisionRecord::decode(&malformed).is_err(),
            "accepted malformed Rules matching set"
        );
    }
}

#[test]
fn policy_disposition_decoder_rejects_unknown_values_and_noncanonical_targets() {
    let encoded = fixture().to_canonical_bytes();
    let cases = [
        object(&[
            ("kind", CanonicalJson::string("policy_disposition")),
            ("disposition", CanonicalJson::string("unknown")),
            (
                "targets",
                CanonicalJson::array([CanonicalJson::string("report")]),
            ),
        ]),
        object(&[
            ("kind", CanonicalJson::string("policy_disposition")),
            ("disposition", CanonicalJson::string("resolved")),
            ("targets", CanonicalJson::array([CanonicalJson::string("")])),
        ]),
        object(&[
            ("kind", CanonicalJson::string("policy_disposition")),
            ("disposition", CanonicalJson::string("resolved")),
            (
                "targets",
                CanonicalJson::array([
                    CanonicalJson::string("zebra"),
                    CanonicalJson::string("alpha"),
                ]),
            ),
        ]),
    ];

    for matching in cases {
        let root = CanonicalJson::parse(&encoded).unwrap();
        let mut members = root.members().unwrap().to_vec();
        members
            .iter_mut()
            .find(|(name, _)| name == "matching")
            .expect("the canonical body has a matching member")
            .1 = matching.clone();
        let tampered = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
        assert!(
            RouteDecisionRecord::decode(&tampered).is_err(),
            "accepted malformed policy match: {matching:?}"
        );
    }
}

#[test]
fn route_match_records_distinguish_empty_match_from_fallback_and_no_match() {
    let fallback = RouteDecisionMatch::Fallback(fallback_rule());
    let json = matching_value(&fallback);
    let matched = object_member(&json, "kind").and_then(CanonicalJson::text);
    assert_eq!(matched, Some("fallback"));
    assert_ne!(fallback, RouteDecisionMatch::NoMatch);
    assert_ne!(
        RouteDecisionMatch::Rules(vec![ordinary_rule("report")]),
        fallback
    );
}

#[test]
fn policy_disposition_match_round_trips_without_fabricating_a_route_rule() {
    let continuation = continuation();
    let source = activation(continuation.id(), "review");
    let fate = resolved_fate(&source);
    let targets = vec![Name::new("check").unwrap(), Name::new("summarize").unwrap()];
    let record = RouteDecisionRecord::new(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets: targets.clone(),
        },
        targets.clone(),
        targets,
    )
    .unwrap();

    let decoded = RouteDecisionRecord::decode(&record.to_canonical_bytes()).unwrap();

    assert_eq!(decoded, record);
    assert!(matches!(
        decoded.matching(),
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets
        } if targets == decoded.requested_targets()
    ));
}

#[test]
fn policy_disposition_must_match_the_activation_fate() {
    let continuation = continuation();
    let source = activation(continuation.id(), "review");
    let fate = resolved_fate(&source);

    let result = RouteDecisionRecord::new(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::ExecutionFailed,
            targets: Vec::new(),
        },
        Vec::new(),
        Vec::new(),
    );

    assert!(result.is_err());
}

#[test]
fn normalized_rule_codec_covers_every_closed_predicate_family() {
    let output_path = || OutputPath {
        slot: Name::new("assessment").unwrap(),
        fields: vec![Name::new("score").unwrap()],
    };
    let comparisons = [
        RouteComparison::Eq(CanonicalJson::boolean(true)),
        RouteComparison::In(vec![
            CanonicalJson::string("done"),
            CanonicalJson::string("revise"),
        ]),
        RouteComparison::Lt(1),
        RouteComparison::Le(2),
        RouteComparison::Gt(3),
        RouteComparison::Ge(4),
    ];
    for comparison in comparisons {
        let identity = normalized_rule(RouteWhen::Output {
            path: output_path(),
            comparison,
        });
        assert_eq!(
            CanonicalRouteRuleIdentity::from_value(
                &CanonicalJson::parse(identity.as_bytes()).unwrap()
            )
            .unwrap(),
            identity
        );
    }

    for test in [
        ClassifiedTest::Value {
            source: ValuePath::parse("invocation.tier").unwrap(),
            comparison: RouteComparison::Eq(CanonicalJson::string("high")),
        },
        ClassifiedTest::Detail(RouteDetail {
            code: DetailCode::NonzeroExit,
            evidence: Some(RouteDetailEvidence::ExitCode(2)),
        }),
        ClassifiedTest::Detail(RouteDetail {
            code: DetailCode::SlotMissing,
            evidence: Some(RouteDetailEvidence::Slot(Name::new("report").unwrap())),
        }),
    ] {
        let disposition = match &test {
            ClassifiedTest::Value { .. } => Disposition::Resolved,
            ClassifiedTest::Detail(detail) => detail.code.disposition(),
            ClassifiedTest::Attempt(_) => unreachable!("attempts are covered below"),
        };
        assert!(
            CanonicalRouteRuleIdentity::from_value(
                &CanonicalJson::parse(
                    normalized_rule(RouteWhen::Classified { disposition, test }).as_bytes()
                )
                .unwrap()
            )
            .is_ok()
        );
    }

    let attempts = [
        RouteAttempt::Exited(2),
        RouteAttempt::Signalled(9),
        RouteAttempt::TimedOut,
        RouteAttempt::NeverLaunched(PreLaunchMatch::SandboxUnavailable(Some(
            UnavailableReason::ALL[0],
        ))),
        RouteAttempt::NeverLaunched(PreLaunchMatch::SandboxRefused),
        RouteAttempt::NeverLaunched(PreLaunchMatch::SandboxSetupFailed {
            stage: Some(SetupStage::ALL[0]),
            step: Some(SetupStep::ALL[0]),
        }),
        RouteAttempt::NeverLaunched(PreLaunchMatch::SandboxSpawnFailed),
        RouteAttempt::NeverLaunched(PreLaunchMatch::SecretUnavailable(Some(
            SecretUnavailable::ALL[0],
        ))),
        RouteAttempt::NeverLaunched(PreLaunchMatch::CaptureUnenforceable),
    ];
    for attempt in attempts {
        let identity = normalized_rule(RouteWhen::Classified {
            disposition: Disposition::ExecutionFailed,
            test: ClassifiedTest::Attempt(attempt),
        });
        assert!(
            CanonicalRouteRuleIdentity::from_value(
                &CanonicalJson::parse(identity.as_bytes()).unwrap()
            )
            .is_ok()
        );
    }
}

#[test]
fn route_comparison_codec_rejects_malformed_and_nonscalar_operands() {
    let object_value = object(&[("nested", CanonicalJson::boolean(true))]);
    let cases = [
        object(&[
            ("operator", CanonicalJson::string("eq")),
            ("value", object_value.clone()),
        ]),
        object(&[
            ("operator", CanonicalJson::string("in")),
            ("values", CanonicalJson::array([])),
        ]),
        object(&[
            ("operator", CanonicalJson::string("in")),
            (
                "values",
                CanonicalJson::array([
                    CanonicalJson::string("same"),
                    CanonicalJson::string("same"),
                ]),
            ),
        ]),
        object(&[
            ("operator", CanonicalJson::string("in")),
            ("values", CanonicalJson::array([object_value])),
        ]),
        object(&[
            ("operator", CanonicalJson::string("lt")),
            ("threshold", CanonicalJson::number(1.5).unwrap()),
        ]),
        object(&[("operator", CanonicalJson::string("approx"))]),
    ];
    for comparison in cases {
        assert!(validate_comparison(&comparison, "comparison").is_err());
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one malformed-shape matrix exercises every fail-closed normalized route form"
)]
fn normalized_route_identity_decoder_refuses_every_malformed_shape() {
    let output_when = object(&[
        ("kind", CanonicalJson::string("output")),
        (
            "path",
            object(&[
                ("slot", CanonicalJson::string("result")),
                ("fields", CanonicalJson::array([])),
            ]),
        ),
        (
            "comparison",
            object(&[
                ("operator", CanonicalJson::string("eq")),
                ("value", CanonicalJson::string("ok")),
            ]),
        ),
    ]);
    let classified_when = object(&[
        ("kind", CanonicalJson::string("classified")),
        ("disposition", CanonicalJson::string("resolved")),
        (
            "test",
            object(&[
                ("kind", CanonicalJson::string("value")),
                ("source", CanonicalJson::string("invocation.tier")),
                (
                    "comparison",
                    object(&[
                        ("operator", CanonicalJson::string("eq")),
                        ("value", CanonicalJson::string("high")),
                    ]),
                ),
            ]),
        ),
    ]);
    let otherwise_when = object(&[("kind", CanonicalJson::string("otherwise"))]);
    let rule = |when| {
        object(&[
            (
                "to",
                CanonicalJson::array([CanonicalJson::string("report")]),
            ),
            ("when", when),
        ])
    };
    let cases = [
        CanonicalJson::string("not an object"),
        object(&[("to", CanonicalJson::array([]))]),
        object(&[
            ("to", CanonicalJson::string("report")),
            ("when", otherwise_when.clone()),
        ]),
        object(&[
            (
                "to",
                CanonicalJson::array([CanonicalJson::string("bad.name")]),
            ),
            ("when", otherwise_when.clone()),
        ]),
        object(&[
            (
                "to",
                CanonicalJson::array([
                    CanonicalJson::string("report"),
                    CanonicalJson::string("report"),
                ]),
            ),
            ("when", otherwise_when.clone()),
        ]),
        rule(CanonicalJson::null()),
        rule(object(&[("kind", CanonicalJson::string("mystery"))])),
        rule(object(&[
            ("kind", CanonicalJson::string("otherwise")),
            ("extra", CanonicalJson::boolean(true)),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            ("path", CanonicalJson::null()),
            ("comparison", CanonicalJson::null()),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            (
                "path",
                object(&[
                    ("slot", CanonicalJson::string("")),
                    ("fields", CanonicalJson::array([])),
                ]),
            ),
            (
                "comparison",
                object(&[
                    ("operator", CanonicalJson::string("eq")),
                    ("value", CanonicalJson::string("ok")),
                ]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            (
                "path",
                object(&[
                    ("slot", CanonicalJson::string("result")),
                    ("fields", CanonicalJson::array([CanonicalJson::integer(1)])),
                ]),
            ),
            (
                "comparison",
                object(&[
                    ("operator", CanonicalJson::string("eq")),
                    ("value", CanonicalJson::string("ok")),
                ]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            (
                "path",
                object(&[
                    ("slot", CanonicalJson::string("result")),
                    ("fields", CanonicalJson::null()),
                ]),
            ),
            (
                "comparison",
                object(&[
                    ("operator", CanonicalJson::string("eq")),
                    ("value", CanonicalJson::string("ok")),
                ]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            (
                "path",
                object(&[
                    ("slot", CanonicalJson::string("result")),
                    ("fields", CanonicalJson::array([])),
                ]),
            ),
            ("comparison", object(&[])),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("output")),
            (
                "path",
                object(&[
                    ("slot", CanonicalJson::string("result")),
                    ("fields", CanonicalJson::array([])),
                ]),
            ),
            (
                "comparison",
                object(&[
                    ("operator", CanonicalJson::string("in")),
                    ("values", CanonicalJson::null()),
                ]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string("unknown")),
            ("test", CanonicalJson::null()),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string("resolved")),
            ("test", object(&[])),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string("resolved")),
            (
                "test",
                object(&[("kind", CanonicalJson::string("unknown"))]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string("resolved")),
            (
                "test",
                object(&[
                    ("kind", CanonicalJson::string("value")),
                    ("source", CanonicalJson::string("bad..path")),
                    ("comparison", CanonicalJson::null()),
                ]),
            ),
        ])),
        rule(object(&[
            ("kind", CanonicalJson::string("classified")),
            ("disposition", CanonicalJson::string("resolved")),
            (
                "test",
                object(&[
                    ("kind", CanonicalJson::string("detail")),
                    (
                        "detail",
                        object(&[("code", CanonicalJson::string("timeout"))]),
                    ),
                ]),
            ),
        ])),
    ];

    for invalid in cases {
        assert!(validate_rule_identity(&invalid).is_err(), "{invalid:?}");
    }
    assert!(validate_rule_identity(&rule(output_when)).is_ok());
    assert!(validate_rule_identity(&rule(classified_when)).is_ok());
}

#[test]
fn detail_and_attempt_predicate_codecs_accept_registered_shapes_and_refuse_drift() {
    let nonzero = object(&[
        (
            "code",
            CanonicalJson::string(DetailCode::NonzeroExit.keyword()),
        ),
        ("exit_code", CanonicalJson::number(3.0).unwrap()),
    ]);
    assert_eq!(
        validate_detail_predicate(&nonzero, "detail").unwrap(),
        DetailCode::NonzeroExit
    );
    let slot = object(&[
        (
            "code",
            CanonicalJson::string(DetailCode::SlotMissing.keyword()),
        ),
        ("slot", CanonicalJson::string("report")),
    ]);
    assert_eq!(
        validate_detail_predicate(&slot, "detail").unwrap(),
        DetailCode::SlotMissing
    );
    let absent = object(&[("code", CanonicalJson::string(DetailCode::Timeout.keyword()))]);
    assert_eq!(
        validate_detail_predicate(&absent, "detail").unwrap(),
        DetailCode::Timeout
    );
    let invalid_detail = object(&[
        (
            "code",
            CanonicalJson::string(DetailCode::NonzeroExit.keyword()),
        ),
        ("exit_code", CanonicalJson::string("three")),
    ]);
    assert!(validate_detail_predicate(&invalid_detail, "detail").is_err());
    for invalid in [
        object(&[]),
        object(&[("code", CanonicalJson::integer(1))]),
        object(&[("code", CanonicalJson::string("unknown"))]),
        object(&[
            (
                "code",
                CanonicalJson::string(DetailCode::SlotMissing.keyword()),
            ),
            ("slot", CanonicalJson::string("")),
        ]),
        object(&[
            ("code", CanonicalJson::string(DetailCode::Timeout.keyword())),
            ("unexpected", CanonicalJson::boolean(true)),
        ]),
    ] {
        assert!(validate_detail_predicate(&invalid, "detail").is_err());
    }

    for attempt in [
        object(&[
            ("kind", CanonicalJson::string("exited")),
            ("code", CanonicalJson::number(3.0).unwrap()),
        ]),
        object(&[
            ("kind", CanonicalJson::string("signalled")),
            ("signal", CanonicalJson::number(9.0).unwrap()),
        ]),
        object(&[("kind", CanonicalJson::string("timed_out"))]),
    ] {
        assert!(validate_attempt_predicate(&attempt, "attempt").is_ok());
    }
    assert!(
        validate_attempt_predicate(
            &object(&[("kind", CanonicalJson::string("mystery"))]),
            "attempt"
        )
        .is_err()
    );
    for invalid in [
        object(&[]),
        object(&[
            ("kind", CanonicalJson::string("exited")),
            ("code", CanonicalJson::number(2_147_483_648.0).unwrap()),
        ]),
        object(&[
            ("kind", CanonicalJson::string("timed_out")),
            ("extra", CanonicalJson::boolean(true)),
        ]),
    ] {
        assert!(validate_attempt_predicate(&invalid, "attempt").is_err());
    }
}

#[test]
fn prelaunch_predicate_codec_accepts_typed_subcategories_and_refuses_incompatible_details() {
    let unavailable = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_unavailable")),
        (
            "reason",
            CanonicalJson::string(UnavailableReason::ALL[0].keyword()),
        ),
    ]);
    assert!(validate_attempt_predicate(&unavailable, "attempt").is_ok());

    let setup_step = SetupStep::ALL[0];
    let setup = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_setup_failed")),
        ("stage", CanonicalJson::string(setup_step.stage().keyword())),
        ("step", CanonicalJson::string(setup_step.keyword())),
    ]);
    assert!(validate_prelaunch_predicate(&setup, "attempt").is_ok());

    let secret = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("secret_unresolved")),
        (
            "reason",
            CanonicalJson::string(SecretUnavailable::ALL[0].keyword()),
        ),
    ]);
    assert!(validate_prelaunch_predicate(&secret, "attempt").is_ok());

    let incompatible_step = SetupStep::ALL
        .into_iter()
        .find(|step| {
            step.stage() != SetupStage::NamespaceCreation
                && !matches!(step, SetupStep::ProtocolDecode | SetupStep::DeathSignal)
        })
        .expect("the setup vocabulary has a non-namespace step");
    let incompatible_setup = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_setup_failed")),
        ("stage", CanonicalJson::string("namespace-creation")),
        ("step", CanonicalJson::string(incompatible_step.keyword())),
    ]);
    assert!(validate_prelaunch_predicate(&incompatible_setup, "attempt").is_err());

    let unknown_category = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("unknown")),
    ]);
    assert!(validate_prelaunch_predicate(&unknown_category, "attempt").is_err());
}

#[test]
fn prelaunch_predicate_codec_allows_category_only_and_partial_setup_matches() {
    for category in [
        "sandbox_unavailable",
        "sandbox_refused",
        "sandbox_spawn_failed",
        "sandbox_setup_failed",
        "capture_unenforceable",
        "secret_unresolved",
    ] {
        let category_only = object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string(category)),
        ]);
        assert!(validate_prelaunch_predicate(&category_only, "attempt").is_ok());
    }

    let step = SetupStep::ALL[0];
    let stage_only = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_setup_failed")),
        ("stage", CanonicalJson::string(step.stage().keyword())),
    ]);
    let step_only = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_setup_failed")),
        ("step", CanonicalJson::string(step.keyword())),
    ]);
    let dual_stage = object(&[
        ("kind", CanonicalJson::string("never_launched")),
        ("category", CanonicalJson::string("sandbox_setup_failed")),
        ("stage", CanonicalJson::string(SetupStage::ALL[0].keyword())),
        (
            "step",
            CanonicalJson::string(SetupStep::ProtocolDecode.keyword()),
        ),
    ]);
    for predicate in [stage_only, step_only, dual_stage] {
        assert!(validate_prelaunch_predicate(&predicate, "attempt").is_ok());
    }
}

#[test]
fn prelaunch_predicate_codec_refuses_unknown_subtype_values() {
    for invalid in [
        object(&[("kind", CanonicalJson::string("never_launched"))]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::integer(1)),
        ]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string("sandbox_unavailable")),
            ("reason", CanonicalJson::string("unknown")),
        ]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string("secret_unresolved")),
            ("reason", CanonicalJson::string("unknown")),
        ]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string("sandbox_setup_failed")),
            ("stage", CanonicalJson::string("unknown")),
        ]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string("sandbox_setup_failed")),
            ("step", CanonicalJson::string("unknown")),
        ]),
        object(&[
            ("kind", CanonicalJson::string("never_launched")),
            ("category", CanonicalJson::string("sandbox_refused")),
            ("extra", CanonicalJson::boolean(true)),
        ]),
    ] {
        assert!(validate_prelaunch_predicate(&invalid, "attempt").is_err());
    }
}

#[test]
fn route_fact_codec_round_trips_all_typed_selector_variants() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let visit = record_id(RecordKind::LoopVisit);
    let waking_result = record_id(RecordKind::WakingResult);
    let mut facts = vec![
        EvaluatedRouteFact::Disposition { fate: fate.id() },
        EvaluatedRouteFact::TerminalDetail {
            source: waking_result,
            member: None,
        },
        EvaluatedRouteFact::TerminalDetail {
            source: record_id(RecordKind::InputConflict),
            member: Some(RouteDetailEvidenceMember::Slot),
        },
        EvaluatedRouteFact::Attempt { waking_result },
        EvaluatedRouteFact::Value(RouteValueSelector::Invocation {
            invocation_values: record_id(RecordKind::InvocationValues),
            argument: Name::new("tier").unwrap(),
            fields: vec![Name::new("level").unwrap()],
        }),
        EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit,
            value: VisitValueSelector::Carry(Name::new("plan").unwrap()),
            fields: vec![],
        }),
        EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit,
            value: VisitValueSelector::Number,
            fields: vec![],
        }),
        EvaluatedRouteFact::Value(RouteValueSelector::Visit {
            visit,
            value: VisitValueSelector::MaxVisits,
            fields: vec![],
        }),
        EvaluatedRouteFact::Value(RouteValueSelector::Resolution {
            resolution: record_id(RecordKind::ActivationResolution),
            slot: Name::new("assessment").unwrap(),
            fields: vec![Name::new("score").unwrap()],
        }),
    ];
    facts.sort();
    let record = RouteDecisionRecord {
        id: record_id(RecordKind::RouteDecision),
        continuation: continuation.id(),
        source_activation: source.activation_id(),
        route_site: source.summon().clone(),
        terminal_fate: fate.id(),
        visit: Some(visit),
        cohort: Some(record_id(RecordKind::RouteDecision)),
        waking_result: Some(waking_result),
        evaluated_facts: facts,
        matching: RouteDecisionMatch::NoMatch,
        requested_targets: vec![],
        admitted_targets: vec![],
        observed_at: ObservationTimestamp::new(1_759_500_000_999, ClockQuality::Unknown),
    };
    assert_eq!(
        RouteDecisionRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
}

#[test]
fn route_record_and_rule_identity_accessors_preserve_the_decision_key() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let current = RouteDecisionRecord::new(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        vec![],
        vec![],
    )
    .unwrap();
    assert!(current.observed_at().utc_ms() > 0);

    let record = fixture();
    let key = record.causal_key();
    assert_eq!(record.id().kind(), RecordKind::RouteDecision);
    assert_eq!(record.continuation(), key.continuation());
    assert_eq!(record.source_activation(), key.source_activation());
    assert_eq!(record.route_site(), key.route_site());
    assert_eq!(record.visit(), key.visit());
    assert_eq!(key.continuation(), record.continuation());
    assert_eq!(key.source_activation(), record.source_activation());
    assert_eq!(key.route_site(), record.route_site());
    assert_eq!(key.visit(), record.visit());
    assert_eq!(
        record.terminal_fate().kind(),
        RecordKind::ActivationResolution
    );
    assert_eq!(record.cohort(), None);
    assert_eq!(record.waking_result(), None);
    assert_eq!(record.evaluated_facts().len(), 1);
    assert!(matches!(record.matching(), RouteDecisionMatch::Rules(_)));
    assert_eq!(record.requested_targets(), record.admitted_targets());
    assert_eq!(record.observed_at().utc_ms(), 1_759_500_000_123);
    assert_eq!(record.content_references().count(), 0);

    let ordinary = ordinary_rule("report");
    assert!(!ordinary.is_otherwise());
    assert_eq!(
        CanonicalRouteRuleIdentity::from_canonical_bytes(ordinary.as_bytes()).unwrap(),
        ordinary
    );
    let value = ordinary.to_value().unwrap();
    assert_eq!(
        CanonicalRouteRuleIdentity::from_value(&value).unwrap(),
        ordinary
    );
    let normalized = normalized_route_rule_identity(&RouteRule {
        when: RouteWhen::Output {
            path: OutputPath {
                slot: Name::new("assessment").unwrap(),
                fields: vec![Name::new("verdict").unwrap()],
            },
            comparison: RouteComparison::Eq(CanonicalJson::string("done")),
        },
        targets: BTreeSet::from([Name::new("report").unwrap()]),
    })
    .unwrap();
    assert_eq!(
        CanonicalRouteRuleIdentity::from_rule_identity(&normalized).unwrap(),
        ordinary
    );
    assert!(fallback_rule().is_otherwise());

    for member in [
        RouteDetailEvidenceMember::ExitCode,
        RouteDetailEvidenceMember::Signal,
        RouteDetailEvidenceMember::Slot,
    ] {
        let keyword = member.keyword();
        assert_eq!(
            RouteDetailEvidenceMember::from_keyword(keyword),
            Some(member)
        );
    }
    let fact = EvaluatedRouteFact::Attempt {
        waking_result: record_id(RecordKind::WakingResult),
    };
    assert_eq!(fact.partial_cmp(&fact), Some(Ordering::Equal));
    assert_eq!(fact.cmp(&fact), Ordering::Equal);
}

#[test]
fn route_record_convenience_constructors_and_detail_keyword_mapping_are_exercised() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let make = |id| {
        RouteDecisionRecord::new(
            id,
            &source,
            &fate,
            None,
            None,
            None,
            vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
            RouteDecisionMatch::NoMatch,
            Vec::new(),
            Vec::new(),
        )
        .unwrap()
    };

    let current = make(record_id(RecordKind::RouteDecision));
    assert!(current.observed_at().utc_ms() > 0);
    let explicit = RouteDecisionRecord::new_at(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
        ObservationTimestamp::new(1_759_500_000_321, giwri_domain::ClockQuality::Unknown),
    )
    .unwrap();
    assert_eq!(explicit.observed_at().utc_ms(), 1_759_500_000_321);
    let continuation_scoped = RouteDecisionRecord::new_in_continuation(
        record_id(RecordKind::RouteDecision),
        continuation.id(),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(continuation_scoped.continuation(), continuation.id());

    for (member, keyword) in [
        (RouteDetailEvidenceMember::ExitCode, "exit_code"),
        (RouteDetailEvidenceMember::Signal, "signal"),
        (RouteDetailEvidenceMember::Slot, "slot"),
    ] {
        assert_eq!(member.keyword(), keyword);
        assert_eq!(
            RouteDetailEvidenceMember::from_keyword(keyword),
            Some(member)
        );
    }
    assert_eq!(RouteDetailEvidenceMember::from_keyword("unknown"), None);
}

#[test]
fn route_decision_and_its_selected_obligation_admit_as_one_group() {
    let continuation = continuation();
    let source = activation(continuation.id(), "decide");
    let fate = resolved_fate(&source);
    let mut rules = vec![ordinary_rule("report"), ordinary_rule("upload")];
    rules.sort();
    let decision = RouteDecisionRecord::new(
        record_id(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::Rules(rules),
        vec![Name::new("report").unwrap(), Name::new("upload").unwrap()],
        vec![Name::new("report").unwrap(), Name::new("upload").unwrap()],
    )
    .unwrap();
    let make_obligation = |target: &str| {
        EdgeObligationRecord::new(
            record_id(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(Name::new("decide").unwrap()),
            Name::new(target).unwrap(),
            None,
            Some(decision.id()),
            vec![],
        )
        .unwrap()
    };
    let obligations = [make_obligation("report"), make_obligation("upload")];
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let registry = MemoryRecordRegistry::new();
    record_route_admission(&content, &registry, &decision, &obligations)
        .expect("the decision and complete edge set are finalized together");
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RouteDecision))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::EdgeObligation))
            .unwrap()
            .len(),
        2
    );

    let interrupted =
        MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(AbortMidTransaction)));
    assert!(record_route_admission(&content, &interrupted, &decision, &obligations).is_err());
    assert_eq!(
        interrupted.enumerate(None).unwrap(),
        [] as [giwri_store::RegisteredRecord; 0]
    );

    let invalid = EdgeObligationRecord::new(
        record_id(RecordKind::EdgeObligation),
        &continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: decision.id(),
        },
        Some(Name::new("decide").unwrap()),
        Name::new("not_admitted").unwrap(),
        None,
        None,
        vec![],
    )
    .unwrap();
    let empty_registry = MemoryRecordRegistry::new();
    assert!(record_route_admission(&content, &empty_registry, &decision, &[invalid]).is_err());
    assert_eq!(
        empty_registry.enumerate(None).unwrap(),
        [] as [giwri_store::RegisteredRecord; 0]
    );
}
