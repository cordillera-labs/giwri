//! The static topology of a validated consumer-declared Ritual (plan §7.4).
//!
//! Everything here is read off what validation computed: the dependency
//! graph, the loop forest, the computed scopes, the normalized alternatives,
//! the reachable-state analysis, the cohort analyses, and the work ceiling.
//! Nothing is derived a second time. What this module adds is presentation:
//! stable ids, a canonical order for everything whose authored order means
//! nothing, and the grouping §7.4 lists.

mod claims;
mod cohorts;
mod conditions;
mod diagnostics;
mod edges;
mod loops;
mod nodes;
#[cfg(test)]
mod tests;

use crate::admission_model::{AdmissionModel, NodeKind};
use crate::admission_reachability::Findings;
use crate::{ConsumerGraph, ConsumerWorkCeiling, ResultAlphabets};
use giwri_domain::{CanonicalJson, Disposition};
use giwri_grammar::{ConsumerRitual, Name, ReportQualifier};
use std::collections::BTreeMap;

/// What a node is in the dependency graph.
pub use crate::admission_model::NodeKind as TopologyNodeKind;
pub(crate) use diagnostics::acknowledge;

/// The canonical record of one normalized admission condition, as the
/// topology spells it: its producer and its test. A condition on a value
/// fixed before any node runs has none; validation refuses those.
#[must_use]
pub fn condition_record(condition: &crate::AdmissionCondition) -> Option<CanonicalJson> {
    conditions::condition(condition).map(|condition| conditions::record(&condition))
}

/// The static topology of one validated Ritual. Every list is in a canonical
/// order: by id, or by the canonical bytes of what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsumerTopology {
    pub ritual: Name,
    pub nodes: Vec<TopologyNode>,
    pub edges: Vec<TopologyEdge>,
    pub loops: Vec<TopologyLoop>,
    pub cohorts: Vec<TopologyCohort>,
    pub producers: Vec<TopologyProducer>,
    pub diagnostics: Vec<TopologyDiagnostic>,
    pub ceilings: TopologyCeilings,
}

/// One Summon, group, Gather, expansion site, or loop exhaustion.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyNode {
    /// The authored name, or `<entry>.exhaustion` for a loop's exhaustion.
    pub id: String,
    pub kind: TopologyNodeKind,
    /// The loop entry whose exhaustion this is.
    pub owner: Option<Name>,
    /// The entry of the loop its Activations live in; `None` is the root.
    pub scope: Option<Name>,
    pub roles: Vec<TopologyRole>,
    pub outcomes: Option<TopologyOutcomes>,
    /// The first-visit admission alternatives, in canonical order.
    pub alternatives: Vec<TopologyAlternative>,
}

/// A part a node plays in the control structure.
///
/// Variants are in the order of their keywords, so a sorted role list reads
/// alphabetically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopologyRole {
    CohortGate,
    ContinuationOnly,
    ExitConsumer,
    LeadIn,
    LoopEntry,
    Member,
    RitualEntry,
    SideBranch,
    Template,
}

impl TopologyRole {
    /// The stable spelling of the role.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::CohortGate => "cohort_gate",
            Self::ContinuationOnly => "continuation_only",
            Self::ExitConsumer => "exit_consumer",
            Self::LeadIn => "lead_in",
            Self::LoopEntry => "loop_entry",
            Self::Member => "member",
            Self::RitualEntry => "ritual_entry",
            Self::SideBranch => "side_branch",
            Self::Template => "template",
        }
    }
}

/// A node's declared outcome labels, and every set of them one resolved
/// result can carry together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyOutcomes {
    pub labels: Vec<Name>,
    pub label_sets: Vec<Vec<Name>>,
}

/// One alternative of a normalized `when` or `again`.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyAlternative {
    pub conditions: Vec<TopologyCondition>,
    /// The requirements no other requirement follows (§5.3).
    pub frontier: Vec<String>,
    /// For `again`, the frontier of the conditions alone. Empty otherwise.
    pub decision_point: Vec<String>,
}

/// One settled-fact test of an alternative or a guarded input.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyCondition {
    pub producer: String,
    pub test: TopologyTest,
}

/// What a condition tests of its producer's settled fact.
#[derive(Debug, Clone, PartialEq)]
pub enum TopologyTest {
    /// The producer resolved carrying at least one of these labels.
    Outcome { any_of: Vec<Name> },
    /// The producer settled with this disposition, narrowed by the canonical
    /// records of a detail and a physical attempt.
    Disposition {
        disposition: Disposition,
        detail: Option<CanonicalJson>,
        attempt: Option<CanonicalJson>,
    },
    /// A JSON value the producer resolved satisfies this canonical comparison.
    Value {
        path: String,
        comparison: CanonicalJson,
    },
    /// The loop ran out of visits.
    Exhausted,
}

