//! A restricted bounded visit/result projection from real consumer graph inputs.

use crate::{
    ConsumerGraph, ConsumerGraphError, ConsumerGraphNode, DerivedExitResult,
    ExitResultAlphabetError, ExitResultRequirementScanError, SummonResultContext,
    compile_exit_disposition_results, derive_exit_result_predicate_requirements,
    normalize_authored_admission,
};
use giwri_domain::Disposition;
use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValueSource, ConsumerInputSource, ConsumerRitual,
    ConsumerSummon, GateSelector, InputDelivery, JsonShape, Name,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A construct outside the supported single-loop reachability slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestrictedLoopReachabilityError {
    UnsupportedConstruct(&'static str),
    InvalidBudget,
    OverlappingAgainAlternatives,
    OverlappingWhenAlternatives,
    PredicateDistributionLimitExceeded,
    AbstractStateLimitExceeded { limit: usize, existing: usize },
    RequestedStateLimitAboveMaximum { requested: usize, maximum: usize },
    AbstractTransitionLimitExceeded { limit: usize, existing: usize },
    RequestedTransitionLimitAboveMaximum { requested: usize, maximum: usize },
    Graph(ConsumerGraphError),
    Requirements(ExitResultRequirementScanError),
    Alphabet(ExitResultAlphabetError),
}

/// One result choice at one reachable visit of the loop entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LoopVisitResult {
    pub visit: u64,
    pub result: DerivedExitResult,
    pub continues: bool,
    /// The `again` predicate holds on the final visit, so this result reaches
    /// the loop's exhaustion fact instead of starting another visit.
    pub exhausts: bool,
    /// Consumers admitted because this visit reached a non-continuing result
    /// or the final exhaustion fact.
    pub admitted_consumers: BTreeSet<Name>,
}

/// Which member of the restricted loop and consumer sequence is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoopExecutionPhase {
    AwaitingResult,
    Settled,
    ConsumerPending,
    ConsumerSettled,
    ConsumersComplete,
}

/// One finite abstract execution state in the restricted loop explorer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LoopExecutionState {
    pub visit: u64,
    pub phase: LoopExecutionPhase,
    /// Loop-entry result, present after it settles and carried through the
    /// admitted consumer's pending and settled states.
    pub result: Option<DerivedExitResult>,
    /// Present on a transition state for the most recently settled consumer.
    /// Canonical whole-slice terminal states retain results in
    /// `settled_consumer_results` and leave this empty.
    pub consumer_result: Option<DerivedExitResult>,
    /// Name of the consumer represented by a transition settlement state.
    /// Canonical whole-slice terminal states leave this empty.
    pub current_consumer: Option<Name>,
    /// Consumers admitted by this loop result that have not settled yet.
    pub pending_consumers: BTreeSet<Name>,
    /// Results already settled by admitted consumers.
    pub settled_consumer_results: BTreeMap<Name, DerivedExitResult>,
    pub continues: bool,
    pub exhausted: bool,
    pub admitted_consumers: BTreeSet<Name>,
}

/// A reachable transition between abstract loop execution states.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LoopExecutionTransition {
    pub from: LoopExecutionState,
    pub to: LoopExecutionState,
}

/// Reachability projection for the restricted single-loop consumer fan-out case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedLoopReachability {
    pub entry: Name,
    pub budget: u64,
    pub initial_state: LoopExecutionState,
    pub states: BTreeSet<LoopExecutionState>,
    /// Unique state-transition edges, bounded by the staged edge ceiling.
    pub transitions: BTreeSet<LoopExecutionTransition>,
    /// Number of unique pending-visit states expanded by the work queue.
    pub expanded_pending_states: usize,
    /// Loop-entry result states that do not continue. A state that admits a
    /// downstream consumer is terminal here, but not in the whole-Ritual graph.
    pub loop_terminal_states: BTreeSet<LoopExecutionState>,
    /// Terminal states for the modeled Ritual slice, after any admitted
    /// downstream consumer has settled. Consumers are not modeled if refused.
    pub terminal_states: BTreeSet<LoopExecutionState>,
    pub visits: BTreeSet<LoopVisitResult>,
    /// Loop result classes that do not continue to another visit. This is a
    /// projection of loop termination, not the complete Ritual's graph leaves;
    /// it includes a result that triggers exhaustion at the final visit.
    pub terminal_results: BTreeSet<DerivedExitResult>,
    pub exhaustion_reached: bool,
    pub admitted_consumers: BTreeSet<Name>,
}

