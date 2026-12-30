//! What a parsed Ritual means, and the identity of the documents that define it.
//!
//! The authored surface is not the semantics: `giwri-grammar` settles one
//! authored key at a time, and cross-construct meaning is this crate's.
//! [`ValidatedConsumerRitual::validate`] resolves every reference, computes the
//! dependency graph and its acyclic skeleton, the loop forest, the cohorts and
//! the reachable-state analysis, and composes each Summon's declared path
//! scopes; [`ConsumerTopology`] is the static topology document every view
//! renders from.
//!
//! Meaning is also what a Ritual is recorded as. The normalized document record
//! digests the authored document verbatim, because that record *is* the
//! document's identity. It is written through `giwri_domain`'s canonical
//! encoder, and reads its member names from `record_members` rather than from
//! the authored vocabulary, so an authored-key rename can never silently alter
//! recorded bytes.

#[cfg(test)]
extern crate self as giwri_ritual;

#[cfg(test)]
mod admission_conformance;
mod admission_dnf;
mod admission_frontier;
mod admission_guardrails;
mod admission_loops;
mod admission_model;
mod admission_reachability;
mod admission_results;
mod admission_scopes;
mod authoring;
mod cohort_validation;
mod composition;
mod condition_normalization;
mod consumer_budget;
mod consumer_cohort;
mod consumer_cohort_model;
mod consumer_contracts;
mod consumer_dependencies;
mod consumer_exact_reuse;
mod consumer_execution_plan;
mod consumer_graph;
mod consumer_group_admission;
mod consumer_input_validation;
mod consumer_loop_validation;
mod consumer_normalization;
mod consumer_predicate_validation;
mod consumer_refusal;
mod consumer_refusal_sources;
mod consumer_ritual_validation;
mod consumer_scopes;
mod consumer_state;
mod consumer_topology;
mod declaration_normalization;
mod document_identity;
mod document_normalization;
mod gate_validation;
mod graph_error;
mod input_binding;
mod record_members;
mod runtime_identity;
mod undeliverable_fixpoint;
mod view_scopes;

pub use admission_dnf::{
    AdmissionCondition, AdmissionPredicate, AlternativeLimitExceeded, normalize_admission,
    normalize_authored_admission,
};
pub use admission_frontier::{AdmissionSkeleton, AgainFrontiers, SkeletonError};
pub use admission_loops::{
    AdmissionLoop, LoopDeclaration, LoopForestError, compute_loop_forest,
    compute_loop_forest_from_skeletons,
};
pub use admission_model::MAX_ADMISSION_ALTERNATIVES;
pub use admission_reachability::{MAX_SCOPE_STATES, MAX_SCOPE_TRANSITIONS};
pub use admission_results::{
    MAX_RESULT_CLASSES, NodeResult, ResultAlphabetError, ResultAlphabets, derive_cohort_alphabets,
    derive_result_alphabets, result_tests,
};
pub use cohort_validation::{
    CohortAnalysis, CohortGap, MemberResult, analyze_cohort_outcomes, fail_fast_fires,
    matches_stop_on, settle_cohort,
};
pub use composition::{
    Component, Composition, CompositionCode, CompositionError, CompositionMode, CompositionRefusal,
};
pub use condition_normalization::exact_comparison_record;
pub use consumer_budget::{
    ConsumerWorkCeiling, ConsumerWorkError, LoopBudgetError, MAX_CONSUMER_ACTIVATIONS,
    MAX_CONSUMER_LOOP_DEPTH, analyze_work_ceiling, validate_loop_budgets,
};
pub use consumer_cohort::{
    ConsumerCohortError, MAX_EXPANSION_POPULATION, analyze_dynamic_cohort, analyze_static_cohort,
};
pub use consumer_cohort_model::{
    ConsumerCohortMembers, ConsumerCohortModel, ConsumerCohortModelError, compile_consumer_cohorts,
};
pub use consumer_dependencies::{
    ConsumerDependency, ConsumerDependencySource, ConsumerDependencyUse, consumer_dependencies,
    summon_dependencies,
};
pub use consumer_exact_reuse::{ExactReuseError, validate_exact_reuse};
pub use consumer_execution_plan::{
    ConsumerExecutionPlan, PlanAlternative, PlanAtom, PlanCohort, PlanInput, PlanLoop, PlanNode,
    PlanNodeKind, PlanSource, PlanState, PlanTest,
};
pub use consumer_graph::{
    ConsumerGraph, ConsumerGraphError, ConsumerGraphNode, ConsumerGraphSite, ConsumerLoopAnalysis,
};
pub use consumer_group_admission::{
    ConsumerAdmissionAlternative, ConsumerAdmissions, GroupAdmissionError,
    compile_consumer_admissions, validate_group_admissions,
};
pub use consumer_input_validation::{ConsumerInputError, validate_consumer_inputs};
pub use consumer_loop_validation::{ConsumerLoopValidationError, validate_consumer_loops};
pub use consumer_normalization::normalized_consumer_ritual_record;
pub use consumer_predicate_validation::{ConsumerPredicateError, validate_consumer_predicates};
pub use consumer_refusal::{ConsumerRefusal, ConsumerRefusalCode};
pub use consumer_ritual_validation::ValidatedConsumerRitual;
pub use consumer_scopes::{
    FactSettlement, NonMemberScopeError, compute_non_member_scope,
    is_once_fact_on_continuing_visits, lift_fact_scope,
};
pub use consumer_state::{StateContractError, StateSourceSide, validate_state_contracts};
pub use consumer_topology::{
    ConsumerTopology, TopologyAlternative, TopologyAnchor, TopologyCase, TopologyCaseKind,
    TopologyCeilings, TopologyClaim, TopologyClaimKind, TopologyCohort, TopologyCohortOutcome,
    TopologyCondition, TopologyCoverage, TopologyDiagnostic, TopologyEdge, TopologyEdgeKind,
    TopologyExit, TopologyFailFast, TopologyLeaf, TopologyLoop, TopologyNode, TopologyNodeKind,
    TopologyOutcomes, TopologyProducer, TopologyReport, TopologyRole, TopologyTest,
    TopologyThreshold, condition_record,
};
pub use declaration_normalization::{
    normalized_argument_definition_record, normalized_argument_definitions_record,
    normalized_max_visits_record,
};
pub use document_identity::{DocumentIdentity, IdentityError, NORMALIZATION_SCHEMA};
pub use document_normalization::{
    NormalizationError, NormalizationErrorKind, normalized_fault_overlay_record,
    normalized_run_metadata_record,
};
pub use gate_validation::{ConsumerGateError, validate_consumer_gate};
pub use graph_error::{GraphError, GraphErrorKind};
pub use input_binding::{EdgeBinding, ValueSource};
pub use runtime_identity::{EffectiveRuntime, effective_runtime, runtime_definition_identity};
pub use undeliverable_fixpoint::{
    UndeliverableAnalysisInputs, UndeliverableCandidate, UndeliverableEdge,
    find_undeliverable_inputs,
};
