//! The scheduler driven to quiescence over real validated plans, with each
//! Activation's result supplied by an oracle. Every expectation below is the
//! reference model's (`spikes/admission-model`, `rev8_3`) reading of the
//! same Ritual; the names and visit counts are the ones the real-binary
//! conformance tests assert.

use super::*;
use giwri_domain::RecordKind;
use giwri_grammar::ConsumerRitualDocument;
use giwri_ritual::ValidatedConsumerRitual;

fn name(text: &str) -> Name {
    Name::new(text).unwrap()
}

fn plan(text: &str) -> ConsumerExecutionPlan {
    let document = ConsumerRitualDocument::parse(text).expect("the specimen parses");
    ValidatedConsumerRitual::validate(document.into_plain().unwrap())
        .expect("the specimen validates")
        .execution_plan()
        .clone()
}

fn resolved(labels: &[&str], slots: &[&str]) -> SettledResult {
    SettledResult {
        labels: Some(labels.iter().map(|label| name(label)).collect()),
        slots: slots.iter().map(|slot| name(slot)).collect(),
        ..SettledResult::recorded(None)
    }
}

fn failed(disposition: Disposition) -> SettledResult {
    SettledResult::failed(disposition)
}

/// One admitted Activation, as the trace reports it.
#[derive(Debug, Clone)]
struct Admitted {
    id: RecordId,
    name: String,
    ordinal: u32,
    admission: PlannedAdmission,
}

struct Run {
    plan: ConsumerExecutionPlan,
    budgets: Vec<u32>,
    facts: AdmissionProjection,
    admitted: Vec<Admitted>,
    stops: usize,
    exhaustions: usize,
}

impl Run {
    /// The derived frontier's leaf counts, as a run reports them:
    /// (successes, failures with exhausted and blocked, active).
    fn leaves(&self) -> (usize, usize, usize) {
        let frontier = ConsumerScheduler::new(&self.plan, self.budgets.clone())
            .unwrap()
            .frontier(&self.facts, &HashSet::new())
            .unwrap();
        let successes = frontier.leaves_of(LeafClass::Success);
        (
            successes,
            frontier.leaves.len() - successes,
            frontier.claimants_of(ClaimantClass::Active),
        )
    }

    fn count(&self, node: &str) -> usize {
        self.admitted
            .iter()
            .filter(|item| item.name == node)
            .count()
    }

    fn of(&self, node: &str, ordinal: u32) -> &Admitted {
        self.admitted
            .iter()
            .find(|item| item.name == node && item.ordinal == ordinal)
            .unwrap_or_else(|| panic!("{node} visit {ordinal} was not admitted"))
    }
}

fn family(decision: &ConsumerDecision) -> RecordKind {
    match decision {
        ConsumerDecision::Admit(_) => RecordKind::Activation,
        ConsumerDecision::Expand(_) => RecordKind::ExpansionInstance,
        ConsumerDecision::Exhaust { .. } => RecordKind::Exhaustion,
        ConsumerDecision::Cohort { .. } => RecordKind::GroupResult,
        ConsumerDecision::Stop { .. } => RecordKind::GroupStop,
    }
}

/// Drive the step to quiescence. Pending Activations settle one at a time,
/// in admission order, so the trace is the `--max-in-flight 1` schedule; a
/// stopped group's unsettled members settle `cancelled`.
fn run(text: &str, budgets: &[u32], oracle: impl Fn(&str, u32) -> SettledResult) -> Run {
    run_until(text, budgets, |node, ordinal| Some(oracle(node, ordinal)))
}

/// The same, stopping with the first Activation the oracle leaves
/// unsettled (`None`) still pending, as an interrupted run leaves it.
fn run_until(
    text: &str,
    budgets: &[u32],
    oracle: impl Fn(&str, u32) -> Option<SettledResult>,
) -> Run {
    let plan = plan(text);
    let mut facts = AdmissionProjection::default();
    let mut admitted: Vec<Admitted> = Vec::new();
    let (mut stops, mut exhaustions) = (0, 0);
    let mut stopped_members: HashSet<RecordId> = HashSet::new();
    loop {
        let scheduler = ConsumerScheduler::new(&plan, budgets.to_vec()).unwrap();
        let decisions = scheduler.decide(&facts).unwrap();
        for decision in &decisions {
            let id = RecordId::generate(family(decision));
            match decision {
                ConsumerDecision::Stop {
                    node,
                    scope,
                    anchors,
                } => {
                    stops += 1;
                    for member in admitted.iter().filter(|item| {
                        let member = &plan.nodes()[item.admission.node];
                        let site = member
                            .template_of
                            .and_then(|site| plan.nodes()[site].group_of);
                        (member.group_of == Some(*node) || site == Some(*node))
                            && item.admission.scope == *scope
                            && item.admission.anchors == *anchors
                    }) {
                        stopped_members.insert(member.id);
                    }
                    facts.record_stop(*node, scope.clone(), anchors.clone());
                }
                // The labels a site's oracle answers are its members' keys.
                ConsumerDecision::Expand(admission) => {
                    let ordinal = admission.scope.last().map_or(0, |visit| visit.1);
                    let site = plan.nodes()[admission.node].name.to_string();
                    let answer = oracle(&site, ordinal).expect("a site settles at once");
                    let occurrences: Vec<RecordId> = answer
                        .labels
                        .iter()
                        .flatten()
                        .map(|_| RecordId::generate(RecordKind::MappedOccurrence))
                        .collect();
                    let result = SettledResult {
                        labels: None,
                        ..answer
                    };
                    let fact = admission.expansion_fact(result, occurrences);
                    facts.insert(id, fact).unwrap();
                }
                ConsumerDecision::Admit(admission) => admitted.push(Admitted {
                    id,
                    name: plan.nodes()[admission.node].name.to_string(),
                    ordinal: admission.scope.last().map_or(0, |visit| visit.1),
                    admission: admission.clone(),
                }),
                ConsumerDecision::Exhaust { .. } => exhaustions += 1,
                ConsumerDecision::Cohort { .. } => {}
            }
            if let Some(fact) = decision.fact(&plan) {
                facts.insert(id, fact).unwrap();
            }
        }
        let pending = admitted
            .iter()
            .find(|item| facts.fact(item.id).unwrap().result.is_none())
            .cloned();
        match pending {
            Some(item) => {
                let result = if stopped_members.contains(&item.id) {
                    Some(failed(Disposition::Cancelled))
                } else {
                    oracle(&item.name, item.ordinal)
                };
                let Some(result) = result else { break };
                facts.settle(item.id, result).unwrap();
            }
            None if decisions.is_empty() => break,
            None => {}
        }
    }
    Run {
        plan,
        budgets: budgets.to_vec(),
        facts,
        admitted,
        stops,
        exhaustions,
    }
}

const FAN_OUT: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "fanout"
entries = ["producer"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.producer]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.first]
command = ["true"]
input = [{ from = "producer.value", target = "/in/value", access = "read" }]
[ritual.summon.second]
command = ["true"]
input = [{ from = "producer.value", target = "/in/value", access = "read" }]
"#
);

