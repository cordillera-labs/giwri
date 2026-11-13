//! Static checks on declared gate outcome selectors.

use giwri_grammar::{GateOutcome, GateSelector, Name};
use std::collections::BTreeMap;
use std::fmt;

/// A violation of the exit-selected gate contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitGateError {
    TooFewOutcomes,
    NotExitSelector {
        outcome: Name,
    },
    Overlap {
        first: Name,
        second: Name,
        code: i32,
    },
}

impl fmt::Display for ExitGateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewOutcomes => f.write_str("a gate requires at least two outcomes"),
            Self::NotExitSelector { outcome } => {
                write!(f, "outcome '{outcome}' does not use an exit selector")
            }
            Self::Overlap {
                first,
                second,
                code,
            } => write!(
                f,
                "outcomes '{first}' and '{second}' both claim exit code {code}"
            ),
        }
    }
}
impl std::error::Error for ExitGateError {}

/// Verify an exit-selected gate's cardinality and disjoint exit sets.
///
/// The caller selects this check only for an exit-selected gate. JSON value
/// selector validation is a separate check and must not be treated as an
/// error merely because it is not an exit selector.
///
/// # Errors
///
/// Returns the first deterministic cardinality, kind, or overlapping-code error.
pub fn validate_exit_gate(outcomes: &BTreeMap<Name, GateOutcome>) -> Result<(), ExitGateError> {
    if outcomes.len() < 2 {
        return Err(ExitGateError::TooFewOutcomes);
    }
    let mut claimed = BTreeMap::new();
    for (name, outcome) in outcomes {
        let GateSelector::Exit(codes) = &outcome.selector else {
            return Err(ExitGateError::NotExitSelector {
                outcome: name.clone(),
            });
        };
        for &code in codes {
            if let Some(first) = claimed.insert(code, name) {
                return Err(ExitGateError::Overlap {
                    first: first.clone(),
                    second: name.clone(),
                    code,
                });
            }
        }
    }
    Ok(())
}

/// A consumer gate that cannot be proved well formed and exclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerGateError {
    TooFewOutcomes,
    MixedSelectorKinds,
    UnknownSlot { outcome: Name, slot: Name },
    InvalidValuePath { outcome: Name },
    IncompatibleComparison { outcome: Name },
    OverlappingOutcomes { first: Name, second: Name },
}

impl fmt::Display for ConsumerGateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewOutcomes => f.write_str("a gate requires at least two outcomes"),
            Self::MixedSelectorKinds => f.write_str("a gate cannot mix exit and value selectors"),
            Self::UnknownSlot { outcome, slot } => {
                write!(f, "outcome '{outcome}' names unknown slot '{slot}'")
            }
            Self::InvalidValuePath { outcome } => {
                write!(f, "outcome '{outcome}' does not name a declared JSON field")
            }
            Self::IncompatibleComparison { outcome } => write!(
                f,
                "outcome '{outcome}' comparison is incompatible with its JSON field"
            ),
            Self::OverlappingOutcomes { first, second } => write!(
                f,
                "outcomes '{first}' and '{second}' are not provably disjoint"
            ),
        }
    }
}
impl std::error::Error for ConsumerGateError {}

/// Validate outcome selector kinds, common selector slots, and field shapes.
/// Overlapping outcome selectors are permitted: every matching label is emitted.
///
/// # Errors
///
/// Returns the first deterministic contract error. Matching labels form a set.
pub fn validate_consumer_gate(
    summon: &giwri_grammar::ConsumerSummon,
) -> Result<(), ConsumerGateError> {
    let Some(outcomes) = &summon.control.outcomes else {
        return Ok(());
    };
    let exit_gate = outcomes
        .values()
        .next()
        .is_some_and(|outcome| matches!(outcome.selector, GateSelector::Exit(_)));
    for (name, outcome) in outcomes {
        if matches!(outcome.selector, GateSelector::Exit(_)) != exit_gate {
            return Err(ConsumerGateError::MixedSelectorKinds);
        }
        for slot in outcome.slots.iter().flatten() {
            if !summon.slots.contains_key(slot) {
                return Err(ConsumerGateError::UnknownSlot {
                    outcome: name.clone(),
                    slot: slot.clone(),
                });
            }
        }
        if let GateSelector::Value { path, comparison } = &outcome.selector {
            // A selector source must be unconditional, never supplied only
            // by a label that the same selector would have to establish.
            if outcomes.values().any(|other| {
                other
                    .slots
                    .as_ref()
                    .is_some_and(|slots| slots.contains(&path.slot))
            }) {
                return Err(ConsumerGateError::InvalidValuePath {
                    outcome: name.clone(),
                });
            }
            let shape = summon
                .slots
                .get(&path.slot)
                .and_then(|slot| slot.shape.as_ref())
                .and_then(|shape| shape.field(&path.fields))
                .ok_or_else(|| ConsumerGateError::InvalidValuePath {
                    outcome: name.clone(),
                })?;
            if !comparison.is_compatible_with(shape) {
                return Err(ConsumerGateError::IncompatibleComparison {
                    outcome: name.clone(),
                });
            }
        }
    }
    Ok(())
}
