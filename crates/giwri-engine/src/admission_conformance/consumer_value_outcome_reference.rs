//! Agreement with the reference model's outcome classification
//! (`spikes/admission-model/tests/outcome_classification.rs`): every case
//! the production surface can express, with the same inputs, classified by
//! the production classifier. The spike's `Equals` selector is the
//! production `value` selector with `eq`; its `compatible_reuse` is the
//! production reuse key (contract equality) together with
//! [`OutcomeContract::select`] re-deriving the recorded answer.
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, Disposition};
use giwri_engine::{
    AttemptOutcome, DetailCode, EffectiveResourceCeilings, EnvelopeSummary, OutcomeContract,
    OutcomeSetClassification, ReuseKey, ReuseKeyBody, SlotCandidate, SlotObservation,
    TerminalEvidence, classify_outcome_set,
};
use giwri_grammar::{ConsumerSummon, GateOutcome, Name, SlotKind, SummonSlot};
use giwri_sandbox::{NetworkAuthority, TerminalOutcome};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn gate(text: &str) -> GateOutcome {
    GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome").unwrap()
}
fn slot(kind: SlotKind) -> SummonSlot {
    SummonSlot {
        adapter: None,
        kind,
        shape: None,
    }
}

/// The spike's `value_contract`: `auth` and `api` both on `flags = "both"`,
/// each requiring its own report; `flags` is the one common slot.
fn value_outcomes() -> Vec<(Name, GateOutcome)> {
    vec![
        (
            n("auth"),
            gate("value='flags'\neq='both'\nslots=['auth_report']"),
        ),
        (
            n("api"),
            gate("value='flags'\neq='both'\nslots=['api_report']"),
        ),
    ]
}
fn declared(outcomes: &[(Name, GateOutcome)]) -> BTreeMap<Name, SummonSlot> {
    let mut slots = BTreeMap::from([(n("flags"), slot(SlotKind::Json))]);
    for (_, outcome) in outcomes {
        for name in outcome.slots.iter().flatten() {
            slots.insert(name.clone(), slot(SlotKind::Json));
        }
    }
    slots
}
fn contract_of(outcomes: Vec<(Name, GateOutcome)>) -> OutcomeContract {
    OutcomeContract::new(&declared(&outcomes), outcomes.into_iter().collect())
}
fn value_contract() -> OutcomeContract {
    contract_of(value_outcomes())
}

/// The spike's `Observed`: an exit and the slots that were produced, each a
/// JSON string.
struct Observed {
    exit: i32,
    slots: Vec<(&'static str, &'static str)>,
}
fn observed(exit: i32, slots: &[(&'static str, &'static str)]) -> Observed {
    Observed {
        exit,
        slots: slots.to_vec(),
    }
}
impl Observed {
    fn values(&self) -> BTreeMap<Name, CanonicalJson> {
        self.slots
            .iter()
            .map(|(slot, text)| (n(slot), CanonicalJson::string(*text)))
            .collect()
    }
    fn observations(&self) -> Vec<SlotObservation> {
        self.values()
            .into_iter()
            .map(|(slot, value)| {
                SlotObservation::satisfied(SlotCandidate::new(
                    slot,
                    SlotKind::Json,
                    ContentDigest::compute(DigestDomain::JsonValue, &value.to_canonical_bytes()),
                ))
            })
            .collect()
    }
}
fn classify(contract: &OutcomeContract, observed: &Observed) -> OutcomeSetClassification {
    classify_outcome_set(
        &AttemptOutcome::Ended(TerminalOutcome::Exited {
            code: observed.exit,
        }),
        &observed.observations(),
        contract,
        &observed.values(),
    )
    .unwrap()
}
fn outcomes(answer: &OutcomeSetClassification) -> Option<Vec<&str>> {
    answer
        .outcomes
        .as_ref()
        .map(|set| set.iter().map(Name::as_str).collect())
}
fn exposed(answer: &OutcomeSetClassification) -> Vec<&str> {
    answer
        .resolved_slots
        .iter()
        .map(|slot| slot.slot().as_str())
        .collect()
}

/// The reuse key of an otherwise fixed Activation classified by `contract`.
fn key(contract: &OutcomeContract) -> ReuseKey {
    ReuseKeyBody::new(
        vec!["gate".to_owned()],
        BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        None,
        BTreeMap::new(),
        Vec::new(),
        EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::sandboxed(Duration::from_secs(1)),
        ),
        "sha256:abcdef",
    )
    .classified_by(contract)
    .key()
}

/// The spike's `compatible_reuse`: one canonical contract, and the
/// requesting contract re-deriving exactly the source's resolved answer
/// from the source's recorded observation.
fn compatible_reuse(
    source: &OutcomeContract,
    requested: &OutcomeContract,
    observed: &Observed,
    answer_labels: &BTreeSet<Name>,
    answer_slots: &BTreeSet<Name>,
) -> bool {
    key(source) == key(requested)
        && requested
            .select(observed.exit, &observed.values())
            .is_some_and(|(labels, required)| labels == *answer_labels && required == *answer_slots)
}
fn answer_of(answer: &OutcomeSetClassification) -> (BTreeSet<Name>, BTreeSet<Name>) {
    (
        answer.outcomes.clone().expect("a resolved answer"),
        answer
            .resolved_slots
            .iter()
            .map(|slot| slot.slot().clone())
            .collect(),
    )
}