#[test]
fn consumers_pull_one_producer_without_routing() {
    let run = run(FAN_OUT, &[], |_, _| resolved(&[], &["value"]));
    for node in ["producer", "first", "second"] {
        assert_eq!(run.count(node), 1, "{node}");
    }
    let producer = run.of("producer", 0).id;
    let first = run.of("first", 0);
    assert_eq!(first.admission.anchors, vec![producer]);
    assert_eq!(first.admission.kind, AdmissionKind::When);
    assert_eq!(
        first.admission.inputs,
        vec![PinnedInput::Fact {
            fact: producer,
            resolution: InputResolution::SameVisit,
            guard: None,
        }]
    );
    assert_eq!(run.leaves(), (2, 0, 0));
}

#[test]
fn a_producer_without_the_slot_blocks_a_required_reader() {
    let run = run(FAN_OUT, &[], |_, _| resolved(&[], &[]));
    assert_eq!(run.count("first"), 0);
    assert_eq!(run.leaves(), (1, 0, 0));
    let failed_run = self::run(FAN_OUT, &[], |_, _| failed(Disposition::ExecutionFailed));
    assert_eq!(failed_run.count("first"), 0);
    assert_eq!(failed_run.leaves(), (0, 1, 0));
}

const CLAIMED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "claimed"
entries = ["gate"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.gate]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.diagnose]
command = ["true"]
when = { producer = "gate", outcome = "fail" }
input = [{ from = "gate.report", target = "/in/report", access = "read" }]
"#
);

#[test]
fn an_outcome_admits_only_its_consumer() {
    let fail = run(CLAIMED, &[], |node, _| {
        if node == "gate" {
            resolved(&["fail"], &["report"])
        } else {
            resolved(&[], &[])
        }
    });
    assert_eq!(fail.count("diagnose"), 1);
    assert_eq!(fail.leaves(), (1, 0, 0));
    let pass = run(CLAIMED, &[], |_, _| resolved(&["pass"], &["report"]));
    assert_eq!(pass.count("diagnose"), 0);
    assert_eq!(pass.leaves(), (1, 0, 0));
}

const QUORUM: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "quorum"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.one]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.two]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.summon.three]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.approve = { exit = 0 }
outcomes.changes = { exit = 1 }
[ritual.group.reviewers]
members = ["one", "two", "three"]
outcomes.approve = { at-least = 2, of = "approve" }
outcomes.changes = { fewer-than = 2, of = "approve" }
[ritual.summon.accept]
command = ["true"]
when = { producer = "reviewers", outcome = "approve" }
[ritual.summon.revise]
command = ["true"]
when = { producer = "reviewers", outcome = "changes" }
"#
);

#[test]
fn a_quorum_counts_a_failed_member_and_selects_one_outcome() {
    let run = run(QUORUM, &[], |node, _| match node {
        "seed" => resolved(&[], &["value"]),
        "three" => failed(Disposition::ExecutionFailed),
        _ => resolved(&["approve"], &[]),
    });
    assert_eq!(run.count("accept"), 1);
    assert_eq!(run.count("revise"), 0);
    let group = run
        .facts
        .ids()
        .iter()
        .copied()
        .find(|id| run.facts.fact(*id).unwrap().family == FactFamily::Group)
        .unwrap();
    assert_eq!(run.facts.fact(group).unwrap().reads.len(), 3);
    assert_eq!(run.of("accept", 0).admission.anchors, vec![group]);
    assert_eq!(run.leaves(), (1, 0, 0));
}

const FAIL_FAST: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "fail-fast"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.a]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.b]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.note = { path = "/out/note", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.group.suites]
members = ["a", "b"]
fail-fast = { stop-on = ["fail"] }
outcomes.ok = { all = "pass" }
outcomes.stopped = "stopped"
[ritual.summon.report]
command = ["true"]
when = { producer = "suites", outcome = "stopped" }
input = [{ from = "b.note", target = "/in/note", access = "read", optional = true }]
[ritual.summon.ship]
command = ["true"]
when = { producer = "suites", outcome = "ok" }
"#
);

#[test]
fn a_fail_fast_stop_settles_the_group_stopped_once() {
    let stopped = run(FAIL_FAST, &[], |node, _| match node {
        "seed" => resolved(&[], &["value"]),
        _ => resolved(&["fail"], &["note"]),
    });
    assert_eq!(stopped.stops, 1);
    assert_eq!(stopped.count("report"), 1);
    // `b` was queued when `a` stopped the group: its cancellation has no
    // slot, so the optional read is a proven absence, not a partial value.
    assert_eq!(
        stopped.of("report", 0).admission.inputs,
        vec![PinnedInput::Absent { guard: None }]
    );
    assert_eq!(stopped.count("ship"), 0);
    let passing = run(FAIL_FAST, &[], |node, _| match node {
        "seed" => resolved(&[], &["value"]),
        _ => resolved(&["pass"], &[]),
    });
    assert_eq!(passing.stops, 0);
    assert_eq!(passing.count("ship"), 1);
}

const RETRY: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "retry"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 3
[ritual.summon.attempt]
command = ["true"]
max_visits = { from = "invocation.limit" }
again = { producer = "attempt", outcome = "retry" }
input = [
  { from = "attempt.iteration.number", env = "ROUND" },
  { from = "attempt.iteration.max_visits", env = "LIMIT" },
]
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
[ritual.summon.done]
command = ["true"]
when = { any = [{ producer = "attempt", outcome = "ok" }, { exhausted = "attempt" }] }
"#
);

#[test]
fn a_stateless_retry_advances_the_visit_until_it_succeeds() {
    let run = run(RETRY, &[3], |node, ordinal| match (node, ordinal) {
        ("attempt", 1) => resolved(&["retry"], &[]),
        _ => resolved(&["ok"], &[]),
    });
    assert_eq!(run.count("attempt"), 2);
    assert_eq!(run.count("done"), 1);
    assert_eq!(run.exhaustions, 0);
    let first = run.of("attempt", 1);
    let second = run.of("attempt", 2);
    assert_eq!(first.admission.kind, AdmissionKind::FirstVisit);
    assert_eq!(second.admission.kind, AdmissionKind::Again);
    assert_eq!(second.admission.anchors, vec![first.id]);
    assert_eq!(
        second.admission.inputs,
        vec![
            PinnedInput::VisitNumber {
                number: 2,
                visit: second.admission.scope.clone(),
            },
            PinnedInput::VisitLimit(3),
        ]
    );
    assert_eq!(run.leaves(), (1, 0, 0));
}

#[test]
fn a_held_again_on_the_final_visit_records_one_exhaustion() {
    let run = run(RETRY, &[2], |_, _| resolved(&["retry"], &[]));
    assert_eq!(run.count("attempt"), 2);
    assert_eq!(run.exhaustions, 1);
    assert_eq!(run.count("done"), 1);
    let exhaustion = run
        .facts
        .ids()
        .iter()
        .copied()
        .find(|id| run.facts.fact(*id).unwrap().family == FactFamily::Exhaustion)
        .unwrap();
    assert_eq!(
        run.facts.fact(exhaustion).unwrap().anchors,
        vec![run.of("attempt", 2).id]
    );
    assert_eq!(run.leaves(), (1, 0, 0));
}

