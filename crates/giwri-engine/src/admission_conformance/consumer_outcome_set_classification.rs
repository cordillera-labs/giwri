//! Set-valued classification exercises the staged production engine,
//! independently of the reference model.
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, Disposition};
use giwri_engine::{
    AttemptOutcome, DetailCode, OutcomeContract, OutcomeSelectionEvidence,
    OutcomeSetClassification, OutcomeSetError, SlotCandidate, SlotFailure, SlotObservation,
    classify_outcome_set,
};
use giwri_grammar::{GateOutcome, Name, SlotKind, SummonSlot};
use giwri_sandbox::TerminalOutcome;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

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
fn slot(kind: SlotKind) -> SummonSlot {
    SummonSlot {
        adapter: None,
        kind,
        shape: None,
    }
}
/// The contract of a Summon declaring the common `flags` and every slot
/// `outcomes` names, classified by `outcomes`.
fn contract(outcomes: &BTreeMap<Name, GateOutcome>) -> OutcomeContract {
    let slots = outcomes
        .values()
        .flat_map(|outcome| outcome.slots.iter().flatten().cloned())
        .chain([n("flags")])
        .map(|name| (name, slot(SlotKind::File)))
        .collect();
    OutcomeContract::new(&slots, outcomes.clone())
}
fn no_values() -> BTreeMap<Name, CanonicalJson> {
    BTreeMap::new()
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
fn exit_classified(
    attempt: &AttemptOutcome,
    observations: &[SlotObservation],
    outcomes: &BTreeMap<Name, GateOutcome>,
) -> OutcomeSetClassification {
    classify_outcome_set(attempt, observations, &contract(outcomes), &no_values()).unwrap()
}

#[test]
fn overlapping_exit_labels_resolve_as_sorted_set_and_union_required_slots() {
    let result = exit_classified(
        &exit(0),
        &[filled("flags"), filled("api_report"), filled("auth_report")],
        &labelled(),
    );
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
    let result = exit_classified(&exit(0), &[filled("flags")], &labels);
    assert_eq!(result.classification.disposition(), Disposition::Resolved);
    assert_eq!(result.outcomes, Some(BTreeSet::new()));
    assert_eq!(result.resolved_slots.len(), 1);
}

#[test]
fn missing_selected_slot_fails_entire_multilabel_result_not_one_branch() {
    let result = exit_classified(
        &exit(0),
        &[
            filled("flags"),
            filled("auth_report"),
            missing("api_report"),
        ],
        &labelled(),
    );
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
    let claimed = exit_classified(&exit(75), &[filled("flags")], &outcomes);
    assert_eq!(claimed.classification.disposition(), Disposition::Resolved);
    assert_eq!(claimed.outcomes.unwrap(), BTreeSet::from([n("retry")]));
    assert_eq!(
        claimed.selection,
        Some(OutcomeSelectionEvidence::Exit { exit_code: 75 })
    );
    let unclaimed = exit_classified(&exit(99), &[filled("flags")], &outcomes);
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

/// Duplicate observations are refused. A slot that is both common and
/// outcome-specific is no longer refused here because it cannot be stated:
/// an `OutcomeContract`'s common slots are the declared slots no label names.
#[test]
fn duplicate_observations_and_noncommon_contracts_are_refused() {
    let duplicate = classify_outcome_set(
        &exit(0),
        &[filled("flags"), filled("flags")],
        &contract(&labelled()),
        &no_values(),
    );
    assert!(duplicate.is_err());
    let contract = contract(&labelled());
    assert_eq!(contract.common_slots(), &BTreeSet::from([n("flags")]));
}

#[test]
fn classifier_failure_cannot_be_mistaken_for_empty_outcomes() {
    let result = exit_classified(
        &AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
        &[],
        &labelled(),
    );
    assert_eq!(
        result.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(result.outcomes, None);
}

#[test]
fn each_contract_refusal_names_its_slot_or_outcome() {
    let error = classify_outcome_set(
        &exit(0),
        &[filled("flags"), filled("flags")],
        &contract(&labelled()),
        &no_values(),
    )
    .map(|_| ())
    .unwrap_err();
    assert_eq!(
        (error.clone(), error.to_string()),
        (
            OutcomeSetError::DuplicateObservation(n("flags")),
            "slot 'flags' has duplicate observations".to_owned()
        )
    );
}

#[test]
fn a_selected_slot_never_observed_counts_as_missing() {
    let result = exit_classified(
        &exit(0),
        &[filled("flags"), filled("api_report")],
        &labelled(),
    );
    assert_eq!(
        result.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(result.outcomes, None);
}

// ── Value selectors ─────────────────────────────────────────────────

/// `go` and `ship` both on `verdict.decision = "go"`, `ship` also needing
/// `api_report`; `hold` on `"hold"`, needing `auth_report`.
fn valued() -> BTreeMap<Name, GateOutcome> {
    BTreeMap::from([
        (n("go"), gate("value='verdict.decision'\neq='go'")),
        (
            n("ship"),
            gate("value='verdict.decision'\neq='go'\nslots=['api_report']"),
        ),
        (
            n("hold"),
            gate("value='verdict.decision'\neq='hold'\nslots=['auth_report']"),
        ),
    ])
}
/// The contract of a Summon declaring the JSON `verdict` and every slot
/// `outcomes` names.
fn value_contract(outcomes: &BTreeMap<Name, GateOutcome>) -> OutcomeContract {
    let slots = outcomes
        .values()
        .flat_map(|outcome| outcome.slots.iter().flatten().cloned())
        .map(|name| (name, slot(SlotKind::File)))
        .chain([(n("verdict"), slot(SlotKind::Json))])
        .collect();
    OutcomeContract::new(&slots, outcomes.clone())
}
fn json(text: &str) -> CanonicalJson {
    CanonicalJson::parse(text.as_bytes()).unwrap()
}
fn verdict(text: &str) -> (SlotObservation, BTreeMap<Name, CanonicalJson>) {
    let value = json(text);
    (
        SlotObservation::satisfied(SlotCandidate::new(
            n("verdict"),
            SlotKind::Json,
            ContentDigest::compute(DigestDomain::JsonValue, &value.to_canonical_bytes()),
        )),
        BTreeMap::from([(n("verdict"), value)]),
    )
}
fn value_classified(
    attempt: &AttemptOutcome,
    outcomes: &BTreeMap<Name, GateOutcome>,
    observations: &[SlotObservation],
    values: &BTreeMap<Name, CanonicalJson>,
) -> OutcomeSetClassification {
    classify_outcome_set(attempt, observations, &value_contract(outcomes), values).unwrap()
}
fn labels(result: &OutcomeSetClassification) -> Option<Vec<String>> {
    result
        .outcomes
        .as_ref()
        .map(|set| set.iter().map(ToString::to_string).collect())
}
fn slots_of(result: &OutcomeSetClassification) -> Vec<String> {
    result
        .resolved_slots
        .iter()
        .map(|slot| slot.slot().to_string())
        .collect()
}
fn detail(result: &OutcomeSetClassification) -> Option<DetailCode> {
    result
        .classification
        .detail()
        .map(giwri_engine::DispositionDetail::code)
}

#[test]
fn a_value_gate_with_no_matching_comparison_resolves_with_the_empty_set() {
    let (observed, values) = verdict(r#"{"decision":"stop"}"#);
    let result = value_classified(&exit(0), &valued(), &[observed], &values);
    assert_eq!(result.classification.disposition(), Disposition::Resolved);
    assert_eq!(labels(&result), Some(Vec::new()));
    assert_eq!(slots_of(&result), ["verdict"]);
    assert_eq!(result.selection, Some(OutcomeSelectionEvidence::Value));
}

#[test]
fn one_matching_comparison_selects_its_label_and_requires_its_slots() {
    let (observed, values) = verdict(r#"{"decision":"hold"}"#);
    let result = value_classified(
        &exit(0),
        &valued(),
        &[observed, filled("auth_report")],
        &values,
    );
    assert_eq!(labels(&result), Some(vec!["hold".to_owned()]));
    assert_eq!(slots_of(&result), ["auth_report", "verdict"]);
    assert_eq!(result.selection, Some(OutcomeSelectionEvidence::Value));
}

#[test]
fn overlapping_value_labels_union_their_labels_and_slots() {
    let (observed, values) = verdict(r#"{"decision":"go"}"#);
    let result = value_classified(
        &exit(0),
        &valued(),
        &[observed, filled("api_report"), filled("auth_report")],
        &values,
    );
    assert_eq!(
        labels(&result),
        Some(vec!["go".to_owned(), "ship".to_owned()])
    );
    // `auth_report` belongs only to the unselected `hold`.
    assert_eq!(slots_of(&result), ["api_report", "verdict"]);
}

#[test]
fn a_missing_slot_of_a_selected_value_label_fails_the_whole_result() {
    let (observed, values) = verdict(r#"{"decision":"go"}"#);
    let result = value_classified(&exit(0), &valued(), &[observed], &values);
    assert_eq!(
        result.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(detail(&result), Some(DetailCode::SlotMissing));
    assert_eq!(result.outcomes, None);
    assert_eq!(result.selection, None);
    assert_eq!(result.resolved_slots, [] as [SlotCandidate; 0]);
}

#[test]
fn a_missing_selector_source_is_a_contract_failure_not_an_empty_set() {
    for observations in [vec![], vec![missing("verdict")]] {
        let result = value_classified(&exit(0), &valued(), &observations, &no_values());
        assert_eq!(
            result.classification.disposition(),
            Disposition::ContractFailed
        );
        assert_eq!(detail(&result), Some(DetailCode::SlotMissing));
        assert_eq!(result.outcomes, None);
        assert_eq!(result.selection, None);
    }
}

#[test]
fn a_source_the_adapter_refused_is_an_adapter_failure_with_no_set() {
    for refusal in ["malformed JSON", "JSON shape violation: missing field"] {
        let observed = SlotObservation::unsatisfied_by(
            n("verdict"),
            SlotFailure::AdapterRefused(refusal.into()),
        );
        let result = value_classified(&exit(0), &valued(), &[observed], &no_values());
        assert_eq!(
            result.classification.disposition(),
            Disposition::ContractFailed
        );
        assert_eq!(detail(&result), Some(DetailCode::SlotAdapterFailed));
        assert_eq!(result.outcomes, None);
    }
}

#[test]
fn a_nonzero_exit_on_a_value_gate_is_an_execution_failure_with_no_set() {
    let (observed, values) = verdict(r#"{"decision":"go"}"#);
    let result = value_classified(
        &exit(1),
        &valued(),
        &[observed, filled("api_report")],
        &values,
    );
    assert_eq!(
        result.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(detail(&result), Some(DetailCode::NonzeroExit));
    assert_eq!(result.outcomes, None);
    assert_eq!(result.selection, None);
}

#[test]
fn a_physical_failure_on_a_value_gate_keeps_its_own_detail() {
    let (observed, values) = verdict(r#"{"decision":"go"}"#);
    for (attempt, expected) in [
        (
            AttemptOutcome::Ended(TerminalOutcome::TimedOut {
                limit: Duration::from_secs(1),
            }),
            DetailCode::Timeout,
        ),
        (
            AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
            DetailCode::Signalled,
        ),
    ] {
        let result = value_classified(
            &attempt,
            &valued(),
            std::slice::from_ref(&observed),
            &values,
        );
        assert_eq!(detail(&result), Some(expected));
        assert_eq!(result.outcomes, None);
    }
}

#[test]
fn every_comparison_selects_exactly_at_its_boundary() {
    let single = |selector: &str| BTreeMap::from([(n("hit"), gate(selector))]);
    let selects = |selector: &str, value: &str| {
        let (observed, values) = verdict(value);
        labels(&value_classified(
            &exit(0),
            &single(selector),
            &[observed],
            &values,
        )) == Some(vec!["hit".to_owned()])
    };
    for (selector, holds, misses) in [
        ("value='verdict'\neq=true", "true", "false"),
        ("value='verdict'\neq='go'", r#""go""#, r#""stop""#),
        (
            "value='verdict.tier'\neq='high'",
            r#"{"tier":"high"}"#,
            r#"{"tier":"mid"}"#,
        ),
        ("value='verdict'\nin=['a','b']", r#""b""#, r#""c""#),
        ("value='verdict'\nlt=3", "2", "3"),
        ("value='verdict'\nle=3", "3", "4"),
        ("value='verdict'\ngt=3", "4", "3"),
        ("value='verdict'\nge=3", "3", "2"),
        (
            "value='verdict.a.b.c'\neq=1",
            r#"{"a":{"b":{"c":1}}}"#,
            r#"{"a":{"b":{"c":2}}}"#,
        ),
    ] {
        assert!(selects(selector, holds), "{selector} on {holds}");
        assert!(!selects(selector, misses), "{selector} on {misses}");
    }
}

#[test]
fn a_value_contract_still_refuses_duplicate_observations() {
    let (observed, values) = verdict(r#"{"decision":"go"}"#);
    let error = classify_outcome_set(
        &exit(0),
        &[observed.clone(), observed],
        &value_contract(&valued()),
        &values,
    )
    .unwrap_err();
    assert_eq!(error, OutcomeSetError::DuplicateObservation(n("verdict")));
}
