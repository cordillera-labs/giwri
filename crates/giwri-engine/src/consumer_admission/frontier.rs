//! The derived live frontier and terminal leaves of plan §6.
//!
//! Both are projections of the immutable facts the scheduler reads, never
//! stored state (`docs/causal-history-and-convergence-semantics.md`): the
//! same [`AdmissionProjection`] always yields the same frontier, so a view
//! computed after a crash, on resume, or by `report` agrees with the one
//! the live run would have computed. A claimant's class comes from the
//! scheduler's own evaluation ([`ConsumerScheduler::decide`] and this share
//! one per-combination check), and the leaf rules are the reference model's
//! (`spikes/admission-model`, `explore.rs` `leaves`, `stranded_by`,
//! `annotation`, under its default configuration). The model classifies
//! leaves of terminal states only, so before quiescence a leaf is reported
//! only where no continuation can change it (see [`DerivedFrontier`]).

use super::{
    AdmissionFault, AdmissionKind, AdmissionMiss, AdmissionProjection, Assessed, Batch, Claim,
    ConsumerFact, ConsumerScheduler, FactFamily, VisitPath, atom_holds, state_source,
};
use giwri_domain::{Disposition, RecordId};
use giwri_grammar::Name;
use giwri_ritual::{PlanNodeKind, PlanSource};
use std::collections::HashSet;

/// The class of one terminal leaf (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeafClass {
    /// A resolved fact that ends unclaimed.
    Success,
    /// A failure that ends unclaimed.
    Failure,
    /// An `Exhaustion` that ends unclaimed; counted within failure.
    Exhausted,
    /// A resolved fact stranded because a co-requirement of the claimant
    /// that required it is final-absent; counted within failure.
    Blocked,
}

impl LeafClass {
    /// The reported spelling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Exhausted => "exhausted",
            Self::Blocked => "blocked",
        }
    }
}

/// What a leaf's class does not say on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeafAnnotation {
    /// A `blocked` leaf: the claimant node that required it and became
    /// impossible.
    Stranded { claimant: usize },
    /// A `failure` leaf: the required inputs it left unsatisfied, as
    /// (consumer node, slot), for consumers never admitted.
    Unsatisfied { gaps: Vec<(usize, Name)> },
}

/// One terminal leaf: a settled fact nothing claims, and nothing ever will.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    /// The fact.
    pub fact: RecordId,
    /// Its class.
    pub class: LeafClass,
    /// Its annotation, if any.
    pub annotation: Option<LeafAnnotation>,
}

/// The live class of one potential claimant (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ClaimantClass {
    /// Admitted, and queued or running.
    Active,
    /// Every condition holds, but it is not yet admitted.
    Admissible,
    /// Not impossible, and not yet admissible.
    Waiting,
    /// Admitted, and kept open by an ambiguity only reconciliation settles.
    Held,
    /// Impossible.
    Closed,
}

impl ClaimantClass {
    /// The reported spelling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Admissible => "admissible",
            Self::Waiting => "waiting",
            Self::Held => "held",
            Self::Closed => "closed",
        }
    }
}

/// One potential claimant: a Summon or expansion site in one scope it could
/// be admitted in. An admitted, settled one is not a claimant any more, and is
/// absent. The members one expansion is still to admit are one claimant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimant {
    /// Its plan node.
    pub node: usize,
    /// Why it would be (or was) admitted.
    pub kind: AdmissionKind,
    /// The scope it would be admitted in; a loop entry's ends with its visit.
    pub scope: VisitPath,
    /// Its live class.
    pub class: ClaimantClass,
    /// Its admitted Activation, when active or held.
    pub activation: Option<RecordId>,
    /// For a waiting or closed claimant, the first miss of each
    /// alternative, as (alternative index, miss), in alternative order.
    pub misses: Vec<(usize, AdmissionMiss)>,
}

