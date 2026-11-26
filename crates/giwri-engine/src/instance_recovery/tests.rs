use super::*;
use crate::activation::{ActivationPlan, AttemptCoordinates};
use crate::attribution_fixture::fixture_project;
use crate::dataflow_fixture as fixture;
use crate::exec_records::{
    ActivationResolution, Basis, CleanupOutcome, EvidenceRetention, WakingAdmissions, WakingResult,
    record_terminal,
};
use crate::execution_specimen::{Project, ambiguously, name, runtime_of, shell, summon};
use crate::input_conflict::record_input_conflict;
use crate::{
    CanonicalRouteRuleIdentity, EdgeObligationOrigin, EdgeObligationRecord, EvaluatedRouteFact,
    RouteDecisionMatch, RouteDecisionRecord, record_route_admission,
};

use crate::reuse_decision::{ReuseAnswer, ReuseDecision};
use crate::reuse_key::ReuseKey;
use crate::terminal::{AttemptAuthority, AttemptOutcome, TerminalClassification};
use crate::view_assembly::{BoundScope, ViewSpec};
use crate::waking::ExecutionFailure;
use giwri_domain::{
    ActivationId, CanonicalJson, CaptureObservationId, ClockQuality, DigestDomain,
    ExecutorInstanceId, Interface, InvocationCause, ObservationDuration, ObservationTimestamp,
    PrincipalCandidates, RecordId, RecordKind, WakingId,
};
use giwri_grammar::{AmbiguousRetry, BindingKind, Name, RouteRule, RouteWhen, ViewPath};
use giwri_ritual::normalized_route_rule_identity;
use giwri_sandbox::TerminalOutcome;
use giwri_store::{
    AssumedDurable, ContentStore, DurabilityPoint, FailPoint, MemoryObjectStore,
    MemoryRecordRegistry, RegistryFailPoint, physical_identity,
};

#[test]
fn frontier_views_are_total_ordered_and_resume_only_unresolved_activations() {
    let pending = ActivationId::generate();
    let resolved = ActivationId::generate();
    let frontier = ExecutionFrontier {
        activations: vec![
            ActivationFrontier {
                activation: pending,
                state: FrontierState::NoAttemptAuthorized,
            },
            ActivationFrontier {
                activation: resolved,
                state: FrontierState::Resolved {
                    basis: WakingId::generate(),
                },
            },
        ],
    };

    assert_eq!(frontier.activations().len(), 2);
    assert_eq!(frontier.of(pending), &FrontierState::NoAttemptAuthorized);
    assert_eq!(frontier.of(resolved).keyword(), "resolved");
    assert_eq!(
        frontier.of(ActivationId::generate()).keyword(),
        "no_attempt_authorized"
    );
    assert_eq!(
        frontier
            .unresolved()
            .map(ActivationFrontier::activation)
            .collect::<Vec<_>>(),
        vec![pending]
    );
    assert_eq!(frontier.blocked().count(), 0);
    assert!(frontier.to_string().contains(&pending.to_string()));
    assert!(
        frontier.activations()[0]
            .to_string()
            .contains("no physical attempt")
    );
    let rendered = frontier.to_string();
    assert!(rendered.contains(&pending.to_string()));
    assert!(rendered.contains(&resolved.to_string()));

    let resumed = frontier.resume();
    assert_ne!(resumed.continuation(), frontier.resume().continuation());
    assert_eq!(resumed.activations(), &[pending]);
}

#[test]
fn project_frontier_reconstructs_from_the_live_registry() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation = fixture.activation(root);

    let frontier = reconstruct(&fixture.content, &fixture.registry, &Promised::nothing())
        .expect("the live registry has a valid project frontier");

    assert_eq!(frontier.activations().len(), 1);
    assert_eq!(
        frontier.activations()[0].activation(),
        ActivationId::from_uuid(activation.as_uuid()).unwrap()
    );
    assert_eq!(
        frontier.of(ActivationId::from_uuid(activation.as_uuid()).unwrap()),
        &FrontierState::NoAttemptAuthorized
    );
}

#[test]
fn recorded_families_preserve_decode_failure_semantics() {
    let fixture = BranchFixture::new();
    let (_graph, _root) = fixture.graph_and_root();
    let malformed = RecordId::generate(RecordKind::Capture);
    fixture.admit(malformed, DigestDomain::Capture, b"{}");

    let error = recorded_family(
        &fixture.content,
        &fixture.registry,
        RecordKind::Capture,
        crate::capture::CaptureRecord::decode,
    )
    .expect_err("strict family reads refuse an undecodable admitted body");
    assert!(matches!(
        error,
        RecoveryFailure::Undecodable { record, .. } if record == malformed
    ));

    let tolerant = tolerantly_recorded_family(
        &fixture.content,
        &fixture.registry,
        RecordKind::Capture,
        crate::capture::CaptureRecord::decode,
    )
    .expect("a tolerant family read preserves the valid members");
    assert_eq!(tolerant.decoded().len(), 1);
    assert_eq!(tolerant.undecodable(), &[malformed]);
}

#[test]
fn recovery_failure_exposes_only_nested_error_sources() {
    use std::error::Error as _;

    let invalid = RecoveryFailure::InvalidBranch {
        detail: "bad lineage".to_owned(),
    };
    let unauthorized = RecoveryFailure::UnauthorizedExecution {
        waking: WakingId::generate(),
        result: RecordId::generate(RecordKind::WakingResult),
    };
    let integrity =
        RecoveryFailure::Integrity(giwri_store::IntegrityFailureKind::IncompleteEnumeration);
    assert!(invalid.source().is_none());
    assert!(unauthorized.source().is_none());
    assert!(integrity.source().is_none());

    let undecodable = RecoveryFailure::Undecodable {
        record: RecordId::generate(RecordKind::Activation),
        cause: crate::record_encoding::RecordDecodeError::NotARecordBody,
    };
    assert!(undecodable.source().is_some());

    let storage = RecoveryFailure::Storage(giwri_store::StoreError::new(
        "recovery-test",
        giwri_store::StoreErrorKind::UnreadableObjectStore("unavailable".to_owned()),
    ));
    assert!(storage.source().is_some());
}

fn activation_origin_body(
    id: RecordId,
    continuation: RecordId,
    summon: &str,
    obligations: &[RecordId],
) -> Vec<u8> {
    crate::record_encoding::body(vec![
        crate::record_encoding::member("id", CanonicalJson::string(id.to_string())),
        crate::record_encoding::member(
            "continuation",
            CanonicalJson::string(continuation.to_string()),
        ),
        crate::record_encoding::member("summon", CanonicalJson::string(summon)),
        crate::record_encoding::member(
            "origin",
            CanonicalJson::object_of_distinct_members(vec![
                crate::record_encoding::member("kind", CanonicalJson::string("entry")),
                crate::record_encoding::member("selected", CanonicalJson::boolean(true)),
                crate::record_encoding::member(
                    "selection",
                    CanonicalJson::string("automatic_sole_entry"),
                ),
            ]),
        ),
        crate::record_encoding::member(
            "obligations",
            CanonicalJson::array(
                obligations
                    .iter()
                    .map(|obligation| CanonicalJson::string(obligation.to_string())),
            ),
        ),
    ])
}

fn loop_scoped_activation(
    continuation: RecordId,
    summon: &str,
    visit: RecordId,
) -> ActivationRecord {
    let id = RecordId::generate(RecordKind::Activation);
    ActivationRecord::decode(&crate::record_encoding::body(vec![
        crate::record_encoding::member("id", CanonicalJson::string(id.to_string())),
        crate::record_encoding::member(
            "continuation",
            CanonicalJson::string(continuation.to_string()),
        ),
        crate::record_encoding::member("summon", CanonicalJson::string(summon)),
        crate::record_encoding::member(
            "origin",
            CanonicalJson::object_of_distinct_members(vec![
                crate::record_encoding::member("kind", CanonicalJson::string("entry")),
                crate::record_encoding::member("selected", CanonicalJson::boolean(true)),
                crate::record_encoding::member("selection", CanonicalJson::string("explicit")),
            ]),
        ),
        crate::record_encoding::member("visit", CanonicalJson::string(visit.to_string())),
    ]))
    .unwrap()
}

fn ownership_for_obligation_claims(
    continuation: &ExecutionContinuationRecord,
    activations: &[(RecordId, String, Vec<RecordId>)],
    obligations: &[crate::EdgeObligationRecord],
) -> Result<BranchOwnership, RecoveryFailure> {
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let registry = MemoryRecordRegistry::new();
    let mut transaction = registry.begin().unwrap();
    for (id, summon, claimed) in activations {
        let body = activation_origin_body(*id, continuation.id(), summon, claimed);
        let preserved = content.preserve(ActivationRecord::DOMAIN, &body).unwrap();
        transaction.admit(*id, preserved).unwrap();
    }
    for obligation in obligations {
        let body = content
            .preserve(
                crate::EdgeObligationRecord::DOMAIN,
                &obligation.to_canonical_bytes(),
            )
            .unwrap();
        transaction.admit(obligation.id(), body).unwrap();
    }
    transaction.finalize().unwrap();
    let admissions = registry.enumerate(None)?;
    BranchOwnership::read(&content, &admissions)
}

fn initial_obligation(
    continuation: &ExecutionContinuationRecord,
    target: &str,
) -> crate::EdgeObligationRecord {
    crate::EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        continuation,
        crate::EdgeObligationOrigin::InitialEntry {
            invocation_values: RecordId::generate(RecordKind::InvocationValues),
        },
        None,
        giwri_grammar::Name::new(target).unwrap(),
        None,
        None,
        Vec::new(),
    )
    .unwrap()
}

#[test]
fn recovery_accepts_a_claimed_edge_obligation_only_for_its_target_and_owner() {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let activation = RecordId::generate(RecordKind::Activation);
    let obligation = initial_obligation(&continuation, "entry");

    ownership_for_obligation_claims(
        &continuation,
        &[(activation, "entry".to_owned(), vec![obligation.id()])],
        std::slice::from_ref(&obligation),
    )
    .expect("the exact admitted obligation authorizes its target Activation");

    assert!(
        ownership_for_obligation_claims(
            &continuation,
            &[(activation, "different".to_owned(), vec![obligation.id()])],
            std::slice::from_ref(&obligation),
        )
        .is_err()
    );
    assert!(
        ownership_for_obligation_claims(
            &continuation,
            &[(activation, "entry".to_owned(), vec![obligation.id()])],
            &[],
        )
        .is_err()
    );
}

#[test]
fn recovery_refuses_an_edge_obligation_claimed_by_two_activations() {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let obligation = initial_obligation(&continuation, "entry");
    assert!(
        ownership_for_obligation_claims(
            &continuation,
            &[
                (
                    RecordId::generate(RecordKind::Activation),
                    "entry".to_owned(),
                    vec![obligation.id()],
                ),
                (
                    RecordId::generate(RecordKind::Activation),
                    "entry".to_owned(),
                    vec![obligation.id()],
                ),
            ],
            std::slice::from_ref(&obligation),
        )
        .is_err()
    );
}

#[test]
fn recovery_frontier_exposes_only_unclaimed_edge_obligations_for_dispatch() {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let claimed = initial_obligation(&continuation, "first");
    let pending = initial_obligation(&continuation, "second");
    let activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        continuation.id(),
        "first",
        &[claimed.id()],
    ))
    .unwrap();
    let obligations = [claimed, pending.clone()];
    let unclaimed = unclaimed_edge_obligations(&obligations, &[activation])
        .map(crate::EdgeObligationRecord::id)
        .collect::<Vec<_>>();
    assert_eq!(unclaimed, [pending.id()]);
}

/// A genuine, real-process observation failure through this module's
/// own `Executor<Unsandboxed>` instantiation: the payload really exits
/// `0` and really leaves an eligible harvest candidate unreadable, so
/// `finish` really returns the private `ObservationFailure` conversion
/// path that `Executor::execute`'s own closure boxes into
/// `ExecutionFailure::Unobserved` — not a registry interruption
/// synthesizing the same outcome, which is all `ambiguously` above ever
/// drives.
#[test]
fn a_real_unreadable_harvest_candidate_is_unobserved_not_invented() {
    let project = Project::new();
    let plan = shell(
        "printf x > dist/report.txt && chmod 000 dist/report.txt",
        "",
    );

    let failure = project
        .run(&plan)
        .expect_err("the harvest candidate could not be read back");

    assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
    assert!(failure.may_have_executed());
    let waking = failure
        .ambiguous_waking()
        .expect("the process really ran under an authoritative Waking");

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert!(
        !state.is_terminal(),
        "a permission-denied read invents no terminal outcome: {state}"
    );
    assert_eq!(
        state
            .ambiguity()
            .map(|decision| decision.ambiguous().waking()),
        Some(waking),
        "recovery reaches the same ambiguity the executor itself reported"
    );
}

/// A staging failure through this module's own `Executor<Unsandboxed>`
/// instantiation: `shell`'s fixtures only ever declare a `create` scope
/// that always assembles, so nothing else here ever reaches
/// `Executor::execute`'s staging-failure closure for this exact
/// instantiation.
#[test]
fn a_staging_failure_through_this_instantiation_produces_no_waking() {
    let project = Project::new();
    // A `read` scope with no resolved value cannot be assembled.
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon("command = [\"/bin/true\"]\n"),
        &runtime_of("command = [\"/bin/true\"]\n"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            BindingKind::Read,
            ViewPath::new("/input").expect("an absolute view path"),
        )]),
    );

    let failure = project.run(&plan).expect_err("the view is unassemblable");

    assert!(matches!(failure, ExecutionFailure::Staging(_)));
    assert!(!failure.may_have_executed());
    let frontier = project.frontier();
    assert_eq!(
        frontier.of(plan.activation()),
        &FrontierState::NoAttemptAuthorized,
        "a staging failure is not a half-created Waking"
    );
}

// ------------------------------------------------------------------
// The inferred-state table, one test per row.
// ------------------------------------------------------------------

/// Row one. An Activation nothing recorded anything about has authorized no
/// attempt — asserted while the store does hold history, so the answer is a
/// classification rather than a vacuous absence.
#[test]
fn an_activation_with_no_waking_and_no_disposition_has_authorized_no_attempt() {
    let project = Project::new();
    let ran = shell("exit 0", "");
    project.run(&ran).expect("the attempt completed");

    let frontier = project.frontier();
    assert_eq!(
        frontier.activations().len(),
        1,
        "the executed Activation is on the frontier: {frontier}"
    );

    let never_attempted = ActivationId::generate();
    let state = frontier.of(never_attempted);
    assert_eq!(state, &FrontierState::NoAttemptAuthorized);
    assert_eq!(state.keyword(), "no_attempt_authorized");
    assert!(state.authorizes_attempt());
    assert!(!state.is_terminal());
    assert_eq!(state.ambiguity(), None);
    assert!(
        state
            .to_string()
            .contains("no physical attempt is authorized yet")
    );
}

/// A boundary Capture Activation that completed is resolved, and resume
/// must not observe the mutable project a second time on its behalf.
///
/// There is no `ActivationResolution` to read: the durably recorded
/// observation *is* the operation, so the observation is the resolution
/// fact. It is found through the record's own cause, which is where the
/// association lives — no second record family names it.
#[test]
fn a_completed_boundary_capture_is_resolved_by_its_own_observation() {
    let project = Project::new();
    let activation = ActivationId::generate();
    let root = project.scratch().join("observed");
    let observation = project.with(|open| {
            std::fs::create_dir_all(root.join("inner")).expect("the fixture directory");
            std::fs::write(root.join("inner/note.txt"), b"note\n").expect("written");
            let config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_grammar::UnmappedPolicy::Warn,
                giwri_domain::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_domain::PrincipalCandidates::none().select(),
                    giwri_domain::InvocationCause::Boundary {
                        continuation: ExecutionContinuationId::generate(),
                        activation,
                    },
                    fixture_project(),
                )
                .with_executor(Some(ExecutorInstanceId::generate())),
                open.content(),
                open.registry(),
            )
            .expect("the observation is recorded")
            .record()
            .id()
        });

    let frontier = project.frontier();
    let state = frontier.of(activation);
    assert_eq!(
        state,
        &FrontierState::BoundaryResolved { observation },
        "the recorded observation is the Activation's resolution fact"
    );
    assert_eq!(state.keyword(), "boundary_resolved");
    assert!(state.is_terminal());
    assert!(
        !state.authorizes_attempt(),
        "a boundary Activation has no physical attempt to authorize"
    );
    assert_eq!(state.ambiguity(), None);
    assert!(state.to_string().contains("boundary observation"));
    assert_eq!(
        frontier.unresolved().count(),
        0,
        "and it is not work a resume would re-observe"
    );

    // An Activation with no observation of its own is not resolved by
    // somebody else's, and is still work.
    assert_eq!(
        frontier.of(ActivationId::generate()),
        &FrontierState::NoAttemptAuthorized
    );
}

/// An ordinary Capture — standalone, or the instance-admission one — is an
/// observation of the same family that belongs to no Activation at all, so
/// it puts no row on the frontier.
#[test]
fn a_capture_with_no_boundary_cause_belongs_to_no_activation() {
    let project = Project::new();
    let root = project.scratch().join("observed");
    project.with(|open| {
            std::fs::create_dir_all(&root).expect("the fixture directory");
            std::fs::write(root.join("note.txt"), b"note\n").expect("written");
            let config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_grammar::UnmappedPolicy::Warn,
                giwri_domain::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_domain::PrincipalCandidates::none().select(),
                    giwri_domain::InvocationCause::Direct {
                        interface: giwri_domain::Interface::Cli,
                    },
                    fixture_project(),
                ),
                open.content(),
                open.registry(),
            )
            .expect("the observation is recorded");
        });

    assert_eq!(
        project.frontier().activations(),
        &[],
        "a direct Capture names no Activation, so it puts no row on the frontier"
    );
}

/// A boundary Activation that did not resolve is terminal without a
/// semantic result value — the same row an ordinary Waking-free terminal
/// reaches, because that is exactly what it is. `publish_ambiguous`
/// included: the destination may have moved, and nothing may reopen the
/// Activation to try again.
#[test]
fn every_unresolved_boundary_terminal_round_trips_without_a_waking() {
    for disposition in [Disposition::ExecutionFailed, Disposition::PublishAmbiguous] {
        let project = Project::new();
        let activation = ActivationId::generate();
        project.with(|open| {
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            );
            crate::boundary_failure::record_boundary_terminal(
                open.content(),
                open.registry(),
                None,
                &terminal,
            )
            .expect("the disposition finalizes");
        });

        let frontier = project.frontier();
        let state = frontier.of(activation);
        assert_eq!(state, &FrontierState::TerminalWithoutValue { disposition });
        assert!(state.is_terminal());
        assert!(
            !state.authorizes_attempt(),
            "no Waking stood behind it, so there is no attempt to repeat"
        );
        assert!(state.to_string().contains(disposition.key()));
        assert_eq!(frontier.unresolved().count(), 0);
    }
}

/// Row two. A conflict fact and its `input_conflicted` disposition make the
/// Activation terminal with no Waking anywhere, and resume must not convert
/// it into an incomplete or retryable one.
#[test]
fn an_input_conflicted_activation_survives_resume_without_becoming_retryable() {
    let project = Project::new();
    let activation = project.with(|open| {
        let conflict = fixture::simple_conflict(open.content());
        let disposition = conflict.disposition();
        record_input_conflict(open.content(), open.registry(), &conflict, &disposition)
            .expect("the conflict group finalizes");
        conflict.activation()
    });

    let frontier = project.frontier();
    let state = frontier.of(activation);
    assert!(
        matches!(state, FrontierState::InputConflicted { .. }),
        "the contradiction is terminal, not an incomplete attempt: {state}"
    );
    assert_eq!(state.keyword(), "input_conflicted");
    assert!(state.is_terminal());
    assert!(
        !state.authorizes_attempt(),
        "an Activation with no Waking has no physical attempt to repeat"
    );
    assert_eq!(state.ambiguity(), None);
    assert!(state.to_string().contains("contradicted before execution"));
    assert_eq!(
        frontier.unresolved().count(),
        0,
        "and it is not work a resume would pick up"
    );
    assert_eq!(
        frontier.resume().activations(),
        &[],
        "so no continuation resumes it"
    );
    assert_eq!(
        project.frontier(),
        frontier,
        "reconstruction is a read: asking twice changes nothing"
    );
}

/// Row three. A Waking whose terminal group never finalized is ambiguous,
/// and stays that way.
#[test]
fn a_waking_with_no_result_is_ambiguous_rather_than_failed() {
    let project = Project::new();
    let plan = shell("exit 0", "");
    let waking = ambiguously(&project, &plan);

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    let decision = state.ambiguity().expect("the attempt never reported");
    assert_eq!(decision.ambiguous().waking(), waking);
    assert_eq!(state.keyword(), "ambiguous");
    assert!(!state.is_terminal(), "unknown is not failed");
    assert_eq!(
        state.to_string(),
        decision.to_string(),
        "the row states the decision, which is what an operator has to act on"
    );
    assert!(state.to_string().contains("may have executed"));
    assert_eq!(frontier.unresolved().count(), 1);
    assert_eq!(
        frontier.activations()[0].state(),
        state,
        "and the listed frontier carries the same row"
    );
}

/// Row four. A terminal result that does not settle its Activation records
/// alone, and the Activation is left open to another attempt on purpose.
#[test]
fn a_result_that_leaves_the_activation_unresolved_is_a_terminal_attempt_observed() {
    let project = Project::new();
    let plan = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
    let attempt = project.run(&plan).expect("the attempt completed");
    assert!(
        attempt.left_activation_unresolved(),
        "the precondition: this attempt recorded its result alone"
    );

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert_eq!(
        state,
        &FrontierState::AttemptObserved {
            waking: attempt.waking().waking(),
            disposition: Disposition::ExecutionFailed,
        }
    );
    assert_eq!(state.keyword(), "attempt_observed");
    assert!(!state.is_terminal());
    assert!(
        state.authorizes_attempt(),
        "a known outcome is ordinary retry policy's to decide, and nothing blocks it here"
    );
    assert!(state.to_string().contains("execution_failed"));
    assert_eq!(frontier.unresolved().count(), 1);
}

/// Row five. A satisfied attempt resolves its Activation for downstream
/// dataflow.
#[test]
fn an_activation_resolution_is_resolved_for_downstream_dataflow() {
    let project = Project::new();
    let plan = shell("exit 0", "");
    let attempt = project.run(&plan).expect("the attempt completed");
    assert_eq!(attempt.disposition(), Disposition::Resolved);

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert_eq!(
        state,
        &FrontierState::Resolved {
            basis: attempt.waking().waking()
        }
    );
    assert_eq!(state.keyword(), "resolved");
    assert!(state.is_terminal());
    assert!(!state.authorizes_attempt());
    assert!(state.to_string().contains("resolved by"));
    assert_eq!(frontier.unresolved().count(), 0);
}

/// Row five's sibling. An Activation resolved by exact substitution is
/// resolved for downstream dataflow with no attempt behind it at all — its
/// own row, because `Resolved`'s `basis` is a non-optional attempt
/// identity and a substituted Activation has none.
///
/// `is_terminal` is a non-exhaustive `matches!`, so it would silently
/// answer `false` for this row and make every substituted Activation look
/// unresolved to the scheduler. It is asserted here rather than trusted.
#[test]
fn a_substituted_activation_is_resolved_without_any_attempt() {
    let project = Project::new();
    let plan = shell("exit 0", "");
    let attempt = project.run(&plan).expect("the source attempt completed");
    let source = attempt
        .fate()
        .and_then(crate::exec_records::ActivationFate::resolution)
        .expect("the source resolved")
        .clone();

    // The substituted Activation is a second one: its values are the
    // source's, and its identity is its own.
    let substituted = ActivationPlan::of_summon(
        ActivationId::generate(),
        plan.continuation(),
        plan.summon().clone(),
        &crate::runtime_fixture::shared_graph().ritual().summons
            [&crate::runtime_fixture::name("only")],
        crate::runtime_fixture::shared_graph()
            .runtime(&crate::runtime_fixture::name("only"))
            .expect("one Runtime"),
        None,
        plan.resolved_inputs(),
        crate::view_assembly::ViewSpec::new([]),
    );
    let resolution = crate::exec_records::ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        substituted.activation(),
        source.id(),
        source.slots().to_vec(),
    );
    let decision = crate::reuse_decision::ReuseDecision::new(
        RecordId::generate(RecordKind::ReuseDecision),
        substituted.activation(),
        None,
        crate::reuse_decision::ReuseAnswer::Hit {
            source: source.id(),
            witnesses: 1,
        },
    );
    project.with(|open| {
        crate::reuse_decision::record_substitution(
            open.content(),
            open.registry(),
            &decision,
            &resolution,
        )
        .expect("the substitution group records");
    });

    let frontier = project.frontier();
    let state = frontier.of(substituted.activation());
    assert_eq!(
        state,
        &FrontierState::SubstitutionResolved {
            source: source.id()
        }
    );
    assert_eq!(state.keyword(), "substitution_resolved");
    assert!(
        state.is_terminal(),
        "a substituted Activation has reached a semantic fate nothing may reopen"
    );
    assert!(
        !state.authorizes_attempt(),
        "and nothing may attempt it again"
    );
    assert!(state.to_string().contains("exact substitution from"));
    assert_eq!(
        frontier.unresolved().count(),
        0,
        "the scheduler must not see a substituted Activation as work"
    );
    assert!(format!("{state:?}").contains("SubstitutionResolved"));
}