const REVENANCE: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "conditional-revenance"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 3, max = 3 }
default = 3
[ritual.summon.classify]
command = ["true"]
max_visits = { from = "invocation.limit" }
again = { producer = "join", outcome = "again" }
input = [{ from = "classify.iteration.number", env = "ROUND" }]
outcomes.auth = { exit = 0 }
outcomes.api = { exit = 1 }
[ritual.summon.auth]
command = ["true"]
when = { producer = "classify", outcome = "auth" }
input = [{ from = "classify.iteration.number", env = "ROUND" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.api]
command = ["true"]
when = { producer = "classify", outcome = "api" }
input = [{ from = "classify.iteration.number", env = "ROUND" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "classify.iteration.number", env = "ROUND" },
  { from = "auth.report", target = "/in/auth", access = "read", when = { producer = "classify", outcome = "auth" } },
  { from = "api.report", target = "/in/api", access = "read", when = { producer = "classify", outcome = "api" } },
]
outcomes.again = { exit = 0 }
outcomes.done = { exit = 1 }
[ritual.summon.done]
command = ["true"]
when = { producer = "join", outcome = "done" }
"#
);

#[test]
fn a_guarded_join_reads_only_the_current_selected_branch_across_visits() {
    let run = run(REVENANCE, &[3], |node, ordinal| match (node, ordinal) {
        ("classify", 2) => resolved(&["api"], &[]),
        ("classify", _) => resolved(&["auth"], &[]),
        ("auth" | "api", _) => resolved(&[], &["report"]),
        ("join", 3) => resolved(&["done"], &[]),
        ("join", _) => resolved(&["again"], &[]),
        _ => resolved(&[], &[]),
    });
    for (node, count) in [
        ("classify", 3),
        ("auth", 2),
        ("api", 1),
        ("join", 3),
        ("done", 1),
    ] {
        assert_eq!(run.count(node), count, "{node}");
    }
    // Visit 2: the auth report of visit 1 is not read; the absence is proven
    // by visit 2's own classifier.
    let classify = run.of("classify", 2).id;
    let join = run.of("join", 2);
    assert_eq!(
        join.admission.inputs[1],
        PinnedInput::Absent {
            guard: Some(GuardProof {
                classifier: classify,
                label: name("auth"),
                selected: false,
            }),
        }
    );
    assert_eq!(
        join.admission.inputs[2],
        PinnedInput::Fact {
            fact: run.of("api", 2).id,
            resolution: InputResolution::SameVisit,
            guard: Some(GuardProof {
                classifier: classify,
                label: name("api"),
                selected: true,
            }),
        }
    );
    assert!(matches!(
        join.admission.inputs[0],
        PinnedInput::VisitNumber { number: 2, .. }
    ));
    assert_eq!(run.of("classify", 3).admission.anchors, vec![join.id]);
    assert_eq!(run.leaves(), (1, 0, 0));
}

#[test]
fn a_failed_classifier_admits_no_guarded_reader() {
    let run = run(REVENANCE, &[3], |node, _| match node {
        "classify" => failed(Disposition::ExecutionFailed),
        _ => resolved(&[], &[]),
    });
    assert_eq!(run.count("join"), 0);
    assert_eq!(run.leaves(), (0, 1, 0));
}

const GUARDED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "guarded"
entries = ["classify"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.classify]
command = ["true"]
outcomes.pick = { exit = 0 }
outcomes.elsewhere = { exit = 1 }
[ritual.summon.selected]
command = ["true"]
when = { producer = "classify", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "selected.report", target = "/in/report", access = "read", when = { producer = "classify", outcome = "pick" } },
]
"#
);

#[test]
fn an_unselected_guard_is_a_proven_absence_and_a_selected_one_is_required() {
    let unselected = run(GUARDED, &[], |node, _| match node {
        "classify" => resolved(&["elsewhere"], &[]),
        _ => resolved(&[], &[]),
    });
    assert_eq!(unselected.count("selected"), 0);
    assert_eq!(unselected.count("join"), 1);
    assert!(matches!(
        unselected.of("join", 0).admission.inputs[0],
        PinnedInput::Absent {
            guard: Some(GuardProof {
                selected: false,
                ..
            })
        }
    ));
    assert_eq!(unselected.leaves(), (1, 0, 0));

    let selected_without_slot = run(GUARDED, &[], |node, _| match node {
        "classify" => resolved(&["pick"], &[]),
        _ => resolved(&[], &[]),
    });
    assert_eq!(selected_without_slot.count("selected"), 1);
    assert_eq!(selected_without_slot.count("join"), 0);

    let selected = run(GUARDED, &[], |node, _| match node {
        "classify" => resolved(&["pick"], &[]),
        _ => resolved(&[], &["report"]),
    });
    assert_eq!(selected.count("join"), 1);
}

#[test]
fn an_empty_outcome_set_admits_no_labelled_consumer() {
    let run = run(GUARDED, &[], |_, _| resolved(&[], &[]));
    assert_eq!(run.count("selected"), 0);
    // The guard is resolved with no label, so the join proves the absence.
    assert_eq!(run.count("join"), 1);
}

/// Conditional eligibility §4, visit 3: a branch selected in this visit
/// that fails is never replaced by the same branch's success in an earlier
/// visit. The reader is not admitted, and the failure is its leaf.
#[test]
fn a_selected_branch_that_fails_never_falls_back_to_an_earlier_visit() {
    let run = run(REVENANCE, &[3], |node, ordinal| match (node, ordinal) {
        ("classify", _) => resolved(&["auth"], &[]),
        ("auth", 1) => resolved(&[], &["report"]),
        ("auth", _) => failed(Disposition::ExecutionFailed),
        ("join", _) => resolved(&["again"], &[]),
        _ => resolved(&[], &[]),
    });
    for (node, count) in [("classify", 2), ("auth", 2), ("join", 1), ("done", 0)] {
        assert_eq!(run.count(node), count, "{node}");
    }
    let first = run.of("join", 1);
    assert!(matches!(
        first.admission.inputs[1],
        PinnedInput::Fact { fact, .. } if fact == run.of("auth", 1).id
    ));
    // Visit 2's join is never admitted on visit 1's report.
    assert!(
        run.admitted
            .iter()
            .all(|item| item.name != "join" || item.ordinal == 1)
    );
    assert_eq!(run.leaves(), (0, 1, 0), "the selected failure is the leaf");
}

/// The classifier and the selected producer of a guarded input are the ones
/// of the reader's whole parent-qualified visit path: in `outer#2/inner#1`
/// neither `outer#1/inner#1`'s classification nor its report is read.
const NESTED_GUARD: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "nested-guard"
entries = ["outer"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.outer]
command = ["true"]
max_visits = { from = "invocation.rounds" }
again = { producer = "close", outcome = "again" }
[ritual.summon.classify]
command = ["true"]
when = { producer = "outer", disposition = "resolved" }
max_visits = { from = "invocation.rounds" }
again = { producer = "join", outcome = "retry" }
outcomes.pick = { exit = 0 }
outcomes.other = { exit = 1 }
[ritual.summon.work]
command = ["true"]
when = { producer = "classify", outcome = "pick" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "work.report", target = "/in/report", access = "read", when = { producer = "classify", outcome = "pick" } },
]
outcomes.retry = { exit = 75 }
outcomes.ok = { exit = 0 }
[ritual.summon.close]
command = ["true"]
when = { any = [{ producer = "join", outcome = "ok" }, { exhausted = "classify" }] }
outcomes.again = { exit = 0 }
outcomes.done = { exit = 1 }
"#
);

