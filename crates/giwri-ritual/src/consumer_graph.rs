//! Assembly of Summon dependencies into the required and final skeletons.

use crate::{
    AdmissionLoop, AdmissionSkeleton, ConsumerDependencySource, ConsumerDependencyUse,
    LoopDeclaration, LoopForestError, SkeletonError, UndeliverableAnalysisInputs,
    UndeliverableCandidate, UndeliverableEdge, compute_loop_forest_from_skeletons,
    consumer_dependencies, summon_dependencies,
};
use giwri_grammar::{
    AdmissionValueSource, ConsumerControl, ConsumerGroup, ConsumerInput, ConsumerInputSource, Name,
};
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
    InvalidResults(crate::ResultAlphabetError),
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
    UndeliverableInput {
        consumer: Name,
        index: usize,
        producer: ConsumerGraphNode,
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
    cohorts: BTreeMap<Name, crate::CohortAnalysis>,
}

/// A cohort's analysis, refusing an invalid cohort or a criterion label no
/// member declares.
fn checked_cohort<'a>(
    ritual: &giwri_grammar::ConsumerRitual,
    cohort: &Name,
    members: impl IntoIterator<Item = &'a Name>,
    outcomes: &BTreeMap<Name, giwri_grammar::CohortOutcome>,
    fail_fast: Option<&giwri_grammar::FailFast>,
    analysis: Result<crate::CohortAnalysis, crate::ConsumerCohortError>,
) -> Result<crate::CohortAnalysis, ConsumerGraphError> {
    let invalid = |error| ConsumerGraphError::InvalidCohort {
        group: cohort.clone(),
        error,
    };
    let analysis = analysis.map_err(invalid)?;
    match crate::consumer_cohort::unproducible_label(ritual, members, outcomes, fail_fast) {
        Some(label) => Err(invalid(crate::ConsumerCohortError::UnproducibleLabel(
            label,
        ))),
        None => Ok(analysis),
    }
}

fn validate_authored_cohorts(
    ritual: &giwri_grammar::ConsumerRitual,
    alphabets: &crate::ResultAlphabets,
) -> Result<BTreeMap<Name, crate::CohortAnalysis>, ConsumerGraphError> {
    let mut found = BTreeMap::new();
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
            let analysis = checked_cohort(
                ritual,
                name,
                [&site.template],
                &group.outcomes,
                group.fail_fast.as_ref(),
                crate::analyze_dynamic_cohort(
                    alphabets,
                    &site.template,
                    &group.outcomes,
                    group.fail_fast.as_ref(),
                ),
            )?;
            found.insert(name.clone(), analysis);
            continue;
        }
        let analysis = checked_cohort(
            ritual,
            name,
            &group.members,
            &group.outcomes,
            group.fail_fast.as_ref(),
            crate::analyze_static_cohort(ritual, alphabets, name),
        )?;
        found.insert(name.clone(), analysis);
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
            let site = ritual.expansions.get(&gather.expansion).ok_or_else(|| {
                ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(gather.expansion.clone()))
            })?;
            let analysis = checked_cohort(
                ritual,
                name,
                [&site.template],
                outcomes,
                None,
                crate::analyze_dynamic_cohort(alphabets, &site.template, outcomes, None),
            )?;
            found.insert(name.clone(), analysis);
        }
    }
    Ok(found)
}

fn undeliverable_input_producer(input: &ConsumerInput) -> Option<Name> {
    match &input.source {
        ConsumerInputSource::Evidence(slot) => Some(slot.producer.clone()),
        ConsumerInputSource::Semantic(path) => match &path.source {
            AdmissionValueSource::Slot(slot) => Some(slot.producer.clone()),
            AdmissionValueSource::Disposition(producer) => Some(producer.clone()),
            AdmissionValueSource::Invocation(_)
            | AdmissionValueSource::ProjectCapture
            | AdmissionValueSource::ExpansionItem
            | AdmissionValueSource::State { .. }
            | AdmissionValueSource::Iteration { .. } => None,
        },
    }
}

fn required_reader_anchor(usage: &ConsumerDependencyUse) -> bool {
    match usage {
        ConsumerDependencyUse::Input { optional, .. } => !optional,
        ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_) => false,
        // A guarded source is required whenever its label holds, so its
        // producer can precede the reader.
        ConsumerDependencyUse::GuardedInput { .. }
        | ConsumerDependencyUse::InputGuard { .. }
        | ConsumerDependencyUse::Stdin
        | ConsumerDependencyUse::Publish
        | ConsumerDependencyUse::When
        | ConsumerDependencyUse::Initial(_)
        | ConsumerDependencyUse::Collection
        | ConsumerDependencyUse::Template
        | ConsumerDependencyUse::CohortMember
        | ConsumerDependencyUse::GatherSite
        | ConsumerDependencyUse::Exhaustion => true,
    }
}

