//! Assembly of Summon dependencies into the required and final skeletons.

use crate::{
    AdmissionLoop, AdmissionSkeleton, ConsumerDependencySource, ConsumerDependencyUse,
    LoopDeclaration, LoopForestError, SkeletonError, compute_loop_forest_from_skeletons,
    consumer_dependencies,
};
use giwri_grammar::{ConsumerControl, ConsumerGroup, Name};
use std::collections::{BTreeMap, BTreeSet};

/// A named producer or a loop's virtual exhaustion fact.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConsumerGraphNode {
    Named(Name),
    Exhaustion(Name),
}

/// A graph-building or skeleton-construction refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerGraphError {
    UnknownNode(ConsumerGraphNode),
    DuplicateNode(Name),
    MissingVisitBudget(Name),
    InvalidLoopBudget(crate::LoopBudgetError),
    InvalidStateContract(crate::StateContractError),
    InvalidInputContract(crate::ConsumerInputError),
    InvalidPredicate(crate::ConsumerPredicateError),
    InvalidTemplateItem {
        summon: Name,
        count: usize,
    },
    InvalidExpansionGroup(Name),
    GatherOutcomesUnderFailFast(Name),
    StoppedGatherOutcome(Name),
    InvalidCohort {
        group: Name,
        error: crate::ConsumerCohortError,
    },
    OverlappingCohort {
        group: Name,
        overlap: crate::CohortOverlap,
    },
    InvalidGate {
        summon: Name,
        error: crate::ConsumerGateError,
    },
    UnknownScope(Name),
    OuterPrevious {
        consumer: Name,
        index: usize,
        outer: Name,
        inner: Name,
    },
    LoopForest(LoopForestError<ConsumerGraphNode>),
    UnresolvedExpansionItem(Name),
    InvalidPreviousInput {
        consumer: Name,
        index: usize,
    },
    Skeleton(SkeletonError<ConsumerGraphNode>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Edge {
    source: ConsumerGraphNode,
    target: ConsumerGraphNode,
    usage: ConsumerDependencyUse,
}

/// A site and the two declared producers needed for graph construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGraphSite {
    pub template: Name,
    pub collection_producer: Name,
}

/// Loop membership and the optional reads classified as previous-visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerLoopAnalysis {
    pub previous_inputs: BTreeSet<(Name, usize)>,
    pub loops: Vec<AdmissionLoop<ConsumerGraphNode>>,
}

/// Consumer dependency graph before scope and reachability validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGraph {
    nodes: BTreeSet<ConsumerGraphNode>,
    edges: Vec<Edge>,
    optional_inputs: BTreeSet<(Name, usize)>,
    optional_sources: BTreeMap<(Name, usize), ConsumerGraphNode>,
    loop_entries: BTreeMap<Name, bool>,
}

fn validate_authored_cohorts(
    ritual: &giwri_grammar::ConsumerRitual,
) -> Result<(), ConsumerGraphError> {
    for (name, group) in &ritual.groups {
        if let Some(site_name) = group
            .members
            .iter()
            .find(|member| ritual.expansions.contains_key(*member))
        {
            if group.members.len() != 1 || group.fail_fast.is_none() {
                return Err(ConsumerGraphError::InvalidExpansionGroup(name.clone()));
            }
            let site = &ritual.expansions[site_name];
            let template = ritual.summons.get(&site.template).ok_or_else(|| {
                ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(site.template.clone()))
            })?;
            crate::consumer_cohort::validate_fenceable(ritual, &site.template, template).map_err(
                |error| ConsumerGraphError::InvalidCohort {
                    group: name.clone(),
                    error,
                },
            )?;
            continue;
        }
        let analysis = crate::analyze_static_cohort(ritual, name).map_err(|error| {
            ConsumerGraphError::InvalidCohort {
                group: name.clone(),
                error,
            }
        })?;
        if let Some(overlap) = analysis.overlaps.into_iter().next() {
            return Err(ConsumerGraphError::OverlappingCohort {
                group: name.clone(),
                overlap,
            });
        }
    }
    for (name, gather) in &ritual.gathers {
        if let Some(outcomes) = &gather.outcomes {
            if outcomes
                .values()
                .any(|outcome| matches!(outcome, giwri_grammar::CohortOutcome::Stopped))
            {
                return Err(ConsumerGraphError::StoppedGatherOutcome(name.clone()));
            }
            if ritual
                .groups
                .values()
                .any(|group| group.fail_fast.is_some() && group.members.contains(&gather.expansion))
            {
                return Err(ConsumerGraphError::GatherOutcomesUnderFailFast(
                    name.clone(),
                ));
            }
        }
    }
    Ok(())
}