#[test]
fn a_nested_guard_is_qualified_by_the_whole_parent_visit_path() {
    use std::cell::Cell;
    // Outer round 1 picks and reports; round 2's classification fails.
    let classified = Cell::new(0);
    let failed_classifier = run(NESTED_GUARD, &[2, 2], |node, _| match node {
        "classify" => {
            classified.set(classified.get() + 1);
            if classified.get() == 1 {
                resolved(&["pick"], &[])
            } else {
                failed(Disposition::ExecutionFailed)
            }
        }
        "work" => resolved(&[], &["report"]),
        "join" => resolved(&["ok"], &[]),
        "close" => resolved(&["again"], &[]),
        _ => resolved(&[], &[]),
    });
    for (node, count) in [
        ("outer", 2),
        ("classify", 2),
        ("work", 1),
        ("join", 1),
        ("close", 1),
    ] {
        assert_eq!(failed_classifier.count(node), count, "{node}");
    }

    // Round 2 picks again, but its work fails: round 1's report is not read.
    let worked = Cell::new(0);
    let failed_work = run(NESTED_GUARD, &[2, 2], |node, _| match node {
        "classify" => resolved(&["pick"], &[]),
        "work" => {
            worked.set(worked.get() + 1);
            if worked.get() == 1 {
                resolved(&[], &["report"])
            } else {
                failed(Disposition::ExecutionFailed)
            }
        }
        "join" => resolved(&["ok"], &[]),
        "close" => resolved(&["again"], &[]),
        _ => resolved(&[], &[]),
    });
    for (node, count) in [("classify", 2), ("work", 2), ("join", 1), ("close", 1)] {
        assert_eq!(failed_work.count(node), count, "{node}");
    }
    let join = failed_work
        .admitted
        .iter()
        .find(|item| item.name == "join")
        .unwrap();
    let first_work = failed_work
        .admitted
        .iter()
        .find(|item| item.name == "work")
        .unwrap();
    assert_eq!(join.admission.scope, first_work.admission.scope);
    assert!(matches!(
        join.admission.inputs[0],
        PinnedInput::Fact { fact, guard: Some(GuardProof { selected: true, .. }), .. }
            if fact == first_work.id
    ));
}

/// Plan §2.5 with a test gate before the review (exit-selected, since
/// value selectors do not run yet): `code` reads its own previous work and
/// the most recent review, through the walk of §5.4.
const CODING_AGENT: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "coding-agent"
entries = ["attempt"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.attempts]
kind = "json"
shape = { type = "integer", min = 1, max = 5 }
default = 3
[ritual.summon.attempt]
command = ["true"]
max_visits = { from = "invocation.attempts" }
again = { any = [{ producer = "review", outcome = "changes" }, { producer = "test", outcome = "fail" }] }
binding = [{ kind = "create", path = "/out/" }]
slots.context = { path = "/out/context", kind = "tree" }
[ritual.summon.code]
command = ["true"]
input = [
  { from = "attempt.context", target = "/in/context", access = "read" },
  { from = "code.work", target = "/in/last-work", access = "read", optional = true },
  { from = "review.notes", target = "/in/last-review.md", access = "read", optional = true },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }
