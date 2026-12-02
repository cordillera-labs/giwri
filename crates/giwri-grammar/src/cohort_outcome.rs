//! Authored count outcomes shared by groups and Gathers.

use crate::Name;
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::cohort_outcome as authored;
use giwri_domain::{CohortForm, CountThreshold, Disposition, select_cohort_outcomes};
use std::collections::BTreeSet;

/// One cohort outcome; syntactic sugar is preserved for definition identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortOutcome {
    AtLeast {
        threshold: CohortThreshold,
        of: Criterion,
    },
    FewerThan {
        threshold: CohortThreshold,
        of: Criterion,
    },
    All(Criterion),
    Any(Criterion),
    /// `"vacuous"`: the cohort has no members.
    Vacuous,
    Stopped,
}

/// One typed member-result atom of a criterion.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CriterionAtom {
    /// A bare name: a resolved member carrying this authored label.
    Label(Name),
    /// `{ disposition = "…" }`: a member that ended with this disposition.
    Disposition(Disposition),
}

impl CriterionAtom {
    /// The member-result name this atom matches. Disposition spellings are
    /// reserved as outcome names, so a label never shares one.
    #[must_use]
    pub fn spelling(&self) -> &str {
        match self {
            Self::Label(name) => name.as_str(),
            Self::Disposition(disposition) => disposition.key(),
        }
    }
}

/// The member results a count form or `stop-on` counts: any atom matching.
pub type Criterion = BTreeSet<CriterionAtom>;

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

    /// A count outcome's threshold: `0` and `"0%"` say nothing a plain
    /// dependency on the cohort does not, so they are refused.
    fn parse_count_outcome(entry: &ValueReader<'_>) -> Result<Self> {
        let threshold = Self::parse(entry)?;
        if threshold.effective().is_zero() {
            return Err(invalid(
                entry,
                "a zero threshold always holds or never does; depend on the cohort with no outcome condition instead",
            ));
        }
        Ok(threshold)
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
                authored::VACUOUS => Ok(Self::Vacuous),
                authored::STOPPED => Ok(Self::Stopped),
                authored::RETIRED_EMPTY => {
                    Err(invalid(value, "\"empty\" is now spelled \"vacuous\""))
                }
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
                threshold: CohortThreshold::parse_count_outcome(&threshold)?,
                of: criterion(&of)?,
            },
            (None, Some(threshold), None, None, Some(of)) => Self::FewerThan {
                threshold: CohortThreshold::parse_count_outcome(&threshold)?,
                of: criterion(&of)?,
            },
            (None, None, Some(result), None, None) => Self::All(criterion(&result)?),
            (None, None, None, Some(result), None) => Self::Any(criterion(&result)?),
            _ => return Err(invalid(value, "choose exactly one count outcome form")),
        };
        reader.finish()?;
        Ok(outcome)
    }

    /// The criterion a count form counts members by.
    #[must_use]
    pub const fn criterion(&self) -> Option<&Criterion> {
        match self {
            Self::AtLeast { of, .. }
            | Self::FewerThan { of, .. }
            | Self::All(of)
            | Self::Any(of) => Some(of),
            Self::Vacuous | Self::Stopped => None,
        }
    }

    /// Evaluate the raw form on a complete set of final member results, each
    /// the names its criterion atoms can match: a resolved member's labels
    /// and `resolved`, or another member's one disposition.
    ///
    /// # Panics
    ///
    /// Panics if the result slice exceeds `u64::MAX` members on a target
    /// whose address space permits it.
    #[must_use]
    pub fn matches(&self, results: &[&[&str]], stopped: bool) -> bool {
        let spellings: Vec<&str> = self
            .criterion()
            .into_iter()
            .flatten()
            .map(CriterionAtom::spelling)
            .collect();
        let form = match self {
            Self::AtLeast { threshold, .. } => CohortForm::AtLeast {
                threshold: threshold.effective(),
                of: &spellings,
            },
            Self::FewerThan { threshold, .. } => CohortForm::FewerThan {
                threshold: threshold.effective(),
                of: &spellings,
            },
            Self::All(_) => CohortForm::AtLeast {
                threshold: CountThreshold::fraction(1, 1).expect("one is nonzero"),
                of: &spellings,
            },
            Self::Any(_) => CohortForm::AtLeast {
                threshold: CountThreshold::count(1),
                of: &spellings,
            },
            Self::Vacuous => CohortForm::Vacuous,
            Self::Stopped => CohortForm::Stopped,
        };
        select_cohort_outcomes(&[form], results, stopped) == [0]
    }
}

/// One atom or a list mixing bare labels and `{ disposition = … }` tables.
pub(crate) fn criterion(value: &ValueReader<'_>) -> Result<Criterion> {
    let mut atoms = Criterion::new();
    let entries = if value.value().is_array() {
        value.non_empty_array()?
    } else {
        vec![ValueReader::new(value.location(), value.value())]
    };
    for entry in entries {
        if entry.value().is_table() {
            let mut reader = entry.table()?;
            let named = reader.required(authored::DISPOSITION)?;
            let spellings = if named.value().is_array() {
                named.non_empty_array()?
            } else {
                vec![ValueReader::new(named.location(), named.value())]
            };
            for spelling in spellings {
                let disposition = Disposition::from_key(spelling.string()?)
                    .ok_or_else(|| invalid(&spelling, "unknown disposition"))?;
                if disposition == Disposition::Cancelled {
                    return Err(invalid(
                        &spelling,
                        "members are cancelled only after a stop, when no count form is evaluated; recover through the group's \"stopped\" outcome",
                    ));
                }
                atoms.insert(CriterionAtom::Disposition(disposition));
            }
            reader.finish()?;
        } else {
            let label = entry.name()?;
            if Disposition::from_key(label.as_str()).is_some() {
                return Err(invalid(
                    &entry,
                    &format!("'{label}' is a disposition; write {{ disposition = \"{label}\" }}"),
                ));
            }
            atoms.insert(CriterionAtom::Label(label));
        }
    }
    Ok(atoms)
}

/// Disposition spellings that no longer name a disposition but stay reserved
/// as outcome names. `skipped` was the producer-routed model's synthetic
/// disposition; the admission reference model still refuses it as a label,
/// so a Ritual that used it as one is refused rather than reinterpreted.
const RESERVED_RETIRED_DISPOSITIONS: [&str; 1] = ["skipped"];

/// Refuse an outcome name spelled like a disposition: on every Summon and
/// cohort, a bare name always means an authored label.
pub(crate) fn outcome_name(entry: &ValueReader<'_>, name: &str) -> Result<Name> {
    let name =
        Name::new(name).map_err(|error| entry.error(DefinitionErrorKind::InvalidName(error)))?;
    if Disposition::from_key(name.as_str()).is_some()
        || RESERVED_RETIRED_DISPOSITIONS.contains(&name.as_str())
    {
        return Err(invalid(
            entry,
            &format!("'{name}' is a disposition name, reserved; choose another outcome name"),
        ));
    }
    Ok(name)
}

fn invalid(value: &ValueReader<'_>, message: &str) -> DefinitionError {
    value.error(DefinitionErrorKind::InvalidGateOutcome(message.to_owned()))
}