/// Compute bounded visit/result reachability for one ordinary exit-gated
/// command loop and one or more required-slot consumers from a typed Ritual
/// and its `ConsumerGraph`.
///
/// The loop must be the sole entry and sole member of a one-node self-loop;
/// this slice assumes its initial `project.capture` input is available and
/// does not model failure or absence of any lead-in command.
/// Its ordinary command reads one materialized `project.capture` input, has
/// an explicit exit gate, and uses an outcome/disposition-only `again`
/// predicate. Downstream commands may each read a required slot under
/// an outcome/disposition-only `when` predicate. Each predicate must be
/// mutually exclusive with `again` over the compiled result alphabet; distinct
/// consumers may match the same result and settle in either order. Each
/// admitted ordinary consumer is executed abstractly to a resolved or
/// statically possible failure disposition. Detail and physical-attempt predicates, retained
/// evidence reads, exact reuse, previous inputs, values, cohorts, and
/// expansions are refused. The budget argument is the resolved invocation
/// value.
///
/// The result is a finite abstract state graph. Each pending visit transitions
/// to one settled-result state per compiled result; results satisfying `again`
/// transition to the next pending visit unless the budget is exhausted.
/// Admitted ordinary consumers then transition through pending to settled
/// states using their disposition-level result alphabet. This staged slice
/// enumerates visit ordinals, unlike §7.1's two-boolean budget abstraction, so
/// high budgets can conservatively hit its 100,000-state limit. It remains
/// unwired to active validation and does not implement complete §7.1.
///
/// # Errors
///
/// Refuses every Ritual outside this deliberately bounded shape.
#[allow(
    clippy::too_many_lines,
    reason = "the fail-closed slice keeps its complete accepted shape adjacent to its refusal checks"
)]
pub fn explore_single_exit_gate_loop(
    ritual: &ConsumerRitual,
    budget: u64,
) -> Result<RestrictedLoopReachability, RestrictedLoopReachabilityError> {
    explore_single_exit_gate_loop_with_state_limit(
        ritual,
        budget,
        MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES,
    )
}

/// Explore the restricted slice with a caller-supplied state cap.
///
/// This is exposed for staged callers that want a stricter cap and for tests
/// that verify refusal before inserting an over-limit state. The default
/// explorer uses the plan's 100,000-state ceiling and the staged default
/// transition ceiling.
///
/// # Errors
///
/// Returns `AbstractStateLimitExceeded` before inserting a state that would
/// exceed `state_limit`.
#[allow(
    clippy::too_many_lines,
    reason = "the fail-closed slice keeps its complete supported shape adjacent to refusal checks"
)]
pub fn explore_single_exit_gate_loop_with_state_limit(
    ritual: &ConsumerRitual,
    budget: u64,
    state_limit: usize,
) -> Result<RestrictedLoopReachability, RestrictedLoopReachabilityError> {
    if state_limit > MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES {
        return Err(
            RestrictedLoopReachabilityError::RequestedStateLimitAboveMaximum {
                requested: state_limit,
                maximum: MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES,
            },
        );
    }
    explore_single_exit_gate_loop_with_limits(
        ritual,
        budget,
        state_limit,
        MAX_SINGLE_EXIT_LOOP_TRANSITIONS,
    )
}

