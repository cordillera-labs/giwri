//! What a parsed Ritual means, and the identity of the documents that define it.
//!
//! The authored surface is not the semantics: `giwri-grammar` settles one
//! authored key at a time, and cross-construct meaning is this crate's.
//! [`ValidatedRitual::validate`] resolves every reference, derives the edge set,
//! enforces the declared-root and reachability rules, rejects chant circles, and
//! composes each Summon's declared path scopes; [`StaticPlan`] is what that graph
//! says can be done before anything runs.
//!
//! Meaning is also what a Ritual is recorded as. The normalized document record
//! digests the authored document verbatim, because that record *is* the
//! document's identity; the elaborated graph record digests what the parse
//! derived. Both are written through `giwri_domain`'s canonical encoder, and
//! both read their member names from `record_members` rather than from the
//! authored vocabulary, so an authored-key rename can never silently alter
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
mod cohort_validation;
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
mod elaborated_graph;
mod gate_validation;
mod graph;
mod graph_error;
mod record_members;
mod recurrence;
mod route_normalization;
mod runtime_identity;
mod static_plan;
mod undeliverable_fixpoint;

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
    settle_cohort,
};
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
    normalized_carry_declaration_record, normalized_carry_declarations_record,
    normalized_max_visits_record, normalized_typed_input_record, normalized_typed_inputs_record,
    normalized_typed_stdin_record,
};
pub use document_identity::{DocumentIdentity, IdentityError, ROUTED_NORMALIZATION_SCHEMA};
pub use document_normalization::{
    NormalizationError, NormalizationErrorKind, normalized_fault_overlay_record,
    normalized_ritual_record, normalized_run_metadata_record,
};
pub use elaborated_graph::{elaborated_graph_digest, elaborated_graph_record};
pub use gate_validation::{ConsumerGateError, validate_consumer_gate};
pub use graph::{
    DerivedEdge, EdgeBinding, EffectivePolicy, ProducerKind, RelationKind, StructuralRelation,
    ValidatedRitual, ValueSource,
};
pub use graph_error::{GraphError, GraphErrorKind};
pub use recurrence::{InferredCycle, RecurrenceError, infer_bounded_cycle};
pub use route_normalization::{
    RouteRuleIdentity, normalized_route_rule_identity, normalized_route_rules_record,
};
pub use runtime_identity::{
    EffectiveRuntime, consumer_effective_runtime, effective_runtime, runtime_definition_identity,
};
pub use static_plan::StaticPlan;
pub use undeliverable_fixpoint::{
    UndeliverableAnalysisInputs, UndeliverableCandidate, UndeliverableEdge,
    find_undeliverable_inputs,
};
