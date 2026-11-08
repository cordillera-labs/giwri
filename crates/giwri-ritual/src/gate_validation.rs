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

/// Validate outcome selector kinds, slot references, shapes, and exclusivity.
///
/// # Errors
///
/// Returns the first deterministic error, including selectors whose disjointness
/// cannot be proved from the declared field contracts.
pub fn validate_consumer_gate(
    summon: &giwri_grammar::ConsumerSummon,
) -> Result<(), ConsumerGateError> {
    let Some(outcomes) = &summon.control.outcomes else {
        return Ok(());
    };
    if outcomes.len() < 2 {
        return Err(ConsumerGateError::TooFewOutcomes);
    }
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
    for (i, (first_name, first)) in outcomes.iter().enumerate() {
        for (second_name, second) in outcomes.iter().skip(i + 1) {
            let overlap = match (&first.selector, &second.selector) {
                (GateSelector::Exit(a), GateSelector::Exit(b)) => !a.is_disjoint(b),
                (
                    GateSelector::Value {
                        path: a,
                        comparison: x,
                    },
                    GateSelector::Value {
                        path: b,
                        comparison: y,
                    },
                ) => {
                    let shape = |path: &giwri_grammar::OutputPath| {
                        summon
                            .slots
                            .get(&path.slot)
                            .and_then(|slot| slot.shape.as_ref())
                            .and_then(|shape| shape.field(&path.fields))
                    };
                    match (shape(a), shape(b)) {
                        (Some(first_shape), Some(_)) if a == b => {
                            comparisons_overlap(x, y, first_shape)
                        }
                        (Some(first_shape), Some(second_shape)) => {
                            comparisons_overlap(x, x, first_shape)
                                && comparisons_overlap(y, y, second_shape)
                        }
                        _ => true,
                    }
                }
                _ => true,
            };
            if overlap {
                return Err(ConsumerGateError::OverlappingOutcomes {
                    first: first_name.clone(),
                    second: second_name.clone(),
                });
            }
        }
    }
    Ok(())
}

fn comparisons_overlap(
    a: &giwri_grammar::RouteComparison,
    b: &giwri_grammar::RouteComparison,
    shape: &giwri_grammar::JsonShape,
) -> bool {
    use giwri_grammar::RouteComparison as C;
    if let Some(values) = finite(a) {
        return values
            .iter()
            .any(|value| shape.validate(value).is_ok() && comparison_matches(b, value));
    }
    if let Some(values) = finite(b) {
        return values
            .iter()
            .any(|value| shape.validate(value).is_ok() && comparison_matches(a, value));
    }
    let giwri_grammar::JsonShape::Integer { min, max } = shape else {
        return true;
    };
    let bounds = |comparison: &C| -> (i128, i128) {
        match comparison {
            C::Lt(n) => (i128::MIN, i128::from(*n) - 1),
            C::Le(n) => (i128::MIN, i128::from(*n)),
            C::Gt(n) => (i128::from(*n) + 1, i128::MAX),
            C::Ge(n) => (i128::from(*n), i128::MAX),
            _ => unreachable!("finite comparisons handled above"),
        }
    };
    let (a_min, a_max) = bounds(a);
    let (b_min, b_max) = bounds(b);
    i128::from(*min).max(a_min).max(b_min) <= i128::from(*max).min(a_max).min(b_max)
}

fn finite(comparison: &giwri_grammar::RouteComparison) -> Option<&[giwri_domain::CanonicalJson]> {
    match comparison {
        giwri_grammar::RouteComparison::Eq(value) => Some(std::slice::from_ref(value)),
        giwri_grammar::RouteComparison::In(values) => Some(values.as_slice()),
        _ => None,
    }
}

fn comparison_matches(
    comparison: &giwri_grammar::RouteComparison,
    value: &giwri_domain::CanonicalJson,
) -> bool {
    use giwri_grammar::RouteComparison as C;
    match comparison {
        C::Eq(expected) => value == expected,
        C::In(expected) => expected.contains(value),
        C::Lt(n) => value.integral().is_some_and(|v| v < *n),
        C::Le(n) => value.integral().is_some_and(|v| v <= *n),
        C::Gt(n) => value.integral().is_some_and(|v| v > *n),
        C::Ge(n) => value.integral().is_some_and(|v| v >= *n),
    }
}
