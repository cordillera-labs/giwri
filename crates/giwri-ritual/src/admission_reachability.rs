//! Reachable-state analysis of one scope at a time.
//!
//! A scope is the root or one loop's visit. A loop's abstract state records
//! how far each node that lives in it has got, what each producer outside it
//! settled with, and which summary of each directly nested loop holds. Visits
//! are abstracted by first or later and final or not, so the space does not
//! grow with budgets.
//!
//! The explored states include every state a run can reach. They may include
//! more, which only makes validation refuse more.
//!
//! The root is not explored that way, because its size is the size of the
//! Ritual: [`root`] checks each of its nodes against the ones before it. Tests
//! hold it to the exploration of the root as one scope.

use crate::admission_model::{
    AdmissionModel, ModelAlternative, ModelAtom, ModelInput, ModelResults, ModelSource, NodeKind,
    carries_evidence,
};
use crate::admission_results::disposition_name;
use crate::cohort_validation::{outcome_set, stopped_over};
use crate::{
    ConsumerRefusal, ConsumerRefusalCode as Code, FactSettlement, MemberResult, NodeResult,
    is_once_fact_on_continuing_visits, lift_fact_scope,
};
use giwri_domain::Disposition;
use giwri_grammar::Name;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

mod root;

/// Largest number of abstract states one loop may have, and of combinations of
/// results that checking one node of the root may keep apart at once.
pub const MAX_SCOPE_STATES: usize = 100_000;

/// Largest number of transitions between the states of one loop, and of moves
/// between the combinations of all the root's checks together.
///
/// States alone do not bound the work when results fan out.
pub const MAX_SCOPE_TRANSITIONS: usize = 1_000_000;

/// How much of one scope may be explored. Never above the maximums.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExplorationLimits {
    states: usize,
    transitions: usize,
}

impl Default for ExplorationLimits {
    fn default() -> Self {
        Self {
            states: MAX_SCOPE_STATES,
            transitions: MAX_SCOPE_TRANSITIONS,
        }
    }
}

#[cfg(test)]
impl ExplorationLimits {
    /// Limits for a test, which may lower the maximums but not raise them.
    pub(crate) fn lowered(states: usize, transitions: usize) -> Option<Self> {
        let most = Self::default();
        (states <= most.states && transitions <= most.transitions).then_some(Self {
            states,
            transitions,
        })
    }
}

/// How far one node has got in an abstract state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Status {
    Unadmitted {
        /// Some later state admits it.
        possible: bool,
    },
    Pending,
    Settled(usize),
    Cancelled,
    /// Inside a nested loop that has not summarized it.
    Unseen,
}

impl Status {
    const fn is_final(self) -> bool {
        matches!(self, Self::Settled(_) | Self::Cancelled)
    }

    /// Whether a site settled with a membership. A failed one has no members
    /// and no cohort.
    fn is_expanded(self, results: &[NodeResult]) -> bool {
        matches!(self, Self::Settled(class) if results[class].disposition == Disposition::Resolved)
    }

    const fn is_impossible(self) -> bool {
        matches!(self, Self::Unadmitted { possible: false })
    }
}

// Encoded positions of a state: a node's status, or a nested loop's summary.
const UNADMITTED: u32 = 0;
const PENDING: u32 = 1;
const CANCELLED: u32 = 2;
const FIRST_RESULT: u32 = 3;
const FIRST_SUMMARY: u32 = 2;

fn encode(base: u32, index: usize) -> u32 {
    base + u32::try_from(index).expect("bounded by the state and class limits")
}

fn decode(base: u32, value: u32) -> usize {
    usize::try_from(value - base).expect("a u32 fits in usize")
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct State {
    first: bool,
    last: bool,
    positions: Vec<u32>,
}

/// Where a scope's states hold one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Local(usize),
    Outside(usize),
    /// In this nested loop, at this position of its summary if visible.
    Nested(usize, Option<usize>),
    OwnExhaustion,
    Nowhere,
}

/// One explored scope.
struct Scope {
    item: Option<usize>,
    locals: Vec<usize>,
    nested: Vec<usize>,
    places: Vec<Place>,
    states: Vec<State>,
    /// Per state, which locals and nested loops are admitted there or later.
    admissible_later: Vec<Vec<bool>>,
    /// Per node, how it stands in the states that continue the loop.
    while_continuing: Vec<BTreeSet<FactSettlement>>,
    /// What the enclosing scope sees of this one, and how it can progress.
    visible: Vec<usize>,
    summaries: Vec<Vec<Status>>,
    summary_successors: Vec<BTreeSet<usize>>,
}

/// The ways a producer may have settled: result classes, with
/// [`Reachability::cancelled_class`] standing for cancellation.
pub(crate) type FactResults = BTreeSet<usize>;

/// One way out of a loop that can reach another continuation.
struct Exit<'m> {
    node: usize,
    /// The anchors and atoms that are facts of the loop.
    anchors: Vec<usize>,
    atoms: Vec<&'m ModelAtom>,
}

/// What a continuation of one loop must be consistent with.
struct Continuation<'m> {
    item: usize,
    /// Previous-visit reads, as ((reader, input), producer).
    previous: Vec<((usize, usize), usize)>,
    exits: Vec<Exit<'m>>,
}

/// How a claimant takes up a settled fact (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ClaimBy {
    /// It is admitted by this first-visit alternative.
    First(usize),
    /// The next visit of its loop is admitted by this `again` alternative.
    Again(usize),
    /// This `again` alternative held on a final visit, so it records the
    /// loop's exhaustion.
    Exhaustion(usize),
    /// It reads the fact through an optional, guarded, previous-visit, or
    /// template input.
    Read,
}

/// One claim a reachable state makes on one class of a producer's results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Claim {
    pub(crate) claimant: usize,
    pub(crate) by: ClaimBy,
    pub(crate) producer: usize,
    pub(crate) class: usize,
}

/// What the checks over every explored state found.
#[derive(Debug, Default)]
pub(crate) struct Findings {
    /// Every claim some reachable state makes.
    pub(crate) claims: HashSet<Claim>,
    /// Every (node, class) some reachable state settles.
    pub(crate) occurred: HashSet<(usize, usize)>,
    pub(crate) refusals: Vec<ConsumerRefusal>,
    /// Optional inputs some admitting state bypasses, as (reader, input).
    pub(crate) bypassed: BTreeSet<(usize, usize)>,
    /// Previous-visit inputs whose producer some continuing visit never runs.
    pub(crate) conditional_previous: BTreeSet<(usize, usize)>,
    /// Optional inputs whose presence depends on cancellation timing.
    pub(crate) timing_dependent: BTreeSet<(usize, usize)>,
    satisfied: BTreeSet<(usize, Phase, usize)>,
    /// Loops with a state that continues, and with one whose next visit is
    /// also supplied with state.
    continuing: BTreeSet<usize>,
    supplied: BTreeSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    First,
    Again,
}