[ritual.summon.test]
command = ["true"]
input = [{ from = "code.work", target = "/in/work", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.summon.review]
command = ["true"]
when = { producer = "test", outcome = "pass" }
input = [{ from = "code.work", target = "/in/work", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.notes = { path = "/out/notes.md", kind = "file" }
outcomes.done = { exit = 0 }
outcomes.changes = { exit = 10 }
[ritual.summon.ship]
command = ["true"]
when = { producer = "review", outcome = "done" }
input = [{ from = "code.work", target = "/in/work", access = "read" }]
"#
);

/// §5.4's table, rows "`code` reads `review.notes`", "…when attempt n−1
/// never reviewed" (U1) and "`code` reads its own `code.work`": attempt 1
/// reads nothing, attempt 2 reads attempt 1's code and review, and attempt
/// 3, after attempt 2 failed its tests and was never reviewed, reads
/// attempt 2's code and attempt 1's review — the most recent one.
#[test]
fn a_member_reads_the_most_recent_review_not_merely_the_previous_visits() {
    let run = run(CODING_AGENT, &[3], |node, ordinal| match (node, ordinal) {
        ("attempt", _) => resolved(&[], &["context"]),
        ("code", _) => resolved(&[], &["work"]),
        ("test", 2) => resolved(&["fail"], &[]),
        ("test", _) => resolved(&["pass"], &[]),
        ("review", 1) => resolved(&["changes"], &["notes"]),
        ("review", _) => resolved(&["done"], &["notes"]),
        _ => resolved(&[], &[]),
    });
    for (node, count) in [
        ("attempt", 3),
        ("code", 3),
        ("test", 3),
        ("review", 2),
        ("ship", 1),
    ] {
        assert_eq!(run.count(node), count, "{node}");
    }
    let pinned =
        |visit: u32, position: usize| run.of("code", visit).admission.inputs[position].clone();
    assert_eq!(pinned(1, 1), PinnedInput::Absent { guard: None });
    assert_eq!(pinned(1, 2), PinnedInput::Absent { guard: None });
    let previous = |fact: RecordId| PinnedInput::Fact {
        fact,
        resolution: InputResolution::PreviousVisit,
        guard: None,
    };
    assert_eq!(pinned(2, 1), previous(run.of("code", 1).id));
    assert_eq!(pinned(2, 2), previous(run.of("review", 1).id));
    assert_eq!(pinned(3, 1), previous(run.of("code", 2).id));
    assert_eq!(
        pinned(3, 2),
        previous(run.of("review", 1).id),
        "attempt 2 was never reviewed, so the most recent review is attempt 1's"
    );
    // `review` reads this attempt's code, which ran before it.
    assert_eq!(
        run.of("review", 3).admission.inputs[0],
        PinnedInput::Fact {
            fact: run.of("code", 3).id,
            resolution: InputResolution::SameVisit,
            guard: None,
        }
    );
}

#[test]
fn unsupported_plans_and_budgets_are_refused_before_any_decision() {
    let retry = plan(RETRY);
    assert!(matches!(
        ConsumerScheduler::new(&retry, Vec::new()),
        Err(AdmissionFault::Unsupported(_))
    ));
    assert!(matches!(
        ConsumerScheduler::new(&retry, vec![0]),
        Err(AdmissionFault::Unsupported(_))
    ));
    assert_eq!(
        ConsumerScheduler::new(&retry, vec![3]).unwrap().budget(0),
        3
    );
}

#[test]
fn the_projection_is_an_identity_preserving_union() {
    let plan = plan(FAN_OUT);
    let mut facts = AdmissionProjection::default();
    let id = RecordId::generate(RecordKind::Activation);
    let fact = ConsumerFact {
        family: FactFamily::Activation,
        node: 0,
        scope: Vec::new(),
        anchors: Vec::new(),
        reads: Vec::new(),
        result: None,
        states: Vec::new(),
        occurrences: Vec::new(),
    };
    facts.insert(id, fact.clone()).unwrap();
    facts.insert(id, fact.clone()).unwrap();
    let mut other = fact.clone();
    other.node = 1;
    assert_eq!(facts.insert(id, other), Err(AdmissionFault::Divergent(id)));
    let unknown = RecordId::generate(RecordKind::Activation);
    let mut dangling = fact;
    dangling.anchors = vec![unknown];
    assert_eq!(
        facts.insert(RecordId::generate(RecordKind::Activation), dangling),
        Err(AdmissionFault::UnknownFact(unknown))
    );
    facts.settle(id, resolved(&[], &["value"])).unwrap();
    facts.settle(id, resolved(&[], &["value"])).unwrap();
    assert_eq!(
        facts.settle(id, resolved(&[], &[])),
        Err(AdmissionFault::Divergent(id))
    );
    assert_eq!(
        facts.settle(unknown, resolved(&[], &[])),
        Err(AdmissionFault::UnknownFact(unknown))
    );
    assert!(
        ConsumerDecision::Stop {
            node: 0,
            scope: Vec::new(),
            anchors: Vec::new()
        }
        .fact(&plan)
        .is_none()
    );
    assert!(!facts.is_stopped(0, &[], &[]));
}

#[test]
fn two_occurrences_in_one_current_scope_are_an_ambiguity_not_a_choice() {
    let plan = plan(GUARDED);
    let classify = plan.node_named(&name("classify")).unwrap();
    let mut facts = AdmissionProjection::default();
    for _ in 0..2 {
        facts
            .insert(
                RecordId::generate(RecordKind::Activation),
                ConsumerFact {
                    family: FactFamily::Activation,
                    node: classify,
                    scope: Vec::new(),
                    anchors: Vec::new(),
                    reads: Vec::new(),
                    result: Some(resolved(&["elsewhere"], &[])),
                    states: Vec::new(),
                    occurrences: Vec::new(),
                },
            )
            .unwrap();
    }
    let scheduler = ConsumerScheduler::new(&plan, Vec::new()).unwrap();
    let fault = scheduler.decide(&facts).unwrap_err();
    assert_eq!(fault, AdmissionFault::Ambiguous(name("classify")));
    assert!(fault.to_string().contains("one occurrence"));
}

#[test]
fn the_activation_ceiling_is_enforced_at_decision_time() {
    let plan = plan(FAN_OUT);
    let producer = plan.node_named(&name("producer")).unwrap();
    let mut facts = AdmissionProjection::default();
    let seed = RecordId::generate(RecordKind::Activation);
    facts
        .insert(
            seed,
            ConsumerFact {
                family: FactFamily::Activation,
                node: producer,
                scope: Vec::new(),
                anchors: Vec::new(),
                reads: Vec::new(),
                result: Some(resolved(&[], &["value"])),
                states: Vec::new(),
                occurrences: Vec::new(),
            },
        )
        .unwrap();
    let ceiling = usize::try_from(MAX_CONSUMER_ACTIVATIONS).unwrap();
    for _ in 1..ceiling {
        facts
            .insert(
                RecordId::generate(RecordKind::Activation),
                ConsumerFact {
                    family: FactFamily::Activation,
                    node: producer,
                    scope: vec![(7, 1)],
                    anchors: Vec::new(),
                    reads: Vec::new(),
                    result: None,
                    states: Vec::new(),
                    occurrences: Vec::new(),
                },
            )
            .unwrap();
    }
    let scheduler = ConsumerScheduler::new(&plan, Vec::new()).unwrap();
    let fault = scheduler.decide(&facts).unwrap_err();
    assert_eq!(fault, AdmissionFault::ActivationCeiling);
    assert!(fault.to_string().contains("100000"));
}

#[test]
fn input_resolutions_and_member_results_are_named_by_their_relation() {
    assert_eq!(
        InputResolution::between(&[(0, 2)], &[(0, 2)]),
        InputResolution::SameVisit
    );
    assert_eq!(
        InputResolution::between(&[], &[(0, 2)]),
        InputResolution::EnclosingScope
    );
    assert_eq!(
        InputResolution::between(&[(0, 1)], &[(0, 2)]),
        InputResolution::PreviousVisit
    );
    assert_eq!(
        InputResolution::between(&[(1, 1)], &[]),
        InputResolution::ExitedLoop
    );
    assert_eq!(
        InputResolution::between(&[(1, 1)], &[(0, 1)]),
        InputResolution::ExitedLoop
    );
    for (resolution, keyword) in [
        (InputResolution::SameVisit, "same_visit"),
        (InputResolution::PreviousVisit, "previous_visit"),
        (InputResolution::EnclosingScope, "enclosing_scope"),
        (InputResolution::ExitedLoop, "exited_loop"),
    ] {
        assert_eq!(resolution.keyword(), keyword);
    }
    assert_eq!(
        resolved(&["a", "b"], &[]).member_result(),
        BTreeSet::from([name("a"), name("b"), name("resolved")])
    );
    assert_eq!(
        resolved(&[], &[]).member_result(),
        BTreeSet::from([name("resolved")])
    );
    assert_eq!(
        failed(Disposition::Cancelled).member_result(),
        BTreeSet::from([name("cancelled")])
    );
    let unlabelled = cohort_result([]);
    assert_eq!(unlabelled.disposition, Disposition::Resolved);
    assert_eq!(unlabelled.labels, Some(BTreeSet::new()));
    assert_eq!(canonical(&[]), Vec::<RecordId>::new());
    for fault in [
        AdmissionFault::Unsupported("x".to_owned()),
        AdmissionFault::UnknownFact(RecordId::generate(RecordKind::Activation)),
        AdmissionFault::Divergent(RecordId::generate(RecordKind::Activation)),
    ] {
        assert_ne!(fault.to_string(), String::new());
    }
}

// ── Hand-built projections: the cases no oracle run reaches ─────────────

fn node_of(plan: &ConsumerExecutionPlan, text: &str) -> usize {
    plan.node_named(&name(text)).unwrap()
}

fn put(
    facts: &mut AdmissionProjection,
    node: usize,
    anchors: &[RecordId],
    reads: &[RecordId],
    result: Option<SettledResult>,
) -> RecordId {
    put_at(facts, node, Vec::new(), anchors, reads, result)
}

fn put_at(
    facts: &mut AdmissionProjection,
    node: usize,
    scope: VisitPath,
    anchors: &[RecordId],
    reads: &[RecordId],
    result: Option<SettledResult>,
) -> RecordId {
    let id = RecordId::generate(RecordKind::Activation);
    facts
        .insert(
            id,
            ConsumerFact {
                family: FactFamily::Activation,
                node,
                scope,
                anchors: anchors.to_vec(),
                reads: reads.to_vec(),
                result,
                states: Vec::new(),
                occurrences: Vec::new(),
            },
        )
        .unwrap();
    id
}

#[test]
fn a_pending_fact_is_an_active_claimant_and_no_leaf() {
    let plan = plan(FAN_OUT);
    let mut facts = AdmissionProjection::default();
    let producer = put(&mut facts, node_of(&plan, "producer"), &[], &[], None);
    let frontier = ConsumerScheduler::new(&plan, Vec::new())
        .unwrap()
        .frontier(&facts, &HashSet::new())
        .unwrap();
    assert_eq!(frontier.leaves, Vec::new());
    assert_eq!(frontier.claimants_of(ClaimantClass::Active), 1);
    assert_eq!(frontier.claimants[0].activation, Some(producer));
    assert!(!frontier.finished());
}

const HEADER: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"r\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n"
);

const DISPOSITIONS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "dispositions"
entries = ["a", "k"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
[ritual.summon.k]
command = ["true"]
outcomes.x = { exit = 0 }
outcomes.y = { exit = 1 }
[ritual.summon.crashed]
command = ["true"]
when = { producer = "a", disposition = "execution_failed" }
[ritual.summon.reads]
command = ["true"]
input = [{ from = "a.disposition", target = "/in/a.json", access = "read" }]
[ritual.summon.guarded]
command = ["true"]
when = { producer = "k", disposition = "resolved" }
input = [{ from = "a.disposition", target = "/in/a.json", access = "read", when = { producer = "k", outcome = "x" } }]
"#
);

#[test]
fn disposition_conditions_and_reads_take_any_settled_result() {
    let run = run(DISPOSITIONS, &[], |node, _| match node {
        "a" => failed(Disposition::ExecutionFailed),
        "k" => resolved(&["x"], &[]),
        _ => resolved(&[], &[]),
    });
    for node in ["crashed", "reads", "guarded"] {
        assert_eq!(run.count(node), 1, "{node}");
    }
    let resolved_run = self::run(DISPOSITIONS, &[], |_, _| resolved(&["x"], &[]));
    assert_eq!(resolved_run.count("crashed"), 0);
    assert_eq!(resolved_run.count("reads"), 1);

    // A disposition read of a pending producer waits.
    let plan = plan(DISPOSITIONS);
    let mut facts = AdmissionProjection::default();
    put(&mut facts, node_of(&plan, "a"), &[], &[], None);
    let scheduler = ConsumerScheduler::new(&plan, Vec::new()).unwrap();
    assert!(scheduler
        .decide(&facts)
        .unwrap()
        .iter()
        .all(|decision| !matches!(decision, ConsumerDecision::Admit(admission) if admission.node == node_of(&plan, "reads"))));
}

const AMBIGUOUS: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "ambiguous"
entries = ["p"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.p]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.x]
command = ["true"]
input = [{ from = "p.value", target = "/in/value", access = "read" }]
[ritual.summon.y]
command = ["true"]
when = { producer = "x", disposition = "resolved" }
input = [{ from = "p.value", target = "/in/value", access = "read" }]
[ritual.argument.limit]
kind = "json"
shape = { type = "integer", min = 1, max = 4 }
default = 2
[ritual.summon.attempt]
command = ["true"]
max_visits = { from = "invocation.limit" }
when = { producer = "x", disposition = "resolved" }
again = { producer = "attempt", outcome = "retry" }
input = [{ from = "p.value", target = "/in/value", access = "read" }]
outcomes.retry = { exit = 75 }
"#
);

