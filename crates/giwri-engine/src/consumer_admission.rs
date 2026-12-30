//! The pull scheduler of the consumer-declared (0.6) runtime.
//!
//! Durable authority is the immutable fact graph: Activations, `Exhaustion`s,
//! `GroupResult`s, `ExpansionInstance`s and `GatherResolution`s, each with its
//! scope path, its anchors, and the facts it read. [`AdmissionProjection`] is a derived view of those facts and
//! [`ConsumerScheduler::decide`] is a pure function of it and the validated
//! [`ConsumerExecutionPlan`]: it never re-derives alternatives, frontiers,
//! decision points or the loop forest, and a projection rebuilt from the same
//! records yields the same decisions, which is what makes resume sound.
//!
//! The step mirrors the reference model's (`spikes/admission-model`,
//! configuration `rev8_3`): cohort results and stops, then exhaustions, then
//! admissions, repeated by the caller to a fixpoint. History is resolved by
//! the bounded causal walk (§5.4 revision 8, latest hit), a guarded input by
//! its current occurrence only.

use crate::AdmissionKind;
use giwri_domain::{Disposition, RecordId};
use giwri_grammar::Name;
use giwri_ritual::{
    ConsumerExecutionPlan, MAX_CONSUMER_ACTIVATIONS, MemberResult, PlanAlternative, PlanCohort,
    PlanNode, PlanNodeKind, PlanSource, PlanTest, fail_fast_fires, settle_cohort,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

/// A scope: the visits enclosing a fact, outermost first, as (loop, ordinal).
pub type VisitPath = Vec<(usize, u32)>;

/// What a settled fact offers its readers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettledResult {
    /// Its disposition.
    pub disposition: Disposition,
    /// Its outcome set; `None` when it has no outcome contract or failed.
    pub labels: Option<BTreeSet<Name>>,
    /// The slots it resolved.
    pub slots: BTreeSet<Name>,
    /// Which of its node's value, detail and attempt tests
    /// ([`giwri_ritual::PlanNode::tests`]) it satisfies.
    pub tests: BTreeSet<usize>,
    /// The slots whose candidates a failed attempt retained as evidence.
    pub evidence: BTreeSet<Name>,
}

impl SettledResult {
    /// A fact that is resolved by being recorded: an `Exhaustion`, or a
    /// cohort result with its outcome set.
    #[must_use]
    pub const fn recorded(labels: Option<BTreeSet<Name>>) -> Self {
        Self {
            disposition: Disposition::Resolved,
            labels,
            slots: BTreeSet::new(),
            tests: BTreeSet::new(),
            evidence: BTreeSet::new(),
        }
    }

    /// A failure, or a cancellation, with nothing to offer its readers but
    /// what the caller adds.
    #[must_use]
    pub const fn failed(disposition: Disposition) -> Self {
        Self {
            disposition,
            labels: None,
            slots: BTreeSet::new(),
            tests: BTreeSet::new(),
            evidence: BTreeSet::new(),
        }
    }

    fn has_label(&self, label: &Name) -> bool {
        self.labels
            .as_ref()
            .is_some_and(|labels| labels.contains(label))
    }

    /// A member's result as a cohort criterion matches it: its disposition
    /// keyword, and a resolution's labels besides.
    ///
    /// # Panics
    ///
    /// Never: every disposition keyword is a valid name.
    #[must_use]
    pub fn member_result(&self) -> MemberResult {
        let mut names = BTreeSet::from([
            Name::new(self.disposition.key()).expect("a disposition keyword is a name")
        ]);
        if self.disposition == Disposition::Resolved {
            names.extend(self.labels.iter().flatten().cloned());
        }
        names
    }
}

/// The family of a scheduler fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactFamily {
    /// An Activation of a Summon.
    Activation,
    /// A loop's `Exhaustion`.
    Exhaustion,
    /// A group occurrence's `GroupResult`.
    Group,
    /// One visit of an expansion site, recorded as its `ExpansionInstance`.
    Expansion,
    /// A `GatherResolution`.
    Gather,
}

/// One fact as the scheduler reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerFact {
    /// Its family.
    pub family: FactFamily,
    /// The plan node it is an occurrence of.
    pub node: usize,
    /// Its scope path.
    pub scope: VisitPath,
    /// The settled facts it was admitted (or recorded) on.
    pub anchors: Vec<RecordId>,
    /// The other facts it read: resolved inputs and guard classifiers, or a
    /// cohort's counted members.
    pub reads: Vec<RecordId>,
    /// Its result, once settled. Every family but an Activation is settled
    /// when recorded.
    pub result: Option<SettledResult>,
    /// A loop entry's state selections, in declared order: the source fact,
    /// or `None` for a value fixed before any producer ran.
    pub states: Vec<Option<RecordId>>,
    /// The `MappedOccurrence`s it is about: an expansion's own members in
    /// order, or the one a member Activation runs.
    pub occurrences: Vec<RecordId>,
}

/// Why the scheduler cannot continue soundly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionFault {
    /// The plan needs a runtime feature this build refuses.
    Unsupported(String),
    /// A history resolution or current occurrence was not unique.
    Ambiguous(Name),
    /// A fact names a fact the projection does not hold.
    UnknownFact(RecordId),
    /// One identity was offered with two different bodies or results.
    Divergent(RecordId),
    /// The run would exceed the activation ceiling.
    ActivationCeiling,
}

impl fmt::Display for AdmissionFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "the 0.6 runtime does not yet execute {what}"),
            Self::Ambiguous(node) => write!(f, "'{node}' does not resolve to one occurrence"),
            Self::UnknownFact(id) => write!(f, "fact {id} names a fact that is not recorded"),
            Self::Divergent(id) => write!(f, "fact {id} was recorded with two different bodies"),
            Self::ActivationCeiling => write!(
                f,
                "the run would exceed {MAX_CONSUMER_ACTIVATIONS} Activations"
            ),
        }
    }
}

impl std::error::Error for AdmissionFault {}

/// The derived view of one lineage's facts.
#[derive(Debug, Clone, Default)]
pub struct AdmissionProjection {
    order: Vec<RecordId>,
    facts: HashMap<RecordId, ConsumerFact>,
    stops: HashSet<(usize, VisitPath, Vec<RecordId>)>,
}

