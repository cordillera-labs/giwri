use super::*;
use crate::provenance::{GraphInstanceRecord, GraphInstanceSource};
use crate::record_encoding::member;
use giwri_domain::ClockQuality;
use std::path::PathBuf;

fn record_id(kind: RecordKind) -> RecordId {
    RecordId::generate(kind)
}

fn continuation() -> ExecutionContinuationRecord {
    let graph = GraphInstanceRecord::new(
        record_id(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"definition"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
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
    ExecutionContinuationRecord::root(record_id(RecordKind::ExecutionContinuation), graph.id())
        .unwrap()
}

fn id_name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn branches_satisfied() -> Vec<JoinRequiredBranch> {
    let mut branches = vec![
        JoinRequiredBranch::satisfied(
            record_id(RecordKind::EdgeObligation),
            id_name("inspect_draft"),
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::ActivationResolution),
        ),
        JoinRequiredBranch::satisfied(
            record_id(RecordKind::EdgeObligation),
            id_name("inspect_revision"),
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::ActivationResolution),
        ),
    ];
    branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    branches
}

fn eligible_fixture() -> JoinDecisionRecord {
    JoinDecisionRecord::new_at(
        record_id(RecordKind::JoinDecision),
        &continuation(),
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        Some(record_id(RecordKind::LoopVisit)),
        branches_satisfied(),
        JoinDecisionOutcome::Eligible {
            activation: giwri_domain::ActivationId::generate(),
        },
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap()
}

#[test]
fn join_decision_has_a_closed_canonical_v1_encoding_and_causal_key() {
    let record = eligible_fixture();
    assert_eq!(
        JoinDecisionRecord::decode(&record.to_canonical_bytes()).unwrap(),
        record
    );
    assert_eq!(record.causal_key().continuation(), record.continuation());
    assert_eq!(record.causal_key().join_summon(), record.join_summon());
    assert_eq!(record.causal_key().cohort(), record.cohort());
    assert_eq!(record.causal_key().visit(), record.visit());
    assert_eq!(record.id().kind(), RecordKind::JoinDecision);
    assert_eq!(record.join_summon(), &id_name("choose"));
    assert_eq!(record.required_branches().len(), 2);
    assert!(matches!(
        record.outcome(),
        JoinDecisionOutcome::Eligible { .. }
    ));
    assert_eq!(record.observed_at().utc_ms(), 1_759_500_000_123);
    assert_eq!(record.content_references().count(), 0);
    for branch in record.required_branches() {
        assert_eq!(branch.fork_obligation().kind(), RecordKind::EdgeObligation);
        assert!(!branch.expected_source().as_str().is_empty());
        assert_eq!(
            branch.join_obligation().unwrap().kind(),
            RecordKind::EdgeObligation
        );
        assert!(matches!(
            branch.evidence(),
            JoinBranchEvidence::Satisfied { .. }
        ));
    }
}

#[test]
fn skipped_join_records_closed_and_blocked_fork_paths() {
    let mut branches = vec![
        JoinRequiredBranch::closed(
            record_id(RecordKind::EdgeObligation),
            id_name("inspect_draft"),
            None,
            JoinPathClosure::RouteDecision {
                decision: record_id(RecordKind::RouteDecision),
            },
        ),
        JoinRequiredBranch::blocked(
            record_id(RecordKind::EdgeObligation),
            id_name("inspect_revision"),
            Some(record_id(RecordKind::EdgeObligation)),
            // Replaced below with the closed branch's fork obligation after sorting.
            record_id(RecordKind::EdgeObligation),
        ),
    ];
    branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    let closed = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Closed { .. }))
        .unwrap()
        .fork_obligation();
    let blocked_branch = branches
        .iter_mut()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap();
    blocked_branch.evidence = JoinBranchEvidence::Blocked { blocked_by: closed };
    let blocked = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap()
        .fork_obligation();

    let record = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation(),
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        None,
        branches,
        JoinDecisionOutcome::Skipped {
            blocked_paths: vec![blocked],
        },
    )
    .unwrap();
    let decoded = JoinDecisionRecord::decode(&record.to_canonical_bytes()).unwrap();
    assert_eq!(decoded, record);
    assert_eq!(decoded.visit(), None);
    assert_eq!(closed.kind(), RecordKind::EdgeObligation);
}

#[test]
fn join_decision_rejects_wrong_reference_kinds_unsorted_sets_and_outcome_drift() {
    let continuation = continuation();
    let valid_branches = branches_satisfied();
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            valid_branches.clone(),
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_ok()
    );

    let mut unsorted = valid_branches.clone();
    unsorted.reverse();
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            unsorted,
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_err()
    );

    let mut mixed = branches_satisfied();
    mixed[0].evidence = JoinBranchEvidence::Closed {
        cause: JoinPathClosure::RouteDecision {
            decision: record_id(RecordKind::RouteDecision),
        },
    };
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            mixed,
            JoinDecisionOutcome::Skipped {
                blocked_paths: vec![],
            },
        )
        .is_err()
    );

    let mut wrong_ref = valid_branches;
    wrong_ref[0].join_obligation = Some(record_id(RecordKind::Activation));
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            wrong_ref,
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_err()
    );

    let closed = JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("inspect_draft"),
        None,
        JoinPathClosure::TerminalDisposition {
            disposition: record_id(RecordKind::TerminalDisposition),
        },
    );
    let mut skipped = vec![closed];
    skipped.sort_by_key(|branch| branch.fork_obligation().to_string());
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            skipped,
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_err()
    );
}

