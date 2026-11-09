//! Greatest-fixpoint solver for optional-input causal deliverability.

use std::collections::{BTreeSet, VecDeque};

use crate::ConsumerGraphNode;
use giwri_grammar::Name;
use std::collections::BTreeMap;

/// One causal dependency edge. `candidate` identifies an optional input edge
/// participating in the fixpoint; other optional or required edges stay in the
/// graph unless the caller includes them as candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndeliverableEdge<N> {
    pub source: N,
    pub target: N,
    pub candidate: Option<usize>,
}

/// The anchor facts a candidate producer must be able to reach through causal
/// history for this optional input to be deliverable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndeliverableCandidate<N> {
    /// Identifier shared with [`UndeliverableEdge::candidate`].
    pub edge: usize,
    pub producer: N,
    /// Any one anchor suffices, matching alternative admission anchors.
    pub anchors: BTreeSet<N>,
    /// A bypassed previous-visit read whose producer is upstream in the
    /// required skeleton is available in the current visit as well.
    pub deliverable_in_current_visit: bool,
}

/// The graph projection consumed by [`find_undeliverable_inputs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndeliverableAnalysisInputs {
    pub edges: Vec<UndeliverableEdge<ConsumerGraphNode>>,
    pub candidates: Vec<UndeliverableCandidate<ConsumerGraphNode>>,
    /// Stable candidate ID to authored consumer/input index. IDs are assigned
    /// by consumer-name order, then input order, so refused IDs can be mapped
    /// to located diagnostics without reproducing private extraction details.
    pub candidate_locations: BTreeMap<usize, (Name, usize)>,
}

/// Find optional input edges whose producer cannot be found in causal history.
///
/// The caller constructs candidate anchor sets from the control graph:
/// previous-visit candidates use the loop entry's `again`/`previous` sources;
/// other candidates use the reader's required dependency sources. A candidate
/// is removed only when its producer reaches none of those anchors after
/// excluding itself and already-removed candidates. Removal is iterated to a
/// greatest fixpoint so one undeliverable optional edge cannot justify another.
///
/// The caller must ensure every candidate ID uniquely identifies exactly one
/// edge, that edge's source equals the candidate's `producer`, and that the
/// candidate's `anchors` and `deliverable_in_current_visit` were derived from
/// the matching graph analyses. This solver does not verify those facts; a
/// mismatched edge, anchor set, or bypass classification can change its answer.
///
/// Template inputs are outside this helper's contract and must not be supplied
/// as candidates. Current-visit bypass deliverability is represented by
/// `deliverable_in_current_visit`.
#[must_use]
pub fn find_undeliverable_inputs<N: Clone + Ord>(
    edges: &[UndeliverableEdge<N>],
    candidates: &[UndeliverableCandidate<N>],
) -> BTreeSet<usize> {
    let mut gone = BTreeSet::new();
    loop {
        let mut grew = false;
        for candidate in candidates {
            if candidate.deliverable_in_current_visit || gone.contains(&candidate.edge) {
                continue;
            }
            let mut reachable = BTreeSet::from([candidate.producer.clone()]);
            let mut pending = VecDeque::from([candidate.producer.clone()]);
            while let Some(node) = pending.pop_front() {
                for edge in edges.iter().filter(|edge| {
                    edge.candidate != Some(candidate.edge)
                        && !edge.candidate.is_some_and(|id| gone.contains(&id))
                        && edge.source == node
                }) {
                    if reachable.insert(edge.target.clone()) {
                        pending.push_back(edge.target.clone());
                    }
                }
            }
            if !candidate.anchors.contains(&candidate.producer)
                && !candidate
                    .anchors
                    .iter()
                    .any(|anchor| reachable.contains(anchor))
            {
                gone.insert(candidate.edge);
                grew = true;
            }
        }
        if !grew {
            return gone;
        }
    }
}