/// One dependency of the graph (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyEdge {
    pub source: String,
    pub target: String,
    pub kind: TopologyEdgeKind,
    /// The authored reference the target reads, when it reads one.
    pub reads: Option<String>,
    /// `reads` names the retained candidate of a failed slot.
    pub evidence: bool,
    /// The state an `initial` or `previous` edge supplies.
    pub state: Option<Name>,
    /// The test a `when`, `again`, exhaustion, or guard edge makes.
    pub condition: Option<TopologyCondition>,
    /// Positions in the target's alternatives, or the loop's `again` list,
    /// that the condition belongs to.
    pub alternatives: Vec<usize>,
    /// Removing every back edge leaves the acyclic skeleton.
    pub back_edge: bool,
}

/// Why one node depends on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopologyEdgeKind {
    Again,
    CohortMember,
    Collection,
    Exhaustion,
    Gather,
    GuardedInput,
    Initial,
    Input,
    InputGuard,
    OptionalInput,
    Previous,
    PreviousVisitInput,
    Publish,
    Stdin,
    Template,
    When,
}

impl TopologyEdgeKind {
    /// The stable spelling of the kind.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::CohortMember => "cohort_member",
            Self::Collection => "collection",
            Self::Exhaustion => "exhaustion",
            Self::Gather => "gather",
            Self::GuardedInput => "guarded_input",
            Self::Initial => "initial",
            Self::Input => "input",
            Self::InputGuard => "input_guard",
            Self::OptionalInput => "optional_input",
            Self::Previous => "previous",
            Self::PreviousVisitInput => "previous_visit_input",
            Self::Publish => "publish",
            Self::Stdin => "stdin",
            Self::Template => "template",
            Self::When => "when",
        }
    }
}

/// One loop of the forest.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyLoop {
    pub entry: Name,
    pub parent: Option<Name>,
    /// How many sibling loops run before this one in the skeleton.
    pub order: usize,
    pub members: Vec<String>,
    /// Positions in the edge list.
    pub back_edges: Vec<usize>,
    pub budget_argument: Name,
    pub budget_maximum: u64,
    pub again: Vec<TopologyAlternative>,
    pub exits: Vec<TopologyExit>,
    pub continuation_only: Vec<String>,
    pub side_branches: Vec<String>,
}

/// A node outside a loop admitted on that loop's facts.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyExit {
    pub claimant: String,
    /// The position in the claimant's alternatives.
    pub alternative: usize,
    pub anchors: Vec<TopologyAnchor>,
    pub reaches_continuation: bool,
}

/// One frontier fact an exit is anchored on, and what it tests of it.
#[derive(Debug, Clone, PartialEq)]
pub struct TopologyAnchor {
    pub node: String,
    pub conditions: Vec<TopologyCondition>,
}

/// A concurrency group or a Gather.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyCohort {
    pub id: Name,
    pub kind: TopologyNodeKind,
    /// Static members; empty for a population.
    pub members: Vec<Name>,
    pub expansion: Option<Name>,
    pub template: Option<Name>,
    pub population_min: u64,
    pub population_max: u64,
    pub fail_fast: Option<TopologyFailFast>,
    pub outcomes: Vec<TopologyCohortOutcome>,
}

/// A group's stop rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyFailFast {
    pub stop_on: Vec<Name>,
    pub tolerate: TopologyThreshold,
}

/// A count or an authored percentage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopologyThreshold {
    Count(u64),
    Percent(String),
}

/// One count outcome, in its authored form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyCohortOutcome {
    pub label: Name,
    /// One of `at_least`, `fewer_than`, `all`, `any`, `vacuous`, `stopped`.
    pub form: &'static str,
    pub threshold: Option<TopologyThreshold>,
    /// The criterion's atoms: authored labels, and dispositions by their
    /// reserved spellings.
    pub of: Vec<Name>,
}

/// Every way one producer can settle, and what claims each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyProducer {
    pub producer: String,
    pub cases: Vec<TopologyCase>,
}

/// One declared outcome, plain resolution, failure disposition, or
/// exhaustion of a producer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyCase {
    pub case: TopologyCaseKind,
    /// The label, the disposition, or `exhausted`.
    pub name: String,
    pub claimants: Vec<TopologyClaim>,
    pub claimed: TopologyCoverage,
    /// How a result of this case ends when nothing claims it.
    pub ends: Option<TopologyLeaf>,
}