#[test]
fn two_unordered_producer_facts_on_a_walk_are_an_ambiguity_fault() {
    let plan = plan(AMBIGUOUS);
    let p = node_of(&plan, "p");
    let mut facts = AdmissionProjection::default();
    let one = put(&mut facts, p, &[], &[], Some(resolved(&[], &["value"])));
    let two = put(&mut facts, p, &[], &[], Some(resolved(&[], &["value"])));
    let x = put(
        &mut facts,
        node_of(&plan, "x"),
        &[one],
        &[one, two],
        Some(resolved(&[], &[])),
    );
    let budgets = vec![2; plan.loops().len()];
    let scheduler = ConsumerScheduler::new(&plan, budgets.clone()).unwrap();
    assert!(matches!(
        scheduler.decide(&facts),
        Err(AdmissionFault::Ambiguous(_))
    ));
    // The same walk from a later visit's `again`.
    let attempt = node_of(&plan, "attempt");
    let loop_index = plan.nodes()[attempt].entry_of.unwrap();
    let mut facts = AdmissionProjection::default();
    let one = put(&mut facts, p, &[], &[], Some(resolved(&[], &["value"])));
    let two = put(&mut facts, p, &[], &[], Some(resolved(&[], &["value"])));
    let x = {
        let _ = x;
        put(
            &mut facts,
            node_of(&plan, "x"),
            &[one],
            &[one, two],
            Some(resolved(&[], &[])),
        )
    };
    put(
        &mut facts,
        node_of(&plan, "y"),
        &[x],
        &[one],
        Some(resolved(&[], &[])),
    );
    put_at(
        &mut facts,
        attempt,
        vec![(loop_index, 1)],
        &[x],
        &[one],
        Some(resolved(&["retry"], &[])),
    );
    let scheduler = ConsumerScheduler::new(&plan, budgets).unwrap();
    assert!(matches!(
        scheduler.decide(&facts),
        Err(AdmissionFault::Ambiguous(_))
    ));
}

#[test]
fn cohort_members_on_different_anchors_are_different_occurrences() {
    let plan = plan(QUORUM);
    let seed = node_of(&plan, "seed");
    let mut facts = AdmissionProjection::default();
    let first = put(&mut facts, seed, &[], &[], Some(resolved(&[], &["value"])));
    let second = put(&mut facts, seed, &[], &[], Some(resolved(&[], &["value"])));
    put(
        &mut facts,
        node_of(&plan, "one"),
        &[first],
        &[first],
        Some(resolved(&["approve"], &[])),
    );
    put(
        &mut facts,
        node_of(&plan, "two"),
        &[second],
        &[second],
        Some(resolved(&["approve"], &[])),
    );
    put(
        &mut facts,
        node_of(&plan, "three"),
        &[second],
        &[second],
        Some(resolved(&["approve"], &[])),
    );
    let scheduler = ConsumerScheduler::new(&plan, Vec::new()).unwrap();
    let decisions = scheduler.decide(&facts).unwrap();
    assert!(
        decisions
            .iter()
            .all(|decision| !matches!(decision, ConsumerDecision::Cohort { .. }))
    );
}

