//! `giwri graph <graph-instance>`: the runtime overlay document of one
//! recorded consumer-declared `GraphInstance` (plan §7.4), and
//! `giwri graph <definition-text digest>`: the static document of the
//! definition an overlay names, read from the store rather than a file.
//!
//! Every part of the overlay is a projection `report` or `why activation`
//! already makes: the leaves and claimants are `report`'s, computed by the
//! scheduler's own frontier ([`giwri_engine::consumer_admission`]); each
//! Activation's admission is `why activation`'s, read off its recorded
//! `AdmissionDecision`; and the group results and stops are the selected
//! lineage's own records. Nothing is stored, and nothing is re-derived from
//! the current Ritual file.

use super::{Recorded, continuation_record_id, instance_branches, map_record_storage};
use crate::awaken_command::{PinnedRun, consumer_branch_overlay, path_key, pinned_definition};
use crate::cli_error::GiwriError;
use giwri_domain::{CanonicalJson, ContentDigest, DigestDomain, Disposition, RecordId};
use giwri_engine::{DispositionDetail, ExpansionInstanceRecord, ProjectAnchor};
use giwri_protocol::{
    MachineEnvelope, OverlayBranch, OverlayCohort, OverlayExpansion, OverlayStop,
    RUNTIME_OVERLAY_SCHEMA, RuntimeOverlay, StaticTopology,
};
use giwri_store::{ContentStore, LocalObjectStore};
use std::collections::BTreeSet;

const LOCATION: &str = "graph.graph-instance";

/// The overlay of the named `GraphInstance`, or the static document of the
/// named `DefinitionText`: the canonical envelope under `--json`, the text
/// view otherwise.
pub(crate) fn run_graph_overlay_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    named: &str,
) -> Result<String, GiwriError> {
    if let Ok(digest) = named.parse::<ContentDigest>() {
        return definition_document(json, anchored, digest);
    }
    let recorded = Recorded::read(LOCATION, anchored)?;
    let view = instance_view(&recorded, named, LOCATION, anchored.path())?;
    if json && view.pinned.is_composed() {
        return Err(composed_document_refusal());
    }
    let (overlay, topology) = (view.overlay, view.topology);
    Ok(if json {
        crate::graph_command::canonical(&MachineEnvelope::new(overlay))
    } else {
        crate::graph_command::overlay_text(&topology, &overlay)
    })
}

/// The static document of the definition text the project's store holds
/// under `digest`: what a renderer pairs with an overlay naming it.
fn definition_document(
    json: bool,
    anchored: &ProjectAnchor,
    digest: ContentDigest,
) -> Result<String, GiwriError> {
    let located = anchored.path().display().to_string();
    let objects = LocalObjectStore::create(&anchored.descriptor_path());
    let objects = map_record_storage(objects, &located)?;
    let content = ContentStore::new(objects);
    let declares_alcoves =
        crate::awaken_command::pinned_document(&content, digest).is_ok_and(|(_, document)| {
            matches!(
                document.composition(),
                Some(giwri_grammar::CompositionDeclarations::Alcoves(_))
            )
        });
    if declares_alcoves {
        return Err(crate::cli_error::CliError::new(
            LOCATION,
            crate::cli_error::CliErrorKind::ComposedDefinitionText,
        )
        .into());
    }
    let loaded = pinned_definition(&content, digest, None, anchored.path())?;
    let document = crate::graph_command::static_topology(
        loaded.ritual.topology(),
        loaded.identity.normalized_definition(),
    );
    Ok(if json {
        crate::graph_command::canonical(&MachineEnvelope::new(document))
    } else {
        crate::graph_command::text_view(&document)
    })
}

/// The refusal of a composed definition's JSON static or overlay document
/// (review 2 N5).
pub(crate) fn composed_document_refusal() -> GiwriError {
    crate::cli_error::CliError::new(
        "json",
        crate::cli_error::CliErrorKind::ComposedStaticDocument,
    )
    .into()
}

/// One recorded `GraphInstance` as every question about its execution
/// reads it: its runtime overlay, the static document of its pinned
/// definition, and beside each overlay branch, at the same position, the
/// branch's recovery and the members that fired each of its stops.
pub(super) struct InstanceView {
    pub(super) id: RecordId,
    pub(super) overlay: RuntimeOverlay,
    pub(super) topology: StaticTopology,
    pub(super) branches: Vec<giwri_engine::BranchRecovery>,
    pub(super) stopping: Vec<Vec<(RecordId, Vec<RecordId>)>>,
    /// The run the instance pinned, as its first branch derived it.
    pub(super) pinned: PinnedRun,
}