impl ConsumerGraph {
    /// Assemble dependencies directly from the complete authored Ritual.
    ///
    /// # Errors
    ///
    /// Refuses duplicate or unknown producers and unresolved expansion items.
    pub fn from_ritual(ritual: &giwri_grammar::ConsumerRitual) -> Result<Self, ConsumerGraphError> {
        crate::validate_loop_budgets(ritual).map_err(ConsumerGraphError::InvalidLoopBudget)?;
        crate::validate_state_contracts(ritual)
            .map_err(ConsumerGraphError::InvalidStateContract)?;
        crate::validate_consumer_inputs(ritual)
            .map_err(ConsumerGraphError::InvalidInputContract)?;
        crate::validate_consumer_predicates(ritual)
            .map_err(ConsumerGraphError::InvalidPredicate)?;
        for (name, summon) in &ritual.summons {
            let template = ritual
                .expansions
                .values()
                .any(|site| &site.template == name);
            let dependencies = consumer_dependencies(&summon.control);
            let items: Vec<_> = dependencies
                .iter()
                .filter(|dep| matches!(dep.source, ConsumerDependencySource::ExpansionItem))
                .collect();
            if (template && items.len() != 1)
                || (!template && !items.is_empty())
                || items
                    .iter()
                    .any(|dep| !matches!(dep.usage, ConsumerDependencyUse::Input { .. }))
            {
                return Err(ConsumerGraphError::InvalidTemplateItem {
                    summon: name.clone(),
                    count: items.len(),
                });
            }
            crate::validate_consumer_gate(summon).map_err(|error| {
                ConsumerGraphError::InvalidGate {
                    summon: name.clone(),
                    error,
                }
            })?;
        }
        validate_authored_cohorts(ritual)?;
        let controls = ritual
            .summons
            .iter()
            .map(|(name, summon)| (name.clone(), summon.control.clone()))
            .collect();
        let sites = ritual
            .expansions
            .iter()
            .map(|(name, site)| {
                (
                    name.clone(),
                    ConsumerGraphSite {
                        template: site.template.clone(),
                        collection_producer: site.collection.producer.clone(),
                    },
                )
            })
            .collect();
        let gathers = ritual
            .gathers
            .iter()
            .map(|(name, gather)| (name.clone(), gather.expansion.clone()))
            .collect();
        Self::from_parts(&controls, &sites, &gathers, &ritual.groups)
    }

