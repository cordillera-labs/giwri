//! Core identities and invariant types for GIWRI.

use serde::{Deserialize, Serialize};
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
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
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
    };
}

define_id!(GraphDefinitionId);
define_id!(GraphInstanceId);
define_id!(ActivationId);
define_id!(GateId);
define_id!(AttentionId);
define_id!(StorageObjectId);

/// Canonical workflow-visible logical path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LogicalPath(String);

/// Error returned when a logical path cannot have one portable identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicalPathError {
    Empty,
    Absolute,
    EmptySegment,
    ParentTraversal,
    Backslash,
    ControlCharacter,
}

impl fmt::Display for LogicalPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("logical path must not be empty"),
            Self::Absolute => f.write_str("logical path must be relative"),
            Self::EmptySegment => f.write_str("logical path must not contain empty segments"),
            Self::ParentTraversal => f.write_str("logical path must not contain '..' traversal"),
            Self::Backslash => f.write_str("logical paths use '/' separators, not backslashes"),
            Self::ControlCharacter => f.write_str("logical path must not contain control characters"),
        }
    }
}

impl std::error::Error for LogicalPathError {}

impl LogicalPath {
    pub fn new(value: impl AsRef<str>) -> Result<Self, LogicalPathError> {
        let value = value.as_ref();
        if value.is_empty() {
            return Err(LogicalPathError::Empty);
        }
        if value.starts_with('/') {
            return Err(LogicalPathError::Absolute);
        }
        if value.contains('\\') {
            return Err(LogicalPathError::Backslash);
        }
        if value.chars().any(char::is_control) {
            return Err(LogicalPathError::ControlCharacter);
        }

        let mut canonical = Vec::new();
        for segment in value.split('/') {
            match segment {
                "" => return Err(LogicalPathError::EmptySegment),
                "." => {}
                ".." => return Err(LogicalPathError::ParentTraversal),
                other => canonical.push(other),
            }
        }
        if canonical.is_empty() {
            return Err(LogicalPathError::Empty);
        }
        Ok(Self(canonical.join("/")))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LogicalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether an authority can enter a workflow activation's delegable envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityClass {
    Delegable,
    EngineReserved,
}

impl AuthorityClass {
    #[must_use]
    pub const fn is_delegable(self) -> bool {
        matches!(self, Self::Delegable)
    }
}

/// Engine-owned path root that is structurally unavailable to workflows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnginePrivateRoot(LogicalPath);

impl EnginePrivateRoot {
    #[must_use]
    pub fn giwri_state() -> Self {
        Self(LogicalPath(".giwri".to_owned()))
    }

