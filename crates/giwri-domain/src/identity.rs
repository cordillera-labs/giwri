//! Authored and declared identifiers.
//!
//! These identify structure declared by workflow authors or configuration —
//! not independently created durable historical facts, which use `UUIDv7`
//! observation identities, and not canonical immutable values, which use
//! content-derived digests.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::str::FromStr;

/// Error returned when an identifier is not canonical enough to persist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdError {
    Empty,
    SurroundingWhitespace,
    ControlCharacter,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("identifier must not be empty"),
            Self::SurroundingWhitespace => {
                f.write_str("identifier must not contain surrounding whitespace")
            }
            Self::ControlCharacter => f.write_str("identifier must not contain control characters"),
        }
    }
}

impl std::error::Error for IdError {}

fn validate_id(value: &str) -> Result<(), IdError> {
    if value.is_empty() {
        return Err(IdError::Empty);
    }
    if value.trim() != value {
        return Err(IdError::SurroundingWhitespace);
    }
    if value.chars().any(char::is_control) {
        return Err(IdError::ControlCharacter);
    }
    Ok(())
}

macro_rules! define_id {
    ($name:ident) => {
        #[doc = concat!("Stable GIWRI identifier in the `", stringify!($name), "` namespace.")]
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// Creates an identifier after validating its canonical form.
            ///
            /// # Errors
            ///
            /// Returns [`IdError`] when `value` is empty, has surrounding
            /// whitespace, or contains a control character.
            pub fn new(value: impl Into<String>) -> Result<Self, IdError> {
                let value = value.into();
                validate_id(&value)?;
                Ok(Self(value))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::new(value)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::new(value).map_err(D::Error::custom)
            }
        }
    };
}

define_id!(GraphDefinitionId);
define_id!(ExpansionSiteId);
define_id!(StorageObjectId);
define_id!(PrincipalId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_errors_are_precise() {
        assert_eq!(GraphDefinitionId::new(""), Err(IdError::Empty));
        assert_eq!(
            GraphDefinitionId::new(" x"),
            Err(IdError::SurroundingWhitespace)
        );
        assert_eq!(
            GraphDefinitionId::new("x\n"),
            Err(IdError::SurroundingWhitespace)
        );
        assert_eq!(
            GraphDefinitionId::new("x\u{0000}y"),
            Err(IdError::ControlCharacter)
        );

        assert_eq!(IdError::Empty.to_string(), "identifier must not be empty");
        assert_eq!(
            IdError::SurroundingWhitespace.to_string(),
            "identifier must not contain surrounding whitespace"
        );
        assert_eq!(
            IdError::ControlCharacter.to_string(),
            "identifier must not contain control characters"
        );
    }

    #[test]
    fn typed_ids_reserve_distinct_namespaces_and_serialize_transparently() {
        let graph_definition = GraphDefinitionId::new("graph-def").unwrap();
        let expansion_site = ExpansionSiteId::new("fan-out-candidates").unwrap();
        let storage = StorageObjectId::new("object-1").unwrap();

        assert_eq!(graph_definition.as_str(), "graph-def");
        assert_eq!(expansion_site.as_str(), "fan-out-candidates");
        assert_eq!(storage.as_str(), "object-1");

        assert_eq!(graph_definition.to_string(), "graph-def");
        assert_eq!(expansion_site.to_string(), "fan-out-candidates");
        assert_eq!(storage.to_string(), "object-1");

        assert_eq!(
            GraphDefinitionId::from_str("parsed-def").unwrap().as_str(),
            "parsed-def"
        );
        assert_eq!(
            ExpansionSiteId::from_str("parsed-site").unwrap().as_str(),
            "parsed-site"
        );
        assert_eq!(
            StorageObjectId::from_str("parsed-object").unwrap().as_str(),
            "parsed-object"
        );

        assert_eq!(
            serde_json::to_string(&graph_definition).unwrap(),
            "\"graph-def\""
        );
        assert_eq!(
            serde_json::from_str::<GraphDefinitionId>("\"graph-def\"").unwrap(),
            graph_definition
        );
    }

    #[test]
    fn deserialization_rejects_noncanonical_ids() {
        assert!(serde_json::from_str::<GraphDefinitionId>("42").is_err());
        assert_eq!(
            serde_json::from_str::<GraphDefinitionId>("\"graph-def\"")
                .unwrap()
                .as_str(),
            "graph-def"
        );

        let empty = serde_json::from_str::<ExpansionSiteId>("\"\"").unwrap_err();
        assert!(empty.to_string().contains("identifier must not be empty"));

        let whitespace = serde_json::from_str::<StorageObjectId>("\" object\"").unwrap_err();
        assert!(
            whitespace
                .to_string()
                .contains("identifier must not contain surrounding whitespace")
        );

        let control = serde_json::from_str::<ExpansionSiteId>(r#""bad\u0000id""#).unwrap_err();
        assert!(
            control
                .to_string()
                .contains("identifier must not contain control characters")
        );
    }
}
