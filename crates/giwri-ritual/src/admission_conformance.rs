//! Consumer-admission conformance, written against this crate's public API.
//!
//! In-crate so the library coverage gate measures it.

mod admission_dnf;
mod admission_dnf_zero_limit;
mod admission_frontier;
mod admission_loops;
mod admission_self_cycle;
mod cohort_validation;
mod consumer_admissions;
mod consumer_budget_validation;
mod consumer_cohort_assembly;
mod consumer_conditional_graph;
mod consumer_dependencies;
mod consumer_disposition_projection;
mod consumer_exact_reuse;
mod consumer_exact_reuse_admission_fixture;
mod consumer_exit_outcome_exclusivity_fixture;
mod consumer_expansion_validation;
mod consumer_gate_validation;
mod consumer_graph;
mod consumer_group_admission;
mod consumer_input_contracts;
mod consumer_loop_validation;
mod consumer_predicate_validation;
mod consumer_result_alphabet;
mod consumer_scope_facts;
mod consumer_single_exit_loop_reachability;
mod consumer_state_contracts;
mod consumer_unclaimed_exit_fixture;
mod consumer_undeliverable_extraction;
mod consumer_undeliverable_fixpoint;
mod consumer_undeliverable_input;
mod consumer_work_ceiling;
mod exit_gate_validation;
mod reference_model;
mod refused_rituals;
mod validated_fixtures;