impl Findings {
    fn refuse(&mut self, code: Code, location: String, message: String) {
        let refusal = ConsumerRefusal::new(code, location, message);
        if !self.refusals.contains(&refusal) {
            self.refusals.push(refusal);
        }
    }

    fn refuse_overlap(&mut self, model: &AdmissionModel, node: usize, key: &str) {
        let alternatives = if key == "again" {
            "again alternatives"
        } else {
            "alternatives"
        };
        self.refuse(
            Code::NonExclusiveAlternatives,
            format!("{}.{key}", model.location(node)),
            format!(
                "{alternatives} of {} are not mutually exclusive: two of them hold in one reachable state",
                model.describe(node)
            ),
        );
    }

    fn refuse_undecided(
        &mut self,
        model: &AdmissionModel,
        node: usize,
        producer: usize,
        input: &ModelInput,
    ) {
        self.refuse(
            Code::UndecidedOptionalInput,
            input.location.clone(),
            format!(
                "{} may still run after {} is admitted, so this optional input is not decided at the anchor",
                model.describe(producer),
                model.describe(node)
            ),
        );
    }

    fn refuse_unordered(
        &mut self,
        model: &AdmissionModel,
        site: usize,
        producer: usize,
        input: &ModelInput,
    ) {
        self.refuse(
            Code::TemplateInputNotAncestor,
            input.location.clone(),
            format!(
                "{} does not precede expansion {} and can run in the same visit, so nothing orders this template input",
                model.describe(producer),
                model.describe(site)
            ),
        );
    }
}

/// The analysis of one model under one set of result classes.
pub(crate) struct Reachability<'m> {
    model: &'m AdmissionModel,
    results: &'m ModelResults,
    limits: ExplorationLimits,
    scopes: BTreeMap<Option<usize>, Scope>,
}

impl<'m> Reachability<'m> {
    /// Explore every loop, innermost first.
    ///
    /// # Errors
    ///
    /// Refuses a scope over the limits.
    pub(crate) fn of_loops(
        model: &'m AdmissionModel,
        results: &'m ModelResults,
        limits: ExplorationLimits,
    ) -> Result<Self, ConsumerRefusal> {
        let mut analysis = Self {
            model,
            results,
            limits,
            scopes: BTreeMap::new(),
        };
        for item in model.inner_first() {
            analysis.explore(Some(item))?;
        }
        Ok(analysis)
    }

    /// Explore every loop and then the root, as one scope with every
    /// combination of its nodes' statuses. The reference `check` is held to.
    #[cfg(test)]
    pub(crate) fn of_ritual(
        model: &'m AdmissionModel,
        results: &'m ModelResults,
        limits: ExplorationLimits,
    ) -> Result<Self, ConsumerRefusal> {
        let mut analysis = Self::of_loops(model, results, limits)?;
        analysis.explore(None)?;
        Ok(analysis)
    }

    /// Check every explored state of the loops, and the root.
    ///
    /// # Errors
    ///
    /// Refuses a root with a question too large to answer.
    pub(crate) fn check(&self) -> Result<Findings, ConsumerRefusal> {
        let mut findings = self.check_explored();
        self.check_root(&mut findings)?;
        self.check_satisfiable(&mut findings);
        Ok(findings)
    }

    /// Check every explored state, the root's too: what `check` must find.
    #[cfg(test)]
    pub(crate) fn check_jointly(&self) -> Findings {
        let mut findings = self.check_explored();
        self.check_satisfiable(&mut findings);
        findings
    }

    fn check_explored(&self) -> Findings {
        let mut findings = Findings::default();
        for scope in self.scopes.values() {
            let continuation = scope.item.map(|item| self.continuation(item));
            for index in 0..scope.states.len() {
                self.check_state(scope, index, &mut findings);
                if let Some(continuation) = &continuation {
                    self.check_again(scope, index, continuation, &mut findings);
                }
            }
        }
        findings
    }

    fn lives_in(&self, node: usize, item: Option<usize>) -> bool {
        item.is_none_or(|item| {
            self.model.scope[node].is_some_and(|scope| self.model.encloses(item, scope))
        })
    }

    /// The producers whose settlement a node's admission or inputs observe.
    fn references(&self, node: usize) -> BTreeSet<usize> {
        let model = self.model;
        let described = &model.nodes[node];
        let mut found = BTreeSet::new();
        for alternative in model.first[node].iter().chain(&model.again[node]) {
            found.extend(&alternative.requirements);
            found.extend(alternative.atoms.iter().map(|atom| atom.producer));
        }
        found.extend(
            described
                .inputs
                .iter()
                .filter_map(|input| input.source.producer()),
        );
        for state in &described.states {
            found.extend(state.initial.producer());
            found.extend(state.previous.producer());
        }
        if let Some(cohort) = &described.cohort {
            found.extend(&cohort.members);
            found.extend(cohort.site);
        }
        found.extend(
            described
                .collection
                .as_ref()
                .and_then(ModelSource::producer),
        );
        found.remove(&node);
        found
    }

    fn layout(&self, item: Option<usize>) -> (Scope, Vec<usize>) {
        let model = self.model;
        let count = model.nodes.len();
        let locals: Vec<usize> = (0..count)
            .filter(|&node| {
                model.scope[node] == item
                    && model.nodes[node].kind != NodeKind::Exhaustion
                    && model.nodes[node].template_of.is_none()
            })
            .collect();
        let nested: Vec<usize> = (0..model.loops.len())
            .filter(|&index| model.loops[index].parent == item)
            .collect();
        let outside: Vec<usize> = (0..count)
            .filter(|&node| self.lives_in(node, item))
            .flat_map(|node| self.references(node))
            .filter(|&node| !self.lives_in(node, item))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let visible: BTreeSet<usize> = item.map_or_else(BTreeSet::new, |item| {
            (0..count)
                .filter(|&node| !self.lives_in(node, Some(item)))
                .flat_map(|node| self.references(node))
                .filter(|&node| self.lives_in(node, Some(item)))
                .chain([model.loops[item].exhaustion])
                .chain(nested.iter().map(|&inner| model.loops[inner].exhaustion))
                .collect()
        });
        let places = (0..count)
            .map(|node| {
                if item.is_some_and(|item| model.nodes[node].exhaustion_of == Some(item)) {
                    return Place::OwnExhaustion;
                }
                if let Some(position) = locals.iter().position(|&local| local == node) {
                    return Place::Local(position);
                }
                if let Some(position) = outside.iter().position(|&outer| outer == node) {
                    return Place::Outside(locals.len() + nested.len() + position);
                }
                nested
                    .iter()
                    .position(|&inner| self.lives_in(node, Some(inner)))
                    .map_or(Place::Nowhere, |position| {
                        let inner = &self.scopes[&Some(nested[position])];
                        Place::Nested(
                            position,
                            inner.visible.iter().position(|&shown| shown == node),
                        )
                    })
            })
            .collect();
        (
            Scope {
                item,
                locals,
                nested,
                places,
                states: Vec::new(),
                admissible_later: Vec::new(),
                while_continuing: Vec::new(),
                visible: visible.into_iter().collect(),
                summaries: Vec::new(),
                summary_successors: Vec::new(),
            },
            outside,
        )
    }

