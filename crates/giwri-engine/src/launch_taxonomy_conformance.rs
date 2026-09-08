//! The four launch-phase states, exercised separately and compared.
//!
//! `docs/control-execution-semantics.md` §"Launch-phase taxonomy" states the
//! table this file measures, and says why it matters:
//!
//! ```text
//! state                            Waking?  WakingResult?
//! pre-Waking refusal / staging     no       no
//! authorized, known never launched yes      yes, never_launched
//! authorized, outcome missing      yes      no
//! authorized, terminal result      yes      yes
//! ```
//!
//! > **They are not interchangeable failure spellings.**
//!
//! The individual behaviors are already proven where they live —
//! [`crate::waking`] proves that a staging failure starts no process,
//! [`crate::instance_recovery`] proves that a Waking with no result is
//! ambiguous rather than failed. What none of them proves is the *taxonomy*:
//! that the four are four, that each one's durable record shape is its own, and
//! that no state is reachable by reading an incidental observation instead of an
//! authority record. A collapse of any two spellings would leave every existing
//! test green.
//!
//! That is backlog item 21 in
//! `docs/architecture-test-contract-assessment.md`, and it is why this file
//! asserts each case's three negatives as loudly as its one positive.
//!
//! # Anti-vacuity
//!
//! Every case reopens the project and counts the `Waking` and `WakingResult`
//! families that are actually on disk, rather than reading what the executor
//! returned. [`the_four_states_are_four`] then requires the four signatures to
//! be pairwise distinct, so an implementation that merged, say, known
//! non-launch into ordinary failure could not satisfy it.

use crate::activation::ActivationPlan;
use crate::exec_records::{Waking, WakingResultEvidence};
use crate::execution_specimen::{
    FINALIZATION, Project, ambiguously, name, runtime_of, shell, summon,
};
use crate::instance_recovery::{FrontierState, recorded_family};
use crate::terminal::{AttemptOutcome, DetailCode};
use crate::view_assembly::{BoundScope, ViewSpec};
use crate::waking::ExecutionFailure;
use giwri_definition::{BindingKind, ViewPath};
use giwri_domain::{ActivationId, ExecutionContinuationId, RecordId, RecordKind, WakingId};
use std::collections::BTreeSet;

/// What one launch-phase case left on disk, read back after a restart.
///
/// This is the whole vocabulary of the taxonomy: how many authorizations exist,
/// how many terminal facts exist, and — only when a terminal fact does exist —
/// whether it says the payload never started. Nothing here consults an
/// incidental observation, because the taxonomy is not allowed to be decided by
/// one.
#[derive(Debug, PartialEq, Eq)]
struct Durable {
    wakings: usize,
    results: usize,
    /// The registered detail codes the terminal facts state, which is how the
    /// second and fourth rows differ while both carrying one of each record.
    details: Vec<Option<&'static str>>,
}

impl Durable {
    /// Reads the two families out of a reopened project.
    fn of(project: &Project) -> Self {
        project.with(|open| {
            let wakings = recorded_family(
                open.content(),
                open.registry(),
                RecordKind::Waking,
                Waking::decode,
            )
            .expect("the authorizations read back");
            let results = recorded_family(
                open.content(),
                open.registry(),
                RecordKind::WakingResult,
                WakingResultEvidence::decode,
            )
            .expect("the terminal facts read back");
            Self {
                details: results
                    .iter()
                    .map(|result| result.detail().map(DetailCode::keyword))
                    .collect(),
                wakings: wakings.len(),
                results: results.len(),
            }
        })
    }
}

/// The one plan whose execution view cannot be assembled: a `read` scope with
/// no resolved value behind it. Refusal happens before any authority exists,
/// which is the definition of the first row.
fn unstageable() -> ActivationPlan {
    let body = "command = [\"/bin/true\"]\n";
    ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(body),
        &runtime_of(body),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            BindingKind::Read,
            ViewPath::new("/input").expect("an absolute view path"),
        )]),
    )
}

/// The one plan naming a program that is not there. The host refuses the
/// launch under an already-authoritative Waking, which is the second row.
fn unstartable() -> ActivationPlan {
    let body = "command = [\"/giwri/no/such/program\"]\n";
    ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(body),
        &runtime_of(body),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            BindingKind::Create,
            ViewPath::new("/dist").expect("an absolute view path"),
        )]),
    )
}

/// Row one. A refusal before Waking authority mints nothing to remember that
/// nothing was authorized.
#[test]
fn a_pre_waking_refusal_authorizes_no_attempt_and_records_no_waking() {
    let project = Project::new();
    let plan = unstageable();

    let failure = project.run(&plan).expect_err("the view is unassemblable");

    assert!(matches!(failure, ExecutionFailure::Staging(_)));
    assert!(
        !failure.may_have_executed(),
        "a refusal before authority cannot have run a payload"
    );
    assert_eq!(
        Durable::of(&project),
        Durable {
            wakings: 0,
            results: 0,
            details: Vec::new(),
        },
    );
    assert_eq!(
        project.frontier().of(plan.activation()),
        &FrontierState::NoAttemptAuthorized,
    );
}

