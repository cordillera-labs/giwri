//! Locally checked selectors for a Summon's declared outcomes.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::gate_outcome as authored;
use crate::{Name, OutputPath, ValueComparison};
use std::collections::BTreeSet;

/// One declared outcome and its outcome-specific slot names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateOutcome {
    pub selector: GateSelector,
    /// Absence is kept distinct from an explicitly empty list for authored identity.
    pub slots: Option<BTreeSet<Name>>,
}

/// One way a process can select its declared outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateSelector {
    Exit(BTreeSet<i32>),
    Value {
        path: OutputPath,
        comparison: ValueComparison,
    },
}

// clone-accepted: outcome selectors keep their own located parser and refusal contract instead of folding disparate authored tables into a generic helper.
impl GateOutcome {
    /// Parse a declared outcome; cross-outcome exclusivity is checked later.
    ///
    /// # Errors
    ///
    /// Refuses malformed selectors, exit codes, comparisons, slots, and unknown keys.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let exit = reader.optional(authored::EXIT);
        let selected_value = reader.optional(authored::VALUE);
        let slots = reader
            .optional(authored::SLOTS)
            .map(|entry| {
                entry
                    .array()?
                    .iter()
                    .map(ValueReader::name)
                    .collect::<Result<BTreeSet<_>>>()
            })
            .transpose()?;
        let selector = match (exit, selected_value) {
            (Some(exit), None) => {
                let entries = if exit.value().is_array() {
                    exit.non_empty_array()?
                } else {
                    vec![exit]
                };
                let codes = entries
                    .iter()
                    .map(|entry| {
                        i32::try_from(entry.integer()?).map_err(|_| {
                            entry.error(DefinitionErrorKind::InvalidGateOutcome(
                                "exit code is outside the i32 range".to_owned(),
                            ))
                        })
                    })
                    .collect::<Result<BTreeSet<_>>>()?;
                GateSelector::Exit(codes)
            }
            (None, Some(selected_value)) => {
                let path = OutputPath::parse(selected_value.string()?).map_err(|error| {
                    selected_value.error(DefinitionErrorKind::InvalidGateOutcome(error.to_string()))
                })?;
                let comparison = ValueComparison::parse_from(&mut reader, value)?;
                GateSelector::Value { path, comparison }
            }
            _ => {
                return Err(value.error(DefinitionErrorKind::InvalidGateOutcome(
                    "exactly one of exit or value is required".to_owned(),
                )));
            }
        };
        reader.finish()?;
        Ok(Self { selector, slots })
    }
}
