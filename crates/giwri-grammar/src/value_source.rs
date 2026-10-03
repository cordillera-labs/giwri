//! One shared source grammar for immutable input, carry, and routing values.
//!
//! This is preparatory for the 0.5.1 authored cutover. It deliberately does
//! not alter the meaning of a 0.5.0 `from` field while that remains the only
//! accepted document version.

use crate::{Name, SlotRef, SlotRefError};
use std::fmt;

/// A typed semantic source named by a two-component authored reference.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueSource {
    /// The immutable effective value of one declared invocation argument.
    Invocation(Name),
    /// A value scoped to one bounded cycle visit.
    Visit(VisitValue),
    /// The successful immutable output of one producer slot.
    Resolution(SlotRef),
}

/// A cycle-scoped value, including the engine-owned visit counters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VisitValue {
    Carry(Name),
    Number,
    MaxVisits,
}

/// A malformed source spelling. Semantic availability is checked later by
/// graph validation against declarations and visit scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueSourceError {
    Malformed(SlotRefError),
}

impl fmt::Display for ValueSourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ValueSourceError {}

impl ValueSource {
    /// Parse a two-component source without guessing what an unrecognized
    /// producer means. The first component is a reserved namespace only when
    /// it is exactly `invocation` or `visit`.
    ///
    /// # Errors
    ///
    /// Refuses missing or extra components and noncanonical names.
    pub fn parse(text: &str) -> Result<Self, ValueSourceError> {
        let reference = SlotRef::parse(text).map_err(ValueSourceError::Malformed)?;
        Ok(match reference.producer.as_str() {
            "invocation" => Self::Invocation(reference.slot),
            "visit" => Self::Visit(match reference.slot.as_str() {
                "number" => VisitValue::Number,
                "max_visits" => VisitValue::MaxVisits,
                _ => VisitValue::Carry(reference.slot),
            }),
            _ => Self::Resolution(reference),
        })
    }
}

impl fmt::Display for ValueSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invocation(name) => write!(f, "invocation.{name}"),
            Self::Visit(VisitValue::Carry(name)) => write!(f, "visit.{name}"),
            Self::Visit(VisitValue::Number) => f.write_str("visit.number"),
            Self::Visit(VisitValue::MaxVisits) => f.write_str("visit.max_visits"),
            Self::Resolution(reference) => reference.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_source_namespaces_are_disjoint_and_canonical() {
        let cases = [
            (
                "invocation.tier",
                ValueSource::Invocation(Name::new("tier").unwrap()),
            ),
            (
                "visit.plan",
                ValueSource::Visit(VisitValue::Carry(Name::new("plan").unwrap())),
            ),
            ("visit.number", ValueSource::Visit(VisitValue::Number)),
            (
                "visit.max_visits",
                ValueSource::Visit(VisitValue::MaxVisits),
            ),
            (
                "review.notes",
                ValueSource::Resolution(SlotRef::parse("review.notes").unwrap()),
            ),
            (
                "project.capture",
                ValueSource::Resolution(SlotRef::parse("project.capture").unwrap()),
            ),
        ];
        for (text, expected) in cases {
            let parsed = ValueSource::parse(text).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.to_string(), text);
        }
    }

    #[test]
    fn malformed_or_deep_source_paths_are_refused() {
        for text in [
            "tier",
            "invocation.",
            "visit.plan.path",
            "review.notes.field",
            "a b.slot",
        ] {
            assert!(ValueSource::parse(text).is_err(), "{text}");
        }
    }
}
