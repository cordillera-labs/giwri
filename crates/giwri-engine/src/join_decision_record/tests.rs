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
    let canonical = record.to_canonical_bytes();
    assert_eq!(JoinDecisionRecord::decode(&canonical).unwrap(), record);
    let mut with_leading_space = vec![b' '];
    with_leading_space.extend_from_slice(&canonical);
    assert!(JoinDecisionRecord::decode(&with_leading_space).is_err());
    assert_eq!(record.causal_key().continuation(), record.continuation());
    assert_eq!(record.causal_key().join_summon(), record.join_summon());
    assert_eq!(record.cohort().kind(), RecordKind::RouteDecision);
    assert_eq!(
        record.causal_key().fork_obligations(),
        record
            .required_branches()
            .iter()
            .map(JoinRequiredBranch::fork_obligation)
            .collect::<Vec<_>>()
    );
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
        assert_ne!(branch.expected_source().as_str(), "");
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
fn causal_key_uses_the_unordered_branch_root_set_not_only_the_shared_cohort() {
    let continuation = continuation();
    let cohort = record_id(RecordKind::RouteDecision);
    let visit = Some(record_id(RecordKind::LoopVisit));
    let first_branches = branches_satisfied();
    let first = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation,
        id_name("choose"),
        cohort,
        visit,
        first_branches.clone(),
        JoinDecisionOutcome::Eligible {
            activation: giwri_domain::ActivationId::generate(),
        },
    )
    .unwrap();

    let different_cohort = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation,
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        visit,
        first.required_branches().to_vec(),
        JoinDecisionOutcome::Eligible {
            activation: giwri_domain::ActivationId::generate(),
        },
    )
    .unwrap();
    assert_eq!(
        first.causal_key(),
        different_cohort.causal_key(),
        "the branch-root set, not cohort provenance, identifies the causal join"
    );

    let mut changed_branches = first_branches;
    changed_branches[0].fork_obligation = record_id(RecordKind::EdgeObligation);
    changed_branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    let changed = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation,
        id_name("choose"),
        cohort,
        visit,
        changed_branches,
        JoinDecisionOutcome::Eligible {
            activation: giwri_domain::ActivationId::generate(),
        },
    )
    .unwrap();

    assert_ne!(first.causal_key(), changed.causal_key());
    assert_eq!(
        first.causal_key().fork_obligations(),
        first
            .required_branches()
            .iter()
            .map(JoinRequiredBranch::fork_obligation)
            .collect::<Vec<_>>()
    );

    let mut reversed_branches = first.required_branches().to_vec();
    reversed_branches.reverse();
    let reordered = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation,
        id_name("choose"),
        cohort,
        visit,
        reversed_branches,
        JoinDecisionOutcome::Eligible {
            activation: giwri_domain::ActivationId::generate(),
        },
    )
    .expect("construction canonicalizes an unordered branch-root set");
    assert_eq!(reordered.causal_key(), first.causal_key());
    assert_eq!(reordered.required_branches(), first.required_branches());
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
fn skipped_join_canonicalizes_the_unordered_blocked_path_set() {
    let mut branches = vec![
        JoinRequiredBranch::closed(
            record_id(RecordKind::EdgeObligation),
            id_name("closed"),
            None,
            JoinPathClosure::RouteDecision {
                decision: record_id(RecordKind::RouteDecision),
            },
        ),
        JoinRequiredBranch::blocked(
            record_id(RecordKind::EdgeObligation),
            id_name("blocked_a"),
            None,
            record_id(RecordKind::EdgeObligation),
        ),
        JoinRequiredBranch::blocked(
            record_id(RecordKind::EdgeObligation),
            id_name("blocked_b"),
            None,
            record_id(RecordKind::EdgeObligation),
        ),
    ];
    branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    let closed = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Closed { .. }))
        .unwrap()
        .fork_obligation();
    let mut blocked_paths: Vec<_> = branches
        .iter_mut()
        .filter_map(|branch| {
            if matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }) {
                branch.evidence = JoinBranchEvidence::Blocked { blocked_by: closed };
                Some(branch.fork_obligation())
            } else {
                None
            }
        })
        .collect();
    blocked_paths.reverse();

    let record = JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation(),
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        None,
        branches,
        JoinDecisionOutcome::Skipped { blocked_paths },
    )
    .expect("construction canonicalizes both unordered branch sets");
    let JoinDecisionOutcome::Skipped { blocked_paths } = record.outcome() else {
        panic!("the decision remains skipped")
    };
    assert!(
        blocked_paths
            .windows(2)
            .all(|pair| pair[0].to_string() < pair[1].to_string())
    );
    assert_eq!(
        blocked_paths,
        &record
            .required_branches()
            .iter()
            .filter(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
            .map(JoinRequiredBranch::fork_obligation)
            .collect::<Vec<_>>()
    );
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
    let reordered = JoinDecisionRecord::new(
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
    .expect("the public constructor treats required branches as an unordered set");
    assert_eq!(
        reordered
            .required_branches()
            .iter()
            .map(JoinRequiredBranch::fork_obligation)
            .collect::<Vec<_>>(),
        reordered.causal_key().fork_obligations()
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

    decoder_rejects_unsorted_required_branches(&record);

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

    assert_blocked_path_wrong_family_is_rejected(&parsed_body);
}

#[test]
fn join_decision_decoder_rejects_an_unknown_outcome_kind() {
    let record = skipped_join_fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    let outcome = members
        .iter_mut()
        .find(|(name, _)| name == "outcome")
        .unwrap();
    let mut outcome_members = outcome.1.members().unwrap().to_vec();
    outcome_members
        .iter_mut()
        .find(|(name, _)| name == "kind")
        .unwrap()
        .1 = CanonicalJson::string("future");
    outcome.1 = CanonicalJson::object_of_distinct_members(outcome_members);
    let unknown = CanonicalJson::object_of_distinct_members(members);

    assert!(matches!(
        JoinDecisionRecord::decode(&unknown.to_canonical_bytes()),
        Err(RecordDecodeError::UnreadableValue { member, value })
            if member == "outcome.kind" && value == "future"
    ));
}

fn skipped_join_fixture() -> JoinDecisionRecord {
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
            None,
            record_id(RecordKind::EdgeObligation),
        ),
    ];
    branches.sort_by_key(|branch| branch.fork_obligation().to_string());
    let closed = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Closed { .. }))
        .unwrap()
        .fork_obligation();
    let blocked = branches
        .iter_mut()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap();
    blocked.evidence = JoinBranchEvidence::Blocked { blocked_by: closed };
    let blocked_path = branches
        .iter()
        .find(|branch| matches!(branch.evidence(), JoinBranchEvidence::Blocked { .. }))
        .unwrap()
        .fork_obligation();

    JoinDecisionRecord::new(
        record_id(RecordKind::JoinDecision),
        &continuation(),
        id_name("choose"),
        record_id(RecordKind::RouteDecision),
        None,
        branches,
        JoinDecisionOutcome::Skipped {
            blocked_paths: vec![blocked_path],
        },
    )
    .unwrap()
}