/// Row six. A terminal disposition with no resolution beside it is terminal
/// without a semantic result value.
#[test]
fn a_terminal_disposition_without_a_resolution_has_no_semantic_value() {
    let project = Project::new();
    let plan = shell("exit 3", "");
    let attempt = project.run(&plan).expect("the attempt completed");
    assert!(
        !attempt.left_activation_unresolved(),
        "the precondition: this attempt settled the Activation"
    );

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert_eq!(
        state,
        &FrontierState::TerminalWithoutValue {
            disposition: Disposition::ExecutionFailed
        }
    );
    assert_eq!(state.keyword(), "terminal_without_value");
    assert!(state.is_terminal());
    assert!(!state.authorizes_attempt());
    assert!(
        state
            .to_string()
            .contains("without a semantic result value")
    );

    assert_ne!(frontier.to_string(), "");
    assert_eq!(frontier.activations()[0].activation(), plan.activation());
    assert_ne!(frontier.activations()[0].to_string(), "");
    assert!(format!("{frontier:?}").contains("ExecutionFrontier"));
    assert_eq!(frontier.clone(), frontier);
}

// ------------------------------------------------------------------
// Effect-ambiguity conformance, end to end against real Waking records.
// ------------------------------------------------------------------

/// The decision the recorded frontier reaches for an interrupted attempt of
/// `extra`'s Summon.
fn ambiguity_of(extra: &str) -> (AmbiguousRetry, bool) {
    let project = Project::new();
    let plan = shell("exit 0", extra);
    let waking = ambiguously(&project, &plan);

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    let decision = state
        .ambiguity()
        .expect("a Waking with no result is the ambiguous state");
    assert_eq!(
        decision.ambiguous().waking(),
        waking,
        "the decision names the attempt that actually became ambiguous"
    );
    assert_eq!(decision.ambiguous().activation(), plan.activation());
    assert_eq!(
        state.authorizes_attempt(),
        decision.replays(),
        "whether another attempt is authorized is the policy's answer, not the state's"
    );
    (decision.policy(), decision.replays())
}

/// AR-01. No declared external-effect authority defaults the effective
/// policy to `safe`, and the fenced attempt may be followed by another.
#[test]
fn ar_01_a_private_ambiguous_attempt_defaults_to_safe_and_may_be_replayed() {
    assert_eq!(ambiguity_of(""), (AmbiguousRetry::Safe, true));
}

/// AR-02. Declared external-effect authority and no explicit declaration
/// defaults to `unsafe`: automatic replay is blocked and the Activation
/// stays unresolved.
#[test]
fn ar_02_an_effectful_ambiguous_attempt_defaults_to_unsafe_and_blocks_replay() {
    assert_eq!(
        ambiguity_of("runtime = \"net\"\n"),
        (AmbiguousRetry::Unsafe, false)
    );
}

/// AR-03. An explicit `safe` on an effectful Summon authorizes replay, and
/// the recorded chain retains which policy permitted it.
#[test]
fn ar_03_an_explicit_safe_override_authorizes_replay_and_is_recorded() {
    let project = Project::new();
    let plan = shell("exit 0", "runtime = \"net\"\nambiguous_retry = \"safe\"\n");
    let waking = ambiguously(&project, &plan);

    let state = project.frontier().of(plan.activation()).clone();
    let decision = state.ambiguity().expect("ambiguous").clone();
    assert_eq!(decision.policy(), AmbiguousRetry::Safe);
    assert!(decision.replays());
    assert_eq!(
        decision.fencing(),
        Some(AttemptCoordinates::after(1, waking)),
        "the successor names the fenced attempt, which is what records the fencing"
    );

    // And the successor really does carry it: recording one leaves a
    // durable chain naming the attempt that became ambiguous.
    let replay = shell("exit 0", "runtime = \"net\"\nambiguous_retry = \"safe\"\n")
        .at(decision.fencing().expect("replay is authorized"));
    project.run(&replay).expect("the successor completed");
    let followed = project.with(|open| {
        open.registry()
            .enumerate(Some(RecordKind::Waking))
            .expect("the authority answers")
            .into_iter()
            .filter_map(|record| {
                let bytes = open
                    .content()
                    .load(&record.digest())
                    .expect("the body loads");
                Waking::decode(&bytes)
                    .expect("a Waking reads back")
                    .coordinates()
                    .previous()
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(
        followed,
        vec![waking],
        "exactly one recorded Waking names the fenced attempt as the one it follows"
    );
}

/// AR-04. An explicit `unsafe` wins over the mechanical default even where
/// the sandbox would make replay safe: GIWRI does not reinterpret the
/// author's stronger policy.
#[test]
fn ar_04_an_explicit_unsafe_override_blocks_replay_without_any_effects() {
    assert_eq!(
        ambiguity_of("ambiguous_retry = \"unsafe\"\n"),
        (AmbiguousRetry::Unsafe, false)
    );
}

/// AR-05. A known terminal outcome is ordinary retry policy's to decide.
/// `ambiguous_retry` is not consulted, even at its most conservative.
#[test]
fn ar_05_a_known_result_bypasses_the_ambiguous_policy_entirely() {
    let project = Project::new();
    let plan = shell(
        "exit 7",
        "runtime = \"net\"\nambiguous_retry = \"unsafe\"\n",
    )
    .authorizing(AttemptAuthority::AnotherPermitted);
    let attempt = project.run(&plan).expect("the attempt completed");
    assert_eq!(
        attempt.waking().ambiguous_retry(),
        AmbiguousRetry::Unsafe,
        "the precondition: the strictest policy is recorded on this attempt"
    );

    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert_eq!(
        state.ambiguity(),
        None,
        "a recorded outcome is known, so nothing here is ambiguous"
    );
    assert!(
        state.authorizes_attempt(),
        "and the unsafe policy does not block what ordinary retry policy governs"
    );
    assert_eq!(frontier.blocked().count(), 0);
}

/// AR-06. A missing result is never converted into a known failure. Nothing
/// is synthesized, nothing is written, and the ambiguity is still there
/// after recovery has looked at it.
#[test]
fn ar_06_a_missing_result_is_never_converted_into_a_known_failure() {
    let project = Project::new();
    let plan = shell("exit 0", "runtime = \"net\"\n");
    ambiguously(&project, &plan);

    let before = project.frontier();
    assert!(before.of(plan.activation()).ambiguity().is_some());

    let admitted = |kind| {
        project.with(|open| {
            open.registry()
                .enumerate(Some(kind))
                .expect("the authority answers")
                .len()
        })
    };
    assert_eq!(admitted(RecordKind::Waking), 1);
    for invented in [
        RecordKind::WakingResult,
        RecordKind::TerminalDisposition,
        RecordKind::ActivationResolution,
    ] {
        assert_eq!(
            admitted(invented),
            0,
            "recovery synthesized a {invented} to make retry policy applicable"
        );
    }
    assert_eq!(
        project.frontier(),
        before,
        "and looking again finds the same ambiguity: reconstruction writes nothing"
    );
    assert_eq!(
        project.frontier().blocked().count(),
        1,
        "the Activation stays unresolved and blocked, awaiting explicit reconciliation"
    );
}

/// The policy is the one the Waking recorded. Editing the definition
/// afterwards changes what a *new* attempt would be authorized under and
/// changes nothing about an attempt already authorized — otherwise an edit
/// alone could authorize replaying an `unsafe` attempt.
#[test]
fn the_effective_policy_is_the_recorded_one_and_not_a_recomputed_one() {
    let project = Project::new();
    let effectful = "runtime = \"net\"\n";
    let plan = shell("exit 0", effectful);
    ambiguously(&project, &plan);

    // The definition is edited: the same Summon now declares the opposite
    // policy, and the one place effective policy is derived agrees.
    let edited_body = format!(
        "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n{effectful}ambiguous_retry = \"safe\"\n"
    );
    let edited = summon(&edited_body);
    assert_eq!(
        edited.effective_ambiguous_retry(&runtime_of(&edited_body)),
        AmbiguousRetry::Safe,
        "the precondition: the edited definition would authorize replay"
    );

    let state = project.frontier().of(plan.activation()).clone();
    let decision = state.ambiguity().expect("still ambiguous");
    assert_eq!(
        decision.policy(),
        AmbiguousRetry::Unsafe,
        "history is read from the record, never recomputed from the definition"
    );
    assert!(!decision.replays());
    assert!(!state.authorizes_attempt());
}

// ------------------------------------------------------------------
// Fail closed: one case per invalid recovered state.
// ------------------------------------------------------------------

/// A project with one recorded attempt, and the admission that names its
/// `WakingResult` body.
fn recorded_attempt() -> (Project, RegisteredRecord) {
    let project = Project::new();
    project.run(&shell("exit 0", "")).expect("the attempt ran");
    let admission = project.with(|open| {
        open.registry()
            .enumerate(Some(RecordKind::WakingResult))
            .expect("the authority answers")
            .into_iter()
            .next()
            .expect("the attempt recorded its terminal fact")
    });
    assert!(
        project.recovered(&Promised::nothing()).is_ok(),
        "the precondition: this project recovers cleanly before it is damaged"
    );
    (project, admission)
}

/// §9: the registry admits an identity and the CAS cannot provide the body
/// it names.
#[test]
fn a_record_body_the_store_cannot_provide_fails_closed() {
    let (project, admission) = recorded_attempt();
    project.with(|open| {
        assert_eq!(
            open.content()
                .physical_objects()
                .remove(&physical_identity(&admission.digest())),
            Ok(true),
            "the body was there to lose"
        );
    });
    assert_eq!(
        project.recovered(&Promised::nothing()),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::AdmissionBodyMissing
        ))
    );
}

/// §9: an acknowledged CAS value verifies incorrectly.
#[test]
fn a_record_body_that_no_longer_verifies_fails_closed() {
    let (project, admission) = recorded_attempt();
    project.with(|open| {
        let identity = physical_identity(&admission.digest());
        let objects = open.content().physical_objects();
        assert_eq!(objects.remove(&identity), Ok(true));
        objects
            .put_if_absent(&identity, b"different bytes at an honest identity")
            .expect("plants bytes no digest names");
    });
    assert_eq!(
        project.recovered(&Promised::nothing()),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::AdmissionBodyMismatched
        ))
    );
}

/// §9: the same `RecordId` naming a different record body than the one its
/// finalization acknowledged.
#[test]
fn one_record_identity_with_two_body_digests_fails_closed() {
    let (project, admission) = recorded_attempt();
    let elsewhere = project.with(|open| {
        open.content()
            .preserve(DigestDomain::FileContent, b"another body entirely")
            .expect("preserves")
            .digest()
    });
    assert_eq!(
        project.recovered(
            &Promised::nothing()
                .acknowledged_record(RegisteredRecord::new(admission.id(), elsewhere))
        ),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::DivergentAdmission
        ))
    );
}

/// §9: only part of a semantically atomic record group is visible.
#[test]
fn a_partially_visible_atomic_group_fails_closed() {
    let (project, admission) = recorded_attempt();
    let never_admitted = RecordId::generate(RecordKind::ActivationResolution);
    assert_eq!(
        project.recovered(&Promised::nothing().atomic_group(&[admission.id(), never_admitted])),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::PartiallyVisibleGroup
        ))
    );
}

/// The same invalid state, found without anybody remembering a promise: the
/// conflict evidence and its disposition are always one transaction, so one
/// of them alone is a group that came apart.
#[test]
fn a_conflict_disposition_without_its_evidence_fails_closed() {
    let project = Project::new();
    let (conflict, disposition) = project.with(|open| {
        let conflict = fixture::simple_conflict(open.content());
        let disposition = conflict.disposition();
        (conflict, disposition)
    });

    // The disposition alone, which `record_input_conflict` could not have
    // produced and only a group that came apart can leave.
    project.with(|open| {
        let body = open
            .content()
            .preserve(
                DigestDomain::TerminalDisposition,
                &disposition.to_canonical_bytes(),
            )
            .expect("preserves");
        open.record(&[(disposition.id(), body)]).expect("finalizes");
    });
    assert_eq!(
        project.recovered(&Promised::nothing()),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::PartiallyVisibleGroup
        ))
    );

    // And the evidence alone, which is the same group missing its other
    // half from the other side.
    let other = Project::new();
    other.with(|open| {
        let body = open
            .content()
            .preserve(DigestDomain::InputConflict, &conflict.to_canonical_bytes())
            .expect("preserves");
        open.record(&[(conflict.id(), body)]).expect("finalizes");
    });
    assert_eq!(
        other.recovered(&Promised::nothing()),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::PartiallyVisibleGroup
        ))
    );
}

/// §9: an acknowledged Preserve whose value is gone after recovery.
#[test]
fn an_acknowledged_value_that_disappeared_fails_closed() {
    let project = Project::new();
    let digest = project.with(|open| {
        let digest = open
            .content()
            .preserve(DigestDomain::FileContent, b"an acknowledged value")
            .expect("preserves")
            .digest();
        assert_eq!(
            open.content()
                .physical_objects()
                .remove(&physical_identity(&digest)),
            Ok(true)
        );
        digest
    });
    assert_eq!(
        project.recovered(&Promised::nothing().acknowledged_content(digest)),
        Err(RecoveryFailure::Integrity(
            IntegrityFailureKind::AcknowledgedContentLost
        ))
    );
}

/// A valid `Waking` body admitted under a foreign record identity is an
/// integrity fault, not authorization: `record_waking` admits a body under
/// the identity the body itself states, so recovery refuses the admission
/// rather than letting it authorize the attempt its body names.
#[test]
fn a_waking_admitted_under_a_foreign_identity_fails_closed() {
    let project = Project::new();
    project.run(&shell("exit 0", "")).expect("the attempt ran");

    let (admitted, stated) = project.with(|open| {
        let admission = open
            .registry()
            .enumerate(Some(RecordKind::Waking))
            .expect("the authority answers")
            .into_iter()
            .next()
            .expect("the attempt recorded its Waking");
        let body = open
            .content()
            .load(&admission.digest())
            .expect("the body loads");
        let preserved = open
            .content()
            .preserve(Waking::DOMAIN, &body)
            .expect("preserves");
        let foreign = RecordId::generate(RecordKind::Waking);
        open.record(&[(foreign, preserved)]).expect("finalizes");
        (foreign, admission.id())
    });

    let failure = project
        .recovered(&Promised::nothing())
        .expect_err("a misadmitted Waking is refused");
    assert!(matches!(
        &failure,
        RecoveryFailure::Storage(error)
            if matches!(error.kind(), giwri_store::StoreErrorKind::RecordIdentityConflict)
    ));
    assert!(failure.to_string().contains(&admitted.to_string()));
    assert!(failure.to_string().contains(&stated.to_string()));
}

/// §9: evidence that user code executed before its required Waking became
/// durably authoritative. A `WakingResult` is the terminal fact of a
/// physical attempt, so one whose Waking is not admitted is exactly that.
#[test]
fn a_terminal_fact_without_its_waking_fails_closed() {
    let project = Project::new();
    let activation = ActivationId::generate();
    let unauthorized = WakingId::generate();
    let result = WakingResult::new(
        RecordId::generate(RecordKind::WakingResult),
        unauthorized,
        activation,
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Vec::new(),
        crate::StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        crate::secret_resolution::SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(1),
    );
    // Two guards, one invariant. First, `record_terminal` refuses to make
    // the terminal authoritative at all when no admitted Waking authorizes
    // the attempt: the hole where a forged terminal became durable and was
    // only caught on the next recovery is closed at the write.
    project.with(|open| {
        let refused = record_terminal(
            open.content(),
            open.registry(),
            &WakingAdmissions::new(),
            &result,
            None,
        )
        .expect_err("an unauthorized terminal is refused before it is recorded");
        assert!(
            refused
                .to_string()
                .contains("no admitted Waking authorizes"),
            "{refused}"
        );
        assert!(
            open.registry().lookup(result.id()).unwrap().is_none(),
            "the refused terminal recorded nothing"
        );
    });

    // Second, recovery still fails closed for the decentralized case the
    // write guard cannot cover: an unauthorized result that reaches this
    // registry another way — evidence merge from a sibling executor,
    // modelled here by a direct admission — is refused rather than trusted.
    project.with(|open| {
        let body = open
            .content()
            .preserve(WakingResult::DOMAIN, &result.to_canonical_bytes())
            .expect("preserves");
        open.record(&[(result.id(), body)]).expect("finalizes");
    });

    assert_eq!(
        project.recovered(&Promised::nothing()),
        Err(RecoveryFailure::UnauthorizedExecution {
            waking: unauthorized,
            result: result.id(),
        })
    );
    let failure = project
        .recovered(&Promised::nothing())
        .expect_err("refused");
    assert!(failure.to_string().contains("is not authoritative"));
    assert!(std::error::Error::source(&failure).is_none());
}

/// A record body that will not decode is refused rather than skipped: a
/// frontier built from whichever records happened to parse would be a
/// different history.
///
/// Every family the frontier reads is exercised, because a decoder that is
/// never reached is a family recovery has silently stopped checking.
#[test]
fn a_record_body_that_will_not_decode_fails_closed() {
    for kind in [
        RecordKind::Waking,
        RecordKind::WakingResult,
        RecordKind::ActivationResolution,
        RecordKind::TerminalDisposition,
        RecordKind::InputConflict,
        // A Capture observation is read back like every other family, and
        // one whose body will not decode is refused the same way: a
        // boundary Activation's resolution fact lives in that body, so a
        // recovery that read past it would be resuming from a history it
        // could not read.
        RecordKind::Capture,
    ] {
        let project = Project::new();
        let id = RecordId::generate(kind);
        project.with(|open| {
            let body = open
                .preserve(b"not a canonical record body")
                .expect("preserves");
            open.record(&[(id, body)]).expect("finalizes");
        });

        let failure = project
            .recovered(&Promised::nothing())
            .expect_err("the body does not decode");
        assert!(
            matches!(&failure, RecoveryFailure::Undecodable { record, .. } if *record == id),
            "a {kind} body that will not decode was not refused: {failure}"
        );
        assert!(failure.to_string().contains("could not be read"));
        assert!(std::error::Error::source(&failure).is_some());
        assert_eq!(failure.clone(), failure);
        assert!(format!("{failure:?}").contains("Undecodable"));
    }
}

/// A `WakingResult` body that *projects* is not thereby a body this build
/// can read.
///
/// The frontier reads results through a projection — four members out of a
/// family that writes many more — and a projection is by construction
/// indifferent to what it does not look at. Storage verification says the
/// bytes are the bytes the admission named and nothing whatever about
/// whether they are a record this build understands. So a body carrying a
/// member this family never wrote decodes perfectly through the projection
/// and would go on to decide whether resumed work may execute.
///
/// The fixture is exactly that body: a real, complete `WakingResult` with
/// one foreign member inserted ahead of every member it does write, so the
/// canonical ordering is untouched and the only thing wrong with it is the
/// thing recovery has to notice.
#[test]
fn a_waking_result_that_only_projects_is_refused_rather_than_recovered() {
    let project = Project::new();
    let waking = WakingId::generate();
    let activation = ActivationId::generate();
    let result = WakingResult::new(
        RecordId::generate(RecordKind::WakingResult),
        waking,
        activation,
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Vec::new(),
        crate::StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        crate::secret_resolution::SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(1),
    );
    let canonical = result.to_canonical_bytes();
    let text = String::from_utf8(canonical).expect("a canonical body is text");
    let foreign = text.replacen('{', "{\"aaa_foreign\":1,", 1);

    // Not vacuous: the projection this recovery used to run on reads the
    // body without complaint, so what the refusal below proves is the
    // validation and not an accidentally malformed fixture.
    assert!(
        WakingResultFacts::decode(foreign.as_bytes()).is_ok(),
        "the fixture must be a body the projection accepts, or it proves nothing"
    );

    project.with(|open| {
        let body = open
            .content()
            .preserve(WakingResult::DOMAIN, foreign.as_bytes())
            .expect("preserves");
        open.record(&[(result.id(), body)]).expect("finalizes");
    });

    let failure = project
        .recovered(&Promised::nothing())
        .expect_err("a body this build cannot read whole is refused");
    assert!(
        matches!(&failure, RecoveryFailure::Undecodable { record, .. } if *record == result.id()),
        "a partly-read terminal fact was recovered rather than refused: {failure}"
    );
}

/// The storage failure arm is a failure to read, not a history: the error
/// carries the store's own diagnosis rather than a recovered state.
#[test]
fn a_storage_failure_is_reported_rather_than_classified() {
    let failure = RecoveryFailure::from(StoreError::new(
        "objects/aa",
        giwri_store::StoreErrorKind::MissingContent,
    ));
    assert!(matches!(failure, RecoveryFailure::Storage(_)));
    assert_ne!(failure.to_string(), "");
    assert!(std::error::Error::source(&failure).is_some());
    assert_ne!(
        RecoveryFailure::Integrity(IntegrityFailureKind::IncompleteEnumeration).to_string(),
        ""
    );
}

// ------------------------------------------------------------------
// The crash matrix, against real execution records.
// ------------------------------------------------------------------

/// Every durability boundary one attempt crosses, stopped at, reopened, and
/// classified — and what the executor said must agree with what the
/// recovered frontier says, for every one of them.
///
/// This is the assertion the whole slice exists for: no interruption
/// produces an authoritative success that did not happen, and none produces
/// a definite failure that was never observed.
///
/// The interesting asymmetry is §1's. An interruption *after* the Waking's
/// finalization barrier and before its acknowledgement returns
/// [`ExecutionFailure::Authorization`] to the caller, and the Waking is
/// nonetheless durable. Recovery re-asks the durable identity rather than
/// inferring non-completion from the interrupted call, so that case
/// recovers as ambiguous — the conservative answer — rather than as an
/// attempt that was never authorized.
#[test]
fn every_execution_failpoint_leaves_a_frontier_that_agrees_with_the_executor() {
    let points = FailPoint::ALL
        .into_iter()
        .map(DurabilityPoint::Content)
        .chain(
            RegistryFailPoint::ALL
                .into_iter()
                .map(DurabilityPoint::Registry),
        );
    let mut ambiguous = 0;
    let mut unauthorized = 0;
    let mut unacknowledged = 0;
    let mut completed = 0;

    for point in points {
        // R3 inserts two authoritative admissions (the bootstrap
        // `RuntimeResolution` and its `RuntimeResolutionResult`) before
        // every unsandboxed attempt's Waking, so completion is no longer
        // reached within the first three crossings of a boundary the
        // Waking or terminal group also cross; the range is widened so
        // every one of the four recoverable shapes below is still
        // actually exercised.
        for occurrence in 1..=8 {
            let project = Project::new();
            let plan = shell("exit 0", "");
            let case = format!("{point} occurrence {occurrence}");
            let outcome = project.interrupted(&plan, point, occurrence);
            let frontier = project.frontier();
            let state = frontier.of(plan.activation());

            match outcome {
                Ok(attempt) => {
                    completed += 1;
                    assert!(
                        state.is_terminal(),
                        "{case}: the attempt finished and the frontier disagrees: {state}"
                    );
                    assert_eq!(
                        state,
                        &FrontierState::Resolved {
                            basis: attempt.waking().waking()
                        },
                        "{case}"
                    );
                }
                // The attempt was authorized and its outcome was never
                // observed by the caller. Either the terminal group never
                // finalized — the ambiguous state — or it crossed its
                // barrier and only the acknowledgement was lost, in which
                // case the recorded fate is authoritative and names the
                // same attempt. What may never happen is a fate naming an
                // attempt nothing authorized.
                Err(failure) if failure.may_have_executed() => {
                    let waking = failure
                        .ambiguous_waking()
                        .expect("an attempt that may have executed was authorized");
                    if let Some(decision) = state.ambiguity() {
                        ambiguous += 1;
                        assert_eq!(decision.ambiguous().waking(), waking, "{case}");
                    } else {
                        unacknowledged += 1;
                        assert_eq!(
                            state,
                            &FrontierState::Resolved { basis: waking },
                            "{case}: an unobserved attempt may recover only as ambiguous or \
                                 as the fate its own terminal group durably recorded"
                        );
                    }
                }
                // Nothing was authorized, so nothing can have run — unless
                // the Waking's own barrier was crossed before its
                // acknowledgement was lost, which §1 says is not evidence
                // of non-completion. Recovery re-asks the durable identity
                // and reaches the conservative answer.
                Err(_) => {
                    assert!(
                        !state.is_terminal(),
                        "{case}: no attempt reported, so nothing may be terminal: {state}"
                    );
                    if state.ambiguity().is_some() {
                        unacknowledged += 1;
                    } else {
                        unauthorized += 1;
                        assert_eq!(
                            state,
                            &FrontierState::NoAttemptAuthorized,
                            "{case}: nothing became authoritative, so nothing can have run"
                        );
                    }
                }
            }
        }
    }

    assert!(
        ambiguous > 0 && unauthorized > 0 && unacknowledged > 0 && completed > 0,
        "the matrix must reach all four shapes: {ambiguous} ambiguous, \
             {unauthorized} unauthorized, {unacknowledged} unacknowledged, {completed} completed"
    );
}

// ------------------------------------------------------------------
// Decentralized resume.
// ------------------------------------------------------------------

/// Two resumes of one recorded frontier are siblings. Nothing claims the
/// frontier, nothing locks it, and the second caller is not refused.
#[test]
fn concurrent_resumes_of_one_frontier_create_sibling_continuations() {
    let project = Project::new();
    let unresolved = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
    let settled = shell("exit 0", "");
    project.run(&unresolved).expect("the attempt completed");
    project.run(&settled).expect("the attempt completed");

    let frontier = project.frontier();
    let first = frontier.resume();
    let second = frontier.resume();

    assert_ne!(
        first.continuation(),
        second.continuation(),
        "independent resumes are independent continuations"
    );
    assert_eq!(first.activations(), [unresolved.activation()]);
    assert_eq!(
        first.activations(),
        second.activations(),
        "and both resume the same recorded frontier, which neither took from the other"
    );
    assert_eq!(
        project.frontier(),
        frontier,
        "resuming records nothing, so the frontier is unchanged for a third caller"
    );
    assert_eq!(first.clone(), first);
    assert!(format!("{first:?}").contains("ResumedContinuation"));
}

