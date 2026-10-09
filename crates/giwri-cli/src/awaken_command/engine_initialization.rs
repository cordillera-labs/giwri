//! Shared initialization of fresh `Engine` state.
macro_rules! new_empty_engine {
    ($($field:ident: $value:expr,)*) => {
        Engine {
            $($field: $value,)*
            prior_activations: Default::default(),
            prior_inputs: Default::default(),
            retry_coordinates: Default::default(),
            resolutions: Default::default(),
            activation_resolutions: Default::default(),
            activation_by_summon_scope: Default::default(),
            scoped_prior_activations: Default::default(),
            recorded_loop_visits: Default::default(),
            prior_next_loop_visits: Default::default(),
            activation_records: Default::default(),
            activation_visits: Default::default(),
            activation_fork_roots: Default::default(),
            route_sources: Default::default(),
            prior_route_targets: Default::default(),
            route_decisions_by_activation: Default::default(),
            obligations_by_source_and_target: Default::default(),
            obligation_cohorts: Default::default(),
            obligation_fork_roots: Default::default(),
            captures: Default::default(),
            pending_workers: Default::default(),
            diagnostics: Default::default(),
            boundaries: Default::default(),
        }
    };
}

pub(super) use new_empty_engine;