#[test]
fn a_guard_waits_for_its_classifier_in_the_current_occurrence() {
    let plan = plan(GUARDED);
    let join = node_of(&plan, "join");
    let admitted = |facts: &AdmissionProjection| {
        ConsumerScheduler::new(&plan, Vec::new())
            .unwrap()
            .decide(facts)
            .unwrap()
            .iter()
            .any(|decision| matches!(decision, ConsumerDecision::Admit(admission) if admission.node == join))
    };
    let classify = node_of(&plan, "classify");
    let mut facts = AdmissionProjection::default();
    let gate = put(&mut facts, classify, &[], &[], None);
    assert!(!admitted(&facts), "a pending classifier");
    facts
        .settle(gate, failed(Disposition::ExecutionFailed))
        .unwrap();
    assert!(
        !admitted(&facts),
        "a failed classifier is not a negative outcome"
    );
    let mut facts = AdmissionProjection::default();
    put(
        &mut facts,
        classify,
        &[],
        &[],
        Some(resolved(&["pick"], &[])),
    );
    assert!(!admitted(&facts), "a selected producer that has not run");
}

#[test]
fn a_cohort_whose_settled_results_satisfy_two_outcomes_records_both() {
    let plan = plan(&format!(
        "{HEADER}[ritual.summon.a]\ncommand = [\"true\"]\noutcomes.pass = {{ exit = 0 }}\noutcomes.fail = {{ exit = 1 }}\n\
         [ritual.group.g]\nmembers = [\"a\"]\noutcomes.ok = {{ all = \"pass\" }}\noutcomes.bad = {{ at-least = 1, of = \"fail\" }}\n"
    ));
    // Overlapping outcomes are legal: a member carrying both labels makes
    // both hold, and the group records the set rather than choosing one.
    let mut facts = AdmissionProjection::default();
    put(
        &mut facts,
        node_of(&plan, "a"),
        &[],
        &[],
        Some(resolved(&["fail", "pass"], &[])),
    );
    let decisions = ConsumerScheduler::new(&plan, Vec::new())
        .unwrap()
        .decide(&facts)
        .unwrap();
    assert!(
        decisions.iter().any(|decision| matches!(
            decision,
            ConsumerDecision::Cohort { outcomes, .. }
                if *outcomes == BTreeSet::from([name("bad"), name("ok")])
        )),
        "{decisions:?}"
    );
}

const CHAIN: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "chain"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.out = { path = "/out/out", kind = "file" }
[ritual.summon.b]
command = ["true"]
input = [{ from = "a.out", target = "/in/out", access = "read" }]
[ritual.summon.c]
command = ["true"]
when = { all = [{ producer = "a", disposition = "resolved" }, { producer = "b", disposition = "resolved" }] }
input = [{ from = "a.out", target = "/in/out", access = "read", optional = true }]
"#
);

fn admitted_nodes(
    plan: &ConsumerExecutionPlan,
    facts: &AdmissionProjection,
) -> Vec<PlannedAdmission> {
    ConsumerScheduler::new(plan, Vec::new())
        .unwrap()
        .decide(facts)
        .unwrap()
        .into_iter()
        .filter_map(|decision| match decision {
            ConsumerDecision::Admit(admission) => Some(admission),
            _ => None,
        })
        .collect()
}

#[test]
fn an_earlier_atom_is_read_behind_the_frontier_it_precedes() {
    let run = run(CHAIN, &[], |_, _| resolved(&[], &["out"]));
    let a = run.of("a", 0).id;
    let c = run.of("c", 0);
    assert_eq!(c.admission.anchors, vec![run.of("b", 0).id]);
    assert!(c.admission.evidence.contains(&a));
    let plan = plan(CHAIN);
    let (b, c) = (node_of(&plan, "b"), node_of(&plan, "c"));
    // A frontier fact with nothing behind it cannot prove the earlier atom.
    let mut facts = AdmissionProjection::default();
    put(&mut facts, b, &[], &[], Some(resolved(&[], &[])));
    assert!(
        admitted_nodes(&plan, &facts)
            .iter()
            .all(|item| item.node != c)
    );
    // Nor can one whose earlier fact has not settled.
    let mut facts = AdmissionProjection::default();
    let pending = put(&mut facts, node_of(&plan, "a"), &[], &[], None);
    put(
        &mut facts,
        b,
        &[pending],
        &[pending],
        Some(resolved(&[], &[])),
    );
    assert!(
        admitted_nodes(&plan, &facts)
            .iter()
            .all(|item| item.node != c)
    );
}

const PENDING_READ: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "pending-read"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.out = { path = "/out/out", kind = "file" }
[ritual.summon.b]
command = ["true"]
input = [{ from = "a.out", target = "/in/out", access = "read" }]
[ritual.summon.c]
command = ["true"]
when = { producer = "b", disposition = "resolved" }
input = [{ from = "a.out", target = "/in/out", access = "read", optional = true }]
"#
);

#[test]
fn an_unsettled_fact_behind_the_anchors_is_an_absent_optional_read() {
    let plan = plan(PENDING_READ);
    let mut facts = AdmissionProjection::default();
    let pending = put(&mut facts, node_of(&plan, "a"), &[], &[], None);
    put(
        &mut facts,
        node_of(&plan, "b"),
        &[pending],
        &[pending],
        Some(resolved(&[], &[])),
    );
    let c = node_of(&plan, "c");
    let admitted = admitted_nodes(&plan, &facts);
    let reader = admitted.iter().find(|item| item.node == c).unwrap();
    assert_eq!(reader.inputs, vec![PinnedInput::Absent { guard: None }]);
}

const UNRELATED_GUARD: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "unrelated-guard"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.out = { path = "/out/out", kind = "file" }
[ritual.summon.k]
command = ["true"]
when = { producer = "a", disposition = "resolved" }
outcomes.pick = { exit = 0 }
outcomes.no = { exit = 1 }
[ritual.summon.r]
command = ["true"]
when = { producer = "a", disposition = "resolved" }
input = [{ from = "a.out", target = "/in/out", access = "read", when = { producer = "k", outcome = "pick" } }]
"#
);

#[test]
fn a_reader_waits_for_a_guard_classifier_its_own_condition_does_not_name() {
    let plan = plan(UNRELATED_GUARD);
    let r = node_of(&plan, "r");
    let mut facts = AdmissionProjection::default();
    let a = put(
        &mut facts,
        node_of(&plan, "a"),
        &[],
        &[],
        Some(resolved(&[], &["out"])),
    );
    let k = put(&mut facts, node_of(&plan, "k"), &[a], &[], None);
    assert!(
        admitted_nodes(&plan, &facts)
            .iter()
            .all(|item| item.node != r)
    );
    facts.settle(k, resolved(&["pick"], &[])).unwrap();
    let admitted = admitted_nodes(&plan, &facts);
    let reader = admitted.iter().find(|item| item.node == r).unwrap();
    assert!(matches!(
        &reader.inputs[..],
        [PinnedInput::Fact { fact, guard: Some(GuardProof { selected: true, .. }), .. }] if *fact == a
    ));
}

#[test]
fn an_optional_read_with_no_producer_behind_the_anchors_is_absent() {
    let plan = plan(PENDING_READ);
    let mut facts = AdmissionProjection::default();
    put(
        &mut facts,
        node_of(&plan, "b"),
        &[],
        &[],
        Some(resolved(&[], &[])),
    );
    let c = node_of(&plan, "c");
    let admitted = admitted_nodes(&plan, &facts);
    let reader = admitted.iter().find(|item| item.node == c).unwrap();
    assert_eq!(reader.inputs, vec![PinnedInput::Absent { guard: None }]);
}

