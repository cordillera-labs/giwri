//! `giwri graph <graph-instance>`: the runtime overlay document of one
//! recorded consumer-declared `GraphInstance` (plan §7.4).
//!
//! Every part of it is a projection `report` or `why activation` already
//! makes: the leaves and claimants are `report`'s, computed by the
//! scheduler's own frontier ([`giwri_engine::consumer_admission`]); each
//! Activation's admission is `why activation`'s, read off its recorded
//! `AdmissionDecision`; and the group results and stops are the selected
//! lineage's own records. Nothing is stored, and nothing is re-derived from
//! the current Ritual file.

use super::{Recorded, continuation_record_id, instance_branches};
use crate::awaken_command::{consumer_branch_overlay, path_key};
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, RecordId};
use giwri_engine::ProjectAnchor;
use giwri_protocol::{
    MachineEnvelope, OverlayBranch, OverlayCohort, OverlayStop, RUNTIME_OVERLAY_SCHEMA,
    RuntimeOverlay,
};
use std::collections::BTreeSet;

const LOCATION: &str = "graph.graph-instance";

/// The overlay of the named `GraphInstance`: the canonical envelope under
/// `--json`, the text view otherwise.
pub(crate) fn run_graph_overlay_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    graph_instance: &str,
) -> Result<String, GiwriError> {
    let recorded = Recorded::read(LOCATION, anchored)?;
    let overlay = runtime_overlay(&recorded, graph_instance, anchored.path())?;
    Ok(if json {
        crate::graph_command::canonical(&MachineEnvelope::new(overlay))
    } else {
        crate::graph_command::overlay_text(&overlay)
    })
}

/// The runtime overlay of one recorded `GraphInstance`, one branch per
/// selected leaf continuation (plan §16, Y6), in the order recovery lists
/// them: by leaf continuation identity, as `report` lists them.
fn runtime_overlay(
    recorded: &Recorded,
    value: &str,
    project_root: &std::path::Path,
) -> Result<RuntimeOverlay, GiwriError> {
    let (id, instance, branches) = instance_branches(recorded, value, LOCATION)?;
    if !instance.is_consumer_declared() {
        return Err(CliError::new(LOCATION, CliErrorKind::SchemaHasNoTopology).into());
    }
    let mut topology = None;
    let mut records = BTreeSet::new();
    let mut overlays = Vec::with_capacity(branches.len());
    for branch in &branches {
        records.extend(
            branch
                .selected_records()
                .iter()
                .map(|record| record.id().to_string()),
        );
        let visible = |record: RecordId| branch.contains(record);
        let admission = |activation: RecordId| {
            recorded
                .admission_in(activation, &visible)
                .expect("every admitted consumer-declared Activation has its AdmissionDecision")
        };
        let derived =
            consumer_branch_overlay(recorded.content.as_ref(), branch, project_root, &admission)?;
        let mut cohorts: Vec<OverlayCohort> = recorded
            .group_results
            .iter()
            .filter(|result| visible(result.id()))
            .map(|result| OverlayCohort {
                result: result.id().to_string(),
                group: result.key().group().to_string(),
                scope: recorded.visit_text(result.key().scope_path()),
                outcomes: result.outcomes().iter().map(ToString::to_string).collect(),
                members: result.members().iter().map(ToString::to_string).collect(),
                stop: result.stop().map(|stop| stop.to_string()),
            })
            .collect();
        cohorts.sort_by(|left, right| {
            path_key(&left.scope)
                .cmp(&path_key(&right.scope))
                .then_with(|| left.group.cmp(&right.group))
        });
        let mut stops: Vec<OverlayStop> = branch
            .group_stops()
            .iter()
            .map(|stop| OverlayStop {
                stop: stop.id().to_string(),
                group: stop.key().group().to_string(),
                scope: recorded.visit_text(stop.key().scope_path()),
                anchors: stop
                    .key()
                    .anchors()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            })
            .collect();
        stops.sort_by(|left, right| {
            path_key(&left.scope)
                .cmp(&path_key(&right.scope))
                .then_with(|| left.group.cmp(&right.group))
        });
        let mut claimants = derived.outcome.claimants;
        // A claimant is one Summon in one scope (a loop entry's scope ends
        // with the visit it would open), so scope and Summon order them.
        claimants.sort_by(|left, right| {
            path_key(&left.scope)
                .cmp(&path_key(&right.scope))
                .then_with(|| left.summon.cmp(&right.summon))
        });
        let mut leaves = derived.outcome.leaves;
        leaves.sort_by(|left, right| {
            path_key(&left.scope)
                .cmp(&path_key(&right.scope))
                .then_with(|| left.node.cmp(&right.node))
        });
        topology.get_or_insert(derived.topology);
        overlays.push(OverlayBranch {
            leaf_continuation: continuation_record_id(branch.continuation()).to_string(),
            visits: derived.visits,
            claimants,
            activations: derived.activations,
            cohorts,
            stops,
            leaves,
        });
    }
    Ok(RuntimeOverlay {
        overlay_schema: RUNTIME_OVERLAY_SCHEMA,
        graph_instance: id.to_string(),
        snapshot: snapshot_identity(&records),
        topology: topology.expect("a GraphInstance has at least its root branch"),
        branches: overlays,
    })
}

/// The content identity of a set of record identities: the `JsonValue`
/// digest of their sorted canonical JSON array (plan §7.4, "snapshot
/// identity").
fn snapshot_identity(records: &BTreeSet<String>) -> String {
    let value = CanonicalJson::array(records.iter().cloned().map(CanonicalJson::string));
    ContentDigest::compute(DigestDomain::JsonValue, &value.to_canonical_bytes()).to_string()
}
