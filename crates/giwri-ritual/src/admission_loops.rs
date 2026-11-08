//! Loop membership and nesting over the declared acyclic skeleton.

use crate::AdmissionSkeleton;
use std::collections::BTreeSet;

/// A loop entry and the producers of its declared back-edge dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopDeclaration<N> {
    pub entry: N,
    pub back_producers: BTreeSet<N>,
}

/// One computed loop. Parent is the enclosing loop entry, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionLoop<N> {
    pub entry: N,
    pub members: BTreeSet<N>,
    pub parent: Option<N>,
}

/// A structural violation that prevents constructing the loop forest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopForestError<N> {
    UnknownNode(N),
    InconsistentSkeletons,
    DuplicateEntry(N),
    NoBackDependency { entry: N },
    BackProducerOutside { entry: N, producer: N },
    Overlapping { first: N, second: N },
    ParallelSiblings { first: N, second: N },
}

/// Compute path membership, close it under nesting, and reject overlapping or
/// parallel sibling loops. This convenience form is valid only when the
/// final skeleton contains no optional input edges; otherwise use
/// [`compute_loop_forest_from_skeletons`]. Exhaustion nodes are supplied
/// separately because they are skeleton nodes but cannot be loop members.
///
/// # Errors
///
/// Refuses unknown nodes, duplicate entries, missing or unreachable back-edge
/// dependencies, non-nested overlap, and unordered siblings.
pub fn compute_loop_forest<N: Ord + Clone>(
    skeleton: &AdmissionSkeleton<N>,
    declarations: &[LoopDeclaration<N>],
    exhaustion_nodes: &BTreeSet<N>,
) -> Result<Vec<AdmissionLoop<N>>, LoopForestError<N>> {
    compute_loop_forest_from_skeletons(skeleton, skeleton, declarations, exhaustion_nodes)
}

/// Compute membership using the required skeleton (all optional input edges
/// removed), while checking back producers and sibling ordering against the
/// final skeleton. Both graphs must contain the same nodes, and every required
/// path must be present in the final skeleton.
///
/// # Errors
///
/// Refuses inconsistent skeletons or any structural loop violation.
pub fn compute_loop_forest_from_skeletons<N: Ord + Clone>(
    required: &AdmissionSkeleton<N>,
    skeleton: &AdmissionSkeleton<N>,
    declarations: &[LoopDeclaration<N>],
    exhaustion_nodes: &BTreeSet<N>,
) -> Result<Vec<AdmissionLoop<N>>, LoopForestError<N>> {
    check_skeletons(required, skeleton)?;
    let member_reaches = |from: &N, to: &N| {
        required
            .descendants
            .get(from)
            .is_some_and(|descendants| descendants.contains(to))
    };
    let reaches = |from: &N, to: &N| {
        skeleton
            .descendants
            .get(from)
            .is_some_and(|descendants| descendants.contains(to))
    };
    let mut entries = BTreeSet::new();
    let mut loops = Vec::new();
    for declaration in declarations {
        let entry = &declaration.entry;
        if !skeleton.descendants.contains_key(entry) {
            return Err(LoopForestError::UnknownNode(entry.clone()));
        }
        if !entries.insert(entry.clone()) {
            return Err(LoopForestError::DuplicateEntry(entry.clone()));
        }
        if declaration.back_producers.is_empty() {
            return Err(LoopForestError::NoBackDependency {
                entry: entry.clone(),
            });
        }
        for producer in &declaration.back_producers {
            if !skeleton.descendants.contains_key(producer) {
                return Err(LoopForestError::UnknownNode(producer.clone()));
            }
            if producer != entry && !reaches(entry, producer) {
                return Err(LoopForestError::BackProducerOutside {
                    entry: entry.clone(),
                    producer: producer.clone(),
                });
            }
        }
        let mut members = BTreeSet::from([entry.clone()]);
        for node in skeleton.descendants.keys() {
            if !exhaustion_nodes.contains(node)
                && (node == entry || member_reaches(entry, node))
                && declaration
                    .back_producers
                    .iter()
                    .any(|back| node == back || member_reaches(node, back))
            {
                members.insert(node.clone());
            }
        }
        loops.push(AdmissionLoop {
            entry: entry.clone(),
            members,
            parent: None,
        });
    }
    close_nested_membership(&mut loops);
    check_overlap(&loops)?;
    for i in 0..loops.len() {
        let parent = (0..loops.len())
            .filter(|&j| {
                i != j
                    && loops[i].members.len() < loops[j].members.len()
                    && loops[i].members.is_subset(&loops[j].members)
            })
            .min_by_key(|&j| loops[j].members.len());
        loops[i].parent = parent.map(|j| loops[j].entry.clone());
    }
    for i in 0..loops.len() {
        for j in i + 1..loops.len() {
            if loops[i].parent != loops[j].parent {
                continue;
            }
            let ordered = |a: usize, b: usize| {
                loops[a]
                    .members
                    .iter()
                    .any(|x| loops[b].members.iter().any(|y| reaches(x, y)))
            };
            if !ordered(i, j) && !ordered(j, i) {
                return Err(LoopForestError::ParallelSiblings {
                    first: loops[i].entry.clone(),
                    second: loops[j].entry.clone(),
                });
            }
        }
    }
    Ok(loops)
}

fn check_overlap<N: Ord + Clone>(loops: &[AdmissionLoop<N>]) -> Result<(), LoopForestError<N>> {
    for i in 0..loops.len() {
        for j in i + 1..loops.len() {
            let a = &loops[i].members;
            let b = &loops[j].members;
            if !a.is_disjoint(b) && !a.is_subset(b) && !b.is_subset(a) {
                return Err(LoopForestError::Overlapping {
                    first: loops[i].entry.clone(),
                    second: loops[j].entry.clone(),
                });
            }
        }
    }
    Ok(())
}

fn check_skeletons<N: Ord + Clone>(
    required: &AdmissionSkeleton<N>,
    skeleton: &AdmissionSkeleton<N>,
) -> Result<(), LoopForestError<N>> {
    if required.descendants.len() != skeleton.descendants.len()
        || required.descendants.iter().any(|(node, required_paths)| {
            skeleton
                .descendants
                .get(node)
                .is_none_or(|paths| !required_paths.is_subset(paths))
        })
    {
        return Err(LoopForestError::InconsistentSkeletons);
    }
    Ok(())
}

fn close_nested_membership<N: Ord + Clone>(loops: &mut [AdmissionLoop<N>]) {
    loop {
        let mut grew = false;
        for i in 0..loops.len() {
            for j in 0..loops.len() {
                if i != j && loops[i].members.contains(&loops[j].entry) {
                    let nested = loops[j].members.clone();
                    let old_len = loops[i].members.len();
                    loops[i].members.extend(nested);
                    grew |= loops[i].members.len() != old_len;
                }
            }
        }
        if !grew {
            break;
        }
    }
}
