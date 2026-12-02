//! Focused selector/slot and compatible exact reuse witness cases.
use admission_model::classification::{
    classify, compatible_reuse, validate, Answer, Contract, LabelRule, Observed, Selector, Value,
};
use admission_model::ritual::Disp;
use std::collections::BTreeMap;

fn value_contract() -> Contract {
    Contract {
        common_slots: vec!["flags".into()],
        rules: vec![
            LabelRule {
                label: "auth".into(),
                selector: Selector::Equals {
                    slot: "flags".into(),
                    value: Value::Text("both".into()),
                },
                slots: vec!["auth_report".into()],
            },
            LabelRule {
                label: "api".into(),
                selector: Selector::Equals {
                    slot: "flags".into(),
                    value: Value::Text("both".into()),
                },
                slots: vec!["api_report".into()],
            },
        ],
    }
}
fn observed(exit: i32, fields: &[(&str, Value)]) -> Observed {
    Observed {
        exit,
        slots: fields
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect::<BTreeMap<_, _>>(),
    }
}
fn strv(s: &str) -> Value {
    Value::Text(s.into())
}

#[test]
fn value_classification_with_no_matching_labels_is_successful_empty_set() {
    let c = value_contract();
    let o = observed(0, &[("flags", strv("none"))]);
    let r = classify(&c, &o).unwrap();
    assert_eq!(r.disposition, Disp::Resolved);
    assert_eq!(r.outcomes, Some(vec![]));
    assert_eq!(r.exposed, vec!["flags"]);
}

#[test]
fn overlapping_selectors_union_labels_and_required_slots() {
    let c = value_contract();
    let o = observed(
        0,
        &[
            ("flags", strv("both")),
            ("auth_report", strv("auth")),
            ("api_report", strv("api")),
        ],
    );
    let r = classify(&c, &o).unwrap();
    assert_eq!(r.disposition, Disp::Resolved);
    assert_eq!(r.outcomes, Some(vec!["api".into(), "auth".into()]));
    assert_eq!(r.exposed, vec!["api_report", "auth_report", "flags"]);
    assert!(compatible_reuse(&c, &c, &o, &r));
}

#[test]
fn missing_any_of_multiple_selected_slots_fails_whole_classification() {
    let r = classify(
        &value_contract(),
        &observed(0, &[("flags", strv("both")), ("auth_report", strv("ok"))]),
    )
    .unwrap();
    assert_eq!(r.disposition, Disp::ContractFailed);
    assert_eq!(r.outcomes, None);
    assert_eq!(r.detail.as_deref(), Some("slot_missing:api_report"));
}

#[test]
fn missing_selector_common_slot_is_contract_failure_not_empty_selection() {
    let r = classify(&value_contract(), &observed(0, &[])).unwrap();
    assert_eq!(r.disposition, Disp::ContractFailed);
    assert_eq!(r.outcomes, None);
}

#[test]
fn nonzero_value_gate_and_unclaimed_exit_have_no_label_set() {
    let o = observed(1, &[("flags", strv("both"))]);
    let r = classify(&value_contract(), &o).unwrap();
    assert_eq!(r.disposition, Disp::ExecutionFailed);
    assert_eq!(r.outcomes, None);
    let exits = Contract {
        common_slots: vec![],
        rules: vec![LabelRule {
            label: "fixed".into(),
            selector: Selector::ExitCodes(vec![1, 2]),
            slots: vec![],
        }],
    };
    // A process that exits normally may resolve without matching any
    // named outcome, even when its author declared exit-code selectors.
    let empty = classify(&exits, &observed(0, &[])).unwrap();
    assert_eq!(empty.disposition, Disp::Resolved);
    assert_eq!(empty.outcomes, Some(vec![]));
    let r = classify(&exits, &observed(3, &[])).unwrap();
    assert_eq!(r.disposition, Disp::ExecutionFailed);
    assert_eq!(r.outcomes, None);
    assert_eq!(r.detail.as_deref(), Some("unclaimed_exit"));
}

#[test]
fn claimed_nonzero_exit_can_resolve_multiple_labels() {
    let c = Contract {
        common_slots: vec![],
        rules: vec![
            LabelRule {
                label: "changed".into(),
                selector: Selector::ExitCodes(vec![2]),
                slots: vec!["report".into()],
            },
            LabelRule {
                label: "review".into(),
                selector: Selector::ExitCodes(vec![2, 3]),
                slots: vec![],
            },
        ],
    };
    let r = classify(&c, &observed(2, &[("report", strv("ok"))])).unwrap();
    assert_eq!(r.disposition, Disp::Resolved);
    assert_eq!(r.outcomes, Some(vec!["changed".into(), "review".into()]));
}

#[test]
fn selector_cannot_depend_on_outcome_specific_slot() {
    let c = Contract {
        common_slots: vec![],
        rules: vec![LabelRule {
            label: "a".into(),
            selector: Selector::Equals {
                slot: "a_only".into(),
                value: Value::Bool(true),
            },
            slots: vec!["a_only".into()],
        }],
    };
    assert_eq!(
        validate(&c),
        Err("selector must read an unconditional common slot")
    );
}

#[test]
fn no_reuse_across_different_selector_contracts_even_when_slot_values_equal() {
    let c = value_contract();
    let o = observed(0, &[("flags", strv("none"))]);
    let a = classify(&c, &o).unwrap();
    assert!(compatible_reuse(&c, &c, &o, &a));
    let mut incompatible = c.clone();
    incompatible.rules[0].label = "renamed".into();
    assert!(!compatible_reuse(&c, &incompatible, &o, &a));
    let forged = Answer {
        outcomes: Some(vec!["auth".into()]),
        ..a
    };
    assert!(!compatible_reuse(&c, &c, &o, &forged));
}

#[test]
fn reuse_contract_comparison_is_canonical_under_authoring_reordering() {
    let c = value_contract();
    let o = observed(0, &[("flags", strv("none"))]);
    let answer = classify(&c, &o).unwrap();
    let mut reordered = c.clone();
    reordered.rules.reverse();
    assert!(compatible_reuse(&c, &reordered, &o, &answer));
}
