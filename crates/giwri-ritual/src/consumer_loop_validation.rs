//! Combined loop-forest, state-placement, and static-group checks.

use crate::{
    ConsumerGraph, ConsumerGraphError, ConsumerLoopAnalysis, GroupAdmissionError,
    validate_group_admissions,
};
use giwri_grammar::{ConsumerRitual, Name};
use std::collections::{BTreeMap, BTreeSet};

/// A failure in the checks that require the classified loop skeleton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerLoopValidationError {
    Graph(ConsumerGraphError),
    Group(GroupAdmissionError),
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
    // State placement needs no check of its own: the loop analysis already
    // refuses state on a Summon that is not a budgeted loop entry, an
    // `initial` from inside the loop (a required cycle), and a `previous`
    // from outside it (a back producer outside the loop).
    validate_group_admissions(ritual, graph, &analysis.previous_inputs, alternative_limit)
        .map_err(ConsumerLoopValidationError::Group)?;
    Ok(analysis)
}
