//! Consumer-admission conformance, written against this crate's public API.
//!
//! In-crate so the library coverage gate measures it.

mod bounded_causal_walk;
mod consumer_outcome_set_classification;
mod consumer_terminal_detail;
mod exit_gate_classification;
mod loop_visit_parent_key;
