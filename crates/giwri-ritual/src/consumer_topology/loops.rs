//! Loops: their members, back edges, decisions, exits, and side branches.

use super::edges::Edges;
use super::nodes::Ordered;
use super::{TopologyAnchor, TopologyExit, TopologyLoop, Validation};
use crate::admission_guardrails::exit_anchors;
use crate::admission_model::NodeKind;
use std::collections::BTreeMap;

pub(super) fn loops(
    validation: &Validation<'_>,
    ordered: &[Ordered],
    edges: &Edges,
) -> Vec<TopologyLoop> {
    let model = validation.model;
    let budgets = crate::validate_loop_budgets(validation.ritual).unwrap_or_default();
    let arguments: BTreeMap<_, _> = validation
        .ritual
        .summons
        .iter()
        .filter_map(|(name, summon)| {
            let budget = summon.control.max_visits.as_ref()?;
            Some((name, &budget.argument))
        })
        .collect();
    let exits = exits(validation, ordered);
    let mut loops: Vec<TopologyLoop> = model
        .loops
        .iter()
        .enumerate()
        .map(|(item, described)| {
            let entry = validation.entry(item);
            TopologyLoop {
                parent: described.parent.map(|parent| validation.entry(parent)),
                order: order(validation, item),
                members: validation.ids(described.members.iter().copied()),
                back_edges: (0..edges.closes.len())
                    .filter(|&edge| edges.closes[edge] == Some(item))
                    .collect(),
                budget_argument: arguments[&entry].clone(),
                budget_maximum: budgets[&entry],
                again: ordered[described.entry].again.clone(),
                exits: exits.get(&item).cloned().unwrap_or_default(),
                continuation_only: validation.ids((0..model.nodes.len()).filter(|&node| {
                    model.continuation_only[node] && model.member_loop[node] == Some(item)
                })),
                side_branches: validation.ids((0..model.nodes.len()).filter(|&node| {
                    model.member_loop[node].is_none()
                        && model.scope[node] == Some(item)
                        && model.nodes[node].kind != NodeKind::Exhaustion
                })),
                entry,
            }
        })
        .collect();
    loops.sort_by(|left, right| left.entry.cmp(&right.entry));
    loops
}

/// How many siblings precede a loop: some member of theirs precedes some
/// member of its, which the forest requires of one of every two siblings.
fn order(validation: &Validation<'_>, item: usize) -> usize {
    let model = validation.model;
    let loops = &model.loops;
    (0..loops.len())
        .filter(|&other| other != item && loops[other].parent == loops[item].parent)
        .filter(|&other| {
            loops[other].members.iter().any(|&before| {
                loops[item]
                    .members
                    .iter()
                    .any(|&after| model.precedes[before][after])
            })
        })
        .count()
}

/// The exits of every loop: nodes outside it admitted on its facts, less
/// the side branches its visits hold.
fn exits(validation: &Validation<'_>, ordered: &[Ordered]) -> BTreeMap<usize, Vec<TopologyExit>> {
    let model = validation.model;
    let mut found: BTreeMap<usize, BTreeMap<(String, usize), TopologyExit>> = BTreeMap::new();
    for (node, alternatives) in ordered.iter().enumerate() {
        for (authored, anchor, item) in exit_anchors(model, node) {
            if model.holds(item, node) {
                continue;
            }
            let alternative = alternatives.first_position[authored];
            let claimant = validation.id(node);
            let anchor_id = validation.id(anchor);
            let exit = found
                .entry(item)
                .or_default()
                .entry((claimant.clone(), alternative))
                .or_insert_with(|| TopologyExit {
                    claimant,
                    alternative,
                    anchors: Vec::new(),
                    reaches_continuation: model.reaches_continuation(node, item),
                });
            exit.anchors.push(TopologyAnchor {
                conditions: alternatives.first[alternative]
                    .conditions
                    .iter()
                    .filter(|condition| condition.producer == anchor_id)
                    .cloned()
                    .collect(),
                node: anchor_id,
            });
        }
    }
    found
        .into_iter()
        .map(|(item, exits)| {
            let exits = exits
                .into_values()
                .map(|mut exit| {
                    exit.anchors
                        .sort_by(|left, right| left.node.cmp(&right.node));
                    exit
                })
                .collect();
            (item, exits)
        })
        .collect()
}
