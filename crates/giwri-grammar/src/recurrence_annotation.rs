//! Local syntax of a bounded cycle entry, before control-graph analysis.
//!
//! The graph layer proves that one annotated Summon is the unique cycle
//! entry and that its carry's `next` source is on the inferred back-edge path.
//! Parsing makes no assertion about those cross-node facts.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::json_shape::JsonShape;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::{carry, max_visits};
use crate::{AdmissionValuePath, AdmissionValueSource, Name, SlotKind, SlotRef, ValueSource};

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
    // clone-accepted: The visit-budget entrypoint validates a different authored table from carry while preserving the same located parser API.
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

/// One immutable value carried from the first ingress and then from the
/// previous visit's back-edge path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarryDeclaration {
    pub kind: SlotKind,
    pub shape: Option<JsonShape>,
    pub first: ValueSource,
    /// A producer output is required here by construction; invocation and
    /// visit-scoped values cannot represent the previous visit's back edge.
    pub next: SlotRef,
}

impl CarryDeclaration {
    /// Parse one `carry.<name>` table. Cross-node kind/refinement and path
    /// validity are proved when the complete graph is available.
    ///
    /// # Errors
    ///
    /// Refuses unknown keys/kinds, a shape on a non-JSON carry, malformed
    /// sources, or a `next` source that is not a resolved producer slot.
    // clone-accepted: Each carry declaration has its own located parser adapter; its source and shape checks cannot be inferred from the visit-budget adapter.
    pub fn from_authored(
        value: &toml::Value,
        location: &str,
    ) -> std::result::Result<Self, DefinitionError> {
        Self::parse(&ValueReader::new(location, value))
    }

    // clone-accepted: Carry's parsed fields and closure checks intentionally mirror other typed declarations but enforce back-edge-only next provenance.
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let (kind, shape) = parse_kind_shape(&mut reader)?;
        let first = reader.required(carry::FIRST)?.value_source()?;
        let next_entry = reader.required(carry::NEXT)?;
        let next = next_entry.value_source()?;
        reader.finish()?;
        let ValueSource::Resolution(next) = next else {
            return Err(
                next_entry.error(DefinitionErrorKind::InvalidRecurrenceAnnotation(
                    "carry.next must name a resolved producer slot on the back-edge path"
                        .to_owned(),
                )),
            );
        };
        Ok(Self {
            kind,
            shape,
            first,
            next,
        })
    }
}

fn parse_kind_shape(
    reader: &mut crate::reader::TableReader<'_>,
) -> Result<(SlotKind, Option<JsonShape>)> {
    let kind_entry = reader.required(carry::KIND)?;
    let kind_text = kind_entry.string()?;
    let kind = SlotKind::of_keyword(kind_text).ok_or_else(|| {
        kind_entry.error(DefinitionErrorKind::UnknownValue {
            value: kind_text.to_owned(),
            expected: "\"file\", \"tree\", \"collection\", \"json\"",
        })
    })?;
    let shape = match reader.optional(carry::SHAPE) {
        Some(entry) if kind == SlotKind::Json => Some(JsonShape::parse(&entry)?),
        Some(entry) => return Err(entry.error(DefinitionErrorKind::ShapeOnNonJsonSlot)),
        None => None,
    };
    Ok((kind, shape))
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

    #[test]
    fn carry_keeps_its_two_exact_sources_and_json_constraint() {
        let parsed = CarryDeclaration::from_authored(
            &table("kind = 'json'\nshape = { type = 'boolean' }\nfirst = 'invocation.start'\nnext = 'fold.choice'"),
            "ritual.summon.review.carry.choice",
        )
        .unwrap();
        assert_eq!(parsed.kind, SlotKind::Json);
        assert_eq!(parsed.first.to_string(), "invocation.start");
        assert_eq!(parsed.next.to_string(), "fold.choice");
        assert_eq!(parsed.shape, Some(JsonShape::Boolean));
    }

    #[test]
    fn carry_refuses_non_output_next_and_shape_on_tree() {
        for text in [
            "kind = 'opaque'\nfirst = 'project.capture'\nnext = 'fold.plan'",
            "kind = 'tree'\nfirst = 'project.capture'\nnext = 'visit.plan'",
            "kind = 'tree'\nshape = { type = 'boolean' }\nfirst = 'project.capture'\nnext = 'fold.plan'",
            "kind = 'json'\nfirst = 'project.capture'\nnext = 'invocation.plan'",
        ] {
            assert!(CarryDeclaration::from_authored(&table(text), "carry.plan").is_err());
        }
    }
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
        let initial_entry = reader.required("initial")?;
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
        let previous_entry = reader.required("previous")?;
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