/// Explore using explicit state and transition limits that cannot exceed the
/// staged safety ceilings.
///
/// This is exposed for tests and staged callers that want stricter limits.
/// It remains separate from active validation.
///
/// # Errors
///
/// Returns a `Requested*LimitAboveMaximum` error if either requested cap is
/// greater than its staged maximum; returns the matching `Abstract*LimitExceeded`
/// before inserting a state or edge beyond a requested cap.
#[allow(
    clippy::too_many_lines,
    reason = "the complete bounded transition algorithm stays adjacent to its refusal checks"
)]
pub fn explore_single_exit_gate_loop_with_limits(
    ritual: &ConsumerRitual,
    budget: u64,
    state_limit: usize,
    transition_limit: usize,
) -> Result<RestrictedLoopReachability, RestrictedLoopReachabilityError> {
    if state_limit > MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES {
        return Err(
            RestrictedLoopReachabilityError::RequestedStateLimitAboveMaximum {
                requested: state_limit,
                maximum: MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES,
            },
        );
    }
    if transition_limit > MAX_SINGLE_EXIT_LOOP_TRANSITIONS {
        return Err(
            RestrictedLoopReachabilityError::RequestedTransitionLimitAboveMaximum {
                requested: transition_limit,
                maximum: MAX_SINGLE_EXIT_LOOP_TRANSITIONS,
            },
        );
    }
    if !ritual.groups.is_empty() || !ritual.expansions.is_empty() || !ritual.gathers.is_empty() {
        return Err(unsupported("cohorts and expansions are outside this slice"));
    }
    if ritual.entries.len() != 1 || ritual.summons.len() < 2 {
        return Err(unsupported(
            "requires one entry, one loop Summon, at least one result consumer, and at most one exhaustion consumer",
        ));
    }
    let Some(authored_entry) = ritual.entries.first() else {
        return Err(unsupported("requires one entry"));
    };
    let Some(authored_job) = ritual.summons.get(authored_entry) else {
        return Err(unsupported("entry must name a Summon"));
    };
    validate_loop_entry(ritual, authored_entry, authored_job, budget)?;
    let graph =
        ConsumerGraph::from_ritual(ritual).map_err(RestrictedLoopReachabilityError::Graph)?;
    let loop_analysis = graph
        .analyze_loops(&BTreeMap::new(), &BTreeSet::new())
        .map_err(RestrictedLoopReachabilityError::Graph)?;
    if loop_analysis.loops.len() != 1 {
        return Err(unsupported("requires exactly one loop"));
    }
    let loop_info = &loop_analysis.loops[0];
    let Some(entry) = (match &loop_info.entry {
        ConsumerGraphNode::Named(entry) => Some(entry),
        ConsumerGraphNode::Exhaustion(_) => None,
    }) else {
        return Err(unsupported("loop entry must be a named Summon"));
    };
    if loop_info.members != BTreeSet::from([ConsumerGraphNode::Named(entry.clone())])
        || ritual.entries.first() != Some(entry)
    {
        return Err(unsupported(
            "loop entry must be the sole loop member and Ritual entry",
        ));
    }

    let job = &ritual.summons[entry];
    let mut result_consumers = Vec::new();
    let mut exhaustion_consumer = None;
    for (consumer_name, consumer) in &ritual.summons {
        if consumer_name == entry {
            continue;
        }
        if matches!(
            consumer.control.when,
            Some(AdmissionPredicate::Atom(AdmissionAtom::Exhausted(ref exhausted)))
                if exhausted == entry
        ) {
            if exhaustion_consumer
                .replace((consumer_name, consumer))
                .is_some()
            {
                return Err(unsupported("supports at most one exhaustion consumer"));
            }
            validate_exhaustion_consumer(entry, consumer)?;
        } else {
            result_consumers.push((consumer_name, consumer));
        }
    }
    if result_consumers.is_empty() {
        return Err(unsupported("requires at least one outcome consumer"));
    }
    let mut input_slots = BTreeMap::new();
    for (name, consumer) in &result_consumers {
        input_slots.insert((*name).clone(), validate_consumer(entry, consumer)?);
    }

    let requirements = derive_exit_result_predicate_requirements(ritual, entry)
        .map_err(RestrictedLoopReachabilityError::Requirements)?;
    let alphabet =
        compile_exit_disposition_results(job, SummonResultContext::Ordinary, requirements)
            .map_err(RestrictedLoopReachabilityError::Alphabet)?;
    let Some(again) = job.control.again.as_ref() else {
        return Err(unsupported("loop entry requires an again predicate"));
    };
    let again_alternatives = normalize_authored_admission(again, MAX_PREDICATE_ALTERNATIVES)
        .map_err(|_| RestrictedLoopReachabilityError::PredicateDistributionLimitExceeded)?;
    let mut again_results = BTreeSet::new();
    for result in &alphabet {
        let again_matches = matching_alternative_count(&again_alternatives, entry, result);
        if again_matches > 1 {
            return Err(RestrictedLoopReachabilityError::OverlappingAgainAlternatives);
        }
        if again_matches == 1 {
            again_results.insert(result.clone());
        }
    }
    if again_results.is_empty() {
        return Err(unsupported("again predicate matches no compiled result"));
    }

    let mut consumer_result_sets = BTreeMap::new();
    for (name, consumer) in &result_consumers {
        let Some(when) = consumer.control.when.as_ref() else {
            return Err(unsupported("downstream consumer requires a when predicate"));
        };
        let when_alternatives = normalize_authored_admission(when, MAX_PREDICATE_ALTERNATIVES)
            .map_err(|_| RestrictedLoopReachabilityError::PredicateDistributionLimitExceeded)?;
        let mut consumer_results = BTreeSet::new();
        for result in &alphabet {
            let when_matches = matching_alternative_count(&when_alternatives, entry, result);
            if when_matches > 1 {
                return Err(RestrictedLoopReachabilityError::OverlappingWhenAlternatives);
            }
            if when_matches == 1 {
                if !result.slots.contains(&input_slots[*name]) {
                    return Err(unsupported(
                        "a consumer-matching result does not supply its input slot",
                    ));
                }
                if again_results.contains(result) {
                    return Err(unsupported("again and consumer when overlap on a result"));
                }
                consumer_results.insert(result.clone());
            }
        }
        if consumer_results.is_empty() {
            return Err(unsupported("when predicate matches no compiled result"));
        }
        consumer_result_sets.insert((*name).clone(), consumer_results);
    }

    let mut consumer_alphabets = BTreeMap::new();
    for (name, consumer) in &result_consumers {
        consumer_alphabets.insert((*name).clone(), compile_ungated_consumer_results(consumer));
    }
    if let Some((name, exhaustion_consumer)) = exhaustion_consumer {
        consumer_alphabets.insert(
            name.clone(),
            compile_ungated_consumer_results(exhaustion_consumer),
        );
    }

    let initial_state = LoopExecutionState {
        visit: 1,
        phase: LoopExecutionPhase::AwaitingResult,
        result: None,
        consumer_result: None,
        current_consumer: None,
        pending_consumers: BTreeSet::new(),
        settled_consumer_results: BTreeMap::new(),
        continues: false,
        exhausted: false,
        admitted_consumers: BTreeSet::new(),
    };
    let mut states = BTreeSet::new();
    insert_state(&mut states, initial_state.clone(), state_limit)?;
    let mut transitions = BTreeSet::new();
    let mut loop_terminal_states = BTreeSet::new();
    let mut terminal_states = BTreeSet::new();
    let mut terminal_results = BTreeSet::new();
    let mut admitted_consumers = BTreeSet::new();
    let mut exhaustion_reached = false;
    let mut pending = VecDeque::from([initial_state.clone()]);
    let mut pending_consumer_states = VecDeque::new();
    let mut expanded_pending_states = 0;
    while let Some(state) = pending.pop_front() {
        debug_assert_eq!(state.phase, LoopExecutionPhase::AwaitingResult);
        expanded_pending_states += 1;
        for result in &alphabet {
            let is_again = again_results.contains(result);
            let continues = is_again && state.visit < budget;
            let exhausts = is_again && state.visit == budget;
            let mut admitted_here = BTreeSet::new();
            if exhausts {
                exhaustion_reached = true;
                if let Some((name, _)) = exhaustion_consumer {
                    admitted_here.insert(name.clone());
                }
            }
            if !continues {
                terminal_results.insert(result.clone());
                for (consumer_name, consumer_results) in &consumer_result_sets {
                    if consumer_results.contains(result) {
                        admitted_here.insert(consumer_name.clone());
                    }
                }
            }
            admitted_consumers.extend(admitted_here.iter().cloned());
            let settled = LoopExecutionState {
                visit: state.visit,
                phase: LoopExecutionPhase::Settled,
                result: Some(result.clone()),
                consumer_result: None,
                current_consumer: None,
                pending_consumers: BTreeSet::new(),
                settled_consumer_results: BTreeMap::new(),
                continues,
                exhausted: exhausts,
                admitted_consumers: admitted_here.clone(),
            };
            insert_state(&mut states, settled.clone(), state_limit)?;
            insert_transition(
                &mut transitions,
                LoopExecutionTransition {
                    from: state.clone(),
                    to: settled.clone(),
                },
                transition_limit,
            )?;
            if continues {
                let next = LoopExecutionState {
                    visit: state.visit + 1,
                    phase: LoopExecutionPhase::AwaitingResult,
                    result: None,
                    consumer_result: None,
                    current_consumer: None,
                    pending_consumers: BTreeSet::new(),
                    settled_consumer_results: BTreeMap::new(),
                    continues: false,
                    exhausted: false,
                    admitted_consumers: BTreeSet::new(),
                };
                let is_new = insert_state(&mut states, next.clone(), state_limit)?;
                insert_transition(
                    &mut transitions,
                    LoopExecutionTransition {
                        from: settled,
                        to: next.clone(),
                    },
                    transition_limit,
                )?;
                if is_new {
                    pending.push_back(next);
                }
            } else {
                loop_terminal_states.insert(settled.clone());
                if admitted_here.is_empty() {
                    terminal_states.insert(settled);
                } else {
                    let consumer_pending = LoopExecutionState {
                        visit: state.visit,
                        phase: LoopExecutionPhase::ConsumerPending,
                        result: settled.result.clone(),
                        consumer_result: None,
                        current_consumer: None,
                        pending_consumers: admitted_here.clone(),
                        settled_consumer_results: BTreeMap::new(),
                        continues: false,
                        exhausted: exhausts,
                        admitted_consumers: admitted_here.clone(),
                    };
                    let is_new = insert_state(&mut states, consumer_pending.clone(), state_limit)?;
                    insert_transition(
                        &mut transitions,
                        LoopExecutionTransition {
                            from: settled,
                            to: consumer_pending.clone(),
                        },
                        transition_limit,
                    )?;
                    if is_new {
                        pending_consumer_states.push_back(consumer_pending);
                    }
                }
            }
        }
    }
    while let Some(pending_state) = pending_consumer_states.pop_front() {
        debug_assert_eq!(pending_state.phase, LoopExecutionPhase::ConsumerPending);
        for consumer_name in &pending_state.pending_consumers {
            for consumer_result in &consumer_alphabets[consumer_name] {
                let mut remaining = pending_state.pending_consumers.clone();
                remaining.remove(consumer_name);
                let mut settled_results = pending_state.settled_consumer_results.clone();
                settled_results.insert(consumer_name.clone(), consumer_result.clone());
                let consumer_settled = LoopExecutionState {
                    visit: pending_state.visit,
                    phase: LoopExecutionPhase::ConsumerSettled,
                    result: pending_state.result.clone(),
                    consumer_result: Some(consumer_result.clone()),
                    current_consumer: Some(consumer_name.clone()),
                    pending_consumers: remaining.clone(),
                    settled_consumer_results: settled_results.clone(),
                    continues: false,
                    exhausted: pending_state.exhausted,
                    admitted_consumers: pending_state.admitted_consumers.clone(),
                };
                insert_state(&mut states, consumer_settled.clone(), state_limit)?;
                insert_transition(
                    &mut transitions,
                    LoopExecutionTransition {
                        from: pending_state.clone(),
                        to: consumer_settled.clone(),
                    },
                    transition_limit,
                )?;
                if remaining.is_empty() {
                    let complete = LoopExecutionState {
                        visit: pending_state.visit,
                        phase: LoopExecutionPhase::ConsumersComplete,
                        result: pending_state.result.clone(),
                        consumer_result: None,
                        current_consumer: None,
                        pending_consumers: BTreeSet::new(),
                        settled_consumer_results: settled_results,
                        continues: false,
                        exhausted: pending_state.exhausted,
                        admitted_consumers: pending_state.admitted_consumers.clone(),
                    };
                    insert_state(&mut states, complete.clone(), state_limit)?;
                    insert_transition(
                        &mut transitions,
                        LoopExecutionTransition {
                            from: consumer_settled,
                            to: complete.clone(),
                        },
                        transition_limit,
                    )?;
                    terminal_states.insert(complete);
                } else {
                    let next_pending = LoopExecutionState {
                        visit: pending_state.visit,
                        phase: LoopExecutionPhase::ConsumerPending,
                        result: pending_state.result.clone(),
                        consumer_result: None,
                        current_consumer: None,
                        pending_consumers: remaining,
                        settled_consumer_results: settled_results,
                        continues: false,
                        exhausted: pending_state.exhausted,
                        admitted_consumers: pending_state.admitted_consumers.clone(),
                    };
                    let is_new = insert_state(&mut states, next_pending.clone(), state_limit)?;
                    insert_transition(
                        &mut transitions,
                        LoopExecutionTransition {
                            from: consumer_settled,
                            to: next_pending.clone(),
                        },
                        transition_limit,
                    )?;
                    if is_new {
                        pending_consumer_states.push_back(next_pending);
                    }
                }
            }
        }
    }
    let visits = states
        .iter()
        .filter_map(|state| {
            let result = state.result.as_ref()?;
            (state.phase == LoopExecutionPhase::Settled).then(|| LoopVisitResult {
                visit: state.visit,
                result: result.clone(),
                continues: state.continues,
                exhausts: state.exhausted,
                admitted_consumers: state.admitted_consumers.clone(),
            })
        })
        .collect();
    Ok(RestrictedLoopReachability {
        entry: entry.clone(),
        budget,
        initial_state,
        states,
        transitions,
        expanded_pending_states,
        loop_terminal_states,
        terminal_states,
        visits,
        terminal_results,
        exhaustion_reached,
        admitted_consumers,
    })
}