/// What kind of settlement a case is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopologyCaseKind {
    Outcome,
    Disposition,
    Exhaustion,
}

/// One potential claimant of a case (§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyClaim {
    pub claimant: String,
    pub by: TopologyClaimKind,
    /// The claimant's alternative, or its loop's `again` alternative.
    pub alternative: Option<usize>,
    pub covers: TopologyCoverage,
}

/// How a claimant takes up a fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopologyClaimKind {
    Admission,
    Cohort,
    Continuation,
    Exhaustion,
    Read,
}

/// How many of a case's results some claimant takes up in a reachable state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopologyCoverage {
    All,
    Some,
    None,
}

/// The terminal leaf an unclaimed fact becomes (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopologyLeaf {
    Success,
    Failure,
    Exhausted,
}

/// One §7.3 report about an accepted Ritual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyDiagnostic {
    pub code: TopologyReport,
    /// The authored key path, without positions in arrays.
    pub location: String,
    pub message: String,
    pub nodes: Vec<String>,
    /// Positions in the edge list.
    pub edges: Vec<usize>,
    /// The node an acknowledgement names: a Summon, group, Gather or
    /// expansion site, or the entry of an exhausted loop.
    pub subject: Name,
    /// What within it the report is about.
    pub qualifier: ReportQualifier,
    /// Whether `[ritual.acknowledge]` accepts it.
    pub acknowledged: bool,
}

/// Every report a topology can carry, by stable name: the authored
/// vocabulary `[ritual.acknowledge]` names them by.
pub use giwri_grammar::ReportKind as TopologyReport;

/// Worst-case work, checked against the documented limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyCeilings {
    pub activations: Vec<(Name, u64)>,
    pub total_activations: u64,
    pub activation_limit: u64,
    pub deepest_loop: usize,
    pub loop_depth_limit: usize,
    pub expansion_population_limit: u64,
}

/// What validation computed, as the topology is read from it.
pub(crate) struct Validation<'v> {
    pub(crate) ritual: &'v ConsumerRitual,
    pub(crate) graph: &'v ConsumerGraph,
    pub(crate) model: &'v AdmissionModel,
    pub(crate) findings: &'v Findings,
    pub(crate) alphabets: &'v ResultAlphabets,
    pub(crate) side_branches: &'v BTreeMap<Name, Name>,
    pub(crate) work: &'v ConsumerWorkCeiling,
}

impl Validation<'_> {
    /// The id of one model node.
    pub(crate) fn id(&self, node: usize) -> String {
        let described = &self.model.nodes[node];
        if described.kind == NodeKind::Exhaustion {
            format!("{}.exhaustion", described.name)
        } else {
            described.name.to_string()
        }
    }

    /// The ids of several model nodes, sorted.
    pub(crate) fn ids(&self, nodes: impl IntoIterator<Item = usize>) -> Vec<String> {
        let mut ids: Vec<String> = nodes.into_iter().map(|node| self.id(node)).collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// The entry name of a loop.
    pub(crate) fn entry(&self, item: usize) -> Name {
        self.model.nodes[self.model.loops[item].entry].name.clone()
    }
}

/// Read the topology off one accepted validation.
pub(crate) fn describe(validation: &Validation<'_>) -> ConsumerTopology {
    let alternatives = nodes::ordered_alternatives(validation);
    let edges = edges::edges(validation, &alternatives);
    let loops = loops::loops(validation, &alternatives, &edges);
    let nodes = nodes::nodes(validation, &alternatives, &loops);
    let producers = claims::producers(validation, &alternatives);
    let cohorts = cohorts::cohorts(validation);
    let diagnostics = diagnostics::diagnostics(validation, &producers, &edges);
    ConsumerTopology {
        ritual: validation.ritual.name.clone(),
        nodes,
        edges: edges.list,
        loops,
        cohorts,
        producers,
        diagnostics,
        ceilings: ceilings(validation),
    }
}

fn ceilings(validation: &Validation<'_>) -> TopologyCeilings {
    let work = validation.work;
    TopologyCeilings {
        activations: work
            .per_summon
            .iter()
            .map(|(name, count)| (name.clone(), *count))
            .collect(),
        total_activations: work.total,
        activation_limit: crate::MAX_CONSUMER_ACTIVATIONS,
        deepest_loop: validation
            .model
            .loops
            .iter()
            .map(|item| item.depth + 1)
            .max()
            .unwrap_or(0),
        loop_depth_limit: crate::MAX_CONSUMER_LOOP_DEPTH,
        expansion_population_limit: crate::MAX_EXPANSION_POPULATION,
    }
}
