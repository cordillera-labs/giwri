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
mod generated_rituals;
mod reference_model;
mod refused_rituals;
mod validated_fixtures;

use std::sync::Mutex;

/// Runs `check` on every case across four threads, and returns what it says of
/// each, in no particular order. Cases differ by orders of magnitude in cost,
/// so each thread takes the next one. A check that panics fails the test.
fn across_threads<C, T: Send>(
    cases: impl Iterator<Item = C> + Send,
    check: impl Fn(C) -> T + Sync,
) -> Vec<T> {
    let cases = Mutex::new(cases);
    let next = || cases.lock().unwrap().next();
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| std::iter::from_fn(next).map(&check).collect::<Vec<_>>()))
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    })
}

#[test]
fn every_case_is_checked_once() {
    let mut checked = across_threads(0..100, |case| case * 2);
    checked.sort_unstable();
    assert_eq!(checked, (0..100).map(|case| case * 2).collect::<Vec<_>>());
}

#[test]
#[should_panic(expected = "Any")]
fn a_failing_case_fails_the_test() {
    across_threads(0..100, |case| assert_ne!(case, 57, "seed {case}"));
}