fn validate_loop_entry(
    ritual: &ConsumerRitual,
    entry: &Name,
    job: &ConsumerSummon,
    budget: u64,
) -> Result<(), RestrictedLoopReachabilityError> {
    let Some(max_visits) = &job.control.max_visits else {
        return Err(unsupported(
            "loop entry requires a bounded max_visits argument",
        ));
    };
    let Some(JsonShape::Integer { min, max }) = ritual
        .arguments
        .get(&max_visits.argument)
        .and_then(|argument| argument.shape.as_ref())
    else {
        return Err(RestrictedLoopReachabilityError::InvalidBudget);
    };
    let Ok(budget_value) = i64::try_from(budget) else {
        return Err(RestrictedLoopReachabilityError::InvalidBudget);
    };
    if *min < 1
        || *max > MAX_SUPPORTED_LOOP_BUDGET
        || min > max
        || !(1..=MAX_SUPPORTED_LOOP_BUDGET).contains(&budget_value)
        || budget_value < *min
        || budget_value > *max
    {
        return Err(RestrictedLoopReachabilityError::InvalidBudget);
    }
    if job.boundary.is_some()
        || job.reuse.is_some()
        || job.ambiguous_retry.is_some()
        || !job.control.state.is_empty()
        || job.control.when.is_some()
        || !job.control.after.is_empty()
        || job.control.inputs.len() != 1
        || job.control.inputs[0].optional()
        || job.control.stdin.is_some()
    {
        return Err(unsupported(
            "loop entry has unsupported command, input, or control fields",
        ));
    }
    if !matches!(
        &job.control.inputs[0].source,
        ConsumerInputSource::Semantic(path)
            if matches!(path.source, AdmissionValueSource::ProjectCapture)
                && path.fields.is_empty()
    ) || !matches!(
        job.control.inputs[0].delivery,
        InputDelivery::Materialized { .. }
    ) {
        return Err(unsupported(
            "loop entry input must be materialized project.capture",
        ));
    }
    let Some(again) = &job.control.again else {
        return Err(unsupported("loop entry requires an again predicate"));
    };
    validate_supported_predicate(again, entry)?;
    if job.slots.is_empty() {
        return Err(unsupported(
            "loop entry must declare at least one output slot",
        ));
    }
    let Some(outcomes) = &job.control.outcomes else {
        return Err(unsupported("loop entry requires explicit exit outcomes"));
    };
    if outcomes.is_empty() {
        return Err(unsupported("loop entry must declare at least one outcome"));
    }
    if outcomes
        .values()
        .any(|outcome| matches!(outcome.selector, GateSelector::Value { .. }))
    {
        return Err(unsupported(
            "value-selected outcomes are outside this slice",
        ));
    }
    crate::validate_consumer_gate(job).map_err(|_| unsupported("loop exit gate is invalid"))?;
    Ok(())
}

