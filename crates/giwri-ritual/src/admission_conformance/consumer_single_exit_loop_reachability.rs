use crate::admission_reachability::{ExplorationLimits, Observations, ObservedState, Reachability};
use crate::consumer_ritual_validation::{Analysis, analyzed};
use giwri_domain::Disposition;
use giwri_grammar::{ConsumerRitual, JsonShape, Name};
use giwri_ritual::{
    ConsumerRefusalCode, MAX_SCOPE_STATES, MAX_SCOPE_TRANSITIONS, ResultAlphabets,
    ValidatedConsumerRitual, derive_result_alphabets,
};
use std::collections::BTreeSet;

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn ritual(text: &str) -> ConsumerRitual {
    let value: toml::Value =
        toml::from_str(&format!("default-runtime='local'\n{text}\n[runtime.local]")).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

fn refusal(ritual: &ConsumerRitual) -> Option<ConsumerRefusalCode> {
    ValidatedConsumerRitual::validate(ritual.clone())
        .err()
        .map(|refusal| refusal.code())
}

fn analysis_of(ritual: &ConsumerRitual) -> (Analysis, ResultAlphabets) {
    let (_, analysis) = analyzed(ritual, derive_result_alphabets).unwrap();
    (analysis, derive_result_alphabets(ritual).unwrap())
}

/// Every reachable state of the loop entered at `entry`, and of the root.
fn explore(ritual: &ConsumerRitual, entry: &str) -> (Observations, Observations) {
    let (analysis, alphabets) = analysis_of(ritual);
    let reachability = Reachability::of_ritual(
        &analysis.model,
        &analysis.model.derived,
        ExplorationLimits::default(),
    )
    .unwrap();
    (
        reachability.observe(Some(entry), &alphabets.derived),
        reachability.observe(None, &alphabets.derived),
    )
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
// Visits are abstracted by first or later and final or not (plan §7.1), so
// "visit 2 continues" is a later, non-final visit, and "visit 3 exhausts" is a
// later, final one.
#[test]
fn compiled_stateless_retry_loop_reaches_the_spike_publisher_case() {
    let ritual = stateless_retry();
    assert_eq!(refusal(&ritual), None);
    let (job, root) = explore(&ritual, "job");
    for status in ["resolved", "execution_failed"] {
        assert!(
            root.terminal().any(|state| {
                state.is("job", "resolved ok") && state.is("publish_result", status)
            })
        );
    }
    assert!(root.moves(
        |state| state.is("publish_result", "pending"),
        |state| state.is("publish_result", "resolved"),
    ));
    // The loop's own terminal admits the publisher without being terminal.
    assert!(root.moves(
        |state| state.is("job", "resolved ok") && !state.nodes.contains_key("publish_result"),
        |state| state.is("publish_result", "pending"),
    ));
    assert!(job.states.iter().any(|state| {
        !state.first && !state.last && state.is("job", "resolved retry") && state.continues
    }));
    assert!(job.states.iter().any(|state| {
        !state.first
            && state.last
            && state.is("job", "resolved retry")
            && !state.continues
            && state.exhausted
            && state.is("exhausted:job", "resolved")
    }));
    assert!(
        root.states
            .iter()
            .any(|state| state.nodes.contains_key("exhausted:job"))
    );
    // Both the first visit and a later one start pending.
    for first in [true, false] {
        assert!(
            job.states
                .iter()
                .any(|state| state.first == first && state.is("job", "pending"))
        );
    }
    assert!(job.moves(
        |state| state.first && state.is("job", "pending"),
        |state| state.first && state.is("job", "resolved retry") && state.continues,
    ));
    assert!(job.terminal().any(|state| state.is("job", "resolved ok")));
    for status in ["resolved ok", "execution_failed", "contract_failed"] {
        assert!(
            job.terminal()
                .any(|state| state.is("job", status) && !state.continues && !state.exhausted)
        );
    }
    let settled: BTreeSet<_> = derive_result_alphabets(&ritual).unwrap().derived[&name("job")]
        .iter()
        .map(|result| result.disposition)
        .collect();
    assert_eq!(
        settled,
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
    assert_eq!(refusal(&renamed), None);
    let (compiler, root) = explore(&renamed, "compiler");
    assert!(compiler.states.iter().any(|state| {
        !state.first && state.last && state.is("compiler", "resolved rebuild") && state.exhausted
    }));
    let shipped = derive_result_alphabets(&renamed).unwrap().derived[&name("compiler")]
        .iter()
        .find(|result| result.labels.contains(&name("shipped")))
        .cloned()
        .unwrap();
    assert!(shipped.slots.contains(&name("bundle")));
    // Exhaustion admits nothing.
    assert!(
        root.states
            .iter()
            .filter(|state| state.nodes.contains_key("exhausted:compiler"))
            .all(|state| state.is("compiler", "resolved rebuild")
                && !state.nodes.contains_key("archive"))
    );
    assert!(compiler.moves(
        |state| state.first && state.is("compiler", "pending"),
        |state| state.first && state.continues && state.is("compiler", "resolved rebuild"),
    ));
    assert!(compiler.states.iter().any(|state| {
        state.first && !state.exhausted && state.is("compiler", "resolved shipped")
    }));
    assert!(root.moves(
        |state| state.is("compiler", "resolved shipped") && !state.nodes.contains_key("archive"),
        |state| state.is("compiler", "resolved shipped") && state.is("archive", "pending"),
    ));
}

#[test]
fn multiple_continuing_outcomes_expand_each_visit_state_once() {
    let ritual = ritual(
        "name='multi-retry'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=4}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={any=[{producer='compiler',outcome='retry_a'},{producer='compiler',outcome='retry_b'}]}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.retry_a={exit=75}\noutcomes.retry_b={exit=76}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]",
    );
    assert_eq!(refusal(&ritual), None);
    let (compiler, _) = explore(&ritual, "compiler");
    // One pending state per kind of visit: first or later, final or not. Two
    // continuing outcomes do not multiply them.
    let pending: Vec<_> = compiler
        .states
        .iter()
        .filter(|state| state.is("compiler", "pending"))
        .collect();
    assert_eq!(pending.len(), 4);
    assert_eq!(pending.iter().collect::<BTreeSet<_>>().len(), 4);
    for label in ["resolved retry_a", "resolved retry_b"] {
        assert!(
            compiler
                .states
                .iter()
                .any(|state| state.is("compiler", label) && state.continues)
        );
    }
}

#[test]
fn unsupported_value_gates_are_refused_before_exploration() {
    let unsupported = ritual(
        "name='unsupported'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.job]\ncommand=['job']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\ninput=[{from='project.capture',target='/in/capture',access='read'}]\nslots.result={kind='json',path='/out/result',shape={type='boolean'}}\noutcomes.ok={value='result',eq=true,slots=['result']}\noutcomes.retry={value='result',eq=false}\n[summon.publish_result]\ncommand=['publish']\nwhen={producer='job',outcome='ok'}\ninput=[{from='job.result',target='/in/result',access='read'}]",
    );
    assert_eq!(
        refusal(&unsupported),
        Some(ConsumerRefusalCode::InvalidGate)
    );
}

#[test]
fn downstream_detail_attempt_and_evidence_reads_are_refused() {
    // Each names a failed job and also requires a value only `ok` supplies.
    let detail = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{producer='job',disposition='contract_failed',detail={code='slot_missing',slot='result'}}",
    );
    let attempt = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{producer='job',disposition='execution_failed',attempt={kind='timed_out'}}",
    );
    let evidence = ritual(
        "name='evidence-consumer'\nentries=['job']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.job]\ncommand=['job']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\ninput=[{from='project.capture',target='/in/capture',access='read'}]\nslots.result={kind='file',path='/out/result'}\noutcomes.ok={exit=0,slots=['result']}\noutcomes.retry={exit=75}\n[summon.publish]\ncommand=['publish']\nwhen={producer='job',outcome='ok'}\ninput=[{evidence-from='job.result',target='/in/evidence',access='read'}]",
    );
    for ritual in [detail, attempt, evidence] {
        assert_eq!(
            refusal(&ritual),
            Some(ConsumerRefusalCode::UnsatisfiableAdmission)
        );
    }
}

fn fan_out(consumers: &[&str]) -> ConsumerRitual {
    use std::fmt::Write as _;
    let mut text = "name='fanout'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=2}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n".to_owned();
    for consumer in consumers {
        write!(
            text,
            "[summon.{consumer}]\ncommand=['{consumer}']\nwhen={{producer='compiler',outcome='shipped'}}\ninput=[{{from='compiler.bundle',target='/in/bundle',access='read'}}]\n"
        )
        .unwrap();
    }
    ritual(&text)
}

/// How each consumer ended in the root's terminal states after `shipped`.
fn settlements(root: &Observations, consumers: &[&str]) -> BTreeSet<Vec<String>> {
    root.terminal()
        .filter(|state| state.is("compiler", "resolved shipped"))
        .map(|state| {
            consumers
                .iter()
                .map(|consumer| state.nodes[*consumer].clone())
                .collect()
        })
        .collect()
}

fn settled(state: &ObservedState, node: &str) -> bool {
    state.is(node, "resolved") || state.is(node, "execution_failed")
}

#[test]
fn two_admitted_consumers_settle_in_either_order_with_independent_failures() {
    let consumers = ["archive", "notify"];
    let ritual = fan_out(&consumers);
    assert_eq!(refusal(&ritual), None);
    let (_, root) = explore(&ritual, "compiler");
    let statuses = ["resolved", "execution_failed"].map(str::to_owned);
    let expected: BTreeSet<Vec<String>> = statuses
        .iter()
        .flat_map(|first| {
            statuses
                .iter()
                .map(move |second| vec![first.clone(), second.clone()])
        })
        .collect();
    assert_eq!(settlements(&root, &consumers), expected);
    for (first, second) in [("archive", "notify"), ("notify", "archive")] {
        assert!(root.moves(
            |state| state.is(first, "pending") && state.is(second, "pending"),
            |state| settled(state, first) && state.is(second, "pending"),
        ));
        assert!(root.moves(
            |state| settled(state, first) && state.is(second, "pending"),
            |state| settled(state, first) && settled(state, second),
        ));
        // Either consumer may be the last to settle.
        assert!(root.moves(
            |state| state.is(first, "resolved") && state.is(second, "pending"),
            |state| state.is(first, "resolved") && state.is(second, "resolved"),
        ));
    }
}

#[test]
fn three_admitted_consumers_settle_in_multiple_orders() {
    let consumers = ["archive", "notify", "index"];
    let ritual = fan_out(&consumers);
    assert_eq!(refusal(&ritual), None);
    let (_, root) = explore(&ritual, "compiler");
    assert_eq!(settlements(&root, &consumers).len(), 8);
    for last in consumers {
        assert!(root.moves(
            |state| consumers.iter().all(|consumer| state.is(
                consumer,
                if *consumer == last {
                    "pending"
                } else {
                    "resolved"
                }
            )),
            |state| {
                consumers
                    .iter()
                    .all(|consumer| state.is(consumer, "resolved"))
            },
        ));
    }
}

fn limited(states: usize, transitions: usize) -> Option<ConsumerRefusalCode> {
    let (analysis, _) = analysis_of(&stateless_retry());
    Reachability::of_ritual(
        &analysis.model,
        &analysis.model.derived,
        ExplorationLimits::lowered(states, transitions).unwrap(),
    )
    .err()
    .map(|refusal| refusal.code())
}

#[test]
fn small_injected_state_limit_refuses_before_inserting_an_overflow_state() {
    assert_eq!(
        limited(1, 100),
        Some(ConsumerRefusalCode::StateSpaceTooLarge)
    );
    assert_eq!(
        limited(4, 100),
        Some(ConsumerRefusalCode::StateSpaceTooLarge)
    );
    assert_eq!(limited(100, 1_000), None);
}

#[test]
fn caller_cannot_raise_the_plan_state_ceiling() {
    assert_eq!(MAX_SCOPE_STATES, 100_000);
    assert_eq!(ExplorationLimits::lowered(MAX_SCOPE_STATES + 1, 1), None);
}

#[test]
fn small_injected_transition_limit_refuses_before_inserting_an_overflow_edge() {
    assert_eq!(
        limited(100, 1),
        Some(ConsumerRefusalCode::StateSpaceTooLarge)
    );
}

#[test]
fn caller_cannot_raise_the_staged_transition_ceiling() {
    assert_eq!(MAX_SCOPE_TRANSITIONS, 1_000_000);
    assert_eq!(
        ExplorationLimits::lowered(1, MAX_SCOPE_TRANSITIONS + 1),
        None
    );
}

// An invocation's own value is checked when a Ritual is invoked, so static
// validation sees only the authored shape.
#[test]
fn invocation_budget_and_authored_shape_obey_the_frozen_one_to_hundred_bounds() {
    for (min, max) in [(0, 3), (1, 101)] {
        assert_eq!(
            refusal(&with_round_bounds(stateless_retry(), min, max)),
            Some(ConsumerRefusalCode::InvalidLoopBudget)
        );
    }
    assert_eq!(refusal(&with_round_bounds(stateless_retry(), 1, 100)), None);
}

#[test]
fn overlapping_again_and_when_alternatives_are_refused_per_result() {
    let overlapping_again = stateless_retry_with(
        "{any=[{producer='job',outcome='retry'},{producer='job',disposition='resolved'}]}",
        "{producer='job',outcome='ok'}",
    );
    let (analysis, _) = analysis_of(&overlapping_again);
    assert!(analysis.findings.refusals.iter().any(|refusal| {
        refusal.code() == ConsumerRefusalCode::NonExclusiveAlternatives
            && refusal.location() == "ritual.summon.job.again"
    }));
    assert!(refusal(&overlapping_again).is_some());

    let overlapping_when = stateless_retry_with(
        "{producer='job',outcome='retry'}",
        "{any=[{producer='job',outcome='ok'},{producer='job',disposition='resolved'}]}",
    );
    assert_eq!(
        refusal(&overlapping_when),
        Some(ConsumerRefusalCode::NonExclusiveAlternatives)
    );
}

const EXHAUSTION_ROUTE: &str = "name='exhaustion-route'\nentries=['compiler']\n[argument.visit_limit]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.compiler]\ncommand=['compile']\nmax_visits={from='invocation.visit_limit'}\nagain={producer='compiler',outcome='rebuild'}\ninput=[{from='project.capture',target='/in/source',access='read'}]\nslots.bundle={kind='file',path='/out/bundle'}\noutcomes.shipped={exit=0,slots=['bundle']}\noutcomes.rebuild={exit=75}\n[summon.archive]\ncommand=['archive']\nwhen={producer='compiler',outcome='shipped'}\ninput=[{from='compiler.bundle',target='/in/bundle',access='read'}]";

#[test]
fn exhaustion_consumer_is_admitted_only_for_final_again_result() {
    let ritual = ritual(&format!(
        "{EXHAUSTION_ROUTE}\n[summon.escalate]\ncommand=['escalate']\nwhen={{exhausted='compiler'}}"
    ));
    assert_eq!(refusal(&ritual), None);
    let (compiler, root) = explore(&ritual, "compiler");
    assert!(compiler.states.iter().any(|state| {
        state.first && state.is("compiler", "resolved rebuild") && state.continues
    }));
    // The exhaustion is settled exactly on a final visit that asks for another.
    for state in &compiler.states {
        assert_eq!(
            state.nodes.contains_key("exhausted:compiler"),
            state.last && state.is("compiler", "resolved rebuild")
        );
    }
    for state in &root.states {
        if state.nodes.contains_key("escalate") {
            assert!(state.is("exhausted:compiler", "resolved"));
            assert!(state.is("compiler", "resolved rebuild"));
            assert!(!state.nodes.contains_key("archive"));
        }
        if state.nodes.contains_key("archive") {
            assert!(state.is("compiler", "resolved shipped"));
        }
    }
    for (consumer, result) in [
        ("archive", "resolved shipped"),
        ("escalate", "resolved rebuild"),
    ] {
        assert!(
            root.terminal()
                .any(|state| state.is("compiler", result) && settled(state, consumer))
        );
    }
}

// The staged explorer refused the next two as outside its subset. The reference
// model accepts both (admission-model/tests/staged_loop_specimens.rs).
#[test]
fn several_exhaustion_consumers_are_accepted() {
    let multiple = ritual(&format!(
        "{EXHAUSTION_ROUTE}\n[summon.escalate]\ncommand=['escalate']\nwhen={{exhausted='compiler'}}\n[summon.report]\ncommand=['report']\nwhen={{exhausted='compiler'}}"
    ));
    assert_eq!(refusal(&multiple), None);
    let (_, root) = explore(&multiple, "compiler");
    assert!(
        root.terminal()
            .any(|state| settled(state, "escalate") && settled(state, "report"))
    );
}

#[test]
fn a_consumer_of_the_resolved_disposition_is_accepted() {
    let extra = ritual(&format!(
        "{EXHAUSTION_ROUTE}\n[summon.audit]\ncommand=['audit']\nwhen={{producer='compiler',disposition='resolved'}}\ninput=[{{from='compiler.bundle',target='/in/bundle',access='read'}}]"
    ));
    assert_eq!(refusal(&extra), None);
    let (_, root) = explore(&extra, "compiler");
    for state in &root.states {
        assert!(!state.nodes.contains_key("audit") || state.is("compiler", "resolved shipped"));
    }
}

#[test]
fn the_root_scope_is_limited_like_a_loop() {
    let (analysis, _) = analysis_of(&fan_out(&["x", "y", "z"]));
    let refusal = Reachability::of_ritual(
        &analysis.model,
        &analysis.model.derived,
        ExplorationLimits::lowered(60, 10_000).unwrap(),
    )
    .err()
    .unwrap();
    assert_eq!(refusal.code(), ConsumerRefusalCode::StateSpaceTooLarge);
    assert_eq!(refusal.location(), "ritual");
}

#[test]
fn a_stop_cancels_a_running_member() {
    let ritual = ritual(
        "name='stopped'\nentries=['start']\n[summon.start]\ncommand=['start']\n[summon.one]\ncommand=['one']\nafter=['start']\noutcomes.pass={exit=0}\noutcomes.fail={exit=1}\n[summon.two]\ncommand=['two']\nafter=['start']\noutcomes.pass={exit=0}\noutcomes.fail={exit=1}\n[group.both]\nmembers=['one','two']\nfail-fast={stop-on=['fail',{disposition='execution_failed'},{disposition='contract_failed'}]}\noutcomes.pass={all='pass'}\noutcomes.fail='stopped'",
    );
    assert_eq!(refusal(&ritual), None);
    let (analysis, alphabets) = analysis_of(&ritual);
    let root = Reachability::of_ritual(
        &analysis.model,
        &analysis.model.derived,
        ExplorationLimits::default(),
    )
    .unwrap()
    .observe(None, &alphabets.derived);
    assert!(root.states.iter().any(|state| {
        state.is("one", "resolved fail")
            && state.is("two", "cancelled")
            && state.is("both", "resolved fail")
    }));
    assert!(
        !root
            .states
            .iter()
            .any(|state| state.is("one", "cancelled") && state.is("two", "cancelled"))
    );
}

#[test]
fn what_a_loop_reads_from_outside_counts_toward_its_limit() {
    let ritual = ritual(
        "name='outside'\nentries=['prep']\n[argument.rounds]\nkind='json'\nshape={type='integer',min=1,max=3}\n[summon.prep]\ncommand=['prep']\noutcomes.deep={exit=0}\noutcomes.quick={exit=1}\n[summon.job]\ncommand=['job']\nafter=['prep']\nmax_visits={from='invocation.rounds'}\nagain={producer='job',outcome='retry'}\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[summon.extra]\ncommand=['extra']\nwhen={all=[{producer='job',outcome='retry'},{producer='prep',outcome='deep'}]}",
    );
    assert_eq!(refusal(&ritual), None);
    let (analysis, _) = analysis_of(&ritual);
    let refusal = Reachability::of_ritual(
        &analysis.model,
        &analysis.model.derived,
        ExplorationLimits::lowered(4, 1_000).unwrap(),
    )
    .err()
    .unwrap();
    assert_eq!(refusal.location(), "ritual.summon.job");
}