impl AdmissionProjection {
    /// Add a fact. The same identity with the same body is a no-op union.
    ///
    /// # Errors
    ///
    /// Refuses a known identity with a different body, or a fact naming a
    /// fact that is not yet held (facts arrive in causal order).
    pub fn insert(&mut self, id: RecordId, fact: ConsumerFact) -> Result<(), AdmissionFault> {
        if let Some(known) = self.facts.get(&id) {
            return if known == &fact {
                Ok(())
            } else {
                Err(AdmissionFault::Divergent(id))
            };
        }
        if let Some(missing) = fact
            .anchors
            .iter()
            .chain(&fact.reads)
            .find(|other| !self.facts.contains_key(other))
        {
            return Err(AdmissionFault::UnknownFact(*missing));
        }
        self.order.push(id);
        self.facts.insert(id, fact);
        Ok(())
    }

    /// Settle a pending Activation.
    ///
    /// # Errors
    ///
    /// Refuses an unknown fact, or a second, different result.
    pub fn settle(&mut self, id: RecordId, result: SettledResult) -> Result<(), AdmissionFault> {
        let fact = self
            .facts
            .get_mut(&id)
            .ok_or(AdmissionFault::UnknownFact(id))?;
        match &fact.result {
            Some(known) if known != &result => Err(AdmissionFault::Divergent(id)),
            _ => {
                fact.result = Some(result);
                Ok(())
            }
        }
    }

    /// Record that a group occurrence's fail-fast stop fired.
    pub fn record_stop(&mut self, node: usize, scope: VisitPath, anchors: Vec<RecordId>) {
        self.stops.insert((node, scope, anchors));
    }

    /// Whether a group occurrence has a recorded stop.
    #[must_use]
    pub fn is_stopped(&self, node: usize, scope: &[(usize, u32)], anchors: &[RecordId]) -> bool {
        self.stops
            .contains(&(node, scope.to_vec(), anchors.to_vec()))
    }

    /// One fact.
    #[must_use]
    pub fn fact(&self, id: RecordId) -> Option<&ConsumerFact> {
        self.facts.get(&id)
    }

    /// Every fact identity, in the order recorded.
    #[must_use]
    pub fn ids(&self) -> &[RecordId] {
        &self.order
    }

    fn activations(&self) -> usize {
        self.facts
            .values()
            .filter(|fact| fact.family == FactFamily::Activation)
            .count()
    }

    fn get(&self, id: RecordId) -> Result<&ConsumerFact, AdmissionFault> {
        self.facts.get(&id).ok_or(AdmissionFault::UnknownFact(id))
    }

    fn settled_result(&self, id: RecordId) -> Option<&SettledResult> {
        self.facts.get(&id).and_then(|fact| fact.result.as_ref())
    }
}

/// How an input was pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputResolution {
    /// A fact of the reader's own visit (or the root, for a root reader).
    SameVisit,
    /// A fact of an earlier visit of the reader's innermost loop.
    PreviousVisit,
    /// A fact of a visit enclosing the reader's.
    EnclosingScope,
    /// A fact inside a loop that does not enclose the reader.
    ExitedLoop,
}

impl InputResolution {
    /// The recorded spelling.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::SameVisit => "same_visit",
            Self::PreviousVisit => "previous_visit",
            Self::EnclosingScope => "enclosing_scope",
            Self::ExitedLoop => "exited_loop",
        }
    }

    fn between(fact: &[(usize, u32)], reader: &[(usize, u32)]) -> Self {
        if fact == reader {
            Self::SameVisit
        } else if reader.starts_with(fact) {
            Self::EnclosingScope
        } else if fact.len() == reader.len()
            && fact[..fact.len() - 1] == reader[..reader.len() - 1]
            && fact[fact.len() - 1].0 == reader[reader.len() - 1].0
        {
            Self::PreviousVisit
        } else {
            Self::ExitedLoop
        }
    }
}

/// The classifier occurrence that decided a guarded input.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GuardProof {
    /// The classifier's Activation in the reader's current occurrence.
    pub classifier: RecordId,
    /// The guarding label.
    pub label: Name,
    /// Whether the classifier's outcome set carried it.
    pub selected: bool,
}

/// One input as admission pinned it, aligned with the plan node's inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedInput {
    /// The producer fact the input reads.
    Fact {
        fact: RecordId,
        resolution: InputResolution,
        guard: Option<GuardProof>,
    },
    /// Proven absent: an unselected guard, or an optional input with no
    /// producer fact on the walk.
    Absent { guard: Option<GuardProof> },
    /// A value fixed before any producer ran.
    Given,
    /// A loop entry's visit ordinal, with the visit path it names.
    VisitNumber { number: u32, visit: VisitPath },
    /// A loop's visit budget.
    VisitLimit(u32),
}

impl PinnedInput {
    /// The producer fact this position pinned, if it pinned one.
    #[must_use]
    pub const fn fact(&self) -> Option<RecordId> {
        match self {
            Self::Fact { fact, .. } => Some(*fact),
            _ => None,
        }
    }
}

/// One admission the step found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedAdmission {
    /// The consumer node.
    pub node: usize,
    /// Why it was evaluated.
    pub kind: AdmissionKind,
    /// The index of the matched alternative in `first` or `again`.
    pub alternative: usize,
    /// The new Activation's scope; a loop entry's ends with its new visit.
    pub scope: VisitPath,
    /// The settled anchor facts, in canonical order.
    pub anchors: Vec<RecordId>,
    /// The fact each atom of the alternative was evaluated on.
    pub evidence: Vec<RecordId>,
    /// Every input, pinned: the authored inputs, then stdin.
    pub inputs: Vec<PinnedInput>,
    /// A loop entry's state selections, in declared order, as
    /// [`PinnedInput::Fact`] or [`PinnedInput::Given`].
    pub states: Vec<PinnedInput>,
    /// The `MappedOccurrence` a member of an expansion runs. The member is
    /// anchored on its expansion in the projection, and on this occurrence
    /// in its recorded key.
    pub occurrence: Option<RecordId>,
}