/// Truthful partial completion is preserved rather than rolled back: an
/// attempt that recorded its result and no fate stays exactly that, and the
/// store's own classifier agrees it is a valid recovered state.
#[test]
fn truthful_partial_completion_is_preserved_rather_than_rolled_back() {
    let project = Project::new();
    let plan = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
    let attempt = project.run(&plan).expect("the attempt completed");

    let promised = Promised::nothing()
        .attempted(attempt.waking().id())
        .attempted(attempt.result().id());
    let frontier = project
        .recovered(&promised)
        .expect("a truthful partial is a valid recovered state");
    assert_eq!(
        frontier.of(plan.activation()),
        &FrontierState::AttemptObserved {
            waking: attempt.waking().waking(),
            disposition: Disposition::ExecutionFailed,
        }
    );
    assert_eq!(frontier.resume().activations(), [plan.activation()]);
}

/// §9.1's linkage survives a restart: a recovered Waking still names the
/// `RuntimeResolutionResult` whose realization it ran under, and that
/// result is itself still durable and still successful — so a later
/// exact-reuse decision can be made from history rather than from a live
/// executor's memory.
#[test]
fn a_recovered_waking_still_names_the_realization_it_ran_under() {
    let project = Project::new();
    let plan = shell("exit 0", "");
    project.run(&plan).expect("the attempt completed");

    let (wakings, results) = project.with(|open| {
        let wakings: Vec<Waking> = open
            .registry()
            .enumerate(Some(RecordKind::Waking))
            .expect("the authority answers")
            .into_iter()
            .map(|record| {
                Waking::decode(&open.content().load(&record.digest()).expect("a body"))
                    .expect("a Waking reads back")
            })
            .collect();
        let results: Vec<RecordId> = open
            .registry()
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .expect("the authority answers")
            .into_iter()
            .map(|record| record.id())
            .collect();
        (wakings, results)
    });

    assert_eq!(wakings.len(), 1);
    assert_eq!(results.len(), 1);
    assert_eq!(
        wakings[0].runtime_resolution_result(),
        results[0],
        "the linkage is in the body, so it survives whatever the executor forgot"
    );

    // And the provider's own operations are recovered as their own family,
    // distinct from Waking recovery: a resolved provider operation is not a
    // Waking, and its state is not a Waking's ambiguity.
    let operations = project.with(|open| {
        crate::runtime_resolution::provider_operations(open.content(), open.registry())
            .expect("the provider history is readable")
    });
    assert_eq!(operations.len(), 1);
    assert!(operations[0].state().authorizes_waking());
    assert!(
        !operations[0].state().proves_payload_ran(),
        "a realized Runtime says nothing about whether a payload ran, which is \
             what keeps provider ambiguity distinct from Waking ambiguity"
    );
    assert!(project.frontier().unresolved().next().is_none());
}

/// The two ambiguities stay distinct after a restart. An interrupted
/// provider operation leaves a `RuntimeResolution` with no result — the
/// provider may have acted — and no Waking at all, so nothing about it
/// enters the Waking frontier or its `ambiguous_retry` recovery.
#[test]
fn provider_ambiguity_is_recovered_separately_from_waking_ambiguity() {
    let project = Project::new();
    let plan = shell(
        "exit 0",
        "runtime = \"net\"\nambiguous_retry = \"unsafe\"\n",
    );
    let failure = project
        .interrupted(
            &plan,
            DurabilityPoint::Registry(RegistryFailPoint::BeforeFinalizationBarrier),
            2,
        )
        .expect_err("the provider's result could not be made durable");

    assert!(
        !failure.may_have_executed(),
        "no Waking exists, so no payload can have run"
    );
    let frontier = project.frontier();
    assert!(
        frontier.of(plan.activation()).ambiguity().is_none(),
        "an incomplete provider operation is not an ambiguous Waking"
    );

    let operations = project.with(|open| {
        crate::runtime_resolution::provider_operations(open.content(), open.registry())
            .expect("the provider history is readable")
    });
    assert_eq!(operations.len(), 1);
    assert!(
        !operations[0].state().authorizes_waking(),
        "an operation with no successful result authorizes nothing"
    );
}

struct BranchFixture {
    content: ContentStore<AssumedDurable<MemoryObjectStore>>,
    registry: MemoryRecordRegistry,
}

impl BranchFixture {
    fn new() -> Self {
        Self {
            content: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
            registry: MemoryRecordRegistry::new(),
        }
    }

    fn graph_and_root(&self) -> (RecordId, RecordId) {
        let configuration = crate::EffectiveConfigurationSnapshot::new(
            &[],
            crate::EntrySelectionSource::AutomaticSoleEntry,
        );
        self.graph_and_root_with_configuration(&configuration, false)
    }

    fn graph_and_root_with_configuration(
        &self,
        configuration: &crate::EffectiveConfigurationSnapshot,
        admit_invocation: bool,
    ) -> (RecordId, RecordId) {
        let digest = |domain| ContentDigest::compute(domain, b"branch recovery fixture");
        self.content
            .preserve(
                DigestDomain::EffectiveConfiguration,
                configuration.canonical_bytes(),
            )
            .expect("the effective configuration is preserved");
        let project_config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
            )
            .expect("the admission Capture grant is valid");
        let admission_capture = CaptureRecord::new(
            CaptureObservationId::generate(),
            digest(DigestDomain::Tree),
            crate::capture::SourceRootEvidence::new(
                "/fixture",
                &project_config,
                &giwri_grammar::ReservedPaths::from(&project_config),
            ),
            None,
            giwri_domain::AuthorityContext::new(
                ObservationTimestamp::new(1, ClockQuality::Unknown),
                PrincipalCandidates::none().select(),
                InvocationCause::InstanceAdmission {
                    interface: Interface::Cli,
                },
                project_config.project.id,
            ),
        );
        let admission_capture_id = admission_capture.id();
        self.admit(
            admission_capture_id,
            CaptureRecord::DOMAIN,
            &admission_capture
                .to_canonical_bytes()
                .expect("the admission Capture is canonical"),
        );
        let graph = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            digest(DigestDomain::DefinitionText),
            digest(DigestDomain::NormalizedDefinition),
            None,
            None,
            digest(DigestDomain::ElaboratedGraph),
            configuration.digest(),
            admission_capture_id,
            digest(DigestDomain::Tree),
            crate::provenance::GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from(
                "/fixture/ritual.toml",
            )),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            "fixture-executor",
            "0.1.0",
            None,
        )
        .expect("the GraphInstance pins are well typed");
        let graph_id = graph.id();
        self.admit(
            graph_id,
            GraphInstanceRecord::DOMAIN,
            &graph.to_canonical_bytes(),
        );

        let root = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph_id,
        )
        .expect("the root belongs to this GraphInstance");
        let root_id = root.id();
        self.admit(
            root_id,
            ExecutionContinuationRecord::DOMAIN,
            &root.to_canonical_bytes(),
        );
        if admit_invocation {
            let invocation = crate::InvocationValuesRecord::new(
                RecordId::generate(RecordKind::InvocationValues),
                &graph,
                &root,
                configuration,
            )
            .expect("the invocation fact matches its root");
            self.admit(
                invocation.id(),
                crate::InvocationValuesRecord::DOMAIN,
                &invocation.to_canonical_bytes(),
            );
        }
        (graph_id, root_id)
    }

    fn child(&self, graph: RecordId, parent: RecordId, mut frontier: Vec<RecordId>) -> RecordId {
        frontier.sort_by_key(ToString::to_string);
        frontier.dedup();
        let child = ExecutionContinuationRecord::child(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph,
            parent,
            frontier,
        )
        .expect("the child cut is canonical");
        let id = child.id();
        self.admit(
            id,
            ExecutionContinuationRecord::DOMAIN,
            &child.to_canonical_bytes(),
        );
        id
    }

    fn activation(&self, owner: RecordId) -> RecordId {
        self.activation_named(owner, "build")
    }

    fn activation_named(&self, owner: RecordId, summon: &str) -> RecordId {
        let origin = CanonicalJson::object_of_distinct_members(vec![
            ("kind".to_owned(), CanonicalJson::string("entry")),
            ("selected".to_owned(), CanonicalJson::boolean(true)),
            ("selection".to_owned(), CanonicalJson::string("explicit")),
        ]);
        self.activation_with_origin(owner, summon, origin)
    }

    fn incoming_activation(
        &self,
        owner: RecordId,
        summon: &str,
        producer: &str,
        producer_kind: &str,
        source_activation: Option<RecordId>,
        activated: bool,
    ) -> RecordId {
        let mut edge = vec![
            ("producer".to_owned(), CanonicalJson::string(producer)),
            (
                "producer_kind".to_owned(),
                CanonicalJson::string(producer_kind),
            ),
            ("activated".to_owned(), CanonicalJson::boolean(activated)),
        ];
        if let Some(source) = source_activation {
            edge.push((
                "source_activation".to_owned(),
                CanonicalJson::string(source.to_string()),
            ));
        }
        let origin = CanonicalJson::object_of_distinct_members(vec![
            ("kind".to_owned(), CanonicalJson::string("incoming_edges")),
            (
                "edges".to_owned(),
                CanonicalJson::array(vec![CanonicalJson::object_of_distinct_members(edge)]),
            ),
        ]);
        self.activation_with_origin(owner, summon, origin)
    }

    fn activation_with_origin(
        &self,
        owner: RecordId,
        summon: &str,
        origin: CanonicalJson,
    ) -> RecordId {
        let id = RecordId::generate(RecordKind::Activation);
        let body = CanonicalJson::object_of_distinct_members(vec![
            (
                "continuation".to_owned(),
                CanonicalJson::string(owner.to_string()),
            ),
            ("id".to_owned(), CanonicalJson::string(id.to_string())),
            ("origin".to_owned(), origin),
            ("summon".to_owned(), CanonicalJson::string(summon)),
            ("schema".to_owned(), CanonicalJson::integer(1)),
        ])
        .to_canonical_bytes();
        self.admit(id, ActivationRecord::DOMAIN, &body);
        id
    }

    fn admit(&self, id: RecordId, domain: DigestDomain, bytes: &[u8]) {
        let preserved = self
            .content
            .preserve(domain, bytes)
            .expect("the fixture body is preserved");
        let mut transaction = self.registry.begin().expect("the registry begins");
        transaction
            .admit(id, preserved)
            .expect("the fixture body is admitted");
        transaction
            .finalize()
            .expect("the fixture admission is recorded");
    }

    fn recover(&self, continuation: RecordId) -> Result<BranchRecovery, RecoveryFailure> {
        reconstruct_branch(
            &self.content,
            &self.registry,
            execution_continuation_id(continuation),
            &Promised::nothing(),
        )
    }
}

fn admit_attempt_resolution(
    fixture: &BranchFixture,
    activation_record: RecordId,
    continuation: RecordId,
    physical_outcome: TerminalOutcome,
    selection: crate::OutcomeSelectionEvidence,
) -> (WakingId, Vec<RecordId>, RecordId, RecordId) {
    admit_shaped_attempt_resolution(
        fixture,
        activation_record,
        continuation,
        physical_outcome,
        selection,
        &AttemptShape::default(),
    )
}

/// How an admitted attempt departs from the one its resolution describes.
struct AttemptShape {
    classification: TerminalClassification,
    /// Whether the resolution names another admitted Activation than the
    /// attempt's.
    resolution_elsewhere: bool,
    /// How many `WakingResult`s the Waking has.
    results: usize,
}

impl Default for AttemptShape {
    fn default() -> Self {
        Self {
            classification: TerminalClassification::resolved(),
            resolution_elsewhere: false,
            results: 1,
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the fixture admits one complete attempt-to-resolution group in its durable order"
)]
fn admit_shaped_attempt_resolution(
    fixture: &BranchFixture,
    activation_record: RecordId,
    continuation: RecordId,
    physical_outcome: TerminalOutcome,
    selection: crate::OutcomeSelectionEvidence,
    shape: &AttemptShape,
) -> (WakingId, Vec<RecordId>, RecordId, RecordId) {
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let ritual = crate::runtime_fixture::shared_graph();
    let summon_name = crate::runtime_fixture::name("only");
    let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
    let plan = ActivationPlan::of_summon(
        activation,
        execution_continuation_id(continuation),
        summon_name.clone(),
        &ritual.ritual().summons[&summon_name],
        ritual
            .runtime(&summon_name)
            .expect("the shared graph resolves its Runtime"),
        None,
        input_set,
        ViewSpec::new([]),
    );
    fixture.admit(
        input_set,
        ResolvedInputSet::DOMAIN,
        &input_set_body(input_set, activation, Some(continuation)),
    );
    let executor = ExecutorInstanceId::generate();
    let runtime_resolution_id = RecordId::generate(RecordKind::RuntimeResolution);
    let runtime_request = crate::runtime_resolution::ResolutionRequest::new(
        crate::runtime_fixture::any_effective_runtime(),
        execution_continuation_id(continuation),
        executor,
    );
    let runtime_resolution = crate::runtime_resolution::RuntimeResolution::new(
        runtime_resolution_id,
        &runtime_request,
        crate::runtime_fixture::name("fixture-provider"),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Unknown),
    );
    fixture.admit(
        runtime_resolution_id,
        crate::runtime_resolution::RuntimeResolution::DOMAIN,
        &runtime_resolution.to_canonical_bytes(),
    );
    let runtime_result = crate::runtime_resolution::RuntimeResolutionResult::resolved(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        runtime_resolution_id,
        crate::runtime_realization::RealizationFacts::of(
            &crate::runtime_fixture::WholeTreeRuntime::exactly("sha256:fixture", "/runtime"),
        ),
        ObservationTimestamp::new(1_724_700_001_000, ClockQuality::Unknown),
    );
    fixture.admit(
        runtime_result.id(),
        crate::runtime_resolution::RuntimeResolutionResult::DOMAIN,
        &runtime_result.to_canonical_bytes(),
    );
    let waking_id = WakingId::generate();
    let waking = Waking::new(
        RecordId::generate(RecordKind::Waking),
        waking_id,
        &plan,
        crate::activation::ReuseOutcome::Miss,
        None,
        &crate::exec_records::ObtainedRuntimeReference::new(
            runtime_result.id(),
            &crate::process_environment::EffectiveEnvironment::default(),
        ),
        crate::exec_records::EnvelopeSummary::new(
            Vec::new(),
            giwri_sandbox::NetworkAuthority::Denied,
            crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                std::time::Duration::from_secs(1),
            ),
        ),
        giwri_sandbox::SandboxKind::Unsandboxed,
        executor,
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Unknown),
    );
    let waking_record = Waking::id(&waking);
    fixture.admit(waking_record, Waking::DOMAIN, &waking.to_canonical_bytes());

    let mut result_id = RecordId::generate(RecordKind::WakingResult);
    for _ in 0..shape.results {
        let waking_result = WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            waking_id,
            activation,
            shape.classification.clone(),
            AttemptOutcome::Ended(physical_outcome),
            Vec::new(),
            crate::StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            crate::secret_resolution::SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Unknown),
            ObservationDuration::from_millis(9_000),
        );
        result_id = waking_result.id();
        fixture.admit(
            result_id,
            WakingResult::DOMAIN,
            &waking_result.to_canonical_bytes(),
        );
    }

    let resolution = ActivationResolution::new(
        RecordId::generate(RecordKind::ActivationResolution),
        if shape.resolution_elsewhere {
            ActivationId::from_uuid(fixture.activation(continuation).as_uuid()).unwrap()
        } else {
            activation
        },
        Basis::Waking(waking_id),
        Vec::new(),
    );
    let resolution = match selection {
        crate::OutcomeSelectionEvidence::Value => {
            resolution.with_value_outcome(crate::execution_specimen::name("selected"))
        }
        crate::OutcomeSelectionEvidence::Exit { exit_code } => {
            resolution.with_exit_outcome(crate::execution_specimen::name("selected"), exit_code)
        }
    }
    .in_continuation(execution_continuation_id(continuation));
    let resolution_id = resolution.id();
    fixture.admit(
        resolution_id,
        ActivationResolution::DOMAIN,
        &resolution.to_canonical_bytes(),
    );
    (
        waking_id,
        vec![
            input_set,
            runtime_resolution_id,
            runtime_result.id(),
            waking_record,
        ],
        result_id,
        resolution_id,
    )
}

#[test]
fn branch_recovery_accessors_expose_the_selected_lineage_without_reenumeration() {
    let fixture = BranchFixture::new();
    let (graph_instance, root) = fixture.graph_and_root();
    let activation = fixture.activation(root);
    let recovered = fixture.recover(root).expect("the pinned root recovers");

    assert_eq!(recovered.graph_instance(), graph_instance);
    assert_eq!(recovered.graph_instance_record().id(), graph_instance);
    assert_eq!(recovered.root_continuation_record().id(), root);
    assert_eq!(
        recovered.admission_capture_record().id(),
        recovered.graph_instance_record().admission_capture()
    );
    assert!(recovered.invocation_values_record().is_none());
    assert_eq!(recovered.continuation(), execution_continuation_id(root));
    assert_eq!(recovered.segments().len(), 1);
    assert_eq!(
        recovered.segments()[0].continuation(),
        execution_continuation_id(root)
    );
    assert!(recovered.segments()[0].record_ids().contains(&activation));
    assert!(recovered.contains(activation));
    assert!(
        recovered
            .selected_records()
            .iter()
            .any(|record| record.id() == activation)
    );
    assert_eq!(recovered.activation_records().len(), 1);
    assert_eq!(recovered.activation_records()[0].id(), activation);
    assert_eq!(recovered.loop_visits(), []);
    assert_eq!(recovered.route_decisions(), []);
    assert_eq!(recovered.edge_obligations(), []);
    assert_eq!(recovered.join_decisions(), []);
    assert_eq!(recovered.terminal_occurrences(), []);
    assert_eq!(recovered.unclaimed_edge_obligations().count(), 0);
    assert!(matches!(
        recovered
            .frontier()
            .of(ActivationId::from_uuid(activation.as_uuid()).unwrap()),
        FrontierState::NoAttemptAuthorized
    ));

    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        1,
        Vec::new(),
    )
    .unwrap();
    let key = visit.causal_key();
    assert!(recovered.loop_visit_for(&key).unwrap().is_none());

    let mut admitted = recovered.clone();
    admitted.loop_visits.push(visit.clone());
    assert_eq!(admitted.loop_visit_for(&key), Ok(Some(&visit)));

    let mut competing = recovered.clone();
    competing.loop_visits.extend([
        visit,
        crate::LoopVisitRecord::first(
            RecordId::generate(RecordKind::LoopVisit),
            competing.graph_instance_record(),
            competing.root_continuation_record(),
            Name::new("review").unwrap(),
            1,
            Vec::new(),
        )
        .unwrap(),
    ]);
    assert!(matches!(
        competing.loop_visit_for(&key),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one branch fixture checks that every durable control-family decoder is included in the ownership projection"
)]
fn branch_ownership_decodes_every_control_record_family() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).expect("the pinned root recovers");
    let empty = decode_selected_control_records(&fixture.content, &[], &BranchOwnership::default())
        .expect("an empty selection decodes as an empty control projection");
    assert_eq!(empty.loop_visits.len(), 0);
    assert_eq!(empty.route_decisions.len(), 0);
    assert_eq!(empty.edge_obligations.len(), 0);
    assert_eq!(empty.join_decisions.len(), 0);
    assert_eq!(empty.terminal_occurrences.len(), 0);
    assert_eq!(empty.resolution_facts.len(), 0);
    assert_eq!(empty.terminal_dispositions.len(), 0);
    assert_eq!(empty.capture_records.len(), 0);

    let continuation = recovered.root_continuation_record();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        continuation,
        Name::new("fork").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    fixture.admit(
        visit.id(),
        crate::LoopVisitRecord::DOMAIN,
        &visit.to_canonical_bytes(),
    );

    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        root,
        "fork",
        &[],
    ))
    .unwrap();
    fixture.admit(
        source.id(),
        ActivationRecord::DOMAIN,
        &source.to_canonical_bytes(),
    );
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    fixture.admit(
        disposition.id(),
        TerminalDisposition::DOMAIN,
        &disposition.to_canonical_bytes(),
    );
    let fate = crate::ActivationFate::Terminal(disposition.clone());
    let targets = vec![Name::new("left").unwrap(), Name::new("right").unwrap()];
    let route = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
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
    fixture.admit(
        route.id(),
        RouteDecisionRecord::DOMAIN,
        &route.to_canonical_bytes(),
    );
    let paths = ["left", "right"].map(|target| {
        let path = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: route.id(),
            },
            Some(Name::new("fork").unwrap()),
            Name::new(target).unwrap(),
            None,
            Some(route.id()),
            Vec::new(),
        )
        .unwrap();
        fixture.admit(
            path.id(),
            EdgeObligationRecord::DOMAIN,
            &path.to_canonical_bytes(),
        );
        path
    });
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        continuation,
        Name::new("join").unwrap(),
        route.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                paths[0].id(),
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: disposition.id(),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                paths[1].id(),
                Name::new("right").unwrap(),
                None,
                paths[0].id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![paths[1].id()],
        },
    )
    .unwrap();
    fixture.admit(
        join.id(),
        crate::JoinDecisionRecord::DOMAIN,
        &join.to_canonical_bytes(),
    );
    let occurrence = TerminalOccurrenceRecord::new(
        RecordId::generate(RecordKind::TerminalOccurrence),
        continuation,
        crate::TerminalOccurrencePath::Obligation {
            obligation: paths[1].id(),
        },
        crate::TerminalOccurrenceCause::BlockedJoin {
            decision: join.id(),
            blocked_path: paths[1].id(),
        },
        None,
        Some(route.id()),
        crate::TerminalOccurrenceCategory::Blocked,
    )
    .unwrap();
    fixture.admit(
        occurrence.id(),
        TerminalOccurrenceRecord::DOMAIN,
        &occurrence.to_canonical_bytes(),
    );

    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the complete fixture registry is enumerable");
    let ownership = BranchOwnership::read(&fixture.content, &admissions)
        .expect("all persisted control records decode into typed ownership facts");
    for id in [visit.id(), route.id(), join.id(), occurrence.id()] {
        assert!(ownership.records.contains_key(&id));
    }
    for path in paths {
        assert!(ownership.edge_obligations.contains_key(&path.id()));
    }
}

#[test]
fn selected_control_record_decoder_propagates_each_family_error() {
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let body = content
        .preserve(DigestDomain::FileContent, b"not a control record")
        .expect("the malformed fixture body is durably addressable");

    for kind in [
        RecordKind::LoopVisit,
        RecordKind::RouteDecision,
        RecordKind::EdgeObligation,
        RecordKind::JoinDecision,
        RecordKind::TerminalOccurrence,
        RecordKind::ActivationResolution,
        RecordKind::TerminalDisposition,
        RecordKind::Capture,
    ] {
        let registered = RegisteredRecord::new(RecordId::generate(kind), body.digest());
        let Err(error) =
            decode_selected_control_records(&content, &[registered], &BranchOwnership::default())
        else {
            panic!("a selected malformed control record must fail its family decoder");
        };
        assert_ne!(error.to_string(), "");
    }
}

#[test]
fn branch_ownership_propagates_malformed_admitted_family_records() {
    for kind in [
        RecordKind::LoopVisit,
        RecordKind::RouteDecision,
        RecordKind::EdgeObligation,
        RecordKind::JoinDecision,
        RecordKind::TerminalOccurrence,
    ] {
        let fixture = BranchFixture::new();
        let (_graph, _root) = fixture.graph_and_root();
        let malformed = RecordId::generate(kind);
        fixture.admit(malformed, DigestDomain::FileContent, b"not a record body");
        let admissions = fixture
            .registry
            .enumerate(None)
            .expect("the fixture registry enumerates all admitted records");

        assert!(matches!(
            BranchOwnership::read(&fixture.content, &admissions),
            Err(RecoveryFailure::Undecodable { record, .. }) if record == malformed
        ));
    }
}

#[test]
fn branch_ownership_refuses_admission_decisions_until_typed_recovery_exists() {
    let fixture = BranchFixture::new();
    let (_graph, _root) = fixture.graph_and_root();
    let decision = RecordId::generate(RecordKind::AdmissionDecision);
    fixture.admit(decision, DigestDomain::AdmissionDecision, b"{}");
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates all admitted records");

    assert!(matches!(
        BranchOwnership::read(&fixture.content, &admissions),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("cannot be recovered")
    ));
}

#[test]
fn branch_ownership_refuses_exhaustions_until_typed_recovery_exists() {
    let fixture = BranchFixture::new();
    let (_graph, _root) = fixture.graph_and_root();
    let exhaustion = RecordId::generate(RecordKind::Exhaustion);
    fixture.admit(exhaustion, DigestDomain::Exhaustion, b"{}");
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates all admitted records");

    assert!(matches!(
        BranchOwnership::read(&fixture.content, &admissions),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("cannot be recovered")
    ));
}

#[test]
fn branch_ownership_refuses_a_group_stop_whose_body_does_not_decode() {
    let fixture = BranchFixture::new();
    let (_graph, _root) = fixture.graph_and_root();
    let stop = RecordId::generate(RecordKind::GroupStop);
    fixture.admit(stop, DigestDomain::GroupStop, b"{}");
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates all admitted records");

    assert!(matches!(
        BranchOwnership::read(&fixture.content, &admissions),
        Err(RecoveryFailure::Undecodable { record, .. }) if record == stop
    ));
}

fn admit_group_stop(
    fixture: &BranchFixture,
    writer: RecordId,
    scope: RecordId,
    scope_path: Vec<RecordId>,
    anchors: Vec<RecordId>,
) -> RecordId {
    let key = crate::GroupStopKey::new(
        scope,
        Name::new("test_shards").unwrap(),
        scope_path,
        anchors,
    )
    .expect("the group occurrence key is locally valid");
    let stop = crate::GroupStopRecord::new(RecordId::generate(RecordKind::GroupStop), writer, key)
        .expect("the stop is locally valid");
    fixture.admit(
        stop.id(),
        crate::GroupStopRecord::DOMAIN,
        &stop.to_canonical_bytes(),
    );
    stop.id()
}

