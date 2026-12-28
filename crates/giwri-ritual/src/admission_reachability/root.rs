//! The checks of the root scope, asked one node at a time.
//!
//! The root has no visits, and nothing in it ever becomes untrue: a settled
//! producer stays settled, so an admission that holds goes on holding. Two
//! things follow. Whether a node may have a status depends only on the
//! statuses its own producers have now, never on the order they came in. And
//! every state can be carried on until nothing more can happen, without
//! undoing what a check found in it. So each check becomes a question about
//! one node and the nodes before it: is there an assignment of final statuses
//! in which this admission holds? What runs beside them does not matter.
//!
//! [`Question`] answers it by giving the nodes their statuses one after
//! another, producers first. It keeps no status longer than some later node
//! needs it, and what a node waits for is kept as [`Progress`], not as the
//! statuses it was found from. A node with a thousand producers then costs a
//! thousand steps, not every combination of their results.
//!
//! One check asks about a state that is not carried on to the end: an optional
//! input is undecided when its producer has not settled yet. That producer is
//! then held back, and the rest is asked in the same way.

use super::{
    CANCELLED, Claim, ClaimBy, ConsumerRefusal, FIRST_RESULT, FIRST_SUMMARY, Findings, ModelSource,
    NodeKind, PENDING, Phase, Place, Reachability, Scope, Status, UNADMITTED, decode, encode,
};
use crate::admission_model::{ModelAlternative, ModelAtom, ModelCohort};
use crate::cohort_validation::{CohortCounts, CohortTally};
use giwri_domain::Disposition;
use giwri_grammar::Name;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A node of the root, or one of its loops: a position of the root's states.
type Unit = usize;

/// One condition on one producer's status.
enum Test<'m> {
    Final,
    Atom(&'m ModelAtom),
    Supplied(&'m ModelSource),
}

/// A condition an admission waits for: every alternative, or the one named.
struct Need<'m> {
    alternative: Option<usize>,
    producer: usize,
    test: Test<'m>,
}

/// An input that is required only when a classifier resolved with a label.
struct Guard<'m> {
    classifier: usize,
    label: &'m Name,
    source: &'m ModelSource,
}

/// What admits one node.
struct Admission<'m> {
    alternatives: usize,
    needs: Vec<Need<'m>>,
    guards: Vec<Guard<'m>>,
    /// Producers it reads without waiting for them.
    reads: Vec<usize>,
}

impl Admission<'_> {
    /// Admitted as soon as one producer has settled.
    fn on(producer: usize) -> Self {
        Self {
            alternatives: 1,
            needs: vec![Need {
                alternative: None,
                producer,
                test: Test::Final,
            }],
            guards: Vec::new(),
            reads: Vec::new(),
        }
    }
}

/// What a node has found about the producers that have a status so far. The
/// part that is not for its kind stays empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Progress {
    /// An admission's alternatives that no producer has ruled out.
    alive: Vec<usize>,
    /// Per guard, whether its label is present and its source supplied.
    guards: Vec<(Option<bool>, Option<bool>)>,
    members: Members,
}

/// What a cohort has found about its members.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Members {
    /// Some member never settles.
    unfinished: bool,
    /// A member is held back.
    held: bool,
    cancelled: bool,
    tally: CohortTally,
}

impl Members {
    /// A member is cancelled, and nothing has stopped the group yet.
    fn lack_a_stop(&self) -> bool {
        self.cancelled && !CohortCounts::stopped(&self.tally)
    }
}

/// How one unit comes by its status.
enum Waits<'m> {
    Admission(Admission<'m>),
    Cohort {
        node: usize,
        members: &'m [usize],
        counts: CohortCounts<'m>,
    },
}

/// A set of nodes, one bit each.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Nodes(Vec<u64>);

impl Nodes {
    fn none(count: usize) -> Self {
        Self(vec![0; count.div_ceil(64)])
    }

    fn insert(&mut self, node: usize) {
        self.0[node / 64] |= 1 << (node % 64);
    }

    fn contains(&self, node: usize) -> bool {
        self.0[node / 64] & (1 << (node % 64)) != 0
    }

    fn add(&mut self, other: &Self) {
        for (mine, theirs) in self.0.iter_mut().zip(&other.0) {
            *mine |= theirs;
        }
    }

    fn keep(&mut self, other: &Self) {
        for (mine, theirs) in self.0.iter_mut().zip(&other.0) {
            *mine &= theirs;
        }
    }
}

/// The root as one graph of units.
struct Root<'a, 'm> {
    reach: &'a Reachability<'m>,
    scope: &'a Scope,
    waits: Vec<Waits<'m>>,
    /// Per unit, the units it waits for or reads.
    producers: Vec<Vec<Unit>>,
    /// Per unit, the fail-fast group whose stop can cancel it.
    stops_with: Vec<Option<Unit>>,
    /// Per unit, its place in an order with every producer first.
    rank: Vec<usize>,
    /// Per unit, the nodes that have settled whenever it is admitted.
    settled_before: Vec<Nodes>,
    /// Per unit already asked about, every status it can end with.
    ends: Vec<Option<Vec<u32>>>,
    /// How many more statuses may be given.
    steps: Cell<usize>,
}

/// What one question found.
struct Answer {
    /// Every progress the asker can end with.
    ends: Vec<Progress>,
    /// For each producer asked about, its statuses and what the asker ends
    /// with beside each, as an index into `ends`.
    beside: BTreeMap<Unit, BTreeSet<(u32, usize)>>,
}

