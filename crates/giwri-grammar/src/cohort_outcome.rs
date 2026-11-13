//! Authored count outcomes shared by groups and Gathers.

use crate::Name;
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::cohort_outcome as authored;
use giwri_domain::{CohortForm, CohortSelection, CountThreshold, select_cohort_outcome};
use std::collections::BTreeSet;

/// One cohort outcome; syntactic sugar is preserved for definition identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortOutcome {
    AtLeast {
        threshold: CohortThreshold,
        of: BTreeSet<Name>,
    },
    FewerThan {
        threshold: CohortThreshold,
        of: BTreeSet<Name>,
    },
    All(Name),
    Any(Name),
    Empty,
    Stopped,
}

/// An authored count or exact decimal percentage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortThreshold {
    Count(u64),
    Percent {
        authored: String,
        value: CountThreshold,
    },
}

impl CohortThreshold {
    /// The exact comparison threshold used by cohort evaluation.
    #[must_use]
    pub fn effective(&self) -> CountThreshold {
        match self {
            Self::Count(n) => CountThreshold::count(*n),
            Self::Percent { value, .. } => value.clone(),
        }
    }

    pub(crate) fn parse(entry: &ValueReader<'_>) -> Result<Self> {
        if let Some(n) = entry.value().as_integer() {
            return u64::try_from(n)
                .map(Self::Count)
                .map_err(|_| invalid(entry, "threshold must be non-negative"));
        }
        let text = entry.string()?;
        let value = CountThreshold::percentage(text)
            .ok_or_else(|| invalid(entry, "percentage must be a decimal followed by %"))?;
        Ok(Self::Percent {
            authored: text.to_owned(),
            value,
        })
    }
}

impl CohortOutcome {
    /// Parse one count outcome, without group/Gather-specific validation.
    ///
    /// # Errors
    ///
    /// Refuses malformed forms, names, or thresholds.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        if let Some(special) = value.value().as_str() {
            return match special {
                authored::EMPTY => Ok(Self::Empty),
                authored::STOPPED => Ok(Self::Stopped),
                _ => Err(invalid(value, "unknown special outcome")),
            };
        }
        let mut reader = value.table()?;
        let at_least = reader.optional(authored::AT_LEAST);
        let fewer_than = reader.optional(authored::FEWER_THAN);
        let all = reader.optional(authored::ALL);
        let any = reader.optional(authored::ANY);
        let of = reader.optional(authored::OF);
        let outcome = match (at_least, fewer_than, all, any, of) {
            (Some(threshold), None, None, None, Some(of)) => Self::AtLeast {
                threshold: CohortThreshold::parse(&threshold)?,
                of: names(&of)?,
            },
            (None, Some(threshold), None, None, Some(of)) => Self::FewerThan {
                threshold: CohortThreshold::parse(&threshold)?,
                of: names(&of)?,
            },
            (None, None, Some(result), None, None) => Self::All(result.name()?),
            (None, None, None, Some(result), None) => Self::Any(result.name()?),
            _ => return Err(invalid(value, "choose exactly one count outcome form")),
        };
        reader.finish()?;
        Ok(outcome)
    }

    /// Evaluate the raw form on a complete set of final member results.
    /// Precedence between outcomes belongs to cohort selection.
    ///
    /// # Panics
    ///
    /// Panics if the result slice exceeds `u64::MAX` members on a target
    /// whose address space permits it.
    #[must_use]
    pub fn matches(&self, results: &[&str], stopped: bool) -> bool {
        let (threshold, names, at_least) = match self {
            Self::AtLeast { threshold, of } => (
                threshold.effective(),
                of.iter().map(Name::as_str).collect::<Vec<_>>(),
                true,
            ),
            Self::FewerThan { threshold, of } => (
                threshold.effective(),
                of.iter().map(Name::as_str).collect::<Vec<_>>(),
                false,
            ),
            Self::All(name) => (
                CountThreshold::fraction(1, 1).expect("one is nonzero"),
                vec![name.as_str()],
                true,
            ),
            Self::Any(name) => (CountThreshold::count(1), vec![name.as_str()], true),
            Self::Empty => return results.is_empty(),
            Self::Stopped => return stopped,
        };
        let form = if at_least {
            CohortForm::AtLeast {
                threshold,
                of: &names,
            }
        } else {
            CohortForm::FewerThan {
                threshold,
                of: &names,
            }
        };
        matches!(
            select_cohort_outcome(&[form], results, false),
            CohortSelection::Matched(0)
        )
    }
}

fn names(value: &ValueReader<'_>) -> Result<BTreeSet<Name>> {
    if value.value().is_array() {
        value
            .non_empty_array()?
            .iter()
            .map(ValueReader::name)
            .collect()
    } else {
        Ok(BTreeSet::from([value.name()?]))
    }
}

fn invalid(value: &ValueReader<'_>, message: &str) -> DefinitionError {
    value.error(DefinitionErrorKind::InvalidGateOutcome(message.to_owned()))
}
