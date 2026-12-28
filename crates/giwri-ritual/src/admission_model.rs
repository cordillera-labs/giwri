//! The indexed admission model that reachable-state analysis runs on.
//!
//! It is assembled from the staged results (dependency graph, loop forest,
//! normalized alternatives, result alphabets) and adds the facts that need all
//! of them: each node's loop, continuation-only Summons, and each
//! previous-visit input's loop.

use crate::{
    AdmissionCondition, AdmissionSkeleton, ConsumerCohortMembers, ConsumerCohortModel,
    ConsumerDependencyUse, ConsumerGraph, ConsumerGraphNode, ConsumerLoopAnalysis, ConsumerRefusal,
    NodeResult, ResultAlphabets, compile_consumer_admissions, compile_consumer_cohorts,
};
use giwri_domain::Disposition;
use giwri_grammar::{
    AdmissionPredicate, AdmissionValueSource, BoundarySummon, CohortOutcome, ConsumerInputSource,
    ConsumerRitual, FailFast, IterationField, Name, ReusePolicy,
};
use std::collections::{BTreeMap, BTreeSet};

/// Largest number of alternatives one `when` or `again` may normalize to.
pub const MAX_ADMISSION_ALTERNATIVES: usize = 256;

/// What kind of fact source a dependency-graph node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Summon,
    Group,
    Site,
    Gather,
    Exhaustion,
}

impl NodeKind {
    /// The stable spelling of the kind.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Summon => "summon",
            Self::Group => "group",
            Self::Site => "expansion",
            Self::Gather => "gather",
            Self::Exhaustion => "exhaustion",
        }
    }
}

/// What an input, state side, or collection reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelSource {
    Slot(usize, Name),
    Disposition(usize),
    /// A failed producer's retained candidate of one slot.
    Evidence(usize, Name),
    /// One declared state of a loop entry.
    State(usize, Name),
    VisitNumber(usize),
    VisitLimit(usize),
    /// Fixed before the producer graph runs, or the expansion item itself.
    Given,
}

// clone-accepted: the published execution plan restates this projection over its own public source type.
impl ModelSource {
    pub(crate) const fn producer(&self) -> Option<usize> {
        match self {
            Self::Slot(node, _)
            | Self::Disposition(node)
            | Self::Evidence(node, _)
            | Self::State(node, _)
            | Self::VisitNumber(node)
            | Self::VisitLimit(node) => Some(*node),
            Self::Given => None,
        }
    }

    /// Whether the source is a producer's own settled fact, as opposed to a
    /// value that belongs to one visit of a loop entry.
    pub(crate) const fn is_fact(&self) -> bool {
        matches!(
            self,
            Self::Slot(..) | Self::Disposition(_) | Self::Evidence(..)
        )
    }
}

