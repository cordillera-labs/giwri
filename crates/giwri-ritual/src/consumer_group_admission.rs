//! Co-admission and ordering checks for static concurrency groups.

use crate::{
    AdmissionSkeleton, ConsumerDependencySource, ConsumerDependencyUse, ConsumerGraph,
    ConsumerGraphError, ConsumerGraphNode, consumer_dependencies, normalize_authored_admission,
};
use giwri_grammar::{AdmissionAtom, AdmissionValueSource, ConsumerControl, ConsumerRitual, Name};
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
    pub atoms: Vec<AdmissionAtom>,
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
        let control = &summon.control;
        let first = alternatives(name, control, &skeleton, previous_inputs, limit, false)?;
        let again = if control.again.is_some() {
            alternatives(name, control, &skeleton, previous_inputs, limit, true)?
        } else {
            Vec::new()
        };
        result.insert(name.clone(), ConsumerAdmissions { first, again });
    }
    for (name, site) in &ritual.expansions {
        if limit == 0 {
            return Err(GroupAdmissionError::AlternativeLimit {
                member: name.clone(),
            });
        }
        let requirements =
            BTreeSet::from([ConsumerGraphNode::Named(site.collection.producer.clone())]);
        let frontier = skeleton
            .frontier(&requirements)
            .map_err(|error| GroupAdmissionError::Graph(ConsumerGraphError::Skeleton(error)))?;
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
                &summon.control,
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
    control: &ConsumerControl,
    skeleton: &AdmissionSkeleton<ConsumerGraphNode>,
    previous_inputs: &BTreeSet<(Name, usize)>,
    limit: usize,
    continuing: bool,
) -> Result<Vec<ConsumerAdmissionAlternative>, GroupAdmissionError> {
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
    let requirements: BTreeSet<_> = consumer_dependencies(control)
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
                ConsumerDependencyUse::GuardedInput { .. } => false,
                ConsumerDependencyUse::InputGuard { .. } => true,
                ConsumerDependencyUse::Stdin => true,
                ConsumerDependencyUse::Initial(_) => !continuing && control.max_visits.is_some(),
                ConsumerDependencyUse::Previous(_) => continuing,
                _ => false,
            };
            if !required {
                return None;
            }
            match dependency.source {
                ConsumerDependencySource::Node(name) if &name != member || state_source => {
                    Some(ConsumerGraphNode::Named(name))
                }
                ConsumerDependencySource::Exhaustion(name) => {
                    Some(ConsumerGraphNode::Exhaustion(name))
                }
                _ => None,
            }
        })
        .collect();
    alternatives
        .into_iter()
        .map(|atoms| {
            let mut all = requirements.clone();
            all.extend(atoms.iter().filter_map(atom_node));
            let frontier = skeleton
                .frontier(&all)
                .map_err(|error| GroupAdmissionError::Graph(ConsumerGraphError::Skeleton(error)))?;
            let decision_point = if continuing {
                skeleton
                    .frontier(&atoms.iter().filter_map(atom_node).collect())
                    .map_err(|error| {
                        GroupAdmissionError::Graph(ConsumerGraphError::Skeleton(error))
                    })?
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

pub(crate) fn atom_node(atom: &AdmissionAtom) -> Option<ConsumerGraphNode> {
    match atom {
        AdmissionAtom::Outcome { producer, .. } | AdmissionAtom::Disposition { producer, .. } => {
            Some(ConsumerGraphNode::Named(producer.clone()))
        }
        AdmissionAtom::Exhausted(name) => Some(ConsumerGraphNode::Exhaustion(name.clone())),
        AdmissionAtom::Value { path, .. } => match &path.source {
            AdmissionValueSource::Slot(slot) => {
                Some(ConsumerGraphNode::Named(slot.producer.clone()))
            }
            AdmissionValueSource::Disposition(name)
            | AdmissionValueSource::State { entry: name, .. }
            | AdmissionValueSource::Iteration { entry: name, .. } => {
                Some(ConsumerGraphNode::Named(name.clone()))
            }
            AdmissionValueSource::Invocation(_)
            | AdmissionValueSource::ProjectCapture
            | AdmissionValueSource::ExpansionItem => None,
        },
    }
}
