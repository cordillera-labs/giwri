//! Static contracts of declared loop-state sources.

use giwri_grammar::{
    AdmissionValuePath, AdmissionValueSource, ConsumerRitual, Name, SlotKind, ValueContract,
    ValueContractCompatibilityError, validate_value_contract_compatibility,
};
use std::fmt;

/// Which state source failed its contract check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateSourceSide {
    Initial,
    Previous,
}

/// A state source cannot be resolved to a compatible authored value contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateContractError {
    UnknownSource {
        entry: Name,
        state: Name,
        side: StateSourceSide,
    },
    InvalidProjection {
        entry: Name,
        state: Name,
        side: StateSourceSide,
    },
    /// A Gather's population is a directory computed for its consumers, not
    /// one immutable value a later visit could carry.
    Population {
        entry: Name,
        state: Name,
        side: StateSourceSide,
    },
    Incompatible {
        entry: Name,
        state: Name,
        side: StateSourceSide,
        reason: ValueContractCompatibilityError,
    },
}

impl fmt::Display for StateContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSource { entry, state, side } => {
                write!(f, "state '{entry}.{state}' {side:?} names an unknown value")
            }
            Self::InvalidProjection { entry, state, side } => write!(
                f,
                "state '{entry}.{state}' {side:?} projects an undeclared JSON field"
            ),
            Self::Population { entry, state, side } => write!(
                f,
                "state '{entry}.{state}' {side:?} cannot carry a Gather's population"
            ),
            Self::Incompatible {
                entry,
                state,
                side,
                reason,
            } => write!(
                f,
                "state '{entry}.{state}' {side:?} source is incompatible: {reason}"
            ),
        }
    }
}
impl std::error::Error for StateContractError {}

/// Check state source existence, field projections, kind, and JSON refinement.
///
/// Membership and availability on every continuation require the loop forest
/// and reachable-state analysis and are checked separately.
///
/// # Errors
///
/// Refuses unknown sources, invalid projections, or incompatible contracts.
pub fn validate_state_contracts(ritual: &ConsumerRitual) -> Result<(), StateContractError> {
    for (entry, summon) in &ritual.summons {
        for (name, state) in &summon.control.state {
            let target = ValueContract {
                kind: state.kind,
                shape: state.shape.clone(),
            };
            for (side, path) in [
                (StateSourceSide::Initial, &state.initial),
                (StateSourceSide::Previous, &state.previous),
            ] {
                if let AdmissionValueSource::Slot(reference) = &path.source
                    && ritual.gathers.contains_key(&reference.producer)
                {
                    return Err(StateContractError::Population {
                        entry: entry.clone(),
                        state: name.clone(),
                        side,
                    });
                }
                let unknown = || StateContractError::UnknownSource {
                    entry: entry.clone(),
                    state: name.clone(),
                    side,
                };
                let mut source = source_contract(ritual, path).ok_or_else(unknown)?;
                if !path.fields.is_empty() {
                    source.shape = source
                        .shape
                        .as_ref()
                        .and_then(|shape| shape.field(&path.fields))
                        .cloned();
                    if source.kind != SlotKind::Json || source.shape.is_none() {
                        return Err(StateContractError::InvalidProjection {
                            entry: entry.clone(),
                            state: name.clone(),
                            side,
                        });
                    }
                }
                validate_value_contract_compatibility(&source, &target).map_err(|reason| {
                    StateContractError::Incompatible {
                        entry: entry.clone(),
                        state: name.clone(),
                        side,
                        reason,
                    }
                })?;
            }
        }
    }
    Ok(())
}

pub(crate) fn source_contract(
    ritual: &ConsumerRitual,
    path: &AdmissionValuePath,
) -> Option<ValueContract> {
    match &path.source {
        AdmissionValueSource::Invocation(name) => ritual
            .arguments
            .get(name)
            .map(|argument| ValueContract::json(argument.shape.clone())),
        AdmissionValueSource::ProjectCapture => Some(ValueContract::opaque(SlotKind::Tree)),
        AdmissionValueSource::Slot(reference) => {
            if let Some(slot) = ritual
                .summons
                .get(&reference.producer)
                .and_then(|summon| summon.slots.get(&reference.slot))
            {
                Some(ValueContract {
                    kind: slot.kind,
                    shape: slot.shape.clone(),
                })
            } else {
                ritual
                    .gathers
                    .get(&reference.producer)
                    .and_then(|gather| gather.slots.get(&reference.slot))
                    .map(|slot| ValueContract::opaque(slot.kind))
            }
        }
        AdmissionValueSource::ExpansionItem
        | AdmissionValueSource::Disposition(_)
        | AdmissionValueSource::State { .. }
        | AdmissionValueSource::Iteration { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::source_contract;
    use giwri_grammar::{AdmissionValuePath, ConsumerRitual};

    #[test]
    fn sources_without_a_declared_slot_have_no_contract_here() {
        let value: toml::Value =
            toml::from_str("name='t'\nentries=['a']\n[summon.a]\ncommand=['true']").unwrap();
        let ritual = ConsumerRitual::from_authored(&value, "ritual").unwrap();
        for text in [
            "expansion.item",
            "a.disposition",
            "a.state.s",
            "a.iteration.number",
        ] {
            let path = AdmissionValuePath::parse(text).unwrap();
            assert_eq!(source_contract(&ritual, &path), None, "{text}");
        }
    }
}