#[test]
fn recovery_refuses_a_group_stop_scoped_outside_its_writers_lineage() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let anchor = fixture.activation(root);
    let left = fixture.child(graph, root, vec![anchor]);
    let right = fixture.child(graph, root, vec![anchor]);
    admit_group_stop(&fixture, left, right, Vec::new(), vec![anchor]);

    assert!(matches!(
        fixture.recover(left),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("not in the lineage of its writer")
    ));
    fixture
        .recover(right)
        .expect("a sibling's malformed stop is not part of this lineage");
}

#[test]
fn recovery_refuses_a_group_stop_naming_facts_outside_the_lineage() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let left = fixture.child(graph, root, Vec::new());
    let right = fixture.child(graph, root, Vec::new());
    let sibling_anchor = fixture.activation(right);
    admit_group_stop(&fixture, left, root, Vec::new(), vec![sibling_anchor]);

    assert!(matches!(
        fixture.recover(left),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("outside the selected lineage")
    ));

    let missing_visit = BranchFixture::new();
    let (_graph, root) = missing_visit.graph_and_root();
    admit_group_stop(
        &missing_visit,
        root,
        root,
        vec![RecordId::generate(RecordKind::LoopVisit)],
        Vec::new(),
    );
    assert!(matches!(
        missing_visit.recover(root),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("outside the selected lineage")
    ));
}

#[test]
fn recovery_requires_route_fate_and_attempt_facts_to_belong_to_the_source_activation() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    fixture.activation(root);
    let admission = fixture
        .registry
        .enumerate(Some(RecordKind::Activation))
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let source =
        ActivationRecord::decode(&fixture.content.load(&admission.digest()).unwrap()).unwrap();
    let source_id = source.activation_id();
    let other_activation = ActivationId::generate();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source_id,
        giwri_grammar::Disposition::ExecutionFailed,
    );
    let waking_result = RecordId::generate(RecordKind::WakingResult);
    let fate = crate::ActivationFate::Terminal(disposition.clone());
    let decision = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        Some(waking_result),
        vec![
            EvaluatedRouteFact::Disposition {
                fate: disposition.id(),
            },
            EvaluatedRouteFact::Attempt { waking_result },
        ],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let owned = |activation| OwnerFact {
        owner: Some(root),
        activation: Some(activation),
        legacy_root_owner: false,
        joined_record: None,
        other_joined_record: None,
    };
    let mut ownership = BranchOwnership::default();
    ownership.records.insert(disposition.id(), owned(source_id));
    ownership.records.insert(waking_result, owned(source_id));
    validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership)
        .expect("the exact source Activation owns its fate and governing attempt");

    ownership.records.remove(&disposition.id());
    assert!(matches!(
        validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing terminal fate")
    ));
    ownership.records.insert(disposition.id(), owned(source_id));

    ownership
        .records
        .insert(disposition.id(), owned(other_activation));
    assert!(matches!(
        validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership,),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    ownership.records.insert(disposition.id(), owned(source_id));
    ownership
        .records
        .insert(waking_result, owned(other_activation));
    assert!(matches!(
        validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership,),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn recovery_requires_route_details_and_invocation_values_to_match_their_authority() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    fixture.activation(root);
    let admission = fixture
        .registry
        .enumerate(Some(RecordKind::Activation))
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let source =
        ActivationRecord::decode(&fixture.content.load(&admission.digest()).unwrap()).unwrap();
    let source_id = source.activation_id();
    let other_activation = ActivationId::generate();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source_id,
        giwri_grammar::Disposition::ExecutionFailed,
    );
    let fate = crate::ActivationFate::Terminal(disposition.clone());
    let conflict = RecordId::generate(RecordKind::InputConflict);
    let invocation_values = RecordId::generate(RecordKind::InvocationValues);
    let mut evaluated_facts = vec![
        EvaluatedRouteFact::Disposition {
            fate: disposition.id(),
        },
        EvaluatedRouteFact::TerminalDetail {
            source: conflict,
            member: None,
        },
        EvaluatedRouteFact::Value(crate::RouteValueSelector::Invocation {
            invocation_values,
            argument: Name::new("tier").unwrap(),
            fields: Vec::new(),
        }),
    ];
    evaluated_facts.sort();
    let decision = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        evaluated_facts,
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let owned = |activation| OwnerFact {
        owner: Some(root),
        activation: Some(activation),
        legacy_root_owner: false,
        joined_record: None,
        other_joined_record: None,
    };
    let mut ownership = BranchOwnership::default();
    ownership.records.insert(disposition.id(), owned(source_id));
    ownership.records.insert(conflict, owned(source_id));
    validate_route_fact_ownership(
        std::slice::from_ref(&decision),
        Some(invocation_values),
        &ownership,
    )
    .expect("route details and invocation values use their authoritative sources");

    ownership.records.insert(conflict, owned(other_activation));
    assert!(matches!(
        validate_route_fact_ownership(
            std::slice::from_ref(&decision),
            Some(invocation_values),
            &ownership,
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    ownership.records.insert(conflict, owned(source_id));
    assert!(matches!(
        validate_route_fact_ownership(
            std::slice::from_ref(&decision),
            Some(RecordId::generate(RecordKind::InvocationValues)),
            &ownership,
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn recovery_requires_route_resolution_to_belong_to_an_activation() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    fixture.activation(root);
    let admission = fixture
        .registry
        .enumerate(Some(RecordKind::Activation))
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let source =
        ActivationRecord::decode(&fixture.content.load(&admission.digest()).unwrap()).unwrap();
    let source_id = source.activation_id();
    let upstream_activation = ActivationId::generate();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source_id,
        giwri_grammar::Disposition::ExecutionFailed,
    );
    let fate = crate::ActivationFate::Terminal(disposition.clone());
    let resolution = RecordId::generate(RecordKind::ActivationResolution);
    let decision = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![
            EvaluatedRouteFact::Disposition {
                fate: disposition.id(),
            },
            EvaluatedRouteFact::Value(crate::RouteValueSelector::Resolution {
                resolution,
                slot: Name::new("result").unwrap(),
                fields: Vec::new(),
            }),
        ],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let owner = |activation| OwnerFact {
        owner: Some(root),
        activation: Some(activation),
        legacy_root_owner: false,
        joined_record: None,
        other_joined_record: None,
    };
    let mut ownership = BranchOwnership::default();
    ownership.records.insert(disposition.id(), owner(source_id));
    ownership
        .records
        .insert(resolution, owner(upstream_activation));
    validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership)
        .expect("an upstream ActivationResolution can provide a routed value");

    ownership.records.remove(&resolution);
    assert!(matches!(
        validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    ownership.records.insert(
        resolution,
        OwnerFact {
            activation: None,
            ..owner(upstream_activation)
        },
    );
    assert!(matches!(
        validate_route_fact_ownership(std::slice::from_ref(&decision), None, &ownership),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this recovery conformance case admits real typed control records, reopens the lineage, and checks replay-ready projections end to end"
)]
fn branch_recovery_rehydrates_route_decisions_and_pending_successor_paths() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let source_id = fixture.activation_named(root, "decide");
    let source_admission = fixture
        .registry
        .enumerate(Some(RecordKind::Activation))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == source_id)
        .unwrap();
    let source =
        ActivationRecord::decode(&fixture.content.load(&source_admission.digest()).unwrap())
            .unwrap();
    let continuation_admission = fixture
        .registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == root)
        .unwrap();
    let continuation = ExecutionContinuationRecord::decode(
        &fixture
            .content
            .load(&continuation_admission.digest())
            .unwrap(),
    )
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        ActivationId::from_uuid(source_id.as_uuid()).unwrap(),
        Disposition::ExecutionFailed,
    );
    fixture.admit(
        disposition.id(),
        TerminalDisposition::DOMAIN,
        &disposition.to_canonical_bytes(),
    );
    let fate = crate::exec_records::ActivationFate::Terminal(disposition);
    let rule = RouteRule {
        when: RouteWhen::Otherwise,
        targets: std::collections::BTreeSet::from([Name::new("report").unwrap()]),
    };
    let identity = CanonicalRouteRuleIdentity::from_rule_identity(
        &normalized_route_rule_identity(&rule).unwrap(),
    )
    .unwrap();
    let decision = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::Fallback(identity),
        vec![Name::new("report").unwrap()],
        vec![Name::new("report").unwrap()],
    )
    .unwrap();
    let obligation = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: decision.id(),
        },
        Some(Name::new("decide").unwrap()),
        Name::new("report").unwrap(),
        None,
        None,
        vec![],
    )
    .unwrap();
    record_route_admission(
        &fixture.content,
        &fixture.registry,
        &decision,
        std::slice::from_ref(&obligation),
    )
    .unwrap();

    let recovered = fixture.recover(root).unwrap();
    assert_eq!(recovered.route_decisions().len(), 1);
    assert_eq!(recovered.route_decisions()[0], decision);
    assert_eq!(
        recovered.route_decision_for(&decision.causal_key()),
        Ok(Some(&decision)),
        "resume can reuse the finalized choice instead of reevaluating predicates"
    );
    let mut without_decisions = recovered.clone();
    without_decisions.route_decisions.clear();
    assert_eq!(
        without_decisions.route_decision_for(&decision.causal_key()),
        Ok(None),
        "an absent finalized choice remains distinguishable from a rival claim"
    );
    assert_eq!(
        recovered.edge_obligations(),
        std::slice::from_ref(&obligation)
    );
    assert_eq!(
        recovered
            .unclaimed_edge_obligations()
            .map(EdgeObligationRecord::id)
            .collect::<Vec<_>>(),
        [obligation.id()]
    );
    assert_eq!(recovered.loop_visits(), []);
    assert_eq!(recovered.join_decisions(), []);
    assert_eq!(recovered.terminal_occurrences(), []);

    // A replica may learn these immutable facts in any order. Re-admit the
    // same bodies in reverse arrival order and require recovery to project the
    // same semantic route and pending edge, not an order-dependent winner.
    let reverse_registry = MemoryRecordRegistry::new();
    let mut reverse_transaction = reverse_registry.begin().unwrap();
    for admission in fixture.registry.enumerate(None).unwrap().iter().rev() {
        let bytes = fixture.content.load(&admission.digest()).unwrap();
        let preserved = fixture
            .content
            .preserve(admission.digest().domain(), &bytes)
            .unwrap();
        reverse_transaction
            .admit(admission.id(), preserved)
            .unwrap();
    }
    reverse_transaction.finalize().unwrap();
    let reverse_arrival = reconstruct_branch(
        &fixture.content,
        &reverse_registry,
        execution_continuation_id(root),
        &Promised::nothing(),
    )
    .unwrap();
    assert_eq!(
        reverse_arrival.route_decisions(),
        recovered.route_decisions()
    );
    assert_eq!(
        reverse_arrival.edge_obligations(),
        recovered.edge_obligations()
    );
    assert_eq!(
        reverse_arrival
            .unclaimed_edge_obligations()
            .map(EdgeObligationRecord::id)
            .collect::<Vec<_>>(),
        recovered
            .unclaimed_edge_obligations()
            .map(EdgeObligationRecord::id)
            .collect::<Vec<_>>()
    );

    // A second durable claim for the same causal route key is divergence,
    // not a tie broken by record identity or observation order.
    let rival_identity = CanonicalRouteRuleIdentity::from_rule_identity(
        &normalized_route_rule_identity(&rule).unwrap(),
    )
    .unwrap();
    let rival = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::Fallback(rival_identity),
        vec![Name::new("report").unwrap()],
        vec![Name::new("report").unwrap()],
    )
    .unwrap();
    fixture.admit(
        rival.id(),
        RouteDecisionRecord::DOMAIN,
        &rival.to_canonical_bytes(),
    );
    let divergent = fixture
        .recover(root)
        .expect_err("a union containing rival causal route claims is divergent");
    assert!(matches!(
        divergent,
        RecoveryFailure::InvalidBranch { ref detail }
            if detail.contains("competing claims")
                && detail.contains(&decision.id().to_string())
                && detail.contains(&rival.id().to_string())
    ));
    let mut reverse_fact_order = recovered.clone();
    reverse_fact_order.route_decisions.push(rival.clone());
    reverse_fact_order.route_decisions.reverse();
    assert!(
        matches!(
            reverse_fact_order.route_decision_for(&decision.causal_key()),
            Err(RecoveryFailure::InvalidBranch { .. })
        ),
        "reversing the observed facts cannot turn a rival claim into a winner"
    );
}

#[test]
fn branch_recovery_refuses_competing_loop_visit_claims_for_one_ordinal() {
    let fixture = BranchFixture::new();
    let (graph_id, root_id) = fixture.graph_and_root();
    let graph_admission = fixture
        .registry
        .enumerate(Some(RecordKind::GraphInstance))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == graph_id)
        .unwrap();
    let graph = crate::GraphInstanceRecord::decode(
        &fixture.content.load(&graph_admission.digest()).unwrap(),
    )
    .unwrap();
    let continuation_admission = fixture
        .registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == root_id)
        .unwrap();
    let continuation = ExecutionContinuationRecord::decode(
        &fixture
            .content
            .load(&continuation_admission.digest())
            .unwrap(),
    )
    .unwrap();
    let carry = crate::LoopCarryValueReference::new(
        Name::new("plan").unwrap(),
        graph.admission_tree(),
        crate::LoopCarryOrigin::first(crate::LoopCarryValueOrigin::ProjectCapture {
            graph_instance: graph.id(),
            capture: graph.admission_capture(),
        }),
    );
    for _ in 0..2 {
        let visit = crate::LoopVisitRecord::first_at(
            RecordId::generate(RecordKind::LoopVisit),
            &graph,
            &continuation,
            Name::new("review").unwrap(),
            4,
            vec![carry.clone()],
            ObservationTimestamp::new(1_759_500_000_789, ClockQuality::Unknown),
        )
        .unwrap();
        fixture.admit(
            visit.id(),
            crate::LoopVisitRecord::DOMAIN,
            &visit.to_canonical_bytes(),
        );
    }

    assert!(matches!(
        fixture.recover(root_id),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn loop_visit_chain_refuses_missing_predecessor_and_back_edge_decision() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let first = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let next = crate::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        Vec::new(),
    )
    .unwrap();
    let continuations = HashMap::new();

    assert!(matches!(
        validate_loop_visit_chain(std::slice::from_ref(&next), &[], &continuations),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing prior visit")
    ));
    assert!(matches!(
        validate_loop_visit_chain(&[first, next], &[], &continuations),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing back-edge RouteDecision")
    ));
}

#[test]
fn loop_visit_chain_refuses_parent_qualified_schema_until_lineage_is_checked() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let visit = crate::LoopVisitRecord::first_at_with_parent(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        None,
        2,
        Vec::new(),
        ObservationTimestamp::new(1_759_500_000_123, ClockQuality::Unknown),
    )
    .unwrap();

    assert!(matches!(
        validate_loop_visit_chain(&[visit], &[], &HashMap::new()),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("schema-2 identity (root or parent-qualified)")
    ));
}

#[test]
fn loop_visit_chain_refuses_duplicate_record_ids_and_causal_keys() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let first = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let duplicate_id = first.clone();
    assert!(matches!(
        validate_loop_visit_chain(&[first.clone(), duplicate_id], &[], &HashMap::new()),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("has more than one admitted body")
    ));

    let competing_claim = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    assert_ne!(first.id(), competing_claim.id());
    assert!(matches!(
        validate_loop_visit_chain(&[first, competing_claim], &[], &HashMap::new()),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("has competing claims")
    ));
}

#[test]
fn loop_visit_chain_requires_an_admitted_back_edge_target() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let first = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let source = loop_scoped_activation(root, "review", first.id());
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::exec_records::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
        &source,
        &fate,
        Some(&first),
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let next = crate::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        decision.id(),
        Vec::new(),
    )
    .unwrap();
    let continuations = HashMap::from([(root, recovered.root_continuation_record().clone())]);

    assert!(matches!(
        validate_loop_visit_chain(&[first, next], &[decision], &continuations),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("does not follow prior visit")
    ));
}

#[test]
fn activation_loop_visit_refuses_a_missing_visit_record() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation =
        loop_scoped_activation(root, "review", RecordId::generate(RecordKind::LoopVisit));

    assert!(matches!(
        validate_activation_loop_visit_refs(&[activation], &[], &HashMap::new()),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing LoopVisit")
    ));
}

#[test]
fn activation_loop_visit_must_belong_to_its_continuation_lineage() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let unrelated_root = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        recovered.graph_instance(),
    )
    .unwrap();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let activation = loop_scoped_activation(unrelated_root.id(), "review", visit.id());
    let continuations = HashMap::from([
        (root, recovered.root_continuation_record().clone()),
        (unrelated_root.id(), unrelated_root),
    ]);

    assert!(matches!(
        validate_activation_loop_visit_refs(&[activation], &[visit], &continuations),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("belong to different continuations")
    ));
}

#[test]
fn route_decision_recovery_refuses_a_missing_source_activation() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let source_id = RecordId::generate(RecordKind::Activation);
    let source =
        ActivationRecord::decode(&activation_origin_body(source_id, root, "review", &[])).unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::exec_records::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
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

    assert!(matches!(
        validate_route_decision_lineage(
            &[],
            &[],
            &[decision],
            &[],
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing source Activation")
    ));
}

#[test]
fn route_decision_lineage_refuses_a_missing_loop_visit() {
    let fixture = BranchFixture::new();
    let (graph_id, root_id) = fixture.graph_and_root();
    let recovered = fixture.recover(root_id).unwrap();
    let graph_admission = fixture
        .registry
        .enumerate(Some(RecordKind::GraphInstance))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == graph_id)
        .unwrap();
    let graph = crate::GraphInstanceRecord::decode(
        &fixture.content.load(&graph_admission.digest()).unwrap(),
    )
    .unwrap();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &graph,
        recovered.root_continuation_record(),
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let source = loop_scoped_activation(root_id, "review", visit.id());
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root_id,
        &source,
        &fate,
        Some(&visit),
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(
        validate_route_decision_lineage(
            std::slice::from_ref(&source),
            &[],
            &[decision],
            &[],
            &[],
            &HashMap::from([(root_id, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing LoopVisit")
    ));
}

#[test]
fn route_decision_lineage_refuses_an_activation_with_a_missing_incoming_edge() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let missing_edge = RecordId::generate(RecordKind::EdgeObligation);
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        root,
        "review",
        &[missing_edge],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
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

    assert!(matches!(
        validate_route_decision_lineage(
            std::slice::from_ref(&source),
            &[],
            &[decision],
            &[],
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("claims missing EdgeObligation")
    ));
}

#[test]
fn route_decision_lineage_refuses_a_missing_fork_cohort_decision() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let missing_cohort = RecordId::generate(RecordKind::RouteDecision);
    let incoming = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        recovered.root_continuation_record(),
        EdgeObligationOrigin::RouteDecision {
            decision: missing_cohort,
        },
        Some(Name::new("parent").unwrap()),
        Name::new("review").unwrap(),
        None,
        Some(missing_cohort),
        Vec::new(),
    )
    .unwrap();
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        root,
        "review",
        &[incoming.id()],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
        &source,
        &fate,
        None,
        Some(missing_cohort),
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(
        validate_route_decision_lineage(
            std::slice::from_ref(&source),
            &[],
            &[decision],
            &[incoming],
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing fork-cohort decision")
    ));
}

#[test]
fn route_obligation_lineage_refuses_a_missing_source_decision() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let missing_decision = RecordId::generate(RecordKind::RouteDecision);
    let obligation = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        recovered.root_continuation_record(),
        EdgeObligationOrigin::RouteDecision {
            decision: missing_decision,
        },
        Some(Name::new("review").unwrap()),
        Name::new("next").unwrap(),
        None,
        None,
        Vec::new(),
    )
    .unwrap();

    assert!(matches!(
        validate_route_decision_lineage(
            &[],
            &[],
            &[],
            &[obligation],
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("references missing RouteDecision")
    ));
}

#[test]
fn join_lineage_refuses_a_missing_fork_decision() {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let closed_path = RecordId::generate(RecordKind::EdgeObligation);
    let blocked_path = RecordId::generate(RecordKind::EdgeObligation);
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &continuation,
        Name::new("join").unwrap(),
        RecordId::generate(RecordKind::RouteDecision),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                closed_path,
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: RecordId::generate(RecordKind::TerminalDisposition),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                blocked_path,
                Name::new("right").unwrap(),
                None,
                closed_path,
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![blocked_path],
        },
    )
    .unwrap();
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: &[],
        obligations: &[],
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(continuation.id(), continuation)]),
    )
    .expect_err("a join must name its durable fork route");

    assert!(
        error
            .to_string()
            .contains("references missing fork RouteDecision")
    );
}

#[test]
fn join_lineage_refuses_a_missing_fork_obligation() {
    let fixture = join_fork_fixture();
    let [_left_path, right_path] = fixture.paths;
    let missing_left_path = RecordId::generate(RecordKind::EdgeObligation);
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                missing_left_path,
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: RecordId::generate(RecordKind::TerminalDisposition),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                missing_left_path,
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let obligations = [right_path];
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &obligations,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("every required join branch must resolve its fork obligation");

    assert!(
        error
            .to_string()
            .contains("references missing fork EdgeObligation")
    );
}

#[test]
fn join_lineage_refuses_a_missing_join_obligation() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let missing_join_path = RecordId::generate(RecordKind::EdgeObligation);
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: RecordId::generate(RecordKind::TerminalDisposition),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                left_path.id(),
                Name::new("left").unwrap(),
                Some(missing_join_path),
                right_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![left_path.id()],
        },
    )
    .unwrap();
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &fixture.paths,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation)]),
    )
    .expect_err("every selected join edge must resolve to its admitted obligation");

    assert!(
        error
            .to_string()
            .contains("references missing join EdgeObligation")
    );
}

#[test]
fn join_lineage_refuses_a_missing_source_route_for_a_join_edge() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let missing_source_route = RecordId::generate(RecordKind::RouteDecision);
    let join_path = crate::EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: missing_source_route,
        },
        Some(Name::new("left").unwrap()),
        Name::new("join").unwrap(),
        None,
        Some(fixture.fork.id()),
        Vec::new(),
    )
    .unwrap();
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: RecordId::generate(RecordKind::TerminalDisposition),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                left_path.id(),
                Name::new("left").unwrap(),
                Some(join_path.id()),
                right_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![left_path.id()],
        },
    )
    .unwrap();
    let obligations = [left_path.clone(), right_path.clone(), join_path];
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &obligations,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation)]),
    )
    .expect_err("a join edge must be owned by its source RouteDecision");

    assert!(
        error
            .to_string()
            .contains("branch edge references missing RouteDecision")
    );
}

#[test]
fn join_lineage_refuses_a_missing_route_that_closed_a_branch() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let missing_closing_route = RecordId::generate(RecordKind::RouteDecision);
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                left_path.id(),
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::RouteDecision {
                    decision: missing_closing_route,
                },
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                left_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &fixture.paths,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation)]),
    )
    .expect_err("a closed branch must name its durable closing RouteDecision");

    assert!(
        error
            .to_string()
            .contains("references missing closing RouteDecision")
    );
}

#[test]
fn join_lineage_refuses_a_route_closure_without_its_activation() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let closing_route = no_match_route_decision(&fixture.continuation, "left");
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                left_path.id(),
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::RouteDecision {
                    decision: closing_route.id(),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                left_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let routes = [fixture.fork.clone(), closing_route];
    let records = JoinLineageRecords {
        activations: &[],
        route_decisions: &routes,
        obligations: &fixture.paths,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };

    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation)]),
    )
    .expect_err("a closing RouteDecision must retain its source Activation");

    assert!(
        error
            .to_string()
            .contains("closing RouteDecision lacks its Activation")
    );
}

