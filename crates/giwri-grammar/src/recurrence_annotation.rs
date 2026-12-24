//! Local syntax of a loop entry's budget and state, before loop-forest analysis.
//!
//! Validation proves loop membership, state source contracts, and budget
//! arguments against the whole Ritual. Parsing makes no assertion about
//! those cross-node facts.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::json_shape::JsonShape;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::{max_visits, state};
use crate::{AdmissionValuePath, AdmissionValueSource, Name, SlotKind, ValueSource};

/// The invocation argument that freezes a bounded cycle's visit budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaxVisitsDeclaration {
    pub argument: Name,
}

impl MaxVisitsDeclaration {
    /// Parse `max_visits = { from = "invocation.<name>" }`.
    ///
    /// # Errors
    ///
    /// Refuses non-invocation sources, unknown members, and malformed names.
    // clone-accepted: Each independent authored declaration keeps a located public TOML entrypoint; the visit-budget table is not an argument table, and sharing this tiny adapter would obscure which parser located the error.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let from = reader.required(max_visits::FROM)?;
        let source = from.value_source()?;
        reader.finish()?;
        match source {
            ValueSource::Invocation(argument) => Ok(Self { argument }),
            ValueSource::Visit(_) | ValueSource::Resolution(_) => {
                Err(from.error(DefinitionErrorKind::InvalidRecurrenceAnnotation(
                    "max_visits must name a constrained invocation integer".to_owned(),
                )))
            }
        }
    }
}

fn parse_kind_shape(
    reader: &mut crate::reader::TableReader<'_>,
) -> Result<(SlotKind, Option<JsonShape>)> {
    let kind_entry = reader.required(state::KIND)?;
    let kind_text = kind_entry.string()?;
    let kind = SlotKind::of_keyword(kind_text).ok_or_else(|| {
        kind_entry.error(DefinitionErrorKind::UnknownValue {
            value: kind_text.to_owned(),
            expected: "\"file\", \"tree\", \"collection\", \"json\"",
        })
    })?;
    let shape = match reader.optional(state::SHAPE) {
        Some(entry) if kind == SlotKind::Json => Some(JsonShape::parse(&entry)?),
        Some(entry) => return Err(entry.error(DefinitionErrorKind::ShapeOnNonJsonSlot)),
        None => None,
    };
    Ok((kind, shape))
}

/// A loop entry's declared cross-round memory slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateDeclaration {
    pub kind: SlotKind,
    pub shape: Option<JsonShape>,
    pub initial: AdmissionValuePath,
    pub previous: AdmissionValuePath,
}

// clone-accepted: state declarations reuse located entrypoint boilerplate but own cross-visit source and shape rules unlike ordinary invocation arguments.
impl StateDeclaration {
    /// Parse a state slot declaration; membership and value refinement are
    /// checked against the completed graph.
    ///
    /// # Errors
    ///
    /// Refuses non-JSON shapes, malformed sources, and state or iteration
    /// references as either source.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let (kind, shape) = parse_kind_shape(&mut reader)?;
        let initial_entry = reader.required(state::INITIAL)?;
        let initial = state_source(&initial_entry)?;
        if !matches!(
            &initial.source,
            AdmissionValueSource::Invocation(_)
                | AdmissionValueSource::ProjectCapture
                | AdmissionValueSource::Slot(_)
        ) {
            return Err(invalid_state_source(
                &initial_entry,
                "initial must name an invocation, project capture, or producer slot",
            ));
        }
        if matches!(&initial.source, AdmissionValueSource::Slot(slot) if matches!(slot.producer.as_str(), "project" | "invocation" | "expansion"))
        {
            return Err(invalid_state_source(
                &initial_entry,
                "initial must name a declared producer slot",
            ));
        }
        let previous_entry = reader.required(state::PREVIOUS)?;
        let previous = state_source(&previous_entry)?;
        if !matches!(&previous.source, AdmissionValueSource::Slot(slot) if !matches!(slot.producer.as_str(), "project" | "invocation" | "expansion"))
        {
            return Err(invalid_state_source(
                &previous_entry,
                "previous must name a member's resolved slot",
            ));
        }
        reader.finish()?;
        Ok(Self {
            kind,
            shape,
            initial,
            previous,
        })
    }
}

fn state_source(entry: &ValueReader<'_>) -> Result<AdmissionValuePath> {
    AdmissionValuePath::parse(entry.string()?)
        .map_err(|error| invalid_state_source(entry, &error.to_string()))
}

fn invalid_state_source(entry: &ValueReader<'_>, message: &str) -> DefinitionError {
    entry.error(DefinitionErrorKind::InvalidRecurrenceAnnotation(
        message.to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Value {
        toml::Value::Table(toml::from_str(text).unwrap())
    }

    #[test]
    fn visit_budget_names_only_an_invocation_value() {
        let parsed = MaxVisitsDeclaration::from_authored(
            &table("from = 'invocation.rounds'"),
            "ritual.summon.review.max_visits",
        )
        .unwrap();
        assert_eq!(parsed.argument.as_str(), "rounds");
        for from in ["visit.number", "review.count", "invocation.rounds.extra"] {
            let error = MaxVisitsDeclaration::from_authored(
                &table(&format!("from = '{from}'")),
                "ritual.summon.review.max_visits",
            )
            .unwrap_err();
            assert_eq!(error.location(), "ritual.summon.review.max_visits.from");
        }
    }
}