#[derive(Debug, Clone)]
struct UndeliverableInputMetadata {
    id: usize,
    consumer: Name,
    index: usize,
    producer: Name,
}

fn collect_undeliverable_candidates(
    controls: &BTreeMap<Name, ConsumerControl>,
    templates: &BTreeSet<Name>,
) -> Vec<UndeliverableInputMetadata> {
    let mut candidates = Vec::new();
    for (consumer, control) in controls {
        if templates.contains(consumer) {
            continue;
        }
        for (index, input) in control.inputs.iter().enumerate() {
            if input.optional()
                && let Some(producer) = undeliverable_input_producer(input)
            {
                candidates.push(UndeliverableInputMetadata {
                    id: candidates.len(),
                    consumer: consumer.clone(),
                    index,
                    producer,
                });
            }
        }
    }
    candidates
}

fn project_undeliverable_edges(
    edges: &[Edge],
    metadata: &[UndeliverableInputMetadata],
) -> Vec<UndeliverableEdge<ConsumerGraphNode>> {
    let ids: BTreeMap<_, _> = metadata
        .iter()
        .map(|candidate| ((candidate.consumer.clone(), candidate.index), candidate.id))
        .collect();
    let mut projected: Vec<_> = edges
        .iter()
        .map(|edge| {
            let candidate = match (&edge.target, &edge.usage) {
                (
                    ConsumerGraphNode::Named(consumer),
                    ConsumerDependencyUse::Input { index, .. },
                ) => ids.get(&(consumer.clone(), *index)).copied(),
                _ => None,
            };
            UndeliverableEdge {
                source: edge.source.clone(),
                target: edge.target.clone(),
                candidate,
            }
        })
        .collect();
    // Self input edges are omitted by graph construction but belong in the U5
    // adjacency. Restore each from its authored input projection.
    for candidate in metadata {
        let source = ConsumerGraphNode::Named(candidate.producer.clone());
        let target = ConsumerGraphNode::Named(candidate.consumer.clone());
        if source == target
            && !projected
                .iter()
                .any(|edge| edge.candidate == Some(candidate.id))
        {
            projected.push(UndeliverableEdge {
                source,
                target,
                candidate: Some(candidate.id),
            });
        }
    }
    projected
}

fn project_undeliverable_candidate(
    graph: &ConsumerGraph,
    analysis: &ConsumerLoopAnalysis,
    scopes: &BTreeMap<Name, Name>,
    bypassed: &BTreeSet<(Name, usize)>,
    required: &AdmissionSkeleton<ConsumerGraphNode>,
    candidate: &UndeliverableInputMetadata,
) -> UndeliverableCandidate<ConsumerGraphNode> {
    let producer = ConsumerGraphNode::Named(candidate.producer.clone());
    let reader = ConsumerGraphNode::Named(candidate.consumer.clone());
    let previous = analysis
        .previous_inputs
        .contains(&(candidate.consumer.clone(), candidate.index));
    let anchors = if previous {
        let scope_entry = scopes.get(&candidate.consumer);
        analysis
            .loops
            .iter()
            // Match `classify_previous_inputs`: a reader can be held by loop
            // membership alone, and an explicit side-branch scope can also
            // place it in a loop. The producer must belong to the same loop;
            // the innermost common owner determines its previous-visit anchors.
            .filter(|loop_| {
                loop_.members.contains(&producer)
                    && (loop_.members.contains(&reader)
                        || scope_entry.is_some_and(|entry| {
                            loop_
                                .members
                                .contains(&ConsumerGraphNode::Named(entry.clone()))
                        }))
            })
            .min_by_key(|loop_| loop_.members.len())
            .into_iter()
            .flat_map(|loop_| {
                graph
                    .edges
                    .iter()
                    .filter(|edge| {
                        edge.target == loop_.entry
                            && matches!(
                                edge.usage,
                                ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_)
                            )
                    })
                    .map(|edge| edge.source.clone())
            })
            .collect()
    } else {
        graph
            .edges
            .iter()
            .filter(|edge| edge.target == reader && required_reader_anchor(&edge.usage))
            .map(|edge| edge.source.clone())
            .collect()
    };
    let deliverable_in_current_visit = previous
        && bypassed.contains(&(candidate.consumer.clone(), candidate.index))
        && required
            .descendants
            .get(&producer)
            .is_some_and(|descendants| descendants.contains(&reader));
    UndeliverableCandidate {
        edge: candidate.id,
        producer,
        anchors,
        deliverable_in_current_visit,
    }
}

/// The authored controls and expansion sites a graph is assembled from.
pub(crate) fn graph_declarations(
    ritual: &giwri_grammar::ConsumerRitual,
) -> (
    BTreeMap<Name, ConsumerControl>,
    BTreeMap<Name, ConsumerGraphSite>,
) {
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
    (controls, sites)
}