impl Reachability<'_> {
    /// Check the root scope.
    ///
    /// # Errors
    ///
    /// Refuses a root with a question too large to answer.
    pub(super) fn check_root(&self, findings: &mut Findings) -> Result<(), ConsumerRefusal> {
        let (scope, _) = self.layout(None);
        let mut root = Root::new(self, &scope);
        let mut order: Vec<Unit> = (0..root.waits.len()).collect();
        order.sort_by_key(|&unit| root.rank[unit]);
        for unit in order {
            root.check_unit(unit, findings)?;
        }
        for &site in &scope.locals {
            if let Some(template) = self.model.nodes[site].template {
                root.check_template(site, template, findings)?;
            }
        }
        Ok(())
    }
}

impl<'a, 'm> Root<'a, 'm> {
    fn new(reach: &'a Reachability<'m>, scope: &'a Scope) -> Self {
        let model = reach.model;
        let nodes: Vec<usize> = scope
            .locals
            .iter()
            .copied()
            .chain(scope.nested.iter().map(|&item| model.loops[item].entry))
            .collect();
        let count = nodes.len();
        let mut root = Self {
            reach,
            scope,
            waits: nodes
                .iter()
                .enumerate()
                .map(|(unit, &node)| Self::waits(reach, node, unit >= scope.locals.len()))
                .collect(),
            producers: Vec::with_capacity(count),
            stops_with: vec![None; count],
            rank: vec![0; count],
            settled_before: vec![Nodes::none(model.nodes.len()); count],
            ends: vec![None; count],
            steps: Cell::new(reach.limits.transitions),
        };
        for unit in 0..count {
            let producers = root.producers_of(&root.waits[unit]);
            root.producers.push(
                producers
                    .into_iter()
                    .filter(|&producer| producer != unit)
                    .collect(),
            );
        }
        for (unit, waits) in root.waits.iter().enumerate() {
            if let Waits::Cohort { node, .. } = waits
                && model.nodes[*node]
                    .cohort
                    .as_ref()
                    .is_some_and(|cohort| cohort.fail_fast.is_some())
            {
                for &member in &root.producers[unit] {
                    root.stops_with[member] = Some(unit);
                }
            }
        }
        for (rank, unit) in root
            .producers_first(0..count, |_| false)
            .into_iter()
            .enumerate()
        {
            root.rank[unit] = rank;
            root.settled_before[unit] = root.settles_before(unit);
        }
        root
    }

