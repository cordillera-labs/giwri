//! `giwri inspect`: a full structured report of a validated Ritual's static
//! plan, derived edges, and expansion/gather wiring.

use crate::document_loading::Loaded;
use crate::identity_payload::{IdentityPayload, identity_payload};
use giwri_grammar::Name;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One declared slot of a Summon or a gather, as reported by `inspect`.
///
/// `path` is absent for a gather slot, which is engine-produced and has no
/// filesystem path adapter, and also for a boundary Capture Summon's slot,
/// whose value the engine produces directly rather than through a private
/// filesystem view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotPayload {
    pub name: String,
    pub kind: String,
    /// The view node a `path` slot reads, absent for a slot that adapts a
    /// stream or is a Capture's engine-produced one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The payload stream a `stream` slot claims, absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
    /// The authored capture ceiling, absent when the slot declares none and
    /// the executor's stated default applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

/// One Summon in plan order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonPayload {
    pub name: String,
    pub rank: usize,
    pub is_entry: bool,
    pub is_template: bool,
    pub slots: Vec<SlotPayload>,
    /// The producer slot this Summon reads on its payload's standard input,
    /// absent when it declares none.
    ///
    /// Stated beside the slots rather than among the edges because it is not a
    /// binding: it names a value and no target, and the edge it derives carries
    /// no projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdin: Option<String>,
}

/// One value binding an edge carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingPayload {
    pub slot: String,
    pub source: String,
    pub target: String,
    pub access: String,
}

/// One derived producer -> consumer edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgePayload {
    pub producer: String,
    pub consumer: String,
    pub order_only: bool,
    pub bindings: Vec<BindingPayload>,
}

/// One expansion-wiring structural relation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelationPayload {
    pub producer: String,
    pub consumer: String,
    pub kind: String,
}

/// One declared mapped-expansion site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpansionPayload {
    pub name: String,
    pub template: String,
    pub collection: String,
    pub key: String,
    pub item_target: String,
}

/// One declared gather over an expansion site's membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatherPayload {
    pub name: String,
    pub expansion: String,
    pub member_slot: String,
    pub slots: Vec<SlotPayload>,
}

/// The full `--json` payload of `inspect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectPayload {
    pub identity: IdentityPayload,
    pub plan: Vec<SummonPayload>,
    pub edges: Vec<EdgePayload>,
    pub relations: Vec<RelationPayload>,
    pub expansions: Vec<ExpansionPayload>,
    pub gathers: Vec<GatherPayload>,
}

fn slot_kind(kind: giwri_grammar::SlotKind) -> String {
    kind.to_string()
}