fn decoder_rejects_unsorted_required_branches(record: &JoinDecisionRecord) {
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mut members = value.members().unwrap().to_vec();
    let required = members
        .iter_mut()
        .find(|(name, _)| name == "required_branches")
        .unwrap();
    let mut branches = required.1.items().unwrap().to_vec();
    branches.reverse();
    required.1 = CanonicalJson::array(branches);
    let unsorted = CanonicalJson::object_of_distinct_members(members).to_canonical_bytes();
    assert!(
        JoinDecisionRecord::decode(&unsorted).is_err(),
        "stored branch sets must retain the one canonical order"
    );
}

fn assert_blocked_path_wrong_family_is_rejected(body: &CanonicalJson) {
    let mut members = body.members().unwrap().to_vec();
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
        record_id(RecordKind::Capture).to_string(),
    )]);
    outcome.1 = CanonicalJson::object_of_distinct_members(outcome_members);
    let wrong_family = CanonicalJson::object_of_distinct_members(members);
    assert!(matches!(
        JoinDecisionRecord::decode(&wrong_family.to_canonical_bytes()),
        Err(RecordDecodeError::UnexpectedShape { member, .. })
            if member == "outcome.blocked_paths"
    ));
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
        JoinRequiredBranch::satisfied(
            record_id(RecordKind::EdgeObligation),
            id_name("capture_satisfied"),
            record_id(RecordKind::EdgeObligation),
            record_id(RecordKind::Capture),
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

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the one JoinDecision witness independently mutates each constructor and branch invariant"
)]
fn join_decision_validation_rejects_invalid_record_ids_and_branch_invariants() {
    let mut wrong_continuation = eligible_fixture();
    wrong_continuation.continuation = record_id(RecordKind::Capture);
    assert!(wrong_continuation.validate().is_err());

    let mut wrong_cohort = eligible_fixture();
    wrong_cohort.cohort = record_id(RecordKind::Capture);
    assert!(wrong_cohort.validate().is_err());

    let mut wrong_visit = eligible_fixture();
    wrong_visit.visit = Some(record_id(RecordKind::Capture));
    assert!(wrong_visit.validate().is_err());

    let continuation = continuation();
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            Vec::new(),
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_err()
    );

    let mut duplicate_join_edges = branches_satisfied();
    duplicate_join_edges[1].join_obligation = duplicate_join_edges[0].join_obligation;
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            duplicate_join_edges,
            JoinDecisionOutcome::Eligible {
                activation: giwri_domain::ActivationId::generate(),
            },
        )
        .is_err()
    );

    let self_blocked = JoinRequiredBranch::blocked(
        record_id(RecordKind::EdgeObligation),
        id_name("blocked"),
        None,
        record_id(RecordKind::EdgeObligation),
    );
    let self_blocked = JoinRequiredBranch {
        evidence: JoinBranchEvidence::Blocked {
            blocked_by: self_blocked.fork_obligation(),
        },
        ..self_blocked
    };
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            vec![self_blocked],
            JoinDecisionOutcome::Skipped {
                blocked_paths: Vec::new(),
            },
        )
        .is_err()
    );

    let closed = JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("closed"),
        None,
        JoinPathClosure::RouteDecision {
            decision: record_id(RecordKind::RouteDecision),
        },
    );
    let blocked = JoinRequiredBranch::blocked(
        record_id(RecordKind::EdgeObligation),
        id_name("blocked"),
        None,
        record_id(RecordKind::EdgeObligation),
    );
    let blocked_path = blocked.fork_obligation();
    assert!(
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            vec![closed, blocked],
            JoinDecisionOutcome::Skipped {
                blocked_paths: vec![blocked_path],
            },
        )
        .is_err()
    );

    let rejected = |branch: JoinRequiredBranch| {
        JoinDecisionRecord::new(
            record_id(RecordKind::JoinDecision),
            &continuation,
            id_name("choose"),
            record_id(RecordKind::RouteDecision),
            None,
            vec![branch],
            JoinDecisionOutcome::Skipped {
                blocked_paths: Vec::new(),
            },
        )
        .is_err()
    };
    let mut wrong_fork_family = JoinRequiredBranch::satisfied(
        record_id(RecordKind::EdgeObligation),
        id_name("wrong_fork"),
        record_id(RecordKind::EdgeObligation),
        record_id(RecordKind::ActivationResolution),
    );
    wrong_fork_family.fork_obligation = record_id(RecordKind::Capture);
    assert!(rejected(wrong_fork_family));
    assert!(rejected(JoinRequiredBranch::satisfied(
        record_id(RecordKind::EdgeObligation),
        id_name("satisfied"),
        record_id(RecordKind::EdgeObligation),
        record_id(RecordKind::TerminalDisposition),
    )));
    let mut no_satisfied_edge = JoinRequiredBranch::satisfied(
        record_id(RecordKind::EdgeObligation),
        id_name("satisfied"),
        record_id(RecordKind::EdgeObligation),
        record_id(RecordKind::ActivationResolution),
    );
    no_satisfied_edge.join_obligation = None;
    assert!(rejected(no_satisfied_edge));
    assert!(rejected(JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("route_closed"),
        None,
        JoinPathClosure::RouteDecision {
            decision: record_id(RecordKind::Capture),
        },
    )));
    assert!(rejected(JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("disposition_closed"),
        None,
        JoinPathClosure::TerminalDisposition {
            disposition: record_id(RecordKind::RouteDecision),
        },
    )));
    assert!(rejected(JoinRequiredBranch::closed(
        record_id(RecordKind::EdgeObligation),
        id_name("resolution_closed"),
        None,
        JoinPathClosure::ResolvedTerminal {
            resolution: record_id(RecordKind::TerminalDisposition),
        },
    )));
    assert!(rejected(JoinRequiredBranch::blocked(
        record_id(RecordKind::EdgeObligation),
        id_name("blocked"),
        None,
        record_id(RecordKind::Capture),
    )));
}