impl ConsumerGraph {
    /// Every named node and loop exhaustion, in node order.
    #[must_use]
    pub const fn nodes(&self) -> &BTreeSet<ConsumerGraphNode> {
        &self.nodes
    }

    /// Every dependency as its source, target, and reason.
    pub fn edges(
        &self,
    ) -> impl Iterator<
        Item = (
            &ConsumerGraphNode,
            &ConsumerGraphNode,
            &ConsumerDependencyUse,
        ),
    > {
        self.edges
            .iter()
            .map(|edge| (&edge.source, &edge.target, &edge.usage))
    }

    /// What outcome analysis found for each cohort that declares outcomes.
    pub(crate) const fn cohort_analyses(&self) -> &BTreeMap<Name, crate::CohortAnalysis> {
        &self.cohorts
    }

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
        let alphabets =
            crate::derive_result_alphabets(ritual).map_err(ConsumerGraphError::InvalidResults)?;
        let cohorts = validate_authored_cohorts(ritual, &alphabets)?;
        let (controls, sites) = graph_declarations(ritual);
        let gathers = ritual
            .gathers
            .iter()
            .map(|(name, gather)| (name.clone(), gather.expansion.clone()))
            .collect();
        let mut graph = Self::from_parts(&controls, &sites, &gathers, &ritual.groups)?;
        graph.cohorts = cohorts;
        for (name, summon) in &ritual.summons {
            for dependency in summon_dependencies(summon) {
                if let (ConsumerDependencySource::Node(producer), ConsumerDependencyUse::Publish) =
                    (&dependency.source, &dependency.usage)
                {
                    graph.add_named(producer, name, ConsumerDependencyUse::Publish)?;
                }
            }
        }
        Ok(graph)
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
            cohorts: BTreeMap::new(),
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
                let Some(source) = dep.source.graph_node() else {
                    if !sites.values().any(|site| &site.template == consumer) {
                        return Err(ConsumerGraphError::UnresolvedExpansionItem(
                            consumer.clone(),
                        ));
                    }
                    continue;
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
                        ConsumerDependencyUse::Input { .. }
                            | ConsumerDependencyUse::GuardedInput { .. }
                            | ConsumerDependencyUse::Stdin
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
        if let Some(unknown) = [&source, &target]
            .into_iter()
            .find(|node| !self.nodes.contains(node))
        {
            return Err(ConsumerGraphError::UnknownNode(unknown.clone()));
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
            let is_template = self
                .edges
                .iter()
                .any(|edge| edge.target == reader && edge.usage == ConsumerDependencyUse::Template);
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
            } else if !upstream && producer == &reader && innermost.is_none() && !is_template {
                // A non-template self-read outside any loop has no current
                // causal producer and no earlier visit to resolve from.
                return Err(ConsumerGraphError::UndeliverableInput {
                    consumer: consumer.clone(),
                    index: *index,
                    producer: producer.clone(),
                });
            }
        }
        Ok(previous)
    }

    /// Project this dependency graph into the candidates and causal anchors
    /// consumed by the staged U5 optional-input fixpoint.
    ///
    /// This helper does not change active validation. `controls` and `sites`
    /// must be the same authored maps used to build `self`; the other inputs
    /// must come from previous-input, scope, bypass, and required-skeleton
    /// analyses. A malformed combination can produce a different projection.
    ///
    /// # Errors
    ///
    /// Refuses a cyclic required skeleton.
    pub fn derive_undeliverable_analysis_inputs(
        &self,
        controls: &BTreeMap<Name, ConsumerControl>,
        sites: &BTreeMap<Name, ConsumerGraphSite>,
        analysis: &ConsumerLoopAnalysis,
        scopes: &BTreeMap<Name, Name>,
        bypassed: &BTreeSet<(Name, usize)>,
    ) -> Result<UndeliverableAnalysisInputs, ConsumerGraphError> {
        let required = self.required_skeleton()?;
        let templates: BTreeSet<_> = sites.values().map(|site| site.template.clone()).collect();
        let metadata = collect_undeliverable_candidates(controls, &templates);
        let candidate_locations = metadata
            .iter()
            .map(|candidate| (candidate.id, (candidate.consumer.clone(), candidate.index)))
            .collect();
        let edges = project_undeliverable_edges(&self.edges, &metadata);
        let candidates = metadata
            .iter()
            .map(|candidate| {
                project_undeliverable_candidate(
                    self, analysis, scopes, bypassed, &required, candidate,
                )
            })
            .collect();
        Ok(UndeliverableAnalysisInputs {
            edges,
            candidates,
            candidate_locations,
        })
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

    /// Required skeleton omits every optional input and each declared back
    /// edge. A guarded input stays: it is required whenever its label holds,
    /// and it is never a previous-visit read, so its producer is ordered before
    /// the reader in the same occurrence.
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