// clone-accepted: the restricted reachability explorer separately validates a value-reading consumer; exhaustion-only observers have different allowed inputs and predicates.
fn validate_consumer(
    entry: &Name,
    consumer: &ConsumerSummon,
) -> Result<Name, RestrictedLoopReachabilityError> {
    if consumer.boundary.is_some()
        || consumer.reuse.is_some()
        || consumer.ambiguous_retry.is_some()
        || consumer.control.again.is_some()
        || consumer.control.max_visits.is_some()
        || !consumer.control.state.is_empty()
        || !consumer.control.after.is_empty()
        || consumer.control.stdin.is_some()
        || consumer.control.outcomes.is_some()
        || !consumer.slots.is_empty()
        || consumer.control.inputs.len() != 1
        || consumer.control.inputs[0].optional()
    {
        return Err(unsupported(
            "downstream consumer has unsupported command, input, or control fields",
        ));
    }
    let Some(when) = &consumer.control.when else {
        return Err(unsupported("downstream consumer requires a when predicate"));
    };
    validate_supported_predicate(when, entry)?;
    let ConsumerInputSource::Semantic(path) = &consumer.control.inputs[0].source else {
        return Err(unsupported(
            "downstream consumer cannot read retained evidence",
        ));
    };
    let AdmissionValueSource::Slot(slot) = &path.source else {
        return Err(unsupported(
            "downstream consumer must read a loop-entry slot",
        ));
    };
    if slot.producer != *entry || !path.fields.is_empty() {
        return Err(unsupported(
            "downstream consumer must read a direct loop-entry slot",
        ));
    }
    if !matches!(
        consumer.control.inputs[0].delivery,
        InputDelivery::Materialized { .. }
    ) {
        return Err(unsupported(
            "downstream consumer input must be materialized",
        ));
    }
    Ok(slot.slot.clone())
}

