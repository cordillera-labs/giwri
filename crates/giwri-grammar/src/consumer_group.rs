//! Consumer-declared static or expansion-backed concurrency groups.

use crate::cohort_outcome::{Criterion, criterion};
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::consumer_group as authored;
use crate::{CohortOutcome, CohortThreshold, Name};
use std::collections::{BTreeMap, BTreeSet};

/// A group declaration before graph membership and outcome validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGroup {
    pub members: BTreeSet<Name>,
    pub fail_fast: Option<FailFast>,
    pub outcomes: BTreeMap<Name, CohortOutcome>,
}

/// Optional execution control for the group's members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailFast {
    pub stop_on: Criterion,
    /// An omitted tolerance defaults to zero.
    pub tolerate: Option<CohortThreshold>,
}

// clone-accepted: group-specific authored parsing needs its own located error contract; abstracting away tiny entrypoint boilerplate would obscure that boundary.
impl ConsumerGroup {
    /// Parse one group, leaving cross-node restrictions to graph validation.
    ///
    /// # Errors
    ///
    /// Refuses missing or duplicate members, malformed outcomes, and unknown keys.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let members_entry = reader.required(authored::MEMBERS)?;
        let mut members = BTreeSet::new();
        for entry in members_entry.non_empty_array()? {
            if !members.insert(entry.name()?) {
                return Err(invalid(&entry, "group members must be distinct"));
            }
        }
        let fail_fast = reader
            .optional(authored::FAIL_FAST)
            .map(|entry| FailFast::parse(&entry))
            .transpose()?;
        let outcomes_entry = reader.required(authored::OUTCOMES)?;
        let outcomes =
            crate::consumer_control::outcome_table(&outcomes_entry, CohortOutcome::parse)?;
        if outcomes.is_empty() {
            return Err(invalid(&outcomes_entry, "group outcomes must not be empty"));
        }
        reader.finish()?;
        Ok(Self {
            members,
            fail_fast,
            outcomes,
        })
    }
}

impl FailFast {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let stop_on =
            criterion(&reader.required(crate::vocabulary::ritual_document::fail_fast::STOP_ON)?)?;
        let tolerate = reader
            .optional(crate::vocabulary::ritual_document::fail_fast::TOLERATE)
            .map(|entry| CohortThreshold::parse(&entry))
            .transpose()?;
        reader.finish()?;
        Ok(Self { stop_on, tolerate })
    }
}

fn invalid(value: &ValueReader<'_>, message: &str) -> DefinitionError {
    value.error(DefinitionErrorKind::InvalidGateOutcome(message.to_owned()))
}