/// The derived frontier of one projection.
///
/// "Nothing claims it" is a statement from absence, so a leaf is reported
/// only where that absence is final. Once the branch is
/// [quiescent](Self::quiescent), every settled, uncancelled fact nothing
/// claims is a leaf. Before that, only the facts of a node no plan node
/// depends on are leaves: nothing can ever anchor on or read them, and
/// with no dependent node neither `blocked` nor the unsatisfied-input
/// annotation can apply, so their leaf is already the one quiescence
/// reports. Every other settled fact nothing has claimed so far is
/// [`unclaimed`](Self::unclaimed): a waiting claimant may still claim it,
/// and whether it is stranded depends on facts not yet settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedFrontier {
    /// Every terminal leaf established so far, in recorded order: all of
    /// them once quiescent. Each stays a leaf of the same class and
    /// annotation however the branch continues.
    pub leaves: Vec<Leaf>,
    /// Before quiescence, every other settled, uncancelled fact nothing
    /// has claimed yet, in recorded order; empty once quiescent.
    pub unclaimed: Vec<RecordId>,
    /// Every potential claimant not yet settled, unsettled Activations
    /// first in recorded order, then the rest in plan order.
    pub claimants: Vec<Claimant>,
}

impl DerivedFrontier {
    /// Whether no claimant is active, admissible or waiting: the scheduler
    /// has nothing more to do in this branch. A held claimant does not
    /// prevent it; it awaits reconciliation, not the scheduler. Only a
    /// quiescent branch's leaves are complete.
    #[must_use]
    pub fn quiescent(&self) -> bool {
        !self.claimants.iter().any(|claimant| {
            matches!(
                claimant.class,
                ClaimantClass::Active | ClaimantClass::Admissible | ClaimantClass::Waiting
            )
        })
    }

    /// A run is finished when no claimant is active, admissible, waiting or
    /// held: quiescent with nothing held.
    #[must_use]
    pub fn finished(&self) -> bool {
        self.claimants
            .iter()
            .all(|claimant| claimant.class == ClaimantClass::Closed)
    }

    /// How many leaves have this class.
    #[must_use]
    pub fn leaves_of(&self, class: LeafClass) -> usize {
        self.leaves
            .iter()
            .filter(|leaf| leaf.class == class)
            .count()
    }

    /// The potential claimant of Summon `node` in `scope` (a loop entry's
    /// scope ends with the visit it would open), if it is one. A claimant
    /// is one node in one scope: an unsettled Activation, or a scope with
    /// no fact of that node yet, never both. Of an expansion's unsettled
    /// members, this is the first.
    #[must_use]
    pub fn claimant(&self, node: usize, scope: &[(usize, u32)]) -> Option<&Claimant> {
        self.claimants
            .iter()
            .find(|claimant| claimant.node == node && claimant.scope == scope)
    }

    /// How many claimants have this class.
    #[must_use]
    pub fn claimants_of(&self, class: ClaimantClass) -> usize {
        self.claimants
            .iter()
            .filter(|claimant| claimant.class == class)
            .count()
    }
}

/// Members an expansion is still to admit: their template, their scope, and
/// what they miss.
type Waiting = (usize, VisitPath, Option<Vec<(usize, AdmissionMiss)>>);

