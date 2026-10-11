//! What authority may enter a workflow's delegable envelope, and what the
//! engine keeps for itself.
//!
//! [`EnginePrivateRoot`] is the authority model's view of the engine's own
//! state directory. It does not spell that directory's name: the name is
//! `crate::reserved::ENGINE_STATE_DIRECTORY`, which is also what
//! `ENGINE_RESERVED_CAPTURE_SEGMENTS` is built from and what the authored
//! surface re-exports through `giwri_grammar::vocabulary::reserved`, so the
//! reserved grammar has one home for every reader of it.

use crate::{BindingError, LogicalPath};
use serde::{Deserialize, Serialize};

/// Whether authority can enter a workflow activation's delegable envelope.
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

/// Engine-owned authority namespaces that workflows may never acquire.
///
/// These are semantic authority classes, not public filesystem locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservedNamespace {
    Cas,
    Admin,
    Provenance,
    DefinitionHistory,
    Retention,
    Reclamation,
}

/// A target that a workflow definition might attempt to bind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorityTarget {
    ProjectPath(LogicalPath),
    Reserved(ReservedNamespace),
}

impl AuthorityTarget {
    /// The class the engine assigns this target.
    ///
    /// A project path is classified by [`EnginePrivateRoot::classifies`] —
    /// the one classifier the reserved location has — so a path beneath the
    /// engine-private root is engine-reserved here exactly as it is there.
    #[must_use]
    pub fn class(&self) -> AuthorityClass {
        match self {
            Self::ProjectPath(path) => EnginePrivateRoot::giwri_state().classifies(path),
            Self::Reserved(_) => AuthorityClass::EngineReserved,
        }
    }
}

/// A validated workflow-visible binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowBinding {
    path: LogicalPath,
}

impl WorkflowBinding {
    /// Creates a workflow-visible binding for a delegable authority target.
    ///
    /// # Errors
    ///
    /// Returns [`BindingError::EngineReserved`] when `target` identifies an
    /// engine-reserved authority namespace, and
    /// [`BindingError::EngineReservedPath`] when it names a path beneath the
    /// engine-private root.
    pub fn new(target: AuthorityTarget) -> Result<Self, BindingError> {
        let class = target.class();
        match target {
            AuthorityTarget::ProjectPath(path) if class.is_delegable() => Ok(Self { path }),
            AuthorityTarget::ProjectPath(path) => Err(BindingError::EngineReservedPath(path)),
            AuthorityTarget::Reserved(namespace) => Err(BindingError::EngineReserved(namespace)),
        }
    }

    #[must_use]
    pub fn path(&self) -> &LogicalPath {
        &self.path
    }
}

/// Engine-owned path root that is structurally unavailable to workflows.
///
/// This protects implementation state even though reserved authority is modeled
/// independently from any particular on-disk layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnginePrivateRoot(LogicalPath);

impl EnginePrivateRoot {
    #[must_use]
    pub fn giwri_state() -> Self {
        Self(LogicalPath::from_canonical_static(
            crate::reserved::ENGINE_STATE_DIRECTORY,
        ))
    }