    fn waits(reach: &Reachability<'m>, node: usize, entering: bool) -> Waits<'m> {
        let model = reach.model;
        let described = &model.nodes[node];
        if let Some(cohort) = &described.cohort {
            let ModelCohort {
                members,
                site,
                fail_fast,
                outcomes,
            } = cohort;
            return match *site {
                None => Waits::Cohort {
                    node,
                    members,
                    counts: CohortCounts::new(
                        outcomes,
                        fail_fast.as_ref(),
                        u64::try_from(members.len()).expect("membership fits in u64"),
                    ),
                },
                // A dynamic cohort may settle once its population is fixed.
                Some(site) => Waits::Admission(Admission::on(site)),
            };
        }
        let first: &[ModelAlternative] = &model.first[node];
        let mut needs: Vec<Need<'m>> = Vec::new();
        for (position, alternative) in first.iter().enumerate() {
            let mut need = |producer, test| {
                needs.push(Need {
                    alternative: Some(position),
                    producer,
                    test,
                });
            };
            for &anchor in &alternative.frontier {
                need(anchor, Test::Final);
            }
            for atom in &alternative.atoms {
                need(atom.producer, Test::Atom(atom));
            }
        }
        let required = described
            .inputs
            .iter()
            .filter(|input| !input.optional && input.guard.is_none())
            .map(|input| &input.source);
        let initial = described
            .states
            .iter()
            .filter(|_| entering)
            .map(|declared| &declared.initial);
        for source in required.chain(initial).chain(&described.collection) {
            // A loop's budget is no fact of a visit, so nothing waits for it.
            if let Some(producer) = source.producer()
                && !matches!(source, ModelSource::VisitLimit(_))
            {
                needs.push(Need {
                    alternative: None,
                    producer,
                    test: Test::Supplied(source),
                });
            }
        }
        let guards = described
            .inputs
            .iter()
            .filter_map(|input| {
                let (classifier, label) = input.guard.as_ref()?;
                Some(Guard {
                    classifier: *classifier,
                    label,
                    source: &input.source,
                })
            })
            .collect();
        Waits::Admission(Admission {
            alternatives: first.len(),
            needs,
            guards,
            reads: described
                .inputs
                .iter()
                .filter(|input| input.optional)
                .filter_map(|input| input.source.producer())
                .collect(),
        })
    }

    fn settles_before(&self, unit: Unit) -> Nodes {
        let count = self.reach.model.nodes.len();
        let settled = |producers: &mut dyn Iterator<Item = usize>| {
            let mut nodes = Nodes::none(count);
            for producer in producers {
                nodes.insert(producer);
                if let Some(unit) = self.unit_of(producer) {
                    nodes.add(&self.settled_before[unit]);
                }
            }
            nodes
        };
        let admission = match &self.waits[unit] {
            Waits::Cohort { members, .. } => return settled(&mut members.iter().copied()),
            Waits::Admission(admission) => admission,
        };
        let needed = |alternative: Option<usize>| {
            let needs = admission.needs.iter();
            let needs = needs.filter(move |need| need.alternative == alternative);
            settled(&mut needs.map(|need| need.producer))
        };
        let mut nodes = needed(None);
        nodes.add(&settled(
            &mut admission.guards.iter().map(|guard| guard.classifier),
        ));
        let alternatives = (0..admission.alternatives).map(|position| needed(Some(position)));
        let every = alternatives.reduce(|mut every, next| {
            every.keep(&next);
            every
        });
        nodes.add(&every.unwrap_or(Nodes::none(count)));
        nodes
    }

    /// The unit that holds a node's status in the root.
    fn unit_of(&self, node: usize) -> Option<Unit> {
        match self.scope.places[node] {
            Place::Local(unit) => Some(unit),
            Place::Nested(nested, _) => Some(self.scope.locals.len() + nested),
            _ => None,
        }
    }

    /// A unit's node: a loop's is its entry.
    fn node_of(&self, unit: Unit) -> usize {
        match unit.checked_sub(self.scope.locals.len()) {
            Some(nested) => self.reach.model.loops[self.scope.nested[nested]].entry,
            None => self.scope.locals[unit],
        }
    }

    fn producers_of(&self, waits: &Waits<'_>) -> BTreeSet<Unit> {
        let nodes: Vec<usize> = match waits {
            Waits::Cohort { members, .. } => members.to_vec(),
            Waits::Admission(admission) => admission
                .needs
                .iter()
                .map(|need| need.producer)
                .chain(admission.guards.iter().flat_map(|guard| {
                    std::iter::once(guard.classifier).chain(guard.source.producer())
                }))
                .chain(admission.reads.iter().copied())
                .collect(),
        };
        nodes
            .into_iter()
            .filter_map(|node| self.unit_of(node))
            .collect()
    }

    /// `wanted` and what they need, each after its producers, going down one
    /// producer before the next. That keeps few of them waiting at once.
    fn producers_first(
        &self,
        wanted: impl IntoIterator<Item = Unit>,
        known: impl Fn(Unit) -> bool,
    ) -> Vec<Unit> {
        let mut seen = vec![false; self.waits.len()];
        let mut order = Vec::new();
        for unit in wanted {
            let mut path = vec![(unit, false)];
            while let Some((unit, done)) = path.pop() {
                if done {
                    order.push(unit);
                } else if !std::mem::replace(&mut seen[unit], true) {
                    path.push((unit, true));
                    if !known(unit) {
                        let producers = self.producers[unit].iter().rev();
                        path.extend(producers.map(|&producer| (producer, false)));
                    }
                }
            }
        }
        order
    }

    // What one status of one unit says.

    fn status(&self, node: usize, value: u32) -> Status {
        self.reach.status_at(self.scope, node, value, false)
    }

    fn passes(&self, test: &Test<'_>, producer: usize, value: u32) -> bool {
        let status = self.status(producer, value);
        match test {
            Test::Final => status.is_final(),
            Test::Atom(atom) => self
                .reach
                .result_of(producer, status)
                .is_some_and(|result| atom.accepts(result)),
            Test::Supplied(source) => self.reach.supplies(source, status),
        }
    }

    /// Every status an admitted unit can end with.
    fn admitted(&self, unit: Unit) -> Vec<u32> {
        let locals = self.scope.locals.len();
        if let Some(nested) = unit.checked_sub(locals) {
            let inner = &self.reach.scopes[&Some(self.scope.nested[nested])];
            return (0..inner.summaries.len())
                .filter(|&summary| inner.summary_successors[summary].is_empty())
                .map(|summary| encode(FIRST_SUMMARY, summary))
                .collect();
        }
        let node = self.scope.locals[unit];
        if self.reach.model.nodes[node].kind == NodeKind::Site {
            return vec![FIRST_RESULT];
        }
        (0..self.reach.results.classes[node].len())
            .map(|class| encode(FIRST_RESULT, class))
            .chain(self.stops_with[unit].map(|_| CANCELLED))
            .collect()
    }

    /// Every status an admitted unit can have while `node` has not settled
    /// and still may.
    fn unsettled(&self, unit: Unit, node: usize) -> Vec<u32> {
        let mut statuses = vec![PENDING];
        if let Some(nested) = unit.checked_sub(self.scope.locals.len()) {
            let inner = &self.reach.scopes[&Some(self.scope.nested[nested])];
            statuses.extend(
                (0..inner.summaries.len())
                    .map(|summary| encode(FIRST_SUMMARY, summary))
                    .filter(|&value| {
                        let status = self.status(node, value);
                        !status.is_final() && !status.is_impossible()
                    }),
            );
        }
        statuses
    }

    // What a unit makes of its producers.

    fn untouched(&self, waits: &Waits<'_>) -> Progress {
        match waits {
            Waits::Cohort { counts, .. } => Progress::of(Members {
                tally: counts.none_ended(),
                ..Members::default()
            }),
            Waits::Admission(admission) => {
                // A producer the root cannot see never settles.
                let hidden = |producer: usize| self.unit_of(producer).is_none();
                let needs = admission.needs.iter();
                let dead: Vec<_> = needs
                    .filter(|need| hidden(need.producer))
                    .map(|need| need.alternative)
                    .collect();
                Progress {
                    members: Members::default(),
                    alive: (0..admission.alternatives)
                        .filter(|&position| {
                            !dead.contains(&None) && !dead.contains(&Some(position))
                        })
                        .collect(),
                    guards: admission
                        .guards
                        .iter()
                        .map(|guard| match guard.source.producer() {
                            None => (None, Some(true)),
                            Some(producer) => (None, hidden(producer).then_some(false)),
                        })
                        .collect(),
                }
            }
        }
    }

    /// The progress once `unit` has the status `value`.
    fn after(&self, waits: &Waits<'_>, progress: &Progress, unit: Unit, value: u32) -> Progress {
        let (group, counts) = match waits {
            Waits::Cohort {
                members, counts, ..
            } => (members, counts),
            Waits::Admission(admission) => {
                return self.after_admission(admission, progress, unit, value);
            }
        };
        let mut members = progress.members.clone();
        for &member in *group {
            if self.unit_of(member) != Some(unit) {
                continue;
            }
            let status = self.status(member, value);
            match status {
                Status::Cancelled => members.cancelled = true,
                Status::Pending if !members.held => members.held = true,
                Status::Settled(_) => {}
                _ => members.unfinished = true,
            }
            let result = self
                .reach
                .result_of(member, status)
                .map(crate::NodeResult::member_labels);
            members.tally = counts.after(&members.tally, result.as_ref());
        }
        if members.unfinished && !counts.can_stop() {
            // Nothing about the other members matters any more.
            (members.held, members.tally) = (false, counts.none_ended());
        }
        Progress::of(members)
    }

    fn after_admission(
        &self,
        admission: &Admission<'_>,
        progress: &Progress,
        unit: Unit,
        value: u32,
    ) -> Progress {
        let Progress {
            mut alive,
            mut guards,
            members,
        } = progress.clone();
        for need in &admission.needs {
            if self.unit_of(need.producer) == Some(unit)
                && !self.passes(&need.test, need.producer, value)
            {
                alive.retain(|&position| need.alternative.is_some_and(|one| one != position));
            }
        }
        for (guard, (labelled, supplied)) in admission.guards.iter().zip(&mut guards) {
            if self.unit_of(guard.classifier) == Some(unit) {
                // Only a resolved classifier proves a label absent.
                let status = self.status(guard.classifier, value);
                match self.reach.result_of(guard.classifier, status) {
                    Some(result) if result.disposition == Disposition::Resolved => {
                        *labelled = Some(result.labels.contains(guard.label));
                    }
                    _ => alive.clear(),
                }
            }
            if let Some(producer) = guard.source.producer()
                && self.unit_of(producer) == Some(unit)
            {
                *supplied = Some(self.passes(&Test::Supplied(guard.source), producer, value));
            }
            if (*labelled, *supplied) == (Some(true), Some(false)) {
                alive.clear();
            }
            if labelled.is_some() && supplied.is_some() {
                *supplied = Some(true);
            }
        }
        if alive.is_empty() {
            guards.clear();
        }
        Progress {
            alive,
            guards,
            members,
        }
    }

    /// The statuses a unit can have after its producers. None at all when
    /// they do not go together.
    fn statuses(&self, unit: Unit, progress: &Progress, held: Option<(Unit, usize)>) -> Vec<u32> {
        let is_held = held.filter(|(held, _)| *held == unit);
        let Waits::Cohort { node, counts, .. } = &self.waits[unit] else {
            if progress.alive.is_empty() {
                return is_held.map_or_else(|| vec![UNADMITTED], |_| Vec::new());
            }
            if let Some((_, node)) = is_held {
                return self.unsettled(unit, node);
            }
            let mut statuses = self.admitted(unit);
            // A group is held back by any one of its members.
            if held.is_some_and(|(held, _)| self.holds_back(unit, held)) {
                statuses.push(PENDING);
            }
            return statuses;
        };
        let members = &progress.members;
        if members.lack_a_stop() {
            return Vec::new();
        }
        match (is_held, members.unfinished, members.held) {
            (Some(_), false, true) => vec![PENDING],
            (Some(_), _, _) => Vec::new(),
            (None, true, _) | (None, _, true) => vec![UNADMITTED],
            (None, false, false) => {
                let outcomes = counts.outcome_set(&members.tally);
                let class = self.reach.outcome_class(*node, &outcomes);
                vec![encode(FIRST_RESULT, class)]
            }
        }
    }

    fn holds_back(&self, member: Unit, group: Unit) -> bool {
        matches!(self.waits[group], Waits::Cohort { .. }) && self.producers[group].contains(&member)
    }
}

/// One question: what can `asker` end with, beside which statuses of its
/// producers?
struct Question<'q, 'm> {
    /// The node that is checked.
    node: usize,
    asker: &'q Waits<'m>,
    /// The unit that asks, unless it is a template.
    unit: Option<Unit>,
    producers: Vec<Unit>,
    /// This unit is admitted, but the node in it has not settled.
    held: Option<(Unit, usize)>,
}

/// Who hears of a unit's status: the asker, or a unit after it. This is also
/// where their progress is kept: the asker's first, then every unit's.
type Seat = usize;

const ASKER: Seat = 0;

/// The units that matter to one question, in the order they are given a
/// status: each after its producers.
struct Plan {
    order: Vec<Unit>,
    /// By seat, what hears of it and what it hears of.
    consumers: Vec<Vec<Seat>>,
    producers: Vec<Vec<Seat>>,
    /// Seats that matter whatever becomes of their consumers.
    pinned: Vec<bool>,
    /// This unit's statuses are known without its producers.
    known: Option<Unit>,
}

impl<'m> Root<'_, 'm> {
    /// The units that matter to a question.
    ///
    /// Walking back from the asker, everything behind the only unit left to
    /// look at reaches the asker through that unit alone. What that unit can
    /// end with is known by then, so the walk stops there.
    ///
    /// A member that can be cancelled brings its group along, whoever asks:
    /// only a stop cancels it, and any later step may read that it was.
    fn relevant(&self, question: &Question<'_, 'm>) -> (Vec<Unit>, Option<Unit>) {
        let mut left: BTreeSet<(usize, Unit)> = BTreeSet::new();
        let mut seen: BTreeSet<Unit> = BTreeSet::new();
        // A group whose stop matters is there for its members, not its result.
        let mut stops: BTreeSet<Unit> = BTreeSet::new();
        for &unit in &question.producers {
            seen.insert(unit);
            left.insert((self.rank[unit], unit));
        }
        let mut known = None;
        while let Some((_, unit)) = left.pop_last() {
            if left.is_empty()
                && self.stops_with[unit].is_none()
                && !stops.contains(&unit)
                && self.ends[unit].is_some()
            {
                known = Some(unit);
                break;
            }
            let group = self.stops_with[unit]
                .filter(|&group| question.unit != Some(group) && stops.insert(group));
            for &producer in self.producers[unit].iter().chain(&group) {
                if seen.insert(producer) {
                    left.insert((self.rank[producer], producer));
                }
            }
        }
        let wanted = question.producers.iter().copied().chain(stops);
        let order = self.producers_first(wanted, |unit| known == Some(unit));
        (order, known)
    }

