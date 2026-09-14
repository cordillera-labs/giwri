//! Read-only project-resolution, tracked-Ritual, and authored graph facts for desktop instruments.
//!
//! This module does not define project, Ritual discovery, or graph semantics.
//! Project resolution calls `giwri_cli::resolve_project`, the same library
//! operation used by the CLI. The Ritual catalog reads the resolved project's
//! canonical `giwri.toml` grammar, and the definition probe runs a selected
//! tracked document through the CLI's canonical `load` + `inspect_payload`
//! pipeline. These commands are intentionally read-only and provisional until
//! the GUI protocol is designed.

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

/// One validated Summon in canonical static-plan order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionNode {
    pub name: String,
    pub rank: usize,
    pub is_entry: bool,
    pub is_template: bool,
}

/// One canonical derived producer-to-consumer edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionEdge {
    pub producer: String,
    pub consumer: String,
    pub order_only: bool,
}

/// One canonical expansion-wiring structural relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionRelation {
    pub producer: String,
    pub consumer: String,
    pub kind: String,
}

/// Static authored/derived graph facts for one selected tracked Ritual.
///
/// This intentionally carries no execution state, history, or empirical
/// measurement. Those require their own authoritative operations later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionProbe {
    pub available: bool,
    pub alias: String,
    pub path: Option<String>,
    pub nodes: Vec<RitualDefinitionNode>,
    pub edges: Vec<RitualDefinitionEdge>,
    pub relations: Vec<RitualDefinitionRelation>,
    pub expansions: Vec<String>,
    pub gathers: Vec<String>,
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

/// Load one tracked Ritual through the same parse/validate/static-plan pipeline
/// as `giwri inspect` and expose only the graph facts that command already
/// derives canonically.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "this read-only boundary adapter stays linear so every refusal maps visibly to one probe shape"
)]
pub fn ritual_definition_facts(alias: &str) -> RitualDefinitionProbe {
    let root = match giwri_cli::resolve_project(None) {
        Ok(root) => root,
        Err(error) => {
            return RitualDefinitionProbe {
                available: false,
                alias: alias.to_owned(),
                path: None,
                nodes: Vec::new(),
                edges: Vec::new(),
                relations: Vec::new(),
                expansions: Vec::new(),
                gathers: Vec::new(),
                location: Some(error.location().to_owned()),
                message: Some(error.to_string()),
            };
        }
    };

    let manifest = root.join(PROJECT_MANIFEST);
    let project = match giwri_cli::load_project(&manifest) {
        Ok(project) => project,
        Err(error) => {
            return RitualDefinitionProbe {
                available: false,
                alias: alias.to_owned(),
                path: None,
                nodes: Vec::new(),
                edges: Vec::new(),
                relations: Vec::new(),
                expansions: Vec::new(),
                gathers: Vec::new(),
                location: Some(error.location().to_owned()),
                message: Some(error.to_string()),
            };
        }
    };

    let relative_path = match project.rituals.get(alias) {
        Some(binding) => binding.path.as_str().to_owned(),
        None => {
            return RitualDefinitionProbe {
                available: false,
                alias: alias.to_owned(),
                path: None,
                nodes: Vec::new(),
                edges: Vec::new(),
                relations: Vec::new(),
                expansions: Vec::new(),
                gathers: Vec::new(),
                location: Some(format!("ritual.{alias}")),
                message: Some(
                    "tracked Ritual alias is not authored by the resolved project".to_owned(),
                ),
            };
        }
    };

    let ritual_path = root.join(&relative_path);
    let loaded = match giwri_cli::load(&ritual_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            return RitualDefinitionProbe {
                available: false,
                alias: alias.to_owned(),
                path: Some(relative_path),
                nodes: Vec::new(),
                edges: Vec::new(),
                relations: Vec::new(),
                expansions: Vec::new(),
                gathers: Vec::new(),
                location: Some(error.location().to_owned()),
                message: Some(error.to_string()),
            };
        }
    };
    let payload = giwri_cli::inspect_payload(&loaded);

    RitualDefinitionProbe {
        available: true,
        alias: alias.to_owned(),
        path: Some(relative_path),
        nodes: payload
            .plan
            .into_iter()
            .map(|summon| RitualDefinitionNode {
                name: summon.name,
                rank: summon.rank,
                is_entry: summon.is_entry,
                is_template: summon.is_template,
            })
            .collect(),
        edges: payload
            .edges
            .into_iter()
            .map(|edge| RitualDefinitionEdge {
                producer: edge.producer,
                consumer: edge.consumer,
                order_only: edge.order_only,
            })
            .collect(),
        relations: payload
            .relations
            .into_iter()
            .map(|relation| RitualDefinitionRelation {
                producer: relation.producer,
                consumer: relation.consumer,
                kind: relation.kind,
            })
            .collect(),
        expansions: payload
            .expansions
            .into_iter()
            .map(|item| item.name)
            .collect(),
        gathers: payload.gathers.into_iter().map(|item| item.name).collect(),
        location: None,
        message: None,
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

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri command arguments are deserialized as owned values at the IPC boundary"
)]
pub(crate) fn ritual_definition_probe(alias: String) -> RitualDefinitionProbe {
    ritual_definition_facts(&alias)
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
        let object = value
            .as_object()
            .expect("the probe serializes as an object");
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
        let object = value
            .as_object()
            .expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "available",
                "location",
                "message",
                "project_name",
                "rituals"
            ]
        );
    }

    #[test]
    fn ritual_definition_shape_is_static_graph_only() {
        let value = serde_json::to_value(RitualDefinitionProbe {
            available: true,
            alias: "build".to_owned(),
            path: Some("ritual.toml".to_owned()),
            nodes: vec![RitualDefinitionNode {
                name: "compile".to_owned(),
                rank: 0,
                is_entry: true,
                is_template: false,
            }],
            edges: Vec::new(),
            relations: Vec::new(),
            expansions: Vec::new(),
            gathers: Vec::new(),
            location: None,
            message: None,
        })
        .expect("the probe is plain serializable data");
        let object = value
            .as_object()
            .expect("the probe serializes as an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "alias",
                "available",
                "edges",
                "expansions",
                "gathers",
                "location",
                "message",
                "nodes",
                "path",
                "relations"
            ]
        );
        assert!(!object.contains_key("execution"));
        assert!(!object.contains_key("history"));
        assert!(!object.contains_key("metrics"));
    }
}
