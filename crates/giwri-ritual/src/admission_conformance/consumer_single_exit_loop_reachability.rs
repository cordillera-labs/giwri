use giwri_domain::Disposition;
use giwri_grammar::{ConsumerRitual, JsonShape, Name};
use giwri_ritual::{
    LoopExecutionPhase, MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES, MAX_SINGLE_EXIT_LOOP_TRANSITIONS,
    RestrictedLoopReachabilityError, explore_single_exit_gate_loop,
    explore_single_exit_gate_loop_with_limits, explore_single_exit_gate_loop_with_state_limit,
};
use std::collections::BTreeSet;

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn ritual(text: &str) -> ConsumerRitual {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

fn stateless_retry() -> ConsumerRitual {
    ritual(
        "name='stateless-retry'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.job]\ncommand=['job']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\ninput=[{from='project.capture',target='/in/capture',access='read'}]\nslots.result={kind='file',path='/out/result'}\noutcomes.ok={exit=0,slots=['result']}\noutcomes.retry={exit=75}\n[summon.publish_result]\ncommand=['publish']\nwhen={producer='job',outcome='ok'}\ninput=[{from='job.result',target='/in/result',access='read'}]",
    )
}

fn with_round_bounds(mut ritual: ConsumerRitual, min: i64, max: i64) -> ConsumerRitual {
    ritual.arguments.get_mut(&name("rounds")).unwrap().shape =
        Some(JsonShape::Integer { min, max });
    ritual
}

fn stateless_retry_with(again: &str, when: &str) -> ConsumerRitual {
    ritual(&format!(
        "name='stateless-retry'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={{type='integer',min=1,max=3}}\n[summon.job]\ncommand=['job']\nmax_visits={{from='invocation.rounds'}}\nagain={again}\ninput=[{{from='project.capture',target='/in/capture',access='read'}}]\nslots.result={{kind='file',path='/out/result'}}\noutcomes.ok={{exit=0,slots=['result']}}\noutcomes.retry={{exit=75}}\n[summon.publish_result]\ncommand=['publish']\nwhen={when}\ninput=[{{from='job.result',target='/in/result',access='read'}}]"
    ))
}

// Reference comparison: admission-model/tests/specimens.rs::stateless_retry_specimens
// accepts this Ritual at job budget 3 and observes publish_result in some terminal.
// Its hand-authored alphabet contains only ok/retry; the plan's static abstraction
// adds command failure classes, so this compares the common reachability verdict.
#[test]
fn compiled_stateless_retry_loop_reaches_the_spike_publisher_case() {
    let report = explore_single_exit_gate_loop(&stateless_retry(), 3).unwrap();
    assert_eq!(report.entry, name("job"));
    assert!(report.admitted_consumers.contains(&name("publish_result")));
    assert!(report.terminal_states.iter().any(|state| {
        state.phase == LoopExecutionPhase::ConsumersComplete
            && state
                .settled_consumer_results
                .get(&name("publish_result"))
                .is_some_and(|result| result.disposition == Disposition::Resolved)
    }));
    assert!(report.terminal_states.iter().any(|state| {
        state.phase == LoopExecutionPhase::ConsumersComplete
            && state
                .settled_consumer_results
                .get(&name("publish_result"))
                .is_some_and(|result| result.disposition == Disposition::ExecutionFailed)
    }));
    assert!(report.transitions.iter().any(|transition| {
        transition.from.phase == LoopExecutionPhase::ConsumerPending
            && transition.to.phase == LoopExecutionPhase::ConsumerSettled
            && transition.to.current_consumer.as_ref() == Some(&name("publish_result"))
    }));
    assert!(report.loop_terminal_states.iter().any(|state| {
        state.admitted_consumers.contains(&name("publish_result"))
            && !report.terminal_states.contains(state)
    }));
    assert!(report.visits.iter().any(|visit| {
        visit.visit == 2 && visit.result.outcome.as_ref() == Some(&name("retry")) && visit.continues
    }));
    assert!(report.visits.iter().any(|visit| {
        visit.visit == 3
            && visit.result.outcome.as_ref() == Some(&name("retry"))
            && !visit.continues
            && visit.exhausts
    }));
    assert!(report.exhaustion_reached);
    assert!(report.states.contains(&report.initial_state));
    let first_retry = report
        .states
        .iter()
        .find(|state| {
            state.phase == LoopExecutionPhase::Settled
                && state.visit == 1
                && state
                    .result
                    .as_ref()
                    .and_then(|result| result.outcome.as_ref())
                    == Some(&name("retry"))
                && state.continues
        })
        .unwrap();
    let next_pending = report
        .states
        .iter()
        .find(|state| state.phase == LoopExecutionPhase::AwaitingResult && state.visit == 2)
        .unwrap();
    assert!(
        report.transitions.iter().any(|transition| {
            transition.from == *first_retry && transition.to == *next_pending
        })
    );
    assert!(
        report
            .loop_terminal_states
            .iter()
            .all(|state| !state.continues)
    );
    assert!(report.terminal_results.iter().any(|result| {
        result.disposition == Disposition::Resolved && result.outcome.as_ref() == Some(&name("ok"))
    }));
    assert_eq!(
        report
            .terminal_results
            .iter()
            .map(|result| result.disposition)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            Disposition::Resolved,
            Disposition::ExecutionFailed,
            Disposition::ContractFailed,
        ])
    );
}

