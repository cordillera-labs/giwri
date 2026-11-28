//! Read-only project-resolution, tracked-Ritual, and authored graph facts for desktop instruments.
//!
//! This module does not define project, Ritual discovery, or graph semantics.
//! Project resolution calls `giwri_cli::resolve_project`, the same library
//! operation used by the CLI. The Ritual catalog reads the resolved project's
//! canonical `giwri.toml` grammar, and the definition probe runs a selected
//! tracked document through the CLI's canonical `load` and reads the static
//! topology document (`giwri graph --json`) the validator computed for it.
//! These commands are intentionally read-only and provisional until the GUI
//! protocol is designed.

use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_protocol::StaticTopology;
use serde::Serialize;
use std::collections::BTreeMap;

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

/// One node of the static topology, with its layout rank: the length of
/// the longest dependency path that reaches it, back edges excluded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionNode {
    pub name: String,
    pub rank: usize,
    pub is_entry: bool,
    pub is_template: bool,
}

/// One dependency of the static topology. `order_only` is a dependency
/// that carries no value: an admission condition rather than an input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RitualDefinitionEdge {
    pub producer: String,
    pub consumer: String,
    pub order_only: bool,
}

/// One expansion- or gather-wiring structural relation.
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
/// as `giwri graph` and expose only the topology facts that command already
/// derives canonically.
#[must_use]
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
    let topology = giwri_cli::static_topology(
        loaded.ritual.topology(),
        loaded.identity.normalized_definition(),
    );
    definition_of(alias, relative_path, &topology)
}

/// The edge kinds that wire an expansion or a Gather rather than carrying a
/// dependency of one Summon on another.
const RELATION_KINDS: [&str; 4] = ["collection", "template", "gather", "cohort_member"];

/// The edge kinds that carry no value: what admits a node, not what it reads.
const ORDER_KINDS: [&str; 5] = ["when", "again", "initial", "previous", "exhaustion"];

/// The probe of one topology document.
fn definition_of(alias: &str, path: String, topology: &StaticTopology) -> RitualDefinitionProbe {
    let (relations, edges): (Vec<_>, Vec<_>) = topology
        .edges
        .iter()
        .partition(|edge| RELATION_KINDS.contains(&edge.kind.as_str()));
    let ranks = ranks(topology);
    let of_kind = |kind: &str| {
        topology
            .nodes
            .iter()
            .filter(|node| node.kind == kind)
            .map(|node| node.id.clone())
            .collect()
    };
    RitualDefinitionProbe {
        available: true,
        alias: alias.to_owned(),
        path: Some(path),
        nodes: topology
            .nodes
            .iter()
            .map(|node| RitualDefinitionNode {
                name: node.id.clone(),
                rank: ranks[node.id.as_str()],
                is_entry: node.roles.iter().any(|role| role == "ritual_entry"),
                is_template: node.roles.iter().any(|role| role == "template"),
            })
            .collect(),
        edges: edges
            .into_iter()
            .map(|edge| RitualDefinitionEdge {
                producer: edge.source.clone(),
                consumer: edge.target.clone(),
                order_only: ORDER_KINDS.contains(&edge.kind.as_str()),
            })
            .collect(),
        relations: relations
            .into_iter()
            .map(|relation| RitualDefinitionRelation {
                producer: relation.source.clone(),
                consumer: relation.target.clone(),
                kind: relation.kind.clone(),
            })
            .collect(),
        expansions: of_kind("expansion"),
        gathers: of_kind("gather"),
        location: None,
        message: None,
    }
}

/// Each node's longest-path depth over the topology's forward edges. A
/// validated Ritual's only cycles are its loops' back edges, so relaxing
/// once per node reaches the fixed point; an edge naming a node outside the
/// document is ignored.
fn ranks(topology: &StaticTopology) -> BTreeMap<&str, usize> {
    let mut ranks: BTreeMap<&str, usize> = topology
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), 0))
        .collect();
    for _ in 0..topology.nodes.len() {
        for edge in topology.edges.iter().filter(|edge| !edge.back_edge) {
            let (Some(&source), Some(&target)) = (
                ranks.get(edge.source.as_str()),
                ranks.get(edge.target.as_str()),
            ) else {
                continue;
            };
            if target <= source {
                ranks.insert(edge.target.as_str(), source + 1);
            }
        }
    }
    ranks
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

    /// The shipped boundary example ranks as one chain, its entry first,
    /// and its `after` dependencies carry no value while its inputs do.
    #[test]
    fn a_topology_document_becomes_ranked_nodes_and_typed_edges() {
        let loaded = giwri_cli::load(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../examples/boundary-summons/ritual.toml"
        )))
        .expect("the shipped example validates");
        let topology = giwri_cli::static_topology(
            loaded.ritual.topology(),
            loaded.identity.normalized_definition(),
        );
        let probe = definition_of("viewer", "ritual.toml".to_owned(), &topology);
        let ranked: Vec<(&str, usize, bool)> = probe
            .nodes
            .iter()
            .map(|node| (node.name.as_str(), node.rank, node.is_entry))
            .collect();
        for expected in [
            ("build-report", 0, true),
            ("reobserve-source", 1, false),
            ("vigil-report", 2, false),
            ("publish-report", 3, false),
        ] {
            assert!(ranked.contains(&expected), "{ranked:?}");
        }
        assert!(
            probe
                .edges
                .iter()
                .any(|edge| edge.producer == "build-report"
                    && edge.consumer == "vigil-report"
                    && !edge.order_only)
        );
        assert!(
            probe
                .edges
                .iter()
                .any(|edge| edge.producer == "vigil-report"
                    && edge.consumer == "publish-report"
                    && edge.order_only)
        );
        assert!(probe.relations.is_empty() && probe.expansions.is_empty());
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