/// Builds the `inspect` payload from an already-loaded and validated
/// document.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "this is one projection of one document into one payload, and every \
              arm of it is a different construct's own shape; splitting it would \
              put the payload's field order in several places"
)]
pub fn inspect_payload(loaded: &Loaded) -> InspectPayload {
    let ritual = loaded.graph.ritual();

    let mut rank_of: BTreeMap<&Name, usize> = BTreeMap::new();
    for (rank, wave) in loaded.plan.ranks().iter().enumerate() {
        for name in wave {
            rank_of.insert(name, rank);
        }
    }

    let plan = loaded
        .plan
        .order()
        .iter()
        .map(|name| {
            let summon = &ritual.summons[name];
            let slots = summon
                .slots
                .iter()
                .map(|(slot_name, slot)| SlotPayload {
                    name: slot_name.to_string(),
                    kind: slot_kind(slot.kind),
                    path: slot.path().map(|path| path.as_node().to_owned()),
                    stream: slot
                        .stream()
                        .map(|stream| stream.stream.keyword().to_owned()),
                    limit: slot
                        .stream()
                        .and_then(|stream| stream.limit)
                        .map(|limit| limit.to_string()),
                })
                .collect();
            SummonPayload {
                name: name.to_string(),
                rank: rank_of[name],
                is_entry: loaded.graph.entries().contains(name),
                is_template: loaded.graph.templates().contains(name),
                slots,
                stdin: summon.stdin.as_ref().map(ToString::to_string),
            }
        })
        .collect();

    let edges = loaded
        .graph
        .edges()
        .iter()
        .map(|edge| EdgePayload {
            producer: edge.producer.to_string(),
            consumer: edge.consumer.to_string(),
            order_only: edge.is_order_only(),
            bindings: edge
                .bindings
                .iter()
                .map(|binding| BindingPayload {
                    slot: binding.slot.to_string(),
                    source: binding.source.keyword().to_owned(),
                    target: binding.target.as_node().to_owned(),
                    access: binding.access.keyword().to_owned(),
                })
                .collect(),
        })
        .collect();

    let relations = loaded
        .graph
        .relations()
        .iter()
        .map(|relation| RelationPayload {
            producer: relation.producer.to_string(),
            consumer: relation.consumer.to_string(),
            kind: relation.kind.keyword().to_owned(),
        })
        .collect();

    let expansions = ritual
        .expansions
        .iter()
        .map(|(name, expansion)| ExpansionPayload {
            name: name.to_string(),
            template: expansion.template.to_string(),
            collection: expansion.collection.to_string(),
            key: expansion.key.to_string(),
            item_target: expansion.item.target.as_node().to_owned(),
        })
        .collect();

    let gathers = ritual
        .gathers
        .iter()
        .map(|(name, gather)| GatherPayload {
            name: name.to_string(),
            expansion: gather.expansion.to_string(),
            member_slot: gather.member_slot.to_string(),
            slots: gather
                .slots
                .iter()
                .map(|(slot_name, slot)| SlotPayload {
                    name: slot_name.to_string(),
                    kind: slot_kind(slot.kind),
                    // A gather's value is engine-produced from the
                    // authoritative population facts, so it adapts nothing.
                    path: None,
                    stream: None,
                    limit: None,
                })
                .collect(),
        })
        .collect();

    InspectPayload {
        identity: identity_payload(&loaded.identity, &loaded.graph),
        plan,
        edges,
        relations,
        expansions,
        gathers,
    }
}