/// The [`InstanceView`] of the `GraphInstance` `value` names, located at
/// `location`.
pub(super) fn instance_view(
    recorded: &Recorded,
    value: &str,
    location: &str,
    project_root: &std::path::Path,
) -> Result<InstanceView, GiwriError> {
    let (id, instance, branches) = instance_branches(recorded, value, location)?;
    let mut topology = None;
    let mut pinned = None;
    let mut stopping = Vec::with_capacity(branches.len());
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
        let caches = |activation: RecordId| recorded.unpublished_caches_in(activation, &visible);
        let derived = consumer_branch_overlay(
            recorded.content(),
            branch,
            project_root,
            &admission,
            &caches,
        )?;
        let (expansions, cohorts) = recorded.overlay_populations(&visible);
        let stops = recorded.overlay_stops(branch);
        let quiescent = derived.outcome.quiescent;
        let mut claimants = derived.outcome.claimants;
        // A claimant is one Summon in one scope (a loop entry's scope ends
        // with the visit it would open), so scope and Summon order them.
        by_place(&mut claimants, |item| (&item.scope, &item.summon));
        let mut leaves = derived.outcome.leaves;
        by_place(&mut leaves, |item| (&item.scope, &item.node));
        // Like a leaf, an unclaimed fact is one node's fact in one scope.
        let mut unclaimed = derived.outcome.unclaimed;
        by_place(&mut unclaimed, |item| (&item.scope, &item.node));
        topology.get_or_insert(derived.topology);
        pinned.get_or_insert(derived.pinned);
        stopping.push(derived.stopping);
        overlays.push(OverlayBranch {
            leaf_continuation: continuation_record_id(branch.continuation()).to_string(),
            quiescent,
            visits: derived.visits,
            claimants,
            activations: derived.activations,
            expansions,
            cohorts,
            stops,
            leaves,
            unclaimed,
            went_wrong: derived.outcome.went_wrong,
            reused: derived.outcome.reused,
        });
    }
    let topology = topology.expect("a GraphInstance has at least its root branch");
    let overlay = RuntimeOverlay {
        overlay_schema: RUNTIME_OVERLAY_SCHEMA,
        graph_instance: id.to_string(),
        snapshot: snapshot_identity(&records),
        definition_text: instance.definition_text().to_string(),
        normalized_definition: topology.normalized_definition.clone(),
        ritual_revision: instance.ritual_revision().as_ref().map(ToString::to_string),
        branches: overlays,
    };
    Ok(InstanceView {
        id,
        overlay,
        topology,
        branches,
        stopping,
        pinned: pinned.expect("a GraphInstance has at least its root branch"),
    })
}

fn strings(names: &[giwri_grammar::Name]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

impl Recorded {
    /// The expansions and cohort results of the lineage `visible` selects.
    fn overlay_populations(
        &self,
        visible: &dyn Fn(RecordId) -> bool,
    ) -> (Vec<OverlayExpansion>, Vec<OverlayCohort>) {
        let mut cohorts: Vec<OverlayCohort> = self
            .group_results
            .iter()
            .filter(|result| visible(result.id()))
            .map(|result| OverlayCohort {
                result: result.id().to_string(),
                group: result.key().group().to_string(),
                scope: self.visit_text(result.key().scope_path()),
                outcomes: strings(result.outcomes()),
                members: result.members().iter().map(ToString::to_string).collect(),
                stop: result.stop().map(|stop| stop.to_string()),
            })
            .collect();
        cohorts.extend(
            self.populations
                .gathers
                .iter()
                .filter(|gather| visible(gather.id()))
                .map(|gather| OverlayCohort {
                    result: gather.id().to_string(),
                    group: gather.parts().key.consumer().to_string(),
                    scope: self.visit_text(gather.parts().key.scope_path()),
                    outcomes: strings(&gather.parts().outcomes),
                    members: gather
                        .parts()
                        .members
                        .iter()
                        .map(|member| member.activation.to_string())
                        .collect(),
                    stop: None,
                }),
        );
        by_place(&mut cohorts, |item| (&item.scope, &item.group));
        let mut expansions: Vec<OverlayExpansion> = self
            .populations
            .expansions
            .iter()
            .filter(|expansion| visible(expansion.id()))
            .map(|expansion| self.overlay_expansion(expansion))
            .collect();
        by_place(&mut expansions, |item| (&item.scope, &item.site));
        (expansions, cohorts)
    }

    fn overlay_stops(&self, branch: &giwri_engine::BranchRecovery) -> Vec<OverlayStop> {
        let mut stops: Vec<OverlayStop> = branch
            .group_stops()
            .iter()
            .map(|stop| OverlayStop {
                stop: stop.id().to_string(),
                group: stop.key().group().to_string(),
                scope: self.visit_text(stop.key().scope_path()),
                anchors: stop
                    .key()
                    .anchors()
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
            })
            .collect();
        by_place(&mut stops, |item| (&item.scope, &item.group));
        stops
    }

    fn overlay_expansion(&self, record: &ExpansionInstanceRecord) -> OverlayExpansion {
        let parts = record.parts();
        // The record refuses any key but its collection's one producer.
        let producer = parts.key.anchors()[0];
        OverlayExpansion {
            expansion: record.id().to_string(),
            site: parts.key.consumer().to_string(),
            scope: self.visit_text(parts.key.scope_path()),
            producer: self.fact_of(producer),
            disposition: record
                .failure()
                .map_or(Disposition::Resolved, DispositionDetail::disposition)
                .key()
                .to_owned(),
            detail: record.failure().map(ToString::to_string),
            members: record
                .occurrences()
                .unwrap_or_default()
                .iter()
                .map(|occurrence| {
                    self.member(*occurrence)
                        .expect("an expansion is recorded with its members")
                        .key()
                        .to_owned()
                })
                .collect(),
        }
    }
}

/// Sorts one list of an overlay branch by visit path (numeric ordinals),
/// then by the node, group or Summon each item names.
fn by_place<T>(items: &mut [T], place: impl Fn(&T) -> (&String, &String)) {
    items.sort_by(|left, right| {
        let ((left_scope, left_name), (right_scope, right_name)) = (place(left), place(right));
        path_key(left_scope)
            .cmp(&path_key(right_scope))
            .then_with(|| left_name.cmp(right_name))
    });
}

/// The content identity of a set of record identities: the `JsonValue`
/// digest of their sorted canonical JSON array (plan §7.4, "snapshot
/// identity").
fn snapshot_identity(records: &BTreeSet<String>) -> String {
    let value = CanonicalJson::array(records.iter().cloned().map(CanonicalJson::string));
    ContentDigest::compute(DigestDomain::JsonValue, &value.to_canonical_bytes()).to_string()
}