/// One dependency of an admission: an authored input, stdin, or published value.
#[derive(Debug, Clone)]
pub(crate) struct ModelInput {
    pub(crate) location: String,
    pub(crate) source: ModelSource,
    pub(crate) optional: bool,
    /// The classifier and label that decide whether this input is required.
    pub(crate) guard: Option<(usize, Name)>,
    pub(crate) previous: bool,
    /// The loop whose earlier visits a previous-visit input reads.
    pub(crate) previous_loop: Option<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelState {
    pub(crate) name: Name,
    pub(crate) initial: ModelSource,
    pub(crate) previous: ModelSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AtomTest {
    Labels(BTreeSet<Name>),
    Disposition(Disposition),
    /// An index into the producer's result tests.
    Observed(usize),
    /// The node settles only by this fact occurring.
    Settled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelAtom {
    pub(crate) producer: usize,
    pub(crate) test: AtomTest,
}

impl ModelAtom {
    pub(crate) fn accepts(&self, result: &NodeResult) -> bool {
        match &self.test {
            AtomTest::Labels(labels) => !labels.is_disjoint(&result.labels),
            AtomTest::Disposition(disposition) => result.disposition == *disposition,
            AtomTest::Observed(test) => result.tests.contains(test),
            AtomTest::Settled => true,
        }
    }

    /// The test names declared outcomes, or a loop's exhaustion.
    pub(crate) const fn is_gate_test(&self) -> bool {
        matches!(self.test, AtomTest::Labels(_) | AtomTest::Settled)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelAlternative {
    /// The normalized conditions `atoms` was indexed from.
    pub(crate) conditions: Vec<AdmissionCondition>,
    pub(crate) atoms: Vec<ModelAtom>,
    pub(crate) requirements: BTreeSet<usize>,
    pub(crate) frontier: BTreeSet<usize>,
    pub(crate) decision_point: BTreeSet<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelCohort {
    pub(crate) members: Vec<usize>,
    pub(crate) site: Option<usize>,
    pub(crate) fail_fast: Option<FailFast>,
    pub(crate) outcomes: BTreeMap<Name, CohortOutcome>,
}

#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one independent authored property of the Summon"
)]
pub(crate) struct ModelNode {
    pub(crate) name: Name,
    pub(crate) kind: NodeKind,
    pub(crate) inputs: Vec<ModelInput>,
    pub(crate) states: Vec<ModelState>,
    pub(crate) entry_of: Option<usize>,
    pub(crate) exhaustion_of: Option<usize>,
    /// For a site, its template; for a template, its site.
    pub(crate) template: Option<usize>,
    pub(crate) template_of: Option<usize>,
    pub(crate) collection: Option<ModelSource>,
    pub(crate) group_of: Option<usize>,
    pub(crate) cohort: Option<ModelCohort>,
    pub(crate) single_visit: bool,
    pub(crate) exact_reuse: bool,
    pub(crate) publish: bool,
    /// Declares outcomes, so that a label is a gate decision.
    pub(crate) gate: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelLoop {
    pub(crate) entry: usize,
    pub(crate) members: BTreeSet<usize>,
    pub(crate) parent: Option<usize>,
    pub(crate) depth: usize,
    pub(crate) exhaustion: usize,
}

/// The result classes one analysis explores, by node.
#[derive(Debug, Clone)]
pub(crate) struct ModelResults {
    pub(crate) classes: Vec<Vec<NodeResult>>,
    /// The class of each result in the node's alphabet. A cohort's alphabet
    /// lists each of its reachable outcome sets.
    pub(crate) class_of: Vec<Vec<usize>>,
    /// The labels of each result in the node's alphabet, before reduction.
    pub(crate) labels_of: Vec<Vec<BTreeSet<Name>>>,
}

#[derive(Debug, Clone)]
pub(crate) struct AdmissionModel {
    pub(crate) nodes: Vec<ModelNode>,
    /// `descends[a][b]`: `a` strictly precedes `b` in the final skeleton.
    pub(crate) precedes: Vec<Vec<bool>>,
    /// The same over the required skeleton, which has no optional input.
    pub(crate) required: Vec<Vec<bool>>,
    pub(crate) loops: Vec<ModelLoop>,
    /// The innermost loop a node is a member of.
    pub(crate) member_loop: Vec<Option<usize>>,
    /// The loop a node's occurrences live in: `member_loop`, or for a
    /// non-member the computed scope.
    pub(crate) scope: Vec<Option<usize>>,
    pub(crate) first: Vec<Vec<ModelAlternative>>,
    pub(crate) again: Vec<Vec<ModelAlternative>>,
    /// Members consumed only by back edges of their loop's entry.
    pub(crate) continuation_only: Vec<bool>,
    /// Continuation-only members that run only when a continuation follows.
    pub(crate) runs_before_continuation: Vec<bool>,
    /// Optional inputs read as previous-visit because some state bypasses
    /// their producer, as (reader, input).
    pub(crate) bypassed: BTreeSet<(usize, usize)>,
    /// Optional inputs whose producer can never be found.
    pub(crate) undeliverable: BTreeSet<(usize, usize)>,
    pub(crate) derived: ModelResults,
    pub(crate) all_failures: ModelResults,
    index: BTreeMap<ConsumerGraphNode, usize>,
}

impl ModelNode {
    /// The sources every admission of the node waits for, whichever
    /// alternative holds. `entering` adds what a loop's first visit starts from.
    pub(crate) fn required_sources(&self, entering: bool) -> impl Iterator<Item = &ModelSource> {
        let inputs = self.inputs.iter();
        let required = inputs.filter(|input| !input.optional && input.guard.is_none());
        let states = self.states.iter().filter(move |_| entering);
        required
            .map(|input| &input.source)
            .chain(states.map(|declared| &declared.initial))
            .chain(&self.collection)
    }
}

impl AdmissionModel {
    /// Assemble the model for one classification of previous-visit inputs.
    ///
    /// # Errors
    ///
    /// Refuses predicates with too many alternatives, and any refusal of the
    /// skeleton the classification leaves.
    pub(crate) fn assemble(
        ritual: &ConsumerRitual,
        graph: &ConsumerGraph,
        analysis: &ConsumerLoopAnalysis,
        bypassed: &BTreeSet<(Name, usize)>,
        alphabets: &ResultAlphabets,
    ) -> Result<Self, ConsumerRefusal> {
        let skeleton = graph.skeleton(&analysis.previous_inputs)?;
        let required = graph.required_skeleton()?;
        let admissions = compile_consumer_admissions(
            ritual,
            graph,
            &analysis.previous_inputs,
            MAX_ADMISSION_ALTERNATIVES,
        )?;
        let index: BTreeMap<_, _> = graph.nodes().iter().cloned().zip(0..).collect();
        let mut nodes = blank_nodes(ritual, graph);
        describe_summons(ritual, analysis, &index, &mut nodes);
        describe_cohorts(
            ritual,
            compile_consumer_cohorts(ritual, alphabets)?,
            &index,
            &mut nodes,
        );
        let loops = index_loops(analysis, &index, &mut nodes);
        let member_loop = (0..nodes.len())
            .map(|node| {
                nodes[node]
                    .exhaustion_of
                    .or_else(|| innermost(&loops, |item| item.members.contains(&node)))
            })
            .collect::<Vec<_>>();
        let count = nodes.len();
        let empty = ModelResults {
            classes: Vec::new(),
            class_of: Vec::new(),
            labels_of: Vec::new(),
        };
        let mut model = Self {
            precedes: reachability(&skeleton, &index),
            required: reachability(&required, &index),
            scope: member_loop.clone(),
            member_loop,
            loops,
            first: vec![Vec::new(); count],
            again: vec![Vec::new(); count],
            continuation_only: vec![false; count],
            runs_before_continuation: vec![false; count],
            bypassed: bypassed
                .iter()
                .map(|(name, input)| (index[&ConsumerGraphNode::Named(name.clone())], *input))
                .collect(),
            undeliverable: BTreeSet::new(),
            derived: empty.clone(),
            all_failures: empty,
            nodes,
            index,
        };
        for (name, admission) in admissions {
            let node = model.named(&name);
            let convert = |alternatives: Vec<crate::ConsumerAdmissionAlternative>| {
                alternatives
                    .into_iter()
                    .map(|alternative| model.alternative(alternative, alphabets))
                    .collect::<Vec<_>>()
            };
            let (first, again) = (convert(admission.first), convert(admission.again));
            model.first[node] = first;
            model.again[node] = again;
        }
        model.settle_previous_loops();
        model.find_continuation_only(graph);
        model.derived = model.reduce(&alphabets.derived);
        model.all_failures = model.reduce(&alphabets.all_failures);
        Ok(model)
    }

    fn named(&self, name: &Name) -> usize {
        self.index_of(&ConsumerGraphNode::Named(name.clone()))
    }

    /// The model node a dependency-graph node is.
    pub(crate) fn index_of(&self, node: &ConsumerGraphNode) -> usize {
        self.index[node]
    }

    fn alternative(
        &self,
        alternative: crate::ConsumerAdmissionAlternative,
        alphabets: &ResultAlphabets,
    ) -> ModelAlternative {
        let indices = |nodes: BTreeSet<ConsumerGraphNode>| {
            nodes.iter().map(|node| self.index[node]).collect()
        };
        ModelAlternative {
            atoms: alternative
                .atoms
                .iter()
                .filter_map(|condition| self.atom(condition, alphabets))
                .collect(),
            conditions: alternative.atoms,
            requirements: indices(alternative.requirements),
            frontier: indices(alternative.frontier),
            decision_point: indices(alternative.decision_point),
        }
    }

    /// Conditions on values fixed before any node runs have no atom; contract
    /// validation refuses them.
    fn atom(
        &self,
        condition: &AdmissionCondition,
        alphabets: &ResultAlphabets,
    ) -> Option<ModelAtom> {
        let producer = self.index[&condition.node()?];
        let observed = |name: &Name| {
            alphabets
                .tests
                .get(name)
                .and_then(|tests| tests.iter().position(|test| test == condition))
        };
        let test = match condition {
            AdmissionCondition::Outcome { any_of, .. } => AtomTest::Labels(any_of.clone()),
            AdmissionCondition::Exhausted(_) => AtomTest::Settled,
            AdmissionCondition::Disposition {
                disposition,
                detail: None,
                attempt: None,
                ..
            } => AtomTest::Disposition(*disposition),
            AdmissionCondition::Disposition { .. } | AdmissionCondition::Value { .. } => {
                AtomTest::Observed(observed(&self.nodes[producer].name)?)
            }
        };
        Some(ModelAtom { producer, test })
    }

    /// Give each previous-visit input the innermost loop that contains its
    /// producer and holds its reader. A non-member's computed scope decides
    /// what holds it, so this runs again once scopes are known.
    pub(crate) fn settle_previous_loops(&mut self) {
        for node in 0..self.nodes.len() {
            for input in 0..self.nodes[node].inputs.len() {
                let read = &self.nodes[node].inputs[input];
                let (true, Some(producer)) = (read.previous, read.source.producer()) else {
                    continue;
                };
                let owner = innermost_index(&self.loops, |index| {
                    self.loops[index].members.contains(&producer) && self.holds(index, node)
                });
                self.nodes[node].inputs[input].previous_loop = owner;
            }
        }
    }

    /// The continuation-only members of every loop: those consumed only by
    /// back edges of the entry, possibly through one another. Such a member
    /// whose every anchor is at or after the decision point runs only when a
    /// continuation follows.
    fn find_continuation_only(&mut self, graph: &ConsumerGraph) {
        for (index, item) in self.loops.clone().iter().enumerate() {
            let mut kept: BTreeSet<usize> = item
                .members
                .iter()
                .copied()
                .filter(|&member| {
                    member != item.entry
                        && self.member_loop[member] == Some(index)
                        && self.nodes[member].kind == NodeKind::Summon
                        && self.nodes[member].template_of.is_none()
                })
                .collect();
            loop {
                let before = kept.clone();
                kept.retain(|&member| {
                    let mut consumed = false;
                    let only_back = graph.edges().all(|(source, target, usage)| {
                        if self.index[source] != member {
                            return true;
                        }
                        consumed = true;
                        let target = self.index[target];
                        let previous = match usage {
                            ConsumerDependencyUse::Again | ConsumerDependencyUse::Previous(_) => {
                                return target == item.entry;
                            }
                            ConsumerDependencyUse::Input { index, .. } => {
                                let input = &self.nodes[target].inputs[*index];
                                input.previous.then_some(input.previous_loop)
                            }
                            _ => None,
                        };
                        previous.is_some_and(|owner| target == item.entry || owner == Some(index))
                            || before.contains(&target)
                    });
                    consumed && only_back
                });
                if kept == before {
                    break;
                }
            }
            let decisions: BTreeSet<usize> = self.again[item.entry]
                .iter()
                .flat_map(|alternative| alternative.decision_point.iter().copied())
                .collect();
            for member in kept {
                self.continuation_only[member] = true;
                self.runs_before_continuation[member] =
                    self.first[member].iter().all(|alternative| {
                        alternative.frontier.iter().all(|&anchor| {
                            decisions.iter().any(|&decision| {
                                decision == anchor || self.precedes[decision][anchor]
                            })
                        })
                    });
            }
        }
    }

    /// Merge the result classes no test, requirement, or cohort form of this
    /// Ritual distinguishes. The merged classes reach exactly the same states.
    fn reduce(&self, alphabet: &BTreeMap<Name, Vec<NodeResult>>) -> ModelResults {
        let mut reduced = ModelResults {
            classes: Vec::with_capacity(self.nodes.len()),
            class_of: Vec::with_capacity(self.nodes.len()),
            labels_of: Vec::with_capacity(self.nodes.len()),
        };
        let settled = [NodeResult {
            disposition: Disposition::Resolved,
            labels: BTreeSet::new(),
            slots: BTreeSet::new(),
            tests: BTreeSet::new(),
        }];
        for (index, node) in self.nodes.iter().enumerate() {
            let results = if node.kind == NodeKind::Exhaustion {
                &settled[..]
            } else {
                alphabet.get(&node.name).map_or(&[][..], Vec::as_slice)
            };
            let observers = self.observers(index);
            let mut signatures: Vec<Vec<bool>> = Vec::new();
            let mut classes = Vec::new();
            let mut class_of = Vec::new();
            for result in results {
                let signature = observers.signature(result);
                if let Some(known) = signatures.iter().position(|seen| *seen == signature) {
                    class_of.push(known);
                } else {
                    class_of.push(classes.len());
                    signatures.push(signature);
                    classes.push(result.clone());
                }
            }
            reduced.classes.push(classes);
            reduced.class_of.push(class_of);
            reduced
                .labels_of
                .push(results.iter().map(|result| result.labels.clone()).collect());
        }
        reduced
    }

    /// Everything in the Ritual that can tell one result of `node` from another.
    fn observers(&self, node: usize) -> Observers<'_> {
        let mut observers = Observers {
            atoms: Vec::new(),
            labels: BTreeSet::new(),
            slots: BTreeSet::new(),
            criteria: Vec::new(),
        };
        let alternatives = self.first.iter().chain(&self.again).flatten();
        observers.atoms.extend(
            alternatives
                .flat_map(|alternative| &alternative.atoms)
                .filter(|atom| atom.producer == node),
        );
        for reader in &self.nodes {
            let sources = reader
                .inputs
                .iter()
                .map(|input| &input.source)
                .chain(
                    reader
                        .states
                        .iter()
                        .flat_map(|state| [&state.initial, &state.previous]),
                )
                .chain(&reader.collection);
            for source in sources {
                if let ModelSource::Slot(producer, slot) = source
                    && *producer == node
                {
                    observers.slots.insert(slot);
                }
            }
            for input in &reader.inputs {
                if let Some((classifier, label)) = &input.guard
                    && *classifier == node
                {
                    observers.labels.insert(label);
                }
            }
            if let Some(cohort) = &reader.cohort
                && cohort.members.contains(&node)
            {
                observers.criteria.extend(
                    cohort
                        .outcomes
                        .values()
                        .filter_map(CohortOutcome::criterion)
                        .chain(cohort.fail_fast.as_ref().map(|rule| &rule.stop_on))
                        .map(crate::cohort_validation::criterion_names),
                );
            }
        }
        observers
    }

    /// Whether a visit of loop `item` holds `node`: as a member, or as a side
    /// branch whose computed scope is inside it.
    pub(crate) fn holds(&self, item: usize, node: usize) -> bool {
        self.loops[item].members.contains(&node)
            || self.scope[node].is_some_and(|scope| self.encloses(item, scope))
    }

    /// Whether `producer` runs before `reader` in some visit holding both.
    pub(crate) fn upstream_in_visit(&self, producer: usize, reader: usize) -> bool {
        self.required[producer][reader]
            && (0..self.loops.len()).any(|index| {
                self.loops[index].members.contains(&producer) && self.holds(index, reader)
            })
    }

    /// Whether loop `outer` is `inner` or encloses it.
    // clone-accepted: the published execution plan restates this parent walk over its own loop list.
    pub(crate) fn encloses(&self, outer: usize, inner: usize) -> bool {
        let mut current = Some(inner);
        while let Some(index) = current {
            if index == outer {
                return true;
            }
            current = self.loops[index].parent;
        }
        false
    }

    /// Whether an exit from loop `item` through `node` can reach a
    /// continuation: `node` is a member of some loop, or precedes the entry of
    /// a loop beside `item`.
    pub(crate) fn reaches_continuation(&self, node: usize, item: usize) -> bool {
        self.member_loop[node].is_some()
            || self.loops.iter().enumerate().any(|(index, other)| {
                index != item
                    && other.parent == self.loops[item].parent
                    && (other.entry == node || self.precedes[node][other.entry])
            })
    }

    /// Each loop's enclosing loop.
    pub(crate) fn loop_parents(&self) -> BTreeMap<usize, Option<usize>> {
        self.loops
            .iter()
            .enumerate()
            .map(|(index, item)| (index, item.parent))
            .collect()
    }

    /// The loops enclosing a scope, including itself.
    pub(crate) fn chain(&self, scope: Option<usize>) -> BTreeSet<usize> {
        let mut chain = BTreeSet::new();
        let mut current = scope;
        while let Some(index) = current {
            chain.insert(index);
            current = self.loops[index].parent;
        }
        chain
    }

    pub(crate) fn is_fail_fast_member(&self, node: usize) -> bool {
        self.nodes[node].group_of.is_some_and(|group| {
            self.nodes[group]
                .cohort
                .as_ref()
                .is_some_and(|cohort| cohort.fail_fast.is_some())
        })
    }

    /// The authored key path of a node.
    pub(crate) fn location(&self, node: usize) -> String {
        let kind = match self.nodes[node].kind {
            NodeKind::Summon | NodeKind::Exhaustion => "summon",
            NodeKind::Group => "group",
            NodeKind::Site => "expansion",
            NodeKind::Gather => "gather",
        };
        format!("ritual.{kind}.{}", self.nodes[node].name)
    }

    /// How diagnostics name a node.
    pub(crate) fn describe(&self, node: usize) -> String {
        let name = &self.nodes[node].name;
        if self.nodes[node].kind == NodeKind::Exhaustion {
            format!("the exhaustion of '{name}'")
        } else {
            format!("'{name}'")
        }
    }

    /// How diagnostics name a scope.
    pub(crate) fn describe_scope(&self, scope: Option<usize>) -> String {
        scope.map_or_else(
            || "the root".to_owned(),
            |index| format!("loop '{}'", self.nodes[self.loops[index].entry].name),
        )
    }

    /// Every loop, deepest first.
    pub(crate) fn inner_first(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.loops.len()).collect();
        order.sort_by_key(|&index| std::cmp::Reverse(self.loops[index].depth));
        order
    }
}

struct Observers<'a> {
    atoms: Vec<&'a ModelAtom>,
    labels: BTreeSet<&'a Name>,
    slots: BTreeSet<&'a Name>,
    criteria: Vec<BTreeSet<Name>>,
}

impl Observers<'_> {
    fn signature(&self, result: &NodeResult) -> Vec<bool> {
        let member = result.member_labels();
        [
            result.disposition == Disposition::Resolved,
            carries_evidence(result.disposition),
            result.disposition == Disposition::PublishAmbiguous,
        ]
        .into_iter()
        .chain(self.atoms.iter().map(|atom| atom.accepts(result)))
        .chain(
            self.labels
                .iter()
                .map(|label| result.labels.contains(*label)),
        )
        .chain(self.slots.iter().map(|slot| result.slots.contains(*slot)))
        .chain(self.criteria.iter().map(|of| !of.is_disjoint(&member)))
        .collect()
    }
}

/// Whether a disposition can retain a failed slot's candidate.
pub(crate) const fn carries_evidence(disposition: Disposition) -> bool {
    matches!(
        disposition,
        Disposition::ExecutionFailed | Disposition::ContractFailed
    )
}

fn innermost(loops: &[ModelLoop], keep: impl Fn(&ModelLoop) -> bool) -> Option<usize> {
    innermost_index(loops, |index| keep(&loops[index]))
}

fn innermost_index(loops: &[ModelLoop], keep: impl Fn(usize) -> bool) -> Option<usize> {
    (0..loops.len())
        .filter(|&index| keep(index))
        .min_by_key(|&index| loops[index].members.len())
}

fn reachability(
    skeleton: &AdmissionSkeleton<ConsumerGraphNode>,
    index: &BTreeMap<ConsumerGraphNode, usize>,
) -> Vec<Vec<bool>> {
    skeleton
        .descendants
        .values()
        .map(|descendants| {
            let mut row = vec![false; index.len()];
            for node in descendants {
                row[index[node]] = true;
            }
            row
        })
        .collect()
}

fn blank_nodes(ritual: &ConsumerRitual, graph: &ConsumerGraph) -> Vec<ModelNode> {
    graph
        .nodes()
        .iter()
        .map(|node| {
            let (name, kind) = match node {
                ConsumerGraphNode::Exhaustion(name) => (name, NodeKind::Exhaustion),
                ConsumerGraphNode::Named(name) if ritual.expansions.contains_key(name) => {
                    (name, NodeKind::Site)
                }
                ConsumerGraphNode::Named(name) if ritual.gathers.contains_key(name) => {
                    (name, NodeKind::Gather)
                }
                ConsumerGraphNode::Named(name) if ritual.groups.contains_key(name) => {
                    (name, NodeKind::Group)
                }
                ConsumerGraphNode::Named(name) => (name, NodeKind::Summon),
            };
            ModelNode {
                name: name.clone(),
                kind,
                inputs: Vec::new(),
                states: Vec::new(),
                entry_of: None,
                exhaustion_of: None,
                template: None,
                template_of: None,
                collection: None,
                group_of: None,
                cohort: None,
                single_visit: false,
                exact_reuse: false,
                publish: false,
                gate: false,
            }
        })
        .collect()
}

fn model_source(
    source: &AdmissionValueSource,
    index: &BTreeMap<ConsumerGraphNode, usize>,
) -> ModelSource {
    let node = |name: &Name| index[&ConsumerGraphNode::Named(name.clone())];
    match source {
        AdmissionValueSource::Slot(slot) => {
            ModelSource::Slot(node(&slot.producer), slot.slot.clone())
        }
        AdmissionValueSource::Disposition(name) => ModelSource::Disposition(node(name)),
        AdmissionValueSource::State { entry, slot } => {
            ModelSource::State(node(entry), slot.clone())
        }
        AdmissionValueSource::Iteration {
            entry,
            field: IterationField::Number,
        } => ModelSource::VisitNumber(node(entry)),
        AdmissionValueSource::Iteration {
            entry,
            field: IterationField::MaxVisits,
        } => ModelSource::VisitLimit(node(entry)),
        AdmissionValueSource::Invocation(_)
        | AdmissionValueSource::ProjectCapture
        | AdmissionValueSource::ExpansionItem => ModelSource::Given,
    }
}

fn describe_summons(
    ritual: &ConsumerRitual,
    analysis: &ConsumerLoopAnalysis,
    index: &BTreeMap<ConsumerGraphNode, usize>,
    nodes: &mut [ModelNode],
) {
    let named = |name: &Name| index[&ConsumerGraphNode::Named(name.clone())];
    let budgets = crate::validate_loop_budgets(ritual).unwrap_or_default();
    for (name, summon) in &ritual.summons {
        let node = &mut nodes[named(name)];
        let location = format!("ritual.summon.{name}");
        for (position, input) in summon.control.inputs.iter().enumerate() {
            let guard = match &input.when {
                Some(AdmissionPredicate::Atom(giwri_grammar::AdmissionAtom::Outcome {
                    producer,
                    outcome,
                })) => Some((named(producer), outcome.clone())),
                // Predicate validation admits only one outcome as a guard.
                _ => None,
            };
            node.inputs.push(ModelInput {
                location: format!("{location}.input[{position}]"),
                source: match &input.source {
                    ConsumerInputSource::Semantic(path) => model_source(&path.source, index),
                    ConsumerInputSource::Evidence(slot) => {
                        ModelSource::Evidence(named(&slot.producer), slot.slot.clone())
                    }
                },
                optional: input.optional(),
                guard,
                previous: analysis.previous_inputs.contains(&(name.clone(), position)),
                previous_loop: None,
            });
        }
        if let Some(stdin) = &summon.control.stdin {
            node.inputs.push(ModelInput {
                location: format!("{location}.stdin"),
                source: model_source(&stdin.source.source, index),
                optional: false,
                guard: None,
                previous: false,
                previous_loop: None,
            });
        }
        if let Some(BoundarySummon::Publish(publish)) = &summon.boundary {
            node.publish = true;
            if !publish.from.producer.is_reserved_producer() {
                node.inputs.push(ModelInput {
                    location: format!("{location}.publish.from"),
                    source: ModelSource::Slot(
                        named(&publish.from.producer),
                        publish.from.slot.clone(),
                    ),
                    optional: false,
                    guard: None,
                    previous: false,
                    previous_loop: None,
                });
            }
        }
        node.states = summon
            .control
            .state
            .iter()
            .map(|(name, state)| ModelState {
                name: name.clone(),
                initial: model_source(&state.initial.source, index),
                previous: model_source(&state.previous.source, index),
            })
            .collect();
        node.exact_reuse = summon.reuse == Some(ReusePolicy::Exact);
        node.gate = summon.control.outcomes.is_some();
        node.single_visit = budgets.get(name) == Some(&1);
    }
}

fn describe_cohorts(
    ritual: &ConsumerRitual,
    cohorts: BTreeMap<Name, ConsumerCohortModel>,
    index: &BTreeMap<ConsumerGraphNode, usize>,
    nodes: &mut [ModelNode],
) {
    let named = |name: &Name| index[&ConsumerGraphNode::Named(name.clone())];
    for (name, site) in &ritual.expansions {
        let (position, template) = (named(name), named(&site.template));
        nodes[position].template = Some(template);
        nodes[position].collection = Some(ModelSource::Slot(
            named(&site.collection.producer),
            site.collection.slot.clone(),
        ));
        nodes[template].template_of = Some(position);
    }
    for (name, cohort) in cohorts {
        let position = named(&name);
        let (members, site) = match cohort.members {
            ConsumerCohortMembers::Static(members) => (members.iter().map(&named).collect(), None),
            ConsumerCohortMembers::Expansion { site, .. } => (Vec::new(), Some(named(&site))),
        };
        // A Gather reads a population without governing it.
        if nodes[position].kind == NodeKind::Group {
            let template = site.and_then(|site| nodes[site].template);
            for &member in members.iter().chain(&template) {
                nodes[member].group_of = Some(position);
            }
        }
        nodes[position].gate = true;
        nodes[position].cohort = Some(ModelCohort {
            members,
            site,
            fail_fast: cohort.fail_fast,
            outcomes: cohort.outcomes.unwrap_or_default(),
        });
    }
}

fn index_loops(
    analysis: &ConsumerLoopAnalysis,
    index: &BTreeMap<ConsumerGraphNode, usize>,
    nodes: &mut [ModelNode],
) -> Vec<ModelLoop> {
    let position =
        |entry: &ConsumerGraphNode| analysis.loops.iter().position(|item| &item.entry == entry);
    let mut loops = Vec::with_capacity(analysis.loops.len());
    for (number, item) in analysis.loops.iter().enumerate() {
        let entry = index[&item.entry];
        let exhaustion = index[&ConsumerGraphNode::Exhaustion(nodes[entry].name.clone())];
        nodes[entry].entry_of = Some(number);
        nodes[exhaustion].exhaustion_of = Some(number);
        let mut depth = 0;
        let mut current = item.parent.as_ref().and_then(position);
        while let Some(parent) = current {
            depth += 1;
            current = analysis.loops[parent].parent.as_ref().and_then(position);
        }
        loops.push(ModelLoop {
            entry,
            members: item.members.iter().map(|node| index[node]).collect(),
            parent: item.parent.as_ref().and_then(position),
            depth,
            exhaustion,
        });
    }
    loops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_producers_own_result_is_a_settled_fact() {
        let slot = ModelSource::Slot(0, Name::new("slot").unwrap());
        for fact in [
            slot.clone(),
            ModelSource::Disposition(0),
            ModelSource::Evidence(0, Name::new("slot").unwrap()),
        ] {
            assert!(fact.is_fact());
        }
        for value in [
            ModelSource::State(0, Name::new("state").unwrap()),
            ModelSource::Given,
        ] {
            assert!(!value.is_fact());
        }
    }
}
