//! Authored construct and slot names, and the dotted producer/slot references
//! that wire dataflow inside one Ritual root document.
//!
//! Summons, expansion sites, and gathers share one producer namespace, so a
//! single name type covers all three plus slot names. Validation is strict
//! rather than normalizing: an author who writes a decomposed name gets a
//! diagnostic instead of a silent rewrite, because normalization here would
//! change the authored text without changing the file.

use std::fmt;
use std::str::FromStr;
use unicode_normalization::is_nfc;

/// Producer name reserved for the pinned Captured project state.
pub const RESERVED_PRODUCER_NAME: &str = "project";

/// The only slot the reserved producer exposes: the instance's pinned
/// Captured project state.
pub const RESERVED_PROJECT_SLOT: &str = "capture";

/// Error returned when an authored name cannot address a construct or slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    Empty,
    ControlCharacter,
    Whitespace,
    DottedSeparator,
    NotNormalized,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("name must not be empty"),
            Self::ControlCharacter => f.write_str("name must not contain control characters"),
            Self::Whitespace => f.write_str("name must not contain whitespace"),
            Self::DottedSeparator => {
                f.write_str("name must not contain '.', which separates producer from slot")
            }
            Self::NotNormalized => f.write_str(
                "name must already be Unicode NFC; GIWRI does not normalize authored text",
            ),
        }
    }
}

impl std::error::Error for NameError {}

/// Definition-local name of a construct or of a slot in a result contract.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(String);

impl Name {
    /// Creates an authored name after validating its canonical form.
    ///
    /// # Errors
    ///
    /// Returns [`NameError`] when `value` is empty, contains control
    /// characters or whitespace, contains the `.` reference separator, or is
    /// not already in Unicode NFC.
    pub fn new(value: impl Into<String>) -> Result<Self, NameError> {
        Self::validated(value.into())
    }

    fn validated(value: String) -> Result<Self, NameError> {
        if value.is_empty() {
            return Err(NameError::Empty);
        }
        if value.chars().any(char::is_control) {
            return Err(NameError::ControlCharacter);
        }
        if value.chars().any(char::is_whitespace) {
            return Err(NameError::Whitespace);
        }
        if value.contains('.') {
            return Err(NameError::DottedSeparator);
        }
        if !is_nfc(&value) {
            return Err(NameError::NotNormalized);
        }
        Ok(Self(value))
    }

    /// The slot name the engine gives a Gather's one output.
    pub(crate) fn population() -> Self {
        Self("population".to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Reports whether this name is the reserved `project` producer, which no
    /// authored construct may claim.
    #[must_use]
    pub fn is_reserved_producer(&self) -> bool {
        self.0 == RESERVED_PRODUCER_NAME
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Name {
    type Err = NameError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

/// Error returned when a `producer.slot` reference cannot be resolved into two
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotRefError {
    MissingSeparator,
    Producer(NameError),
    Slot(NameError),
}

impl fmt::Display for SlotRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSeparator => {
                f.write_str("slot reference must be written as 'producer.slot'")
            }
            Self::Producer(error) => write!(f, "producer of slot reference: {error}"),
            Self::Slot(error) => write!(f, "slot of slot reference: {error}"),
        }
    }
}

impl std::error::Error for SlotRefError {}

/// A definition-local reference to one named semantic output of one producer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotRef {
    pub producer: Name,
    pub slot: Name,
}

impl SlotRef {
    /// Parses a dotted `producer.slot` reference.
    ///
    /// The reserved `project` producer is a legal *reference* target even
    /// though no construct may declare it, so producer names are not screened
    /// for reservation here.
    ///
    /// # Errors
    ///
    /// Returns [`SlotRefError`] when the reference has no `.` separator, or
    /// when either side is not a valid [`Name`].
    pub fn parse(value: &str) -> Result<Self, SlotRefError> {
        let (producer, slot) = value
            .split_once('.')
            .ok_or(SlotRefError::MissingSeparator)?;
        Ok(Self {
            producer: Name::new(producer).map_err(SlotRefError::Producer)?,
            slot: Name::new(slot).map_err(SlotRefError::Slot)?,
        })
    }
}

impl fmt::Display for SlotRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.producer, self.slot)
    }
}

impl FromStr for SlotRef {
    type Err = SlotRefError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_normalization::UnicodeNormalization as _;

    #[test]
    fn names_reject_every_non_canonical_shape() {
        assert_eq!(Name::new(""), Err(NameError::Empty));
        assert_eq!(Name::new("a\u{0000}b"), Err(NameError::ControlCharacter));
        assert_eq!(Name::new("unit tests"), Err(NameError::Whitespace));
        assert_eq!(
            Name::new("build.artifacts"),
            Err(NameError::DottedSeparator)
        );

        let decomposed: String = "café".nfd().collect();
        assert_ne!(
            decomposed, "café",
            "fixture must be decomposed to be a test"
        );
        assert_eq!(Name::new(decomposed), Err(NameError::NotNormalized));
        assert_eq!(Name::new("café").unwrap().as_str(), "café");
        assert_eq!(
            Name::new(String::from("café")).unwrap().as_str(),
            "café",
            "an owned name is validated identically to a borrowed one"
        );
    }

    #[test]
    fn name_error_messages_are_stable() {
        assert_eq!(NameError::Empty.to_string(), "name must not be empty");
        assert_eq!(
            NameError::ControlCharacter.to_string(),
            "name must not contain control characters"
        );
        assert_eq!(
            NameError::Whitespace.to_string(),
            "name must not contain whitespace"
        );
        assert_eq!(
            NameError::DottedSeparator.to_string(),
            "name must not contain '.', which separates producer from slot"
        );
        assert_eq!(
            NameError::NotNormalized.to_string(),
            "name must already be Unicode NFC; GIWRI does not normalize authored text"
        );
    }

    #[test]
    fn names_render_and_recognize_the_reserved_producer() {
        let summon = Name::from_str("unit-tests").unwrap();
        assert_eq!(summon.to_string(), "unit-tests");
        assert!(!summon.is_reserved_producer());
        assert!(
            Name::new(RESERVED_PRODUCER_NAME)
                .unwrap()
                .is_reserved_producer()
        );
    }

    #[test]
    fn slot_references_split_into_two_validated_names() {
        let reference = SlotRef::parse("build.artifacts").unwrap();
        assert_eq!(reference.producer.as_str(), "build");
        assert_eq!(reference.slot.as_str(), "artifacts");
        assert_eq!(reference.to_string(), "build.artifacts");

        let reserved = SlotRef::from_str("project.capture").unwrap();
        assert!(reserved.producer.is_reserved_producer());
    }

    #[test]
    fn slot_reference_errors_name_the_failing_side() {
        assert_eq!(
            SlotRef::parse("artifacts"),
            Err(SlotRefError::MissingSeparator)
        );
        assert_eq!(
            SlotRef::parse(".artifacts"),
            Err(SlotRefError::Producer(NameError::Empty))
        );
        assert_eq!(
            SlotRef::parse("build."),
            Err(SlotRefError::Slot(NameError::Empty))
        );
        assert_eq!(
            SlotRef::parse("build.a.b"),
            Err(SlotRefError::Slot(NameError::DottedSeparator))
        );

        assert_eq!(
            SlotRefError::MissingSeparator.to_string(),
            "slot reference must be written as 'producer.slot'"
        );
        assert_eq!(
            SlotRefError::Producer(NameError::Empty).to_string(),
            "producer of slot reference: name must not be empty"
        );
        assert_eq!(
            SlotRefError::Slot(NameError::Empty).to_string(),
            "slot of slot reference: name must not be empty"
        );
    }
}
