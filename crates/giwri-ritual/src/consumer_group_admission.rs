//! Co-admission and ordering checks for static concurrency groups.

use crate::{
    AdmissionCondition, AdmissionSkeleton, ConsumerDependencySource, ConsumerDependencyUse,
    ConsumerGraph, ConsumerGraphError, ConsumerGraphNode, normalize_authored_admission,
    summon_dependencies,
};
use giwri_grammar::{ConsumerRitual, ConsumerSummon, Name};
use std::collections::{BTreeMap, BTreeSet};

/// A failure to prove that a static group is admitted together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupAdmissionError {
    Graph(ConsumerGraphError),
    AlternativeLimit {
        member: Name,
    },
    DifferentAdmission {
        group: Name,
        first: Name,
        second: Name,
    },
    MemberAncestor {
        group: Name,
        first: Name,
        second: Name,
    },
}

/// One normalized alternative and its causal requirements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerAdmissionAlternative {
    pub atoms: Vec<AdmissionCondition>,
    pub requirements: BTreeSet<ConsumerGraphNode>,
    pub frontier: BTreeSet<ConsumerGraphNode>,
    /// Empty for first-visit admissions; atom-only frontier for continuations.
    pub decision_point: BTreeSet<ConsumerGraphNode>,
}

/// First-visit and continuation alternatives of one Summon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerAdmissions {
    pub first: Vec<ConsumerAdmissionAlternative>,
    pub again: Vec<ConsumerAdmissionAlternative>,
}

/// Compile non-template Summon and Expansion-site admission alternatives.
///
/// # Errors
///
/// Refuses an invalid skeleton or an alternative expansion over the limit.
pub fn compile_consumer_admissions(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    previous_inputs: &BTreeSet<(Name, usize)>,
    limit: usize,
) -> Result<BTreeMap<Name, ConsumerAdmissions>, GroupAdmissionError> {
    let skeleton = graph
        .skeleton(previous_inputs)
        .map_err(GroupAdmissionError::Graph)?;
    let mut result = BTreeMap::new();
    for (name, summon) in &ritual.summons {
        if ritual
            .expansions
            .values()
            .any(|site| &site.template == name)
        {
            continue;
        }
        let first = alternatives(name, summon, &skeleton, previous_inputs, limit, false)?;
        let again = if summon.control.again.is_some() {
            alternatives(name, summon, &skeleton, previous_inputs, limit, true)?
        } else {
            Vec::new()
        };
        result.insert(name.clone(), ConsumerAdmissions { first, again });
    }
    // A site admits on one unconditional alternative, so it needs no limit
    // check of its own: a ritual with a site has an ordinary Summon, which
    // the loop above already measured against `limit`.
    for (name, site) in &ritual.expansions {
        let requirements =
            BTreeSet::from([ConsumerGraphNode::Named(site.collection.producer.clone())]);
        let frontier = skeleton
            .frontier(&requirements)
            .map_err(ConsumerGraphError::Skeleton)
            .map_err(GroupAdmissionError::Graph)?;
        result.insert(
            name.clone(),
            ConsumerAdmissions {
                first: vec![ConsumerAdmissionAlternative {
                    atoms: Vec::new(),
                    requirements,
                    frontier,
                    decision_point: BTreeSet::new(),
                }],
                again: Vec::new(),
            },
        );
    }
    Ok(result)
}