#[test]
fn join_lineage_refuses_missing_terminal_closure_records() {
    let fixture = join_fork_fixture();
    let missing_disposition = RecordId::generate(RecordKind::TerminalDisposition);
    let disposition_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::TerminalDisposition {
            disposition: missing_disposition,
        },
    );
    let records = join_lineage_records(&fixture, &disposition_join, &[], &[], &[], &[], &[]);
    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a terminal closure must name its TerminalDisposition");
    assert!(
        error
            .to_string()
            .contains("references missing TerminalDisposition")
    );

    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        ActivationId::generate(),
        Disposition::ExecutionFailed,
    );
    let disposition_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::TerminalDisposition {
            disposition: disposition.id(),
        },
    );
    let records = join_lineage_records(
        &fixture,
        &disposition_join,
        &[],
        &[],
        &[],
        std::slice::from_ref(&disposition),
        &[],
    );
    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a terminal disposition must retain its source Activation");
    assert!(
        error
            .to_string()
            .contains("terminal branch lacks its Activation")
    );

    let missing_resolution = RecordId::generate(RecordKind::ActivationResolution);
    let resolution_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::ResolvedTerminal {
            resolution: missing_resolution,
        },
    );
    let records = join_lineage_records(&fixture, &resolution_join, &[], &[], &[], &[], &[]);
    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a resolved closure must name its ActivationResolution");
    assert!(
        error
            .to_string()
            .contains("references missing terminal ActivationResolution")
    );

    let resolution = activation_resolution_facts(
        RecordId::generate(RecordKind::ActivationResolution),
        ActivationId::generate(),
        &fixture.continuation,
    );
    let resolution_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::ResolvedTerminal {
            resolution: resolution.id(),
        },
    );
    let records = join_lineage_records(
        &fixture,
        &resolution_join,
        &[],
        &[],
        std::slice::from_ref(&resolution),
        &[],
        &[],
    );
    let error = validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a terminal resolution must retain its source Activation");
    assert!(
        error
            .to_string()
            .contains("terminal resolution lacks its Activation")
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one fork and its foreign terminal evidence must be checked together to prevent cross-branch closure"
)]
fn join_lineage_refuses_terminal_closures_from_another_branch() {
    let fixture = join_fork_fixture();

    let closing_route = no_match_route_decision(&fixture.continuation, "other");
    let route_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::new(
            RecordKind::Activation,
            closing_route.source_activation().as_uuid(),
        )
        .unwrap(),
        fixture.continuation.id(),
        "other",
        &[],
    ))
    .unwrap();
    let route_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::RouteDecision {
            decision: closing_route.id(),
        },
    );
    let routes = [fixture.fork.clone(), closing_route];
    let route_records = JoinLineageRecords {
        activations: std::slice::from_ref(&route_source),
        route_decisions: &routes,
        obligations: &fixture.paths,
        joins: std::slice::from_ref(&route_join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &route_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("closing RouteDecision does not close the expected branch")
    ));

    let disposition_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "other",
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        disposition_source.activation_id(),
        Disposition::ExecutionFailed,
    );
    let disposition_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::TerminalDisposition {
            disposition: disposition.id(),
        },
    );
    let disposition_records = join_lineage_records(
        &fixture,
        &disposition_join,
        std::slice::from_ref(&disposition_source),
        &[],
        &[],
        std::slice::from_ref(&disposition),
        &[],
    );
    assert!(matches!(
        validate_join_decision_lineage(
            &disposition_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("terminal disposition does not close the expected branch")
    ));

    let resolution_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "other",
        &[],
    ))
    .unwrap();
    let resolution = activation_resolution_facts(
        RecordId::generate(RecordKind::ActivationResolution),
        resolution_source.activation_id(),
        &fixture.continuation,
    );
    let resolution_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::ResolvedTerminal {
            resolution: resolution.id(),
        },
    );
    let resolution_records = join_lineage_records(
        &fixture,
        &resolution_join,
        std::slice::from_ref(&resolution_source),
        &[],
        std::slice::from_ref(&resolution),
        &[],
        &[],
    );
    assert!(matches!(
        validate_join_decision_lineage(
            &resolution_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("terminal resolution does not close the expected branch")
    ));

    let wrong_visit_source = loop_scoped_activation(
        fixture.continuation.id(),
        "left",
        RecordId::generate(RecordKind::LoopVisit),
    );
    let wrong_visit_resolution = activation_resolution_facts(
        RecordId::generate(RecordKind::ActivationResolution),
        wrong_visit_source.activation_id(),
        &fixture.continuation,
    );
    let wrong_visit_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::ResolvedTerminal {
            resolution: wrong_visit_resolution.id(),
        },
    );
    let wrong_visit_records = join_lineage_records(
        &fixture,
        &wrong_visit_join,
        std::slice::from_ref(&wrong_visit_source),
        &[],
        std::slice::from_ref(&wrong_visit_resolution),
        &[],
        &[],
    );
    assert!(matches!(
        validate_join_decision_lineage(
            &wrong_visit_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("terminal resolution does not close the expected branch")
    ));

    let matching_resolution_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    let matching_resolution = activation_resolution_facts(
        RecordId::generate(RecordKind::ActivationResolution),
        matching_resolution_source.activation_id(),
        &fixture.continuation,
    );
    let matching_join_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[],
    ))
    .unwrap();
    let matching_activations = [matching_resolution_source, matching_join_activation];
    let matching_resolution_join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::ResolvedTerminal {
            resolution: matching_resolution.id(),
        },
    );
    let matching_resolution_records = join_lineage_records(
        &fixture,
        &matching_resolution_join,
        &matching_activations,
        &[],
        std::slice::from_ref(&matching_resolution),
        &[],
        &[],
    );
    validate_join_decision_lineage(
        &matching_resolution_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect("a matching terminal resolution closes the expected branch");
}

#[test]
fn terminal_join_source_must_match_both_summon_and_visit() {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let expected_summon = Name::new("left").unwrap();
    let unscoped = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    assert!(terminal_join_source_matches(
        &unscoped,
        &expected_summon,
        None
    ));

    let other_visit = loop_scoped_activation(
        continuation.id(),
        "left",
        RecordId::generate(RecordKind::LoopVisit),
    );
    assert!(!terminal_join_source_matches(
        &other_visit,
        &expected_summon,
        None
    ));
    assert!(!terminal_join_source_matches(
        &unscoped,
        &Name::new("right").unwrap(),
        None
    ));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the complete admitted fork, boundary fate and consumer Activation form one regression scenario"
)]
fn eligible_join_lineage_checks_boundary_fate_and_activation_admission() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let join_name = Name::new("join").unwrap();
    let mut activations = Vec::new();
    let mut routes = vec![fixture.fork.clone()];
    let mut obligations = fixture.paths.to_vec();
    let mut captures = Vec::new();
    let mut resolutions = Vec::new();
    let mut required_branches = Vec::new();

    for (path, source_name) in [(left_path, "left"), (right_path, "right")] {
        let source = ActivationRecord::decode(&activation_origin_body(
            RecordId::generate(RecordKind::Activation),
            fixture.continuation.id(),
            source_name,
            &[path.id()],
        ))
        .unwrap();
        let (fate, capture, resolution) = if source_name == "left" {
            let capture = boundary_capture(&fixture.continuation, &source);
            (
                crate::ActivationFate::Capture {
                    activation: source.activation_id(),
                    record: Box::new(capture.clone()),
                },
                Some(capture),
                None,
            )
        } else {
            let continuation_id = giwri_domain::ExecutionContinuationId::from_uuid(
                fixture.continuation.id().as_uuid(),
            )
            .unwrap();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                source.activation_id(),
                crate::Basis::Waking(WakingId::generate()),
                Vec::new(),
            )
            .in_continuation(continuation_id);
            let facts =
                crate::ActivationResolutionFacts::decode(&resolution.to_canonical_bytes()).unwrap();
            (
                crate::ActivationFate::Resolved(resolution),
                None,
                Some(facts),
            )
        };
        let targets = vec![join_name.clone()];
        let route = RouteDecisionRecord::new_in_continuation(
            RecordId::generate(RecordKind::RouteDecision),
            fixture.continuation.id(),
            &source,
            &fate,
            None,
            Some(fixture.fork.id()),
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
        let join_edge = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &fixture.continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: route.id(),
            },
            Some(Name::new(source_name).unwrap()),
            join_name.clone(),
            None,
            Some(fixture.fork.id()),
            Vec::new(),
        )
        .unwrap();
        required_branches.push(crate::JoinRequiredBranch::satisfied(
            path.id(),
            Name::new(source_name).unwrap(),
            join_edge.id(),
            fate.id(),
        ));
        activations.push(source);
        routes.push(route);
        obligations.push(join_edge);
        captures.extend(capture);
        resolutions.extend(resolution);
    }

    let missing_join_activation = ActivationId::generate();
    let join_obligations: Vec<_> = required_branches
        .iter()
        .filter_map(crate::JoinRequiredBranch::join_obligation)
        .collect();
    let valid_required_branches = required_branches.clone();
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        join_name.clone(),
        fixture.fork.id(),
        None,
        required_branches,
        crate::JoinDecisionOutcome::Eligible {
            activation: missing_join_activation,
        },
    )
    .unwrap();
    {
        let records = JoinLineageRecords {
            activations: &activations,
            route_decisions: &routes,
            obligations: &obligations,
            joins: std::slice::from_ref(&join),
            occurrences: &[],
            resolutions: &resolutions,
            dispositions: &[],
            captures: &captures,
        };

        let error = validate_join_decision_lineage(
            &records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        )
        .expect_err("an eligible JoinDecision must name its admitted Activation");

        assert!(error.to_string().contains("eligible JoinDecision"));
        assert!(error.to_string().contains("references missing Activation"));
    }

    let mut join_obligations = join_obligations;
    join_obligations.sort_by_key(ToString::to_string);
    let joined_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &join_obligations,
    ))
    .unwrap();
    let joined_activation_id = joined_activation.activation_id();
    let valid_join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        join_name,
        fixture.fork.id(),
        None,
        valid_required_branches,
        crate::JoinDecisionOutcome::Eligible {
            activation: joined_activation.activation_id(),
        },
    )
    .unwrap();
    activations.push(joined_activation);
    let wrong_join_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "not_join",
        &join_obligations,
    ))
    .unwrap();
    let wrong_join_activation_id = wrong_join_activation.activation_id();
    let wrong_activation_join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        valid_join.required_branches().to_vec(),
        crate::JoinDecisionOutcome::Eligible {
            activation: wrong_join_activation_id,
        },
    )
    .unwrap();
    let wrong_activation_set = [activations.clone(), vec![wrong_join_activation]].concat();
    let wrong_activation_records = JoinLineageRecords {
        activations: &wrong_activation_set,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&wrong_activation_join),
        occurrences: &[],
        resolutions: &resolutions,
        dispositions: &[],
        captures: &captures,
    };
    let error = validate_join_decision_lineage(
        &wrong_activation_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("an eligible join must admit an Activation at the join Summon");
    assert!(
        error
            .to_string()
            .contains("does not authorize its exact Activation")
    );

    let records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&valid_join),
        occurrences: &[],
        resolutions: &resolutions,
        dispositions: &[],
        captures: &captures,
    };

    validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect("the eligible join retains both terminal fates and its exact Activation");

    let mut workflow_capture_body: serde_json::Value =
        serde_json::from_slice(&captures[0].to_canonical_bytes().unwrap()).unwrap();
    let invocation = workflow_capture_body["authority"]["invocation"]
        .as_object_mut()
        .unwrap();
    invocation.remove("continuation");
    invocation.insert("cause".to_owned(), serde_json::json!("workflow"));
    invocation.insert(
        "graph_instance".to_owned(),
        serde_json::json!(giwri_domain::GraphInstanceId::generate().to_string()),
    );
    invocation.insert(
        "waking".to_owned(),
        serde_json::json!(WakingId::generate().to_string()),
    );
    let workflow_capture =
        CaptureRecord::decode(&serde_json::to_vec(&workflow_capture_body).unwrap())
            .expect("workflow authority is a valid Capture envelope");
    let workflow_captures = [workflow_capture];
    let workflow_records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&valid_join),
        occurrences: &[],
        resolutions: &resolutions,
        dispositions: &[],
        captures: &workflow_captures,
    };
    let error = validate_join_decision_lineage(
        &workflow_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("only a boundary Capture can close a satisfied Activation fate");
    assert!(error.to_string().contains("belongs to another Activation"));

    let wrong_fate_branches = valid_join
        .required_branches()
        .iter()
        .map(|branch| {
            if branch.expected_source().as_str() == "left" {
                crate::JoinRequiredBranch::satisfied(
                    branch.fork_obligation(),
                    branch.expected_source().clone(),
                    branch.join_obligation().unwrap(),
                    RecordId::generate(RecordKind::ActivationResolution),
                )
            } else {
                branch.clone()
            }
        })
        .collect();
    let wrong_fate_join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        wrong_fate_branches,
        crate::JoinDecisionOutcome::Eligible {
            activation: joined_activation_id,
        },
    )
    .unwrap();
    let wrong_fate_records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&wrong_fate_join),
        occurrences: &[],
        resolutions: &resolutions,
        dispositions: &[],
        captures: &captures,
    };
    let error = validate_join_decision_lineage(
        &wrong_fate_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("the satisfied fate must match its source RouteDecision");
    assert!(error.to_string().contains("satisfied branch fate differs"));

    let right_route = routes
        .iter()
        .find(|route| route.route_site().as_str() == "right")
        .unwrap();
    let wrong_resolution = activation_resolution_facts(
        right_route.terminal_fate(),
        activations[0].activation_id(),
        &fixture.continuation,
    );
    let wrong_resolutions = [wrong_resolution];
    let wrong_activation_records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&valid_join),
        occurrences: &[],
        resolutions: &wrong_resolutions,
        dispositions: &[],
        captures: &captures,
    };
    let error = validate_join_decision_lineage(
        &wrong_activation_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("the terminal fate must resolve the source Activation");
    assert!(error.to_string().contains("belongs to another Activation"));
}

#[test]
fn skipped_join_lineage_reconstructs_exactly_one_unclaimed_join_activation() {
    let fixture = join_fork_fixture();
    let [left_path, _right_path] = &fixture.paths;
    let left = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        left.activation_id(),
        Disposition::ExecutionFailed,
    );
    let join = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::TerminalDisposition {
            disposition: disposition.id(),
        },
    );
    let join_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[],
    ))
    .unwrap();
    let activations = [left, join_activation];
    let records = join_lineage_records(
        &fixture,
        &join,
        &activations,
        &[],
        &[],
        std::slice::from_ref(&disposition),
        &[],
    );

    validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect("a skipped join must identify its unique unclaimed Activation");

    let duplicate_join_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[],
    ))
    .unwrap();
    let duplicate_activations = [activations.to_vec(), vec![duplicate_join_activation]].concat();
    let duplicate_records = join_lineage_records(
        &fixture,
        &join,
        &duplicate_activations,
        &[],
        &[],
        std::slice::from_ref(&disposition),
        &[],
    );
    let error = validate_join_decision_lineage(
        &duplicate_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a skipped join must not ambiguously identify multiple Activations");
    assert!(
        error
            .to_string()
            .contains("does not identify exactly one skipped Activation")
    );

    assert!(
        join.required_branches()
            .iter()
            .any(|branch| branch.fork_obligation() == left_path.id())
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the complete blocked-join lineage and exact terminal occurrences are one adversarial regression fixture"
)]
fn skipped_join_lineage_checks_exact_blocked_terminal_occurrences() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let left = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "left",
        &[left_path.id()],
    ))
    .unwrap();
    let left_disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        left.activation_id(),
        Disposition::ExecutionFailed,
    );
    let right = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "right",
        &[right_path.id()],
    ))
    .unwrap();
    let right_disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        right.activation_id(),
        Disposition::Resolved,
    );
    let join_name = Name::new("join").unwrap();
    let targets = vec![join_name.clone()];
    let right_route = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        fixture.continuation.id(),
        &right,
        &crate::ActivationFate::Terminal(right_disposition.clone()),
        None,
        Some(fixture.fork.id()),
        None,
        vec![EvaluatedRouteFact::Disposition {
            fate: right_disposition.id(),
        }],
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets: targets.clone(),
        },
        targets.clone(),
        targets,
    )
    .unwrap();
    let join_edge = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: right_route.id(),
        },
        Some(Name::new("right").unwrap()),
        join_name.clone(),
        None,
        Some(fixture.fork.id()),
        Vec::new(),
    )
    .unwrap();
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        join_name,
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                left_path.id(),
                Name::new("left").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: left_disposition.id(),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                Some(join_edge.id()),
                left_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let joined = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[join_edge.id()],
    ))
    .unwrap();
    let blocked = TerminalOccurrenceRecord::new(
        RecordId::generate(RecordKind::TerminalOccurrence),
        &fixture.continuation,
        crate::TerminalOccurrencePath::Obligation {
            obligation: join_edge.id(),
        },
        crate::TerminalOccurrenceCause::BlockedJoin {
            decision: join.id(),
            blocked_path: join_edge.id(),
        },
        None,
        Some(fixture.fork.id()),
        crate::TerminalOccurrenceCategory::Blocked,
    )
    .unwrap();
    let unrelated = TerminalOccurrenceRecord::new(
        RecordId::generate(RecordKind::TerminalOccurrence),
        &fixture.continuation,
        crate::TerminalOccurrencePath::Joined {
            decision: RecordId::generate(RecordKind::JoinDecision),
        },
        crate::TerminalOccurrenceCause::FailedActivation {
            activation: RecordId::generate(RecordKind::Activation),
            disposition: RecordId::generate(RecordKind::TerminalDisposition),
        },
        None,
        None,
        crate::TerminalOccurrenceCategory::Failure,
    )
    .unwrap();
    let mut obligations = fixture.paths.to_vec();
    obligations.push(join_edge);
    let activations = [left, right, joined];
    let routes = [fixture.fork.clone(), right_route];
    let dispositions = [left_disposition, right_disposition];
    let unrelated_blocked_path = RecordId::generate(RecordKind::EdgeObligation);
    let unrelated_blocked = TerminalOccurrenceRecord::new(
        RecordId::generate(RecordKind::TerminalOccurrence),
        &fixture.continuation,
        crate::TerminalOccurrencePath::Obligation {
            obligation: unrelated_blocked_path,
        },
        crate::TerminalOccurrenceCause::BlockedJoin {
            decision: RecordId::generate(RecordKind::JoinDecision),
            blocked_path: unrelated_blocked_path,
        },
        None,
        Some(fixture.fork.id()),
        crate::TerminalOccurrenceCategory::Blocked,
    )
    .unwrap();
    let occurrences = [unrelated, unrelated_blocked, blocked.clone()];
    let records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&join),
        occurrences: &occurrences,
        resolutions: &[],
        dispositions: &dispositions,
        captures: &[],
    };
    validate_join_decision_lineage(
        &records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect("the skipped join records the exact blocked edge occurrence");

    let other_continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        fixture.continuation.graph_instance(),
    )
    .unwrap();
    let wrong_continuation = TerminalOccurrenceRecord::new(
        RecordId::generate(RecordKind::TerminalOccurrence),
        &other_continuation,
        crate::TerminalOccurrencePath::Obligation {
            obligation: blocked.path().token(),
        },
        crate::TerminalOccurrenceCause::BlockedJoin {
            decision: join.id(),
            blocked_path: blocked.path().token(),
        },
        None,
        Some(fixture.fork.id()),
        crate::TerminalOccurrenceCategory::Blocked,
    )
    .unwrap();
    let invalid_occurrences = [wrong_continuation];
    let invalid_records = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&join),
        occurrences: &invalid_occurrences,
        resolutions: &[],
        dispositions: &dispositions,
        captures: &[],
    };
    let error = validate_join_decision_lineage(
        &invalid_records,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a blocked occurrence from another continuation is not join evidence");
    assert!(
        error
            .to_string()
            .contains("inconsistent blocked terminal occurrence")
    );

    let no_occurrences = JoinLineageRecords {
        activations: &activations,
        route_decisions: &routes,
        obligations: &obligations,
        joins: std::slice::from_ref(&join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &dispositions,
        captures: &[],
    };
    let error = validate_join_decision_lineage(
        &no_occurrences,
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("every blocked join edge must have its matching terminal occurrence");
    assert!(
        error
            .to_string()
            .contains("lacks its exact blocked terminal occurrences")
    );
}

#[test]
fn route_decision_lineage_rejects_mixed_incoming_fork_cohorts() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let first_cohort = RecordId::generate(RecordKind::RouteDecision);
    let second_cohort = RecordId::generate(RecordKind::RouteDecision);
    let incoming = [first_cohort, second_cohort].map(|cohort| {
        EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            recovered.root_continuation_record(),
            EdgeObligationOrigin::RouteDecision { decision: cohort },
            Some(Name::new("parent").unwrap()),
            Name::new("review").unwrap(),
            None,
            Some(cohort),
            Vec::new(),
        )
        .unwrap()
    });
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        root,
        "review",
        &[incoming[0].id(), incoming[1].id()],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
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

    assert!(matches!(
        validate_route_decision_lineage(
            std::slice::from_ref(&source),
            &[],
            &[decision],
            &incoming,
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("combines obligations from different cohorts")
    ));
}

#[test]
fn route_decision_lineage_rejects_a_nonfork_cohort() {
    let fixture = join_fork_fixture();
    let nonfork_cohort = no_match_route_decision(&fixture.continuation, "fork");
    let incoming = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: nonfork_cohort.id(),
        },
        Some(Name::new("fork").unwrap()),
        Name::new("review").unwrap(),
        None,
        Some(nonfork_cohort.id()),
        Vec::new(),
    )
    .unwrap();
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "review",
        &[incoming.id()],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let carrying = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        fixture.continuation.id(),
        &source,
        &fate,
        None,
        Some(nonfork_cohort.id()),
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let error = validate_route_source_cohort(
        &carrying,
        &source,
        &HashMap::from([(incoming.id(), &incoming)]),
        &HashMap::from([(nonfork_cohort.id(), &nonfork_cohort)]),
        &[],
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect_err("a carried cohort must name a real fork RouteDecision");
    assert!(error.to_string().contains("does not authorize this visit"));
}

