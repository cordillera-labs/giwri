//! Exact-reuse restrictions for feedback loops.

use crate::{
    ConsumerDependencySource, ConsumerDependencyUse, ConsumerGraph, ConsumerGraphError,
    ConsumerGraphNode, ConsumerLoopAnalysis, consumer_dependencies,
};
use giwri_grammar::{
    AdmissionPredicate, AdmissionValueSource, ConsumerInputSource, ConsumerRitual, IterationField,
    Name, ReusePolicy,
};
use std::collections::BTreeSet;

/// A reuse restriction cannot be proven or has been violated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExactReuseError {
    Graph(ConsumerGraphError),
    InvalidConditionalInput { consumer: Name, index: usize },
    WithoutVaryingInput { member: Name, entry: Name },
}

/// Refuse exact reuse when it feeds a loop's continuation without a varying input.
///
/// `conditional_previous` must come from reachable-state analysis: it names
/// classified previous inputs whose producer is not admitted under every
/// continuation alternative. Passing an incomplete set can miss a refusal.
///
/// # Errors
///
/// Refuses invalid classification facts, invalid skeletons, and exact-reuse
/// members that feed continuation without a qualifying varying input.
pub fn validate_exact_reuse(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    analysis: &ConsumerLoopAnalysis,
    conditional_previous: &BTreeSet<(Name, usize)>,
) -> Result<(), ExactReuseError> {
    if let Some((consumer, index)) = conditional_previous
        .iter()
        .find(|item| !analysis.previous_inputs.contains(*item))
    {
        return Err(ExactReuseError::InvalidConditionalInput {
            consumer: consumer.clone(),
            index: *index,
        });
    }
    let required = graph.required_skeleton().map_err(ExactReuseError::Graph)?;
    for (member, summon) in &ritual.summons {
        if summon.reuse != Some(ReusePolicy::Exact) {
            continue;
        }
        let member_node = ConsumerGraphNode::Named(member.clone());
        let Some(loop_) = analysis
            .loops
            .iter()
            .filter(|loop_| loop_.members.contains(&member_node))
            .min_by_key(|loop_| loop_.members.len())
        else {
            continue;
        };
        let ConsumerGraphNode::Named(entry) = &loop_.entry else {
            continue;
        };
        let Some(again) = ritual
            .summons
            .get(entry)
            .and_then(|summon| summon.control.again.as_ref())
        else {
            continue;
        };
        let mut feeders = BTreeSet::new();
        predicate_nodes(again, &mut feeders);
        loop {
            let before = feeders.len();
            for node in feeders.clone() {
                let ConsumerGraphNode::Named(name) = node else {
                    continue;
                };
                let Some(summon) = ritual.summons.get(&name) else {
                    continue;
                };
                for dependency in consumer_dependencies(&summon.control) {
                    if dependency.usage != ConsumerDependencyUse::When {
                        continue;
                    }
                    let source = match dependency.source {
                        ConsumerDependencySource::Node(name) => ConsumerGraphNode::Named(name),
                        ConsumerDependencySource::Exhaustion(name) => {
                            ConsumerGraphNode::Exhaustion(name)
                        }
                        ConsumerDependencySource::ExpansionItem => continue,
                    };
                    if loop_.members.contains(&source) {
                        feeders.insert(source);
                    }
                }
            }
            if feeders.len() == before {
                break;
            }
        }
        let feeds = feeders.contains(&member_node)
            || feeders.iter().any(|feeder| {
                loop_.members.contains(feeder)
                    && required
                        .descendants
                        .get(&member_node)
                        .is_some_and(|nodes| nodes.contains(feeder))
            });
        if !feeds {
            continue;
        }
        let varies = summon.control.inputs.iter().enumerate().any(|(index, input)| {
            (analysis.previous_inputs.contains(&(member.clone(), index)) && !conditional_previous.contains(&(member.clone(), index)))
                || matches!(&input.source, ConsumerInputSource::Semantic(path) if varies_with_entry(&path.source, entry))
        }) || summon.control.stdin.as_ref().is_some_and(|stdin| varies_with_entry(&stdin.source.source, entry));
        if !varies {
            return Err(ExactReuseError::WithoutVaryingInput {
                member: member.clone(),
                entry: entry.clone(),
            });
        }
    }
    Ok(())
}

fn varies_with_entry(source: &AdmissionValueSource, entry: &Name) -> bool {
    matches!(source, AdmissionValueSource::State { entry: source, .. } | AdmissionValueSource::Iteration { entry: source, field: IterationField::Number } if source == entry)
}

fn predicate_nodes(predicate: &AdmissionPredicate, out: &mut BTreeSet<ConsumerGraphNode>) {
    match predicate {
        AdmissionPredicate::Atom(atom) => {
            if let Some(node) = crate::consumer_group_admission::atom_node(atom) {
                out.insert(node);
            }
        }
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            for child in children {
                predicate_nodes(child, out);
            }
        }
    }
}
