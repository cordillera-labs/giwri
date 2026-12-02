//! Nodes, their roles, and their admission alternatives.

use super::conditions::{condition, key};
use super::{
    TopologyAlternative, TopologyLoop, TopologyNode, TopologyOutcomes, TopologyRole, Validation,
};
use crate::admission_model::{ModelAlternative, NodeKind};
use giwri_domain::Disposition;
use giwri_grammar::Name;
use std::collections::BTreeSet;

/// One node's alternatives in canonical order, and where each authored
/// alternative went.
pub(super) struct Ordered {
    pub(super) first: Vec<TopologyAlternative>,
    pub(super) first_position: Vec<usize>,
    pub(super) again: Vec<TopologyAlternative>,
    pub(super) again_position: Vec<usize>,
}

/// Every node's alternatives, by model node.
pub(super) fn ordered_alternatives(validation: &Validation<'_>) -> Vec<Ordered> {
    let model = validation.model;
    (0..model.nodes.len())
        .map(|node| {
            let (first, first_position) = order(validation, &model.first[node], false);
            let (again, again_position) = order(validation, &model.again[node], true);
            Ordered {
                first,
                first_position,
                again,
                again_position,
            }
        })
        .collect()
}

fn order(
    validation: &Validation<'_>,
    alternatives: &[ModelAlternative],
    decides: bool,
) -> (Vec<TopologyAlternative>, Vec<usize>) {
    let mut keyed: Vec<(Vec<u8>, usize, TopologyAlternative)> = alternatives
        .iter()
        .enumerate()
        .map(|(authored, alternative)| {
            let mut conditions: Vec<_> = alternative
                .conditions
                .iter()
                .filter_map(condition)
                .collect();
            conditions.sort_by_cached_key(|one| key(std::slice::from_ref(one)));
            conditions.dedup();
            let decision_point = if decides {
                validation.ids(alternative.decision_point.iter().copied())
            } else {
                Vec::new()
            };
            let described = TopologyAlternative {
                frontier: validation.ids(alternative.frontier.iter().copied()),
                decision_point,
                conditions,
            };
            (key(&described.conditions), authored, described)
        })
        .collect();
    keyed.sort_by(|left, right| left.0.cmp(&right.0));
    let mut position = vec![0; keyed.len()];
    for (sorted, (_, authored, _)) in keyed.iter().enumerate() {
        position[*authored] = sorted;
    }
    (keyed.into_iter().map(|(_, _, one)| one).collect(), position)
}

pub(super) fn nodes(
    validation: &Validation<'_>,
    ordered: &[Ordered],
    loops: &[TopologyLoop],
) -> Vec<TopologyNode> {
    let model = validation.model;
    let exits: BTreeSet<&str> = loops
        .iter()
        .flat_map(|item| &item.exits)
        .map(|exit| exit.claimant.as_str())
        .collect();
    let mut nodes: Vec<TopologyNode> = (0..model.nodes.len())
        .map(|node| {
            let described = &model.nodes[node];
            let id = validation.id(node);
            let mut roles = roles(validation, node);
            if exits.contains(id.as_str()) {
                roles.insert(TopologyRole::ExitConsumer);
            }
            TopologyNode {
                kind: described.kind,
                owner: described.exhaustion_of.map(|item| validation.entry(item)),
                scope: model.scope[node].map(|item| validation.entry(item)),
                roles: roles.into_iter().collect(),
                outcomes: outcomes(validation, node),
                alternatives: ordered[node].first.clone(),
                id,
            }
        })
        .collect();
    nodes.sort_by(|left, right| left.id.cmp(&right.id));
    nodes
}

/// Every role but exit consumer, which is read off the loops' exits.
fn roles(validation: &Validation<'_>, node: usize) -> BTreeSet<TopologyRole> {
    let model = validation.model;
    let described = &model.nodes[node];
    let mut roles = BTreeSet::new();
    let mut add = |holds: bool, role| {
        if holds {
            roles.insert(role);
        }
    };
    add(
        described.kind == NodeKind::Summon && validation.ritual.entries.contains(&described.name),
        TopologyRole::RitualEntry,
    );
    add(described.entry_of.is_some(), TopologyRole::LoopEntry);
    add(
        model
            .loops
            .iter()
            .any(|item| item.entry != node && item.members.contains(&node)),
        TopologyRole::Member,
    );
    add(
        model.continuation_only[node],
        TopologyRole::ContinuationOnly,
    );
    add(
        model.member_loop[node].is_none()
            && model.scope[node].is_some()
            && described.kind != NodeKind::Exhaustion,
        TopologyRole::SideBranch,
    );
    add(described.template_of.is_some(), TopologyRole::Template);
    add(
        described.kind == NodeKind::Group
            || described
                .cohort
                .as_ref()
                .is_some_and(|cohort| !cohort.outcomes.is_empty()),
        TopologyRole::CohortGate,
    );
    // A lead-in is what a loop's first visit waits for in the visit around it.
    add(
        model.loops.iter().any(|item| {
            !item.members.contains(&node)
                && model.required[node][item.entry]
                && item.parent.is_none_or(|parent| {
                    model.scope[node].is_some_and(|scope| model.encloses(parent, scope))
                })
        }),
        TopologyRole::LeadIn,
    );
    roles
}

/// The outcome labels a Summon or cohort declares.
pub(super) fn declared_labels(validation: &Validation<'_>, node: usize) -> Vec<Name> {
    let described = &validation.model.nodes[node];
    match (described.kind, &described.cohort) {
        (_, Some(cohort)) => cohort.outcomes.keys().cloned().collect(),
        (NodeKind::Summon, None) => validation.ritual.summons[&described.name]
            .control
            .outcomes
            .iter()
            .flatten()
            .map(|(label, _)| label.clone())
            .collect(),
        _ => Vec::new(),
    }
}

fn outcomes(validation: &Validation<'_>, node: usize) -> Option<TopologyOutcomes> {
    let described = &validation.model.nodes[node];
    let labels = declared_labels(validation, node);
    if labels.is_empty() {
        return None;
    }
    let label_sets: BTreeSet<Vec<_>> = validation.alphabets.derived[&described.name]
        .iter()
        .filter(|result| result.disposition == Disposition::Resolved)
        .map(|result| result.labels.iter().cloned().collect())
        .collect();
    Some(TopologyOutcomes {
        labels,
        label_sets: label_sets.into_iter().collect(),
    })
}