#[test]
fn value_classification_with_no_matching_labels_is_successful_empty_set() {
    let answer = classify(&value_contract(), &observed(0, &[("flags", "none")]));
    assert_eq!(answer.classification.disposition(), Disposition::Resolved);
    assert_eq!(outcomes(&answer), Some(vec![]));
    assert_eq!(exposed(&answer), ["flags"]);
}

#[test]
fn overlapping_selectors_union_labels_and_required_slots() {
    let contract = value_contract();
    let observation = observed(
        0,
        &[
            ("flags", "both"),
            ("auth_report", "auth"),
            ("api_report", "api"),
        ],
    );
    let answer = classify(&contract, &observation);
    assert_eq!(answer.classification.disposition(), Disposition::Resolved);
    assert_eq!(outcomes(&answer), Some(vec!["api", "auth"]));
    assert_eq!(exposed(&answer), ["api_report", "auth_report", "flags"]);
    let (labels, slots) = answer_of(&answer);
    assert!(compatible_reuse(
        &contract,
        &contract,
        &observation,
        &labels,
        &slots
    ));
}

#[test]
fn missing_any_of_multiple_selected_slots_fails_whole_classification() {
    let answer = classify(
        &value_contract(),
        &observed(0, &[("flags", "both"), ("auth_report", "ok")]),
    );
    assert_eq!(
        answer.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(answer.outcomes, None);
    let detail = answer.classification.detail().unwrap();
    assert_eq!(detail.code(), DetailCode::SlotMissing);
    assert_eq!(detail.evidence(), &TerminalEvidence::Slot(n("api_report")));
}

#[test]
fn missing_selector_common_slot_is_contract_failure_not_empty_selection() {
    let answer = classify(&value_contract(), &observed(0, &[]));
    assert_eq!(
        answer.classification.disposition(),
        Disposition::ContractFailed
    );
    assert_eq!(answer.outcomes, None);
}

#[test]
fn nonzero_value_gate_and_unclaimed_exit_have_no_label_set() {
    let answer = classify(&value_contract(), &observed(1, &[("flags", "both")]));
    assert_eq!(
        answer.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(answer.outcomes, None);
    let exits = contract_of(vec![(n("fixed"), gate("exit=[1,2]"))]);
    // The spike's exit contract declares no common slot; this one's `flags`
    // is produced, so the answers are the spike's.
    let empty = classify(&exits, &observed(0, &[("flags", "x")]));
    assert_eq!(empty.classification.disposition(), Disposition::Resolved);
    assert_eq!(outcomes(&empty), Some(vec![]));
    let unclaimed = classify(&exits, &observed(3, &[("flags", "x")]));
    assert_eq!(
        unclaimed.classification.disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(unclaimed.outcomes, None);
    assert_eq!(
        unclaimed
            .classification
            .detail()
            .map(giwri_engine::DispositionDetail::code),
        Some(DetailCode::UnclaimedExit)
    );
}

#[test]
fn claimed_nonzero_exit_can_resolve_multiple_labels() {
    let contract = contract_of(vec![
        (n("changed"), gate("exit=2\nslots=['report']")),
        (n("review"), gate("exit=[2,3]")),
    ]);
    let answer = classify(&contract, &observed(2, &[("flags", "x"), ("report", "ok")]));
    assert_eq!(answer.classification.disposition(), Disposition::Resolved);
    assert_eq!(outcomes(&answer), Some(vec!["changed", "review"]));
}

/// The production surface refuses this contract statically, so it is
/// asserted against validation rather than the classifier.
#[test]
fn selector_cannot_depend_on_outcome_specific_slot() {
    let summon: toml::Value = toml::from_str(
        r#"
command = ["gate"]
slots.a_only = { path = "/out/a.json", kind = "json", shape = { type = "boolean" } }
outcomes.a = { value = "a_only", eq = true, slots = ["a_only"] }
"#,
    )
    .unwrap();
    let summon = ConsumerSummon::from_authored(&summon, "ritual.summon.gate").unwrap();
    assert!(giwri_ritual::validate_consumer_gate(&summon).is_err());
}

#[test]
fn no_reuse_across_different_selector_contracts_even_when_slot_values_equal() {
    let contract = value_contract();
    let observation = observed(0, &[("flags", "none")]);
    let (labels, slots) = answer_of(&classify(&contract, &observation));
    assert!(compatible_reuse(
        &contract,
        &contract,
        &observation,
        &labels,
        &slots
    ));
    let mut renamed = value_outcomes();
    renamed[0].0 = n("renamed");
    let incompatible = contract_of(renamed);
    assert!(!compatible_reuse(
        &contract,
        &incompatible,
        &observation,
        &labels,
        &slots
    ));
    let forged = BTreeSet::from([n("auth")]);
    assert!(!compatible_reuse(
        &contract,
        &contract,
        &observation,
        &forged,
        &slots
    ));
}

#[test]
fn reuse_contract_comparison_is_canonical_under_authoring_reordering() {
    let contract = value_contract();
    let observation = observed(0, &[("flags", "none")]);
    let (labels, slots) = answer_of(&classify(&contract, &observation));
    let mut reversed = value_outcomes();
    reversed.reverse();
    let reordered = contract_of(reversed);
    assert!(compatible_reuse(
        &contract,
        &reordered,
        &observation,
        &labels,
        &slots
    ));
}