#[test]
fn route_decision_lineage_drops_the_fork_cohort_after_a_join() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let fork_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::new(
            RecordKind::Activation,
            fixture.fork.source_activation().as_uuid(),
        )
        .unwrap(),
        fixture.continuation.id(),
        "fork",
        &[],
    ))
    .unwrap();
    let joined_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "left",
        &[left_path.id()],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        joined_source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition.clone());
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        fixture.continuation.id(),
        &joined_source,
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
    let join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::satisfied(
                left_path.id(),
                Name::new("left").unwrap(),
                RecordId::generate(RecordKind::EdgeObligation),
                RecordId::generate(RecordKind::ActivationResolution),
            ),
            crate::JoinRequiredBranch::satisfied(
                right_path.id(),
                Name::new("right").unwrap(),
                RecordId::generate(RecordKind::EdgeObligation),
                RecordId::generate(RecordKind::ActivationResolution),
            ),
        ],
        crate::JoinDecisionOutcome::Eligible {
            activation: joined_source.activation_id(),
        },
    )
    .unwrap();
    let activations = [fork_source, joined_source];
    let decisions = [fixture.fork.clone(), decision];

    validate_route_decision_lineage(
        &activations,
        &[],
        &decisions,
        &fixture.paths,
        std::slice::from_ref(&join),
        &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
    )
    .expect("a joined Activation starts a fresh route lineage outside the old cohort");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one route admission fixture exercises all three independently corruptible history coordinates"
)]
fn route_lineage_refuses_source_visit_and_cohort_scope_drift() {
    let fixture = BranchFixture::new();
    let (graph_id, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        root,
        "review",
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        root,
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
    let conflicting_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::new(RecordKind::Activation, source.activation_id().as_uuid()).unwrap(),
        root,
        "different_site",
        &[],
    ))
    .unwrap();
    assert!(matches!(
        validate_route_decision_lineage(
            &[conflicting_source],
            &[],
            &[decision],
            &[],
            &[],
            &HashMap::from([(root, recovered.root_continuation_record().clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("does not follow its source Activation")
    ));

    let unrelated_root = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph_id,
    )
    .unwrap();
    let child = ExecutionContinuationRecord::child(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph_id,
        root,
        Vec::new(),
    )
    .unwrap();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        &unrelated_root,
        Name::new("review").unwrap(),
        2,
        Vec::new(),
    )
    .unwrap();
    let scoped_source = loop_scoped_activation(root, "review", visit.id());
    let scoped_disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        scoped_source.activation_id(),
        Disposition::Resolved,
    );
    let scoped_fate = crate::ActivationFate::Terminal(scoped_disposition);
    let scoped_decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        child.id(),
        &scoped_source,
        &scoped_fate,
        Some(&visit),
        None,
        None,
        vec![EvaluatedRouteFact::Disposition {
            fate: scoped_fate.id(),
        }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert!(matches!(
        validate_route_decision_lineage(
            &[scoped_source],
            &[visit],
            &[scoped_decision],
            &[],
            &[],
            &HashMap::from([
                (root, recovered.root_continuation_record().clone()),
                (child.id(), child),
                (unrelated_root.id(), unrelated_root),
            ]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("outside LoopVisit")
    ));

    let join_fixture = join_fork_fixture();
    let cohort = join_fixture.fork.id();
    let cohort_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        join_fixture.continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    let cohort_disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        cohort_source.activation_id(),
        Disposition::Resolved,
    );
    let cohort_fate = crate::ActivationFate::Terminal(cohort_disposition);
    let carrying_unfounded_cohort = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        join_fixture.continuation.id(),
        &cohort_source,
        &cohort_fate,
        None,
        Some(cohort),
        None,
        vec![EvaluatedRouteFact::Disposition {
            fate: cohort_fate.id(),
        }],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    assert!(
        validate_route_source_cohort(
            &carrying_unfounded_cohort,
            &cohort_source,
            &HashMap::new(),
            &HashMap::new(),
            &[],
            &HashMap::from([(
                join_fixture.continuation.id(),
                join_fixture.continuation.clone()
            )]),
        )
        .is_err()
    );

    let initial = initial_obligation(&join_fixture.continuation, "left");
    validate_route_obligation_cohort(&initial, &HashMap::new())
        .expect("initial-entry obligations do not participate in route cohorts");

    let invalid_obligation = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &join_fixture.continuation,
        EdgeObligationOrigin::RouteDecision { decision: cohort },
        Some(Name::new("wrong_source").unwrap()),
        Name::new("left").unwrap(),
        None,
        Some(cohort),
        Vec::new(),
    )
    .unwrap();
    assert!(
        validate_route_obligation_cohort(
            &invalid_obligation,
            &HashMap::from([(cohort, &join_fixture.fork)]),
        )
        .is_err()
    );
}

#[test]
fn route_lineage_refuses_duplicate_edge_obligations_for_one_target() {
    let fixture = join_fork_fixture();
    let first = &fixture.paths[0];
    let duplicate = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: fixture.fork.id(),
        },
        Some(Name::new("fork").unwrap()),
        first.target().clone(),
        None,
        Some(fixture.fork.id()),
        Vec::new(),
    )
    .unwrap();
    let obligations = [fixture.paths.to_vec(), vec![duplicate]].concat();

    let error = validate_unique_route_obligation_targets(&obligations)
        .expect_err("one decision cannot create two obligations for one target");
    assert!(error.to_string().contains("competing EdgeObligations"));

    let initial_values = RecordId::generate(RecordKind::InvocationValues);
    let initial = initial_obligation(&fixture.continuation, "entry");
    let initial_duplicate = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::InitialEntry {
            invocation_values: initial_values,
        },
        None,
        initial.target().clone(),
        None,
        None,
        Vec::new(),
    )
    .unwrap();
    validate_unique_route_obligation_targets(&[initial, initial_duplicate])
        .expect("initial entries do not have a route decision target key");
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "a common adversarial join lineage fixture exercises duplicate keys, wrong forks and invalid entry edges"
)]
fn join_lineage_refuses_duplicate_keys_wrong_forks_and_entry_join_edges() {
    let fixture = join_fork_fixture();
    let [left_path, right_path] = &fixture.paths;
    let left = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        left.activation_id(),
        Disposition::ExecutionFailed,
    );
    let valid_skipped = skipped_join_with_left_closure(
        &fixture,
        crate::JoinPathClosure::TerminalDisposition {
            disposition: disposition.id(),
        },
    );
    let joined = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[],
    ))
    .unwrap();
    let activations = [left, joined];
    let duplicate_joins = [valid_skipped.clone(), valid_skipped.clone()];
    let duplicate_records = JoinLineageRecords {
        activations: &activations,
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &fixture.paths,
        joins: &duplicate_joins,
        occurrences: &[],
        resolutions: &[],
        dispositions: std::slice::from_ref(&disposition),
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &duplicate_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("same causal join key")
    ));

    let bad_fork = no_match_route_decision(&fixture.continuation, "fork");
    let wrong_fork_join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        bad_fork.id(),
        None,
        valid_skipped.required_branches().to_vec(),
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let wrong_fork_records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&bad_fork),
        obligations: &[],
        joins: std::slice::from_ref(&wrong_fork_join),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &wrong_fork_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("does not belong to its fork RouteDecision")
    ));

    let fork_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::new(
            RecordKind::Activation,
            fixture.fork.source_activation().as_uuid(),
        )
        .unwrap(),
        fixture.continuation.id(),
        "fork",
        &[],
    ))
    .unwrap();
    let fork_fate = TerminalDisposition::new(
        RecordId::new(
            RecordKind::TerminalDisposition,
            fixture.fork.terminal_fate().as_uuid(),
        )
        .unwrap(),
        fork_source.activation_id(),
        Disposition::Resolved,
    );
    let fork_targets = vec![Name::new("left").unwrap(), Name::new("right").unwrap()];
    let alternate_fork = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        fixture.continuation.id(),
        &fork_source,
        &crate::ActivationFate::Terminal(fork_fate.clone()),
        None,
        None,
        None,
        vec![EvaluatedRouteFact::Disposition {
            fate: fork_fate.id(),
        }],
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets: fork_targets.clone(),
        },
        fork_targets.clone(),
        fork_targets,
    )
    .unwrap();
    let wrong_fork_path = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: fixture.fork.id(),
        },
        Some(Name::new("fork").unwrap()),
        Name::new("join").unwrap(),
        None,
        Some(alternate_fork.id()),
        Vec::new(),
    )
    .unwrap();
    let direct_wrong_fork_join = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        alternate_fork.id(),
        None,
        vec![crate::JoinRequiredBranch::closed(
            wrong_fork_path.id(),
            Name::new("fork").unwrap(),
            Some(wrong_fork_path.id()),
            crate::JoinPathClosure::TerminalDisposition {
                disposition: fork_fate.id(),
            },
        )],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: Vec::new(),
        },
    )
    .unwrap();
    let direct_wrong_fork_records = JoinLineageRecords {
        activations: std::slice::from_ref(&fork_source),
        route_decisions: &[fixture.fork.clone(), alternate_fork],
        obligations: std::slice::from_ref(&wrong_fork_path),
        joins: std::slice::from_ref(&direct_wrong_fork_join),
        occurrences: &[],
        resolutions: &[],
        dispositions: std::slice::from_ref(&fork_fate),
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &direct_wrong_fork_records,
            &HashMap::from([(fixture.continuation.id(), fixture.continuation.clone())]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("is not one of its fork's admitted paths")
    ));

    let initial_edge = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::InitialEntry {
            invocation_values: RecordId::generate(RecordKind::InvocationValues),
        },
        None,
        Name::new("join").unwrap(),
        None,
        None,
        Vec::new(),
    )
    .unwrap();
    let invalid_join_edge = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: RecordId::generate(RecordKind::TerminalDisposition),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                left_path.id(),
                Name::new("left").unwrap(),
                Some(initial_edge.id()),
                right_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![left_path.id()],
        },
    )
    .unwrap();
    let mut obligations = fixture.paths.to_vec();
    obligations.push(initial_edge);
    let invalid_edge_records = JoinLineageRecords {
        activations: &[],
        route_decisions: std::slice::from_ref(&fixture.fork),
        obligations: &obligations,
        joins: std::slice::from_ref(&invalid_join_edge),
        occurrences: &[],
        resolutions: &[],
        dispositions: &[],
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &invalid_edge_records,
            &HashMap::from([(
                fixture.continuation.id(),
                fixture.continuation.clone()
            )]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail }) if detail.contains("unexpectedly comes from an initial entry")
    ));

    let bad_source_route = no_match_route_decision(&fixture.continuation, "left");
    let left_source = ActivationRecord::decode(&activation_origin_body(
        RecordId::new(
            RecordKind::Activation,
            bad_source_route.source_activation().as_uuid(),
        )
        .unwrap(),
        fixture.continuation.id(),
        "left",
        &[],
    ))
    .unwrap();
    let bad_source_fate = TerminalDisposition::new(
        RecordId::new(
            RecordKind::TerminalDisposition,
            bad_source_route.terminal_fate().as_uuid(),
        )
        .unwrap(),
        left_source.activation_id(),
        Disposition::Resolved,
    );
    let bad_join_edge = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &fixture.continuation,
        EdgeObligationOrigin::RouteDecision {
            decision: bad_source_route.id(),
        },
        Some(Name::new("left").unwrap()),
        Name::new("join").unwrap(),
        None,
        Some(fixture.fork.id()),
        Vec::new(),
    )
    .unwrap();
    let skipped_join_activation = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        fixture.continuation.id(),
        "join",
        &[],
    ))
    .unwrap();
    let join_with_bad_source = crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                left_path.id(),
                Name::new("left").unwrap(),
                Some(bad_join_edge.id()),
                crate::JoinPathClosure::TerminalDisposition {
                    disposition: bad_source_fate.id(),
                },
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                left_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap();
    let mut obligations = fixture.paths.to_vec();
    obligations.push(bad_join_edge);
    let bad_source_records = JoinLineageRecords {
        activations: &[left_source, skipped_join_activation],
        route_decisions: &[fixture.fork.clone(), bad_source_route],
        obligations: &obligations,
        joins: std::slice::from_ref(&join_with_bad_source),
        occurrences: &[],
        resolutions: &[],
        dispositions: std::slice::from_ref(&bad_source_fate),
        captures: &[],
    };
    assert!(matches!(
        validate_join_decision_lineage(
            &bad_source_records,
            &HashMap::from([(
                fixture.continuation.id(),
                fixture.continuation.clone()
            )]),
        ),
        Err(RecoveryFailure::InvalidBranch { detail })
            if detail.contains("branch edge does not reach its join")
    ));
}

struct JoinForkFixture {
    continuation: ExecutionContinuationRecord,
    fork: RouteDecisionRecord,
    paths: [crate::EdgeObligationRecord; 2],
}

fn join_fork_fixture() -> JoinForkFixture {
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        RecordId::generate(RecordKind::GraphInstance),
    )
    .unwrap();
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        continuation.id(),
        "fork",
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    let targets = vec![Name::new("left").unwrap(), Name::new("right").unwrap()];
    let fork = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        continuation.id(),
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
    let paths = ["left", "right"].map(|target| {
        crate::EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::RouteDecision {
                decision: fork.id(),
            },
            Some(Name::new("fork").unwrap()),
            Name::new(target).unwrap(),
            None,
            Some(fork.id()),
            Vec::new(),
        )
        .unwrap()
    });

    JoinForkFixture {
        continuation,
        fork,
        paths,
    }
}

fn no_match_route_decision(
    continuation: &ExecutionContinuationRecord,
    route_site: &str,
) -> RouteDecisionRecord {
    let source = ActivationRecord::decode(&activation_origin_body(
        RecordId::generate(RecordKind::Activation),
        continuation.id(),
        route_site,
        &[],
    ))
    .unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::Resolved,
    );
    let fate = crate::ActivationFate::Terminal(disposition);
    RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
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
    .unwrap()
}

fn skipped_join_with_left_closure(
    fixture: &JoinForkFixture,
    closure: crate::JoinPathClosure,
) -> crate::JoinDecisionRecord {
    let [left_path, right_path] = &fixture.paths;
    crate::JoinDecisionRecord::new(
        RecordId::generate(RecordKind::JoinDecision),
        &fixture.continuation,
        Name::new("join").unwrap(),
        fixture.fork.id(),
        None,
        vec![
            crate::JoinRequiredBranch::closed(
                left_path.id(),
                Name::new("left").unwrap(),
                None,
                closure,
            ),
            crate::JoinRequiredBranch::blocked(
                right_path.id(),
                Name::new("right").unwrap(),
                None,
                left_path.id(),
            ),
        ],
        crate::JoinDecisionOutcome::Skipped {
            blocked_paths: vec![right_path.id()],
        },
    )
    .unwrap()
}

fn join_lineage_records<'a>(
    fixture: &'a JoinForkFixture,
    join: &'a crate::JoinDecisionRecord,
    activations: &'a [ActivationRecord],
    routes: &'a [RouteDecisionRecord],
    resolutions: &'a [crate::ActivationResolutionFacts],
    dispositions: &'a [TerminalDisposition],
    captures: &'a [CaptureRecord],
) -> JoinLineageRecords<'a> {
    let route_decisions = if routes.is_empty() {
        std::slice::from_ref(&fixture.fork)
    } else {
        routes
    };
    JoinLineageRecords {
        activations,
        route_decisions,
        obligations: &fixture.paths,
        joins: std::slice::from_ref(join),
        occurrences: &[],
        resolutions,
        dispositions,
        captures,
    }
}

fn activation_resolution_facts(
    id: RecordId,
    activation: ActivationId,
    continuation: &ExecutionContinuationRecord,
) -> crate::ActivationResolutionFacts {
    let continuation_id =
        giwri_domain::ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
    let resolution = ActivationResolution::new(
        id,
        activation,
        crate::Basis::Waking(WakingId::generate()),
        Vec::new(),
    )
    .in_continuation(continuation_id);
    crate::ActivationResolutionFacts::decode(&resolution.to_canonical_bytes()).unwrap()
}

fn boundary_capture(
    continuation: &ExecutionContinuationRecord,
    activation: &ActivationRecord,
) -> CaptureRecord {
    let project = giwri_grammar::ProjectConfig::parse(
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
    )
    .unwrap();
    let source = crate::capture::SourceRootEvidence::new(
        "/fixture",
        &project,
        &giwri_grammar::ReservedPaths::from(&project),
    );
    let continuation =
        giwri_domain::ExecutionContinuationId::from_uuid(continuation.id().as_uuid()).unwrap();
    CaptureRecord::new(
        CaptureObservationId::generate(),
        ContentDigest::compute(DigestDomain::Tree, b"join boundary capture"),
        source,
        None,
        giwri_domain::AuthorityContext::new(
            ObservationTimestamp::new(1, ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::Boundary {
                continuation,
                activation: activation.activation_id(),
            },
            fixture_project(),
        ),
    )
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this conformance case admits and recovers a complete resumed loop lineage with typed carry evidence"
)]
fn branch_recovery_preserves_loop_scope_and_carry_lineage_across_resume() {
    let fixture = BranchFixture::new();
    let (graph_id, root_id) = fixture.graph_and_root();
    let graph_admission = fixture
        .registry
        .enumerate(Some(RecordKind::GraphInstance))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == graph_id)
        .unwrap();
    let graph = crate::GraphInstanceRecord::decode(
        &fixture.content.load(&graph_admission.digest()).unwrap(),
    )
    .unwrap();
    let root_admission = fixture
        .registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == root_id)
        .unwrap();
    let root = ExecutionContinuationRecord::decode(
        &fixture.content.load(&root_admission.digest()).unwrap(),
    )
    .unwrap();
    let first = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &graph,
        &root,
        Name::new("review").unwrap(),
        4,
        vec![crate::LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            graph.admission_tree(),
            crate::LoopCarryOrigin::first(crate::LoopCarryValueOrigin::ProjectCapture {
                graph_instance: graph.id(),
                capture: graph.admission_capture(),
            }),
        )],
    )
    .unwrap();
    fixture.admit(
        first.id(),
        crate::LoopVisitRecord::DOMAIN,
        &first.to_canonical_bytes(),
    );

    let source_id = RecordId::generate(RecordKind::Activation);
    let source = crate::ActivationRecord::decode(&crate::record_encoding::body(vec![
        crate::record_encoding::member("id", CanonicalJson::string(source_id.to_string())),
        crate::record_encoding::member("continuation", CanonicalJson::string(root_id.to_string())),
        crate::record_encoding::member("summon", CanonicalJson::string("review")),
        crate::record_encoding::member(
            "origin",
            CanonicalJson::object_of_distinct_members(vec![
                crate::record_encoding::member("kind", CanonicalJson::string("entry")),
                crate::record_encoding::member("selected", CanonicalJson::boolean(true)),
                crate::record_encoding::member("selection", CanonicalJson::string("explicit")),
            ]),
        ),
        crate::record_encoding::member("visit", CanonicalJson::string(first.id().to_string())),
    ]))
    .unwrap();
    fixture.admit(
        source.id(),
        crate::ActivationRecord::DOMAIN,
        &source.to_canonical_bytes(),
    );
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        Disposition::ExecutionFailed,
    );
    fixture.admit(
        disposition.id(),
        TerminalDisposition::DOMAIN,
        &disposition.to_canonical_bytes(),
    );
    let child_id = fixture.child(
        graph_id,
        root_id,
        vec![first.id(), source.id(), disposition.id()],
    );
    let child_admission = fixture
        .registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap()
        .into_iter()
        .find(|record| record.id() == child_id)
        .unwrap();
    let child = ExecutionContinuationRecord::decode(
        &fixture.content.load(&child_admission.digest()).unwrap(),
    )
    .unwrap();
    let fate = crate::exec_records::ActivationFate::Terminal(disposition);
    let rule = RouteRule {
        when: RouteWhen::Otherwise,
        targets: std::collections::BTreeSet::from([Name::new("review").unwrap()]),
    };
    let identity = CanonicalRouteRuleIdentity::from_rule_identity(
        &normalized_route_rule_identity(&rule).unwrap(),
    )
    .unwrap();
    let decision = RouteDecisionRecord::new_in_continuation(
        RecordId::generate(RecordKind::RouteDecision),
        child_id,
        &source,
        &fate,
        Some(&first),
        None,
        None,
        vec![EvaluatedRouteFact::Disposition { fate: fate.id() }],
        RouteDecisionMatch::Fallback(identity),
        vec![Name::new("review").unwrap()],
        vec![Name::new("review").unwrap()],
    )
    .unwrap();
    let obligation = EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &child,
        EdgeObligationOrigin::RouteDecision {
            decision: decision.id(),
        },
        Some(Name::new("review").unwrap()),
        Name::new("review").unwrap(),
        Some(first.id()),
        None,
        vec![],
    )
    .unwrap();
    let next = crate::LoopVisitRecord::next_on_continuation(
        RecordId::generate(RecordKind::LoopVisit),
        &child,
        &first,
        decision.id(),
        vec![crate::LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            ContentDigest::compute(DigestDomain::JsonValue, b"reviewed plan"),
            crate::LoopCarryOrigin::next(crate::LoopCarryValueOrigin::ActivationResolution {
                resolution: RecordId::generate(RecordKind::ActivationResolution),
                slot: Name::new("plan").unwrap(),
                visit: first.id(),
            }),
        )],
    )
    .unwrap();
    let rival_prior = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &graph,
        &root,
        Name::new("review").unwrap(),
        4,
        vec![crate::LoopCarryValueReference::new(
            Name::new("plan").unwrap(),
            graph.admission_tree(),
            crate::LoopCarryOrigin::first(crate::LoopCarryValueOrigin::ProjectCapture {
                graph_instance: graph.id(),
                capture: graph.admission_capture(),
            }),
        )],
    )
    .unwrap();
    assert!(
        crate::record_route_admission_with_next_visit(
            &fixture.content,
            &fixture.registry,
            &decision,
            std::slice::from_ref(&obligation),
            Some((&rival_prior, &next)),
        )
        .is_err()
    );
    assert_eq!(
        fixture
            .registry
            .enumerate(Some(RecordKind::RouteDecision))
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        fixture
            .registry
            .enumerate(Some(RecordKind::EdgeObligation))
            .unwrap()
            .len(),
        0
    );
    crate::record_route_admission_with_next_visit(
        &fixture.content,
        &fixture.registry,
        &decision,
        std::slice::from_ref(&obligation),
        Some((&first, &next)),
    )
    .unwrap();

    let recovered = fixture.recover(child_id).unwrap();
    assert_eq!(recovered.loop_visits(), &[first.clone(), next.clone()]);
    assert_eq!(next.ordinal(), first.ordinal() + 1);
    assert_eq!(next.scope_continuation(), root_id);
    assert_eq!(next.continuation(), child_id);
    assert_eq!(next.previous().unwrap().visit(), first.id());
    assert!(matches!(
        next.carries()[0].origin().source(),
        crate::LoopCarryValueOrigin::ActivationResolution { slot, visit, .. }
            if slot.as_str() == "plan" && *visit == first.id()
    ));
}

#[test]
fn branch_recovery_refuses_undecodable_execution_segment_families() {
    let cases = [
        (RecordKind::InputConflict, DigestDomain::InputConflict),
        (RecordKind::ReuseDecision, DigestDomain::ReuseDecision),
        (
            RecordKind::ActivationResolution,
            DigestDomain::ActivationResolution,
        ),
        (
            RecordKind::TerminalDisposition,
            DigestDomain::TerminalDisposition,
        ),
        (RecordKind::WakingResult, DigestDomain::WakingResult),
        (
            RecordKind::RuntimeResolutionResult,
            DigestDomain::RuntimeResolutionResult,
        ),
        (RecordKind::Capture, DigestDomain::Capture),
        (RecordKind::PublishAttempt, DigestDomain::PublishAttempt),
        (RecordKind::BoundaryFailure, DigestDomain::BoundaryFailure),
        (RecordKind::StdioFragment, DigestDomain::StdioFragment),
    ];

    for (kind, domain) in cases {
        let fixture = BranchFixture::new();
        let (_, root) = fixture.graph_and_root();
        let malformed = RecordId::generate(kind);
        fixture.admit(malformed, domain, b"{}");

        let error = fixture
            .recover(root)
            .expect_err("an admitted execution-family body must decode whole");
        assert!(
            matches!(error, RecoveryFailure::Undecodable { record, .. } if record == malformed),
            "{kind:?}: {error}"
        );
    }
}

#[test]
fn project_frontier_refuses_an_undecodable_activation_identity() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let malformed = RecordId::generate(RecordKind::Activation);
    fixture.admit(malformed, DigestDomain::Activation, b"{}");
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the immutable snapshot enumerates");

    let error = reconstruct_from_snapshot(&fixture.content, &admissions, &Promised::nothing())
        .expect_err("the project frontier cannot infer from an unreadable Activation");
    assert!(
        matches!(error, RecoveryFailure::Undecodable { record, .. } if record == malformed),
        "{error}"
    );
    let _ = root;
}

fn input_set_body(
    id: RecordId,
    activation: ActivationId,
    continuation: Option<RecordId>,
) -> Vec<u8> {
    let mut members = vec![
        (
            "activation".to_owned(),
            CanonicalJson::string(activation.to_string()),
        ),
        ("id".to_owned(), CanonicalJson::string(id.to_string())),
        ("inputs".to_owned(), CanonicalJson::array(Vec::new())),
        ("schema".to_owned(), CanonicalJson::integer(1)),
    ];
    if let Some(continuation) = continuation {
        let continuation = giwri_domain::ExecutionContinuationId::from_uuid(continuation.as_uuid())
            .expect("an ExecutionContinuation record has a typed identity");
        members.push((
            "continuation".to_owned(),
            CanonicalJson::string(continuation.to_string()),
        ));
    }
    CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
}

#[test]
fn registry_snapshot_reads_only_its_admissions_and_refuses_all_writes() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates");
    let snapshot = RegistrySnapshot {
        admissions: admissions.clone(),
    };

    let root_admission = admissions
        .iter()
        .copied()
        .find(|registered| registered.id() == root)
        .expect("the root continuation is admitted");
    assert_eq!(snapshot.lookup(root), Ok(Some(root_admission)));
    assert_eq!(
        snapshot.lookup(RecordId::generate(RecordKind::Waking)),
        Ok(None),
        "an absent identity remains absent"
    );
    assert_eq!(snapshot.enumerate(None), Ok(admissions.clone()));

    let graph_instances: Vec<_> = admissions
        .iter()
        .copied()
        .filter(|registered| registered.kind() == RecordKind::GraphInstance)
        .collect();
    assert_eq!(
        snapshot.enumerate(Some(RecordKind::GraphInstance)),
        Ok(graph_instances),
        "kind-scoped enumeration is filtered from the immutable view"
    );
    assert_eq!(
        snapshot.enumerate(Some(RecordKind::Waking)),
        Ok(Vec::new()),
        "an empty kind projection stays empty"
    );
    assert_eq!(snapshot.capabilities(), RegistryCapabilities::none());

    assert!(matches!(
        snapshot.begin(),
        Err(error) if error == snapshot_is_read_only()
    ));

    let preserved = fixture
        .content
        .preserve(DigestDomain::FileContent, b"snapshot write probe")
        .expect("the direct admit probe has durable content");
    let mut transaction = SnapshotTransaction;
    assert_eq!(
        transaction.admit(RecordId::generate(RecordKind::Capture), preserved),
        Err(snapshot_is_read_only()),
        "even a directly constructed snapshot transaction cannot admit"
    );
    assert_eq!(
        SnapshotTransaction
            .finalize()
            .expect_err("finalize is impossible"),
        snapshot_is_read_only(),
        "direct finalization is also refused"
    );
}

#[test]
fn project_frontier_reconstructs_a_snapshot_with_an_activation() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    fixture.activation(root);
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates");

    let frontier = reconstruct_from_snapshot(&fixture.content, &admissions, &Promised::nothing())
        .expect("the immutable project snapshot has a valid frontier");

    assert_eq!(frontier.activations().len(), 1);
    assert_eq!(
        frontier.activations()[0].state(),
        &FrontierState::NoAttemptAuthorized
    );
}

