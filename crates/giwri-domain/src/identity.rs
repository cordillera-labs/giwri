//! Authored and declared identifiers.
//!
//! These identify structure declared by workflow authors or configuration —
//! not independently created durable historical facts, which use `UUIDv7`
//! observation identities, and not canonical immutable values, which use
//! content-derived digests.
//!
//! [`ProjectId`] is the one declared identifier that is nonetheless a minted
//! `UUIDv7`, and it is here rather than beside the observation identities
//! because of where it comes from: it is *declared* in `giwri.toml` and travels
//! with the project directory, exactly as the authored names above it do. What
//! it names, though, is an entity rather than authored structure, and every
//! candidate derivation for it is either machine-specific — which is what the
//! project-root token exists to keep out of history — or changes when the
//! project changes, which would identify a state rather than the thing. So it
//! is minted, and it answers to the same canonical `UUIDv7` check every durable
//! identity in this crate answers to.

use crate::ObservationIdError;
use crate::observation::{parse_observation_uuid, validate_observation_uuid};
use serde::{Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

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

        deserialize_from_string!($name);
    };
}

define_id!(GraphDefinitionId);
define_id!(ExpansionSiteId);
define_id!(StorageObjectId);
define_id!(PrincipalId);

/// Error returned when a value is not a valid project identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectIdError {
    MalformedUuid,
    NotVersion7,
}

impl fmt::Display for ProjectIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedUuid => f.write_str("project identity must be a valid UUID"),
            Self::NotVersion7 => f.write_str("project identity must be a version 7 UUID"),
        }
    }
}

impl std::error::Error for ProjectIdError {}

impl From<ObservationIdError> for ProjectIdError {
    fn from(value: ObservationIdError) -> Self {
        match value {
            ObservationIdError::MalformedUuid => Self::MalformedUuid,
            ObservationIdError::NotVersion7 => Self::NotVersion7,
        }
    }
}

/// The durable identity of one project, declared in its `giwri.toml`.
///
/// It is a **claim**, in the same sense the project root is a claim: an
/// assertion by whoever holds the project, honoured because they are entitled
/// to make it. That is fine for attribution and is never a basis for
/// authorization — see `docs/history-identity-vocabulary.md`.
///
/// It is spelled bare, as every other identity in this crate is except
/// [`crate::RecordId`], which prefixes a record *family* keyword because it
/// names one. A project is not a record family.
///
/// A copy of a project preserves it; a fork mints a new one and records what it
/// derived from. Two replicas of one project therefore carry one identity, and
/// that duplication is not an integrity failure: same-identity/different-body
/// is scoped to *record* identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectId(Uuid);

impl ProjectId {
    /// Mints the identity of a newly established project. Two mints are two
    /// projects, always.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    /// Adopts the exact identity a copied project declares.
    ///
    /// # Errors
    ///
    /// Returns [`ProjectIdError::NotVersion7`] when `value` is not a version 7
    /// UUID.
    pub fn from_uuid(value: Uuid) -> Result<Self, ProjectIdError> {
        validate_observation_uuid(value)
            .map(Self)
            .map_err(ProjectIdError::from)
    }

    #[must_use]
    pub const fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for ProjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for ProjectId {
    type Err = ProjectIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        parse_observation_uuid(value)
            .map(Self)
            .map_err(ProjectIdError::from)
    }
}

impl Serialize for ProjectId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(&self.0)
    }
}

deserialize_from_string!(ProjectId);

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! check_declared_id_surface {
        ($id:ty, $wire:literal) => {{
            let value = <$id>::new($wire).unwrap();
            assert_eq!(value.as_str(), $wire);
            assert_eq!(value.to_string(), $wire);
            assert_eq!($wire.parse::<$id>().unwrap(), value);
            let encoded = serde_json::to_string(&value).unwrap();
            assert_eq!(encoded, format!("\"{}\"", $wire));
            assert_eq!(serde_json::from_str::<$id>(&encoded).unwrap(), value);

            for invalid in ["", " padded", "padded ", "line\nbreak"] {
                assert!(<$id>::new(invalid).is_err(), "{invalid:?}");
                assert!(invalid.parse::<$id>().is_err(), "{invalid:?}");
            }
            assert!(serde_json::from_str::<$id>("42").is_err());
        }};
    }

    #[test]
    fn every_declared_identifier_uses_the_same_validated_string_surface() {
        check_declared_id_surface!(GraphDefinitionId, "graph.example");
        check_declared_id_surface!(ExpansionSiteId, "expansion.example");
        check_declared_id_surface!(StorageObjectId, "object.example");
        check_declared_id_surface!(PrincipalId, "principal.example");
    }

    /// A project's durable identity is minted, is a `UUIDv7`, and is spelled
    /// exactly the way its siblings are spelled: bare. Nothing in this crate
    /// prefixes a bare identity with a namespace keyword — only [`crate::RecordId`]
    /// does, because it names a record *family* as well as a fact, and a project
    /// is not a record family.
    #[test]
    fn a_project_identity_is_a_minted_uuidv7_spelled_bare() {
        let id = ProjectId::generate();

        assert_eq!(id.as_uuid().get_version_num(), 7);
        assert_ne!(
            ProjectId::generate(),
            ProjectId::generate(),
            "two mints are two projects"
        );
        assert_eq!(id.to_string(), id.as_uuid().to_string());
        assert!(
            !id.to_string().contains(':'),
            "a project identity carries no namespace prefix: {id}"
        );

        assert_eq!(id.to_string().parse::<ProjectId>().unwrap(), id);
        assert_eq!(ProjectId::from_uuid(id.as_uuid()).unwrap(), id);
        assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{id}\""));
        assert_eq!(
            serde_json::from_str::<ProjectId>(&format!("\"{id}\"")).unwrap(),
            id
        );
    }

    /// A project identity is parsed by the same check every durable identity in
    /// this crate answers to, so a version 4 UUID copied out of some other tool
    /// is refused rather than adopted.
    #[test]
    fn a_project_identity_refuses_what_is_not_a_version_7_uuid() {
        assert_eq!(
            "not-a-uuid".parse::<ProjectId>(),
            Err(ProjectIdError::MalformedUuid)
        );

        let v4: uuid::Uuid = "16fd2706-8baf-433b-82eb-8c7fada847da".parse().unwrap();
        assert_eq!(
            v4.to_string().parse::<ProjectId>(),
            Err(ProjectIdError::NotVersion7)
        );
        assert_eq!(ProjectId::from_uuid(v4), Err(ProjectIdError::NotVersion7));

        assert_eq!(
            ProjectIdError::MalformedUuid.to_string(),
            "project identity must be a valid UUID"
        );
        assert_eq!(
            ProjectIdError::NotVersion7.to_string(),
            "project identity must be a version 7 UUID"
        );
        let as_error: &dyn std::error::Error = &ProjectIdError::NotVersion7;
        assert_ne!(as_error.to_string(), "");
        assert!(format!("{:?}", ProjectIdError::MalformedUuid).contains("MalformedUuid"));

        assert!(serde_json::from_str::<ProjectId>("\"nope\"").is_err());
        assert!(serde_json::from_str::<ProjectId>("42").is_err());
        assert!(serde_json::from_str::<ProjectId>("null").is_err());
    }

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