impl ConsumerScheduler<'_> {
    /// §6's derived frontier: each potential claimant's live class, each
    /// terminal leaf established so far, and before quiescence each settled
    /// fact not yet claimed (see [`DerivedFrontier`]). `held` names the unsettled Activations an ambiguity
    /// holds open (an `unsafe` ambiguous Waking, an unresolved Publish),
    /// which only the recorded attempts, not the facts, can say.
    ///
    /// # Errors
    ///
    /// The scheduler's own faults, exactly as [`Self::decide`] reports them.
    pub fn frontier(
        &self,
        facts: &AdmissionProjection,
        held: &HashSet<RecordId>,
    ) -> Result<DerivedFrontier, AdmissionFault> {
        let mut claimants: Vec<Claimant> = facts
            .order
            .iter()
            .map(|id| (*id, &facts.facts[id]))
            .filter(|(_, fact)| fact.family == FactFamily::Activation && fact.result.is_none())
            .map(|(id, fact)| Claimant {
                node: fact.node,
                kind: self.kind_of(fact),
                scope: fact.scope.clone(),
                class: if held.contains(&id) {
                    ClaimantClass::Held
                } else {
                    ClaimantClass::Active
                },
                activation: Some(id),
                misses: Vec::new(),
            })
            .collect();
        let mut seeds: HashSet<usize> = claimants.iter().map(|claimant| claimant.node).collect();
        let mut potential = Vec::new();
        for (consumer, kind, evaluation, scope) in self.potential_claims(facts) {
            if !Self::facts_at(facts, consumer, &scope).is_empty() {
                continue;
            }
            let assessed = self.assess_claimant(facts, consumer, kind, &evaluation, &scope)?;
            if assessed.is_none() {
                seeds.insert(consumer);
            }
            potential.push((consumer, kind, scope, assessed));
        }
        for (template, scope, assessed) in self.waiting_members(facts)? {
            if assessed.is_none() {
                seeds.insert(template);
            }
            potential.push((template, AdmissionKind::Member, scope, assessed));
        }
        let consumers = self.consumers();
        let live = Self::downstream(&consumers, &seeds);
        for (node, kind, scope, assessed) in potential {
            let (class, misses) = match assessed {
                None => (ClaimantClass::Admissible, Vec::new()),
                Some(misses) => {
                    let open = misses
                        .iter()
                        .any(|(_, miss)| self.miss_is_open(facts, node, kind, &scope, miss, &live));
                    let class = if open {
                        ClaimantClass::Waiting
                    } else {
                        ClaimantClass::Closed
                    };
                    (class, misses)
                }
            };
            claimants.push(Claimant {
                node,
                kind,
                scope,
                class,
                activation: None,
                misses,
            });
        }
        let mut frontier = DerivedFrontier {
            leaves: Vec::new(),
            unclaimed: Vec::new(),
            claimants,
        };
        let quiescent = frontier.quiescent();
        for id in Self::unclaimed(facts) {
            if quiescent || consumers[facts.facts[&id].node].is_empty() {
                frontier.leaves.push(self.leaf(facts, id));
            } else {
                frontier.unclaimed.push(id);
            }
        }
        Ok(frontier)
    }

    /// Why an admitted fact was admitted, read off its scope: a loop entry's
    /// first visit, a later visit, an expansion's member, or a `when`.
    fn kind_of(&self, fact: &ConsumerFact) -> AdmissionKind {
        let node = self.node(fact.node);
        match (node.entry_of, fact.scope.last()) {
            _ if node.template_of.is_some() => AdmissionKind::Member,
            (Some(_), Some((_, 1))) => AdmissionKind::FirstVisit,
            (Some(_), _) => AdmissionKind::Again,
            (None, _) => AdmissionKind::When,
        }
    }

    /// Every (consumer, kind, evaluation scope, admission scope) the step
    /// evaluates, as [`Self::decide`] enumerates them, plus each loop entry's
    /// next visit past a final one, which only its budget refuses.
    fn potential_claims(
        &self,
        facts: &AdmissionProjection,
    ) -> Vec<(usize, AdmissionKind, VisitPath, VisitPath)> {
        let mut claims = Vec::new();
        for (index, node) in self.plan.nodes().iter().enumerate() {
            if !matches!(node.kind, PlanNodeKind::Summon | PlanNodeKind::Site)
                || node.template_of.is_some()
            {
                continue;
            }
            let Some(loop_index) = node.entry_of else {
                for scope in self.visit_scopes(facts, node.scope) {
                    claims.push((index, AdmissionKind::When, scope.clone(), scope));
                }
                continue;
            };
            for mut scope in self.visit_scopes(facts, self.plan.loops()[loop_index].parent) {
                scope.push((loop_index, 1));
                claims.push((index, AdmissionKind::FirstVisit, scope.clone(), scope));
            }
            // A loop entry always has `again`: it is what makes the loop.
            for scope in self.visit_scopes(facts, Some(loop_index)) {
                let mut next = scope.clone();
                next.last_mut().expect("a visit scope is not the root").1 += 1;
                claims.push((index, AdmissionKind::Again, scope, next));
            }
        }
        claims
    }

    /// Every expansion with members still to admit: their template, their
    /// scope, and `None` when they are admitted now, or the input they miss.
    fn waiting_members(&self, facts: &AdmissionProjection) -> Result<Vec<Waiting>, AdmissionFault> {
        let mut waiting = Vec::new();
        for (site, node) in self.plan.nodes().iter().enumerate() {
            let Some(template) = node.template else {
                continue;
            };
            for (id, expansion) in Self::expansions(facts, site) {
                if self.admitted_members(facts, id).len() == expansion.occurrences.len() {
                    continue;
                }
                let scope = expansion.scope.clone();
                let miss = self
                    .pin_inputs(facts, template, &scope, &[id], &[])?
                    .err()
                    .map(|input| vec![(0, AdmissionMiss::InputUnavailable { input })]);
                waiting.push((template, scope, miss));
            }
        }
        Ok(waiting)
    }

    /// `None` when some alternative admits now; otherwise each
    /// alternative's first miss.
    fn assess_claimant(
        &self,
        facts: &AdmissionProjection,
        consumer: usize,
        kind: AdmissionKind,
        evaluation: &[(usize, u32)],
        scope: &[(usize, u32)],
    ) -> Result<Option<Vec<(usize, AdmissionMiss)>>, AdmissionFault> {
        let node = self.node(consumer);
        if self.unselected.contains(&consumer) {
            return Ok(Some(vec![(0, AdmissionMiss::Unselected)]));
        }
        if let Some(loop_index) = node.entry_of
            && kind == AdmissionKind::Again
            && evaluation
                .last()
                .is_some_and(|visit| visit.1 >= self.budgets[loop_index])
        {
            return Ok(Some(vec![(
                0,
                AdmissionMiss::VisitBudget {
                    budget: self.budgets[loop_index],
                },
            )]));
        }
        let count = if kind == AdmissionKind::Again {
            node.again.len()
        } else {
            node.first.len()
        };
        let batch = Batch::default();
        let mut misses = Vec::with_capacity(count);
        for alternative in 0..count {
            let claim = Claim {
                consumer,
                kind,
                alternative,
                evaluation,
                scope,
            };
            let combos = self.combinations(facts, &claim);
            if combos.is_empty() {
                let producer = self
                    .alternative_of(&claim)
                    .frontier
                    .iter()
                    .copied()
                    .find(|producer| self.candidates(facts, *producer, evaluation).is_empty())
                    .expect("only an empty candidate list leaves no combination");
                misses.push((alternative, AdmissionMiss::NoOccurrence { producer }));
                continue;
            }
            // Nothing of this claimant is recorded and the batch is empty,
            // so no combination is `Recorded`: each admits or misses.
            let mut found = None;
            for combo in &combos {
                let Assessed::Miss(miss) = self.assess(facts, &batch, &claim, combo)? else {
                    return Ok(None);
                };
                found.get_or_insert(miss);
            }
            misses.push((
                alternative,
                found.expect("a claimant with a combination has its miss"),
            ));
        }
        Ok(Some(misses))
    }

    /// Each plan node's dependents: every node whose admission, inputs,
    /// states, cohort or exhaustion can anchor on or read one of its facts.
    /// It over-approximates claims, never under: a node with no dependent
    /// has facts nothing can ever claim.
    fn consumers(&self) -> Vec<Vec<usize>> {
        let nodes = self.plan.nodes();
        let mut consumers: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        let mut edge = |producer: usize, consumer: usize| consumers[producer].push(consumer);
        for (index, node) in nodes.iter().enumerate() {
            for alternative in node.first.iter().chain(&node.again) {
                for producer in alternative
                    .requirements
                    .iter()
                    .copied()
                    .chain(alternative.atoms.iter().map(|atom| atom.producer))
                {
                    edge(producer, index);
                }
            }
            for input in &node.inputs {
                for producer in input
                    .source
                    .producer()
                    .into_iter()
                    .chain(input.guard.as_ref().map(|guard| guard.0))
                {
                    edge(producer, index);
                }
            }
            for state in &node.states {
                for producer in [state.initial.producer(), state.previous.producer()]
                    .into_iter()
                    .flatten()
                {
                    edge(producer, index);
                }
            }
            if let Some(site) = node.template_of {
                edge(site, index);
            }
            if let Some(cohort) = &node.cohort {
                let template = cohort.site.and_then(|site| nodes[site].template);
                for member in cohort.members.iter().chain(&cohort.site).chain(&template) {
                    edge(*member, index);
                }
            }
        }
        for item in self.plan.loops() {
            edge(item.entry, item.exhaustion);
            for alternative in &nodes[item.entry].again {
                for producer in &alternative.requirements {
                    edge(*producer, item.exhaustion);
                }
            }
        }
        consumers
    }

    /// Every node a new fact of one of `seeds` could still reach: the
    /// plan's dependencies followed forward to a fixpoint.
    fn downstream(consumers: &[Vec<usize>], seeds: &HashSet<usize>) -> HashSet<usize> {
        let mut reached: HashSet<usize> = seeds.clone();
        let mut stack: Vec<usize> = seeds.iter().copied().collect();
        while let Some(node) = stack.pop() {
            for consumer in &consumers[node] {
                if reached.insert(*consumer) {
                    stack.push(*consumer);
                }
            }
        }
        reached
    }

    /// Whether a miss could still be undone: it names a fact not yet
    /// settled, or a producer a still-live fact can reach.
    fn miss_is_open(
        &self,
        facts: &AdmissionProjection,
        consumer: usize,
        kind: AdmissionKind,
        scope: &[(usize, u32)],
        miss: &AdmissionMiss,
        live: &HashSet<usize>,
    ) -> bool {
        let node = self.node(consumer);
        let producers: Vec<usize> = match miss {
            AdmissionMiss::Unselected | AdmissionMiss::VisitBudget { .. } => Vec::new(),
            AdmissionMiss::NoOccurrence { producer } => vec![*producer],
            AdmissionMiss::ConditionFalse { fact, .. } => vec![facts.facts[fact].node],
            AdmissionMiss::NotContinuing => {
                let loop_index = scope
                    .last()
                    .expect("a continuation-only member is looped")
                    .0;
                let entry = self.plan.loops()[loop_index].entry;
                self.node(entry)
                    .again
                    .iter()
                    .flat_map(|alternative| alternative.requirements.iter().copied())
                    .chain([entry])
                    .collect()
            }
            AdmissionMiss::StateUnavailable { state } => state_source(&node.states[*state], kind)
                .producer()
                .into_iter()
                .collect(),
            AdmissionMiss::InputUnavailable { input } => {
                let input = &node.inputs[*input];
                input
                    .source
                    .producer()
                    .into_iter()
                    .chain(input.guard.as_ref().map(|guard| guard.0))
                    .collect()
            }
        };
        producers.iter().any(|producer| live.contains(producer))
    }

    /// Every settled, uncancelled fact that nothing anchors on or reads
    /// yet, in recorded order. A pending fact is no leaf yet, and a
    /// cancelled member never is.
    fn unclaimed(facts: &AdmissionProjection) -> Vec<RecordId> {
        let claimed: HashSet<RecordId> = facts
            .facts
            .values()
            .flat_map(|fact| fact.anchors.iter().chain(&fact.reads).copied())
            .collect();
        facts
            .order
            .iter()
            .filter(|id| !claimed.contains(id))
            .filter(|id| {
                facts.facts[id]
                    .result
                    .as_ref()
                    .is_some_and(|result| result.disposition != Disposition::Cancelled)
            })
            .copied()
            .collect()
    }

    /// §6's classification of one unclaimed settled fact as a terminal
    /// leaf, the reference model's `leaves` over a terminal state.
    fn leaf(&self, facts: &AdmissionProjection, id: RecordId) -> Leaf {
        let fact = &facts.facts[&id];
        let result = fact.result.as_ref().expect("an unclaimed fact is settled");
        let (class, annotation) = if fact.family == FactFamily::Exhaustion {
            (LeafClass::Exhausted, None)
        } else if result.disposition != Disposition::Resolved {
            (LeafClass::Failure, self.unsatisfied(facts, fact, result))
        } else if let Some(claimant) = self.stranded_by(facts, id, fact) {
            (
                LeafClass::Blocked,
                Some(LeafAnnotation::Stranded { claimant }),
            )
        } else {
            (LeafClass::Success, None)
        };
        Leaf {
            fact: id,
            class,
            annotation,
        }
    }

    /// The prefix of `scope` a fact of node `consumer` could share: up to
    /// the deepest visit of a loop enclosing the consumer's own scope.
    fn common_prefix(&self, scope: &[(usize, u32)], consumer: usize) -> VisitPath {
        let keep = scope
            .iter()
            .rposition(|(loop_index, _)| {
                self.node(consumer)
                    .scope
                    .is_some_and(|context| self.plan.encloses(*loop_index, context))
            })
            .map_or(0, |index| index + 1);
        scope[..keep].to_vec()
    }

    fn admitted_under(facts: &AdmissionProjection, node: usize, prefix: &[(usize, u32)]) -> bool {
        Self::facts_of(facts, node).any(|(_, fact)| fact.scope.starts_with(prefix))
    }

    /// §6 `blocked`: some potential claimant required the fact and became
    /// impossible only because a co-requirement is final-absent. Returns
    /// that claimant's node.
    fn stranded_by(
        &self,
        facts: &AdmissionProjection,
        id: RecordId,
        leaf: &ConsumerFact,
    ) -> Option<usize> {
        // Members that can never be admitted strand their own expansion.
        if leaf.family == FactFamily::Expansion && !leaf.occurrences.is_empty() {
            return self.node(leaf.node).template;
        }
        for (consumer, node) in self.plan.nodes().iter().enumerate() {
            for alternative in node.first.iter().chain(&node.again) {
                if !alternative.requirements.contains(&leaf.node) {
                    continue;
                }
                let prefix = self.common_prefix(&leaf.scope, consumer);
                if Self::admitted_under(facts, consumer, &prefix) {
                    continue;
                }
                let (mut absent, mut present_false) = (false, false);
                for requirement in &alternative.requirements {
                    let atoms: Vec<_> = alternative
                        .atoms
                        .iter()
                        .filter(|atom| atom.producer == *requirement)
                        .collect();
                    let slots: Vec<&Name> = node
                        .inputs
                        .iter()
                        .filter(|input| !input.optional && !input.previous)
                        .filter_map(|input| match &input.source {
                            PlanSource::Slot(producer, slot) if producer == requirement => {
                                Some(slot)
                            }
                            _ => None,
                        })
                        .collect();
                    let candidates: Vec<RecordId> = if *requirement == leaf.node {
                        vec![id]
                    } else {
                        Self::facts_of(facts, *requirement)
                            .filter(|(_, fact)| fact.scope.starts_with(&prefix))
                            .map(|(candidate, _)| candidate)
                            .collect()
                    };
                    let checked: Vec<(bool, bool)> = candidates
                        .iter()
                        .filter_map(|candidate| facts.settled_result(*candidate))
                        .filter(|result| result.disposition != Disposition::Cancelled)
                        .map(|result| {
                            (
                                atoms.iter().all(|atom| atom_holds(&atom.test, result)),
                                slots.iter().all(|slot| result.slots.contains(*slot)),
                            )
                        })
                        .collect();
                    if checked
                        .iter()
                        .any(|(atoms_ok, slots_ok)| *atoms_ok && *slots_ok)
                    {
                        continue;
                    }
                    if *requirement == leaf.node
                        || (!atoms.is_empty() && checked.iter().any(|(atoms_ok, _)| !atoms_ok))
                    {
                        present_false = true;
                    } else {
                        absent = true;
                    }
                }
                if absent && !present_false {
                    return Some(consumer);
                }
            }
        }
        None
    }

    /// The inferred unsatisfied-input annotation of a failure leaf: each
    /// required slot input of a never-admitted consumer that the failed
    /// fact left without a value.
    fn unsatisfied(
        &self,
        facts: &AdmissionProjection,
        leaf: &ConsumerFact,
        result: &super::SettledResult,
    ) -> Option<LeafAnnotation> {
        let mut gaps = Vec::new();
        for (consumer, node) in self.plan.nodes().iter().enumerate() {
            for input in &node.inputs {
                let PlanSource::Slot(producer, slot) = &input.source else {
                    continue;
                };
                if *producer != leaf.node
                    || input.optional
                    || result.slots.contains(slot)
                    || Self::admitted_under(
                        facts,
                        consumer,
                        &self.common_prefix(&leaf.scope, consumer),
                    )
                {
                    continue;
                }
                gaps.push((consumer, slot.clone()));
            }
        }
        (!gaps.is_empty()).then_some(LeafAnnotation::Unsatisfied { gaps })
    }
}