#[test]
fn typed_branch_requires_one_matching_root_invocation_fact() {
    let declarations = std::collections::BTreeMap::from([(
        giwri_grammar::Name::new("tier").unwrap(),
        crate::ArgumentDeclaration::new(None, Some(CanonicalJson::string("mid"))).unwrap(),
    )]);
    let values =
        crate::InvocationValues::resolve(&declarations, &std::collections::BTreeMap::new())
            .unwrap();
    let configuration = crate::EffectiveConfigurationSnapshot::with_invocation_values(
        &[],
        crate::EntrySelectionSource::AutomaticSoleEntry,
        &values,
    );

    let missing = BranchFixture::new();
    let (_, missing_root) = missing.graph_and_root_with_configuration(&configuration, false);
    missing.activation(missing_root);
    assert!(matches!(
        missing.recover(missing_root),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let admitted = BranchFixture::new();
    let (_, admitted_root) = admitted.graph_and_root_with_configuration(&configuration, true);
    admitted.activation(admitted_root);
    admitted
        .recover(admitted_root)
        .expect("the matching invocation fact permits recovery");
}

#[test]
fn branch_snapshot_rejects_wrong_kind_duplicate_and_unsorted_views() {
    let fixture = BranchFixture::new();
    let (graph, _root) = fixture.graph_and_root();
    let snapshot = fixture
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");

    let wrong_kind = reconstruct_branches_from_snapshot(
        &fixture.content,
        &snapshot,
        snapshot
            .iter()
            .find(|record| record.kind() == RecordKind::ExecutionContinuation)
            .expect("the root continuation is admitted")
            .id(),
        &Promised::nothing(),
    )
    .expect_err("all-leaf reconstruction requires a GraphInstance id");
    assert!(matches!(wrong_kind, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        wrong_kind
            .to_string()
            .contains("selected execution branch is invalid")
    );

    let mut duplicate = snapshot.clone();
    duplicate.push(snapshot[0]);
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &fixture.content,
            &duplicate,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let mut unsorted = snapshot.clone();
    unsorted.reverse();
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &fixture.content,
            &unsorted,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn branch_snapshot_rejects_missing_roots_parents_and_disconnected_components() {
    let no_tree = BranchFixture::new();
    let (graph, _root) = no_tree.graph_and_root();
    let without_continuations: Vec<_> = no_tree
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable")
        .into_iter()
        .filter(|record| record.kind() != RecordKind::ExecutionContinuation)
        .collect();
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &no_tree.content,
            &without_continuations,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let multiple_roots = BranchFixture::new();
    let (graph, _root) = multiple_roots.graph_and_root();
    let second_root = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph,
    )
    .expect("the second root has typed pins");
    multiple_roots.admit(
        second_root.id(),
        ExecutionContinuationRecord::DOMAIN,
        &second_root.to_canonical_bytes(),
    );
    let snapshot = multiple_roots
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &multiple_roots.content,
            &snapshot,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let missing_parent = BranchFixture::new();
    let (graph, _root) = missing_parent.graph_and_root();
    let parent = RecordId::generate(RecordKind::ExecutionContinuation);
    missing_parent.child(graph, parent, Vec::new());
    let snapshot = missing_parent
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &missing_parent.content,
            &snapshot,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let disconnected_cycle = BranchFixture::new();
    let (graph, _root) = disconnected_cycle.graph_and_root();
    let first_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let second_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let first = ExecutionContinuationRecord::child(first_id, graph, second_id, Vec::new())
        .expect("the first detached child has a canonical parent reference");
    let second = ExecutionContinuationRecord::child(second_id, graph, first_id, Vec::new())
        .expect("the second detached child closes a separate component");
    disconnected_cycle.admit(
        first.id(),
        ExecutionContinuationRecord::DOMAIN,
        &first.to_canonical_bytes(),
    );
    disconnected_cycle.admit(
        second.id(),
        ExecutionContinuationRecord::DOMAIN,
        &second.to_canonical_bytes(),
    );
    let snapshot = disconnected_cycle
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &disconnected_cycle.content,
            &snapshot,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn branch_recovery_rejects_foreign_children_missing_parents_and_cyclic_ancestry() {
    let foreign_child_fixture = BranchFixture::new();
    let (graph, root) = foreign_child_fixture.graph_and_root();
    let (foreign_graph, _) = foreign_child_fixture.graph_and_root();
    foreign_child_fixture.child(foreign_graph, root, Vec::new());
    let snapshot = foreign_child_fixture
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");
    assert!(matches!(
        reconstruct_branches_from_snapshot(
            &foreign_child_fixture.content,
            &snapshot,
            graph,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
    assert!(matches!(
        foreign_child_fixture.recover(root),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let missing_parent_fixture = BranchFixture::new();
    let (graph, _) = missing_parent_fixture.graph_and_root();
    let missing_parent = RecordId::generate(RecordKind::ExecutionContinuation);
    let selected = missing_parent_fixture.child(graph, missing_parent, Vec::new());
    assert!(matches!(
        missing_parent_fixture.recover(selected),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let cycle_fixture = BranchFixture::new();
    let (graph, _root) = cycle_fixture.graph_and_root();
    let first_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let second_id = RecordId::generate(RecordKind::ExecutionContinuation);
    for record in [
        ExecutionContinuationRecord::child(first_id, graph, second_id, Vec::new()).unwrap(),
        ExecutionContinuationRecord::child(second_id, graph, first_id, Vec::new()).unwrap(),
    ] {
        cycle_fixture.admit(
            record.id(),
            ExecutionContinuationRecord::DOMAIN,
            &record.to_canonical_bytes(),
        );
    }
    let selected = cycle_fixture.child(graph, first_id, Vec::new());
    assert!(matches!(
        cycle_fixture.recover(selected),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

#[test]
fn selected_branch_requires_exactly_one_root_in_its_snapshot() {
    let missing_root = BranchFixture::new();
    let (graph, root) = missing_root.graph_and_root();
    let selected = missing_root.child(graph, root, Vec::new());
    let without_root: Vec<_> = missing_root
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable")
        .into_iter()
        .filter(|record| record.id() != root)
        .collect();

    let error = reconstruct_branch_from_snapshot(
        &missing_root.content,
        &without_root,
        execution_continuation_id(selected),
        &Promised::nothing(),
    )
    .expect_err("the selected branch has no root continuation in its snapshot");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("exactly one root continuation, found 0")
    );

    let multiple_roots = BranchFixture::new();
    let (graph, root) = multiple_roots.graph_and_root();
    let second_root = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph,
    )
    .expect("the second root has typed pins");
    multiple_roots.admit(
        second_root.id(),
        ExecutionContinuationRecord::DOMAIN,
        &second_root.to_canonical_bytes(),
    );
    let snapshot = multiple_roots
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");

    let error = reconstruct_branch_from_snapshot(
        &multiple_roots.content,
        &snapshot,
        execution_continuation_id(root),
        &Promised::nothing(),
    )
    .expect_err("the selected branch has two roots in its snapshot");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("exactly one root continuation, found 2")
    );
}

#[test]
fn branch_recovery_rejects_a_malformed_continuation_body() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let malformed = RecordId::generate(RecordKind::ExecutionContinuation);
    let preserved = fixture
        .content
        .preserve(ExecutionContinuationRecord::DOMAIN, b"not canonical json")
        .expect("the malformed body is still immutable CAS content");
    let mut snapshot = fixture
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");
    snapshot.push(RegisteredRecord::new(malformed, preserved.digest()));
    snapshot.sort_by_key(RegisteredRecord::key);

    let error = reconstruct_branch_from_snapshot(
        &fixture.content,
        &snapshot,
        execution_continuation_id(root),
        &Promised::nothing(),
    )
    .expect_err("an admitted malformed continuation cannot be reconstructed");
    assert!(matches!(
        error,
        RecoveryFailure::Undecodable { record, .. } if record == malformed
    ));
}

#[test]
fn branch_recovery_rejects_a_resolution_with_a_missing_basis_waking() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation_record = fixture.activation(root);
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let resolution = ActivationResolution::new(
        RecordId::generate(RecordKind::ActivationResolution),
        activation,
        crate::Basis::Waking(WakingId::generate()),
        Vec::new(),
    )
    .in_continuation(execution_continuation_id(root));
    fixture.admit(
        resolution.id(),
        ActivationResolution::DOMAIN,
        &resolution.to_canonical_bytes(),
    );

    let error = fixture
        .recover(root)
        .expect_err("a resolution cannot cite an unadmitted Waking");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("names missing basis Waking"));
}

#[test]
fn branch_recovery_rejects_exit_selection_evidence_that_disagrees_with_its_waking_result() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation = fixture.activation_named(root, "only");
    admit_attempt_resolution(
        &fixture,
        activation,
        root,
        TerminalOutcome::Exited { code: 8 },
        crate::OutcomeSelectionEvidence::Exit { exit_code: 7 },
    );

    let error = fixture
        .recover(root)
        .expect_err("the selected resolution's exit code must match the attempt");
    assert!(
        error.to_string().contains("selected exit code 7"),
        "unexpected recovery refusal: {error}"
    );
}

#[test]
fn branch_recovery_rejects_exit_selection_when_the_attempt_did_not_exit() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation = fixture.activation_named(root, "only");
    admit_attempt_resolution(
        &fixture,
        activation,
        root,
        TerminalOutcome::Signalled { signal: 9 },
        crate::OutcomeSelectionEvidence::Exit { exit_code: 7 },
    );

    let error = fixture
        .recover(root)
        .expect_err("a signal is not an exit-selected gate result");
    assert!(error.to_string().contains("not a physical exit"));
}

#[test]
fn branch_recovery_requires_value_selected_resolution_to_follow_exit_zero() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation = fixture.activation_named(root, "only");
    admit_attempt_resolution(
        &fixture,
        activation,
        root,
        TerminalOutcome::Exited { code: 7 },
        crate::OutcomeSelectionEvidence::Value,
    );

    let error = fixture
        .recover(root)
        .expect_err("value selection cannot contradict a nonzero exit");
    assert!(error.to_string().contains("requires exit code 0"));
}

#[test]
fn a_bad_attempt_resolution_in_a_sibling_does_not_block_recovery() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let selected = fixture.child(graph, root, Vec::new());
    let sibling = fixture.child(graph, root, Vec::new());
    let selected_activation = fixture.activation_named(selected, "only");
    let sibling_activation = fixture.activation_named(sibling, "only");
    let (_waking_id, waking_dependencies, result, resolution) = admit_attempt_resolution(
        &fixture,
        sibling_activation,
        sibling,
        TerminalOutcome::Exited { code: 8 },
        crate::OutcomeSelectionEvidence::Exit { exit_code: 7 },
    );
    let _sibling_leaf = fixture.child(
        graph,
        sibling,
        waking_dependencies
            .iter()
            .copied()
            .chain([result, resolution])
            .collect(),
    );

    let branch = fixture
        .recover(selected)
        .expect("unselected sibling selection evidence is not validated here");
    assert!(branch.contains(selected_activation));
    assert!(!branch.contains(resolution));
}

#[test]
fn sibling_cut_waking_results_do_not_count_as_selected_attempt_evidence() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let activation = fixture.activation_named(root, "only");
    let (waking_id, waking_dependencies, result, resolution) = admit_attempt_resolution(
        &fixture,
        activation,
        root,
        TerminalOutcome::Exited { code: 7 },
        crate::OutcomeSelectionEvidence::Exit { exit_code: 7 },
    );

    // Freeze a valid result in one sibling's root cut.
    let mut selected_frontier = vec![activation, result, resolution];
    selected_frontier.extend(waking_dependencies.iter().copied());
    let selected = fixture.child(graph, root, selected_frontier);

    // A later root-owned terminal record for the same Waking is visible only
    // through the other sibling's cut and must not affect selected recovery.
    let duplicate = WakingResult::new(
        RecordId::generate(RecordKind::WakingResult),
        waking_id,
        ActivationId::from_uuid(activation.as_uuid()).unwrap(),
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 8 }),
        Vec::new(),
        crate::StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        crate::secret_resolution::SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_010_000, ClockQuality::Unknown),
        ObservationDuration::from_millis(10_000),
    );
    fixture.admit(
        duplicate.id(),
        WakingResult::DOMAIN,
        &duplicate.to_canonical_bytes(),
    );
    let _sibling = fixture.child(
        graph,
        root,
        waking_dependencies
            .iter()
            .copied()
            .chain([activation, result, resolution, duplicate.id()])
            .collect(),
    );

    let branch = fixture
        .recover(selected)
        .expect("the sibling's extra result is outside the selected cut");
    assert!(branch.contains(resolution));
    assert!(!branch.contains(duplicate.id()));
}

#[test]
fn branch_recovery_rejects_a_waking_result_for_a_different_activation() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation_record = fixture.activation_named(root, "only");
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let ritual = crate::runtime_fixture::shared_graph();
    let name = crate::runtime_fixture::name("only");
    let plan = ActivationPlan::of_summon(
        activation,
        execution_continuation_id(root),
        name.clone(),
        &ritual.ritual().summons[&name],
        ritual.runtime(&name).expect("the fixture Runtime resolves"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([]),
    );
    let waking_id = WakingId::generate();
    let waking = Waking::new(
        RecordId::generate(RecordKind::Waking),
        waking_id,
        &plan,
        crate::activation::ReuseOutcome::Miss,
        None,
        &crate::runtime_fixture::any_obtained_runtime(),
        crate::exec_records::EnvelopeSummary::new(
            Vec::new(),
            giwri_sandbox::NetworkAuthority::Denied,
            crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                std::time::Duration::from_secs(1),
            ),
        ),
        giwri_sandbox::SandboxKind::Unsandboxed,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1, ClockQuality::Unknown),
    );
    fixture.admit(
        Waking::id(&waking),
        Waking::DOMAIN,
        &waking.to_canonical_bytes(),
    );
    let other_activation = ActivationId::generate();
    let result = WakingResult::new(
        RecordId::generate(RecordKind::WakingResult),
        waking_id,
        other_activation,
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Vec::new(),
        crate::StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        crate::secret_resolution::SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(2, ClockQuality::Unknown),
        ObservationDuration::from_millis(1),
    );
    fixture.admit(
        result.id(),
        WakingResult::DOMAIN,
        &result.to_canonical_bytes(),
    );

    let error = fixture
        .recover(root)
        .expect_err("a terminal fact cannot be paired with another Activation");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("names Activation"));
    assert!(error.to_string().contains("but Waking"));
}

#[test]
fn branch_recovery_rejects_an_admission_body_identity_mismatch() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let stated_id = RecordId::generate(RecordKind::ResolvedInputSet);
    let admitted_id = RecordId::generate(RecordKind::ResolvedInputSet);
    let body = input_set_body(stated_id, ActivationId::generate(), Some(root));
    assert!(ResolvedInputSet::decode(&body).is_ok());
    fixture.admit(admitted_id, ResolvedInputSet::DOMAIN, &body);

    let error = fixture
        .recover(root)
        .expect_err("the decoded body must state its admission identity");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("contains a body stating identity")
    );
    assert!(error.to_string().contains(&admitted_id.to_string()));
    assert!(error.to_string().contains(&stated_id.to_string()));
}

#[test]
fn branch_recovery_rejects_ownerless_legacy_input_in_a_child_cut() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
    let body = input_set_body(input_set, ActivationId::generate(), None);
    fixture.admit(input_set, ResolvedInputSet::DOMAIN, &body);
    let child = fixture.child(graph, root, vec![input_set]);

    let error = fixture
        .recover(child)
        .expect_err("an ownerless legacy record cannot be guessed into a child cut");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("no direct continuation owner"));
    assert!(
        error
            .to_string()
            .contains("safe root-only inference does not apply")
    );
}

#[test]
fn branch_recovery_rejects_input_sets_with_absent_or_foreign_activation_origins() {
    let missing = BranchFixture::new();
    let (graph, root) = missing.graph_and_root();
    let child = missing.child(graph, root, Vec::new());
    let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
    let body = input_set_body(input_set, ActivationId::generate(), Some(child));
    missing.admit(input_set, ResolvedInputSet::DOMAIN, &body);
    let error = missing
        .recover(child)
        .expect_err("a selected input set must name an admitted Activation origin");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("no Activation origin is admitted")
    );

    let foreign = BranchFixture::new();
    let (graph, root) = foreign.graph_and_root();
    let selected = foreign.child(graph, root, Vec::new());
    let sibling = foreign.child(graph, root, Vec::new());
    let activation_record = foreign.activation(sibling);
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
    let body = input_set_body(input_set, activation, Some(selected));
    foreign.admit(input_set, ResolvedInputSet::DOMAIN, &body);
    let error = foreign
        .recover(selected)
        .expect_err("a selected input set cannot refer to a sibling Activation");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("created by foreign continuation")
    );
    assert!(error.to_string().contains(&sibling.to_string()));
}

#[test]
fn branch_recovery_rejects_duplicate_waking_identities() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation_record = fixture.activation_named(root, "only");
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let ritual = crate::runtime_fixture::shared_graph();
    let plan = ActivationPlan::of_summon(
        activation,
        execution_continuation_id(root),
        crate::runtime_fixture::name("only"),
        &ritual.ritual().summons[&crate::runtime_fixture::name("only")],
        ritual
            .runtime(&crate::runtime_fixture::name("only"))
            .expect("the shared graph resolves its Runtime"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        crate::view_assembly::ViewSpec::new([]),
    );
    let waking_id = WakingId::generate();
    for _ in 0..2 {
        let waking = Waking::new(
            RecordId::generate(RecordKind::Waking),
            waking_id,
            &plan,
            crate::activation::ReuseOutcome::Miss,
            None,
            &crate::runtime_fixture::any_obtained_runtime(),
            crate::exec_records::EnvelopeSummary::new(
                Vec::new(),
                giwri_sandbox::NetworkAuthority::Denied,
                crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                    std::time::Duration::from_secs(1),
                ),
            ),
            giwri_sandbox::SandboxKind::Unsandboxed,
            giwri_domain::ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
        );
        fixture.admit(
            Waking::id(&waking),
            Waking::DOMAIN,
            &waking.to_canonical_bytes(),
        );
    }

    let error = fixture
        .recover(root)
        .expect_err("one attempt identity cannot name two admitted Wakings");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("Waking identity"));
    assert!(error.to_string().contains("more than one admission"));
}

#[test]
fn branch_recovery_rejects_a_cut_that_names_a_missing_admission() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let missing = RecordId::generate(RecordKind::Activation);
    let selected = fixture.child(graph, root, vec![missing]);

    let error = fixture
        .recover(selected)
        .expect_err("a cut member must be admitted in the same snapshot");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains(&format!("names missing admission {missing}"))
    );
}

#[test]
fn branch_recovery_rejects_a_cut_naming_a_foreign_owned_fact() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let foreign_owner = fixture.child(graph, root, Vec::new());
    let foreign_activation = fixture.activation(foreign_owner);
    let selected = fixture.child(graph, root, vec![foreign_activation]);

    let error = fixture
        .recover(selected)
        .expect_err("a parent's cut cannot name another child's fact");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains(&format!(
            "frontier member {foreign_activation} is owned by {foreign_owner}, not expected continuation {root}"
        )));
}

#[test]
fn branch_recovery_rejects_a_selected_member_whose_join_is_omitted_from_the_cut() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let request = crate::runtime_resolution::ResolutionRequest::new(
        crate::runtime_fixture::any_effective_runtime(),
        execution_continuation_id(root),
        giwri_domain::ExecutorInstanceId::generate(),
    );
    let resolution = RuntimeResolution::new(
        RecordId::generate(RecordKind::RuntimeResolution),
        &request,
        crate::runtime_fixture::name("fixture-provider"),
        ObservationTimestamp::new(1, ClockQuality::Unknown),
    );
    fixture.admit(
        resolution.id(),
        RuntimeResolution::DOMAIN,
        &resolution.to_canonical_bytes(),
    );
    let result = RuntimeResolutionResult::failed(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        resolution.id(),
        crate::runtime_fixture::refusal("unavailable"),
        ObservationTimestamp::new(2, ClockQuality::Unknown),
    );
    fixture.admit(
        result.id(),
        RuntimeResolutionResult::DOMAIN,
        &result.to_canonical_bytes(),
    );
    let selected = fixture.child(graph, root, vec![result.id()]);

    let error = fixture
        .recover(selected)
        .expect_err("a selected result cannot borrow its omitted operation from the union");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains(&format!(
            "selected segment member {} requires joined record {}, which is outside the selected lineage cuts",
            result.id(),
            resolution.id()
        )));
}

#[test]
fn branch_recovery_rejects_wakings_with_unadmitted_typed_joins() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let activation_record = fixture.activation_named(root, "only");
    let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
    let ritual = crate::runtime_fixture::shared_graph();
    let plan = ActivationPlan::of_summon(
        activation,
        execution_continuation_id(root),
        crate::runtime_fixture::name("only"),
        &ritual.ritual().summons[&crate::runtime_fixture::name("only")],
        ritual
            .runtime(&crate::runtime_fixture::name("only"))
            .expect("the shared graph resolves its Runtime"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        crate::view_assembly::ViewSpec::new([]),
    );
    let waking = Waking::new(
        RecordId::generate(RecordKind::Waking),
        WakingId::generate(),
        &plan,
        crate::activation::ReuseOutcome::Miss,
        None,
        &crate::runtime_fixture::any_obtained_runtime(),
        crate::exec_records::EnvelopeSummary::new(
            Vec::new(),
            giwri_sandbox::NetworkAuthority::Denied,
            crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                std::time::Duration::from_secs(1),
            ),
        ),
        giwri_sandbox::SandboxKind::Unsandboxed,
        giwri_domain::ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1, ClockQuality::Unknown),
    );
    fixture.admit(
        Waking::id(&waking),
        Waking::DOMAIN,
        &waking.to_canonical_bytes(),
    );

    let error = fixture
        .recover(root)
        .expect_err("a Waking cannot outlive its exact input and runtime joins");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("joins missing record"));
}

#[test]
fn branch_recovery_requires_predecessors_and_refuses_gather_origins() {
    let omitted_predecessor = BranchFixture::new();
    let (graph, root) = omitted_predecessor.graph_and_root();
    let predecessor = omitted_predecessor.activation_named(root, "build");
    let child = omitted_predecessor.child(graph, root, Vec::new());
    omitted_predecessor.incoming_activation(
        child,
        "report",
        "build",
        "summon",
        Some(predecessor),
        true,
    );
    let error = omitted_predecessor
        .recover(child)
        .expect_err("the selected cut omits the consumer's predecessor");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error.to_string().contains(
            &ActivationId::from_uuid(predecessor.as_uuid())
                .unwrap()
                .to_string()
        ),
        "{error}"
    );

    let gather = BranchFixture::new();
    let (graph, root) = gather.graph_and_root();
    let child = gather.child(graph, root, Vec::new());
    gather.incoming_activation(child, "report", "gathered", "gather", None, false);
    let error = gather
        .recover(child)
        .expect_err("Gather expansion is not supported by this resume slice");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(error.to_string().contains("unsupported Gather state"));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the continuity and instance pin witnesses deliberately share one branch recovery fixture"
)]
fn branch_recovery_requires_admitted_continuation_and_matching_instance_pins() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let snapshot = fixture
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");

    let absent_continuation =
        execution_continuation_id(RecordId::generate(RecordKind::ExecutionContinuation));
    assert!(matches!(
        reconstruct_branch_from_snapshot(
            &fixture.content,
            &snapshot,
            absent_continuation,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let root_id = execution_continuation_id(root);
    let without_graph: Vec<_> = snapshot
        .iter()
        .copied()
        .filter(|record| record.kind() != RecordKind::GraphInstance)
        .collect();
    assert!(
        reconstruct_branch_from_snapshot(
            &fixture.content,
            &without_graph,
            root_id,
            &Promised::nothing(),
        )
        .is_err()
    );

    let without_capture: Vec<_> = snapshot
        .iter()
        .copied()
        .filter(|record| record.kind() != RecordKind::Capture)
        .collect();
    assert!(
        reconstruct_branch_from_snapshot(
            &fixture.content,
            &without_capture,
            root_id,
            &Promised::nothing(),
        )
        .is_err()
    );

    let graph_admission = snapshot
        .iter()
        .find(|record| record.kind() == RecordKind::GraphInstance)
        .expect("the GraphInstance is admitted");
    let graph_bytes = fixture
        .content
        .load(&graph_admission.digest())
        .expect("the GraphInstance body is available");
    let graph = GraphInstanceRecord::decode(&graph_bytes).expect("the GraphInstance body decodes");
    let wrong_tree = ContentDigest::compute(DigestDomain::Tree, b"different admission tree");
    let mismatched = GraphInstanceRecord::new(
        graph.id(),
        graph.definition_text(),
        graph
            .normalized_ritual()
            .expect("a producer-routed instance"),
        graph.normalized_fault_overlay(),
        graph.normalized_run_metadata(),
        graph
            .elaborated_graph()
            .expect("a producer-routed instance"),
        graph.effective_configuration(),
        graph.admission_capture(),
        wrong_tree,
        graph.source().clone(),
        graph.started_at(),
        graph.executor_profile(),
        graph.giwri_version(),
        graph.ritual_revision(),
    )
    .expect("the mismatched pin remains a well-formed GraphInstance");
    let preserved = fixture
        .content
        .preserve(
            GraphInstanceRecord::DOMAIN,
            &mismatched.to_canonical_bytes(),
        )
        .expect("the mismatched body is immutable content");
    let mut mismatched_snapshot: Vec<_> = snapshot
        .iter()
        .copied()
        .filter(|record| record.id() != graph.id())
        .collect();
    mismatched_snapshot.push(RegisteredRecord::new(graph.id(), preserved.digest()));
    mismatched_snapshot.sort_by_key(RegisteredRecord::key);
    assert!(matches!(
        reconstruct_branch_from_snapshot(
            &fixture.content,
            &mismatched_snapshot,
            root_id,
            &Promised::nothing(),
        ),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let malformed_configuration = fixture
        .content
        .preserve(DigestDomain::EffectiveConfiguration, b"not canonical json")
        .expect("the malformed configuration bytes are still immutable content");
    let graph_with_malformed_configuration = GraphInstanceRecord::new(
        graph.id(),
        graph.definition_text(),
        graph
            .normalized_ritual()
            .expect("a producer-routed instance"),
        graph.normalized_fault_overlay(),
        graph.normalized_run_metadata(),
        graph
            .elaborated_graph()
            .expect("a producer-routed instance"),
        malformed_configuration.digest(),
        graph.admission_capture(),
        graph.admission_tree(),
        graph.source().clone(),
        graph.started_at(),
        graph.executor_profile(),
        graph.giwri_version(),
        graph.ritual_revision(),
    )
    .expect("the GraphInstance can pin malformed configuration bytes");
    let preserved = fixture
        .content
        .preserve(
            GraphInstanceRecord::DOMAIN,
            &graph_with_malformed_configuration.to_canonical_bytes(),
        )
        .expect("the malformed pin is an immutable GraphInstance body");
    let mut malformed_configuration_snapshot: Vec<_> = snapshot
        .iter()
        .copied()
        .filter(|record| record.id() != graph.id())
        .collect();
    malformed_configuration_snapshot.push(RegisteredRecord::new(graph.id(), preserved.digest()));
    malformed_configuration_snapshot.sort_by_key(RegisteredRecord::key);
    let error = reconstruct_branch_from_snapshot(
        &fixture.content,
        &malformed_configuration_snapshot,
        root_id,
        &Promised::nothing(),
    )
    .expect_err("branch recovery must refuse malformed pinned configuration bytes");
    assert!(
        error
            .to_string()
            .contains("invalid effective configuration")
    );
}

#[test]
fn legacy_root_input_ownership_is_inferred_only_when_frozen_into_the_child_cut() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let activation_record = fixture.activation(root);
    let activation = ActivationId::from_uuid(activation_record.as_uuid())
        .expect("the Activation record identity is typed");
    let input_set_id = RecordId::generate(RecordKind::ResolvedInputSet);
    let input_set_body = CanonicalJson::object_of_distinct_members(vec![
        (
            "activation".to_owned(),
            CanonicalJson::string(activation.to_string()),
        ),
        (
            "id".to_owned(),
            CanonicalJson::string(input_set_id.to_string()),
        ),
        ("inputs".to_owned(), CanonicalJson::array(Vec::new())),
        ("schema".to_owned(), CanonicalJson::integer(1)),
    ])
    .to_canonical_bytes();
    let input_set = ResolvedInputSet::decode(&input_set_body)
        .expect("the legacy empty input set has the frozen record shape");
    fixture.admit(
        input_set.id(),
        ResolvedInputSet::DOMAIN,
        &input_set.to_canonical_bytes(),
    );

    let root_branch = fixture
        .recover(root)
        .expect("root-only history safely infers the legacy owner");
    assert!(root_branch.contains(input_set.id()));

    let omitted = fixture.child(graph, root, vec![activation_record]);
    let error = fixture
        .recover(omitted)
        .expect_err("a child may not rediscover an omitted legacy fact globally");
    assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
    assert!(
        error
            .to_string()
            .contains("absent from the frozen ancestor cuts")
    );

    let frozen = fixture.child(graph, root, vec![activation_record, input_set.id()]);
    let child_branch = fixture
        .recover(frozen)
        .expect("a child may use legacy evidence already frozen in its parent's cut");
    assert!(child_branch.contains(input_set.id()));
}

#[test]
fn an_empty_child_segment_composes_the_frozen_ancestor_frontier() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let ancestor_activation = fixture.activation(root);
    let child = fixture.child(graph, root, vec![ancestor_activation]);
    let leaf = fixture.child(graph, child, Vec::new());

    let first = fixture.recover(leaf).expect("the selected leaf recovers");
    let second = fixture
        .recover(leaf)
        .expect("the same snapshot recovers again");

    assert_eq!(
        first, second,
        "the immutable snapshot yields stable recovery"
    );
    assert_eq!(first.graph_instance(), graph);
    assert_eq!(first.root_continuation_record().id(), root);
    assert_eq!(first.continuation(), execution_continuation_id(leaf));
    assert_eq!(first.segments().len(), 3);
    assert_eq!(first.segments()[0].record_ids(), &[ancestor_activation]);
    assert_eq!(first.segments()[1].record_ids(), []);
    assert_eq!(first.segments()[2].record_ids(), []);
    assert!(first.contains(ancestor_activation));
    assert_eq!(
        first
            .frontier()
            .of(ActivationId::from_uuid(ancestor_activation.as_uuid()).unwrap()),
        &FrontierState::NoAttemptAuthorized,
        "no direct leaf records does not erase unresolved ancestor work"
    );
}

#[test]
fn a_sibling_owned_activation_is_not_part_of_the_selected_branch() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let left = fixture.child(graph, root, Vec::new());
    let right = fixture.child(graph, root, Vec::new());
    let left_activation = fixture.activation(left);
    let right_activation = fixture.activation(right);

    let left_branch = fixture.recover(left).expect("the left leaf recovers");
    let right_branch = fixture.recover(right).expect("the right leaf recovers");

    assert!(left_branch.contains(left_activation));
    assert!(!left_branch.contains(right_activation));
    assert!(right_branch.contains(right_activation));
    assert!(!right_branch.contains(left_activation));
}

/// Y1 regression: a shared scope-continuation key must not make a stop written
/// by one resumed child appear in its sibling's lineage.
#[test]
fn sibling_resumes_do_not_share_a_group_stop_owned_by_one_child() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let common_anchor = fixture.activation(root);
    let left = fixture.child(graph, root, vec![common_anchor]);
    let right = fixture.child(graph, root, vec![common_anchor]);
    let stop_id = admit_group_stop(&fixture, left, root, Vec::new(), vec![common_anchor]);

    let left_branch = fixture.recover(left).expect("the owning sibling recovers");
    let right_branch = fixture.recover(right).expect("the other sibling recovers");
    assert!(left_branch.contains(stop_id));
    assert!(!right_branch.contains(stop_id));
    assert_eq!(
        left_branch
            .group_stops()
            .iter()
            .map(crate::GroupStopRecord::id)
            .collect::<Vec<_>>(),
        [stop_id]
    );
    assert_eq!(right_branch.group_stops(), []);
    assert!(left_branch.contains(common_anchor));
    assert!(right_branch.contains(common_anchor));
}