    fn plan(&self, question: &Question<'_, 'm>) -> Plan {
        let (order, known) = self.relevant(question);
        let seat_of: HashMap<Unit, Seat> = order.iter().copied().zip(1..).collect();
        let mut consumers = vec![Vec::new(); order.len() + 1];
        let mut producers = vec![Vec::new(); order.len() + 1];
        let asked = question.producers.iter().map(|&unit| (ASKER, unit));
        let waited = order
            .iter()
            .filter(|&&unit| known != Some(unit))
            .flat_map(|&unit| {
                let seat = seat_of[&unit];
                self.producers[unit]
                    .iter()
                    .map(move |&producer| (seat, producer))
            });
        for (seat, producer) in asked.chain(waited) {
            consumers[seat_of[&producer]].push(seat);
            producers[seat].push(seat_of[&producer]);
        }
        let pinned = |unit: &Unit| {
            question.held.is_some_and(|(held, _)| held == *unit) || self.can_stop(*unit)
        };
        Plan {
            pinned: std::iter::once(true)
                .chain(order.iter().map(pinned))
                .collect(),
            order,
            consumers,
            producers,
            known,
        }
    }

    /// Whether the unit is a group with a fail-fast stop.
    fn can_stop(&self, unit: Unit) -> bool {
        matches!(&self.waits[unit], Waits::Cohort { counts, .. } if counts.can_stop())
    }

