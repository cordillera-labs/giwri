//! Local syntax of typed input delivery in the next authored Ritual surface.
//!
//! Ingress values share the slot source grammar. A consumer chooses exactly
//! one delivery adapter: materialized view path, process environment, or (as
//! a separate Summon-level declaration) immutable-file standard input.

use crate::AdmissionPredicate;
use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::reader::{TableReader, ValueReader};
use crate::vocabulary::ritual_document::{input, stdin};
use crate::{
    AccessMode, AdmissionValuePath, EnvironmentVariableName, SlotRef, ValueSource, ViewPath,
};

/// A successful semantic value or explicitly retained failure evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputValueSource {
    Semantic(ValueSource),
    Evidence(SlotRef),
}

/// Exactly one way to present a bound value inside a command Waking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputDelivery {
    Materialized {
        target: ViewPath,
        access: AccessMode,
    },
    Environment(EnvironmentVariableName),
}

impl InputDelivery {
    /// The view target and access of a materialized delivery; `None` for an
    /// environment delivery.
    #[must_use]
    pub const fn materialized(&self) -> Option<(&ViewPath, AccessMode)> {
        match self {
            Self::Materialized { target, access } => Some((target, *access)),
            Self::Environment(_) => None,
        }
    }
}

/// One source and its one declared delivery destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedInput {
    pub source: InputValueSource,
    pub delivery: InputDelivery,
}

/// A file value delivered as immutable bytes on standard input. Kind and
/// source availability are checked against declarations by graph validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedStdin {
    pub source: ValueSource,
}

impl TypedInput {
    /// Parse one entry in the 0.5.1 `input` array.
    ///
    /// # Errors
    ///
    /// Refuses absent or competing sources, absent or competing destinations,
    /// malformed source and target names, and `access` on environment delivery.
    // clone-accepted: The input declaration has its own located public parser entrypoint, distinct from stdin despite their common ValueReader adapter.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> std::result::Result<Self, DefinitionError> {
        let mut reader = value.table()?;
        let from = reader.optional(input::FROM);
        let evidence = reader.optional(input::EVIDENCE_FROM);
        let source = match (from, evidence) {
            (Some(from), None) => InputValueSource::Semantic(from.value_source()?),
            (None, Some(evidence)) => InputValueSource::Evidence(evidence.slot_ref()?),
            _ => {
                return Err(value.error(DefinitionErrorKind::InvalidTypedInput(
                    "exactly one of from or evidence-from is required".to_owned(),
                )));
            }
        };
        let delivery = parse_delivery(&mut reader, value)?;
        reader.finish()?;
        Ok(Self { source, delivery })
    }
}

fn parse_delivery(
    reader: &mut TableReader<'_>,
    value: &ValueReader<'_>,
) -> std::result::Result<InputDelivery, DefinitionError> {
    let target = reader.optional(input::TARGET);
    let env = reader.optional(input::ENV);
    let access = reader.optional(input::ACCESS);
    let delivery = match (target, env) {
        (Some(target), None) => {
            let access = access.ok_or_else(|| {
                value.error(DefinitionErrorKind::InvalidTypedInput(
                    "a materialized target requires access".to_owned(),
                ))
            })?;
            InputDelivery::Materialized {
                target: target.view_path()?,
                access: access.keyword()?,
            }
        }
        (None, Some(env)) => {
            if access.is_some() {
                return Err(value.error(DefinitionErrorKind::InvalidTypedInput(
                    "environment delivery has no access mode".to_owned(),
                )));
            }
            let name = EnvironmentVariableName::new(env.string()?).map_err(|error| {
                env.error(DefinitionErrorKind::InvalidTypedInput(error.to_string()))
            })?;
            InputDelivery::Environment(name)
        }
        _ => {
            return Err(value.error(DefinitionErrorKind::InvalidTypedInput(
                "exactly one of target or env is required".to_owned(),
            )));
        }
    };
    Ok(delivery)
}