#[test]
fn all_leaf_projections_share_one_snapshot_without_merging_siblings() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let left = fixture.child(graph, root, Vec::new());
    let right = fixture.child(graph, root, Vec::new());
    let left_activation = fixture.activation(left);
    let right_activation = fixture.activation(right);
    let snapshot = fixture
        .registry
        .enumerate(None)
        .expect("the complete snapshot is readable");

    let branches = reconstruct_branches_from_snapshot(
        &fixture.content,
        &snapshot,
        graph,
        &Promised::nothing(),
    )
    .expect("the complete continuation tree has two valid leaves");

    assert_eq!(branches.len(), 2);
    let left_branch = branches
        .iter()
        .find(|branch| continuation_record_id(branch.continuation()) == left)
        .expect("the left leaf projection is returned");
    let right_branch = branches
        .iter()
        .find(|branch| continuation_record_id(branch.continuation()) == right)
        .expect("the right leaf projection is returned");
    assert!(left_branch.contains(left_activation));
    assert!(!left_branch.contains(right_activation));
    assert!(right_branch.contains(right_activation));
    assert!(!right_branch.contains(left_activation));
}

#[test]
fn a_malformed_outcome_substitution_in_a_sibling_does_not_block_recovery() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let target_activation = fixture.activation(root);
    let left = fixture.child(graph, root, vec![target_activation]);
    let right = fixture.child(graph, root, Vec::new());
    let left_continuation = execution_continuation_id(left);

    let source_id = RecordId::generate(RecordKind::ActivationResolution);
    let source = ActivationResolution::new(
        source_id,
        ActivationId::generate(),
        Basis::Substitution(RecordId::generate(RecordKind::ActivationResolution)),
        Vec::new(),
    )
    .with_outcome(Name::new("accepted").unwrap());
    fixture.admit(
        source_id,
        ActivationResolution::DOMAIN,
        &source.to_canonical_bytes(),
    );

    let activation = ActivationId::from_uuid(target_activation.as_uuid()).unwrap();
    let reuse_id = RecordId::generate(RecordKind::ReuseDecision);
    let key_digest = ContentDigest::compute(DigestDomain::ReuseKey, b"sibling reuse key");
    let decision = ReuseDecision::new(
        reuse_id,
        activation,
        Some(ReuseKey::of_recorded(&key_digest.to_string()).unwrap()),
        ReuseAnswer::Hit {
            source: source_id,
            witnesses: 1,
        },
    )
    .in_continuation(left_continuation);
    fixture.admit(
        reuse_id,
        ReuseDecision::DOMAIN,
        &decision.to_canonical_bytes(),
    );

    let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let substituted =
        ActivationResolution::of_substitution(resolution_id, activation, source_id, Vec::new())
            .with_outcome(Name::new("rejected").unwrap())
            .in_continuation(left_continuation);
    fixture.admit(
        resolution_id,
        ActivationResolution::DOMAIN,
        &substituted.to_canonical_bytes(),
    );
    let _left_leaf = fixture.child(graph, left, vec![reuse_id, resolution_id]);

    let branch = fixture
        .recover(right)
        .expect("the sibling's selected lineage is independent");
    assert!(!branch.contains(target_activation));
    assert!(!branch.contains(reuse_id));
    assert!(!branch.contains(resolution_id));
}

#[test]
fn an_outcome_substitution_without_a_matching_hit_decision_fails_closed() {
    let source = RecordId::generate(RecordKind::ActivationResolution);
    let resolution = ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        ActivationId::generate(),
        source,
        Vec::new(),
    )
    .with_outcome(Name::new("accepted").unwrap());
    let facts = ActivationResolutionFacts::decode(&resolution.to_canonical_bytes())
        .expect("the outcome substitution is a valid record");
    let selected = SelectedControlRecords {
        admission_decisions: Vec::new(),
        loop_visits: Vec::new(),
        route_decisions: Vec::new(),
        edge_obligations: Vec::new(),
        join_decisions: Vec::new(),
        terminal_occurrences: Vec::new(),
        group_stops: Vec::new(),
        resolution_facts: vec![facts],
        waking_results: Vec::new(),
        reuse_decisions: Vec::new(),
        terminal_dispositions: Vec::new(),
        capture_records: Vec::new(),
    };

    let failure = validate_selected_substitution_outcomes(&selected, &HashMap::new())
        .expect_err("an outcome substitution requires a matching hit decision");
    assert!(
        failure
            .to_string()
            .contains("no matching admitted hit decision")
    );
}

#[test]
fn child_reuse_and_substitution_resolution_enter_the_next_cut_under_child_ownership() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let target_activation = fixture.activation(root);
    let child = fixture.child(graph, root, vec![target_activation]);
    let sibling = fixture.child(graph, root, Vec::new());

    // A project-global exact-reuse source can be outside the selected
    // ancestry. The selected child owns its frozen decision and new
    // substitution resolution, while the source remains external evidence.
    let source_activation = ActivationId::generate();
    let source_resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let source_resolution = ActivationResolution::of_substitution(
        source_resolution_id,
        source_activation,
        RecordId::generate(RecordKind::ActivationResolution),
        Vec::new(),
    )
    .in_continuation(execution_continuation_id(sibling));
    fixture.admit(
        source_resolution_id,
        ActivationResolution::DOMAIN,
        &source_resolution.to_canonical_bytes(),
    );

    let activation = ActivationId::from_uuid(target_activation.as_uuid()).unwrap();
    let child_typed = execution_continuation_id(child);
    let reuse_id = RecordId::generate(RecordKind::ReuseDecision);
    let key_digest = ContentDigest::compute(DigestDomain::ReuseKey, b"branch reuse key");
    let key = ReuseKey::of_recorded(&key_digest.to_string()).unwrap();
    let reuse = ReuseDecision::new(
        reuse_id,
        activation,
        Some(key),
        ReuseAnswer::Hit {
            source: source_resolution_id,
            witnesses: 1,
        },
    )
    .in_continuation(child_typed);
    fixture.admit(reuse_id, ReuseDecision::DOMAIN, &reuse.to_canonical_bytes());

    let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let resolution = ActivationResolution::of_substitution(
        resolution_id,
        activation,
        source_resolution_id,
        Vec::new(),
    )
    .in_continuation(child_typed);
    fixture.admit(
        resolution_id,
        ActivationResolution::DOMAIN,
        &resolution.to_canonical_bytes(),
    );
    let grandchild = fixture.child(graph, child, vec![reuse_id, resolution_id]);

    let branch = fixture
        .recover(grandchild)
        .expect("the child-owned substitution facts enter the next cut");

    assert!(branch.contains(target_activation));
    assert!(branch.contains(reuse_id));
    assert!(branch.contains(resolution_id));
    assert!(!branch.contains(source_resolution_id));
    let mut child_direct = vec![reuse_id, resolution_id];
    child_direct.sort_by_key(ToString::to_string);
    assert_eq!(branch.segments()[1].record_ids(), child_direct.as_slice());
    assert_eq!(branch.segments()[2].record_ids(), &[]);
    assert_eq!(
        branch.frontier().of(activation),
        &FrontierState::SubstitutionResolved {
            source: source_resolution_id,
        }
    );
}

#[test]
fn branch_recovery_rejects_a_substitution_that_changes_its_sources_outcome() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let activation = fixture.activation(root);
    let child = fixture.child(graph, root, vec![activation]);
    let child_typed = execution_continuation_id(child);

    let source_activation = ActivationId::generate();
    let source_id = RecordId::generate(RecordKind::ActivationResolution);
    let source_resolution = ActivationResolution::new(
        source_id,
        source_activation,
        Basis::Substitution(RecordId::generate(RecordKind::ActivationResolution)),
        Vec::new(),
    )
    .with_outcome(Name::new("accepted").unwrap());
    fixture.admit(
        source_id,
        ActivationResolution::DOMAIN,
        &source_resolution.to_canonical_bytes(),
    );

    let reuse_id = RecordId::generate(RecordKind::ReuseDecision);
    let key_digest = ContentDigest::compute(DigestDomain::ReuseKey, b"branch reuse key");
    let reuse = ReuseDecision::new(
        reuse_id,
        ActivationId::from_uuid(activation.as_uuid()).unwrap(),
        Some(ReuseKey::of_recorded(&key_digest.to_string()).unwrap()),
        ReuseAnswer::Hit {
            source: source_id,
            witnesses: 1,
        },
    )
    .in_continuation(child_typed);
    fixture.admit(reuse_id, ReuseDecision::DOMAIN, &reuse.to_canonical_bytes());

    let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let substituted = ActivationResolution::of_substitution(
        resolution_id,
        ActivationId::from_uuid(activation.as_uuid()).unwrap(),
        source_id,
        Vec::new(),
    )
    .with_outcome(Name::new("rejected").unwrap())
    .in_continuation(child_typed);
    fixture.admit(
        resolution_id,
        ActivationResolution::DOMAIN,
        &substituted.to_canonical_bytes(),
    );
    let grandchild = fixture.child(graph, child, vec![reuse_id, resolution_id]);

    let failure = fixture
        .recover(grandchild)
        .expect_err("recovery cannot trust a substituted outcome that differs from its source");
    assert!(
        failure.to_string().contains("changes selected outcome"),
        "unexpected recovery refusal: {failure}"
    );
}

#[test]
fn post_cut_ancestor_facts_are_not_added_to_the_child_segment() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let at_cut = fixture.activation(root);
    let child = fixture.child(graph, root, vec![at_cut]);
    let after_cut = fixture.activation(root);

    let branch = fixture.recover(child).expect("the selected child recovers");

    assert!(branch.contains(at_cut));
    assert!(!branch.contains(after_cut));
    assert_eq!(branch.segments()[0].record_ids(), &[at_cut]);
    assert_eq!(branch.segments()[1].record_ids(), &[]);
    assert_eq!(branch.frontier().activations().len(), 1);
}

#[test]
fn branch_recovery_rejects_nonleaf_and_cross_graph_parentage() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let _child = fixture.child(graph, root, Vec::new());
    assert!(matches!(
        fixture.recover(root),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));

    let (other_graph, other_root) = fixture.graph_and_root();
    let foreign_child = fixture.child(other_graph, root, Vec::new());
    assert_ne!(other_root, root);
    assert!(matches!(
        fixture.recover(foreign_child),
        Err(RecoveryFailure::InvalidBranch { .. })
    ));
}

fn consumer_control(
    decisions: Vec<crate::AdmissionRecord>,
    visits: Vec<crate::LoopVisitRecord>,
) -> SelectedControlRecords {
    SelectedControlRecords {
        admission_decisions: decisions,
        loop_visits: visits,
        route_decisions: Vec::new(),
        edge_obligations: Vec::new(),
        join_decisions: Vec::new(),
        terminal_occurrences: Vec::new(),
        group_stops: Vec::new(),
        resolution_facts: Vec::new(),
        waking_results: Vec::new(),
        reuse_decisions: Vec::new(),
        terminal_dispositions: Vec::new(),
        capture_records: Vec::new(),
    }
}

/// One consumer admission naming `activation`, minting `visit` when given.
fn consumer_decision(
    id: RecordId,
    owner: RecordId,
    consumer: &str,
    kind: crate::AdmissionKind,
    anchors: Vec<RecordId>,
    activation: RecordId,
    visit: Option<RecordId>,
) -> crate::AdmissionRecord {
    crate::AdmissionRecord::new(
        id,
        crate::AdmissionParts {
            owner,
            key: crate::AdmissionRecordKey::new(
                owner,
                Name::new(consumer).unwrap(),
                Vec::new(),
                anchors,
            )
            .unwrap(),
            kind,
            alternative: Vec::new(),
            evidence: Vec::new(),
            activation,
            resolved_inputs: RecordId::generate(RecordKind::ResolvedInputSet),
            visit,
        },
    )
    .unwrap()
}

fn consumer_activation(
    owner: RecordId,
    consumer: &str,
    decision: &crate::AdmissionRecord,
    visit: Option<RecordId>,
) -> ActivationRecord {
    ActivationRecord::admitted(
        decision.activation(),
        owner,
        Name::new(consumer).unwrap(),
        decision.id(),
        visit,
        crate::record_encoding::current_timestamp(),
    )
    .unwrap()
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "each refusal of the consumer lineage law beside the lineage it breaks"
)]
fn a_consumer_branch_holds_only_lineage_its_admissions_state() {
    use crate::AdmissionKind::{Again, FirstVisit, When};
    let first = crate::loop_visit_record::tests_support_visit();
    let owner = first.continuation();
    let continuations = HashMap::new();
    let entry_id = RecordId::generate(RecordKind::Activation);
    let decision = || RecordId::generate(RecordKind::AdmissionDecision);
    let entry = consumer_decision(
        decision(),
        owner,
        "attempt",
        FirstVisit,
        Vec::new(),
        entry_id,
        Some(first.id()),
    );
    let again_id = RecordId::generate(RecordKind::Activation);
    let again_decision = decision();
    let second = crate::LoopVisitRecord::next_admitted(
        RecordId::generate(RecordKind::LoopVisit),
        owner,
        &first,
        again_decision,
        crate::record_encoding::current_timestamp(),
    )
    .unwrap();
    let again = consumer_decision(
        again_decision,
        owner,
        "attempt",
        Again,
        vec![entry_id],
        again_id,
        Some(second.id()),
    );
    let activations = vec![
        consumer_activation(owner, "attempt", &entry, Some(first.id())),
        consumer_activation(owner, "attempt", &again, Some(second.id())),
    ];
    let sound = consumer_control(
        vec![entry.clone(), again.clone()],
        vec![first.clone(), second.clone()],
    );
    validate_consumer_lineage(&activations, &sound, &continuations)
        .expect("an entry and its next visit are a sound consumer lineage");

    let refusal = |activations: &[ActivationRecord], control: &SelectedControlRecords| {
        validate_consumer_lineage(activations, control, &continuations)
            .expect_err("the lineage is refused")
            .to_string()
    };
    // The same admission recorded twice, and a different body for its key.
    let duplicate = crate::AdmissionRecord::decode(&entry.to_canonical_bytes()).unwrap();
    assert!(
        refusal(
            &activations,
            &consumer_control(vec![entry.clone(), duplicate], Vec::new())
        )
        .contains("second occurrence")
    );
    let rival = consumer_decision(
        decision(),
        owner,
        "attempt",
        When,
        Vec::new(),
        entry_id,
        None,
    );
    assert!(
        refusal(
            &activations,
            &consumer_control(vec![entry.clone(), rival], Vec::new())
        )
        .contains("divergent")
    );
    // A decision whose Activation is missing; an Activation with no decision.
    assert!(refusal(&activations[..1], &sound).contains("does not name"));
    assert!(
        refusal(
            &activations,
            &consumer_control(vec![entry.clone()], Vec::new())
        )
        .contains("no AdmissionDecision")
    );
    // A visit no decision mints, and one minted out of order.
    let stray = consumer_control(
        vec![entry.clone(), again.clone()],
        vec![
            first.clone(),
            second.clone(),
            crate::loop_visit_record::tests_support_visit(),
        ],
    );
    assert!(refusal(&activations, &stray).contains("not minted"));
    let unordered = consumer_control(vec![again.clone()], vec![second.clone()]);
    assert!(refusal(&activations[1..], &unordered).contains("not minted"));

    // No producer-routed control family belongs to a consumer branch.
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    fixture.activation(root);
    let admission = fixture
        .registry
        .enumerate(Some(RecordKind::Activation))
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    let source =
        ActivationRecord::decode(&fixture.content.load(&admission.digest()).unwrap()).unwrap();
    let disposition = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        source.activation_id(),
        giwri_grammar::Disposition::ExecutionFailed,
    );
    let waking_result = RecordId::generate(RecordKind::WakingResult);
    let route = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &crate::ActivationFate::Terminal(disposition.clone()),
        None,
        None,
        Some(waking_result),
        vec![
            EvaluatedRouteFact::Disposition {
                fate: disposition.id(),
            },
            EvaluatedRouteFact::Attempt { waking_result },
        ],
        RouteDecisionMatch::NoMatch,
        Vec::new(),
        Vec::new(),
    )
    .unwrap();
    let mut routed = consumer_control(Vec::new(), Vec::new());
    routed.route_decisions.push(route);
    assert!(refusal(&[], &routed).contains("producer-routed"));
}

#[test]
fn branch_recovery_ties_selection_evidence_to_exactly_one_matching_resolved_result() {
    for (shape, refusal) in [
        (
            AttemptShape {
                results: 0,
                ..AttemptShape::default()
            },
            "but no admitted WakingResult for Waking",
        ),
        (
            AttemptShape {
                results: 2,
                ..AttemptShape::default()
            },
            "has 2 admitted WakingResults",
        ),
        (
            AttemptShape {
                resolution_elsewhere: true,
                ..AttemptShape::default()
            },
            "but its WakingResult names",
        ),
        (
            AttemptShape {
                classification: TerminalClassification::detailed(
                    crate::DispositionDetail::nonzero_exit(7),
                ),
                ..AttemptShape::default()
            },
            "is not resolved",
        ),
    ] {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let activation = fixture.activation_named(root, "only");
        admit_shaped_attempt_resolution(
            &fixture,
            activation,
            root,
            TerminalOutcome::Exited { code: 7 },
            crate::OutcomeSelectionEvidence::Exit { exit_code: 7 },
            &shape,
        );
        let error = fixture
            .recover(root)
            .expect_err("the selection evidence is not tied to its attempt");
        assert!(
            error.to_string().contains(refusal),
            "expected {refusal:?}, got: {error}"
        );
    }
}

/// A substitution with a selected outcome under each way its provenance can
/// fail to carry that outcome.
fn substituted_outcome_recovery(
    source_outcome: Option<&str>,
    admit_source: bool,
    admit_hit: bool,
    outcome: Option<&str>,
) -> Result<(), String> {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let activation = fixture.activation(root);
    let child = fixture.child(graph, root, vec![activation]);
    let child_typed = execution_continuation_id(child);
    let source_id = RecordId::generate(RecordKind::ActivationResolution);
    let mut source = ActivationResolution::new(
        source_id,
        ActivationId::generate(),
        Basis::Substitution(RecordId::generate(RecordKind::ActivationResolution)),
        Vec::new(),
    );
    if let Some(outcome) = source_outcome {
        source = source.with_outcome(Name::new(outcome).unwrap());
    }
    if admit_source {
        fixture.admit(
            source_id,
            ActivationResolution::DOMAIN,
            &source.to_canonical_bytes(),
        );
    }
    let mut cut = Vec::new();
    if admit_hit {
        let reuse_id = RecordId::generate(RecordKind::ReuseDecision);
        let key_digest = ContentDigest::compute(DigestDomain::ReuseKey, b"branch reuse key");
        let reuse = ReuseDecision::new(
            reuse_id,
            ActivationId::from_uuid(activation.as_uuid()).unwrap(),
            Some(ReuseKey::of_recorded(&key_digest.to_string()).unwrap()),
            ReuseAnswer::Hit {
                source: source_id,
                witnesses: 1,
            },
        )
        .in_continuation(child_typed);
        fixture.admit(reuse_id, ReuseDecision::DOMAIN, &reuse.to_canonical_bytes());
        cut.push(reuse_id);
    }
    let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let mut substituted = ActivationResolution::of_substitution(
        resolution_id,
        ActivationId::from_uuid(activation.as_uuid()).unwrap(),
        source_id,
        Vec::new(),
    );
    if let Some(outcome) = outcome {
        substituted = substituted.with_outcome(Name::new(outcome).unwrap());
    }
    let substituted = substituted.in_continuation(child_typed);
    fixture.admit(
        resolution_id,
        ActivationResolution::DOMAIN,
        &substituted.to_canonical_bytes(),
    );
    cut.push(resolution_id);
    let grandchild = fixture.child(graph, child, cut);
    fixture
        .recover(grandchild)
        .map(drop)
        .map_err(|failure| failure.to_string())
}

#[test]
fn branch_recovery_refuses_a_substituted_outcome_it_cannot_trace() {
    for (source_outcome, admit_source, admit_hit, refusal) in [
        (
            Some("accepted"),
            true,
            true,
            "without recorded selector and exit-code evidence",
        ),
        (None, false, true, "has no admitted source"),
        (
            Some("accepted"),
            true,
            false,
            "no matching admitted hit decision",
        ),
    ] {
        let failure =
            substituted_outcome_recovery(source_outcome, admit_source, admit_hit, Some("accepted"))
                .expect_err("a substituted outcome without provenance is refused");
        assert!(
            failure.contains(refusal),
            "expected {refusal:?}, got: {failure}"
        );
    }
}

/// A substitution that selects no outcome has nothing to trace, so neither
/// a missing hit nor a missing historical source refuses it.
#[test]
fn branch_recovery_keeps_an_outcome_free_substitution_without_its_hit_or_source() {
    assert_eq!(
        substituted_outcome_recovery(None, true, false, None),
        Ok(())
    );
    assert_eq!(
        substituted_outcome_recovery(None, false, true, None),
        Ok(())
    );
}

#[test]
fn branch_ownership_refuses_undecodable_group_results_and_member_claims() {
    for kind in [RecordKind::GroupResult, RecordKind::MemberClaim] {
        let fixture = BranchFixture::new();
        let (_graph, _root) = fixture.graph_and_root();
        let malformed = RecordId::generate(kind);
        fixture.admit(malformed, DigestDomain::FileContent, b"not a record body");
        let admissions = fixture
            .registry
            .enumerate(None)
            .expect("the fixture registry enumerates all admitted records");
        assert!(matches!(
            BranchOwnership::read(&fixture.content, &admissions),
            Err(RecoveryFailure::Undecodable { record, .. }) if record == malformed
        ));
    }
}

#[test]
fn a_consumer_fact_stating_another_identity_is_refused_as_that_mismatch() {
    let fixture = BranchFixture::new();
    let (_graph, root) = fixture.graph_and_root();
    let body = crate::ExhaustionRecord::new(
        RecordId::generate(RecordKind::Exhaustion),
        root,
        root,
        Name::new("review").unwrap(),
        RecordId::generate(RecordKind::LoopVisit),
    )
    .unwrap();
    let admitted = RecordId::generate(RecordKind::Exhaustion);
    fixture.admit(
        admitted,
        crate::ExhaustionRecord::DOMAIN,
        &body.to_canonical_bytes(),
    );
    let admissions = fixture
        .registry
        .enumerate(None)
        .expect("the fixture registry enumerates all admitted records");
    let failure = BranchOwnership::read(&fixture.content, &admissions)
        .expect_err("the body states another identity");
    assert!(
        failure
            .to_string()
            .contains("contains a body stating identity"),
        "{failure}"
    );
}