    fn too_large(&self, item: Option<usize>) -> ConsumerRefusal {
        ConsumerRefusal::new(
            Code::StateSpaceTooLarge,
            item.map_or_else(
                || "ritual".to_owned(),
                |index| self.model.location(self.model.loops[index].entry),
            ),
            format!(
                "{} has more than {} abstract states, or {} transitions between them; gate its parallel producers through a group, or test fewer of their results",
                self.model.describe_scope(item),
                self.limits.states,
                self.limits.transitions
            ),
        )
    }

    /// One node of the root depends on too much at once.
    fn question_too_large(&self, node: usize) -> ConsumerRefusal {
        ConsumerRefusal::new(
            Code::StateSpaceTooLarge,
            self.model.location(node),
            format!(
                "checking {} against what runs before it takes more than {} combinations of results at once, or the whole root more than {} moves between them; gate its parallel producers through a group, or test fewer of their results",
                self.model.describe(node),
                self.limits.states,
                self.limits.transitions
            ),
        )
    }

    /// The states a scope can start in: every result of every outside fact,
    /// on every kind of visit.
    fn initial_states(
        &self,
        scope: &Scope,
        outside: &[usize],
    ) -> Result<Vec<State>, ConsumerRefusal> {
        let mut product = 4_usize;
        for &node in outside {
            product = product
                .checked_mul(self.results.classes[node].len())
                .filter(|product| *product <= self.limits.states)
                .ok_or_else(|| self.too_large(scope.item))?;
        }
        let visits: &[(bool, bool)] = match scope.item {
            Some(item) if !self.model.nodes[self.model.loops[item].entry].single_visit => {
                &[(true, true), (true, false), (false, true), (false, false)]
            }
            _ => &[(true, true)],
        };
        let mut positions =
            vec![UNADMITTED; scope.locals.len() + scope.nested.len() + outside.len()];
        if let Some(item) = scope.item
            && let Place::Local(position) = scope.places[self.model.loops[item].entry]
        {
            positions[position] = PENDING;
        }
        let mut combinations = vec![positions];
        for (offset, &node) in outside.iter().enumerate() {
            let position = scope.locals.len() + scope.nested.len() + offset;
            combinations = combinations
                .iter()
                .flat_map(|combination| {
                    (0..self.results.classes[node].len()).map(move |class| {
                        let mut combination = combination.clone();
                        combination[position] = encode(FIRST_RESULT, class);
                        combination
                    })
                })
                .collect();
        }
        Ok(visits
            .iter()
            .flat_map(|&(first, last)| {
                combinations.iter().map(move |positions| State {
                    first,
                    last,
                    positions: positions.clone(),
                })
            })
            .collect())
    }

    fn explore(&mut self, item: Option<usize>) -> Result<(), ConsumerRefusal> {
        let (mut scope, outside) = self.layout(item);
        let mut known: HashMap<State, usize> = HashMap::new();
        let mut successors: Vec<Vec<usize>> = Vec::new();
        let mut transitions = 0;
        let initial = self.initial_states(&scope, &outside)?;
        // States are numbered in discovery order, which is also the order
        // they are expanded in.
        let mut discover =
            |scope: &mut Scope, successors: &mut Vec<Vec<usize>>, mut state: State| {
                self.settle_groups(scope, &mut state);
                if let Some(&index) = known.get(&state) {
                    return Ok(index);
                }
                let index = scope.states.len();
                if index == self.limits.states {
                    return Err(self.too_large(item));
                }
                known.insert(state.clone(), index);
                scope.states.push(state);
                successors.push(Vec::new());
                Ok(index)
            };
        for state in initial {
            discover(&mut scope, &mut successors, state)?;
        }
        let mut current = 0;
        while let Some(state) = scope.states.get(current).cloned() {
            for next in self.transitions(&scope, &state) {
                if transitions == self.limits.transitions {
                    return Err(self.too_large(item));
                }
                transitions += 1;
                let reached = discover(&mut scope, &mut successors, next)?;
                successors[current].push(reached);
            }
            current += 1;
        }
        scope.admissible_later = admissible_later(&scope, &successors);
        scope.while_continuing = self.while_continuing(&scope);
        if item.is_some() {
            self.summarize(&mut scope, &successors);
        }
        self.scopes.insert(item, scope);
        Ok(())
    }

    /// Project every state, not only exits, onto what the parent can observe.
    fn summarize(&self, scope: &mut Scope, successors: &[Vec<usize>]) {
        let mut known: HashMap<Vec<Status>, usize> = HashMap::new();
        let mut summary_of = Vec::with_capacity(scope.states.len());
        let mut summaries = Vec::new();
        for (index, state) in scope.states.iter().enumerate() {
            let summary: Vec<Status> = scope
                .visible
                .iter()
                .map(|&node| self.status(scope, state, node, Some(&scope.admissible_later[index])))
                .collect();
            summary_of.push(*known.entry(summary.clone()).or_insert_with(|| {
                summaries.push(summary);
                summaries.len() - 1
            }));
        }
        scope.summary_successors = vec![BTreeSet::new(); summaries.len()];
        scope.summaries = summaries;
        for (index, next) in successors.iter().enumerate() {
            for &reached in next {
                if summary_of[index] != summary_of[reached] {
                    scope.summary_successors[summary_of[index]].insert(summary_of[reached]);
                }
            }
        }
    }

    fn status(
        &self,
        scope: &Scope,
        state: &State,
        node: usize,
        later: Option<&Vec<bool>>,
    ) -> Status {
        let position = match scope.places[node] {
            Place::OwnExhaustion if self.exhausted(scope, state) => return Status::Settled(0),
            Place::OwnExhaustion => return Status::Unadmitted { possible: true },
            Place::Local(position) | Place::Outside(position) => position,
            Place::Nested(nested, _) => scope.locals.len() + nested,
            Place::Nowhere => return Status::Unseen,
        };
        let value = state.positions[position];
        // A fact from outside the scope has always settled.
        let possible = value != UNADMITTED || later.is_none_or(|later| later[position]);
        self.status_at(scope, node, value, possible)
    }

    /// The status of a node when the position that holds it has this value.
    fn status_at(&self, scope: &Scope, node: usize, value: u32, possible: bool) -> Status {
        match scope.places[node] {
            Place::Nested(nested, shown) => {
                if value == UNADMITTED && !possible {
                    return Status::Unadmitted { possible: false };
                }
                match shown {
                    Some(shown) if value >= FIRST_SUMMARY => {
                        let inner = &self.scopes[&Some(scope.nested[nested])];
                        inner.summaries[decode(FIRST_SUMMARY, value)][shown]
                    }
                    _ => Status::Unseen,
                }
            }
            _ => match value {
                UNADMITTED => Status::Unadmitted { possible },
                PENDING => Status::Pending,
                CANCELLED => Status::Cancelled,
                value => Status::Settled(decode(FIRST_RESULT, value)),
            },
        }
    }

