//! Edges: one per dependency of the graph (§5.1).

use super::conditions::{graph_id, key};
use super::nodes::Ordered;
use super::{TopologyCondition, TopologyEdge, TopologyEdgeKind as Kind, TopologyTest, Validation};
use crate::ConsumerDependencyUse as Use;
use giwri_grammar::{BoundarySummon, ConsumerInputSource, Name};
use std::collections::BTreeMap;

/// Every edge in canonical order, and where the analysis's facts landed.
pub(super) struct Edges {
    pub(super) list: Vec<TopologyEdge>,
    /// The edge each authored input is read through, by (reader, input).
    pub(super) inputs: BTreeMap<(usize, usize), usize>,
    /// The loop each edge closes, by position.
    pub(super) closes: Vec<Option<usize>>,
}

/// One edge before merging, with where it came from.
struct Found {
    edge: TopologyEdge,
    closes: Option<usize>,
    input: Option<(usize, usize)>,
}

type Key = (
    String,
    String,
    Kind,
    Option<String>,
    bool,
    Option<Name>,
    Vec<u8>,
);

fn edge_key(edge: &TopologyEdge) -> Key {
    (
        edge.source.clone(),
        edge.target.clone(),
        edge.kind,
        edge.reads.clone(),
        edge.evidence,
        edge.state.clone(),
        key(edge.condition.as_slice()),
    )
}

fn plain(source: String, target: String, kind: Kind) -> TopologyEdge {
    TopologyEdge {
        source,
        target,
        kind,
        reads: None,
        evidence: false,
        state: None,
        condition: None,
        alternatives: Vec::new(),
        back_edge: false,
    }
}

pub(super) fn edges(validation: &Validation<'_>, ordered: &[Ordered]) -> Edges {
    let mut found = Vec::new();
    declared(validation, &mut found);
    restored_self_reads(validation, &mut found);
    conditioned(validation, ordered, &mut found);
    let mut merged: BTreeMap<Key, Found> = BTreeMap::new();
    let mut inputs = Vec::new();
    for one in found {
        let key = edge_key(&one.edge);
        if let Some(input) = one.input {
            inputs.push((input, key.clone()));
        }
        match merged.get_mut(&key) {
            Some(known) => known.edge.alternatives.extend(one.edge.alternatives),
            None => {
                merged.insert(key, one);
            }
        }
    }
    let positions: BTreeMap<&Key, usize> = merged.keys().zip(0..).collect();
    let inputs = inputs
        .iter()
        .map(|(input, key)| (*input, positions[key]))
        .collect();
    let (list, closes) = merged
        .into_values()
        .map(|mut one| {
            one.edge.alternatives.sort_unstable();
            one.edge.alternatives.dedup();
            (one.edge, one.closes)
        })
        .unzip();
    Edges {
        list,
        inputs,
        closes,
    }
}

/// The edges the dependency graph records, except the conditioned ones.
fn declared(validation: &Validation<'_>, found: &mut Vec<Found>) {
    let model = validation.model;
    let ritual = validation.ritual;
    let published: BTreeMap<&Name, String> = ritual
        .summons
        .iter()
        .filter_map(|(name, summon)| {
            let publish = summon.boundary.as_ref().and_then(BoundarySummon::publish)?;
            Some((name, publish.from.to_string()))
        })
        .collect();
    for (source, target, usage) in validation.graph.edges() {
        let reader = model.index_of(target);
        let mut edge = plain(graph_id(source), graph_id(target), Kind::Input);
        let mut closes = None;
        let mut input = None;
        let name = &model.nodes[reader].name;
        let control = ritual.summons.get(name).map(|summon| &summon.control);
        match usage {
            Use::Input { index, optional } => {
                let read = &model.nodes[reader].inputs[*index];
                edge.kind = match (read.previous, optional) {
                    (true, _) => Kind::PreviousVisitInput,
                    (false, true) => Kind::OptionalInput,
                    (false, false) => Kind::Input,
                };
                edge.back_edge = read.previous;
                closes = read.previous_loop.filter(|_| read.previous);
                input = Some((reader, *index));
                authored_read(validation, reader, *index, &mut edge);
            }
            Use::GuardedInput { index } => {
                edge.kind = Kind::GuardedInput;
                edge.condition = guard(validation, reader, *index);
                input = Some((reader, *index));
                authored_read(validation, reader, *index, &mut edge);
            }
            Use::InputGuard { index } => {
                edge.kind = Kind::InputGuard;
                edge.condition = guard(validation, reader, *index);
            }
            Use::Stdin => {
                edge.kind = Kind::Stdin;
                edge.reads = control
                    .and_then(|control| control.stdin.as_ref())
                    .map(|stdin| stdin.source.to_string());
            }
            Use::Publish => {
                edge.kind = Kind::Publish;
                edge.reads = published.get(name).cloned();
            }
            Use::Initial(state) | Use::Previous(state) => {
                let declared = control.and_then(|control| control.state.get(state));
                let previous = matches!(usage, Use::Previous(_));
                edge.kind = if previous {
                    Kind::Previous
                } else {
                    Kind::Initial
                };
                edge.reads = declared.map(|declared| {
                    if previous {
                        declared.previous.to_string()
                    } else {
                        declared.initial.to_string()
                    }
                });
                edge.state = Some(state.clone());
                edge.back_edge = previous;
                closes = model.nodes[reader].entry_of.filter(|_| previous);
            }
            Use::Collection => {
                edge.kind = Kind::Collection;
                edge.reads = ritual
                    .expansions
                    .get(name)
                    .map(|site| site.collection.to_string());
            }
            Use::Template => edge.kind = Kind::Template,
            Use::GatherSite => edge.kind = Kind::Gather,
            Use::CohortMember => edge.kind = Kind::CohortMember,
            Use::When | Use::Again | Use::Exhaustion => continue,
        }
        found.push(Found {
            edge,
            closes,
            input,
        });
    }
}

