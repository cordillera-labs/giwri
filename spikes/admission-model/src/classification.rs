//! Focused successful-result classifier for the 0.6 architecture-freeze
//! spike. Models only exact scalar-value selectors and exit-code selectors.
//! Real binary slot adapters, canonical JSON and process evidence are separate.
use std::collections::{BTreeMap, BTreeSet};

use crate::ritual::Disp;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Bool(bool),
    Integer(i64),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Selector {
    ExitCodes(Vec<i32>),
    Equals { slot: String, value: Value },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LabelRule {
    pub label: String,
    pub selector: Selector,
    /// Required *in addition* to common slots, if the selector matches.
    pub slots: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contract {
    pub common_slots: Vec<String>,
    pub rules: Vec<LabelRule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub exit: i32,
    pub slots: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub disposition: Disp,
    /// None on any failure; Some(empty) means authoritative success.
    pub outcomes: Option<Vec<String>>,
    pub detail: Option<String>,
    /// Exactly the semantic slots exposed by the completed contract.
    pub exposed: Vec<String>,
}

/// Reject ambiguous *contract authoring*, not simultaneous matching labels.
pub fn validate(c: &Contract) -> Result<(), &'static str> {
    let mut names = BTreeSet::new();
    let mut mode = None;
    for r in &c.rules {
        if !names.insert(&r.label) {
            return Err("duplicate outcome label");
        }
        let is_exit = matches!(r.selector, Selector::ExitCodes(_));
        if mode.replace(is_exit).is_some_and(|m| m != is_exit) {
            return Err("mixed exit and value selectors");
        }
        if let Selector::Equals { slot, .. } = &r.selector {
            if !c.common_slots.contains(slot) {
                return Err("selector must read an unconditional common slot");
            }
        }
    }
    Ok(())
}

/// All matching labels co-hold. Absence of a value match is a successful
/// empty set; absence of an exit-code claim is execution failure. No failure
/// ever reports a successful empty set.
pub fn classify(c: &Contract, observed: &Observed) -> Result<Answer, &'static str> {
    validate(c)?;
    let fail = |disposition: Disp, code: &str| Answer {
        disposition,
        outcomes: None,
        detail: Some(code.into()),
        exposed: vec![],
    };
    let is_exit = c
        .rules
        .iter()
        .any(|r| matches!(r.selector, Selector::ExitCodes(_)));
    if observed.exit != 0 && !is_exit {
        return Ok(fail(Disp::ExecutionFailed, "nonzero_exit"));
    }
    let matched: Vec<&LabelRule> = c
        .rules
        .iter()
        .filter(|rule| match &rule.selector {
            Selector::ExitCodes(codes) => codes.contains(&observed.exit),
            Selector::Equals { slot, value } => observed.slots.get(slot) == Some(value),
        })
        .collect();
    // No matching label is not itself failure. A normal zero exit can
    // resolve with the empty outcome set. A nonzero exit must explicitly
    // be claimed by at least one exit selector to resolve.
    if is_exit && matched.is_empty() && observed.exit != 0 {
        return Ok(fail(Disp::ExecutionFailed, "unclaimed_exit"));
    }
    if !is_exit && c.rules.is_empty() && observed.exit != 0 {
        return Ok(fail(Disp::ExecutionFailed, "unclaimed_exit"));
    }
    // A value selector depends on its common slot even when no label matches.
    // Other common slots and the union of all selected conditional slots
    // must also exist, or the result is a contract failure.
    let mut required: BTreeSet<String> = c.common_slots.iter().cloned().collect();
    for rule in &matched {
        required.extend(rule.slots.iter().cloned());
    }
    if let Some(missing) = required.iter().find(|s| !observed.slots.contains_key(*s)) {
        return Ok(fail(
            Disp::ContractFailed,
            &format!("slot_missing:{missing}"),
        ));
    }
    let mut outcomes: Vec<String> = matched.iter().map(|rule| rule.label.clone()).collect();
    outcomes.sort();
    let exposed = required.into_iter().collect();
    Ok(Answer {
        disposition: Disp::Resolved,
        outcomes: Some(outcomes),
        detail: None,
        exposed,
    })
}

/// A reuse witness is only eligible if the *pinned selector contract* is
/// compatible and the source's classification evidence reproduces exactly.
/// Canonical comparison ignores authoring order of label rules, slots,
/// and the order of exit-code alternatives (not their exact content).
fn canonical_contract(c: &Contract) -> Contract {
    let mut normalized = c.clone();
    normalized.common_slots.sort();
    normalized.common_slots.dedup();
    for rule in &mut normalized.rules {
        rule.slots.sort();
        rule.slots.dedup();
        if let Selector::ExitCodes(codes) = &mut rule.selector {
            codes.sort_unstable();
            codes.dedup();
        }
    }
    normalized.rules.sort();
    normalized
}

pub fn compatible_reuse(
    source_contract: &Contract,
    requested_contract: &Contract,
    source_observation: &Observed,
    source_answer: &Answer,
) -> bool {
    if validate(source_contract).is_err()
        || validate(requested_contract).is_err()
        || canonical_contract(source_contract) != canonical_contract(requested_contract)
    {
        return false;
    }
    classify(requested_contract, source_observation)
        .is_ok_and(|answer| &answer == source_answer && answer.disposition == Disp::Resolved)
}