    /// The result a node settled with.
    fn result_of(&self, node: usize, status: Status) -> Option<&NodeResult> {
        match status {
            Status::Settled(class) => self.results.classes[node].get(class),
            _ => None,
        }
    }

    fn settled_result(&self, scope: &Scope, state: &State, node: usize) -> Option<&NodeResult> {
        self.result_of(node, self.status(scope, state, node, None))
    }

    fn is_final(&self, scope: &Scope, state: &State, node: usize) -> bool {
        self.status(scope, state, node, None).is_final()
    }

    fn is_expanded(&self, scope: &Scope, state: &State, site: usize) -> bool {
        self.status(scope, state, site, None)
            .is_expanded(&self.results.classes[site])
    }

    fn atom_holds(&self, scope: &Scope, state: &State, atom: &ModelAtom) -> bool {
        self.settled_result(scope, state, atom.producer)
            .is_some_and(|result| atom.accepts(result))
    }

    /// Whether a required source is supplied to `reader` in this state.
    fn supplied(&self, scope: &Scope, state: &State, reader: usize, source: &ModelSource) -> bool {
        let own_fact = matches!(
            source,
            ModelSource::State(producer, _)
                | ModelSource::Disposition(producer)
                | ModelSource::VisitNumber(producer)
                if *producer == reader
        );
        own_fact
            || source.producer().is_none_or(|producer| {
                self.supplies(source, self.status(scope, state, producer, None))
            })
    }

    /// Whether a producer with this status supplies the source.
    fn supplies(&self, source: &ModelSource, status: Status) -> bool {
        let result = |producer: usize| self.result_of(producer, status);
        match source {
            ModelSource::Slot(producer, slot) => {
                result(*producer).is_some_and(|result| result.slots.contains(slot))
            }
            ModelSource::Evidence(producer, _) => {
                result(*producer).is_some_and(|result| carries_evidence(result.disposition))
            }
            ModelSource::State(..) | ModelSource::Disposition(_) | ModelSource::VisitNumber(_) => {
                status.is_final()
            }
            ModelSource::VisitLimit(_) | ModelSource::Given => true,
        }
    }

    /// Whether one first-visit alternative of `node` holds, apart from the
    /// continuation-only conjunct.
    fn holds(
        &self,
        scope: &Scope,
        state: &State,
        node: usize,
        alternative: &ModelAlternative,
        entering: bool,
    ) -> bool {
        let described = &self.model.nodes[node];
        alternative
            .frontier
            .iter()
            .all(|&anchor| self.is_final(scope, state, anchor))
            && alternative
                .atoms
                .iter()
                .all(|atom| self.atom_holds(scope, state, atom))
            // A site's collection is a requirement (plan §4.9 item 2): a
            // producer that resolved without the slot admits no Expansion.
            && described
                .collection
                .as_ref()
                .is_none_or(|collection| self.supplied(scope, state, node, collection))
            && described.inputs.iter().all(|input| {
                if let Some((classifier, label)) = &input.guard {
                    // Only a resolved classifier proves a label absent.
                    return self
                        .settled_result(scope, state, *classifier)
                        .is_some_and(|result| {
                            result.disposition == Disposition::Resolved
                                && (!result.labels.contains(label)
                                    || self.supplied(scope, state, node, &input.source))
                        });
                }
                let own_visit = matches!(
                    input.source,
                    ModelSource::State(entry, _) | ModelSource::VisitNumber(entry)
                        if scope.item.is_some_and(|item| self.model.loops[item].entry == entry)
                );
                input.optional || own_visit || self.supplied(scope, state, node, &input.source)
            })
            && (!entering
                || described
                    .states
                    .iter()
                    .all(|declared| self.supplied(scope, state, node, &declared.initial)))
    }

    fn admits(
        &self,
        scope: &Scope,
        state: &State,
        node: usize,
        alternative: &ModelAlternative,
        entering: bool,
    ) -> bool {
        self.holds(scope, state, node, alternative, entering)
            && (!self.model.runs_before_continuation[node] || self.continues(scope, state))
    }

    /// Whether an `again` alternative holds at this visit's decision point.
    fn decides_again(&self, scope: &Scope, state: &State, alternative: &ModelAlternative) -> bool {
        alternative
            .decision_point
            .iter()
            .all(|&anchor| self.is_final(scope, state, anchor))
            && alternative
                .atoms
                .iter()
                .all(|atom| self.atom_holds(scope, state, atom))
    }

    fn any_again(&self, scope: &Scope, state: &State) -> bool {
        scope.item.is_some_and(|item| {
            self.model.again[self.model.loops[item].entry]
                .iter()
                .any(|alternative| self.decides_again(scope, state, alternative))
        })
    }

    fn exhausted(&self, scope: &Scope, state: &State) -> bool {
        state.last && self.any_again(scope, state)
    }

    fn continues(&self, scope: &Scope, state: &State) -> bool {
        !state.last && self.any_again(scope, state)
    }

    /// Record the result of each static group whose members are all final.
    /// Members settle independently, so this is a function of the state.
    fn settle_groups(&self, scope: &Scope, state: &mut State) {
        let cancelled: MemberResult = BTreeSet::from([disposition_name(Disposition::Cancelled)]);
        for (position, &node) in scope.locals.iter().enumerate() {
            let Some(cohort) = &self.model.nodes[node].cohort else {
                continue;
            };
            if cohort.site.is_some() || state.positions[position] != UNADMITTED {
                continue;
            }
            let results: Option<Vec<MemberResult>> = cohort
                .members
                .iter()
                .map(|&member| match self.status(scope, state, member, None) {
                    Status::Settled(class) => {
                        Some(self.results.classes[member][class].member_labels())
                    }
                    Status::Cancelled => Some(cancelled.clone()),
                    _ => None,
                })
                .collect();
            let Some(results) = results else { continue };
            let set = outcome_set(
                &cohort.outcomes,
                &results.iter().map(|result| (result, 1)).collect::<Vec<_>>(),
                cohort.fail_fast.as_ref(),
            );
            state.positions[position] = encode(FIRST_RESULT, self.outcome_class(node, &set));
        }
    }

    /// The class of the result a cohort settles with.
    fn outcome_class(&self, node: usize, outcomes: &BTreeSet<Name>) -> usize {
        let index = self.results.labels_of[node]
            .iter()
            .position(|labels| labels == outcomes)
            .expect("a cohort's alphabet holds every outcome set its members reach");
        self.results.class_of[node][index]
    }