/// Row two. A payload the host cannot start is *known* not to have started, so
/// it is an ordinary terminal fact rather than the ambiguous state.
#[test]
fn an_authorized_launch_the_host_refuses_is_a_known_never_launched_result() {
    let project = Project::new();
    let plan = unstartable();

    let attempt = project
        .run(&plan)
        .expect("the engine observed that no process started");

    let outcome = attempt.result().outcome();
    assert!(
        matches!(outcome, AttemptOutcome::NeverLaunched(_)),
        "the outcome states the payload definitely did not start: {outcome:?}"
    );
    assert_eq!(
        Durable::of(&project),
        Durable {
            wakings: 1,
            results: 1,
            details: vec![Some("spawn_failed")],
        },
    );
    assert!(
        !matches!(
            project.frontier().of(plan.activation()),
            FrontierState::Ambiguous(_)
        ),
        "a known non-launch is not consulted through ambiguous_retry",
    );
}

/// Row three. A Waking whose result never became durable is potentially
/// executed, and no absence of a start or exit observation is allowed to say
/// otherwise.
#[test]
fn an_authorized_waking_with_no_result_is_potentially_executed() {
    let project = Project::new();
    let plan = shell("exit 0", "");
    let waking = ambiguously(&project, &plan);

    assert_eq!(
        Durable::of(&project),
        Durable {
            wakings: 1,
            results: 0,
            details: Vec::new(),
        },
    );
    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    let decision = state
        .ambiguity()
        .expect("the attempt is ambiguous rather than failed");
    assert_eq!(decision.ambiguous().waking(), waking);
    assert!(
        !state.is_terminal(),
        "absence of an exit observation proves nothing stronger: {state}"
    );
    assert!(state.to_string().contains("may have executed"));
}

/// Row four. A real process with a real exit leaves a known terminal fact —
/// and that fact is about the *attempt*, not automatically about the
/// Activation's semantic fate.
#[test]
fn an_authorized_attempt_that_reported_has_a_known_terminal_fact() {
    let project = Project::new();
    let plan = shell("exit 0", "");

    let attempt = project.run(&plan).expect("the attempt completed");

    assert!(
        !matches!(attempt.result().outcome(), AttemptOutcome::NeverLaunched(_)),
        "a real process really started"
    );
    assert_eq!(
        Durable::of(&project),
        Durable {
            wakings: 1,
            results: 1,
            details: vec![None],
        },
    );
    assert!(
        !matches!(
            project.frontier().of(plan.activation()),
            FrontierState::Ambiguous(_) | FrontierState::NoAttemptAuthorized
        ),
        "a reported attempt is neither unauthorized nor unknown",
    );
}

/// The taxonomy claim itself: the four rows have four distinct durable
/// signatures. Two spellings of one state would fail here and nowhere else.
#[test]
fn the_four_states_are_four() {
    let refused = Project::new();
    refused
        .run(&unstageable())
        .expect_err("the view is unassemblable");

    let never = Project::new();
    never
        .run(&unstartable())
        .expect("the engine observed that no process started");

    let unknown = Project::new();
    let unknown_plan = shell("exit 0", "");
    ambiguously(&unknown, &unknown_plan);

    let reported = Project::new();
    reported
        .run(&shell("exit 0", ""))
        .expect("the attempt completed");

    let signatures: Vec<Durable> = [&refused, &never, &unknown, &reported]
        .into_iter()
        .map(Durable::of)
        .collect();
    let distinct: BTreeSet<String> = signatures.iter().map(|row| format!("{row:?}")).collect();
    assert_eq!(
        distinct.len(),
        4,
        "each launch-phase state must have its own durable shape: {signatures:?}"
    );
}

/// The interruption that produces row three stops at the terminal group's
/// barrier, so the state under test is one the engine can really be left in
/// rather than one this file constructed.
#[test]
fn the_unknown_row_comes_from_a_real_interruption_at_the_terminal_boundary() {
    let project = Project::new();
    let plan = shell("exit 0", "");

    let failure = project
        .interrupted(&plan, FINALIZATION, 4)
        .expect_err("the terminal group could not be recorded");

    assert!(failure.may_have_executed());
    let waking: WakingId = failure
        .ambiguous_waking()
        .expect("the Waking was authoritative before observation was lost");
    project.with(|open| {
        let wakings = recorded_family(
            open.content(),
            open.registry(),
            RecordKind::Waking,
            Waking::decode,
        )
        .expect("the authorization read back");
        assert_eq!(wakings.len(), 1);
        assert_eq!(wakings[0].waking(), waking);
    });
}