/// Renders the human-readable table `inspect` prints without `--json`.
///
/// # Panics
///
/// Never, for a payload [`inspect_payload`] produced: every `write!`/
/// `writeln!` here writes into an in-memory `String`, which cannot fail, and
/// the loop over `summon.slots` matches on both adapters and on their absence
/// explicitly, rather than assuming every Summon slot carries a path.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "this is one rendering of one payload, and its length is the number \
              of things the payload states; splitting it would put the printed \
              order in several places"
)]
pub fn render_table(payload: &InspectPayload) -> String {
    let mut out = String::new();
    writeln!(out, "plan:").unwrap();
    for summon in &payload.plan {
        let mut role = String::new();
        if summon.is_entry {
            role.push_str(" [entry]");
        }
        if summon.is_template {
            role.push_str(" [template]");
        }
        writeln!(out, "  rank {}: {}{}", summon.rank, summon.name, role).unwrap();
        for slot in &summon.slots {
            // A boundary Capture's slot is engine-produced and observed through
            // no private view, so there is no path to point at. The line says
            // the slot and its kind and stops, rather than inventing a
            // filesystem location the operator could go looking for.
            match (slot.path.as_deref(), slot.stream.as_deref()) {
                (Some(path), _) => {
                    writeln!(out, "    slot {} ({}) @ {}", slot.name, slot.kind, path).unwrap();
                }
                (None, Some(stream)) => {
                    let bound = slot
                        .limit
                        .as_deref()
                        .map_or_else(String::new, |limit| format!(" <= {limit}"));
                    writeln!(
                        out,
                        "    slot {} ({}) <- {stream}{bound}",
                        slot.name, slot.kind
                    )
                    .unwrap();
                }
                (None, None) => writeln!(out, "    slot {} ({})", slot.name, slot.kind).unwrap(),
            }
        }
        if let Some(stdin) = &summon.stdin {
            writeln!(out, "    stdin <- {stdin}").unwrap();
        }
    }

    writeln!(out, "edges:").unwrap();
    for edge in &payload.edges {
        if edge.bindings.is_empty() {
            writeln!(out, "  {} -> {} (order only)", edge.producer, edge.consumer).unwrap();
        } else {
            writeln!(out, "  {} -> {}", edge.producer, edge.consumer).unwrap();
            for binding in &edge.bindings {
                writeln!(
                    out,
                    "    {}.{} ({}) -> {} [{}]",
                    edge.producer, binding.slot, binding.source, binding.target, binding.access
                )
                .unwrap();
            }
        }
    }

    if !payload.expansions.is_empty() || !payload.gathers.is_empty() {
        writeln!(out, "expansion/gather wiring:").unwrap();
        for expansion in &payload.expansions {
            writeln!(
                out,
                "  expansion {}: template={} collection={} key={} item->{}",
                expansion.name,
                expansion.template,
                expansion.collection,
                expansion.key,
                expansion.item_target
            )
            .unwrap();
        }
        for gather in &payload.gathers {
            writeln!(
                out,
                "  gather {}: expansion={} member-slot={}",
                gather.name, gather.expansion, gather.member_slot
            )
            .unwrap();
            for slot in &gather.slots {
                writeln!(out, "    slot {} ({})", slot.name, slot.kind).unwrap();
            }
        }
    }

    writeln!(out, "digests:").unwrap();
    writeln!(
        out,
        "  definition-text: {}",
        payload.identity.definition_text
    )
    .unwrap();
    writeln!(
        out,
        "  normalized-definition: {}",
        payload.identity.normalized_definition
    )
    .unwrap();
    if let Some(digest) = &payload.identity.normalized_fault_overlay {
        writeln!(out, "  normalized-fault-overlay: {digest}").unwrap();
    }
    if let Some(digest) = &payload.identity.normalized_run_metadata {
        writeln!(out, "  normalized-run-metadata: {digest}").unwrap();
    }
    writeln!(
        out,
        "  elaborated-graph: {}",
        payload.identity.elaborated_graph
    )
    .unwrap();

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_loading::load;
    use giwri_grammar::WORKED_EXAMPLE;
    use std::io::Write as _;

    fn loaded(text: &str) -> Loaded {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(text.as_bytes()).unwrap();
        load(file.path()).unwrap()
    }

    #[test]
    fn the_worked_examples_payload_lists_every_domain() {
        let payload = inspect_payload(&loaded(WORKED_EXAMPLE));

        assert_eq!(payload.plan.len(), 12, "run-scenario is a template");
        let fetch = payload
            .plan
            .iter()
            .find(|summon| summon.name == "fetch-sources")
            .unwrap();
        assert!(fetch.is_entry);
        assert_eq!(fetch.rank, 0);
        assert_eq!(fetch.slots.len(), 1);
        assert_eq!(
            fetch.slots[0].path.as_deref(),
            Some("/workspace"),
            "the report states the node a path names, as the elaborated graph does"
        );

        let run_scenario = payload
            .plan
            .iter()
            .find(|summon| summon.name == "run-scenario")
            .unwrap();
        assert!(run_scenario.is_template);
        assert!(!run_scenario.is_entry);

        assert_eq!(payload.edges.len(), 14);
        let evidence_edge = payload
            .edges
            .iter()
            .find(|edge| edge.consumer == "diagnose")
            .unwrap();
        assert_eq!(evidence_edge.bindings[0].source, "evidence");

        let order_only = payload
            .edges
            .iter()
            .find(|edge| edge.consumer == "audit-log")
            .unwrap();
        assert!(order_only.order_only);
        assert_eq!(
            order_only.bindings,
            [] as [crate::inspect_command::BindingPayload; 0]
        );

        // A stream slot names the stream it claims and the ceiling it claims
        // it under, and no path: there is no view node a stream is read at.
        let list = payload
            .plan
            .iter()
            .find(|summon| summon.name == "list-scenarios")
            .unwrap();
        assert_eq!(list.slots.len(), 1);
        assert_eq!(list.slots[0].name, "scenarios");
        assert_eq!(list.slots[0].path, None);
        assert_eq!(list.slots[0].stream.as_deref(), Some("stdout"));
        assert_eq!(
            list.slots[0].limit.as_deref(),
            Some("8MiB"),
            "the authored ceiling, as it was authored"
        );
        assert_eq!(
            fetch.slots[0].stream, None,
            "and a path slot claims no stream"
        );
        assert_eq!(fetch.slots[0].limit, None);
        assert_eq!(fetch.stdin, None);

        // Standard input names a producer slot and no target, which is why it
        // is reported beside the slots rather than among the edges.
        let vigil = payload
            .plan
            .iter()
            .find(|summon| summon.name == "vigil")
            .unwrap();
        assert_eq!(vigil.stdin.as_deref(), Some("report.report"));

        assert_eq!(payload.relations.len(), 3);
        assert_eq!(payload.expansions.len(), 1);
        assert_eq!(payload.expansions[0].name, "scenario-runs");
        assert_eq!(payload.gathers.len(), 1);
        assert_eq!(payload.gathers[0].slots[0].path, None);

        let json = serde_json::to_string(&payload).unwrap();
        let round_tripped: InspectPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(round_tripped, payload);
    }

    #[test]
    fn the_rendered_table_names_every_summon_edge_and_digest() {
        let payload = inspect_payload(&loaded(WORKED_EXAMPLE));
        let table = render_table(&payload);
        assert!(table.contains("rank 0: fetch-sources [entry]"));
        assert!(table.contains("run-scenario [template]"));
        assert!(table.contains("build.artifacts"));
        assert!(table.contains("(order only)"));
        assert!(table.contains("expansion scenario-runs"));
        assert!(table.contains("gather scenario-results"));
        assert!(table.contains("digests:"));
        assert!(table.contains("normalized-fault-overlay:"));
        assert!(table.contains("normalized-run-metadata:"));
        assert!(
            table.contains("slot scenarios (collection) <- stdout <= 8MiB"),
            "a stream slot's row names the stream and its ceiling: {table}"
        );
        assert!(
            table.contains("slot sources (tree) @ /workspace"),
            "and a path slot's row still names its node: {table}"
        );
        assert!(
            table.contains("stdin <- report.report"),
            "standard input is a row of its own beneath the slots: {table}"
        );
    }

    #[test]
    fn the_entry_and_template_markers_render_on_the_rows_that_carry_them() {
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"provider\"]\n",
            "[ritual.summon.provider]\ncommand = [\"true\"]\n",
            "slots.items = { path = \"/list.json\", kind = \"collection\" }\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n",
            "slots.result = { path = \"/result.json\", kind = \"file\" }\n",
            "[ritual.expansion.exp]\ntemplate = \"only\"\ncollection = \"provider.items\"\n",
            "key = \"id\"\nitem = { target = \"/item.json\", access = \"read\" }\n",
        );
        let payload = inspect_payload(&loaded(text));
        let role = |name: &str| {
            let summon = payload
                .plan
                .iter()
                .find(|summon| summon.name == name)
                .unwrap();
            (summon.is_entry, summon.is_template)
        };
        assert_eq!(role("provider"), (true, false));
        assert_eq!(
            role("only"),
            (false, true),
            "a template's activation flows through its declared expansion site and it is never also an entry"
        );

        let table = render_table(&payload);
        assert!(table.contains("provider [entry]"));
        assert!(table.contains("only [template]"));
    }

    #[test]
    fn a_minimal_ritual_renders_with_no_wiring_section_and_no_optional_digests() {
        let text = concat!(
            "giwri_schema = \"0.5.0\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"only\"]\n",
            "[ritual.summon.only]\ncommand = [\"true\"]\n"
        );
        let payload = inspect_payload(&loaded(text));
        let table = render_table(&payload);
        assert!(!table.contains("expansion/gather wiring:"));
        assert!(!table.contains("normalized-fault-overlay:"));
        assert!(!table.contains("normalized-run-metadata:"));
        assert!(table.contains("edges:\n"));
    }
}
