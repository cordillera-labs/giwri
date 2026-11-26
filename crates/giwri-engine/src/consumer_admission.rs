//! The pull scheduler of the consumer-declared (0.6) runtime.
//!
//! Durable authority is the immutable fact graph: Activations, `Exhaustion`s
//! and `GroupResult`s, each with its scope path, its anchors, and the facts it
//! read. [`AdmissionProjection`] is a derived view of those facts and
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
    ConsumerExecutionPlan, MAX_CONSUMER_ACTIVATIONS, MemberResult, PlanAlternative, PlanNode,
    PlanNodeKind, PlanSource, PlanTest, fail_fast_fires, settle_cohort,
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
}

impl SettledResult {
    fn has_label(&self, label: &Name) -> bool {
        self.labels
            .as_ref()
            .is_some_and(|labels| labels.contains(label))
    }

    /// A member's result as a cohort counts it: its labels, `resolved` for a
    /// resolution without labels, otherwise its disposition keyword.
    ///
    /// # Panics
    ///
    /// Never: every disposition keyword is a valid name.
    #[must_use]
    pub fn member_result(&self) -> MemberResult {
        let keyword = || {
            BTreeSet::from([
                Name::new(self.disposition.key()).expect("a disposition keyword is a name")
            ])
        };
        match &self.labels {
            Some(labels) if self.disposition == Disposition::Resolved && !labels.is_empty() => {
                labels.clone()
            }
            _ => keyword(),
        }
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
    /// Its result, once settled. An `Exhaustion` or `GroupResult` is settled
    /// when recorded.
    pub result: Option<SettledResult>,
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
    /// A validated cohort satisfied more than one declared outcome.
    OverlappingCohort(Name),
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
            Self::OverlappingCohort(node) => {
                write!(f, "group '{node}' satisfied more than one outcome")
            }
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

    /// The leaf classification: facts no other fact anchors on or reads,
    /// as (successes, failures, pending). An unconsumed `Exhaustion` is a
    /// failure: the loop ran out and nothing handled it.
    #[must_use]
    pub fn leaves(&self) -> (u64, u64, u64) {
        let referenced: HashSet<RecordId> = self
            .facts
            .values()
            .flat_map(|fact| fact.anchors.iter().chain(&fact.reads).copied())
            .collect();
        let mut tally = (0, 0, 0);
        for id in self.order.iter().filter(|id| !referenced.contains(id)) {
            let fact = &self.facts[id];
            match &fact.result {
                None => tally.2 += 1,
                Some(result)
                    if fact.family != FactFamily::Exhaustion
                        && result.disposition == Disposition::Resolved =>
                {
                    tally.0 += 1;
                }
                Some(_) => tally.1 += 1,
            }
        }
        tally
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
    /// Every input, pinned.
    pub inputs: Vec<PinnedInput>,
}

/// One fact the step decided to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerDecision {
    /// Admit a consumer.
    Admit(PlannedAdmission),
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
    /// Record a complete group occurrence's result.
    Cohort {
        node: usize,
        scope: VisitPath,
        anchors: Vec<RecordId>,
        members: Vec<RecordId>,
        outcome: Option<Name>,
    },
}

/// The admission step over one validated plan.
#[derive(Debug, Clone)]
pub struct ConsumerScheduler<'plan> {
    plan: &'plan ConsumerExecutionPlan,
    budgets: Vec<u32>,
}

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
    /// Refuses what this runtime cannot execute soundly: expansion sites and
    /// Gathers, loop state, evidence inputs, observed-value atoms, and a
    /// budget list that does not match the loops.
    pub fn new(
        plan: &'plan ConsumerExecutionPlan,
        budgets: Vec<u32>,
    ) -> Result<Self, AdmissionFault> {
        if budgets.len() != plan.loops().len() || budgets.contains(&0) {
            return Err(AdmissionFault::Unsupported(
                "a loop without a positive visit budget".to_owned(),
            ));
        }
        for node in plan.nodes() {
            let refusal = |what: &str| {
                Err(AdmissionFault::Unsupported(format!(
                    "{what} ('{}')",
                    node.name
                )))
            };
            if matches!(node.kind, PlanNodeKind::Site | PlanNodeKind::Gather) {
                return refusal("expansions");
            }
            if !node.states.is_empty() {
                return refusal("loop state");
            }
            if node
                .inputs
                .iter()
                .any(|input| matches!(input.source, PlanSource::Evidence(_) | PlanSource::State(_)))
            {
                return refusal("evidence or state inputs");
            }
            if node
                .first
                .iter()
                .chain(&node.again)
                .flat_map(|alternative| &alternative.atoms)
                .any(|atom| atom.test == PlanTest::Observed)
            {
                return refusal("value, detail or attempt conditions");
            }
        }
        Ok(Self { plan, budgets })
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
        let Some(prefix) = Self::prefix_for(self.node(producer).scope, scope) else {
            return Ok(None);
        };
        match Self::facts_at(facts, producer, &prefix).as_slice() {
            [] => Ok(None),
            [only] => Ok(Some(*only)),
            _ => Err(AdmissionFault::Ambiguous(self.node(producer).name.clone())),
        }
    }

    /// The fact each atom holds on, or `None` when one does not hold.
    /// `aligned` names the nodes `combo` supplies facts for.
    fn atoms_hold(
        &self,
        facts: &AdmissionProjection,
        alternative: &PlanAlternative,
        aligned: &[usize],
        combo: &[RecordId],
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<Option<Vec<RecordId>>, AdmissionFault> {
        let mut evidence = Vec::with_capacity(alternative.atoms.len());
        for atom in &alternative.atoms {
            let fact = match aligned.iter().position(|node| *node == atom.producer) {
                Some(index) => combo[index],
                None => match self.walk(facts, atom.producer, scope, anchors)? {
                    Some(fact) => fact,
                    None => return Ok(None),
                },
            };
            let Some(result) = facts.settled_result(fact) else {
                return Ok(None);
            };
            let holds = match &atom.test {
                PlanTest::Labels(labels) => labels.iter().any(|label| result.has_label(label)),
                PlanTest::Disposition(disposition) => result.disposition == *disposition,
                PlanTest::Settled | PlanTest::Observed => true,
            };
            if !holds {
                return Ok(None);
            }
            evidence.push(fact);
        }
        Ok(Some(evidence))
    }

    /// Some `again` alternative of the loop's entry held at the decision
    /// point of visit `scope`, which is not its final visit.
    fn continuation_follows(
        &self,
        facts: &AdmissionProjection,
        loop_index: usize,
        scope: &[(usize, u32)],
    ) -> Result<bool, AdmissionFault> {
        if scope.last().map_or(0, |visit| visit.1) >= self.budgets[loop_index] {
            return Ok(false);
        }
        Ok(self.again_holds(facts, loop_index, scope)?.is_some())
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
                if let Some(evidence) =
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
                    let Some(members) = members else {
                        continue;
                    };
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
                    let outcome = match settle_cohort(
                        &cohort.outcomes,
                        &settled,
                        cohort.fail_fast.as_ref(),
                        stopped,
                    )
                    .as_slice()
                    {
                        [] => None,
                        [outcome] => Some(outcome.clone()),
                        _ => return Err(AdmissionFault::OverlappingCohort(node.name.clone())),
                    };
                    batch.decisions.push(ConsumerDecision::Cohort {
                        node: group,
                        scope: scope.clone(),
                        anchors,
                        members,
                        outcome,
                    });
                }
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
            if node.kind != PlanNodeKind::Summon {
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
        let node = self.node(consumer);
        let alternative = if kind == AdmissionKind::Again {
            &node.again[alternative_index]
        } else {
            &node.first[alternative_index]
        };
        let aligned: Vec<usize> = alternative.frontier.iter().copied().collect();
        let candidates: Vec<Vec<RecordId>> = aligned
            .iter()
            .map(|producer| self.candidates(facts, *producer, evaluation))
            .collect();
        for combo in cartesian(&candidates) {
            let anchors = canonical(&combo);
            let key = (consumer, scope.to_vec(), anchors.clone());
            let recorded = Self::facts_at(facts, consumer, scope);
            if batch.keys.contains(&key)
                || recorded.iter().any(|id| facts.facts[id].anchors == anchors)
                || (node.entry_of.is_some()
                    && (!recorded.is_empty() || batch.visits.contains(&(consumer, scope.to_vec()))))
            {
                continue;
            }
            let Some(evidence) =
                self.atoms_hold(facts, alternative, &aligned, &combo, evaluation, &anchors)?
            else {
                continue;
            };
            if node.runs_only_when_continuing {
                let loop_index = node.scope.expect("a continuation-only member is in a loop");
                if !self.continuation_follows(facts, loop_index, scope)? {
                    continue;
                }
            }
            let Some(inputs) = self.pin_inputs(facts, consumer, scope, &anchors)? else {
                continue;
            };
            batch.keys.insert(key);
            if node.entry_of.is_some() {
                batch.visits.insert((consumer, scope.to_vec()));
            }
            batch
                .decisions
                .push(ConsumerDecision::Admit(PlannedAdmission {
                    node: consumer,
                    kind,
                    alternative: alternative_index,
                    scope: scope.to_vec(),
                    anchors,
                    evidence,
                    inputs,
                }));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "each source class's pinning rule is stated once, beside the others"
    )]
    fn pin_inputs(
        &self,
        facts: &AdmissionProjection,
        consumer: usize,
        scope: &[(usize, u32)],
        anchors: &[RecordId],
    ) -> Result<Option<Vec<PinnedInput>>, AdmissionFault> {
        let node = self.node(consumer);
        let mut pinned = Vec::with_capacity(node.inputs.len());
        for input in &node.inputs {
            if let Some((classifier, label)) = &input.guard {
                // The classification itself must be resolved in this
                // occurrence: a failed classifier is not a negative outcome.
                let Some(gate) = self.current_occurrence(facts, *classifier, scope)? else {
                    return Ok(None);
                };
                let Some(result) = facts.settled_result(gate) else {
                    return Ok(None);
                };
                if result.disposition != Disposition::Resolved {
                    return Ok(None);
                }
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
                let Some(producer) = input.source.producer() else {
                    return Ok(None);
                };
                let Some(fact) = self.current_occurrence(facts, producer, scope)? else {
                    return Ok(None);
                };
                let present = match (&input.source, facts.settled_result(fact)) {
                    (PlanSource::Slot(_, slot), Some(result)) => {
                        result.disposition == Disposition::Resolved && result.slots.contains(slot)
                    }
                    (PlanSource::Disposition(_), Some(_)) => true,
                    _ => false,
                };
                if !present {
                    return Ok(None);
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
                // Evidence and state sources are refused when the scheduler is
                // built, so only slot and disposition reads reach this arm.
                PlanSource::Slot(producer, _)
                | PlanSource::Disposition(producer)
                | PlanSource::Evidence(producer)
                | PlanSource::State(producer) => {
                    match self.walk(facts, *producer, scope, anchors)? {
                        None => Resolved::Absent,
                        Some(fact) => match (&input.source, facts.settled_result(fact)) {
                            (_, None) => Resolved::Pending,
                            (PlanSource::Slot(_, slot), Some(result))
                                if !result.slots.contains(slot) =>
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
                (_, false) => return Ok(None),
            }
        }
        Ok(Some(pinned))
    }
}

enum Resolved {
    Present(PinnedInput),
    Absent,
    Pending,
}

// clone-accepted: the live reading of a decision's reads, in the scheduler's `PinnedInput` vocabulary; the CLI's recovered reading uses the durable `AdmittedInput` one.
impl ConsumerDecision {
    /// The fact this decision records, as the projection reads it; `None`
    /// for a stop, which the projection holds as a marker.
    #[must_use]
    pub fn fact(&self, plan: &ConsumerExecutionPlan) -> Option<ConsumerFact> {
        match self {
            Self::Admit(admission) => {
                let mut reads = Vec::new();
                for input in &admission.inputs {
                    let (fact, guard) = match input {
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
                Some(ConsumerFact {
                    family: FactFamily::Activation,
                    node: admission.node,
                    scope: admission.scope.clone(),
                    anchors: admission.anchors.clone(),
                    reads,
                    result: None,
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
                result: Some(SettledResult {
                    disposition: Disposition::Resolved,
                    labels: None,
                    slots: BTreeSet::new(),
                }),
            }),
            Self::Stop { .. } => None,
            Self::Cohort {
                node,
                scope,
                anchors,
                members,
                outcome,
            } => Some(ConsumerFact {
                family: FactFamily::Group,
                node: *node,
                scope: scope.clone(),
                anchors: anchors.clone(),
                reads: members.clone(),
                result: Some(cohort_result(outcome.as_ref())),
            }),
        }
    }
}

/// A `GroupResult`'s settled result: its outcome as its one label, or the
/// unmatched `contract_failed`.
#[must_use]
pub fn cohort_result(outcome: Option<&Name>) -> SettledResult {
    SettledResult {
        disposition: if outcome.is_some() {
            Disposition::Resolved
        } else {
            Disposition::ContractFailed
        },
        labels: outcome.map(|outcome| BTreeSet::from([outcome.clone()])),
        slots: BTreeSet::new(),
    }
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

#[cfg(test)]
mod tests;