#[test]
fn join_decision_decoder_rejects_unknown_members_and_inconsistent_blocked_paths() {
    let record = eligible_fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    members.push(member("future_member", CanonicalJson::boolean(true)));
    let unknown = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(matches!(
        JoinDecisionRecord::decode(&unknown),
        Err(RecordDecodeError::UnclaimedMember(name)) if name == "future_member"
    ));

    let continuation = continuation();
    let closed = JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("inspect_draft"),
        None,
        JoinPathClosure::RouteDecision {
            decision: record_id(RecordKind::RouteDecision),
        },
    );
    let mut branches = vec![
        closed,
        JoinRequiredBranch::blocked(
            record_id(RecordKind::EdgeObligation),
            id_name("inspect_revision"),
            None,
            // Replaced with the closed branch's identity below.
            record_id(RecordKind::EdgeObligation),
        ),
    ];
    branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    let closed_id = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Closed { .. }))
        .unwrap()
        .fork_obligation();
    let blocked_branch = branches
        .iter_mut()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap();
    blocked_branch.evidence = JoinBranchEvidence::Blocked {
        blocked_by: closed_id,
    };
    let blocked_id = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap()
        .fork_obligation();
    let skipped = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation,
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        None,
        branches,
        JoinDecisionOutcome::Skipped {
            blocked_paths: vec![blocked_id],
        },
    )
    .unwrap();
    let parsed_body = CanonicalJson::parse(&skipped.to_canonical_bytes()).unwrap();
    let mut members = parsed_body.members().unwrap().to_vec();
    let outcome = members
        .iter_mut()
        .find(|(name, _)| name == "outcome")
        .unwrap();
    let mut outcome_members = outcome.1.members().unwrap().to_vec();
    let blocked_paths = outcome_members
        .iter_mut()
        .find(|(name, _)| name == "blocked_paths")
        .unwrap();
    blocked_paths.1 = CanonicalJson::array([CanonicalJson::string(
        record.required_branches()[0].fork_obligation().to_string(),
    )]);
    outcome.1 = CanonicalJson::object_of_distinct_members(outcome_members);
    let body = CanonicalJson::object_of_distinct_members(members);
    assert!(JoinDecisionRecord::decode(&body.to_canonical_bytes()).is_err());

    let mut members = parsed_body.members().unwrap().to_vec();
    let outcome = members
        .iter_mut()
        .find(|(name, _)| name == "outcome")
        .unwrap();
    let mut outcome_members = outcome.1.members().unwrap().to_vec();
    let blocked_paths = outcome_members
        .iter_mut()
        .find(|(name, _)| name == "blocked_paths")
        .unwrap();
    blocked_paths.1 = CanonicalJson::array([
        CanonicalJson::string(blocked_id.to_string()),
        CanonicalJson::string(blocked_id.to_string()),
    ]);
    outcome.1 = CanonicalJson::object_of_distinct_members(outcome_members);
    let duplicate = CanonicalJson::object_of_distinct_members(members);
    assert!(JoinDecisionRecord::decode(&duplicate.to_canonical_bytes()).is_err());
}

#[test]
fn join_decision_decoder_rejects_wrong_family_optional_join_obligation() {
    let record = eligible_fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    let branches = members
        .iter_mut()
        .find(|(name, _)| name == "required_branches")
        .unwrap();
    let mut branch_values = branches.1.items().unwrap().to_vec();
    let mut branch = branch_values[0].members().unwrap().to_vec();
    let join_obligation = branch
        .iter_mut()
        .find(|(name, _)| name == "join_obligation")
        .unwrap();
    join_obligation.1 = CanonicalJson::string(record_id(RecordKind::Capture).to_string());
    branch_values[0] = CanonicalJson::object_of_distinct_members(branch);
    branches.1 = CanonicalJson::array(branch_values);
    let invalid = CanonicalJson::object_of_distinct_members(members);

    assert!(JoinDecisionRecord::decode(&invalid.to_canonical_bytes()).is_err());
}

#[test]
fn branch_codec_covers_each_closed_evidence_and_path_closure() {
    let blocked_by = record_id(RecordKind::EdgeObligation);
    let branches = [
        JoinRequiredBranch::satisfied(
            record_id(RecordKind::EdgeObligation),
            id_name("satisfied"),
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::ActivationResolution),
        ),
        JoinRequiredBranch::closed(
            record_id(RecordKind::EdgeObligation),
            id_name("route_closed"),
            None,
            JoinPathClosure::RouteDecision {
                decision: record_id(RecordKind::RouteDecision),
            },
        ),
        JoinRequiredBranch::closed(
            record_id(RecordKind::EdgeObligation),
            id_name("terminal_closed"),
            Some(record_id(RecordKind::EdgeObligation)),
            JoinPathClosure::TerminalDisposition {
                disposition: record_id(RecordKind::TerminalDisposition),
            },
        ),
        JoinRequiredBranch::closed(
            record_id(RecordKind::EdgeObligation),
            id_name("resolved_closed"),
            Some(record_id(RecordKind::EdgeObligation)),
            JoinPathClosure::ResolvedTerminal {
                resolution: record_id(RecordKind::ActivationResolution),
            },
        ),
        JoinRequiredBranch::blocked(
            record_id(RecordKind::EdgeObligation),
            id_name("blocked"),
            None,
            blocked_by,
        ),
    ];
    for branch in branches {
        let value = branch_value(&branch);
        let reader = BodyReader::test_item("required_branches", &value).unwrap();
        assert_eq!(decode_branch(&reader).unwrap(), branch);
    }
}