    #[must_use]
    pub fn classifies(&self, path: &LogicalPath) -> AuthorityClass {
        let root = self.0.as_str();
        let candidate = path.as_str();
        if candidate == root
            || candidate
                .strip_prefix(root)
                .is_some_and(|suffix| suffix.starts_with('/'))
        {
            AuthorityClass::EngineReserved
        } else {
            AuthorityClass::Delegable
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_errors_are_precise() {
        assert_eq!(GraphDefinitionId::new(""), Err(IdError::Empty));
        assert_eq!(GraphDefinitionId::new(" x"), Err(IdError::SurroundingWhitespace));
        assert_eq!(GraphDefinitionId::new("x\n"), Err(IdError::SurroundingWhitespace));
        assert_eq!(GraphDefinitionId::new("x\u{0000}y"), Err(IdError::ControlCharacter));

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
        let graph_instance = GraphInstanceId::new("graph-run").unwrap();
        let activation = ActivationId::new("activation-1").unwrap();
        let gate = GateId::new("gate-1").unwrap();
        let attention = AttentionId::new("attention-1").unwrap();
        let storage = StorageObjectId::new("object-1").unwrap();

        assert_eq!(graph_definition.as_str(), "graph-def");
        assert_eq!(graph_instance.as_str(), "graph-run");
        assert_eq!(activation.as_str(), "activation-1");
        assert_eq!(gate.as_str(), "gate-1");
        assert_eq!(attention.as_str(), "attention-1");
        assert_eq!(storage.as_str(), "object-1");

        assert_eq!(graph_definition.to_string(), "graph-def");
        assert_eq!(graph_instance.to_string(), "graph-run");
        assert_eq!(activation.to_string(), "activation-1");
        assert_eq!(gate.to_string(), "gate-1");
        assert_eq!(attention.to_string(), "attention-1");
        assert_eq!(storage.to_string(), "object-1");

        assert_eq!(GraphDefinitionId::from_str("parsed-def").unwrap().as_str(), "parsed-def");
        assert_eq!(GraphInstanceId::from_str("parsed-run").unwrap().as_str(), "parsed-run");
        assert_eq!(ActivationId::from_str("parsed-activation").unwrap().as_str(), "parsed-activation");
        assert_eq!(GateId::from_str("parsed-gate").unwrap().as_str(), "parsed-gate");
        assert_eq!(AttentionId::from_str("parsed-attention").unwrap().as_str(), "parsed-attention");
        assert_eq!(StorageObjectId::from_str("parsed-object").unwrap().as_str(), "parsed-object");

        assert_eq!(serde_json::to_string(&graph_definition).unwrap(), "\"graph-def\"");
        assert_eq!(
            serde_json::from_str::<GraphDefinitionId>("\"graph-def\"").unwrap(),
            graph_definition
        );
    }

    #[test]
    fn logical_paths_are_relative_and_canonical() {
        assert_eq!(LogicalPath::new(""), Err(LogicalPathError::Empty));
        assert_eq!(LogicalPath::new("/root"), Err(LogicalPathError::Absolute));
        assert_eq!(LogicalPath::new("a//b"), Err(LogicalPathError::EmptySegment));
        assert_eq!(LogicalPath::new("a/../b"), Err(LogicalPathError::ParentTraversal));
        assert_eq!(LogicalPath::new(r"a\b"), Err(LogicalPathError::Backslash));
        assert_eq!(LogicalPath::new("a\u{0000}b"), Err(LogicalPathError::ControlCharacter));
        assert_eq!(LogicalPath::new("./"), Err(LogicalPathError::EmptySegment));
        assert_eq!(LogicalPath::new("."), Err(LogicalPathError::Empty));

        let path = LogicalPath::new("a/./b").unwrap();
        assert_eq!(path.as_str(), "a/b");
        assert_eq!(path.to_string(), "a/b");

        assert_eq!(LogicalPathError::Empty.to_string(), "logical path must not be empty");
        assert_eq!(LogicalPathError::Absolute.to_string(), "logical path must be relative");
        assert_eq!(
            LogicalPathError::EmptySegment.to_string(),
            "logical path must not contain empty segments"
        );
        assert_eq!(
            LogicalPathError::ParentTraversal.to_string(),
            "logical path must not contain '..' traversal"
        );
        assert_eq!(
            LogicalPathError::Backslash.to_string(),
            "logical paths use '/' separators, not backslashes"
        );
        assert_eq!(
            LogicalPathError::ControlCharacter.to_string(),
            "logical path must not contain control characters"
        );
    }

    #[test]
    fn engine_private_paths_are_not_delegable() {
        let root = EnginePrivateRoot::giwri_state();
        let store = LogicalPath::new(".giwri/store/blob").unwrap();
        let root_itself = LogicalPath::new(".giwri").unwrap();
        let lookalike = LogicalPath::new(".giwri-old/store").unwrap();
        let project = LogicalPath::new("src/lib.rs").unwrap();

        assert_eq!(root.classifies(&store), AuthorityClass::EngineReserved);
        assert_eq!(root.classifies(&root_itself), AuthorityClass::EngineReserved);
        assert_eq!(root.classifies(&lookalike), AuthorityClass::Delegable);
        assert_eq!(root.classifies(&project), AuthorityClass::Delegable);
        assert!(!AuthorityClass::EngineReserved.is_delegable());
        assert!(AuthorityClass::Delegable.is_delegable());
    }
}