    /// The statuses of a unit whose producers do not matter.
    fn given(&self, unit: Unit, held: Option<(Unit, usize)>) -> Vec<u32> {
        let mut ends = self.ends[unit].clone().unwrap_or_default();
        let admitted = ends.iter().any(|&value| value != UNADMITTED);
        match held {
            Some((held, node)) if held == unit => {
                let unsettled = admitted.then(|| self.unsettled(unit, node));
                ends = unsettled.unwrap_or_default();
            }
            // A group is held back by any one of its members.
            Some((held, _)) if admitted && self.holds_back(unit, held) => ends.push(PENDING),
            _ => {}
        }
        ends
    }
}

/// What every unit still waiting has found so far, by seat, as the number of
/// its [`Progress`]. The hash is kept beside it, since it changes in few
/// seats at a time.
#[derive(Clone, PartialEq, Eq)]
struct Combination {
    hash: u64,
    progress: Vec<u32>,
}

/// Nothing found yet, or nothing kept any more.
const UNTOUCHED: u32 = 0;

/// It no longer matters what this unit finds.
const IGNORED: u32 = u32::MAX;

impl Combination {
    fn set(&mut self, seat: Seat, number: u32) {
        let mixed = |number: u32| {
            let seat = u64::try_from(seat).expect("a seat fits in u64");
            let one = (seat << 32 | u64::from(number)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            (one ^ (one >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        };
        let before = std::mem::replace(&mut self.progress[seat], number);
        self.hash ^= mixed(before) ^ mixed(number);
    }
}

impl std::hash::Hash for Combination {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

/// The statuses given in one step: from one combination, to another. None is
/// any status at all, where it does not matter.
type Moves = Vec<(usize, Option<u32>, usize)>;

/// What a unit knows of its own status before all its producers have one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Certain {
    Nothing,
    /// It stays unadmitted, but a member of it may still be cancelled, which
    /// takes a stop.
    Unadmitted,
    /// It stays unadmitted, and nothing more it hears matters.
    Closed,
}

/// One question being answered.
struct Asking<'r, 'a, 'm> {
    root: &'r Root<'a, 'm>,
    question: &'r Question<'r, 'm>,
    plan: Plan,
    /// Every progress so far, by number, and what it is certain of.
    known: Vec<(Progress, Certain)>,
    numbers: HashMap<(Progress, Certain), u32>,
    /// What each status made of each progress.
    after: HashMap<(Seat, u32, Unit, u32), u32>,
    /// The asker can end unadmitted.
    unadmitted: Option<u32>,
}

impl<'m> Root<'_, 'm> {
    /// Give every unit that matters every status it can have, and follow what
    /// the units after it make of that.
    fn ask(
        &self,
        question: &Question<'_, 'm>,
        beside: &BTreeSet<Unit>,
    ) -> Result<Answer, ConsumerRefusal> {
        let mut asking = Asking {
            root: self,
            question,
            plan: self.plan(question),
            known: Vec::new(),
            numbers: HashMap::new(),
            after: HashMap::new(),
            unadmitted: None,
        };
        let mut combinations = vec![Combination {
            hash: 0,
            progress: vec![UNTOUCHED; asking.plan.order.len() + 1],
        }];
        let mut steps: Vec<(usize, Moves)> = Vec::with_capacity(asking.plan.order.len());
        for seat in 1..=asking.plan.order.len() {
            let (next, moves) = asking.step(seat, &combinations)?;
            steps.push((combinations.len(), moves));
            combinations = next;
        }
        let mut ends: Vec<Progress> = Vec::new();
        let mut index_of: HashMap<u32, usize> = HashMap::new();
        ends.extend(
            asking
                .unadmitted
                .map(|number| asking.progress(ASKER, number)),
        );
        let mut after: Vec<BTreeSet<usize>> = combinations
            .iter()
            .map(|combination| {
                let number = combination.progress[ASKER];
                let index = *index_of.entry(number).or_insert_with(|| {
                    ends.push(asking.progress(ASKER, number));
                    ends.len() - 1
                });
                BTreeSet::from([index])
            })
            .collect();
        // Back again, to see which statuses go with which end.
        let mut found: BTreeMap<Unit, BTreeSet<(u32, usize)>> = BTreeMap::new();
        for (unit, (count, moves)) in asking.plan.order.iter().zip(&steps).rev() {
            if found.len() == beside.len() {
                break;
            }
            let mut before = vec![BTreeSet::new(); *count];
            for &(from, _, to) in moves {
                before[from].extend(&after[to]);
            }
            if beside.contains(unit) {
                let mut ends = BTreeSet::new();
                for &(_, value, to) in moves {
                    ends.extend(
                        value
                            .iter()
                            .flat_map(|&value| after[to].iter().map(move |&end| (value, end))),
                    );
                }
                found.insert(*unit, ends);
            }
            after = before;
        }
        Ok(Answer {
            ends,
            beside: found,
        })
    }
}

impl<'m> Asking<'_, '_, 'm> {
    fn waits(&self, seat: Seat) -> &Waits<'m> {
        match seat.checked_sub(1) {
            None => self.question.asker,
            Some(index) => &self.root.waits[self.plan.order[index]],
        }
    }

