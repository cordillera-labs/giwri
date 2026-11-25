//! Frontier computation over a validated acyclic dependency skeleton.

use std::collections::{BTreeMap, BTreeSet};

/// Why a proposed skeleton or a requirement set cannot be analyzed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkeletonError<N> {
    UnknownNode(N),
    /// The node precedes itself.
    Cycle(N),
}

/// The two distinct frontiers of an `again` alternative.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgainFrontiers<N> {
    pub admission: BTreeSet<N>,
    pub decision: BTreeSet<N>,
}

/// Reachability in the acyclic skeleton; back-edge dependencies are omitted by
/// the caller before construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionSkeleton<N> {
    pub(crate) descendants: BTreeMap<N, BTreeSet<N>>,
}

impl<N: Ord + Clone> AdmissionSkeleton<N> {
    /// Construct a skeleton and prove it is acyclic.
    ///
    /// # Errors
    ///
    /// Refuses edges naming undeclared nodes and cycles, including self-edges.
    pub fn new(nodes: BTreeSet<N>, edges: &[(N, N)]) -> Result<Self, SkeletonError<N>> {
        let mut adjacency: BTreeMap<N, BTreeSet<N>> = nodes
            .iter()
            .cloned()
            .map(|n| (n, BTreeSet::new()))
            .collect();
        for (source, target) in edges {
            if !nodes.contains(target) {
                return Err(SkeletonError::UnknownNode(target.clone()));
            }
            let Some(successors) = adjacency.get_mut(source) else {
                return Err(SkeletonError::UnknownNode(source.clone()));
            };
            successors.insert(target.clone());
        }
        let mut descendants = BTreeMap::new();
        for node in nodes {
            let mut reached = BTreeSet::new();
            let mut pending = vec![node.clone()];
            while let Some(current) = pending.pop() {
                if let Some(next) = adjacency.get(&current) {
                    for successor in next {
                        if reached.insert(successor.clone()) {
                            pending.push(successor.clone());
                        }
                    }
                }
            }
            if reached.contains(&node) {
                return Err(SkeletonError::Cycle(node));
            }
            descendants.insert(node, reached);
        }
        Ok(Self { descendants })
    }

    /// Compute a continuation's admission frontier and atom-only decision point.
    /// `other_requirements` includes required current inputs and previous state
    /// sources; optional and previous-visit inputs do not belong there.
    ///
    /// # Errors
    ///
    /// Refuses any requirement not present in the skeleton.
    pub fn again_frontiers(
        &self,
        atoms: &BTreeSet<N>,
        other_requirements: &BTreeSet<N>,
    ) -> Result<AgainFrontiers<N>, SkeletonError<N>> {
        let requirements = atoms.union(other_requirements).cloned().collect();
        Ok(AgainFrontiers {
            admission: self.frontier(&requirements)?,
            decision: self.frontier(atoms)?,
        })
    }

    /// Requirements that are not strict ancestors of another requirement.
    ///
    /// # Errors
    ///
    /// Refuses a requirement not present in the skeleton.
    pub fn frontier(&self, requirements: &BTreeSet<N>) -> Result<BTreeSet<N>, SkeletonError<N>> {
        let mut frontier = BTreeSet::new();
        for requirement in requirements {
            let Some(descendants) = self.descendants.get(requirement) else {
                return Err(SkeletonError::UnknownNode(requirement.clone()));
            };
            if descendants.is_disjoint(requirements) {
                frontier.insert(requirement.clone());
            }
        }
        Ok(frontier)
    }
}