    fn transitions(&self, scope: &Scope, state: &State) -> Vec<State> {
        let mut next = Vec::new();
        let mut advance = |position: usize, value: u32| {
            let mut state = state.clone();
            state.positions[position] = value;
            next.push(state);
        };
        for (position, &node) in scope.locals.iter().enumerate() {
            match state.positions[position] {
                UNADMITTED => self.admissions(scope, state, node, &mut |value| {
                    advance(position, value);
                }),
                PENDING => {
                    for class in 0..self.results.classes[node].len() {
                        advance(position, encode(FIRST_RESULT, class));
                    }
                    if self.stop_has_fired(scope, state, node) {
                        advance(position, CANCELLED);
                    }
                }
                _ => {}
            }
        }
        for (offset, &item) in scope.nested.iter().enumerate() {
            let position = scope.locals.len() + offset;
            let inner = &self.scopes[&Some(item)];
            match state.positions[position] {
                UNADMITTED => {
                    let entry = self.model.loops[item].entry;
                    if self.model.first[entry]
                        .iter()
                        .any(|alternative| self.admits(scope, state, entry, alternative, true))
                    {
                        advance(position, PENDING);
                    }
                }
                PENDING => {
                    for summary in 0..inner.summaries.len() {
                        advance(position, encode(FIRST_SUMMARY, summary));
                    }
                }
                value => {
                    for &summary in &inner.summary_successors[decode(FIRST_SUMMARY, value)] {
                        advance(position, encode(FIRST_SUMMARY, summary));
                    }
                }
            }
        }
        next
    }

    fn admissions(&self, scope: &Scope, state: &State, node: usize, advance: &mut dyn FnMut(u32)) {
        let described = &self.model.nodes[node];
        match described.kind {
            NodeKind::Summon | NodeKind::Site => {
                // An entry of this scope is pending from the start.
                if self.model.first[node]
                    .iter()
                    .any(|alternative| self.admits(scope, state, node, alternative, false))
                {
                    if described.kind == NodeKind::Site {
                        // A site runs nothing: it settles at once.
                        for class in 0..self.results.classes[node].len() {
                            advance(encode(FIRST_RESULT, class));
                        }
                    } else {
                        advance(PENDING);
                    }
                }
            }
            NodeKind::Group | NodeKind::Gather | NodeKind::Exhaustion => {
                // A static group settles with its members, and an exhaustion
                // with its loop; a dynamic cohort may settle any way once its
                // population is fixed.
                let site = described.cohort.as_ref().and_then(|cohort| cohort.site);
                if site.is_some_and(|site| self.is_expanded(scope, state, site)) {
                    for class in 0..self.results.classes[node].len() {
                        advance(encode(FIRST_RESULT, class));
                    }
                }
            }
        }
    }

    /// Whether the fail-fast stop of a member's group has fired.
    fn stop_has_fired(&self, scope: &Scope, state: &State, member: usize) -> bool {
        let Some(cohort) = self.model.nodes[member]
            .group_of
            .and_then(|group| self.model.nodes[group].cohort.as_ref())
        else {
            return false;
        };
        let Some(fail_fast) = &cohort.fail_fast else {
            return false;
        };
        let settled: Vec<MemberResult> = cohort
            .members
            .iter()
            .filter_map(|&member| self.settled_result(scope, state, member))
            .map(NodeResult::member_labels)
            .collect();
        let members = u64::try_from(cohort.members.len()).expect("membership fits in u64");
        stopped_over(
            fail_fast,
            &settled.iter().map(|result| (result, 1)).collect::<Vec<_>>(),
            members,
        )
    }
}