#[test]
fn renamed_single_loop_and_outcome_identifiers_are_explored_from_their_declarations() {
    let renamed = ritual(
        "name='renamed'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=2}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    let report = explore_single_exit_gate_loop(&renamed, 2).unwrap();
    assert_eq!(report.entry, name("compiler"));
    assert!(report.admitted_consumers.contains(&name("archive")));
    assert!(report.visits.iter().any(|visit| {
        visit.visit == 2
            && visit.result.outcome.as_ref() == Some(&name("rebuild"))
            && visit.exhausts
    }));
    assert!(report.terminal_results.iter().any(|result| {
        result.outcome.as_ref() == Some(&name("shipped")) && result.slots.contains(&name("bundle"))
    }));
    let retry_path = report
        .loop_terminal_states
        .iter()
        .find(|state| {
            state.visit == 2
                && state.exhausted
                && state
                    .result
                    .as_ref()
                    .and_then(|result| result.outcome.as_ref())
                    == Some(&name("rebuild"))
        })
        .unwrap();
    assert_eq!(retry_path.admitted_consumers, BTreeSet::new());
    assert!(report.transitions.iter().any(|transition| {
        transition.from.visit == 1
            && transition.from.phase == LoopExecutionPhase::AwaitingResult
            && transition.to.visit == 1
            && transition.to.phase == LoopExecutionPhase::Settled
            && transition.to.continues
            && transition
                .to
                .result
                .as_ref()
                .and_then(|result| result.outcome.as_ref())
                == Some(&name("rebuild"))
    }));
    assert!(report.loop_terminal_states.iter().any(|state| {
        state.visit == 1
            && !state.exhausted
            && state
                .result
                .as_ref()
                .and_then(|result| result.outcome.as_ref())
                == Some(&name("shipped"))
            && state.admitted_consumers == BTreeSet::from([name("archive")])
    }));
}

#[test]
fn multiple_continuing_outcomes_expand_each_visit_state_once() {
    let ritual = ritual(
        "name='multi-retry'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=4}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={any=[{producer='compiler',outcome='retry_a'},{producer='compiler',outcome='retry_b'}]}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.retry_a={exit=75}\noutcomes.retry_b={exit=76}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    let report = explore_single_exit_gate_loop(&ritual, 4).unwrap();
    assert_eq!(report.expanded_pending_states, 4);
    assert_eq!(
        report
            .states
            .iter()
            .filter(|state| state.phase == LoopExecutionPhase::AwaitingResult)
            .count(),
        4
    );
}

#[test]
fn unsupported_value_gates_are_refused_before_exploration() {
    let unsupported = ritual(
        "name='unsupported'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.job]\ncommand=['job']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\ninput=[{from='project.capture',target='/in/capture',access='read'}]\nslots.result={kind='json',path='/out/result',shape={type='boolean'}}\noutcomes.ok={value='result',eq=true,slots=['result']}\noutcomes.retry={value='result',eq=false}\n[summon.publish_result]\ncommand=['publish']\nwhen={producer='job',outcome='ok'}\ninput=[{from='job.result',target='/in/result',access='read'}]",
    );
    assert_eq!(
        explore_single_exit_gate_loop(&unsupported, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(
            "value-selected outcomes are outside this slice"
        ))
    );
}

#[test]
fn downstream_detail_attempt_and_evidence_reads_are_refused() {
    let detail = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{producer='job',disposition='contract_failed',detail={code='slot_missing',slot='result'}}",
    );
    assert!(matches!(
        explore_single_exit_gate_loop(&detail, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(_))
    ));

    let attempt = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{producer='job',disposition='execution_failed',attempt={kind='timed_out'}}",
    );
    assert!(matches!(
        explore_single_exit_gate_loop(&attempt, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(_))
    ));

    let evidence = ritual(
        "name='evidence-consumer'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.job]\ncommand=['job']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\ninput=[{from='project.capture',target='/in/capture',access='read'}]\nslots.result={kind='file',path='/out/result'}\noutcomes.ok={exit=0,slots=['result']}\noutcomes.retry={exit=75}\n[summon.publish]\ncommand=['publish']\nwhen={producer='job',outcome='ok'}\ninput=[{evidence-from='job.result',target='/in/evidence',access='read'}]",
    );
    assert!(matches!(
        explore_single_exit_gate_loop(&evidence, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(_))
    ));
}