    /// Assemble a graph with Summons only. Templates require site resolution
    /// and are refused by this constructor; use [`Self::from_parts`] for sites.
    ///
    /// # Errors
    ///
    /// Refuses references to undeclared producers or unresolved expansion items.
    pub fn from_summons(
        controls: &BTreeMap<Name, ConsumerControl>,
    ) -> Result<Self, ConsumerGraphError> {
        Self::from_parts(
            controls,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
    }

    /// Assemble Summons, sites, Gathers, and groups in their shared namespace.
    /// Gather values map their names to the expansion site they consume.
    ///
    /// # Errors
    ///
    /// Refuses duplicate or unknown names and an item with no matching site.
    pub fn from_parts(
        controls: &BTreeMap<Name, ConsumerControl>,
        sites: &BTreeMap<Name, ConsumerGraphSite>,
        gathers: &BTreeMap<Name, Name>,
        groups: &BTreeMap<Name, ConsumerGroup>,
    ) -> Result<Self, ConsumerGraphError> {
        let mut nodes = BTreeSet::new();
        for name in controls
            .keys()
            .chain(sites.keys())
            .chain(gathers.keys())
            .chain(groups.keys())
        {
            if !nodes.insert(ConsumerGraphNode::Named(name.clone())) {
                return Err(ConsumerGraphError::DuplicateNode(name.clone()));
            }
        }
        let mut loop_entries = BTreeMap::new();
        for (name, control) in controls {
            if control.max_visits.is_some() || control.again.is_some() || !control.state.is_empty()
            {
                nodes.insert(ConsumerGraphNode::Exhaustion(name.clone()));
                loop_entries.insert(name.clone(), control.max_visits.is_some());
            }
        }
        let mut graph = Self {
            nodes,
            edges: Vec::new(),
            optional_inputs: BTreeSet::new(),
            optional_sources: BTreeMap::new(),
            loop_entries,
        };
        graph.add_summons(controls, sites)?;
        graph.add_cohorts(controls, sites, gathers, groups)?;
        Ok(graph)
    }

    fn add_summons(
        &mut self,
        controls: &BTreeMap<Name, ConsumerControl>,
        sites: &BTreeMap<Name, ConsumerGraphSite>,
    ) -> Result<(), ConsumerGraphError> {
        for (consumer, control) in controls {
            let target = ConsumerGraphNode::Named(consumer.clone());
            for dep in consumer_dependencies(control) {
                let source = match dep.source {
                    ConsumerDependencySource::Node(name) => ConsumerGraphNode::Named(name),
                    ConsumerDependencySource::Exhaustion(name) => {
                        ConsumerGraphNode::Exhaustion(name)
                    }
                    ConsumerDependencySource::ExpansionItem => {
                        if !sites.values().any(|site| &site.template == consumer) {
                            return Err(ConsumerGraphError::UnresolvedExpansionItem(
                                consumer.clone(),
                            ));
                        }
                        continue;
                    }
                };
                if let ConsumerDependencyUse::Input {
                    index,
                    optional: true,
                } = &dep.usage
                {
                    self.optional_inputs.insert((consumer.clone(), *index));
                    self.optional_sources
                        .insert((consumer.clone(), *index), source.clone());
                }
                if source == target
                    && matches!(
                        dep.usage,
                        ConsumerDependencyUse::Input { .. } | ConsumerDependencyUse::Stdin
                    )
                {
                    continue;
                }
                if matches!(dep.usage, ConsumerDependencyUse::Again) {
                    self.add_edge(
                        source.clone(),
                        ConsumerGraphNode::Exhaustion(consumer.clone()),
                        ConsumerDependencyUse::Exhaustion,
                    )?;
                }
                self.add_edge(source, target.clone(), dep.usage)?;
            }
        }
        Ok(())
    }

    fn add_cohorts(
        &mut self,
        controls: &BTreeMap<Name, ConsumerControl>,
        sites: &BTreeMap<Name, ConsumerGraphSite>,
        gathers: &BTreeMap<Name, Name>,
        groups: &BTreeMap<Name, ConsumerGroup>,
    ) -> Result<(), ConsumerGraphError> {
        for (name, site) in sites {
            if !controls.contains_key(&site.template) {
                return Err(ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(
                    site.template.clone(),
                )));
            }
            self.add_named(
                &site.collection_producer,
                name,
                ConsumerDependencyUse::Collection,
            )?;
            self.add_named(name, &site.template, ConsumerDependencyUse::Template)?;
        }
        for (name, site_name) in gathers {
            let Some(site) = sites.get(site_name) else {
                return Err(ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(
                    site_name.clone(),
                )));
            };
            self.add_named(site_name, name, ConsumerDependencyUse::GatherSite)?;
            self.add_named(&site.template, name, ConsumerDependencyUse::CohortMember)?;
        }
        for (name, group) in groups {
            for member in &group.members {
                self.add_named(member, name, ConsumerDependencyUse::CohortMember)?;
                if let Some(site) = sites.get(member) {
                    self.add_named(&site.template, name, ConsumerDependencyUse::CohortMember)?;
                }
            }
        }
        Ok(())
    }

    fn add_named(
        &mut self,
        source: &Name,
        target: &Name,
        usage: ConsumerDependencyUse,
    ) -> Result<(), ConsumerGraphError> {
        self.add_edge(
            ConsumerGraphNode::Named(source.clone()),
            ConsumerGraphNode::Named(target.clone()),
            usage,
        )
    }

    fn add_edge(
        &mut self,
        source: ConsumerGraphNode,
        target: ConsumerGraphNode,
        usage: ConsumerDependencyUse,
    ) -> Result<(), ConsumerGraphError> {
        if !self.nodes.contains(&source) {
            return Err(ConsumerGraphError::UnknownNode(source));
        }
        if !self.nodes.contains(&target) {
            return Err(ConsumerGraphError::UnknownNode(target));
        }
        self.edges.push(Edge {
            source,
            target,
            usage,
        });
        Ok(())
    }

    /// Classify previous inputs, then compute the final skeleton's loop forest.
    /// Computed scopes and reachable bypasses must come from their analyses.
    ///
    /// # Errors
    ///
    /// Refuses invalid reads, skeletons, budgets, and loop structure.
    pub fn analyze_loops(
        &self,
        scopes: &BTreeMap<Name, Name>,
        bypassed: &BTreeSet<(Name, usize)>,
    ) -> Result<ConsumerLoopAnalysis, ConsumerGraphError> {
        let previous_inputs = self.classify_previous_inputs(scopes, bypassed)?;
        let loops = self.loop_forest(&previous_inputs)?;
        Ok(ConsumerLoopAnalysis {
            previous_inputs,
            loops,
        })
    }

    /// Classify optional reads with required-skeleton membership. `scopes` maps
    /// side-branch consumers to their computed innermost loop entry; members
    /// need no entry. `bypassed` contains reads whose producer can be absent in
    /// a reachable state satisfying the consumer's admission alternative.
    /// Reachability and computed scope must be supplied by their analyses.
    ///
    /// # Errors
    ///
    /// Refuses invalid skeletons, unknown scopes, and reads that would leave
    /// the reader's enclosing round.
    pub fn classify_previous_inputs(
        &self,
        scopes: &BTreeMap<Name, Name>,
        bypassed: &BTreeSet<(Name, usize)>,
    ) -> Result<BTreeSet<(Name, usize)>, ConsumerGraphError> {
        if let Some((consumer, index)) = bypassed
            .iter()
            .find(|item| !self.optional_sources.contains_key(*item))
        {
            return Err(ConsumerGraphError::InvalidPreviousInput {
                consumer: consumer.clone(),
                index: *index,
            });
        }
        let required = self.required_skeleton()?;
        let loops = self.required_memberships(&required)?;
        let mut previous = BTreeSet::new();
        for ((consumer, index), producer) in &self.optional_sources {
            let reader = ConsumerGraphNode::Named(consumer.clone());
            let scope = scopes
                .get(consumer)
                .map(|name| ConsumerGraphNode::Named(name.clone()));
            if let Some(name) = scopes.get(consumer)
                && !loops
                    .iter()
                    .any(|(entry, _)| entry == &ConsumerGraphNode::Named(name.clone()))
            {
                return Err(ConsumerGraphError::UnknownScope(name.clone()));
            }
            let holds = |members: &BTreeSet<ConsumerGraphNode>| {
                members.contains(&reader)
                    || scope.as_ref().is_some_and(|entry| members.contains(entry))
            };
            let innermost = loops
                .iter()
                .filter(|(_, members)| holds(members))
                .min_by_key(|(_, members)| members.len());
            let upstream = required
                .descendants
                .get(producer)
                .is_some_and(|descendants| descendants.contains(&reader));
            if upstream && !bypassed.contains(&(consumer.clone(), *index)) {
                continue;
            }
            let owner = loops
                .iter()
                .filter(|(_, members)| members.contains(producer) && holds(members))
                .min_by_key(|(_, members)| members.len());
            if let Some((owner_entry, owner_members)) = owner {
                if let Some((inner_entry, _)) = innermost
                    && owner_entry != inner_entry
                    && owner_members.contains(inner_entry)
                    && let (ConsumerGraphNode::Named(outer), ConsumerGraphNode::Named(inner)) =
                        (owner_entry, inner_entry)
                {
                    return Err(ConsumerGraphError::OuterPrevious {
                        consumer: consumer.clone(),
                        index: *index,
                        outer: outer.clone(),
                        inner: inner.clone(),
                    });
                }
                previous.insert((consumer.clone(), *index));
            }
        }
        Ok(previous)
    }

    fn required_memberships(
        &self,
        required: &AdmissionSkeleton<ConsumerGraphNode>,
    ) -> Result<Vec<(ConsumerGraphNode, BTreeSet<ConsumerGraphNode>)>, ConsumerGraphError> {
        let reaches = |from: &ConsumerGraphNode, to: &ConsumerGraphNode| {
            required
                .descendants
                .get(from)
                .is_some_and(|nodes| nodes.contains(to))
        };
        let mut loops = Vec::new();
        for (entry, has_budget) in &self.loop_entries {
            if !has_budget {
                return Err(ConsumerGraphError::MissingVisitBudget(entry.clone()));
            }
            let entry = ConsumerGraphNode::Named(entry.clone());
            let backs: BTreeSet<_> = self
                .edges
                .iter()
                .filter(|edge| {
                    edge.target == entry
                        && matches!(
                            edge.usage,
                            ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_)
                        )
                })
                .map(|edge| edge.source.clone())
                .collect();
            let members: BTreeSet<ConsumerGraphNode> = self
                .nodes
                .iter()
                .filter(|node| {
                    !matches!(node, ConsumerGraphNode::Exhaustion(_))
                        && (*node == &entry || reaches(&entry, node))
                        && backs
                            .iter()
                            .any(|back| back == *node || reaches(node, back))
                })
                .cloned()
                .chain([entry.clone()])
                .collect();
            loops.push((entry, members));
        }
        loop {
            let mut changed = false;
            for i in 0..loops.len() {
                for j in 0..loops.len() {
                    if i != j && loops[i].1.contains(&loops[j].0) {
                        let members = loops[j].1.clone();
                        let old = loops[i].1.len();
                        loops[i].1.extend(members);
                        changed |= old != loops[i].1.len();
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Ok(loops)
    }

    /// Construct the loop forest after optional previous-visit reads have been
    /// classified. Membership uses the required skeleton; sibling ordering
    /// uses the final skeleton.
    ///
    /// # Errors
    ///
    /// Refuses missing budgets, invalid skeletons, and invalid loop structure.
    pub fn loop_forest(
        &self,
        previous_inputs: &BTreeSet<(Name, usize)>,
    ) -> Result<Vec<AdmissionLoop<ConsumerGraphNode>>, ConsumerGraphError> {
        let required = self.required_skeleton()?;
        let skeleton = self.skeleton(previous_inputs)?;
        let mut declarations = Vec::new();
        for (entry, has_budget) in &self.loop_entries {
            if !has_budget {
                return Err(ConsumerGraphError::MissingVisitBudget(entry.clone()));
            }
            let target = ConsumerGraphNode::Named(entry.clone());
            let back_producers = self
                .edges
                .iter()
                .filter(|edge| {
                    edge.target == target
                        && matches!(
                            edge.usage,
                            ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_)
                        )
                })
                .map(|edge| edge.source.clone())
                .collect();
            declarations.push(LoopDeclaration {
                entry: target,
                back_producers,
            });
        }
        let exhaustion_nodes = self
            .nodes
            .iter()
            .filter(|node| matches!(node, ConsumerGraphNode::Exhaustion(_)))
            .cloned()
            .collect();
        compute_loop_forest_from_skeletons(&required, &skeleton, &declarations, &exhaustion_nodes)
            .map_err(ConsumerGraphError::LoopForest)
    }

    /// Required skeleton omits every optional input and each declared back edge.
    ///
    /// # Errors
    ///
    /// Refuses cycles in the required skeleton.
    pub fn required_skeleton(
        &self,
    ) -> Result<AdmissionSkeleton<ConsumerGraphNode>, ConsumerGraphError> {
        self.build_skeleton(|edge| {
            !matches!(
                edge.usage,
                ConsumerDependencyUse::Again
                    | ConsumerDependencyUse::Previous(_)
                    | ConsumerDependencyUse::Input { optional: true, .. }
            )
        })
    }

    /// Final skeleton omits declared back edges and the optional inputs already
    /// classified as previous-visit reads.
    ///
    /// # Errors
    ///
    /// Refuses unknown/non-optional classifications and cycles.
    pub fn skeleton(
        &self,
        previous_inputs: &BTreeSet<(Name, usize)>,
    ) -> Result<AdmissionSkeleton<ConsumerGraphNode>, ConsumerGraphError> {
        if let Some((consumer, index)) = previous_inputs
            .iter()
            .find(|item| !self.optional_inputs.contains(*item))
        {
            return Err(ConsumerGraphError::InvalidPreviousInput {
                consumer: consumer.clone(),
                index: *index,
            });
        }
        self.build_skeleton(|edge| match (&edge.target, &edge.usage) {
            (_, ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_)) => false,
            (ConsumerGraphNode::Named(consumer), ConsumerDependencyUse::Input { index, .. }) => {
                !previous_inputs.contains(&(consumer.clone(), *index))
            }
            _ => true,
        })
    }

    fn build_skeleton(
        &self,
        keep: impl Fn(&Edge) -> bool,
    ) -> Result<AdmissionSkeleton<ConsumerGraphNode>, ConsumerGraphError> {
        let edges: Vec<_> = self
            .edges
            .iter()
            .filter(|edge| keep(edge))
            .map(|edge| (edge.source.clone(), edge.target.clone()))
            .collect();
        AdmissionSkeleton::new(self.nodes.clone(), &edges).map_err(ConsumerGraphError::Skeleton)
    }
}