/// Per state, the positions admitted there or in some state reachable from it.
///
/// Progress is monotone, so later states have more positions admitted; visiting
/// the most advanced states first settles nearly everything in one pass.
fn admissible_later(scope: &Scope, successors: &[Vec<usize>]) -> Vec<Vec<bool>> {
    let width = scope.locals.len() + scope.nested.len();
    let mut later: Vec<Vec<bool>> = scope
        .states
        .iter()
        .map(|state| {
            state.positions[..width]
                .iter()
                .map(|value| *value != UNADMITTED)
                .collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..scope.states.len()).collect();
    order.sort_by_key(|&index| {
        std::cmp::Reverse(
            scope.states[index].positions[..width]
                .iter()
                .map(|value| u64::from((*value).min(FIRST_RESULT)))
                .sum::<u64>(),
        )
    });
    loop {
        let mut changed = false;
        for &index in &order {
            let mut reached = std::mem::take(&mut later[index]);
            for &next in &successors[index] {
                for (mine, theirs) in reached.iter_mut().zip(&later[next]) {
                    changed |= *theirs && !*mine;
                    *mine |= *theirs;
                }
            }
            later[index] = reached;
        }
        if !changed {
            return later;
        }
    }
}

// Checks over every explored state.
impl Reachability<'_> {
    fn check_state(&self, scope: &Scope, index: usize, findings: &mut Findings) {
        let state = &scope.states[index];
        let later = &scope.admissible_later[index];
        let entry = scope.item.map(|item| self.model.loops[item].entry);
        if let Some(item) = scope.item
            && self.exhausted(scope, state)
        {
            findings
                .occurred
                .insert((self.model.loops[item].exhaustion, 0));
        }
        for (position, &node) in scope.locals.iter().enumerate() {
            if let Status::Settled(class) = self.status(scope, state, node, None) {
                findings.occurred.insert((node, class));
            }
            if Some(node) != entry
                && matches!(
                    self.model.nodes[node].kind,
                    NodeKind::Summon | NodeKind::Site
                )
            {
                let unadmitted = state.positions[position] == UNADMITTED;
                self.check_admission(scope, state, later, node, false, unadmitted, findings);
            }
        }
        for (offset, &item) in scope.nested.iter().enumerate() {
            let unadmitted = state.positions[scope.locals.len() + offset] == UNADMITTED;
            let node = self.model.loops[item].entry;
            self.check_admission(scope, state, later, node, true, unadmitted, findings);
        }
        self.check_templates(scope, state, later, findings);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one admission is judged in one state of one scope; a struct would only rename the list"
    )]
    fn check_admission(
        &self,
        scope: &Scope,
        state: &State,
        later: &Vec<bool>,
        node: usize,
        entering: bool,
        unadmitted: bool,
        findings: &mut Findings,
    ) {
        let model = self.model;
        for (position, alternative) in model.first[node].iter().enumerate() {
            if self.holds(scope, state, node, alternative, entering) {
                findings.satisfied.insert((node, Phase::First, position));
            }
        }
        let admitting: Vec<usize> = (0..model.first[node].len())
            .filter(|&position| {
                self.admits(scope, state, node, &model.first[node][position], entering)
            })
            .collect();
        let holding = admitting.len();
        if holding >= 2 {
            findings.refuse_overlap(model, node, "when");
        }
        if holding == 0 || !unadmitted {
            return;
        }
        for &position in &admitting {
            self.note_admission(scope, state, node, position, entering, findings);
        }
        for (position, input) in model.nodes[node].inputs.iter().enumerate() {
            let read = (node, position);
            let awaited = !input.optional || model.undeliverable.contains(&read);
            let Some(producer) = input.source.producer().filter(|_| !awaited) else {
                continue;
            };
            let same_visit = !entering && model.upstream_in_visit(producer, node);
            let reclassifiable = (!input.previous || model.bypassed.contains(&read))
                && input.source.is_fact()
                && producer != node;
            if same_visit
                && reclassifiable
                && self
                    .status(scope, state, producer, Some(later))
                    .is_impossible()
            {
                findings.bypassed.insert(read);
            }
            if input.previous && !same_visit {
                continue;
            }
            self.note_timing(scope, state, read, producer, findings);
            if !self.decided(scope, state, producer, later) {
                findings.refuse_undecided(model, node, producer, input);
            }
        }
    }

    /// Record what one admitting alternative anchors on and consumes.
    fn note_admission(
        &self,
        scope: &Scope,
        state: &State,
        node: usize,
        position: usize,
        entering: bool,
        findings: &mut Findings,
    ) {
        let model = self.model;
        let described = &model.nodes[node];
        let alternative = &model.first[node][position];
        let by = ClaimBy::First(position);
        let anchors = alternative
            .frontier
            .iter()
            .copied()
            .chain(alternative.atoms.iter().map(|atom| atom.producer));
        // A site's anchor is its collection, which it consumes only as a slot.
        if described.kind != NodeKind::Site {
            for anchor in anchors {
                self.note_claim(scope, state, node, by, anchor, findings);
            }
        }
        for source in described.required_sources(entering) {
            self.note_consumed(scope, state, node, by, source, findings);
        }
        for input in &described.inputs {
            let current = input
                .source
                .producer()
                .is_some_and(|producer| !input.previous || model.upstream_in_visit(producer, node));
            let selected = input.guard.as_ref().is_none_or(|(classifier, label)| {
                self.settled_result(scope, state, *classifier)
                    .is_some_and(|result| result.labels.contains(label))
            });
            if (input.optional || input.guard.is_some()) && current && selected {
                self.note_consumed(scope, state, node, ClaimBy::Read, &input.source, findings);
            }
        }
    }

    /// Record a claim on a source that is a settled fact supplied here.
    fn note_consumed(
        &self,
        scope: &Scope,
        state: &State,
        claimant: usize,
        by: ClaimBy,
        source: &ModelSource,
        findings: &mut Findings,
    ) {
        if let Some(producer) = source.producer()
            && source.is_fact()
            && self.supplied(scope, state, claimant, source)
        {
            self.note_claim(scope, state, claimant, by, producer, findings);
        }
    }

    /// Record a claim on whatever `producer` settled with in this state.
    fn note_claim(
        &self,
        scope: &Scope,
        state: &State,
        claimant: usize,
        by: ClaimBy,
        producer: usize,
        findings: &mut Findings,
    ) {
        if let Status::Settled(class) = self.status(scope, state, producer, None) {
            findings.claims.insert(Claim {
                claimant,
                by,
                producer,
                class,
            });
        }
    }

    /// A member's presence depends on timing when it can be cancelled in a
    /// state that admits the reader.
    fn note_timing(
        &self,
        scope: &Scope,
        state: &State,
        read: (usize, usize),
        producer: usize,
        findings: &mut Findings,
    ) {
        if self.model.is_fail_fast_member(producer)
            && self.status(scope, state, producer, None) == Status::Cancelled
        {
            findings.timing_dependent.insert(read);
        }
    }

    /// Every template input must already be fixed when its site admits members.
    fn check_templates(
        &self,
        scope: &Scope,
        state: &State,
        later: &Vec<bool>,
        findings: &mut Findings,
    ) {
        let model = self.model;
        for &site in &scope.locals {
            let Some(template) = model.nodes[site].template else {
                continue;
            };
            if !self.is_expanded(scope, state, site) {
                continue;
            }
            for input in &model.nodes[template].inputs {
                self.note_consumed(
                    scope,
                    state,
                    template,
                    ClaimBy::Read,
                    &input.source,
                    findings,
                );
                let Some(producer) = input.source.producer() else {
                    continue;
                };
                if !model.precedes[producer][site]
                    && !self
                        .status(scope, state, producer, Some(later))
                        .is_impossible()
                {
                    findings.refuse_unordered(model, site, producer, input);
                }
            }
        }
    }

    /// What a continuation of one loop decides.
    fn continuation(&self, item: usize) -> Continuation<'_> {
        let model = self.model;
        let mut continuation = Continuation {
            item,
            previous: Vec::new(),
            exits: Vec::new(),
        };
        for (node, described) in model.nodes.iter().enumerate() {
            for (input, read) in described.inputs.iter().enumerate() {
                if let (true, Some(producer)) = (read.previous, read.source.producer()) {
                    continuation.previous.push(((node, input), producer));
                }
            }
            if !self.lives_in(node, Some(item)) && model.reaches_continuation(node, item) {
                continuation
                    .exits
                    .extend(model.first[node].iter().filter_map(|alternative| {
                        let inside = |producer: &usize| self.lives_in(*producer, Some(item));
                        let anchors: Vec<usize> = alternative
                            .frontier
                            .iter()
                            .copied()
                            .filter(inside)
                            .collect();
                        let atoms = alternative
                            .atoms
                            .iter()
                            .filter(|atom| inside(&atom.producer))
                            .collect();
                        (!anchors.is_empty()).then_some(Exit {
                            node,
                            anchors,
                            atoms,
                        })
                    }));
            }
        }
        continuation
    }

    fn check_again(
        &self,
        scope: &Scope,
        index: usize,
        continuation: &Continuation<'_>,
        findings: &mut Findings,
    ) {
        let model = self.model;
        let (state, later) = (&scope.states[index], &scope.admissible_later[index]);
        let item = continuation.item;
        let entry = model.loops[item].entry;
        let deciding: Vec<usize> = (0..model.again[entry].len())
            .filter(|&position| self.decides_again(scope, state, &model.again[entry][position]))
            .collect();
        findings.satisfied.extend(
            deciding
                .iter()
                .map(|&position| (entry, Phase::Again, position)),
        );
        if state.last {
            for &position in &deciding {
                let by = ClaimBy::Exhaustion(position);
                let exhaustion = model.loops[item].exhaustion;
                for atom in &model.again[entry][position].atoms {
                    self.note_claim(scope, state, exhaustion, by, atom.producer, findings);
                }
            }
        }
        if deciding.len() >= 2 {
            findings.refuse_overlap(model, entry, "again");
        }
        if state.last || deciding.is_empty() {
            return;
        }
        findings.continuing.insert(item);
        let supplied = model.nodes[entry].states.iter().all(|declared| {
            if let ModelSource::Slot(producer, _) = &declared.previous
                && self
                    .status(scope, state, *producer, Some(later))
                    .is_impossible()
            {
                findings.refuse(
                    Code::PreviousNotAdmitted,
                    format!("{}.state.{}.previous", model.location(entry), declared.name),
                    format!(
                        "{} never runs on some visit that continues, so the next visit could not be admitted",
                        model.describe(*producer)
                    ),
                );
            }
            self.supplied(scope, state, entry, &declared.previous)
        });
        if supplied {
            findings.supplied.insert(item);
            for &position in &deciding {
                let alternative = &model.again[entry][position];
                let atoms = alternative.atoms.iter().map(|atom| atom.producer);
                for producer in alternative.frontier.iter().copied().chain(atoms) {
                    let by = ClaimBy::Again(position);
                    self.note_claim(scope, state, entry, by, producer, findings);
                }
            }
        }
        self.check_previous_reads(scope, index, continuation, supplied, findings);
        self.check_exits(scope, state, continuation, findings);
    }

    /// Previous-visit reads are decided when the next visit is admitted.
    fn check_previous_reads(
        &self,
        scope: &Scope,
        index: usize,
        continuation: &Continuation<'_>,
        supplied: bool,
        findings: &mut Findings,
    ) {
        let model = self.model;
        let (state, later) = (&scope.states[index], &scope.admissible_later[index]);
        let item = continuation.item;
        for &(read, producer) in &continuation.previous {
            let (node, position) = read;
            let described = &model.nodes[node];
            let input = &described.inputs[position];
            let owned = input.previous_loop == Some(item);
            if described.exact_reuse
                && owned
                && self
                    .status(scope, state, producer, Some(later))
                    .is_impossible()
            {
                findings.conditional_previous.insert(read);
            }
            if !supplied
                || !(owned || node == model.loops[item].entry)
                || model.undeliverable.contains(&read)
            {
                continue;
            }
            let source = &input.source;
            self.note_consumed(scope, state, node, ClaimBy::Read, source, findings);
            self.note_timing(scope, state, read, producer, findings);
            if !self.decided(scope, state, producer, later) {
                findings.refuse(
                    Code::UndecidedBackEdgeInput,
                    input.location.clone(),
                    format!(
                        "{} may still run when the next visit of {} is admitted, so this previous-visit input is not decided",
                        model.describe(producer),
                        model.describe_scope(Some(item))
                    ),
                );
            }
        }
    }

    /// A continuing visit must not also satisfy an exit that can reach a
    /// continuation of an enclosing loop.
    fn check_exits(
        &self,
        scope: &Scope,
        state: &State,
        continuation: &Continuation<'_>,
        findings: &mut Findings,
    ) {
        let model = self.model;
        for exit in &continuation.exits {
            if exit
                .anchors
                .iter()
                .all(|&anchor| self.is_final(scope, state, anchor))
                && exit
                    .atoms
                    .iter()
                    .all(|atom| self.atom_holds(scope, state, atom))
            {
                findings.refuse(
                    Code::ExitNotExclusiveWithAgain,
                    model.location(exit.node),
                    format!(
                        "{} can leave {} on a visit that also continues, and it can reach a continuation",
                        model.describe(exit.node),
                        model.describe_scope(Some(continuation.item))
                    ),
                );
            }
        }
    }

    /// The producer has its final record here, or can never be admitted here.
    fn decided(&self, scope: &Scope, state: &State, producer: usize, later: &Vec<bool>) -> bool {
        if matches!(scope.places[producer], Place::Outside(_)) {
            // An outside fact is decided only when it precedes this visit.
            return scope
                .item
                .is_some_and(|item| self.model.precedes[producer][self.model.loops[item].entry]);
        }
        let status = self.status(scope, state, producer, Some(later));
        status.is_final() || status.is_impossible()
    }

    /// Every authored alternative must hold in some reachable state.
    fn check_satisfiable(&self, findings: &mut Findings) {
        let model = self.model;
        let mut unsatisfied = Vec::new();
        for (node, described) in model.nodes.iter().enumerate() {
            for (phase, alternatives, key) in [
                (Phase::First, &model.first[node], "when"),
                (Phase::Again, &model.again[node], "again"),
            ] {
                for (position, alternative) in alternatives.iter().enumerate() {
                    if !findings.satisfied.contains(&(node, phase, position)) {
                        unsatisfied.push(self.unsatisfiable(node, key, alternative));
                    }
                }
            }
            if let Some(item) = described.entry_of
                && findings.continuing.contains(&item)
                && !findings.supplied.contains(&item)
            {
                unsatisfied.push(ConsumerRefusal::new(
                    Code::UnsatisfiableAdmission,
                    format!("{}.state", model.location(node)),
                    format!(
                        "no visit that continues supplies every previous source, so {} could never run a second visit",
                        model.describe_scope(Some(item))
                    ),
                ));
            }
        }
        // A fact no state has is reported as such, before the rules that would
        // otherwise describe its consequences.
        unsatisfied.append(&mut findings.refusals);
        findings.refusals = unsatisfied;
    }

    fn unsatisfiable(
        &self,
        node: usize,
        key: &str,
        alternative: &ModelAlternative,
    ) -> ConsumerRefusal {
        let model = self.model;
        let waits: BTreeSet<String> = alternative
            .requirements
            .iter()
            .map(|&producer| model.describe(producer))
            .collect();
        ConsumerRefusal::new(
            Code::UnsatisfiableAdmission,
            format!("{}.{key}", model.location(node)),
            format!(
                "no reachable state satisfies this admission of {} (it needs {})",
                model.describe(node),
                waits.into_iter().collect::<Vec<_>>().join(", ")
            ),
        )
    }
}

