//! Claimed exit codes are gate answers; slot requirements follow that answer.
use giwri_domain::{ContentDigest, DigestDomain, Disposition};
use giwri_engine::{
    AttemptOutcome, DetailCode, ExitGateClassificationError, OutcomeSelectionEvidence,
    SlotCandidate, SlotFailure, SlotObservation, TerminalEvidence, classify_exit_gate,
};
use giwri_grammar::{GateOutcome, Name, SlotKind};
use giwri_sandbox::TerminalOutcome;
use std::collections::BTreeMap;
use std::time::Duration;

fn outcomes() -> BTreeMap<Name, GateOutcome> {
    [
        ("pass", "exit = 0\nslots = ['success']"),
        ("fail", "exit = 1\nslots = ['report']"),
    ]
    .into_iter()
    .map(|(name, source)| {
        let value: toml::Value = toml::from_str(source).unwrap();
        (
            Name::new(name).unwrap(),
            GateOutcome::from_authored(&value, name).unwrap(),
        )
    })
    .collect()
}
fn exit(code: i32) -> AttemptOutcome {
    AttemptOutcome::Ended(TerminalOutcome::Exited { code })
}
fn missing(name: &str) -> SlotObservation {
    SlotObservation::unsatisfied_by(Name::new(name).unwrap(), SlotFailure::Missing)
}
fn satisfied(name: &str) -> SlotObservation {
    SlotObservation::satisfied(SlotCandidate::new(
        Name::new(name).unwrap(),
        SlotKind::File,
        ContentDigest::compute(DigestDomain::FileContent, b"result"),
    ))
}

#[test]
fn claimed_nonzero_exit_is_a_resolved_outcome() {
    let result = classify_exit_gate(
        &exit(1),
        &[satisfied("report"), satisfied("shared"), missing("success")],
        &outcomes(),
    )
    .unwrap();
    assert_eq!(result.classification.disposition(), Disposition::Resolved);
    assert_eq!(result.outcome.unwrap().as_str(), "fail");
    assert_eq!(
        result.selection,
        Some(OutcomeSelectionEvidence::Exit { exit_code: 1 })
    );
}

#[test]
fn only_selected_and_shared_slots_resolve() {
    let result = classify_exit_gate(
        &exit(1),
        &[
            satisfied("report"),
            satisfied("shared"),
            satisfied("success"),
        ],
        &outcomes(),
    )
    .unwrap();
    let names: Vec<_> = result
        .resolved_slots
        .iter()
        .map(|slot| slot.slot().as_str())
        .collect();
    assert_eq!(names, ["report", "shared"]);
}

#[test]
fn missing_outcome_specific_or_shared_slot_is_contract_failure() {
    for slot in ["report", "shared"] {
        let observations = ["report", "shared", "success"].map(|name| {
            if name == slot || name == "success" {
                missing(name)
            } else {
                satisfied(name)
            }
        });
        let result = classify_exit_gate(&exit(1), &observations, &outcomes()).unwrap();
        assert_eq!(
            result.classification.disposition(),
            Disposition::ContractFailed
        );
        assert_eq!(
            result.classification.detail().unwrap().code(),
            DetailCode::SlotMissing
        );
        assert!(result.outcome.is_none());
        assert_eq!(
            result.resolved_slots,
            [] as [giwri_engine::SlotCandidate; 0]
        );
        assert!(result.selection.is_none());
    }
}

#[test]
fn unclaimed_zero_or_nonzero_exit_is_execution_failure() {
    let only_nonzero = BTreeMap::from([
        (
            Name::new("one").unwrap(),
            GateOutcome::from_authored(&toml::from_str("exit = 1").unwrap(), "one").unwrap(),
        ),
        (
            Name::new("two").unwrap(),
            GateOutcome::from_authored(&toml::from_str("exit = 2").unwrap(), "two").unwrap(),
        ),
    ]);
    for code in [0, 3] {
        let result = classify_exit_gate(&exit(code), &[], &only_nonzero).unwrap();
        assert_eq!(
            result.classification.disposition(),
            Disposition::ExecutionFailed
        );
        let detail = result.classification.detail().unwrap();
        assert_eq!(detail.code(), DetailCode::UnclaimedExit);
        assert_eq!(detail.evidence(), &TerminalEvidence::ExitCode(code));
        assert!(result.outcome.is_none());
    }
}

#[test]
fn non_exit_physical_failures_keep_their_existing_classification() {
    for (physical, code) in [
        (
            AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
            DetailCode::Signalled,
        ),
        (
            AttemptOutcome::Ended(TerminalOutcome::TimedOut {
                limit: Duration::from_secs(1),
            }),
            DetailCode::Timeout,
        ),
    ] {
        let result = classify_exit_gate(&physical, &[], &outcomes()).unwrap();
        assert_eq!(
            result.classification.disposition(),
            Disposition::ExecutionFailed
        );
        assert_eq!(result.classification.detail().unwrap().code(), code);
        assert!(result.outcome.is_none());
    }
}

#[test]
fn duplicate_slot_observations_are_rejected() {
    let result = classify_exit_gate(
        &exit(1),
        &[satisfied("report"), missing("report")],
        &outcomes(),
    );
    assert!(matches!(
        result,
        Err(ExitGateClassificationError::DuplicateObservation(slot))
            if slot.as_str() == "report"
    ));
}
