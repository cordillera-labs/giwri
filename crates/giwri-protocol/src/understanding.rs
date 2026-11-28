//! The execution-understanding answers about one recorded `GraphInstance`
//! (`agent-plans/2026-11-28-execution-understanding-commands.md`): why a
//! Summon was or was not admitted in each scope, where an Activation's
//! inputs came from, which consumers used a fact, and why a loop exhausted
//! or a group resolved or stopped.
//!
//! Each is carried inside a [`crate::MachineEnvelope`] and has its own
//! schema number. Each is a filtered view of the runtime overlay
//! ([`crate::RuntimeOverlay`]) of the same instance, computed by the same
//! code, so it reuses the overlay's shapes for what it shows: an admitted
//! Activation is an [`OverlayActivation`] with its recorded admission, a
//! claimant not admitted an [`OverlayClaimant`]'s class and misses, a leaf
//! an [`OverlayLeaf`]. Every record is named by its typed identity
//! (`<kind>:<uuid>`), which the question about its family accepts back.
//!
//! Forward use is computed only from what consumers recorded (the pull
//! model: a fact never names its consumers), so on a branch that is not
//! quiescent it is a statement about the uses so far, and says so.

use crate::{
    OverlayActivation, OverlayAdmission, OverlayClaimant, OverlayCohort, OverlayFact, OverlayLeaf,
    OverlayMiss, OverlayResult, OverlayStop, OverlayVisit, TopologyThreshold,
};
use serde::{Deserialize, Serialize};

/// The schema number of [`SummonExplanation`].
pub const SUMMON_EXPLANATION_SCHEMA: u32 = 1;
/// The schema number of [`ActivationTrace`].
pub const ACTIVATION_TRACE_SCHEMA: u32 = 1;
/// The schema number of [`FactUse`].
pub const FACT_USE_SCHEMA: u32 = 1;
/// The schema number of [`ExhaustionExplanation`].
pub const EXHAUSTION_EXPLANATION_SCHEMA: u32 = 1;
/// The schema number of [`GroupResultExplanation`].
pub const GROUP_RESULT_EXPLANATION_SCHEMA: u32 = 1;
/// The schema number of [`GroupStopExplanation`].
pub const GROUP_STOP_EXPLANATION_SCHEMA: u32 = 1;

/// `why summon`: every scope of each selected branch one Summon was, or
/// could be, claimed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonExplanation {
    pub summon_schema: u32,
    pub graph_instance: String,
    /// The Summon, a node id of the instance's static document.
    pub summon: String,
    /// One per selected leaf continuation, as the overlay orders them.
    pub branches: Vec<SummonBranch>,
}

/// One Summon in one selected branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonBranch {
    pub leaf_continuation: String,
    pub quiescent: bool,
    /// Each scope it was admitted in or is a claimant in, by visit path.
    pub scopes: Vec<SummonScope>,
    /// Why it has no scope at all in this branch: the static reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never_reachable: Option<String>,
}

/// One scope of a Summon: an admission, or a claimant not admitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonScope {
    /// The visit path, empty at the root.
    pub scope: String,
    /// `when`, `first_visit` or `again`.
    pub kind: String,
    pub admitted: bool,
    /// `settled`, `active` or `held` when admitted; otherwise the
    /// claimant's live class: `admissible`, `waiting` or `closed`.
    pub class: String,
    /// The admitted Activation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<String>,
    /// Its recorded admission, as `why activation` renders it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admission: Option<OverlayAdmission>,
    /// Its settled result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<OverlayResult>,
    /// For a claimant not admitted, each alternative's first miss: the
    /// frontier's own, exactly as `report` lists it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub misses: Vec<OverlayMiss>,
}

/// `why activation --trace`: the pins of one Activation, followed back
/// through each pinned fact's producer to the values fixed before any
/// producer ran. Every Activation reached is one node, however many
/// positions pinned it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivationTrace {
    pub trace_schema: u32,
    pub graph_instance: String,
    /// The selected branch the trace was read in: the first, by leaf
    /// continuation, that holds the Activation.
    pub leaf_continuation: String,
    pub activation: String,
    /// The instance's admission `Capture`, which `project.capture` reads.
    pub admission_capture: String,
    /// Every fact reached, the traced Activation first, then in the order
    /// the walk first reaches them.
    pub nodes: Vec<TraceNode>,
}

/// One fact of a trace: an Activation and its pinned positions, or a
/// group's result (read as `<group>.disposition`) and the members it
/// counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceNode {
    /// The `Activation`, or `GroupResult`.
    pub fact: String,
    /// Its Summon, or group.
    pub summon: String,
    pub scope: String,
    /// The `ExecutionContinuation` that admitted it.
    pub continuation: String,
    /// `capture` or `publish` for a boundary Summon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary: Option<String>,
    pub steps: Vec<TraceStep>,
}