const REVIEW_LOOP: &str =
    include_str!("../../../giwri-cli/tests/fixtures/admission-review-loop.toml");

/// The §2.2 review loop's results: `decide` answers `verdicts[visit - 1]`.
fn review_oracle(verdicts: &'static [&'static str]) -> impl Fn(&str, u32) -> SettledResult {
    move |node, ordinal| match node {
        "prepare" | "fold" => resolved(&[], &["plan"]),
        "review" => resolved(&[], &["notes"]),
        "summarize" => resolved(&[], &["summary"]),
        "check" => resolved(&[], &["findings"]),
        "decide" => resolved(&[verdicts[ordinal as usize - 1]], &["assessment"]),
        _ => resolved(&[], &[]),
    }
}

fn fact_of(run: &Run, node: &str, ordinal: u32, resolution: InputResolution) -> PinnedInput {
    PinnedInput::Fact {
        fact: run.of(node, ordinal).id,
        resolution,
        guard: None,
    }
}

#[test]
fn loop_state_selects_initial_then_previous_and_members_read_the_selection() {
    // The plan's §2.2 table: round 1 receives `prepare.plan`, round 2 round
    // 1's `fold.plan`, and `report` the plan the deciding visit reviewed.
    let run = run(REVIEW_LOOP, &[3], review_oracle(&["revise", "done"]));
    assert_eq!(run.count("review"), 2);
    assert_eq!(run.count("decide"), 2);
    assert_eq!(
        run.count("fold"),
        1,
        "fold does not run on the visit that exits"
    );
    assert_eq!(run.count("report"), 1);
    assert_eq!(run.exhaustions, 0);
    let initial = fact_of(&run, "prepare", 0, InputResolution::EnclosingScope);
    let first = &run.of("review", 1).admission;
    assert_eq!(first.states, vec![initial.clone()]);
    assert_eq!(
        first.inputs[0], initial,
        "the entry reads its own selection"
    );
    let second = &run.of("review", 2).admission;
    let previous = fact_of(&run, "fold", 1, InputResolution::PreviousVisit);
    assert_eq!(second.states, vec![previous.clone()]);
    assert_eq!(second.inputs[0], previous);
    assert_eq!(
        run.of("fold", 1).admission.inputs[0],
        initial,
        "a member reads its visit's selection, naming the source fact"
    );
    assert_eq!(
        run.of("report", 0).admission.inputs[0],
        fact_of(&run, "fold", 1, InputResolution::ExitedLoop),
        "after the loop, the exiting visit's selection"
    );
    assert_eq!(run.leaves(), (1, 0, 0));
}

#[test]
fn a_continuation_only_member_is_not_admitted_on_an_exhausted_visit() {
    let run = run(REVIEW_LOOP, &[2], review_oracle(&["revise", "revise"]));
    assert_eq!(run.count("review"), 2);
    assert_eq!(
        run.count("fold"),
        1,
        "the final visit's revise records exhaustion"
    );
    assert_eq!(run.exhaustions, 1);
    assert_eq!(run.count("report"), 1, "report claims the exhaustion");
    assert_eq!(
        run.of("report", 0).admission.inputs[0],
        fact_of(&run, "fold", 1, InputResolution::ExitedLoop),
        "the final visit's plan"
    );
}

#[test]
fn a_state_whose_selected_slot_is_missing_leaves_the_visit_unadmitted() {
    let oracle = |node: &str, ordinal: u32| match node {
        "fold" => resolved(&[], &[]),
        other => review_oracle(&["revise", "done"])(other, ordinal),
    };
    let run = run(REVIEW_LOOP, &[3], oracle);
    assert_eq!(run.count("review"), 1, "visit 2 needs fold's plan");
    let oracle = |node: &str, ordinal: u32| match node {
        "prepare" => resolved(&[], &[]),
        other => review_oracle(&["done"])(other, ordinal),
    };
    assert_eq!(self::run(REVIEW_LOOP, &[3], oracle).count("review"), 0);
}

const EVIDENCE: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "evidence"
entries = ["a"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
[ritual.summon.b]
command = ["true"]
when = { producer = "a", disposition = "execution_failed" }
input = [{ evidence-from = "a.report", target = "/in/report", access = "read", optional = true }]
"#
);

#[test]
fn evidence_is_the_retained_candidate_or_an_explicit_absence() {
    let retained = |_: &str, _: u32| SettledResult {
        evidence: BTreeSet::from([name("report")]),
        ..failed(Disposition::ExecutionFailed)
    };
    let run = run(EVIDENCE, &[], retained);
    assert_eq!(
        run.of("b", 0).admission.inputs,
        vec![fact_of(&run, "a", 0, InputResolution::SameVisit)]
    );
    let run = self::run(EVIDENCE, &[], |_, _| failed(Disposition::ExecutionFailed));
    assert_eq!(
        run.of("b", 0).admission.inputs,
        vec![PinnedInput::Absent { guard: None }]
    );
}

#[test]
fn value_detail_and_attempt_conditions_hold_on_the_tests_a_result_satisfies() {
    let attempt = format!(
        "{HEADER}[ritual.summon.a]\ncommand = [\"true\"]\n\
         [ritual.summon.next]\ncommand = [\"true\"]\n\
         when = {{ producer = \"a\", disposition = \"execution_failed\", attempt = {{ kind = \"exited\", exit_code = 2 }} }}\n"
    );
    let value = format!(
        "{HEADER}[ritual.summon.a]\ncommand = [\"true\"]\nbinding = [{{ kind = \"create\", path = \"/out/\" }}]\n\
         slots.v = {{ path = \"/out/v.json\", kind = \"json\", shape = {{ type = \"object\", fields = {{ ok = {{ type = \"boolean\" }} }} }} }}\n\
         [ritual.summon.next]\ncommand = [\"true\"]\nwhen = {{ value = \"a.v.ok\", eq = true }}\n"
    );
    for (text, base) in [
        (&attempt, failed(Disposition::ExecutionFailed)),
        (&value, resolved(&[], &["v"])),
    ] {
        let plan = plan(text);
        assert_eq!(plan.nodes()[node_of(&plan, "a")].tests.len(), 1, "{text}");
        let holding = SettledResult {
            tests: BTreeSet::from([0]),
            ..base.clone()
        };
        let run = run(text, &[], |_, _| holding.clone());
        assert_eq!(run.count("next"), 1, "{text}");
        assert_eq!(
            run.of("next", 0).admission.evidence,
            vec![run.of("a", 0).id]
        );
        assert_eq!(self::run(text, &[], |_, _| base.clone()).count("next"), 0);
    }
}

#[test]
fn only_a_fact_position_names_a_fact() {
    let fact = RecordId::generate(RecordKind::Activation);
    assert_eq!(
        PinnedInput::Fact {
            fact,
            resolution: InputResolution::SameVisit,
            guard: None,
        }
        .fact(),
        Some(fact)
    );
    assert_eq!(PinnedInput::Given.fact(), None);
}

mod expansion;
mod frontier;