/// The first thing that keeps one admission alternative from holding, in
/// the order the step checks: its frontier facts, its atoms, a
/// continuation-only member's continuation, a loop entry's state, then its
/// inputs. It is the step's own evaluation, reported instead of dropped, so
/// an explanation of a non-admission can never disagree with the decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionMiss {
    /// The entry was not selected by the invocation.
    Unselected,
    /// The producer has no settled fact the claimant can anchor on or reach.
    NoOccurrence { producer: usize },
    /// Atom `atom` of the alternative is false on the settled `fact`.
    ConditionFalse { atom: usize, fact: RecordId },
    /// A continuation-only member's visit does not continue.
    NotContinuing,
    /// The loop entry's next visit would pass its visit budget.
    VisitBudget { budget: u32 },
    /// The selected source of the entry's state `state` is not resolved.
    StateUnavailable { state: usize },
    /// Required input `input` cannot be pinned.
    InputUnavailable { input: usize },
}

/// One potential admission the step evaluates: a consumer, why, which of
/// its alternatives, the scope its frontier is evaluated in, and the scope
/// it would be admitted in.
#[derive(Debug, Clone, Copy)]
struct Claim<'s> {
    consumer: usize,
    kind: AdmissionKind,
    alternative: usize,
    evaluation: &'s [(usize, u32)],
    scope: &'s [(usize, u32)],
}

/// What one evaluation on one anchor combination finds.
enum Assessed {
    /// The admission is already recorded, or decided in this step.
    Recorded,
    /// The admission this combination makes.
    Admit(PlannedAdmission),
    /// What does not hold.
    Miss(AdmissionMiss),
}

/// The source a loop entry's state selects for a visit admitted as `kind`:
/// `previous` for a later visit, `initial` for the first.
fn state_source(state: &giwri_ritual::PlanState, kind: AdmissionKind) -> &PlanSource {
    if kind == AdmissionKind::Again {
        &state.previous
    } else {
        &state.initial
    }
}

/// Whether one atom's test holds on a settled result.
fn atom_holds(test: &PlanTest, result: &SettledResult) -> bool {
    match test {
        PlanTest::Labels(labels) => labels.iter().any(|label| result.has_label(label)),
        PlanTest::Disposition(disposition) => result.disposition == *disposition,
        PlanTest::Observed(test) => result.tests.contains(test),
        PlanTest::Settled => true,
    }
}

/// One fact the step decided to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerDecision {
    /// Admit a consumer.
    Admit(PlannedAdmission),
    /// Decide and record one visit of an expansion site, whose collection is
    /// its one input. What it decides is in the collection, which only the
    /// caller can read; [`PlannedAdmission::expansion_fact`] is its fact.
    Expand(PlannedAdmission),
    /// Record a loop's exhaustion at its final visit.
    Exhaust {
        loop_index: usize,
        scope: VisitPath,
        anchors: Vec<RecordId>,
        evidence: Vec<RecordId>,
    },
    /// Record a fail-fast stop for one group occurrence.
    Stop {
        node: usize,
        scope: VisitPath,
        anchors: Vec<RecordId>,
    },
    /// Record a complete group's result, or a Gather's resolution.
    Cohort {
        node: usize,
        scope: VisitPath,
        anchors: Vec<RecordId>,
        members: Vec<RecordId>,
        outcomes: BTreeSet<Name>,
    },
}

/// The admission step over one validated plan.
#[derive(Debug, Clone)]
pub struct ConsumerScheduler<'plan> {
    plan: &'plan ConsumerExecutionPlan,
    budgets: Vec<u32>,
    /// The declared entries the invocation did not select.
    unselected: BTreeSet<usize>,
}

/// One occurrence of a cohort: its scope, its anchors, and its members.
type Occurrence = (VisitPath, Vec<RecordId>, Vec<RecordId>);

type OccurrenceKey = (usize, VisitPath, Vec<RecordId>);

/// The anchors an `again` alternative held on, and the fact each atom read.
type AnchorsAndEvidence = (Vec<RecordId>, Vec<RecordId>);

#[derive(Default)]
struct Batch {
    decisions: Vec<ConsumerDecision>,
    keys: HashSet<OccurrenceKey>,
    visits: HashSet<(usize, VisitPath)>,
}

impl<'plan> ConsumerScheduler<'plan> {
    /// A scheduler with each loop's visit budget.
    ///
    /// # Errors
    ///
    /// Refuses a budget list that does not match the loops.
    pub fn new(
        plan: &'plan ConsumerExecutionPlan,
        budgets: Vec<u32>,
    ) -> Result<Self, AdmissionFault> {
        if budgets.len() != plan.loops().len() || budgets.contains(&0) {
            return Err(AdmissionFault::Unsupported(
                "a loop without a positive visit budget".to_owned(),
            ));
        }
        Ok(Self {
            plan,
            budgets,
            unselected: BTreeSet::new(),
        })
    }

    /// The same scheduler, never admitting the entry nodes in `unselected`:
    /// the declared entries an invocation did not select
    /// (`docs/authored-surface-schema.md`, Entries). Their facts never exist,
    /// so whatever requires them is never admitted either.
    #[must_use]
    pub fn without_entries(mut self, unselected: impl IntoIterator<Item = usize>) -> Self {
        self.unselected.extend(unselected);
        self
    }

    /// The visit budget of one loop.
    #[must_use]
    pub fn budget(&self, loop_index: usize) -> u32 {
        self.budgets[loop_index]
    }

    /// Every fact the projection now makes recordable, in step order. The
    /// caller records them, adds them to the projection, and asks again.
    ///
    /// # Errors
    ///
    /// Refuses an ambiguous resolution, a fact naming an unknown fact, an
    /// overlapping cohort, or a step that would pass the activation ceiling.
    ///
    /// # Panics
    ///
    /// Never: the ceiling is a constant that fits in `usize`.
    pub fn decide(
        &self,
        facts: &AdmissionProjection,
    ) -> Result<Vec<ConsumerDecision>, AdmissionFault> {
        let mut batch = Batch::default();
        self.cohorts(facts, &mut batch)?;
        self.exhaustions(facts, &mut batch)?;
        self.admissions(facts, &mut batch)?;
        self.members(facts, &mut batch)?;
        let admitted = batch
            .decisions
            .iter()
            .filter(|decision| matches!(decision, ConsumerDecision::Admit(_)))
            .count();
        let ceiling = usize::try_from(MAX_CONSUMER_ACTIVATIONS).expect("the ceiling fits in usize");
        if facts.activations() + admitted > ceiling {
            return Err(AdmissionFault::ActivationCeiling);
        }
        Ok(batch.decisions)
    }

    fn node(&self, index: usize) -> &PlanNode {
        &self.plan.nodes()[index]
    }