    fn unit_at(&self, seat: Seat) -> Option<Unit> {
        match seat.checked_sub(1) {
            None => self.question.unit,
            Some(index) => Some(self.plan.order[index]),
        }
    }

    fn progress(&self, seat: Seat, number: u32) -> Progress {
        if number == UNTOUCHED {
            self.root.untouched(self.waits(seat))
        } else {
            self.known[decode(1, number)].0.clone()
        }
    }

    /// Whether what a seat hears can still change what it ends with.
    fn listens(&self, combination: &Combination, seat: Seat) -> bool {
        match combination.progress[seat] {
            UNTOUCHED => true,
            IGNORED => false,
            number => self.known[decode(1, number)].1 != Certain::Closed,
        }
    }

    /// Give the unit at `seat` every status it can have in each combination.
    fn step(
        &mut self,
        seat: Seat,
        combinations: &[Combination],
    ) -> Result<(Vec<Combination>, Moves), ConsumerRefusal> {
        let unit = self.plan.order[seat - 1];
        let mut index_of: HashMap<Combination, usize> = HashMap::new();
        let mut moves = Vec::new();
        let mut statuses: HashMap<u32, Vec<Option<u32>>> = HashMap::new();
        for (from, combination) in combinations.iter().enumerate() {
            let number = combination.progress[seat];
            let matters =
                self.plan.pinned[seat] || (number != IGNORED && self.is_heard(combination, seat));
            let values = if matters {
                statuses
                    .entry(number)
                    .or_insert_with(|| {
                        let held = self.question.held;
                        let values = if self.plan.known == Some(unit) {
                            self.root.given(unit, held)
                        } else {
                            let progress = self.progress(seat, number);
                            self.root.statuses(unit, &progress, held)
                        };
                        values.into_iter().map(Some).collect()
                    })
                    .clone()
            } else {
                vec![None]
            };
            // Whom its group cancels matters only to someone else who reads it.
            // To the group itself, it is stopped by then either way.
            let unread = self.root.stops_with[unit].is_some_and(|group| {
                !self.plan.consumers[seat].iter().any(|&consumer| {
                    self.unit_at(consumer) != Some(group) && self.listens(combination, consumer)
                })
            });
            for value in values {
                if unread && value == Some(CANCELLED) {
                    continue;
                }
                let mut combination = combination.clone();
                combination.set(seat, UNTOUCHED);
                if let Some(value) = value {
                    self.tell(&mut combination, seat, value, seat);
                    if self.is_over(&combination) {
                        continue;
                    }
                }
                let count = index_of.len();
                let to = *index_of.entry(combination).or_insert(count);
                let left = self.root.steps.get();
                if index_of.len() > self.root.reach.limits.states || left == 0 {
                    return Err(self.root.reach.question_too_large(self.question.node));
                }
                self.root.steps.set(left - 1);
                moves.push((from, value, to));
            }
        }
        let mut next: Vec<(Combination, usize)> = index_of.into_iter().collect();
        next.sort_unstable_by_key(|&(_, index)| index);
        let next = next.into_iter().map(|(combination, _)| combination);
        Ok((next.collect(), moves))
    }

    /// Whether the asker is certain to end unadmitted. Nothing else this
    /// combination leads to is worth following. It may still turn out not to
    /// go together, but that a node may stay unadmitted refuses nothing.
    fn is_over(&mut self, combination: &Combination) -> bool {
        let over = !self.listens(combination, ASKER);
        if over {
            self.unadmitted.get_or_insert(combination.progress[ASKER]);
        }
        over
    }