// clone-accepted: an exhaustion observer forbids inputs and requires a different fact than a normal downstream consumer; separate explicit guards are safer than mode flags.
fn validate_exhaustion_consumer(
    entry: &Name,
    consumer: &ConsumerSummon,
) -> Result<(), RestrictedLoopReachabilityError> {
    if consumer.boundary.is_some()
        || consumer.reuse.is_some()
        || consumer.ambiguous_retry.is_some()
        || consumer.control.again.is_some()
        || consumer.control.max_visits.is_some()
        || !consumer.control.state.is_empty()
        || !consumer.control.after.is_empty()
        || consumer.control.stdin.is_some()
        || consumer.control.outcomes.is_some()
        || !consumer.control.inputs.is_empty()
        || !consumer.slots.is_empty()
        || !matches!(
            &consumer.control.when,
            Some(AdmissionPredicate::Atom(AdmissionAtom::Exhausted(exhausted)))
                if exhausted == entry
        )
    {
        return Err(unsupported(
            "exhaustion consumer must contain only when={exhausted=entry}",
        ));
    }
    Ok(())
}

fn validate_supported_predicate(
    predicate: &AdmissionPredicate,
    producer: &Name,
) -> Result<(), RestrictedLoopReachabilityError> {
    match predicate {
        AdmissionPredicate::Atom(AdmissionAtom::Outcome {
            producer: atom_producer,
            ..
        }) if atom_producer == producer => Ok(()),
        AdmissionPredicate::Atom(AdmissionAtom::Disposition {
            producer: atom_producer,
            detail: None,
            attempt: None,
            ..
        }) if atom_producer == producer => Ok(()),
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            for child in children {
                validate_supported_predicate(child, producer)?;
            }
            Ok(())
        }
        AdmissionPredicate::Atom(_) => Err(unsupported(
            "predicates must use only this producer's outcomes or bare dispositions",
        )),
    }
}