    /// The project-relative location this root occupies.
    ///
    /// Engine components that must place durable state beneath the root read it
    /// from here rather than repeating the literal directory name, so the
    /// reserved location has exactly one definition.
    #[must_use]
    pub fn location(&self) -> &LogicalPath {
        &self.0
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
    fn authority_classes_are_explicit_and_serializable() {
        use std::hint::black_box;

        assert!(black_box(AuthorityClass::Delegable).is_delegable());
        assert!(!black_box(AuthorityClass::EngineReserved).is_delegable());
        assert_eq!(
            serde_json::to_string(&AuthorityClass::EngineReserved).unwrap(),
            "\"engine_reserved\""
        );
        assert_eq!(
            serde_json::from_str::<AuthorityClass>("\"delegable\"").unwrap(),
            AuthorityClass::Delegable
        );
    }

    #[test]
    fn reserved_namespaces_have_stable_machine_names() {
        let cases = [
            (ReservedNamespace::Cas, "\"cas\""),
            (ReservedNamespace::Admin, "\"admin\""),
            (ReservedNamespace::Provenance, "\"provenance\""),
            (
                ReservedNamespace::DefinitionHistory,
                "\"definition_history\"",
            ),
            (ReservedNamespace::Retention, "\"retention\""),
            (ReservedNamespace::Reclamation, "\"reclamation\""),
        ];
        for (namespace, encoded) in cases {
            assert_eq!(serde_json::to_string(&namespace).unwrap(), encoded);
            assert_eq!(
                serde_json::from_str::<ReservedNamespace>(encoded).unwrap(),
                namespace
            );
            assert_eq!(
                AuthorityTarget::Reserved(namespace).class(),
                AuthorityClass::EngineReserved
            );
        }
    }

    #[test]
    fn workflow_bindings_reject_every_reserved_namespace() {
        for namespace in [
            ReservedNamespace::Cas,
            ReservedNamespace::Admin,
            ReservedNamespace::Provenance,
            ReservedNamespace::DefinitionHistory,
            ReservedNamespace::Retention,
            ReservedNamespace::Reclamation,
        ] {
            assert_eq!(
                WorkflowBinding::new(AuthorityTarget::Reserved(namespace)),
                Err(BindingError::EngineReserved(namespace))
            );
        }

        let path = LogicalPath::new("src/lib.rs").unwrap();
        let target = AuthorityTarget::ProjectPath(path.clone());
        assert_eq!(target.class(), AuthorityClass::Delegable);
        let binding = WorkflowBinding::new(target).unwrap();
        assert_eq!(std::hint::black_box(&binding).path(), &path);
    }

    #[test]
    fn workflow_bindings_refuse_engine_reserved_paths() {
        for reserved in [".giwri", ".giwri/store/blob"] {
            let path = LogicalPath::new(reserved).unwrap();
            let target = AuthorityTarget::ProjectPath(path.clone());
            assert_eq!(target.class(), AuthorityClass::EngineReserved);
            assert_eq!(
                WorkflowBinding::new(target),
                Err(BindingError::EngineReservedPath(path))
            );
        }

        for delegable in [".giwri-old/store", "src/lib.rs"] {
            let path = LogicalPath::new(delegable).unwrap();
            let target = AuthorityTarget::ProjectPath(path.clone());
            assert_eq!(target.class(), AuthorityClass::Delegable);
            let binding = WorkflowBinding::new(target).unwrap();
            assert_eq!(std::hint::black_box(&binding).path(), &path);
        }
    }

    #[test]
    fn authority_target_class_agrees_with_the_engine_private_root() {
        let root = EnginePrivateRoot::giwri_state();
        for candidate in [
            ".giwri",
            ".giwri/store/blob",
            ".giwri-old/store",
            "src/lib.rs",
        ] {
            let path = LogicalPath::new(candidate).unwrap();
            assert_eq!(
                AuthorityTarget::ProjectPath(path.clone()).class(),
                root.classifies(&path),
                "two classifiers over one path would be two authorities: {candidate}"
            );
        }
    }

    #[test]
    fn engine_private_paths_are_not_delegable() {
        let root = EnginePrivateRoot::giwri_state();
        let store = LogicalPath::new(".giwri/store/blob").unwrap();
        let root_itself = LogicalPath::new(".giwri").unwrap();
        let lookalike = LogicalPath::new(".giwri-old/store").unwrap();
        let project = LogicalPath::new("src/lib.rs").unwrap();

        assert_eq!(
            root.location().as_str(),
            ".giwri",
            "durable engine state is placed beneath exactly one reserved location"
        );
        assert_eq!(root.classifies(&store), AuthorityClass::EngineReserved);
        assert_eq!(
            root.classifies(&root_itself),
            AuthorityClass::EngineReserved
        );
        assert_eq!(root.classifies(&lookalike), AuthorityClass::Delegable);
        assert_eq!(root.classifies(&project), AuthorityClass::Delegable);
    }
}