    fn is_heard(&self, combination: &Combination, seat: Seat) -> bool {
        let mut consumers = self.plan.consumers[seat].iter();
        consumers.any(|&consumer| self.listens(combination, consumer))
    }

    /// Tell everyone who still listens that a unit has this status. `now` is
    /// the seat whose turn it is.
    fn tell(&mut self, combination: &mut Combination, seat: Seat, value: u32, now: Seat) {
        for index in 0..self.plan.consumers[seat].len() {
            let consumer = self.plan.consumers[seat][index];
            if !self.listens(combination, consumer) {
                continue;
            }
            // A stop counts its members once each, when their turn comes.
            if seat != now
                && matches!(self.waits(consumer), Waits::Cohort { counts, .. } if counts.can_stop())
            {
                continue;
            }
            let before = combination.progress[consumer];
            let number = self.after(consumer, before, self.plan.order[seat - 1], value);
            combination.set(consumer, number);
            let certain = self.known[decode(1, number)].1;
            if consumer != ASKER && certain != Certain::Nothing && before != number {
                self.tell(combination, consumer, UNADMITTED, now);
            }
            if certain == Certain::Closed {
                self.ignore_producers(combination, consumer, now);
            }
        }
    }

    /// What only this seat waited for does not matter any more.
    fn ignore_producers(&self, combination: &mut Combination, seat: Seat, now: Seat) {
        let mut quiet = vec![seat];
        while let Some(seat) = quiet.pop() {
            for &producer in &self.plan.producers[seat] {
                if producer > now
                    && !self.plan.pinned[producer]
                    && combination.progress[producer] != IGNORED
                    && !self.is_heard(combination, producer)
                {
                    combination.set(producer, IGNORED);
                    quiet.push(producer);
                }
            }
        }
    }

    fn after(&mut self, seat: Seat, number: u32, unit: Unit, value: u32) -> u32 {
        let key = (seat, number, unit, value);
        if let Some(&known) = self.after.get(&key) {
            return known;
        }
        let waits = self.waits(seat);
        let progress = self
            .root
            .after(waits, &self.progress(seat, number), unit, value);
        let certain = match waits {
            Waits::Admission(_) if progress.alive.is_empty() => Certain::Closed,
            Waits::Cohort { counts, .. } if progress.members.unfinished => {
                let settled = !counts.can_stop() || CohortCounts::stopped(&progress.members.tally);
                if seat == ASKER || settled {
                    Certain::Closed
                } else {
                    Certain::Unadmitted
                }
            }
            _ => Certain::Nothing,
        };
        let next = encode(1, self.known.len());
        let number = *self
            .numbers
            .entry((progress, certain))
            .or_insert_with_key(|known| {
                self.known.push(known.clone());
                next
            });
        self.after.insert(key, number);
        number
    }
}

// The checks.
impl Root<'_, '_> {
    fn check_unit(&mut self, unit: Unit, findings: &mut Findings) -> Result<(), ConsumerRefusal> {
        let asker = &self.waits[unit];
        let question = Question {
            node: self.node_of(unit),
            asker,
            unit: Some(unit),
            producers: self.producers[unit].clone(),
            held: None,
        };
        let beside = match asker {
            Waits::Admission(_) => question.producers.iter().copied().collect(),
            Waits::Cohort { .. } => BTreeSet::new(),
        };
        let answer = self.ask(&question, &beside)?;
        let ends: BTreeSet<u32> = answer
            .ends
            .iter()
            .flat_map(|progress| self.statuses(unit, progress, None))
            .collect();
        let model = self.reach.model;
        let (node, entering) = (question.node, unit >= self.scope.locals.len());
        if !entering {
            let settled = ends.iter().filter(|&&value| value >= FIRST_RESULT);
            let classes = settled.map(|&value| (node, decode(FIRST_RESULT, value)));
            findings.occurred.extend(classes);
        }
        if matches!(model.nodes[node].kind, NodeKind::Summon | NodeKind::Site) {
            self.check_admission(unit, node, entering, &answer, findings)?;
        }
        self.ends[unit] = Some(ends.into_iter().collect());
        Ok(())
    }

    fn check_admission(
        &self,
        unit: Unit,
        node: usize,
        entering: bool,
        answer: &Answer,
        findings: &mut Findings,
    ) -> Result<(), ConsumerRefusal> {
        let model = self.reach.model;
        let admitted = answer.ends.iter().map(|progress| &progress.alive);
        for alive in admitted.clone() {
            let satisfied = alive.iter().map(|&position| (node, Phase::First, position));
            findings.satisfied.extend(satisfied);
        }
        if admitted.clone().any(|alive| alive.len() >= 2) {
            findings.refuse_overlap(model, node, "when");
        }
        if admitted.clone().all(Vec::is_empty) {
            return Ok(());
        }
        self.note_claims(node, entering, answer, findings);
        for (position, input) in model.nodes[node].inputs.iter().enumerate() {
            let read = (node, position);
            let awaited = !input.optional || model.undeliverable.contains(&read);
            let Some(producer) = input
                .source
                .producer()
                .filter(|_| !awaited && !input.previous)
            else {
                continue;
            };
            let undecided = match self.unit_of(producer) {
                None => true,
                Some(producing) => {
                    if model.is_fail_fast_member(producer)
                        && answer.with_statuses(producing).any(|(value, progress)| {
                            !progress.alive.is_empty()
                                && self.status(producer, value) == Status::Cancelled
                        })
                    {
                        findings.timing_dependent.insert(read);
                    }
                    let question = Question {
                        node,
                        asker: &self.waits[unit],
                        unit: Some(unit),
                        producers: self.producers[unit].clone(),
                        held: Some((producing, producer)),
                    };
                    !self.settled_before[unit].contains(producer)
                        && self
                            .ask(&question, &BTreeSet::new())?
                            .ends
                            .iter()
                            .any(|progress| !progress.alive.is_empty())
                }
            };
            if undecided {
                findings.refuse_undecided(model, node, producer, input);
            }
        }
        Ok(())
    }

