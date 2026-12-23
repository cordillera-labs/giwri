use super::*;
use crate::activation::{ActivationPlan, AttemptCoordinates};
use crate::attribution_fixture::fixture_project;
use crate::exec_records::{
    ActivationResolution, Basis, CleanupOutcome, EvidenceRetention, WakingAdmissions, WakingResult,
    record_terminal,
};
use crate::execution_specimen::{Project, ambiguously, name, runtime_of, shell, summon};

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
use giwri_grammar::{AmbiguousRetry, BindingKind, Name, ViewPath};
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

fn loop_scoped_activation(
    continuation: RecordId,
    summon: &str,
    visit: RecordId,
) -> ActivationRecord {
    ActivationRecord::admitted(
        RecordId::generate(RecordKind::Activation),
        continuation,
        Name::new(summon).unwrap(),
        RecordId::generate(RecordKind::AdmissionDecision),
        Some(visit),
        crate::record_encoding::current_timestamp(),
    )
    .unwrap()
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
                concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n"),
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
                concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n"),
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

/// Row two. A Waking whose terminal group never finalized is ambiguous,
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

/// Row three. A terminal result that does not settle its Activation records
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

/// Row four. A satisfied attempt resolves its Activation for downstream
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

/// Row four's sibling. An Activation resolved by exact substitution is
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

/// Row five. A terminal disposition with no resolution beside it is terminal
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
                concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n[capture]\ninclude = [\"ritual.toml\"]\n"),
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
        // A frozen Activation carries the decision that admitted it and the
        // input set that decision joins, as a real child cut does.
        let admitted: HashSet<RecordId> = self
            .registry
            .enumerate(None)
            .expect("the fixture registry enumerates")
            .iter()
            .map(RegisteredRecord::id)
            .collect();
        let companions: Vec<RecordId> = frontier
            .iter()
            .filter(|id| id.kind() == RecordKind::Activation)
            .flat_map(|id| [fixture_decision(*id), fixture_input_set(*id)])
            .filter(|id| admitted.contains(id))
            .collect();
        frontier.extend(companions);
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

    /// One Activation of `summon` under `owner`, admitted by its own
    /// `AdmissionDecision` in the same registry transaction.
    fn activation_named(&self, owner: RecordId, summon: &str) -> RecordId {
        let id = RecordId::generate(RecordKind::Activation);
        // A fresh anchor keeps every fixture admission's key distinct.
        let anchor = RecordId::generate(RecordKind::Activation);
        let decision = consumer_decision(
            fixture_decision(id),
            owner,
            summon,
            crate::AdmissionKind::When,
            vec![anchor],
            id,
            None,
        );
        let activation = consumer_activation(owner, summon, &decision, None);
        let inputs = fixture_input_set(id);
        self.admit(
            inputs,
            ResolvedInputSet::DOMAIN,
            &input_set_body(
                inputs,
                ActivationId::from_uuid(id.as_uuid()).unwrap(),
                Some(owner),
            ),
        );
        self.admit(
            decision.id(),
            crate::AdmissionRecord::DOMAIN,
            &decision.to_canonical_bytes(),
        );
        self.admit(
            id,
            ActivationRecord::DOMAIN,
            &activation.to_canonical_bytes(),
        );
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
    let input_set = fixture_input_set(activation_record);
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
        recovered.root_continuation_record().id(),
        Name::new("review").unwrap(),
        None,
        2,
        crate::record_encoding::current_timestamp(),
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
fn branch_recovery_refuses_undecodable_execution_segment_families() {
    let cases = [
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
        (RecordKind::LoopVisit, DigestDomain::LoopVisit),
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
        None,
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

    let malformed = BranchFixture::new();
    let (graph_id, malformed_root) =
        malformed.graph_and_root_with_configuration(&configuration, false);
    let registered = malformed.registry.enumerate(None).unwrap();
    let body_for = |id| {
        let record = registered.iter().find(|record| record.id() == id).unwrap();
        malformed.content.load(&record.digest()).unwrap()
    };
    let graph = GraphInstanceRecord::decode(&body_for(graph_id)).unwrap();
    let root = ExecutionContinuationRecord::decode(&body_for(malformed_root)).unwrap();
    let invocation = crate::InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &graph,
        &root,
        &configuration,
    )
    .unwrap();
    let valid = CanonicalJson::parse(&invocation.to_canonical_bytes()).unwrap();
    let malformed_body = CanonicalJson::object_of_distinct_members(
        valid
            .members()
            .unwrap()
            .iter()
            .map(|(name, value)| {
                if name == "arguments" {
                    (
                        name.clone(),
                        CanonicalJson::array(vec![CanonicalJson::string("not-an-argument")]),
                    )
                } else {
                    (name.clone(), value.clone())
                }
            })
            .collect(),
    )
    .to_canonical_bytes();
    malformed.admit(
        invocation.id(),
        crate::InvocationValuesRecord::DOMAIN,
        &malformed_body,
    );
    malformed.activation(malformed_root);
    assert!(
        malformed.recover(malformed_root).is_err(),
        "a malformed admitted InvocationValues body is refused during recovery"
    );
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
        graph.normalized_ritual(),
        graph.normalized_fault_overlay(),
        graph.normalized_run_metadata(),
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
        graph.normalized_ritual(),
        graph.normalized_fault_overlay(),
        graph.normalized_run_metadata(),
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
    assert_eq!(
        first.segments()[0].record_ids(),
        &[
            ancestor_activation,
            fixture_decision(ancestor_activation),
            fixture_input_set(ancestor_activation)
        ]
    );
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

/// Y1 for every family a group occurrence and an admission write: the
/// writer, not the shared scope continuation of the key, places the record,
/// so a sibling resume never sees another sibling's decision, group result or
/// member claim, though both keys name the same root.
#[test]
fn sibling_resumes_do_not_share_decisions_group_results_or_member_claims() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let common_anchor = fixture.activation(root);
    let left = fixture.child(graph, root, vec![common_anchor]);
    let right = fixture.child(graph, root, vec![common_anchor]);
    let member = fixture.activation(left);
    let key = crate::GroupStopKey::new(
        root,
        Name::new("test_shards").unwrap(),
        Vec::new(),
        vec![common_anchor],
    )
    .unwrap();
    let claim = crate::MemberClaimRecord::new(
        RecordId::generate(RecordKind::MemberClaim),
        left,
        key.clone(),
        member,
        crate::MemberClaim::Launch,
    )
    .unwrap();
    fixture.admit(
        claim.id(),
        crate::MemberClaimRecord::DOMAIN,
        &claim.to_canonical_bytes(),
    );
    let result = crate::GroupResultRecord::new(
        RecordId::generate(RecordKind::GroupResult),
        left,
        key,
        vec![member],
        vec![Name::new("pass").unwrap()],
        None,
    )
    .unwrap();
    fixture.admit(
        result.id(),
        crate::GroupResultRecord::DOMAIN,
        &result.to_canonical_bytes(),
    );

    let left_branch = fixture.recover(left).expect("the writing sibling recovers");
    let right_branch = fixture.recover(right).expect("the other sibling recovers");
    for record in [fixture_decision(member), claim.id(), result.id()] {
        assert!(left_branch.contains(record), "{record}");
        assert!(!right_branch.contains(record), "{record}");
    }
    for shared in [common_anchor, fixture_decision(common_anchor)] {
        assert!(left_branch.contains(shared));
        assert!(right_branch.contains(shared));
    }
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
        group_stops: Vec::new(),
        resolution_facts: vec![facts],
        waking_results: Vec::new(),
        reuse_decisions: Vec::new(),
        resolved_input_sets: Vec::new(),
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
    assert_eq!(
        branch.segments()[0].record_ids(),
        &[at_cut, fixture_decision(at_cut), fixture_input_set(at_cut)]
    );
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
fn branch_ownership_refuses_undecodable_execution_records() {
    for kind in [
        RecordKind::Activation,
        RecordKind::Waking,
        RecordKind::RuntimeResolution,
        RecordKind::GroupResult,
        RecordKind::MemberClaim,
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
fn branch_ownership_refuses_an_activation_body_admitted_under_another_identity() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let actual = loop_scoped_activation(root, "review", RecordId::generate(RecordKind::LoopVisit));
    let admitted = RecordId::generate(RecordKind::Activation);
    fixture.admit(
        admitted,
        ActivationRecord::DOMAIN,
        &actual.to_canonical_bytes(),
    );
    let admissions = fixture.registry.enumerate(None).unwrap();
    let failure = BranchOwnership::read(&fixture.content, &admissions)
        .expect_err("an admission must name the identity in its body");
    assert!(
        failure
            .to_string()
            .contains("contains a body stating identity"),
        "{failure}"
    );
}

#[test]
fn branch_ownership_refuses_waking_and_runtime_bodies_with_foreign_identities() {
    let source = BranchFixture::new();
    let (_, root) = source.graph_and_root();
    let activation = source.activation(root);
    admit_attempt_resolution(
        &source,
        activation,
        root,
        TerminalOutcome::Exited { code: 0 },
        crate::OutcomeSelectionEvidence::Exit { exit_code: 0 },
    );
    for (kind, domain) in [
        (RecordKind::Waking, Waking::DOMAIN),
        (RecordKind::RuntimeResolution, RuntimeResolution::DOMAIN),
    ] {
        let registered = source.registry.enumerate(Some(kind)).unwrap()[0];
        let body = source.content.load(&registered.digest()).unwrap();
        let fixture = BranchFixture::new();
        let foreign = RecordId::generate(kind);
        fixture.admit(foreign, domain, &body);
        let admissions = fixture.registry.enumerate(None).unwrap();
        let failure = BranchOwnership::read(&fixture.content, &admissions)
            .expect_err("a valid body cannot be admitted under a foreign identity");
        assert!(
            failure
                .to_string()
                .contains("contains a body stating identity"),
            "{kind:?}: {failure}"
        );
    }
}

#[test]
fn branch_pin_reader_refuses_damaged_and_misattributed_root_bodies() {
    let fixture = BranchFixture::new();
    let (graph, root) = fixture.graph_and_root();
    let snapshot = fixture.registry.enumerate(None).unwrap();
    let mut by_id: HashMap<_, _> = snapshot
        .iter()
        .map(|record| (record.id(), *record))
        .collect();
    let root_body = fixture.content.load(&by_id[&root].digest()).unwrap();
    let continuation = ExecutionContinuationRecord::decode(&root_body).unwrap();
    let continuations = HashMap::from([(root, continuation)]);
    let graph_body = fixture.content.load(&by_id[&graph].digest()).unwrap();
    let graph_record = GraphInstanceRecord::decode(&graph_body).unwrap();

    let malformed_graph = fixture
        .content
        .preserve(GraphInstanceRecord::DOMAIN, b"{}")
        .unwrap()
        .digest();
    by_id.insert(graph, RegisteredRecord::new(graph, malformed_graph));
    assert!(
        matches!(read_branch_pins(&fixture.content, root, &continuations, &by_id), Err(RecoveryFailure::Undecodable { record, .. }) if record == graph)
    );

    let other = BranchFixture::new();
    let (other_graph, _) = other.graph_and_root();
    let other_record = other.registry.lookup(other_graph).unwrap().unwrap();
    let other_body = other.content.load(&other_record.digest()).unwrap();
    let foreign = fixture
        .content
        .preserve(GraphInstanceRecord::DOMAIN, &other_body)
        .unwrap()
        .digest();
    by_id.insert(graph, RegisteredRecord::new(graph, foreign));
    assert!(
        read_branch_pins(&fixture.content, root, &continuations, &by_id)
            .err()
            .unwrap()
            .to_string()
            .contains("contains a body stating identity")
    );

    let valid_graph = fixture
        .content
        .preserve(GraphInstanceRecord::DOMAIN, &graph_body)
        .unwrap()
        .digest();
    by_id.insert(graph, RegisteredRecord::new(graph, valid_graph));
    let capture = graph_record.admission_capture();
    let malformed_capture = fixture
        .content
        .preserve(CaptureRecord::DOMAIN, b"{}")
        .unwrap()
        .digest();
    by_id.insert(capture, RegisteredRecord::new(capture, malformed_capture));
    assert!(
        matches!(read_branch_pins(&fixture.content, root, &continuations, &by_id), Err(RecoveryFailure::Undecodable { record, .. }) if record == capture)
    );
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

/// The `AdmissionDecision` that admits a fixture Activation.
fn fixture_decision(activation: RecordId) -> RecordId {
    RecordId::new(RecordKind::AdmissionDecision, activation.as_uuid()).unwrap()
}

/// The `ResolvedInputSet` a fixture Activation's admission joins.
fn fixture_input_set(activation: RecordId) -> RecordId {
    RecordId::new(RecordKind::ResolvedInputSet, activation.as_uuid()).unwrap()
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
            resolved_inputs: fixture_input_set(activation),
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

fn consumer_control(
    decisions: Vec<crate::AdmissionRecord>,
    visits: Vec<crate::LoopVisitRecord>,
) -> SelectedControlRecords {
    SelectedControlRecords {
        admission_decisions: decisions,
        loop_visits: visits,
        group_stops: Vec::new(),
        resolution_facts: Vec::new(),
        waking_results: Vec::new(),
        reuse_decisions: Vec::new(),
        resolved_input_sets: Vec::new(),
    }
}

#[test]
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
    let second = crate::LoopVisitRecord::next(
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
    validate_lineage(&activations, &sound, &continuations, owner)
        .expect("an entry and its next visit are a sound consumer lineage");

    let refusal = |activations: &[ActivationRecord], control: &SelectedControlRecords| {
        validate_lineage(activations, control, &continuations, owner)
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
    // A visit keyed under any continuation but the lineage's root.
    let elsewhere = RecordId::generate(RecordKind::ExecutionContinuation);
    assert!(
        validate_lineage(&activations, &sound, &continuations, elsewhere)
            .expect_err("the visit is keyed under another root")
            .to_string()
            .contains("not the lineage's root")
    );
}

/// A whole recovery refuses a branch whose lineage its admissions do not
/// state: here, a well-formed visit no decision minted.
#[test]
fn branch_recovery_refuses_a_visit_no_admission_minted() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let recovered = fixture.recover(root).unwrap();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        recovered.graph_instance_record(),
        recovered.root_continuation_record(),
        recovered.root_continuation_record().id(),
        Name::new("review").unwrap(),
        None,
        2,
        crate::record_encoding::current_timestamp(),
    )
    .unwrap();
    fixture.admit(
        visit.id(),
        DigestDomain::LoopVisit,
        &visit.to_canonical_bytes(),
    );
    let error = fixture
        .recover(root)
        .expect_err("an unminted visit is refused");
    assert!(error.to_string().contains("not minted"), "{error}");
}

/// A well-formed stdio fact is classified by what it names: a fragment
/// naming no recorded Waking joins nothing and changes no lifecycle.
#[test]
fn branch_recovery_classifies_a_well_formed_stdio_fact() {
    let fixture = BranchFixture::new();
    let (_, root) = fixture.graph_and_root();
    let stream = crate::StreamFact::new(
        crate::CaptureRetention::Discard,
        true,
        false,
        0,
        0,
        None,
        None,
    );
    let fragment = crate::stdio_fragment::StdioFragment::new(
        RecordId::generate(RecordKind::StdioFragment),
        giwri_domain::WakingId::generate(),
        &crate::StdioFacts::new(stream.clone(), stream),
    );
    fixture.admit(
        fragment.id(),
        DigestDomain::StdioFragment,
        &fragment.to_canonical_bytes(),
    );
    let recovered = fixture
        .recover(root)
        .expect("an unjoined fragment is inert");
    assert_eq!(recovered.frontier().unresolved().count(), 0);
}

/// One guarded reader and its classifier, both admitted in one occurrence,
/// the classifier settled with the outcome set `{pick}`.
struct GuardedReader {
    classifier: crate::AdmissionRecord,
    reader: crate::AdmissionRecord,
    classification: ActivationResolutionFacts,
}

impl GuardedReader {
    fn new() -> Self {
        let owner = crate::loop_visit_record::tests_support_visit().continuation();
        let classifier_id = RecordId::generate(RecordKind::Activation);
        let reader_id = RecordId::generate(RecordKind::Activation);
        let admit = |consumer, activation| {
            consumer_decision(
                RecordId::generate(RecordKind::AdmissionDecision),
                owner,
                consumer,
                crate::AdmissionKind::When,
                Vec::new(),
                activation,
                None,
            )
        };
        let resolution = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            ActivationId::from_uuid(classifier_id.as_uuid()).unwrap(),
            Basis::Waking(WakingId::generate()),
            Vec::new(),
        )
        .with_outcome_set(
            std::collections::BTreeSet::from([Name::new("pick").unwrap()]),
            crate::OutcomeSelectionEvidence::Exit { exit_code: 0 },
        );
        Self {
            classifier: admit("classify", classifier_id),
            reader: admit("join", reader_id),
            classification: ActivationResolutionFacts::decode(&resolution.to_canonical_bytes())
                .unwrap(),
        }
    }

    /// The reader's recorded input set: one position guarded by `proof`.
    fn set(&self, proof: crate::InputGuardProof) -> ResolvedInputSet {
        let id = self.reader.resolved_inputs();
        let activation = ActivationId::from_uuid(self.reader.activation().as_uuid()).unwrap();
        let body = CanonicalJson::object_of_distinct_members(vec![
            (
                "activation".to_owned(),
                CanonicalJson::string(activation.to_string()),
            ),
            ("id".to_owned(), CanonicalJson::string(id.to_string())),
            ("inputs".to_owned(), CanonicalJson::array(Vec::new())),
            ("schema".to_owned(), CanonicalJson::integer(1)),
        ])
        .to_canonical_bytes();
        let pin = if proof.selected {
            crate::AdmittedInput::Value {
                fact: RecordId::generate(RecordKind::Activation),
                resolution: crate::consumer_admission::InputResolution::SameVisit,
                guard: Some(proof),
            }
        } else {
            crate::AdmittedInput::Absent { guard: Some(proof) }
        };
        ResolvedInputSet::decode(&body)
            .unwrap()
            .with_admission(vec![pin])
            .unwrap()
    }

    /// The proof the classification states: selected, for `pick`.
    fn proof(&self) -> crate::InputGuardProof {
        crate::InputGuardProof {
            classifier: self.classifier.activation(),
            classification: self.classification.id(),
            label: Name::new("pick").unwrap(),
            selected: true,
        }
    }

    fn control(
        &self,
        decisions: Vec<crate::AdmissionRecord>,
        proof: crate::InputGuardProof,
    ) -> SelectedControlRecords {
        let mut control = consumer_control(decisions, Vec::new());
        control.resolution_facts = vec![self.classification.clone()];
        control.resolved_input_sets = vec![self.set(proof)];
        control
    }

    fn verdict(&self, proof: crate::InputGuardProof) -> Result<(), String> {
        guard_verdict(&self.control(vec![self.classifier.clone(), self.reader.clone()], proof))
    }
}

fn guard_verdict(control: &SelectedControlRecords) -> Result<(), String> {
    validate_guard_proofs(control).map_err(|failure| failure.to_string())
}

#[test]
fn a_recovered_guard_proof_states_its_classifiers_own_classification() {
    let guarded = GuardedReader::new();
    assert_eq!(guarded.verdict(guarded.proof()), Ok(()));
    // An unselected label the outcome set does not carry is proven too.
    let elsewhere = crate::InputGuardProof {
        label: Name::new("elsewhere").unwrap(),
        selected: false,
        ..guarded.proof()
    };
    assert_eq!(guarded.verdict(elsewhere), Ok(()));
    // A decision whose input set is not in the cut proves nothing here.
    let unrecorded = consumer_control(vec![guarded.reader.clone()], Vec::new());
    assert_eq!(guard_verdict(&unrecorded), Ok(()));

    // A forged classification: some other resolution than the classifier's.
    let forged = crate::InputGuardProof {
        classification: RecordId::generate(RecordKind::ActivationResolution),
        ..guarded.proof()
    };
    let refusal = guarded.verdict(forged).unwrap_err();
    assert!(refusal.contains("not the recorded resolution"), "{refusal}");

    // A classifier with no admission, or admitted in another occurrence.
    let alone = guarded.control(vec![guarded.reader.clone()], guarded.proof());
    let refusal = guard_verdict(&alone).unwrap_err();
    assert!(refusal.contains("reader's occurrence"), "{refusal}");
    let owner = guarded.classifier.owner();
    let elsewhere = crate::AdmissionRecord::new(
        guarded.classifier.id(),
        crate::AdmissionParts {
            owner,
            key: crate::AdmissionRecordKey::new(
                owner,
                Name::new("classify").unwrap(),
                vec![RecordId::generate(RecordKind::LoopVisit)],
                Vec::new(),
            )
            .unwrap(),
            kind: crate::AdmissionKind::When,
            alternative: Vec::new(),
            evidence: Vec::new(),
            activation: guarded.classifier.activation(),
            resolved_inputs: guarded.classifier.resolved_inputs(),
            visit: None,
        },
    )
    .unwrap();
    let apart = guarded.control(vec![elsewhere, guarded.reader.clone()], guarded.proof());
    let refusal = guard_verdict(&apart).unwrap_err();
    assert!(refusal.contains("reader's occurrence"), "{refusal}");

    // A tampered membership: unselected although the outcome set carries it.
    let tampered = crate::InputGuardProof {
        selected: false,
        ..guarded.proof()
    };
    let refusal = guarded.verdict(tampered).unwrap_err();
    assert!(refusal.contains("outcome set"), "{refusal}");
}
