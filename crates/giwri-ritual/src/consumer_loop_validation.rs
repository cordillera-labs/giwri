//! Combined loop-forest, state-placement, and static-group checks.

use crate::{
    ConsumerGraph, ConsumerGraphError, ConsumerGraphNode, ConsumerLoopAnalysis,
    GroupAdmissionError, validate_group_admissions,
};
use giwri_grammar::{AdmissionValueSource, ConsumerRitual, Name};
use std::collections::{BTreeMap, BTreeSet};

/// A failure in the checks that require the classified loop skeleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerLoopValidationError {
    Graph(ConsumerGraphError),
    Group(GroupAdmissionError),
    StateOutsideLoop {
        entry: Name,
        state: Name,
    },
    InitialInsideLoop {
        entry: Name,
        state: Name,
        producer: Name,
    },
    PreviousOutsideLoop {
        entry: Name,
        state: Name,
        producer: Name,
    },
}

/// Run checks that depend on a loop forest and classified previous reads.
///
/// The caller must supply computed side-branch scopes and reachable bypasses;
/// this function does not infer them or prove continuation availability.
///
/// # Errors
///
/// Refuses invalid loop structure, state placement, and static group admission.
pub fn validate_consumer_loops(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    scopes: &BTreeMap<Name, Name>,
    bypassed: &BTreeSet<(Name, usize)>,
    alternative_limit: usize,
) -> Result<ConsumerLoopAnalysis, ConsumerLoopValidationError> {
    let analysis = graph
        .analyze_loops(scopes, bypassed)
        .map_err(ConsumerLoopValidationError::Graph)?;
    for (entry, summon) in &ritual.summons {
        for (state_name, state) in &summon.control.state {
            let entry_node = ConsumerGraphNode::Named(entry.clone());
            let member_loop = analysis
                .loops
                .iter()
                .find(|item| item.entry == entry_node)
                .ok_or_else(|| ConsumerLoopValidationError::StateOutsideLoop {
                    entry: entry.clone(),
                    state: state_name.clone(),
                })?;
            if let AdmissionValueSource::Slot(source) = &state.initial.source
                && member_loop
                    .members
                    .contains(&ConsumerGraphNode::Named(source.producer.clone()))
            {
                return Err(ConsumerLoopValidationError::InitialInsideLoop {
                    entry: entry.clone(),
                    state: state_name.clone(),
                    producer: source.producer.clone(),
                });
            }
            if let AdmissionValueSource::Slot(source) = &state.previous.source
                && !member_loop
                    .members
                    .contains(&ConsumerGraphNode::Named(source.producer.clone()))
            {
                return Err(ConsumerLoopValidationError::PreviousOutsideLoop {
                    entry: entry.clone(),
                    state: state_name.clone(),
                    producer: source.producer.clone(),
                });
            }
        }
    }
    validate_group_admissions(ritual, graph, &analysis.previous_inputs, alternative_limit)
        .map_err(ConsumerLoopValidationError::Group)?;
    Ok(analysis)
}
