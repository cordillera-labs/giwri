//! The static topology document of one validated Ritual (plan §7.4).
//!
//! It is carried inside a [`crate::MachineEnvelope`] and has its own schema
//! number, [`STATIC_TOPOLOGY_SCHEMA`], which changes whenever its shape does.
//! Its producer encodes it canonically (RFC 8785), and orders every list
//! whose authored order means nothing, so equal Rituals give equal bytes.
//! Edges have no id: anything that names one gives its position in
//! [`StaticTopology::edges`].

use serde::{Deserialize, Serialize};

/// The schema number of [`StaticTopology`].
pub const STATIC_TOPOLOGY_SCHEMA: u32 = 1;

/// The control structure of one validated Ritual, as the validator computed
/// it. Every view renders from this rather than from the authored file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticTopology {
    pub topology_schema: u32,
    /// The definition digest that identifies this document: the
    /// `normalized-definition` content identity of the Ritual's `[ritual]`
    /// domain. Formatting, comments and the order of order-free lists do not
    /// move it, and every authored change does, so two definitions with one
    /// digest have one document. It is schema-scoped: a Ritual on another
    /// authored schema has another digest.
    pub normalized_definition: String,
    /// The authored-surface version the Ritual declares.
    pub giwri_schema: String,
    /// The Ritual's name.
    pub ritual: String,
    pub nodes: Vec<TopologyNode>,
    pub edges: Vec<TopologyEdge>,
    pub loops: Vec<TopologyLoop>,
    pub cohorts: Vec<TopologyCohort>,
    pub claimants: Vec<TopologyProducer>,
    pub diagnostics: Vec<TopologyDiagnostic>,
    pub ceilings: TopologyCeilings,
}

impl StaticTopology {
    /// Whether the cohort `id` is a Gather, which folds one expansion's whole
    /// population, rather than a group.
    #[must_use]
    pub fn is_gather(&self, id: &str) -> bool {
        self.cohorts
            .iter()
            .any(|cohort| cohort.id == id && cohort.kind == "gather")
    }
}

/// One Summon, group, Gather, expansion site, or loop exhaustion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyNode {
    /// The authored name, or `<entry>.exhaustion`.
    pub id: String,
    /// `summon`, `group`, `gather`, `expansion`, or `exhaustion`.
    pub kind: String,
    /// The loop entry an exhaustion belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The entry of the loop this node's Activations live in; null at root.
    pub scope: Option<String>,
    pub roles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcomes: Option<TopologyOutcomes>,
    pub alternatives: Vec<TopologyAlternative>,
}

/// Declared outcome labels, and every set one resolved result can carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyOutcomes {
    pub labels: Vec<String>,
    pub label_sets: Vec<Vec<String>>,
}

/// One normalized alternative of a `when` or an `again`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyAlternative {
    pub conditions: Vec<TopologyCondition>,
    pub frontier: Vec<String>,
    /// Present for an `again` alternative only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_point: Option<Vec<String>>,
}

/// One settled-fact test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCondition {
    pub producer: String,
    #[serde(flatten)]
    pub test: TopologyTest,
}

/// What a condition tests of its producer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "test", rename_all = "snake_case")]
pub enum TopologyTest {
    Outcome {
        any_of: Vec<String>,
    },
    Disposition {
        disposition: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<serde_json::Value>,
    },
    Value {
        path: String,
        comparison: serde_json::Value,
    },
    Exhausted,
}

/// One dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyEdge {
    pub source: String,
    pub target: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads: Option<String>,
    /// `reads` names the retained candidate of a failed slot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub evidence: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<TopologyCondition>,
    /// For a conditioned edge, the alternatives the condition belongs to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<usize>,
    pub back_edge: bool,
}

/// One loop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyLoop {
    pub entry: String,
    pub parent: Option<String>,
    pub order: usize,
    pub members: Vec<String>,
    pub back_edges: Vec<usize>,
    pub budget: TopologyBudget,
    pub again: Vec<TopologyAlternative>,
    pub exits: Vec<TopologyExit>,
    pub continuation_only: Vec<String>,
    pub side_branches: Vec<String>,
}

/// A loop's visit budget: its invocation argument and that argument's
/// declared maximum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyBudget {
    pub argument: String,
    pub maximum: u64,
}

/// A node outside a loop admitted on that loop's facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyExit {
    pub claimant: String,
    pub alternative: usize,
    pub anchors: Vec<TopologyAnchor>,
    pub reaches_continuation: bool,
}

/// One frontier fact an exit is anchored on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyAnchor {
    pub node: String,
    pub conditions: Vec<TopologyCondition>,
}

/// A group or Gather.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCohort {
    pub id: String,
    pub kind: String,
    pub members: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expansion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    pub population: TopologyPopulation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fail_fast: Option<TopologyFailFast>,
    pub outcomes: Vec<TopologyCohortOutcome>,
}

/// The feasible range of a cohort's membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyPopulation {
    pub min: u64,
    pub max: u64,
}

/// A group's stop rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyFailFast {
    pub stop_on: Vec<String>,
    pub tolerate: TopologyThreshold,
}

/// A count, or an authored percentage of full membership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopologyThreshold {
    Count(u64),
    Percent(String),
}

/// One count outcome in its authored form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCohortOutcome {
    pub label: String,
    pub form: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<TopologyThreshold>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub of: Vec<String>,
}

/// Every way one producer can settle, and its potential claimants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyProducer {
    pub producer: String,
    pub cases: Vec<TopologyCase>,
}

/// One declared outcome, plain resolution, failure, or exhaustion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCase {
    /// `outcome`, `disposition`, or `exhaustion`.
    pub case: String,
    pub name: String,
    pub claimants: Vec<TopologyClaim>,
    /// `all`, `some`, or `none` of this case's results.
    pub claimed: String,
    /// The leaf an unclaimed result becomes: `success`, `failure`, or
    /// `exhausted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
}

/// One potential claimant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyClaim {
    pub claimant: String,
    /// `admission`, `continuation`, `exhaustion`, `read`, or `cohort`.
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<usize>,
    pub covers: String,
}

/// One report about an accepted Ritual.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyDiagnostic {
    pub code: String,
    pub location: String,
    pub message: String,
    pub nodes: Vec<String>,
    /// Positions in [`StaticTopology::edges`].
    pub edges: Vec<usize>,
    /// Whether the Ritual's `[ritual.acknowledge]` accepts it; absent when
    /// it does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub acknowledged: bool,
}

/// Worst-case work against the documented limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCeilings {
    pub activations: TopologyActivations,
    pub loop_depth: TopologyLimit,
    pub expansion_population: TopologyLimit,
}

/// Each Summon's worst-case Activation count, and their total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyActivations {
    pub nodes: Vec<TopologyCount>,
    pub total: u64,
    pub limit: u64,
}

/// One node's count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyCount {
    pub id: String,
    pub count: u64,
}

/// A measured value against its limit; `deepest` is absent when the limit
/// is applied to each member rather than measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deepest: Option<u64>,
    pub limit: u64,
}