// Once facts and lifting.
impl Reachability<'_> {
    /// The class that stands for a cancelled producer.
    pub(crate) fn cancelled_class(&self, producer: usize) -> usize {
        self.results.classes[producer].len()
    }

    /// Whether the fact never coexists with a continuation of `item`, and so
    /// occurs at most once per visit of the loop around it. A fact the scope
    /// cannot see is not shown to be one.
    fn once_in(&self, item: usize, producer: usize, fact: &FactResults) -> bool {
        let observations: Vec<_> = self.scopes[&Some(item)].while_continuing[producer]
            .iter()
            .map(|settlement| (true, *settlement))
            .collect();
        is_once_fact_on_continuing_visits(&observations, fact)
    }

    /// Per node, how it stands in the states that continue the loop.
    fn while_continuing(&self, scope: &Scope) -> Vec<BTreeSet<FactSettlement>> {
        let mut found = vec![BTreeSet::new(); self.model.nodes.len()];
        for state in &scope.states {
            if !self.continues(scope, state) {
                continue;
            }
            for (node, settlements) in found.iter_mut().enumerate() {
                settlements.insert(match self.status(scope, state, node, None) {
                    Status::Settled(class) => FactSettlement::Settled(class),
                    Status::Cancelled => FactSettlement::Settled(self.cancelled_class(node)),
                    Status::Unadmitted { .. } | Status::Pending => FactSettlement::Unsettled,
                    Status::Unseen if Self::hides_nothing_settled(scope, state, node) => {
                        FactSettlement::Unsettled
                    }
                    Status::Unseen => FactSettlement::Unknown,
                });
            }
        }
        found
    }

    /// A nested loop that has not been entered or summarized yet has settled
    /// nothing, so it hides no fact.
    fn hides_nothing_settled(scope: &Scope, state: &State, producer: usize) -> bool {
        let Place::Nested(nested, _) = scope.places[producer] else {
            return false;
        };
        state.positions[scope.locals.len() + nested] < FIRST_SUMMARY
    }

    /// Whether the fact occurs in some reachable state of its own scope.
    pub(crate) fn occurs(&self, producer: usize, fact: &FactResults) -> bool {
        self.model.scope[producer].is_none_or(|item| {
            let scope = &self.scopes[&Some(item)];
            scope.states.iter().any(|state| {
                matches!(
                    self.status(scope, state, producer, None),
                    Status::Settled(class) if fact.contains(&class)
                )
            })
        })
    }

    /// The outermost scope in which the fact still occurs at most once per
    /// visit of everything it left.
    pub(crate) fn lift(&self, producer: usize, fact: &FactResults) -> Option<usize> {
        let scope = self.model.scope[producer];
        let once = self
            .model
            .chain(scope)
            .into_iter()
            .filter(|&item| self.once_in(item, producer, fact))
            .collect();
        lift_fact_scope(&self.model.loop_parents(), scope, &once)
            .expect("the loop forest lists every loop's parent and has no cycle")
    }

    /// The classes of `producer` one atom accepts.
    pub(crate) fn accepted(&self, atom: &ModelAtom) -> BTreeSet<usize> {
        self.results.classes[atom.producer]
            .iter()
            .enumerate()
            .filter(|(_, result)| atom.accepts(result))
            .map(|(class, _)| class)
            .collect()
    }

    /// The classes of `producer` that satisfy every atom naming it and resolve
    /// every slot listed.
    pub(crate) fn anchoring(
        &self,
        producer: usize,
        atoms: &[ModelAtom],
        slots: &BTreeSet<&giwri_grammar::Name>,
    ) -> BTreeSet<usize> {
        self.results.classes[producer]
            .iter()
            .enumerate()
            .filter(|(_, result)| {
                atoms
                    .iter()
                    .filter(|atom| atom.producer == producer)
                    .all(|atom| atom.accepts(result))
                    && slots.iter().all(|slot| result.slots.contains(*slot))
            })
            .map(|(class, _)| class)
            .collect()
    }
}