fn matching_alternative_count(
    alternatives: &[Vec<AdmissionAtom>],
    producer: &Name,
    result: &DerivedExitResult,
) -> usize {
    alternatives
        .iter()
        .filter(|alternative| {
            alternative
                .iter()
                .all(|atom| atom_holds(atom, producer, result))
        })
        .count()
}

fn atom_holds(atom: &AdmissionAtom, producer: &Name, result: &DerivedExitResult) -> bool {
    match atom {
        AdmissionAtom::Outcome {
            producer: atom_producer,
            outcome,
        } => {
            atom_producer == producer
                && result.disposition == Disposition::Resolved
                && result.outcome.as_ref() == Some(outcome)
        }
        AdmissionAtom::Disposition {
            producer: atom_producer,
            disposition,
            detail: None,
            attempt: None,
        } => atom_producer == producer && result.disposition == *disposition,
        _ => false,
    }
}

const MAX_PREDICATE_ALTERNATIVES: usize = 10_000;
const MAX_SUPPORTED_LOOP_BUDGET: i64 = 100;
/// Plan §7.1's bounded abstract-state limit.
pub const MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES: usize = 100_000;
/// Additional staged work ceiling for unique transitions. This is a
/// conservative computational guard for fan-out; it is not a plan verdict.
pub const MAX_SINGLE_EXIT_LOOP_TRANSITIONS: usize = 1_000_000;

