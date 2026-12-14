//! Sources and projections in the consumer-admission reference grammar.

use crate::{Name, SlotRef};
use std::fmt;

/// A source before JSON-field projections.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AdmissionValueSource {
    Invocation(Name),
    ProjectCapture,
    ExpansionItem,
    Slot(SlotRef),
    Disposition(Name),
    State { entry: Name, slot: Name },
    Iteration { entry: Name, field: IterationField },
}

/// The two engine-produced values associated with a loop visit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IterationField {
    Number,
    MaxVisits,
}

/// An immutable source and any JSON fields selected from it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdmissionValuePath {
    pub source: AdmissionValueSource,
    pub fields: Vec<Name>,
}

/// A reference that cannot be expressed by the authored grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionValuePathError(String);

impl fmt::Display for AdmissionValuePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for AdmissionValuePathError {}

impl AdmissionValuePath {
    /// Parse a source and any JSON-field projection without resolving names.
    ///
    /// # Errors
    ///
    /// Refuses malformed names, unsupported iteration fields, or reserved
    /// sources whose only value is not named.
    pub fn parse(text: &str) -> Result<Self, AdmissionValuePathError> {
        let parts = text
            .split('.')
            .map(Name::new)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| AdmissionValuePathError(error.to_string()))?;
        if parts.len() < 2 {
            return Err(AdmissionValuePathError(
                "reference requires a source and value".to_owned(),
            ));
        }
        let first = &parts[0];
        let second = &parts[1];
        let mut consumed = 2;
        let source = match (first.as_str(), second.as_str(), parts.get(2)) {
            ("invocation", _, _) => AdmissionValueSource::Invocation(second.clone()),
            ("project", "capture", _) => {
                if parts.len() != 2 {
                    return Err(AdmissionValuePathError(
                        "project.capture has no fields".to_owned(),
                    ));
                }
                AdmissionValueSource::ProjectCapture
            }
            ("expansion", "item", _) => AdmissionValueSource::ExpansionItem,
            ("expansion", _, _) => {
                return Err(AdmissionValuePathError(
                    "expansion exposes only item".to_owned(),
                ));
            }
            ("project", _, _) => AdmissionValueSource::Slot(SlotRef {
                producer: first.clone(),
                slot: second.clone(),
            }),
            (_, "state", Some(slot)) => {
                consumed = 3;
                AdmissionValueSource::State {
                    entry: first.clone(),
                    slot: slot.clone(),
                }
            }
            (_, "iteration", Some(field)) => {
                consumed = 3;
                let field = match field.as_str() {
                    "number" => IterationField::Number,
                    "max_visits" => IterationField::MaxVisits,
                    _ => {
                        return Err(AdmissionValuePathError(
                            "iteration field must be number or max_visits".to_owned(),
                        ));
                    }
                };
                AdmissionValueSource::Iteration {
                    entry: first.clone(),
                    field,
                }
            }
            (_, "disposition", _) => AdmissionValueSource::Disposition(first.clone()),
            _ => AdmissionValueSource::Slot(SlotRef {
                producer: first.clone(),
                slot: second.clone(),
            }),
        };
        Ok(Self {
            source,
            fields: parts[consumed..].to_vec(),
        })
    }
}

impl fmt::Display for AdmissionValuePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.source {
            AdmissionValueSource::Invocation(name) => write!(f, "invocation.{name}")?,
            AdmissionValueSource::ProjectCapture => f.write_str("project.capture")?,
            AdmissionValueSource::ExpansionItem => f.write_str("expansion.item")?,
            AdmissionValueSource::Slot(slot) => write!(f, "{slot}")?,
            AdmissionValueSource::Disposition(name) => write!(f, "{name}.disposition")?,
            AdmissionValueSource::State { entry, slot } => write!(f, "{entry}.state.{slot}")?,
            AdmissionValueSource::Iteration { entry, field } => {
                let field = match field {
                    IterationField::Number => "number",
                    IterationField::MaxVisits => "max_visits",
                };
                write!(f, "{entry}.iteration.{field}")?;
            }
        }
        for field in &self.fields {
            write!(f, ".{field}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::AdmissionValuePath;

    #[test]
    fn a_path_without_a_source_and_value_has_a_stable_diagnostic() {
        let error = AdmissionValuePath::parse("review").expect_err("a source needs a value");
        assert_eq!(error.to_string(), "reference requires a source and value");
    }
}