impl TypedStdin {
    /// Parse `stdin = { from = "..." }` using the shared semantic source form.
    ///
    /// # Errors
    ///
    /// Refuses retained failure evidence and unknown members.
    // clone-accepted: The stdin declaration deliberately uses the same located entrypoint shape but refuses evidence delivery and enforces a different contract.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    // clone-accepted: Typed stdin has a small independent closed-table reader; folding it into materialized input parsing would conflate incompatible delivery rules.
    pub(crate) fn parse(value: &ValueReader<'_>) -> std::result::Result<Self, DefinitionError> {
        let mut reader = value.table()?;
        if let Some(evidence) = reader.optional(stdin::EVIDENCE_FROM) {
            return Err(evidence.error(DefinitionErrorKind::StdinEvidenceSource));
        }
        let source = reader.required(stdin::FROM)?.value_source()?;
        reader.finish()?;
        Ok(Self { source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Value {
        toml::Value::Table(toml::from_str(text).unwrap())
    }

    #[test]
    fn semantic_sources_use_materialized_env_and_stdin_delivery() {
        let materialized = TypedInput::from_authored(
            &table("from = 'visit.plan'\ntarget = '/in/plan'\naccess = 'read'"),
            "input[0]",
        )
        .unwrap();
        assert!(matches!(
            materialized.delivery,
            InputDelivery::Materialized { .. }
        ));
        let env = TypedInput::from_authored(
            &table("from = 'invocation.tier'\nenv = 'REVIEW_TIER'"),
            "input[1]",
        )
        .unwrap();
        assert!(matches!(env.delivery, InputDelivery::Environment(_)));
        let stdin = TypedStdin::from_authored(&table("from = 'visit.plan'"), "stdin").unwrap();
        assert_eq!(stdin.source, ValueSource::parse("visit.plan").unwrap());
    }

    #[test]
    fn delivery_and_source_exclusivity_are_local_refusals() {
        for text in [
            "from = 'visit.plan'\nenv = 'X'\ntarget = '/in/x'\naccess = 'read'",
            "from = 'visit.plan'\nenv = 'X'\naccess = 'read'",
            "from = 'visit.plan'\ntarget = '/in/x'",
            "from = 'visit.plan'\nenv = 'bad-name'",
            "from = 'visit.plan'\nevidence-from = 'review.plan'\nenv = 'X'",
            "env = 'X'",
        ] {
            assert!(
                TypedInput::from_authored(&table(text), "input[0]").is_err(),
                "{text}"
            );
        }
        assert!(
            TypedStdin::from_authored(&table("evidence-from = 'review.plan'"), "stdin").is_err()
        );
    }
}

#[cfg(test)]
mod delivery_tests {
    use super::*;

    #[test]
    fn only_a_materialized_delivery_names_a_target() {
        let target = ViewPath::new("/in/x").unwrap();
        let materialized = InputDelivery::Materialized {
            target: target.clone(),
            access: AccessMode::Read,
        };
        assert_eq!(
            materialized.materialized(),
            Some((&target, AccessMode::Read))
        );
        let environment = InputDelivery::Environment(EnvironmentVariableName::new("X").unwrap());
        assert_eq!(environment.materialized(), None);
    }
}

/// An input source in the consumer-admission authored surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerInputSource {
    Semantic(AdmissionValuePath),
    Evidence(SlotRef),
}

/// An input with its authored optionality and delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerInput {
    pub source: ConsumerInputSource,
    pub delivery: InputDelivery,
    /// `None` records that the author omitted the default `false`.
    pub optional_declared: Option<bool>,
    /// An authored current-occurrence outcome guard, unlike historical optionality.
    pub when: Option<AdmissionPredicate>,
}

// clone-accepted: the 0.6 conditional-input parser retains a separate located entrypoint from historical typed inputs so guard/optionality rules cannot leak across schemas.
impl ConsumerInput {
    /// Parse one consumer-side input declaration.
    ///
    /// # Errors
    ///
    /// Refuses malformed references, competing sources or deliveries, and
    /// non-boolean optionality.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> std::result::Result<Self, DefinitionError> {
        let mut reader = value.table()?;
        let source = match (
            reader.optional(input::FROM),
            reader.optional(input::EVIDENCE_FROM),
        ) {
            (Some(from), None) => {
                ConsumerInputSource::Semantic(AdmissionValuePath::parse(from.string()?).map_err(
                    |error| from.error(DefinitionErrorKind::InvalidTypedInput(error.to_string())),
                )?)
            }
            (None, Some(evidence)) => ConsumerInputSource::Evidence(evidence.slot_ref()?),
            _ => {
                return Err(value.error(DefinitionErrorKind::InvalidTypedInput(
                    "exactly one of from or evidence-from is required".to_owned(),
                )));
            }
        };
        let optional_declared = reader
            .optional(input::OPTIONAL)
            .map(|entry| {
                entry.value().as_bool().ok_or_else(|| {
                    entry.error(DefinitionErrorKind::UnexpectedType {
                        expected: "a boolean",
                        found: entry.value().type_str(),
                    })
                })
            })
            .transpose()?;
        let when = reader
            .optional(input::WHEN)
            .map(|entry| AdmissionPredicate::from_authored(entry.value(), entry.location()))
            .transpose()?;
        if when.is_some()
            && (matches!(optional_declared, Some(true))
                || matches!(source, ConsumerInputSource::Evidence(_)))
        {
            return Err(value.error(DefinitionErrorKind::InvalidTypedInput(
                "a guarded current-occurrence input must be required semantic data, not optional historical evidence".to_owned(),
            )));
        }
        let delivery = parse_delivery(&mut reader, value)?;
        reader.finish()?;
        Ok(Self {
            source,
            delivery,
            optional_declared,
            when,
        })
    }

    /// Effective optionality; omitted declarations default to required.
    #[must_use]
    pub const fn optional(&self) -> bool {
        matches!(self.optional_declared, Some(true))
    }
}

/// A standard-input source in the consumer-admission authored surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerStdin {
    pub source: AdmissionValuePath,
}

impl ConsumerStdin {
    /// Parse the standard-input declaration.
    ///
    /// # Errors
    ///
    /// Refuses retained evidence, malformed references, and unknown members.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        if let Some(evidence) = reader.optional(stdin::EVIDENCE_FROM) {
            return Err(evidence.error(DefinitionErrorKind::StdinEvidenceSource));
        }
        let from = reader.required(stdin::FROM)?;
        let source = AdmissionValuePath::parse(from.string()?).map_err(|error| {
            from.error(DefinitionErrorKind::InvalidTypedInput(error.to_string()))
        })?;
        reader.finish()?;
        Ok(Self { source })
    }
}
