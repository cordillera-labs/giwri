//! Static checks on declared gate outcome selectors.

use giwri_grammar::{GateSelector, Name};
use std::fmt;

/// A consumer gate whose selectors are not well formed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerGateError {
    MixedSelectorKinds,
    UnknownSlot { outcome: Name, slot: Name },
    InvalidValuePath { outcome: Name },
    IncompatibleComparison { outcome: Name },
}

impl fmt::Display for ConsumerGateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