const fn unsupported(message: &'static str) -> RestrictedLoopReachabilityError {
    RestrictedLoopReachabilityError::UnsupportedConstruct(message)
}

fn insert_state(
    states: &mut BTreeSet<LoopExecutionState>,
    state: LoopExecutionState,
    limit: usize,
) -> Result<bool, RestrictedLoopReachabilityError> {
    if states.contains(&state) {
        return Ok(false);
    }
    if states.len() >= limit {
        return Err(
            RestrictedLoopReachabilityError::AbstractStateLimitExceeded {
                limit,
                existing: states.len(),
            },
        );
    }
    states.insert(state);
    Ok(true)
}

fn insert_transition(
    transitions: &mut BTreeSet<LoopExecutionTransition>,
    transition: LoopExecutionTransition,
    limit: usize,
) -> Result<(), RestrictedLoopReachabilityError> {
    if transitions.contains(&transition) {
        return Ok(());
    }
    if transitions.len() >= limit {
        return Err(
            RestrictedLoopReachabilityError::AbstractTransitionLimitExceeded {
                limit,
                existing: transitions.len(),
            },
        );
    }
    transitions.insert(transition);
    Ok(())
}

fn compile_ungated_consumer_results(consumer: &ConsumerSummon) -> Vec<DerivedExitResult> {
    let mut results = BTreeSet::from([DerivedExitResult {
        disposition: Disposition::Resolved,
        outcome: None,
        slots: BTreeSet::new(),
    }]);
    results.extend(
        crate::consumer_cohort::command_failure_dispositions(consumer)
            .into_iter()
            .map(|disposition| DerivedExitResult {
                disposition,
                outcome: None,
                slots: BTreeSet::new(),
            }),
    );
    results.into_iter().collect()
}