/// Check static group members against the classified final skeleton.
///
/// This does not perform reachable-state, scope, or continuation-only checks.
///
/// # Errors
///
/// Returns a skeleton, normalization, ordering, or co-admission refusal.
pub fn validate_group_admissions(
    ritual: &ConsumerRitual,
    graph: &ConsumerGraph,
    previous_inputs: &BTreeSet<(Name, usize)>,
    alternative_limit: usize,
) -> Result<(), GroupAdmissionError> {
    let skeleton = graph
        .skeleton(previous_inputs)
        .map_err(GroupAdmissionError::Graph)?;
    for (group_name, group) in &ritual.groups {
        if group
            .members
            .iter()
            .any(|name| ritual.expansions.contains_key(name))
        {
            continue;
        }
        let mut first: Option<(&Name, Vec<ConsumerAdmissionAlternative>)> = None;
        for member in &group.members {
            let Some(summon) = ritual.summons.get(member) else {
                return Err(GroupAdmissionError::Graph(ConsumerGraphError::UnknownNode(
                    ConsumerGraphNode::Named(member.clone()),
                )));
            };
            for other in &group.members {
                let node = ConsumerGraphNode::Named(member.clone());
                if skeleton.descendants.get(&node).is_some_and(|descendants| {
                    descendants.contains(&ConsumerGraphNode::Named(other.clone()))
                }) {
                    return Err(GroupAdmissionError::MemberAncestor {
                        group: group_name.clone(),
                        first: member.clone(),
                        second: other.clone(),
                    });
                }
            }
            let alternatives = alternatives(
                member,
                summon,
                &skeleton,
                previous_inputs,
                alternative_limit,
                false,
            )?;
            if let Some((first_name, first_alternatives)) = &first {
                if first_alternatives != &alternatives {
                    return Err(GroupAdmissionError::DifferentAdmission {
                        group: group_name.clone(),
                        first: (*first_name).clone(),
                        second: member.clone(),
                    });
                }
            } else {
                first = Some((member, alternatives));
            }
        }
    }
    Ok(())
}

fn alternatives(
    member: &Name,
    summon: &ConsumerSummon,
    skeleton: &AdmissionSkeleton<ConsumerGraphNode>,
    previous_inputs: &BTreeSet<(Name, usize)>,
    limit: usize,
    continuing: bool,
) -> Result<Vec<ConsumerAdmissionAlternative>, GroupAdmissionError> {
    let control = &summon.control;
    let when = if continuing {
        control.again.clone()
    } else {
        control.effective_when()
    };
    let alternatives = if let Some(predicate) = when {
        normalize_authored_admission(&predicate, limit).map_err(|_| {
            GroupAdmissionError::AlternativeLimit {
                member: member.clone(),
            }
        })?
    } else {
        if limit == 0 {
            return Err(GroupAdmissionError::AlternativeLimit {
                member: member.clone(),
            });
        }
        vec![Vec::new()]
    };
    let requirements: BTreeSet<_> = summon_dependencies(summon)
        .into_iter()
        .filter_map(|dependency| {
            let state_source = matches!(
                dependency.usage,
                ConsumerDependencyUse::Initial(_) | ConsumerDependencyUse::Previous(_)
            );
            let required = match dependency.usage {
                ConsumerDependencyUse::Input { index, optional } => {
                    !optional && !previous_inputs.contains(&(member.clone(), index))
                }
                ConsumerDependencyUse::InputGuard { .. }
                | ConsumerDependencyUse::Stdin
                | ConsumerDependencyUse::Publish => true,
                ConsumerDependencyUse::Initial(_) => !continuing && control.max_visits.is_some(),
                ConsumerDependencyUse::Previous(_) => continuing,
                _ => false,
            };
            if !required {
                return None;
            }
            match dependency.source {
                // No requirement here names an exhaustion: only `when` and
                // `again` can, and an input guard must name a classifier
                // outcome, which predicate validation enforces.
                ConsumerDependencySource::Node(name) if &name != member || state_source => {
                    Some(ConsumerGraphNode::Named(name))
                }
                _ => None,
            }
        })
        .collect();
    alternatives
        .into_iter()
        .map(|atoms| {
            let mut all = requirements.clone();
            all.extend(atoms.iter().filter_map(AdmissionCondition::node));
            let frontier = skeleton
                .frontier(&all)
                .map_err(ConsumerGraphError::Skeleton)
                .map_err(GroupAdmissionError::Graph)?;
            let decision_point = if continuing {
                skeleton
                    .frontier(&atoms.iter().filter_map(AdmissionCondition::node).collect())
                    .map_err(ConsumerGraphError::Skeleton)
                    .map_err(GroupAdmissionError::Graph)?
            } else {
                BTreeSet::new()
            };
            Ok(ConsumerAdmissionAlternative {
                atoms,
                requirements: all,
                frontier,
                decision_point,
            })
        })
        .collect()
}