#[cfg(test)]
pub(crate) use observation::{Observations, ObservedState};

/// What the explorer reached, in names, for conformance tests.
#[cfg(test)]
mod observation {
    use super::{Place, Reachability, Scope, State, Status};
    use crate::NodeResult;
    use crate::admission_model::NodeKind;
    use giwri_grammar::Name;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
    #[expect(
        clippy::struct_excessive_bools,
        reason = "each is one independent dimension of an abstract state"
    )]
    pub(crate) struct ObservedState {
        pub(crate) first: bool,
        pub(crate) last: bool,
        pub(crate) continues: bool,
        pub(crate) exhausted: bool,
        /// Each visible node: absent while unadmitted, else `pending`,
        /// `cancelled`, or the disposition and labels of every result its
        /// class stands for, separated by `|`. A loop's exhaustion is named
        /// `exhausted:<entry>`.
        pub(crate) nodes: BTreeMap<String, String>,
    }

    pub(crate) struct Observations {
        pub(crate) states: Vec<ObservedState>,
        pub(crate) transitions: BTreeSet<(usize, usize)>,
    }

    impl Observations {
        /// The states no transition leaves.
        pub(crate) fn terminal(&self) -> impl Iterator<Item = &ObservedState> {
            self.states
                .iter()
                .enumerate()
                .filter(|(index, _)| !self.transitions.iter().any(|(from, _)| from == index))
                .map(|(_, state)| state)
        }

        pub(crate) fn moves(
            &self,
            from: impl Fn(&ObservedState) -> bool,
            to: impl Fn(&ObservedState) -> bool,
        ) -> bool {
            self.transitions
                .iter()
                .any(|&(a, b)| from(&self.states[a]) && to(&self.states[b]))
        }
    }

    impl ObservedState {
        pub(crate) fn is(&self, node: &str, status: &str) -> bool {
            self.nodes
                .get(node)
                .is_some_and(|found| found.split('|').any(|one| one == status))
        }
    }

    impl Reachability<'_> {
        /// The states of one loop by its entry's name, or of the root.
        pub(crate) fn observe(
            &self,
            entry: Option<&str>,
            alphabet: &BTreeMap<Name, Vec<NodeResult>>,
        ) -> Observations {
            let scope =
                self.scopes
                    .values()
                    .find(|scope| {
                        scope.item.map(|item| {
                            self.model.nodes[self.model.loops[item].entry].name.as_str()
                        }) == entry
                    })
                    .unwrap();
            let states = scope
                .states
                .iter()
                .map(|state| self.observe_state(scope, state, alphabet))
                .collect();
            let mut transitions = BTreeSet::new();
            for (from, state) in scope.states.iter().enumerate() {
                for mut next in self.transitions(scope, state) {
                    self.settle_groups(scope, &mut next);
                    let to = scope
                        .states
                        .iter()
                        .position(|known| *known == next)
                        .unwrap();
                    transitions.insert((from, to));
                }
            }
            Observations {
                states,
                transitions,
            }
        }

        fn observe_state(
            &self,
            scope: &Scope,
            state: &State,
            alphabet: &BTreeMap<Name, Vec<NodeResult>>,
        ) -> ObservedState {
            let mut nodes = BTreeMap::new();
            for (node, described) in self.model.nodes.iter().enumerate() {
                if scope.places[node] == Place::Nowhere {
                    continue;
                }
                let shown = match self.status(scope, state, node, None) {
                    Status::Unadmitted { .. } | Status::Unseen => continue,
                    Status::Pending => "pending".to_owned(),
                    Status::Cancelled => "cancelled".to_owned(),
                    Status::Settled(_) if described.kind == NodeKind::Exhaustion => {
                        "resolved".to_owned()
                    }
                    Status::Settled(class) => alphabet
                        .get(&described.name)
                        .into_iter()
                        .flatten()
                        .zip(&self.results.class_of[node])
                        .filter(|(_, of)| **of == class)
                        .map(|(result, _)| {
                            std::iter::once(result.disposition.key())
                                .chain(result.labels.iter().map(Name::as_str))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join("|"),
                };
                let name = if described.kind == NodeKind::Exhaustion {
                    format!("exhausted:{}", described.name)
                } else {
                    described.name.to_string()
                };
                nodes.insert(name, shown);
            }
            ObservedState {
                first: state.first,
                last: state.last,
                continues: self.continues(scope, state),
                exhausted: self.exhausted(scope, state),
                nodes,
            }
        }
    }
}
