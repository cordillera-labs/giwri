//! Read-only project-resolution and tracked-Ritual facts for startup instruments.
//!
//! This module does not define project or Ritual discovery semantics. Project
//! resolution calls `giwri_cli::resolve_project`, the same library operation
//! used by the CLI. The Ritual catalog reads the resolved project's canonical
//! `giwri.toml` grammar and exposes only authored `[ritual.<alias>]` bindings;
//! it does not scan the filesystem or infer Rituals from filenames. These
//! commands are intentionally read-only and provisional until the GUI protocol
//! is designed.

use giwri_definition::grammar::documents::PROJECT_MANIFEST;
use serde::Serialize;

/// Current implicit project-resolution state as observed by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectResolutionProbe {
    pub resolved: bool,
    pub root: Option<String>,
    pub location: Option<String>,
    pub message: Option<String>,
}

/// One project-authored tracked Ritual alias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualCatalogEntry {
    pub alias: String,
    pub path: String,
}

/// Read-only projection of the resolved project's authored Ritual bindings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualCatalogProbe {
    pub available: bool,
    pub project_name: Option<String>,
    pub rituals: Vec<RitualCatalogEntry>,
    pub location: Option<String>,
    pub message: Option<String>,
}

/// Resolve from the desktop process working directory using canonical GIWRI
/// project-resolution semantics.
#[must_use]
pub fn project_resolution_facts() -> ProjectResolutionProbe {
    match giwri_cli::resolve_project(None) {
        Ok(root) => ProjectResolutionProbe {
            resolved: true,
            root: Some(root.display().to_string()),
            location: None,
            message: None,
        },
        Err(error) => ProjectResolutionProbe {
            resolved: false,
            root: None,
            location: Some(error.location().to_owned()),
            message: Some(error.to_string()),
        },
    }
}

/// Read the tracked Ritual aliases declared by the implicitly resolved project.
///
/// This is deliberately a manifest projection, not filesystem discovery: a
/// file becomes selectable here only when `giwri.toml` names it under
/// `[ritual.<alias>]`.
#[must_use]
pub fn ritual_catalog_facts() -> RitualCatalogProbe {
    let root = match giwri_cli::resolve_project(None) {
        Ok(root) => root,
        Err(error) => {
            return RitualCatalogProbe {
                available: false,
                project_name: None,
                rituals: Vec::new(),
                location: Some(error.location().to_owned()),
                message: Some(error.to_string()),
            };
        }
    };

    let manifest = root.join(PROJECT_MANIFEST);
    match giwri_cli::load_project(&manifest) {
        Ok(project) => RitualCatalogProbe {
            available: true,
            project_name: Some(project.project.name),
            rituals: project
                .rituals
                .into_iter()
                .map(|(alias, binding)| RitualCatalogEntry {
                    alias,
                    path: binding.path.as_str().to_owned(),
                })
                .collect(),
            location: None,
            message: None,
        },
        Err(error) => RitualCatalogProbe {
            available: false,
            project_name: None,
            rituals: Vec::new(),
            location: Some(error.location().to_owned()),
            message: Some(error.to_string()),
        },
    }
}

#[tauri::command]
pub(crate) fn project_resolution_probe() -> ProjectResolutionProbe {
    project_resolution_facts()
}

#[tauri::command]
pub(crate) fn ritual_catalog_probe() -> RitualCatalogProbe {
    ritual_catalog_facts()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_resolution_shape_is_stable_for_the_frontend_probe() {
        let value = serde_json::to_value(ProjectResolutionProbe {
            resolved: false,
            root: None,
            location: Some(".".to_owned()),
            message: Some("no enclosing project".to_owned()),
        })
        .expect("the probe is plain serializable data");
        let object = value.as_object().expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["location", "message", "resolved", "root"]);
    }

    #[test]
    fn ritual_catalog_shape_is_stable_for_the_frontend_probe() {
        let value = serde_json::to_value(RitualCatalogProbe {
            available: true,
            project_name: Some("fixture".to_owned()),
            rituals: vec![RitualCatalogEntry {
                alias: "build".to_owned(),
                path: "ritual.toml".to_owned(),
            }],
            location: None,
            message: None,
        })
        .expect("the probe is plain serializable data");
        let object = value.as_object().expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["available", "location", "message", "project_name", "rituals"]
        );
    }
}