/// One pinned position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceStep {
    pub position: usize,
    /// What the position reads, as authored (`seed.value`,
    /// `review.state.plan`, `invocation.label`).
    pub source: String,
    /// For a loop state, which of its sources this visit selected:
    /// `initial` or `previous`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The recorded resolution kind of a value (`same_visit`,
    /// `previous_visit`, `enclosing_scope`, `exited_loop`), the pin's kind
    /// (`given`, `absent`, `visit_number`, `visit_limit`), or `member` for a
    /// group result's counted member.
    pub resolution: String,
    /// The producing fact a value reads, or a counted member.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<String>,
    /// Where a position with no producer fact comes from: `invocation`,
    /// `capture`, `state_seed`, `visit_counter`, `absent` or `given`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// A `state_seed`'s authored `initial` source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<String>,
}

/// `why fact`: every recorded use of one fact by a consumer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactUse {
    pub fact_schema: u32,
    pub graph_instance: String,
    pub fact: String,
    /// The Summon, group or exhausted loop entry it is a fact of.
    pub of: String,
    pub scope: String,
    /// The slot a `<activation>.<slot>` question restricts the uses to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// Each selected branch that holds the fact.
    pub branches: Vec<FactUseBranch>,
}

/// The uses of one fact in one selected branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactUseBranch {
    pub leaf_continuation: String,
    /// When false, `uses` are the uses so far: a claimant may still claim
    /// the fact.
    pub quiescent: bool,
    pub uses: Vec<FactUser>,
    /// Before quiescence, the admissible or waiting claimants whose
    /// declaration could still claim the fact.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live_claimants: Vec<OverlayClaimant>,
    /// The leaf the fact is, as `report` classifies it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<OverlayLeaf>,
    /// Before quiescence, whether nothing has claimed it so far.
    pub unclaimed: bool,
}

/// One consumer's recorded use of a fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactUser {
    /// The consumer's record: an `Activation`, `GroupResult` or
    /// `Exhaustion`.
    pub consumer: String,
    /// What the consumer is a fact of.
    pub of: String,
    pub scope: String,
    /// `anchor`, `evidence`, `input`, `guard` or `member`.
    pub by: String,
    /// The input position, or the evidence's condition position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<usize>,
    /// What an input or guard position reads, as authored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// `why exhaustion`: one loop's exhausted final visit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExhaustionExplanation {
    pub exhaustion_schema: u32,
    pub graph_instance: String,
    pub exhaustion: String,
    /// The loop's entry.
    pub entry: String,
    pub branches: Vec<ExhaustionBranch>,
}

/// One exhaustion in one selected branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExhaustionBranch {
    pub leaf_continuation: String,
    pub quiescent: bool,
    /// The visit at the budget.
    pub visit: OverlayVisit,
    /// The facts the `again` decision was evaluated on when it held at the
    /// budget: the exhaustion's recorded anchors.
    pub decision_point: Vec<OverlayFact>,
    /// The entry's visit past the budget, which the budget refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<OverlayClaimant>,
    pub claimed_by: Vec<FactUser>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<OverlayLeaf>,
    pub unclaimed: bool,
}

/// `why group-result`: one group occurrence's recorded result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupResultExplanation {
    pub group_result_schema: u32,
    pub graph_instance: String,
    pub group_result: String,
    pub group: String,
    pub branches: Vec<GroupResultBranch>,
}

/// One group result in one selected branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupResultBranch {
    pub leaf_continuation: String,
    pub quiescent: bool,
    pub cohort: OverlayCohort,
    /// Each member's final record, in the result's member order.
    pub members: Vec<OverlayActivation>,
    /// Each declared outcome, and whether the recorded set holds it.
    pub outcomes: Vec<CohortCriterion>,
    pub claimed_by: Vec<FactUser>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaf: Option<OverlayLeaf>,
    pub unclaimed: bool,
}

/// One declared cohort outcome in its authored form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortCriterion {
    pub label: String,
    /// `all`, `any`, `at-least`, `fewer-than`, `vacuous` or `stopped`.
    pub form: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<TopologyThreshold>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub of: Vec<String>,
    /// Whether the recorded outcome set holds it.
    pub held: bool,
}

/// `why group-stop`: one fail-fast stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupStopExplanation {
    pub group_stop_schema: u32,
    pub graph_instance: String,
    pub group_stop: String,
    pub group: String,
    pub branches: Vec<GroupStopBranch>,
}

/// One stop in one selected branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupStopBranch {
    pub leaf_continuation: String,
    pub quiescent: bool,
    pub stop: OverlayStop,
    /// The settled members whose result matches `stop-on`.
    pub stopping: Vec<OverlayActivation>,
    /// The members closed `cancelled`.
    pub cancelled: Vec<OverlayActivation>,
    /// The members not settled yet: `active`, or `held`.
    pub unsettled: Vec<OverlayActivation>,
    /// The other settled members.
    pub settled: Vec<OverlayActivation>,
    /// The occurrence's `GroupResult`, once every member settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<OverlayCohort>,
}