/// The reference an authored input reads.
fn authored_read(
    validation: &Validation<'_>,
    reader: usize,
    index: usize,
    edge: &mut TopologyEdge,
) {
    let name = &validation.model.nodes[reader].name;
    let read = &validation.ritual.summons[name].control.inputs[index];
    let (reads, evidence) = match &read.source {
        ConsumerInputSource::Semantic(path) => (path.to_string(), false),
        ConsumerInputSource::Evidence(slot) => (slot.to_string(), true),
    };
    edge.reads = Some(reads);
    edge.evidence = evidence;
}

/// The classifier label that selects a guarded input.
fn guard(validation: &Validation<'_>, reader: usize, index: usize) -> Option<TopologyCondition> {
    let (classifier, label) = validation.model.nodes[reader].inputs[index]
        .guard
        .as_ref()?;
    Some(TopologyCondition {
        producer: validation.id(*classifier),
        test: TopologyTest::Outcome {
            any_of: vec![label.clone()],
        },
    })
}

/// A Summon reading its own earlier visits names itself, which the graph
/// records as no edge. §5.1 counts it, as a back edge.
fn restored_self_reads(validation: &Validation<'_>, found: &mut Vec<Found>) {
    let model = validation.model;
    for (node, described) in model.nodes.iter().enumerate() {
        for (index, read) in described.inputs.iter().enumerate() {
            if read.previous && read.source.producer() == Some(node) {
                let id = validation.id(node);
                let mut edge = plain(id.clone(), id, Kind::PreviousVisitInput);
                edge.back_edge = true;
                authored_read(validation, node, index, &mut edge);
                found.push(Found {
                    edge,
                    closes: read.previous_loop,
                    input: Some((node, index)),
                });
            }
        }
    }
}

/// `when`, `again`, and exhaustion edges, one per condition and alternative.
fn conditioned(validation: &Validation<'_>, ordered: &[Ordered], found: &mut Vec<Found>) {
    let model = validation.model;
    for (node, alternatives) in ordered.iter().enumerate() {
        let target = validation.id(node);
        let mut add = |target: &str,
                       kind: Kind,
                       condition: &TopologyCondition,
                       position: usize,
                       closes: Option<usize>| {
            let mut edge = plain(condition.producer.clone(), target.to_owned(), kind);
            edge.condition = Some(condition.clone());
            edge.alternatives = vec![position];
            edge.back_edge = closes.is_some();
            found.push(Found {
                edge,
                closes,
                input: None,
            });
        };
        for (position, alternative) in alternatives.first.iter().enumerate() {
            for condition in &alternative.conditions {
                add(&target, Kind::When, condition, position, None);
            }
        }
        if let Some(item) = model.nodes[node].entry_of {
            let exhaustion = validation.id(model.loops[item].exhaustion);
            for (position, alternative) in alternatives.again.iter().enumerate() {
                for condition in &alternative.conditions {
                    add(&target, Kind::Again, condition, position, Some(item));
                    add(&exhaustion, Kind::Exhaustion, condition, position, None);
                }
            }
        }
    }
}
