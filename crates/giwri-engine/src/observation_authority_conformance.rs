//! Observation is not authority, exercised across every family that can
//! produce an observation without producing an authority record.
//!
//! `docs/state-transition-and-dataflow-semantics.md` states the law:
//!
//! > **Observation is not authority. Preserving observed bytes makes them
//! > durable evidence; only the appropriate authoritative record gives them
//! > historical or semantic standing.**
//!
//! `docs/persistence-schema-freeze-requirements.md` names the four things an
//! observation is specifically not allowed to manufacture on its own: a
//! successful result, a resolved output, a resource-limit cause, and an
//! external-effect outcome.
//!
//! Pieces of that are proven where each family lives — [`crate::harvest`] knows
//! scratch is not a product, [`crate::slot_observation`] knows an unreadable
//! path is infrastructure rather than a contract outcome. What none of them
//! proves is the law across families: that the *presence of bytes* never routes
//! anywhere by itself, whichever path put them there. That is backlog item 22
//! in `docs/architecture-test-contract-assessment.md`.
//!
//! # Anti-vacuity
//!
//! Every case here establishes its precondition before asserting an absence.
//! Bytes really are preserved, processes really do exit zero, payloads really do
//! write files — and each case asserts that the evidence it created is
//! genuinely present before requiring that it confers nothing. An assertion
//! that nothing followed from nothing would pass in an engine that had lost the
//! ability to record anything at all.
//!
//! # What this file cannot exercise
//!
//! The law's telemetry clause has no durable family in V1, and its
//! resource-limit clause waits on `EffectiveResourceCeilings`. Both are recorded
//! as gaps in the assessment rather than papered over with a fixture that would
//! assert them against nothing.

use crate::exec_records::ActivationResolutionFacts;
use crate::execution_specimen::{Project, shell};
use crate::instance_recovery::{FrontierState, recorded_family};
use giwri_definition::Disposition;
use giwri_domain::{DigestDomain, RecordKind};
use giwri_store::ContentStore;

/// Every `ActivationResolution` the reopened project holds. A semantic value
/// exists exactly when one of these does, so counting them is how each case
/// below asks whether an observation manufactured one.
fn resolutions(project: &Project) -> Vec<ActivationResolutionFacts> {
    project.with(|open| {
        recorded_family(
            open.content(),
            open.registry(),
            RecordKind::ActivationResolution,
            ActivationResolutionFacts::decode,
        )
        .expect("the resolutions read back")
    })
}

/// Bytes in the store are evidence. Without the record family that owns their
/// meaning they are not a value, not a result, and not history.
#[test]
fn preserved_bytes_with_no_owning_record_confer_no_authority() {
    let project = Project::new();
    let plan = shell("exit 0", "");

    // The precondition: content really is durable, through the ordinary path.
    let preserved = project.with(|open| {
        let store: &ContentStore<_> = open.content();
        store
            .preserve(DigestDomain::FileContent, b"an observation nobody recorded")
            .expect("the bytes preserve")
            .digest()
    });
    project.with(|open| {
        assert!(
            open.content()
                .contains(&preserved)
                .expect("the store answers"),
            "the evidence this case is about is really there"
        );
    });

    let frontier = project.frontier();
    assert_eq!(
        frontier.of(plan.activation()),
        &FrontierState::NoAttemptAuthorized,
        "durable bytes authorize no attempt"
    );
    assert!(
        resolutions(&project).is_empty(),
        "and resolve no Activation"
    );
}

/// A process that really ran and really succeeded still resolves nothing when
/// the contract it was measured against was not satisfied. The exit status is
/// an observation; the classification is the authority.
#[test]
fn a_zero_exit_with_an_unsatisfied_slot_manufactures_no_semantic_value() {
    let project = Project::new();
    let plan = shell(
        "exit 0",
        "slots.report = { path = \"/dist/report\", kind = \"file\" }",
    );

    let attempt = project.run(&plan).expect("the attempt completed");

    assert_ne!(
        attempt.disposition(),
        Disposition::Resolved,
        "an unsatisfied declared slot is not a resolved attempt"
    );
    assert!(
        attempt
            .fate()
            .is_none_or(|fate| fate.resolution().is_none()),
        "a settled Activation may still carry no semantic value"
    );
    assert!(resolutions(&project).is_empty(), "and nothing recorded one");
    assert!(matches!(
        project.frontier().of(plan.activation()),
        FrontierState::AttemptObserved { .. } | FrontierState::TerminalWithoutValue { .. }
    ));
}

/// Bytes the payload wrote where nothing was bound are observed by nobody and
/// become nothing, however many of them there are. The second write lands
/// under the project's own scratch root — a real host path outside the
/// declared `/dist` scope, but one the fixture's `Drop` cleans up itself
/// rather than a fixed path shared across runs on a persistent host.
#[test]
fn bytes_written_outside_every_declared_scope_become_no_value() {
    let project = Project::new();
    let witness = project.scratch().join("loose-witness");
    let plan = shell(
        &format!(
            "printf 'evidence' > ../loose && printf 'more' > {} && exit 0",
            witness.display()
        ),
        "",
    );

    let attempt = project.run(&plan).expect("the attempt completed");

    assert_eq!(
        attempt.disposition(),
        Disposition::Resolved,
        "the precondition: the payload really succeeded, so the absence below \
         is about routing rather than about failure"
    );
    let fate = attempt
        .fate()
        .expect("a resolved attempt states the Activation's fate");
    let resolution = fate
        .resolution()
        .expect("a resolved fate carries its resolution");
    let slots = resolution.slots();
    assert!(
        slots.is_empty(),
        "a Summon declaring no slots resolves to no values whatever it wrote: {slots:?}"
    );
}

/// A terminal attempt fact is authority over the *attempt*. It is not, by
/// itself, authority over the Activation's semantic result.
#[test]
fn a_terminal_attempt_fact_is_not_a_semantic_result() {
    let project = Project::new();
    let plan = shell("exit 7", "");

    let attempt = project.run(&plan).expect("the attempt completed");

    assert_ne!(attempt.disposition(), Disposition::Resolved);
    assert!(
        attempt
            .fate()
            .is_none_or(|fate| fate.resolution().is_none()),
        "settling an Activation is not resolving it"
    );
    assert!(
        resolutions(&project).is_empty(),
        "a recorded terminal fact resolves nothing on its own"
    );
    let frontier = project.frontier();
    let state = frontier.of(plan.activation());
    assert!(
        !matches!(state, FrontierState::Resolved { .. }),
        "and the frontier says so after a restart too: {state}"
    );
}