    /// Record what each admitting alternative anchors on and consumes.
    fn note_claims(&self, node: usize, entering: bool, answer: &Answer, findings: &mut Findings) {
        let model = self.reach.model;
        let described = &model.nodes[node];
        for (position, alternative) in model.first[node].iter().enumerate() {
            let by = ClaimBy::First(position);
            let holds = |progress: &Progress| progress.alive.contains(&position);
            // A site's anchor is its collection, which it consumes only as a slot.
            if described.kind != NodeKind::Site {
                let atoms = alternative.atoms.iter().map(|atom| atom.producer);
                for producer in alternative.frontier.iter().copied().chain(atoms) {
                    self.note_claim(answer, (node, by), producer, |_| true, holds, findings);
                }
            }
            let required = described
                .inputs
                .iter()
                .filter(|input| !input.optional && input.guard.is_none())
                .map(|input| &input.source);
            let initial = described
                .states
                .iter()
                .filter(|_| entering)
                .map(|declared| &declared.initial);
            for source in required.chain(initial).chain(&described.collection) {
                self.note_consumed(answer, (node, by), source, holds, findings);
            }
        }
        let mut guards = 0..;
        for input in &described.inputs {
            let guard = input.guard.as_ref().and_then(|_| guards.next());
            if (!input.optional && guard.is_none())
                || input.source.producer().is_some_and(|producer| {
                    input.previous && !model.upstream_in_visit(producer, node)
                })
            {
                continue;
            }
            let selected = |progress: &Progress| {
                !progress.alive.is_empty() && guard.is_none_or(|guard| progress.labelled(guard))
            };
            self.note_consumed(
                answer,
                (node, ClaimBy::Read),
                &input.source,
                selected,
                findings,
            );
        }
    }

    /// Record a claim on a source that is a settled fact supplied here.
    fn note_consumed(
        &self,
        answer: &Answer,
        by: (usize, ClaimBy),
        source: &ModelSource,
        when: impl Fn(&Progress) -> bool,
        findings: &mut Findings,
    ) {
        if let Some(producer) = source.producer()
            && source.is_fact()
        {
            let supplied = |status| self.reach.supplies(source, status);
            self.note_claim(answer, by, producer, supplied, when, findings);
        }
    }

    fn note_claim(
        &self,
        answer: &Answer,
        (claimant, by): (usize, ClaimBy),
        producer: usize,
        supplied: impl Fn(Status) -> bool,
        when: impl Fn(&Progress) -> bool,
        findings: &mut Findings,
    ) {
        let Some(unit) = self.unit_of(producer) else {
            return;
        };
        for (value, progress) in answer.with_statuses(unit) {
            if let status @ Status::Settled(class) = self.status(producer, value)
                && supplied(status)
                && when(progress)
            {
                findings.claims.insert(Claim {
                    claimant,
                    by,
                    producer,
                    class,
                });
            }
        }
    }

    /// Every template input must already be fixed when its site admits members.
    fn check_template(
        &self,
        site: usize,
        template: usize,
        findings: &mut Findings,
    ) -> Result<(), ConsumerRefusal> {
        let model = self.reach.model;
        let mut admission = Admission::on(site);
        let inputs = &model.nodes[template].inputs;
        admission.reads = inputs
            .iter()
            .filter_map(|input| input.source.producer())
            .collect();
        let asker = Waits::Admission(admission);
        let producers = self.producers_of(&asker);
        let question = |held| Question {
            node: site,
            asker: &asker,
            unit: None,
            producers: producers.iter().copied().collect(),
            held,
        };
        let answer = self.ask(&question(None), &producers)?;
        let settles = |progress: &Progress| !progress.alive.is_empty();
        if !answer.ends.iter().any(settles) {
            return Ok(());
        }
        for input in inputs {
            let by = (template, ClaimBy::Read);
            self.note_consumed(&answer, by, &input.source, settles, findings);
            let Some(producer) = input.source.producer() else {
                continue;
            };
            if model.precedes[producer][site] {
                continue;
            }
            let Some(unit) = self.unit_of(producer) else {
                findings.refuse_unordered(model, site, producer, input);
                continue;
            };
            let ran = answer.with_statuses(unit).any(|(value, progress)| {
                settles(progress) && !self.status(producer, value).is_impossible()
            });
            let held = question(Some((unit, producer)));
            if ran || self.ask(&held, &BTreeSet::new())?.ends.iter().any(settles) {
                findings.refuse_unordered(model, site, producer, input);
            }
        }
        Ok(())
    }
}

impl Progress {
    fn of(members: Members) -> Self {
        Self {
            members,
            ..Self::default()
        }
    }

    fn labelled(&self, guard: usize) -> bool {
        self.guards[guard].0 == Some(true)
    }
}

impl Answer {
    /// What a producer can be, and what the asker ends with beside it.
    fn with_statuses(&self, unit: Unit) -> impl Iterator<Item = (u32, &Progress)> {
        self.beside
            .get(&unit)
            .into_iter()
            .flatten()
            .map(|&(value, end)| (value, &self.ends[end]))
    }
}