#[test]
fn join_decision_decoder_rejects_unknown_branch_evidence_and_closure_kinds() {
    type CanonicalMembers = Vec<(String, CanonicalJson)>;

    let record = skipped_join_fixture();
    let value = CanonicalJson::parse(&record.to_canonical_bytes()).unwrap();
    let mutate_branch_state = |mutate: &dyn Fn(&mut CanonicalMembers)| {
        let mut members = value.members().unwrap().to_vec();
        let branches = members
            .iter_mut()
            .find(|(name, _)| name == "required_branches")
            .unwrap();
        let mut branch_values = branches.1.items().unwrap().to_vec();
        let branch = branch_values
            .iter_mut()
            .find(|branch| {
                let state = branch
                    .members()
                    .unwrap()
                    .iter()
                    .find(|(name, _)| name == "state")
                    .unwrap()
                    .1
                    .members()
                    .unwrap();
                state
                    .iter()
                    .any(|(name, field)| name == "kind" && field.text() == Some("closed"))
            })
            .unwrap();
        let mut branch_members = branch.members().unwrap().to_vec();
        let state = branch_members
            .iter_mut()
            .find(|(name, _)| name == "state")
            .unwrap();
        let mut state_members = state.1.members().unwrap().to_vec();
        mutate(&mut state_members);
        state.1 = CanonicalJson::object_of_distinct_members(state_members);
        *branch = CanonicalJson::object_of_distinct_members(branch_members);
        branches.1 = CanonicalJson::array(branch_values);
        CanonicalJson::object_of_distinct_members(members)
    };

    let unknown_cause = mutate_branch_state(&|state| {
        state
            .iter_mut()
            .find(|(name, _)| name == "cause")
            .unwrap()
            .1 = CanonicalJson::string("future");
    });
    assert!(matches!(
        JoinDecisionRecord::decode(&unknown_cause.to_canonical_bytes()),
        Err(RecordDecodeError::UnreadableValue { member, value })
            if member == "state.cause" && value == "future"
    ));

    let unknown_evidence = mutate_branch_state(&|state| {
        state.iter_mut().find(|(name, _)| name == "kind").unwrap().1 =
            CanonicalJson::string("future");
    });
    assert!(matches!(
        JoinDecisionRecord::decode(&unknown_evidence.to_canonical_bytes()),
        Err(RecordDecodeError::UnreadableValue { member, value })
            if member == "state.kind" && value == "future"
    ));

    let eligible = eligible_fixture();
    let mut members = CanonicalJson::parse(&eligible.to_canonical_bytes())
        .unwrap()
        .members()
        .unwrap()
        .to_vec();
    let branches = members
        .iter_mut()
        .find(|(name, _)| name == "required_branches")
        .unwrap();
    let mut branch_values = branches.1.items().unwrap().to_vec();
    let mut branch_members = branch_values[0].members().unwrap().to_vec();
    let state = branch_members
        .iter_mut()
        .find(|(name, _)| name == "state")
        .unwrap();
    let mut state_members = state.1.members().unwrap().to_vec();
    state_members
        .iter_mut()
        .find(|(name, _)| name == "fate")
        .unwrap()
        .1 = CanonicalJson::string(record_id(RecordKind::TerminalDisposition).to_string());
    state.1 = CanonicalJson::object_of_distinct_members(state_members);
    branch_values[0] = CanonicalJson::object_of_distinct_members(branch_members);
    branches.1 = CanonicalJson::array(branch_values);
    let wrong_fate = CanonicalJson::object_of_distinct_members(members);
    assert!(JoinDecisionRecord::decode(&wrong_fate.to_canonical_bytes()).is_err());
}