#[test]
fn two_admitted_consumers_settle_in_either_order_with_independent_failures() {
    let ritual = ritual(
        "name='fanout'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=2}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.notify]\ncommand=['notify']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    let report = explore_single_exit_gate_loop(&ritual, 2).unwrap();
    let admitted = BTreeSet::from([name("archive"), name("notify")]);
    let shipped = report
        .loop_terminal_states
        .iter()
        .find(|state| {
            state.visit == 1
                && state
                    .result
                    .as_ref()
                    .and_then(|result| result.outcome.as_ref())
                    == Some(&name("shipped"))
        })
        .unwrap();
    assert_eq!(shipped.admitted_consumers, admitted);
    assert!(!report.terminal_states.contains(shipped));

    let combinations: BTreeSet<_> = report
        .terminal_states
        .iter()
        .filter(|state| state.phase == LoopExecutionPhase::ConsumersComplete)
        .filter_map(|state| {
            let archive = state.settled_consumer_results.get(&name("archive"))?;
            let notify = state.settled_consumer_results.get(&name("notify"))?;
            Some((archive.disposition, notify.disposition))
        })
        .collect();
    assert_eq!(
        combinations,
        BTreeSet::from([
            (Disposition::Resolved, Disposition::Resolved),
            (Disposition::Resolved, Disposition::ExecutionFailed),
            (Disposition::ExecutionFailed, Disposition::Resolved),
            (Disposition::ExecutionFailed, Disposition::ExecutionFailed),
        ])
    );

    for (first, second) in [("archive", "notify"), ("notify", "archive")] {
        let middle = report
            .states
            .iter()
            .find(|state| {
                state.phase == LoopExecutionPhase::ConsumerPending
                    && state.pending_consumers == BTreeSet::from([name(second)])
                    && state.settled_consumer_results.contains_key(&name(first))
            })
            .unwrap();
        assert!(report.transitions.iter().any(|edge| {
            edge.from.phase == LoopExecutionPhase::ConsumerSettled
                && edge.from.current_consumer.as_ref() == Some(&name(first))
                && edge.to == *middle
        }));
        assert!(report.transitions.iter().any(|edge| {
            edge.from == *middle
                && edge.to.phase == LoopExecutionPhase::ConsumerSettled
                && edge.to.current_consumer.as_ref() == Some(&name(second))
        }));
    }
    let canonical = report
        .terminal_states
        .iter()
        .find(|state| {
            state.phase == LoopExecutionPhase::ConsumersComplete
                && state
                    .settled_consumer_results
                    .get(&name("archive"))
                    .is_some_and(|result| result.disposition == Disposition::Resolved)
                && state
                    .settled_consumer_results
                    .get(&name("notify"))
                    .is_some_and(|result| result.disposition == Disposition::Resolved)
        })
        .unwrap();
    for last in ["archive", "notify"] {
        assert!(report.transitions.iter().any(|edge| {
            edge.from.phase == LoopExecutionPhase::ConsumerSettled
                && edge.from.current_consumer.as_ref() == Some(&name(last))
                && edge.from.settled_consumer_results == canonical.settled_consumer_results
                && edge.to == *canonical
        }));
    }
}

#[test]
fn three_admitted_consumers_settle_in_multiple_orders() {
    let ritual = ritual(
        "name='three-way-fanout'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=2}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.notify]\ncommand=['notify']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.index]\ncommand=['index']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    let report = explore_single_exit_gate_loop(&ritual, 2).unwrap();
    let expected_names = BTreeSet::from([name("archive"), name("notify"), name("index")]);
    let shipped = report
        .loop_terminal_states
        .iter()
        .find(|state| {
            state.visit == 1
                && state
                    .result
                    .as_ref()
                    .and_then(|result| result.outcome.as_ref())
                    == Some(&name("shipped"))
        })
        .unwrap();
    assert_eq!(shipped.admitted_consumers, expected_names);
    let complete: Vec<_> = report
        .terminal_states
        .iter()
        .filter(|state| state.phase == LoopExecutionPhase::ConsumersComplete)
        .filter(|state| state.visit == 1)
        .filter(|state| state.settled_consumer_results.len() == 3)
        .collect();
    assert_eq!(complete.len(), 8);
    let all_resolved = complete
        .iter()
        .find(|state| {
            state
                .settled_consumer_results
                .values()
                .all(|result| result.disposition == Disposition::Resolved)
        })
        .unwrap();
    for last in ["archive", "notify", "index"] {
        assert!(report.transitions.iter().any(|edge| {
            edge.from.phase == LoopExecutionPhase::ConsumerSettled
                && edge.from.current_consumer.as_ref() == Some(&name(last))
                && edge.from.settled_consumer_results == all_resolved.settled_consumer_results
                && edge.to == **all_resolved
        }));
    }
}

#[test]
fn small_injected_state_limit_refuses_before_inserting_an_overflow_state() {
    let report = explore_single_exit_gate_loop_with_state_limit(&stateless_retry(), 3, 1);
    assert_eq!(
        report,
        Err(
            RestrictedLoopReachabilityError::AbstractStateLimitExceeded {
                limit: 1,
                existing: 1,
            }
        )
    );
}

#[test]
fn caller_cannot_raise_the_plan_state_ceiling() {
    assert_eq!(
        explore_single_exit_gate_loop_with_state_limit(
            &stateless_retry(),
            3,
            MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES + 1,
        ),
        Err(
            RestrictedLoopReachabilityError::RequestedStateLimitAboveMaximum {
                requested: MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES + 1,
                maximum: MAX_SINGLE_EXIT_LOOP_ABSTRACT_STATES,
            }
        )
    );
}

#[test]
fn small_injected_transition_limit_refuses_before_inserting_an_overflow_edge() {
    assert_eq!(
        explore_single_exit_gate_loop_with_limits(&stateless_retry(), 3, 100, 1),
        Err(
            RestrictedLoopReachabilityError::AbstractTransitionLimitExceeded {
                limit: 1,
                existing: 1,
            }
        )
    );
}

#[test]
fn caller_cannot_raise_the_staged_transition_ceiling() {
    assert_eq!(
        explore_single_exit_gate_loop_with_limits(
            &stateless_retry(),
            3,
            100,
            MAX_SINGLE_EXIT_LOOP_TRANSITIONS + 1,
        ),
        Err(
            RestrictedLoopReachabilityError::RequestedTransitionLimitAboveMaximum {
                requested: MAX_SINGLE_EXIT_LOOP_TRANSITIONS + 1,
                maximum: MAX_SINGLE_EXIT_LOOP_TRANSITIONS,
            }
        )
    );
}

#[test]
fn invocation_budget_and_authored_shape_obey_the_frozen_one_to_hundred_bounds() {
    assert_eq!(
        explore_single_exit_gate_loop(&stateless_retry(), 0),
        Err(RestrictedLoopReachabilityError::InvalidBudget)
    );
    assert_eq!(
        explore_single_exit_gate_loop(&with_round_bounds(stateless_retry(), 0, 3), 3),
        Err(RestrictedLoopReachabilityError::InvalidBudget)
    );
    assert_eq!(
        explore_single_exit_gate_loop(&with_round_bounds(stateless_retry(), 1, 101), 3),
        Err(RestrictedLoopReachabilityError::InvalidBudget)
    );
    assert_eq!(
        explore_single_exit_gate_loop(&with_round_bounds(stateless_retry(), 1, 100), 101),
        Err(RestrictedLoopReachabilityError::InvalidBudget)
    );
    assert!(
        explore_single_exit_gate_loop(&with_round_bounds(stateless_retry(), 1, 100), 100).is_ok()
    );
}

#[test]
fn overlapping_again_and_when_alternatives_are_refused_per_result() {
    let overlapping_again = stateless_retry_with(
        "{any=[{producer='job',outcome='retry'},{producer='job',disposition='resolved'}]}",
        "{producer='job',outcome='ok'}",
    );
    assert_eq!(
        explore_single_exit_gate_loop(&overlapping_again, 3),
        Err(RestrictedLoopReachabilityError::OverlappingAgainAlternatives)
    );

    let overlapping_when = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{any=[{producer='job',outcome='ok'},{producer='job',disposition='resolved'}]}",
    );
    assert_eq!(
        explore_single_exit_gate_loop(&overlapping_when, 3),
        Err(RestrictedLoopReachabilityError::OverlappingWhenAlternatives)
    );
}

#[test]
fn exhaustion_consumer_is_admitted_only_for_final_again_result() {
    let ritual = ritual(
        "name='exhaustion-route'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.escalate]\ncommand=['escalate']\nwhen={exhausted='compiler'}",
    );
    let report = explore_single_exit_gate_loop(&ritual, 3).unwrap();
    assert!(report.admitted_consumers.contains(&name("archive")));
    assert!(report.admitted_consumers.contains(&name("escalate")));

    assert!(report.visits.iter().any(|visit| {
        visit.visit == 1
            && visit.result.outcome.as_ref() == Some(&name("rebuild"))
            && visit.continues
            && visit.admitted_consumers.is_empty()
    }));
    assert!(report.visits.iter().any(|visit| {
        visit.result.outcome.as_ref() == Some(&name("shipped"))
            && visit.admitted_consumers == BTreeSet::from([name("archive")])
    }));
    assert!(report.visits.iter().any(|visit| {
        visit.visit == 3
            && visit.result.outcome.as_ref() == Some(&name("rebuild"))
            && visit.exhausts
            && visit.admitted_consumers == BTreeSet::from([name("escalate")])
    }));
    assert!(
        report
            .visits
            .iter()
            .filter(|visit| !visit.exhausts)
            .all(|visit| { !visit.admitted_consumers.contains(&name("escalate")) })
    );
    assert!(report.terminal_states.iter().any(|state| {
        state.phase == LoopExecutionPhase::ConsumersComplete
            && state.exhausted
            && state.visit == 3
            && state
                .result
                .as_ref()
                .and_then(|result| result.outcome.as_ref())
                == Some(&name("rebuild"))
            && state
                .settled_consumer_results
                .contains_key(&name("escalate"))
            && state.admitted_consumers == BTreeSet::from([name("escalate")])
    }));
}

#[test]
fn more_than_one_exhaustion_consumer_is_refused() {
    let multiple = ritual(
        "name='exhaustion-route'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.escalate]\ncommand=['escalate']\nwhen={exhausted='compiler'}\n[summon.report]\ncommand=['report']\nwhen={exhausted='compiler'}",
    );
    assert!(matches!(
        explore_single_exit_gate_loop(&multiple, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(_))
    ));
}

#[test]
fn unsupported_extra_consumer_is_refused() {
    let extra = ritual(
        "name='exhaustion-route'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]\n[summon.audit]\ncommand=['audit']\nwhen={producer='compiler',disposition='resolved'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    assert!(matches!(
        explore_single_exit_gate_loop(&extra, 3),
        Err(RestrictedLoopReachabilityError::UnsupportedConstruct(_))
    ));
}
