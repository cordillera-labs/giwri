//! The runtime overlay document of one recorded `GraphInstance` (plan §7.4).
//!
//! It is carried inside a [`crate::MachineEnvelope`] and has its own schema
//! number, [`RUNTIME_OVERLAY_SCHEMA`]. It is a projection of the verified
//! records of the instance's selected lineages, computed by the same code
//! that `report` and `why activation` use, so it is never a second source of
//! truth. It names the definition it was computed under by the
//! `DefinitionText` digest the instance recorded, so a renderer reads the
//! static document from that digest (`giwri graph <digest>`), never from a
//! file that may since have changed. Each lineage is one [`OverlayBranch`],
//! tagged by its leaf continuation. Within a branch every list is sorted by visit path and node
//! name, never by record identity, so an overlay whose identities are
//! replaced by stable placeholders does not depend on completion order.
//!
//! The leaf, claimant and admission shapes are also `report`'s and
//! `why activation`'s payload members: they are defined once, here, and a
//! change to them changes this schema number.

use serde::{Deserialize, Serialize};

/// The schema number of [`RuntimeOverlay`].
pub const RUNTIME_OVERLAY_SCHEMA: u32 = 2;

/// One `GraphInstance` at one verified registry snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeOverlay {
    pub overlay_schema: u32,
    /// The `GraphInstance` record.
    pub graph_instance: String,
    /// The `JsonValue` content identity of the sorted list of every record
    /// identity the overlay was computed from: the union of its branches'
    /// selected records. A view compares it to say whether it is stale.
    pub snapshot: String,
    /// The instance's `DefinitionText` digest: the exact Ritual text it
    /// ran, held in the content store. Its static document, which every
    /// node id below names, is `giwri graph <definition_text>`.
    pub definition_text: String,
    /// The definition digest of that text, which identifies its static
    /// document: a renderer holding a static document with this
    /// `normalized_definition` holds the right one, whatever its text.
    pub normalized_definition: String,
    /// The `RitualRevision` the run is associated with (`ritual record`,
    /// then `awaken` matching or naming it); absent for an unlinked run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ritual_revision: Option<String>,
    /// One entry per selected leaf continuation, ordered by its identity
    /// as `report` orders them.
    pub branches: Vec<OverlayBranch>,
}

/// One selected lineage of the instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayBranch {
    /// The lineage's leaf `ExecutionContinuation`.
    pub leaf_continuation: String,
    /// Whether no claimant is active, admissible or waiting: the scheduler
    /// has no more work in this lineage. What the end means is told by the
    /// leaves, which are complete only then; a held claimant still awaits
    /// reconciliation.
    pub quiescent: bool,
    /// Every `LoopVisit` of the lineage, by visit path.
    pub visits: Vec<OverlayVisit>,
    /// Every claimant not yet settled, with its live class (plan §6).
    pub claimants: Vec<OverlayClaimant>,
    /// Every admitted Activation, by visit path and node.
    pub activations: Vec<OverlayActivation>,
    /// Every recorded expansion: a site with its membership, or why it has
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expansions: Vec<OverlayExpansion>,
    /// Every recorded cohort result: a group occurrence's `GroupResult`, or
    /// a Gather's `GatherResolution`.
    pub cohorts: Vec<OverlayCohort>,
    /// Every `GroupStop` of the lineage.
    pub stops: Vec<OverlayStop>,
    /// Every terminal leaf established so far (plan §6), by visit path and
    /// node: all of them once quiescent, and before that only those no
    /// continuation can change.
    pub leaves: Vec<OverlayLeaf>,
    /// Before quiescence, every other settled fact nothing has claimed yet,
    /// by visit path and node; empty once quiescent.
    pub unclaimed: Vec<OverlayUnclaimed>,
    /// What went wrong in the branch's final state, whether or not the
    /// Ritual handled it; absent when nothing did.
    #[serde(default, skip_serializing_if = "OverlayWentWrong::is_empty")]
    pub went_wrong: OverlayWentWrong,
    /// How many of its steps reused an earlier result; absent when none did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reused: Option<OverlayReused>,
}

/// How much of a branch was answered from earlier results.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayReused {
    /// Its Activations whose result was substituted, with no process.
    pub steps: usize,
    /// All of its settled Activations: each loop visit's and each expansion
    /// member's is one.
    pub of: usize,
}

/// What went wrong in a branch's final state: every step that ended other
/// than `resolved` and every loop that ended exhausted, in the last visit of
/// each loop around it, and every unsuccessful leaf wherever it is. A failure
/// that a later visit followed was repaired or superseded, and a member that a
/// fail-fast stop cancelled is told by its group's result; neither is here.
/// An outcome's authored name never puts a step here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayWentWrong {
    /// By visit path, then node, disposition and exit code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<OverlayFailedStep>,
    /// By visit path.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loops: Vec<OverlaySpentLoop>,
}

impl OverlayWentWrong {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.loops.is_empty()
    }
}