    fn prefix_for(context: Option<usize>, scope: &[(usize, u32)]) -> Option<VisitPath> {
        match context {
            None => Some(Vec::new()),
            Some(loop_index) => scope
                .iter()
                .position(|(visited, _)| *visited == loop_index)
                .map(|position| scope[..=position].to_vec()),
        }
    }

    fn deepest_enclosing(&self, scope: &[(usize, u32)], inner: usize) -> VisitPath {
        (0..scope.len())
            .rev()
            .find(|index| {
                let outer = scope[*index].0;
                outer != inner && self.plan.encloses(outer, inner)
            })
            .map_or_else(Vec::new, |index| scope[..=index].to_vec())
    }

    fn facts_of(
        facts: &AdmissionProjection,
        node: usize,
    ) -> impl Iterator<Item = (RecordId, &ConsumerFact)> + '_ {
        facts
            .order
            .iter()
            .map(|id| (*id, &facts.facts[id]))
            .filter(move |(_, fact)| fact.node == node)
    }

    fn facts_at(facts: &AdmissionProjection, node: usize, scope: &[(usize, u32)]) -> Vec<RecordId> {
        Self::facts_of(facts, node)
            .filter(|(_, fact)| fact.scope == scope)
            .map(|(id, _)| id)
            .collect()
    }

    fn candidates(
        &self,
        facts: &AdmissionProjection,
        producer: usize,
        scope: &[(usize, u32)],
    ) -> Vec<RecordId> {
        let context = self.node(producer).scope;
        let found: Vec<RecordId> = if let Some(prefix) = Self::prefix_for(context, scope) {
            Self::facts_at(facts, producer, &prefix)
        } else {
            let within = self.deepest_enclosing(
                scope,
                context.expect("only a loop context can fail to prefix a scope"),
            );
            Self::facts_of(facts, producer)
                .filter(|(_, fact)| fact.scope.starts_with(&within))
                .map(|(id, _)| id)
                .collect()
        };
        found
            .into_iter()
            .filter(|id| facts.settled_result(*id).is_some())
            .collect()
    }

    fn visit_scopes(&self, facts: &AdmissionProjection, context: Option<usize>) -> Vec<VisitPath> {
        let Some(loop_index) = context else {
            return vec![Vec::new()];
        };
        let entry = self.plan.loops()[loop_index].entry;
        let mut scopes: Vec<VisitPath> = Vec::new();
        for (_, fact) in Self::facts_of(facts, entry) {
            if !scopes.contains(&fact.scope) {
                scopes.push(fact.scope.clone());
            }
        }
        scopes
    }

    fn predecessors(fact: &ConsumerFact) -> impl Iterator<Item = RecordId> + '_ {
        fact.anchors.iter().chain(&fact.reads).copied()
    }

    /// §5.4's bounded causal walk: the latest fact of `producer` behind
    /// `anchors`, never entering an earlier visit of a loop enclosing the
    /// reader's own (the reader lives in `scope`).
    fn walk(
        &self,
        facts: &AdmissionProjection,
        producer: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<Option<RecordId>, AdmissionFault> {
        let bound = &scope[..scope.len().saturating_sub(1)];
        let allowed = |fact: &ConsumerFact| fact.scope.iter().zip(bound).all(|(a, b)| a == b);
        let mut seen = HashSet::new();
        let mut hits: Vec<RecordId> = Vec::new();
        let mut stack = anchors.to_vec();
        while let Some(id) = stack.pop() {
            let fact = facts.get(id)?;
            if !allowed(fact) || !seen.insert(id) {
                continue;
            }
            if fact.node == producer {
                hits.push(id);
            }
            stack.extend(Self::predecessors(fact));
        }
        if hits.len() > 1 {
            let mut older = HashSet::new();
            for hit in &hits {
                let mut behind = HashSet::new();
                let mut stack: Vec<RecordId> = Self::predecessors(facts.get(*hit)?).collect();
                while let Some(id) = stack.pop() {
                    let fact = facts.get(id)?;
                    if !allowed(fact) || !behind.insert(id) {
                        continue;
                    }
                    older.insert(id);
                    stack.extend(Self::predecessors(fact));
                }
            }
            hits.retain(|hit| !older.contains(hit));
        }
        match hits.as_slice() {
            [] => Ok(None),
            [hit] => Ok(Some(*hit)),
            _ => Err(AdmissionFault::Ambiguous(self.node(producer).name.clone())),
        }
    }

    fn current_occurrence(
        &self,
        facts: &AdmissionProjection,
        producer: usize,
        scope: &[(usize, u32)],
    ) -> Result<Option<RecordId>, AdmissionFault> {
        // Validation puts a guard's classifier and source in the reader's
        // scope, so the prefix exists; were it missing, the empty prefix
        // holds none of a looped producer's facts.
        let prefix = Self::prefix_for(self.node(producer).scope, scope).unwrap_or_default();
        match Self::facts_at(facts, producer, &prefix).as_slice() {
            [] => Ok(None),
            [only] => Ok(Some(*only)),
            _ => Err(AdmissionFault::Ambiguous(self.node(producer).name.clone())),
        }
    }

    /// The fact each atom holds on, or the first atom's miss.
    /// `aligned` names the nodes `combo` supplies facts for.
    fn atoms_hold(
        &self,
        facts: &AdmissionProjection,
        alternative: &PlanAlternative,
        aligned: &[usize],
        combo: &[RecordId],
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<Result<Vec<RecordId>, AdmissionMiss>, AdmissionFault> {
        let mut evidence = Vec::with_capacity(alternative.atoms.len());
        for (index, atom) in alternative.atoms.iter().enumerate() {
            let fact = match aligned.iter().position(|node| *node == atom.producer) {
                Some(position) => combo[position],
                None => match self.walk(facts, atom.producer, scope, anchors)? {
                    Some(fact) => fact,
                    None => {
                        return Ok(Err(AdmissionMiss::NoOccurrence {
                            producer: atom.producer,
                        }));
                    }
                },
            };
            // A frontier fact is a settled candidate, and the walk only
            // reaches facts behind settled anchors and reads, so the fact
            // is settled; were it not, the atom could not hold on it yet.
            if !facts
                .settled_result(fact)
                .is_some_and(|result| atom_holds(&atom.test, result))
            {
                return Ok(Err(AdmissionMiss::ConditionFalse { atom: index, fact }));
            }
            evidence.push(fact);
        }
        Ok(Ok(evidence))
    }

    fn again_holds(
        &self,
        facts: &AdmissionProjection,
        loop_index: usize,
        scope: &[(usize, u32)],
    ) -> Result<Option<AnchorsAndEvidence>, AdmissionFault> {
        let entry = self.plan.loops()[loop_index].entry;
        for alternative in &self.node(entry).again {
            let aligned: Vec<usize> = alternative.decision_point.iter().copied().collect();
            let candidates: Vec<Vec<RecordId>> = aligned
                .iter()
                .map(|node| self.candidates(facts, *node, scope))
                .collect();
            for combo in cartesian(&candidates) {
                let anchors = canonical(&combo);
                if let Ok(evidence) =
                    self.atoms_hold(facts, alternative, &aligned, &combo, scope, &anchors)?
                {
                    return Ok(Some((anchors, evidence)));
                }
            }
        }
        Ok(None)
    }

    fn cohorts(
        &self,
        facts: &AdmissionProjection,
        batch: &mut Batch,
    ) -> Result<(), AdmissionFault> {
        for (group, node) in self.plan.nodes().iter().enumerate() {
            let Some(cohort) = node.cohort.as_ref() else {
                continue;
            };
            for (scope, anchors, members) in self.cohort_occurrences(facts, cohort)? {
                let key = (group, scope.clone(), anchors.clone());
                if Self::facts_at(facts, group, &scope)
                    .iter()
                    .any(|id| facts.facts[id].anchors == anchors)
                {
                    continue;
                }
                let settled: Vec<MemberResult> = members
                    .iter()
                    .filter_map(|id| facts.settled_result(*id))
                    .map(SettledResult::member_result)
                    .collect();
                let mut stopped = facts.is_stopped(group, &scope, &anchors);
                let n = u64::try_from(members.len()).expect("a group's size fits in u64");
                if let Some(rule) = &cohort.fail_fast
                    && !stopped
                    && fail_fast_fires(rule, &settled, n)
                {
                    stopped = true;
                    batch.decisions.push(ConsumerDecision::Stop {
                        node: group,
                        scope: scope.clone(),
                        anchors: anchors.clone(),
                    });
                }
                if settled.len() != members.len() || !batch.keys.insert(key) {
                    continue;
                }
                batch.decisions.push(ConsumerDecision::Cohort {
                    node: group,
                    scope,
                    anchors,
                    members,
                    outcomes: settle_cohort(&cohort.outcomes, &settled, stopped),
                });
            }
        }
        Ok(())
    }

    /// Every occurrence of a cohort whose members are all admitted: its
    /// scope, its anchors, and its members in declared or collection order.
    fn cohort_occurrences(
        &self,
        facts: &AdmissionProjection,
        cohort: &PlanCohort,
    ) -> Result<Vec<Occurrence>, AdmissionFault> {
        let mut occurrences = Vec::new();
        if let Some(site) = cohort.site {
            for (id, expansion) in Self::expansions(facts, site) {
                let admitted = self.admitted_members(facts, id);
                let members: Option<Vec<RecordId>> = expansion
                    .occurrences
                    .iter()
                    .map(|occurrence| admitted.get(occurrence).copied())
                    .collect();
                if let Some(members) = members {
                    occurrences.push((expansion.scope.clone(), vec![id], members));
                }
            }
            return Ok(occurrences);
        }
        let context = self.node(cohort.members[0]).scope;
        for scope in self.visit_scopes(facts, context) {
            let per_member: Vec<Vec<RecordId>> = cohort
                .members
                .iter()
                .map(|member| Self::facts_at(facts, *member, &scope))
                .collect();
            for first in &per_member[0] {
                let anchors = facts.get(*first)?.anchors.clone();
                let members: Option<Vec<RecordId>> = per_member
                    .iter()
                    .map(|candidates| {
                        candidates
                            .iter()
                            .copied()
                            .find(|id| facts.facts[id].anchors == anchors)
                    })
                    .collect();
                if let Some(members) = members {
                    occurrences.push((scope.clone(), anchors, members));
                }
            }
        }
        Ok(occurrences)
    }

    /// Every visit of `site` that has a membership, in recorded order.
    fn expansions(
        facts: &AdmissionProjection,
        site: usize,
    ) -> impl Iterator<Item = (RecordId, &ConsumerFact)> {
        Self::facts_of(facts, site).filter(|(_, fact)| {
            fact.result
                .as_ref()
                .is_some_and(|result| result.disposition == Disposition::Resolved)
        })
    }

    /// The admitted members of one expansion, by occurrence.
    fn admitted_members(
        &self,
        facts: &AdmissionProjection,
        expansion: RecordId,
    ) -> HashMap<RecordId, RecordId> {
        self.node(facts.facts[&expansion].node)
            .template
            .into_iter()
            .flat_map(|template| Self::facts_of(facts, template))
            .filter(|(_, member)| member.anchors == [expansion])
            .flat_map(|(id, member)| member.occurrences.iter().map(move |one| (*one, id)))
            .collect()
    }

    /// Admit every recorded member of every expansion that is not admitted
    /// yet. Members differ only in their occurrence: each is anchored on the
    /// expansion and pins the same inputs, apart from its item.
    fn members(
        &self,
        facts: &AdmissionProjection,
        batch: &mut Batch,
    ) -> Result<(), AdmissionFault> {
        for (site, node) in self.plan.nodes().iter().enumerate() {
            let Some(template) = node.template else {
                continue;
            };
            for (id, expansion) in Self::expansions(facts, site) {
                let admitted = self.admitted_members(facts, id);
                let mut waiting = expansion
                    .occurrences
                    .iter()
                    .filter(|occurrence| !admitted.contains_key(occurrence))
                    .peekable();
                if waiting.peek().is_none() {
                    continue;
                }
                let scope = &expansion.scope;
                // An input its producer resolved without is never supplied:
                // the members stay unadmitted, as any reader of it would.
                let Ok(inputs) = self.pin_inputs(facts, template, scope, &[id], &[])? else {
                    continue;
                };
                batch.decisions.extend(waiting.map(|occurrence| {
                    ConsumerDecision::Admit(PlannedAdmission {
                        node: template,
                        kind: AdmissionKind::Member,
                        alternative: 0,
                        scope: scope.clone(),
                        anchors: vec![id],
                        evidence: Vec::new(),
                        inputs: inputs.clone(),
                        states: Vec::new(),
                        occurrence: Some(*occurrence),
                    })
                }));
            }
        }
        Ok(())
    }

    fn exhaustions(
        &self,
        facts: &AdmissionProjection,
        batch: &mut Batch,
    ) -> Result<(), AdmissionFault> {
        for (loop_index, item) in self.plan.loops().iter().enumerate() {
            for scope in self.visit_scopes(facts, Some(loop_index)) {
                let final_visit = scope
                    .last()
                    .is_some_and(|visit| visit.1 == self.budgets[loop_index]);
                if !final_visit || !Self::facts_at(facts, item.exhaustion, &scope).is_empty() {
                    continue;
                }
                if let Some((anchors, evidence)) = self.again_holds(facts, loop_index, &scope)? {
                    batch
                        .keys
                        .insert((item.exhaustion, scope.clone(), anchors.clone()));
                    batch.decisions.push(ConsumerDecision::Exhaust {
                        loop_index,
                        scope,
                        anchors,
                        evidence,
                    });
                }
            }
        }
        Ok(())
    }

    fn admissions(
        &self,
        facts: &AdmissionProjection,
        batch: &mut Batch,
    ) -> Result<(), AdmissionFault> {
        for (index, node) in self.plan.nodes().iter().enumerate() {
            // A template has no admission of its own: `members` admits it.
            if !matches!(node.kind, PlanNodeKind::Summon | PlanNodeKind::Site)
                || node.template_of.is_some()
                || self.unselected.contains(&index)
            {
                continue;
            }
            if let Some(loop_index) = node.entry_of {
                let parent = self.plan.loops()[loop_index].parent;
                for mut scope in self.visit_scopes(facts, parent) {
                    scope.push((loop_index, 1));
                    for alternative in 0..node.first.len() {
                        self.try_admit(
                            facts,
                            batch,
                            index,
                            AdmissionKind::FirstVisit,
                            alternative,
                            &scope,
                            &scope,
                        )?;
                    }
                }
                for scope in self.visit_scopes(facts, Some(loop_index)) {
                    let ordinal = scope.last().expect("a visit scope is not the root").1;
                    if ordinal >= self.budgets[loop_index] {
                        continue;
                    }
                    let mut next = scope.clone();
                    next.last_mut().expect("a visit scope is not the root").1 = ordinal + 1;
                    for alternative in 0..node.again.len() {
                        self.try_admit(
                            facts,
                            batch,
                            index,
                            AdmissionKind::Again,
                            alternative,
                            &scope,
                            &next,
                        )?;
                    }
                }
            } else {
                for scope in self.visit_scopes(facts, node.scope) {
                    for alternative in 0..node.first.len() {
                        self.try_admit(
                            facts,
                            batch,
                            index,
                            AdmissionKind::When,
                            alternative,
                            &scope,
                            &scope,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one admission evaluation is exactly this consumer, alternative and pair of scopes"
    )]
    fn try_admit(
        &self,
        facts: &AdmissionProjection,
        batch: &mut Batch,
        consumer: usize,
        kind: AdmissionKind,
        alternative_index: usize,
        evaluation: &[(usize, u32)],
        scope: &[(usize, u32)],
    ) -> Result<(), AdmissionFault> {
        let claim = Claim {
            consumer,
            kind,
            alternative: alternative_index,
            evaluation,
            scope,
        };
        for combo in self.combinations(facts, &claim) {
            if let Assessed::Admit(admission) = self.assess(facts, batch, &claim, &combo)? {
                batch
                    .keys
                    .insert((consumer, scope.to_vec(), admission.anchors.clone()));
                if self.node(consumer).entry_of.is_some() {
                    batch.visits.insert((consumer, scope.to_vec()));
                }
                batch
                    .decisions
                    .push(if self.node(consumer).kind == PlanNodeKind::Site {
                        ConsumerDecision::Expand(admission)
                    } else {
                        ConsumerDecision::Admit(admission)
                    });
            }
        }
        Ok(())
    }

    fn alternative_of<'a>(&'a self, claim: &Claim<'_>) -> &'a PlanAlternative {
        let node = self.node(claim.consumer);
        if claim.kind == AdmissionKind::Again {
            &node.again[claim.alternative]
        } else {
            &node.first[claim.alternative]
        }
    }

    /// Every combination of settled frontier facts the claim's alternative
    /// could anchor on, one fact per frontier producer, in frontier order.
    fn combinations(&self, facts: &AdmissionProjection, claim: &Claim<'_>) -> Vec<Vec<RecordId>> {
        let candidates: Vec<Vec<RecordId>> = self
            .alternative_of(claim)
            .frontier
            .iter()
            .map(|producer| self.candidates(facts, *producer, claim.evaluation))
            .collect();
        cartesian(&candidates)
    }

    /// One admission evaluation on one anchor combination: the admission
    /// it makes, that it is already recorded, or the first thing that does
    /// not hold, in the order the step checks them.
    fn assess(
        &self,
        facts: &AdmissionProjection,
        batch: &Batch,
        claim: &Claim<'_>,
        combo: &[RecordId],
    ) -> Result<Assessed, AdmissionFault> {
        let Claim {
            consumer,
            kind,
            evaluation,
            scope,
            ..
        } = *claim;
        let node = self.node(consumer);
        let alternative = self.alternative_of(claim);
        let aligned: Vec<usize> = alternative.frontier.iter().copied().collect();
        let anchors = canonical(combo);
        let key = (consumer, scope.to_vec(), anchors.clone());
        let recorded = Self::facts_at(facts, consumer, scope);
        if batch.keys.contains(&key)
            || recorded.iter().any(|id| facts.facts[id].anchors == anchors)
            || (node.entry_of.is_some()
                && (!recorded.is_empty() || batch.visits.contains(&(consumer, scope.to_vec()))))
        {
            return Ok(Assessed::Recorded);
        }
        let evidence =
            match self.atoms_hold(facts, alternative, &aligned, combo, evaluation, &anchors)? {
                Ok(evidence) => evidence,
                Err(miss) => return Ok(Assessed::Miss(miss)),
            };
        // §4.4: a continuation-only member runs only when its visit
        // continues — an `again` alternative held at the decision point
        // and the visit is not final.
        if node.runs_only_when_continuing && !self.continues(facts, scope)? {
            return Ok(Assessed::Miss(AdmissionMiss::NotContinuing));
        }
        let states = match self.select_states(facts, consumer, kind, scope, &anchors)? {
            Ok(states) => states,
            Err(state) => return Ok(Assessed::Miss(AdmissionMiss::StateUnavailable { state })),
        };
        let inputs = match self.pin_inputs(facts, consumer, scope, &anchors, &states)? {
            Ok(inputs) => inputs,
            Err(input) => return Ok(Assessed::Miss(AdmissionMiss::InputUnavailable { input })),
        };
        Ok(Assessed::Admit(PlannedAdmission {
            node: consumer,
            kind,
            alternative: claim.alternative,
            scope: scope.to_vec(),
            anchors,
            evidence,
            inputs,
            states,
            occurrence: None,
        }))
    }

    /// Whether the visit `scope` ends with continues: its loop's `again`
    /// held at the decision point, and the visit is not its last.
    fn continues(
        &self,
        facts: &AdmissionProjection,
        scope: &[(usize, u32)],
    ) -> Result<bool, AdmissionFault> {
        let (loop_index, ordinal) = *scope
            .last()
            .expect("a continuation-only member lives in a visit of its loop");
        Ok(ordinal < self.budgets[loop_index]
            && self.again_holds(facts, loop_index, scope)?.is_some())
    }

    /// A loop entry's state for the visit being admitted (§4.4): `initial`
    /// on visit 1, `previous` from the visit before on every later one,
    /// each the latest fact on the walk. The index of the first state whose
    /// selected slot is not resolved, which leaves the visit unadmitted.
    fn select_states(
        &self,
        facts: &AdmissionProjection,
        consumer: usize,
        kind: AdmissionKind,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<Result<Vec<PinnedInput>, usize>, AdmissionFault> {
        let mut selected = Vec::new();
        for (index, state) in self.node(consumer).states.iter().enumerate() {
            let PlanSource::Slot(producer, slot) = state_source(state, kind) else {
                // Validation allows only an invocation value or the project
                // Capture besides a slot, and only as `initial`.
                selected.push(PinnedInput::Given);
                continue;
            };
            let found = self.walk(facts, *producer, scope, anchors)?.filter(|fact| {
                facts
                    .settled_result(*fact)
                    .is_some_and(|result| result.slots.contains(slot))
            });
            let Some(fact) = found else {
                return Ok(Err(index));
            };
            selected.push(PinnedInput::Fact {
                fact,
                resolution: InputResolution::between(&facts.facts[&fact].scope, scope),
                guard: None,
            });
        }
        Ok(Ok(selected))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "every source kind's pinning rule is read side by side, as the reference model states them"
    )]
    fn pin_inputs(
        &self,
        facts: &AdmissionProjection,
        consumer: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
        states: &[PinnedInput],
    ) -> Result<Result<Vec<PinnedInput>, usize>, AdmissionFault> {
        let node = self.node(consumer);
        let mut pinned = Vec::with_capacity(node.inputs.len());
        for (index, input) in node.inputs.iter().enumerate() {
            if let Some((classifier, label)) = &input.guard {
                // The classification itself must be resolved in this
                // occurrence: a failed classifier is not a negative outcome.
                let Some((gate, result)) = self
                    .current_occurrence(facts, *classifier, scope)?
                    .and_then(|gate| Some((gate, facts.settled_result(gate)?)))
                    .filter(|(_, result)| result.disposition == Disposition::Resolved)
                else {
                    return Ok(Err(index));
                };
                let proof = GuardProof {
                    classifier: gate,
                    label: label.clone(),
                    selected: result.has_label(label),
                };
                if !proof.selected {
                    pinned.push(PinnedInput::Absent { guard: Some(proof) });
                    continue;
                }
                // A selected producer is mandatory in this occurrence; it
                // never falls back to an earlier visit.
                let producer = input
                    .source
                    .producer()
                    .expect("validation guards only a producer's slot or disposition");
                let Some(fact) = self.current_occurrence(facts, producer, scope)? else {
                    return Ok(Err(index));
                };
                let present = match (&input.source, facts.settled_result(fact)) {
                    (PlanSource::Slot(_, slot), Some(result)) => {
                        result.disposition == Disposition::Resolved && result.slots.contains(slot)
                    }
                    (PlanSource::Disposition(_), Some(_)) => true,
                    _ => false,
                };
                if !present {
                    return Ok(Err(index));
                }
                pinned.push(PinnedInput::Fact {
                    fact,
                    resolution: InputResolution::between(&facts.facts[&fact].scope, scope),
                    guard: Some(proof),
                });
                continue;
            }
            let resolved = match &input.source {
                PlanSource::Given => Resolved::Present(PinnedInput::Given),
                PlanSource::VisitLimit(entry) => Resolved::Present(PinnedInput::VisitLimit(
                    self.budgets[self
                        .node(*entry)
                        .entry_of
                        .expect("a visit limit names a loop entry")],
                )),
                PlanSource::VisitNumber(entry) => {
                    let visit = if *entry == consumer {
                        Some(scope.to_vec())
                    } else {
                        self.walk(facts, *entry, scope, anchors)?
                            .map(|fact| facts.facts[&fact].scope.clone())
                    };
                    visit.map_or(Resolved::Absent, |visit| {
                        Resolved::Present(PinnedInput::VisitNumber {
                            number: visit.last().map_or(0, |last| last.1),
                            visit,
                        })
                    })
                }
                PlanSource::State(entry, name) if *entry == consumer => {
                    let index = node
                        .states
                        .iter()
                        .position(|state| &state.name == name)
                        .expect("validation resolves a state read to a declared state");
                    Resolved::Present(states[index].clone())
                }
                PlanSource::State(entry, name) => {
                    let index = self
                        .node(*entry)
                        .states
                        .iter()
                        .position(|state| &state.name == name)
                        .expect("validation resolves a state read to a declared state");
                    self.walk(facts, *entry, scope, anchors)?
                        .map_or(Resolved::Absent, |visit| {
                            Resolved::Present(facts.facts[&visit].states[index].map_or(
                                PinnedInput::Given,
                                |fact| PinnedInput::Fact {
                                    fact,
                                    resolution: InputResolution::between(
                                        &facts.facts[&fact].scope,
                                        scope,
                                    ),
                                    guard: None,
                                },
                            ))
                        })
                }
                // Only slot, disposition and evidence reads reach this arm.
                source => {
                    let producer = source
                        .producer()
                        .expect("a slot or disposition has a producer");
                    match self.walk(facts, producer, scope, anchors)? {
                        None => Resolved::Absent,
                        Some(fact) => match (&input.source, facts.settled_result(fact)) {
                            (_, None) => Resolved::Pending,
                            (PlanSource::Slot(_, slot), Some(result))
                                if !result.slots.contains(slot) =>
                            {
                                Resolved::Absent
                            }
                            (PlanSource::Evidence(_, slot), Some(result))
                                if !result.evidence.contains(slot) =>
                            {
                                Resolved::Absent
                            }
                            _ => Resolved::Present(PinnedInput::Fact {
                                fact,
                                resolution: InputResolution::between(
                                    &facts.facts[&fact].scope,
                                    scope,
                                ),
                                guard: None,
                            }),
                        },
                    }
                }
            };
            match (resolved, input.optional) {
                (Resolved::Present(value), _) => pinned.push(value),
                (Resolved::Absent | Resolved::Pending, true) => {
                    pinned.push(PinnedInput::Absent { guard: None });
                }
                (_, false) => return Ok(Err(index)),
            }
        }
        Ok(Ok(pinned))
    }
}

enum Resolved {
    Present(PinnedInput),
    Absent,
    Pending,
}

/// The facts an admission read, from its pinned positions: each position's
/// producer fact, then the classifier its guard names, each once and in
/// position order. The live projection and a recovered one both read an
/// admission's facts here, so a resumed run joins every fact on what the
/// live run admitted it on.
pub fn admission_reads<'a>(positions: impl IntoIterator<Item = &'a PinnedInput>) -> Vec<RecordId> {
    let mut reads = Vec::new();
    for position in positions {
        let (fact, guard) = match position {
            PinnedInput::Fact { fact, guard, .. } => (Some(*fact), guard.as_ref()),
            PinnedInput::Absent { guard } => (None, guard.as_ref()),
            _ => (None, None),
        };
        for id in fact.into_iter().chain(guard.map(|proof| proof.classifier)) {
            if !reads.contains(&id) {
                reads.push(id);
            }
        }
    }
    reads
}

impl PlannedAdmission {
    /// The fact of an expansion visit admitted like this one, which decided
    /// `result` over `occurrences`.
    #[must_use]
    pub fn expansion_fact(
        &self,
        result: SettledResult,
        occurrences: Vec<RecordId>,
    ) -> ConsumerFact {
        ConsumerFact {
            family: FactFamily::Expansion,
            node: self.node,
            scope: self.scope.clone(),
            anchors: self.anchors.clone(),
            reads: admission_reads(&self.inputs),
            result: Some(result),
            states: Vec::new(),
            occurrences,
        }
    }
}

impl ConsumerDecision {
    /// The fact this decision records, as the projection reads it; `None`
    /// for a stop, which the projection holds as a marker, and for an
    /// expansion, whose result is not decided yet.
    #[must_use]
    pub fn fact(&self, plan: &ConsumerExecutionPlan) -> Option<ConsumerFact> {
        match self {
            Self::Admit(admission) => {
                let reads = admission_reads(admission.inputs.iter().chain(&admission.states));
                Some(ConsumerFact {
                    family: FactFamily::Activation,
                    node: admission.node,
                    scope: admission.scope.clone(),
                    anchors: admission.anchors.clone(),
                    reads,
                    result: None,
                    states: admission
                        .states
                        .iter()
                        .map(|state| match state {
                            PinnedInput::Fact { fact, .. } => Some(*fact),
                            _ => None,
                        })
                        .collect(),
                    occurrences: admission.occurrence.into_iter().collect(),
                })
            }
            Self::Exhaust {
                loop_index,
                scope,
                anchors,
                ..
            } => Some(ConsumerFact {
                family: FactFamily::Exhaustion,
                node: plan.loops()[*loop_index].exhaustion,
                scope: scope.clone(),
                anchors: anchors.clone(),
                reads: Vec::new(),
                result: Some(SettledResult::recorded(None)),
                states: Vec::new(),
                occurrences: Vec::new(),
            }),
            Self::Expand(_) | Self::Stop { .. } => None,
            Self::Cohort {
                node,
                scope,
                anchors,
                members,
                outcomes,
            } => Some(cohort_fact(
                &plan.nodes()[*node],
                *node,
                scope.clone(),
                anchors.clone(),
                members.clone(),
                outcomes.iter().cloned(),
            )),
        }
    }
}

/// The fact of a complete cohort: a `GroupResult`, or a `GatherResolution`,
/// which also resolves the Gather's slots.
#[must_use]
pub fn cohort_fact(
    described: &PlanNode,
    node: usize,
    scope: VisitPath,
    anchors: Vec<RecordId>,
    members: Vec<RecordId>,
    outcomes: impl IntoIterator<Item = Name>,
) -> ConsumerFact {
    let gather = described.kind == PlanNodeKind::Gather;
    ConsumerFact {
        family: if gather {
            FactFamily::Gather
        } else {
            FactFamily::Group
        },
        node,
        scope,
        anchors,
        reads: members,
        result: Some(SettledResult {
            slots: described
                .cohort
                .iter()
                .flat_map(|cohort| cohort.slots.iter().cloned())
                .collect(),
            ..cohort_result(outcomes)
        }),
        states: Vec::new(),
        occurrences: Vec::new(),
    }
}

/// A `GroupResult`'s settled result: resolved, with its outcome set as its
/// labels; an empty set is a resolution with no label.
#[must_use]
pub fn cohort_result(outcomes: impl IntoIterator<Item = Name>) -> SettledResult {
    SettledResult::recorded(Some(outcomes.into_iter().collect()))
}

/// Distinct anchors in canonical (rendered) order.
#[must_use]
pub fn canonical(ids: &[RecordId]) -> Vec<RecordId> {
    let mut sorted = ids.to_vec();
    sorted.sort_by_key(ToString::to_string);
    sorted.dedup();
    sorted
}

fn cartesian(lists: &[Vec<RecordId>]) -> Vec<Vec<RecordId>> {
    lists.iter().fold(vec![Vec::new()], |partial, list| {
        partial
            .iter()
            .flat_map(|prefix| {
                list.iter().map(move |item| {
                    let mut next = prefix.clone();
                    next.push(*item);
                    next
                })
            })
            .collect()
    })
}

mod frontier;

pub use frontier::{Claimant, ClaimantClass, DerivedFrontier, Leaf, LeafAnnotation, LeafClass};

#[cfg(test)]
mod tests;
