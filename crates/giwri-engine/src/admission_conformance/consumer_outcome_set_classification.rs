//! Set-valued classification exercises the staged production engine,
//! independently of the reference model.
use giwri_domain::{ContentDigest, DigestDomain, Disposition};
use giwri_engine::{
    AttemptOutcome, DetailCode, OutcomeSelectionEvidence, OutcomeSetExitError, SlotCandidate,
    SlotFailure, SlotObservation, classify_exit_outcome_set,
};
use giwri_grammar::{GateOutcome, Name, SlotKind};
use giwri_sandbox::TerminalOutcome;
use std::collections::{BTreeMap, BTreeSet};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn exit(code: i32) -> AttemptOutcome {
    AttemptOutcome::Ended(TerminalOutcome::Exited { code })
}
fn gate(text: &str) -> GateOutcome {
    GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome").unwrap()
}
fn labelled() -> BTreeMap<Name, GateOutcome> {
    BTreeMap::from([
        (n("auth"), gate("exit=0\nslots=['auth_report']")),
        (n("api"), gate("exit=0\nslots=['api_report']")),
    ])
}
fn common() -> BTreeSet<Name> {
    BTreeSet::from([n("flags")])
}
fn filled(slot: &str) -> SlotObservation {
    SlotObservation::satisfied(SlotCandidate::new(
        n(slot),
        SlotKind::File,
        ContentDigest::compute(DigestDomain::FileContent, slot.as_bytes()),
    ))
}
fn missing(slot: &str) -> SlotObservation {
    SlotObservation::unsatisfied_by(n(slot), SlotFailure::Missing)
}

#[test]
fn overlapping_exit_labels_resolve_as_sorted_set_and_union_required_slots() {
    let result = classify_exit_outcome_set(
        &exit(0),
        &[filled("flags"), filled("api_report"), filled("auth_report")],
        &common(),
        &labelled(),
    )
    .unwrap();
    assert_eq!(result.classification.disposition(), Disposition::Resolved);
    let labels: Vec<_> = result
        .outcomes
        .unwrap()
        .into_iter()
        .map(|name| name.to_string())
        .collect();
    assert_eq!(labels, ["api", "auth"]);
    let required: Vec<_> = result
        .resolved_slots
        .iter()
        .map(|slot| slot.slot().to_string())
        .collect();
    assert_eq!(required, ["api_report", "auth_report", "flags"]);
    assert_eq!(
        result.selection,
        Some(OutcomeSelectionEvidence::Exit { exit_code: 0 })
    );
}

#[test]
fn zero_exit_with_no_matching_label_is_successful_empty_set() {
    let labels = BTreeMap::from([(n("api"), gate("exit=2")), (n("auth"), gate("exit=3"))]);
    let result =
        classify_exit_outcome_set(&exit(0), &[filled("flags")], &common(), &labels).unwrap();
    assert_eq!(result.classification.disposition(), Disposition::Resolved);
    assert_eq!(result.outcomes, Some(BTreeSet::new()));
    assert_eq!(result.resolved_slots.len(), 1);
}

#[test]
fn missing_selected_slot_fails_entire_multilabel_result_not_one_branch() {
    let result = classify_exit_outcome_set(
        &exit(0),
        &[
            filled("flags"),
            filled("auth_report"),
            missing("api_report"),
        ],
        &common(),
        &labelled(),
    )
    .unwrap();
    assert_eq!(
        result.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(
        result.classification.detail().unwrap().code(),
        DetailCode::SlotMissing
    );
    assert_eq!(result.outcomes, None);
    assert_eq!(
        result.resolved_slots,
        [] as [giwri_engine::SlotCandidate; 0]
    );
    assert_eq!(result.selection, None);
}

#[test]
fn claimed_nonzero_exit_resolves_but_unclaimed_exit_fails() {
    let outcomes = BTreeMap::from([(n("retry"), gate("exit=[75,76]"))]);
    let claimed =
        classify_exit_outcome_set(&exit(75), &[filled("flags")], &common(), &outcomes).unwrap();
    assert_eq!(claimed.classification.disposition(), Disposition::Resolved);
    assert_eq!(claimed.outcomes.unwrap(), BTreeSet::from([n("retry")]));
    assert_eq!(
        claimed.selection,
        Some(OutcomeSelectionEvidence::Exit { exit_code: 75 })
    );
    let unclaimed =
        classify_exit_outcome_set(&exit(99), &[filled("flags")], &common(), &outcomes).unwrap();
    assert_eq!(
        unclaimed.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(unclaimed.outcomes, None);
    assert_eq!(
        unclaimed.classification.detail().unwrap().code(),
        DetailCode::UnclaimedExit
    );
}

#[test]
fn duplicate_observations_and_noncommon_contracts_are_refused() {
    let duplicate = classify_exit_outcome_set(
        &exit(0),
        &[filled("flags"), filled("flags")],
        &common(),
        &labelled(),
    );
    assert!(duplicate.is_err());
    let ambiguous = classify_exit_outcome_set(
        &exit(0),
        &[],
        &BTreeSet::from([n("auth_report")]),
        &labelled(),
    );
    assert!(ambiguous.is_err());
}

#[test]
fn classifier_failure_cannot_be_mistaken_for_empty_outcomes() {
    let result = classify_exit_outcome_set(
        &AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
        &[],
        &common(),
        &labelled(),
    )
    .unwrap();
    assert_eq!(
        result.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(result.outcomes, None);
}

#[test]
fn each_contract_refusal_names_its_slot_or_outcome() {
    let refused = |observations: &[SlotObservation],
                   common: &BTreeSet<Name>,
                   outcomes: &BTreeMap<Name, GateOutcome>| {
        let error = classify_exit_outcome_set(&exit(0), observations, common, outcomes)
            .map(|_| ())
            .unwrap_err();
        (error.clone(), error.to_string())
    };
    assert_eq!(
        refused(&[filled("flags"), filled("flags")], &common(), &labelled()),
        (
            OutcomeSetExitError::DuplicateObservation(n("flags")),
            "slot 'flags' has duplicate observations".to_owned()
        )
    );
    assert_eq!(
        refused(&[], &BTreeSet::from([n("auth_report")]), &labelled()),
        (
            OutcomeSetExitError::CommonSlotIsConditional(n("auth_report")),
            "slot 'auth_report' cannot be common and outcome-specific".to_owned()
        )
    );
    assert_eq!(
        refused(
            &[],
            &common(),
            &BTreeMap::from([(n("chosen"), gate("value='result.ok'\neq=true"))])
        ),
        (
            OutcomeSetExitError::NonExitSelector(n("chosen")),
            "outcome 'chosen' does not use an exit selector".to_owned()
        )
    );
}

#[test]
fn a_selected_slot_never_observed_counts_as_missing() {
    let result = classify_exit_outcome_set(
        &exit(0),
        &[filled("flags"), filled("api_report")],
        &common(),
        &labelled(),
    )
    .unwrap();
    assert_eq!(
        result.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(result.outcomes, None);
}