/// A Summon, or an expansion site, that did not resolve; the members of one
/// expansion that ended alike share one entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayFailedStep {
    /// The Summon or site, a node id of the static document.
    pub node: String,
    /// Its visit path, empty at the root.
    pub scope: String,
    pub disposition: String,
    /// The exit code of the attempt that settled it, when that one exited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// The mapped keys of the members that ended so, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// How many members of the expansion were admitted, when its Summon is a
    /// template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub population: Option<usize>,
}

/// A loop that wanted another visit after its last permitted one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlaySpentLoop {
    /// The loop's entry, a node id of the static document.
    pub entry: String,
    /// The path of its final visit.
    pub scope: String,
    /// Its visit budget, all of which it used.
    pub budget: u32,
}

/// One loop visit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayVisit {
    /// Its visit path (`prep#2/plan#1`).
    pub path: String,
    /// The `LoopVisit` record.
    pub visit: String,
    /// The loop's entry, a node id of the static document.
    pub entry: String,
    pub ordinal: u32,
    /// The enclosing visit's path; absent at the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The loop's visit budget in this run.
    pub budget: u32,
    /// What the facts establish about the visit, each true for good once
    /// true, in this order: `continued` (the loop's next visit in the same
    /// parent is recorded), `exhausted` (an `Exhaustion` names it), and
    /// `exited` (something outside the loop was admitted on a fact inside
    /// it). A visit knows nothing of its consumers, so none of these says
    /// whether it is still running or has ended; the branch's quiescence
    /// and leaves say that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<String>,
    /// The Summons and expansions outside the loop admitted on the visit's facts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exited_by: Vec<String>,
    /// The `Exhaustion` that names the visit, its loop's final one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exhaustion: Option<String>,
}

/// One admitted Activation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayActivation {
    /// The `Activation` record.
    pub activation: String,
    /// Its Summon, a node id of the static document.
    pub node: String,
    /// Its visit path, empty at the root.
    pub scope: String,
    /// The expansion member it runs, when its Summon is a template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<OverlayMember>,
    /// `active`, `held`, or `settled`.
    pub state: String,
    /// Its settled result, once settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<OverlayResult>,
    /// Its attempts, present when it had more than one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<OverlayAttempts>,
    /// The `ActivationResolution` its result was substituted from, when it
    /// reused an earlier one and so ran nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reused_from: Option<String>,
    /// One line per cache binding an attempt did not publish, as `invoke`
    /// words it; an attempt a later one followed is numbered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caches: Vec<String>,
    /// Its recorded admission, as `why activation` renders it.
    pub admission: OverlayAdmission,
    /// The input positions validation lists as timing-dependent (plan
    /// §4.1, §4.8): a fail-fast stop can decide whether they are present.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timing_dependent: Vec<usize>,
}

impl OverlayActivation {
    /// The Activation's Summon, with the mapped key of the member it runs
    /// when that is a template: `review["parser"]`.
    #[must_use]
    pub fn name(&self) -> String {
        match &self.member {
            Some(member) => mapped_name(&self.node, &member.key),
            None => self.node.clone(),
        }
    }
}

/// One member of a mapped expansion, spelled `node["key"]` with the key
/// quoted and escaped, so a key holding a quote, a line break or a terminal
/// control stays one readable name.
#[must_use]
pub fn mapped_name(node: &str, key: &str) -> String {
    format!("{node}[{key:?}]")
}

/// Which member of which expansion an Activation runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayMember {
    /// The `ExpansionInstance` record.
    pub expansion: String,
    /// The `MappedOccurrence` record.
    pub occurrence: String,
    /// Its mapped key, unique in its expansion.
    pub key: String,
}

/// One recorded expansion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayExpansion {
    /// The `ExpansionInstance` record.
    pub expansion: String,
    /// The expansion site, a node id of the static document.
    pub site: String,
    /// Its visit path, empty at the root.
    pub scope: String,
    /// The Activation whose resolution holds the collection.
    pub producer: OverlayFact,
    /// `resolved`, or `contract_failed` for a collection that has no
    /// membership.
    pub disposition: String,
    /// Why it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Every member's mapped key, in the collection's order, admitted yet or
    /// not.
    pub members: Vec<String>,
}

/// The attempts of an Activation that had more than one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayAttempts {
    /// How many Wakings are recorded, a replay after an ambiguous one
    /// included.
    pub made: u32,
    /// How many its Summon's `retry` permits; absent without a policy, where
    /// only an ambiguous Waking is followed by another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permitted: Option<u32>,
}

/// A settled Activation's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayResult {
    /// The record that settled it: its `ActivationResolution`,
    /// `TerminalDisposition`, or boundary `Capture`.
    pub fate: String,
    pub disposition: String,
    /// Its outcome set; absent when it has no outcome contract or failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcomes: Option<Vec<String>>,
    /// The exit code of the attempt that settled it, when that one exited;
    /// absent for a result no attempt of its own produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// One cohort's result: a group occurrence's, or a Gather's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayCohort {
    /// The `GroupResult` or `GatherResolution` record.
    pub result: String,
    /// The group or Gather, a node id of the static document.
    pub group: String,
    /// Its visit path, empty at the root.
    pub scope: String,
    /// Its order-free outcome set.
    pub outcomes: Vec<String>,
    /// Its members' Activations, each also listed among the activations
    /// with its own final result.
    pub members: Vec<String>,
    /// The `GroupStop` it names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
}

