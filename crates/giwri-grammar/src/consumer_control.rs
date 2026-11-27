//! Consumer-declared inputs and control on one Summon.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, TableReader, ValueReader};
use crate::vocabulary::ritual_document::consumer_control as authored;
use crate::{
    AdmissionAtom, AdmissionPredicate, ConsumerInput, ConsumerStdin, Disposition, GateOutcome,
    MaxVisitsDeclaration, Name, StateDeclaration,
};
use std::collections::BTreeMap;

/// Consumer-side declarations before graph validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerControl {
    pub inputs: Vec<ConsumerInput>,
    pub stdin: Option<ConsumerStdin>,
    pub when: Option<AdmissionPredicate>,
    pub after: Vec<Name>,
    pub again: Option<AdmissionPredicate>,
    pub max_visits: Option<MaxVisitsDeclaration>,
    pub state: BTreeMap<Name, StateDeclaration>,
    /// An explicit empty table remains distinguishable from no gate.
    pub outcomes: Option<BTreeMap<Name, GateOutcome>>,
}

impl ConsumerControl {
    /// Parse a control-only table, without the Summon's command or slot fields.
    /// The full Ritual parser shares the same field reader at schema cutover.
    ///
    /// # Errors
    ///
    /// Refuses malformed declarations, retired routing keys, and unknown keys.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let result = Self::parse_from(&mut reader)?;
        reader.finish()?;
        Ok(result)
    }

    pub(crate) fn parse_from(reader: &mut TableReader<'_>) -> Result<Self> {
        let inputs = reader
            .optional(authored::INPUT)
            .map(|entry| entry.array()?.iter().map(ConsumerInput::parse).collect())
            .transpose()?
            .unwrap_or_default();
        let stdin = reader
            .optional(authored::STDIN)
            .map(|entry| ConsumerStdin::from_authored(entry.value(), entry.location()))
            .transpose()?;
        let when = reader
            .optional(authored::WHEN)
            .map(|entry| AdmissionPredicate::from_authored(entry.value(), entry.location()))
            .transpose()?;
        let after = reader
            .optional(authored::AFTER)
            .map(|entry| entry.array()?.iter().map(ValueReader::name).collect())
            .transpose()?
            .unwrap_or_default();
        let again = reader
            .optional(authored::AGAIN)
            .map(|entry| AdmissionPredicate::from_authored(entry.value(), entry.location()))
            .transpose()?;
        let max_visits = reader
            .optional(authored::MAX_VISITS)
            .map(|entry| MaxVisitsDeclaration::parse(&entry))
            .transpose()?;
        let state = reader
            .optional(authored::STATE)
            .map(|entry| named_table(&entry, StateDeclaration::parse))
            .transpose()?
            .unwrap_or_default();
        let outcomes = reader
            .optional(authored::OUTCOMES)
            .map(|entry| outcome_table(&entry, GateOutcome::parse))
            .transpose()?;
        Ok(Self {
            inputs,
            stdin,
            when,
            after,
            again,
            max_visits,
            state,
            outcomes,
        })
    }

    /// Apply `after` as a conjunction of resolved-disposition atoms.
    #[must_use]
    pub fn effective_when(&self) -> Option<AdmissionPredicate> {
        let mut terms: Vec<_> = self.when.iter().cloned().collect();
        terms.extend(self.after.iter().cloned().map(|producer| {
            AdmissionPredicate::Atom(AdmissionAtom::Disposition {
                producer,
                disposition: Disposition::Resolved,
                detail: None,
                attempt: None,
            })
        }));
        match terms.len() {
            0 => None,
            1 => terms.pop(),
            _ => Some(AdmissionPredicate::All(terms)),
        }
    }
}

/// A table of outcomes, whose names may not be disposition spellings.
pub(crate) fn outcome_table<T>(
    entry: &ValueReader<'_>,
    parse: impl Fn(&ValueReader<'_>) -> Result<T>,
) -> Result<BTreeMap<Name, T>> {
    entry
        .table()?
        .entries()
        .into_iter()
        .map(|(name, value)| {
            Ok((
                crate::cohort_outcome::outcome_name(&value, name)?,
                parse(&value)?,
            ))
        })
        .collect()
}

pub(crate) fn named_table<T>(
    entry: &ValueReader<'_>,
    parse: impl Fn(&ValueReader<'_>) -> Result<T>,
) -> Result<BTreeMap<Name, T>> {
    entry
        .table()?
        .entries()
        .into_iter()
        .map(|(name, value)| {
            let name = Name::new(name)
                .map_err(|error| value.error(DefinitionErrorKind::InvalidName(error)))?;
            Ok((name, parse(&value)?))
        })
        .collect()
}