/// One fail-fast stop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayStop {
    /// The `GroupStop` record.
    pub stop: String,
    pub group: String,
    /// Its occurrence's visit path, empty at the root.
    pub scope: String,
    /// The occurrence's common anchors.
    pub anchors: Vec<String>,
}

/// One terminal leaf of a consumer-declared branch: a settled fact nothing
/// claims, where that absence is final.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlayLeaf {
    /// The fact's record identity: an `Activation`, `Exhaustion`,
    /// `GroupResult`, `ExpansionInstance` or `GatherResolution`.
    pub fact: String,
    /// The Summon, group, or exhausted loop's entry it is a fact of.
    pub node: String,
    /// Its visit path (`review#2/plan#1`), empty at the root.
    pub scope: String,
    /// `success`, `failure`, `exhausted` or `blocked`.
    pub class: String,
    /// For `blocked`, the claimant that required it and became impossible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stranded_by: Option<String>,
    /// For `failure`, each required input of a never-admitted consumer it
    /// left without a value, as `consumer:producer.slot`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsatisfied: Vec<String>,
}

/// A settled fact of a branch that is not quiescent which nothing has
/// claimed so far. It is not a leaf: a waiting claimant may still claim
/// it, and whether it would be stranded depends on facts not yet settled.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlayUnclaimed {
    /// The fact's record identity.
    pub fact: String,
    /// The Summon, group, or exhausted loop's entry it is a fact of.
    pub node: String,
    /// Its visit path, empty at the root.
    pub scope: String,
}

/// One potential claimant of a consumer-declared branch.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlayClaimant {
    pub summon: String,
    /// `when`, `first_visit` or `again`.
    pub kind: String,
    /// The visit path it would be admitted in, empty at the root.
    pub scope: String,
    /// `active`, `admissible`, `waiting`, `held` or `closed`.
    pub class: String,
    /// Its admitted Activation, when active or held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<String>,
    /// Each alternative's first miss, for a waiting or closed claimant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub misses: Vec<OverlayMiss>,
}

/// Why one alternative of a claimant does not admit it: the scheduler's
/// own first failing check.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OverlayMiss {
    /// The alternative's position among the claimant's alternatives.
    pub alternative: usize,
    /// `unselected`, `no_occurrence`, `condition_false`,
    /// `not_continuing`, `visit_budget`, `state_unavailable` or
    /// `input_unavailable`.
    pub kind: String,
    /// The settled fact a false condition was evaluated on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<String>,
    /// The engine's statement of the miss.
    pub statement: String,
}

/// One consumer-declared Activation's recorded admission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayAdmission {
    /// The `AdmissionDecision` record.
    pub decision: String,
    /// `when`, `first_visit` or `again`.
    pub kind: String,
    /// The Activation's visit path (`review#2/plan#1`), empty at the root.
    pub scope: String,
    /// The `LoopVisit` records of that path, outermost first; a loop entry's
    /// last is the visit it opened.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visits: Vec<String>,
    /// The alternative that held, one rendered condition each; empty for an
    /// alternative with no condition (an entry, or an implicit inputs one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternative: Vec<String>,
    /// The settled facts it was admitted on.
    pub anchors: Vec<OverlayFact>,
    /// The fact each condition was evaluated on, in condition order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<OverlayEvidence>,
    /// Every input position as admission pinned it: the authored inputs,
    /// then stdin, then a loop entry's state selections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<OverlayInput>,
    /// The group occurrence this Activation is a member of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<OverlayMembership>,
}

/// A fact named by an admission, with what it is a fact of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayFact {
    pub fact: String,
    /// The Summon, group or exhausted loop entry it is a fact of.
    pub of: String,
}

/// The settled fact one condition read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayEvidence {
    pub fact: OverlayFact,
    /// The fate that settled an Activation fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fate: Option<String>,
    /// The `WakingResult` a detail or attempt test read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waking_result: Option<String>,
}

/// One pinned input position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayInput {
    pub position: usize,
    /// `value`, `absent`, `given`, `visit_number` or `visit_limit`.
    pub kind: String,
    /// The producer fact a `value` reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<OverlayFact>,
    /// How a `value` was reached: `same_visit`, `previous_visit`,
    /// `enclosing_scope` or `exited_loop`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// The classifier occurrence that decided a guarded position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guard: Option<OverlayGuard>,
    /// A `visit_number`'s ordinal, or a `visit_limit`'s budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// The `LoopVisit` a `visit_number` names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visit: Option<String>,
}

/// A guard proof as recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayGuard {
    pub classifier: String,
    pub classification: String,
    pub label: String,
    pub selected: bool,
}

/// A member's group occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayMembership {
    pub group: String,
    /// The occurrence's `GroupResult`, once every member settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Its order-free outcome set; empty is a resolved occurrence no
    /// outcome holds on.
    #[serde(default)]
    pub outcomes: Vec<String>,
    /// The `GroupStop` the occurrence's result names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    /// This member's recorded claims (`launch`, `cancel`, `stop`,
    /// `settlement`), in record order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<String>,
}
