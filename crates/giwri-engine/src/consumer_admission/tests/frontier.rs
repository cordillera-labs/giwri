//! §6's derived frontier and leaves over real validated plans. Each
//! expectation is the reference model's (`spikes/admission-model`,
//! `explore.rs` `leaves`, `stranded_by`, `annotation`) reading of the same
//! terminal state; each claimant's miss is the step's own evaluation.

use super::*;

fn frontier_of(run: &Run, held: &[RecordId]) -> DerivedFrontier {
    ConsumerScheduler::new(&run.plan, run.budgets.clone())
        .unwrap()
        .frontier(&run.facts, &held.iter().copied().collect())
        .unwrap()
}

fn leaf<'f>(run: &Run, frontier: &'f DerivedFrontier, node: &str) -> &'f Leaf {
    let node = node_of(&run.plan, node);
    frontier
        .leaves
        .iter()
        .find(|leaf| run.facts.fact(leaf.fact).unwrap().node == node)
        .unwrap_or_else(|| panic!("no leaf of node {node}: {:?}", frontier.leaves))
}

fn claimant<'f>(run: &Run, frontier: &'f DerivedFrontier, node: &str) -> &'f Claimant {
    let node = node_of(&run.plan, node);
    frontier
        .claimants
        .iter()
        .find(|claimant| claimant.node == node)
        .unwrap_or_else(|| panic!("no claimant of node {node}: {:?}", frontier.claimants))
}

const JOIN: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "join"
entries = ["seed"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.seed]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.left]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.right]
command = ["true"]
input = [{ from = "seed.value", target = "/in/value", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.value = { path = "/out/value", kind = "file" }
[ritual.summon.join]
command = ["true"]
input = [
  { from = "left.value", target = "/in/left", access = "read" },
  { from = "right.value", target = "/in/right", access = "read" },
]
"#
);

#[test]
fn a_stranded_join_sibling_is_blocked_and_its_failed_sibling_annotated() {
    let run = run(JOIN, &[], |node, _| match node {
        "right" => failed(Disposition::ExecutionFailed),
        _ => resolved(&[], &["value"]),
    });
    let frontier = frontier_of(&run, &[]);
    assert!(frontier.finished());
    assert_eq!(frontier.leaves.len(), 2, "{:?}", frontier.leaves);
    let left = leaf(&run, &frontier, "left");
    assert_eq!(left.class, LeafClass::Blocked);
    assert_eq!(
        left.annotation,
        Some(LeafAnnotation::Stranded {
            claimant: node_of(&run.plan, "join")
        })
    );
    let right = leaf(&run, &frontier, "right");
    assert_eq!(right.class, LeafClass::Failure);
    assert_eq!(
        right.annotation,
        Some(LeafAnnotation::Unsatisfied {
            gaps: vec![(node_of(&run.plan, "join"), name("value"))]
        })
    );
    // `join` is closed, and says why: its implicit alternative only needs
    // both producers settled, and then `right.value` cannot be pinned.
    let join = claimant(&run, &frontier, "join");
    assert_eq!(join.class, ClaimantClass::Closed);
    assert_eq!(join.kind, AdmissionKind::When);
    assert_eq!(join.scope, Vec::new());
    assert_eq!(
        join.misses,
        vec![(0, AdmissionMiss::InputUnavailable { input: 1 })]
    );
    assert_eq!(run.leaves(), (0, 2, 0));
}

#[test]
fn a_join_that_ran_leaves_one_success() {
    let run = run(JOIN, &[], |_, _| resolved(&[], &["value"]));
    let frontier = frontier_of(&run, &[]);
    assert_eq!(frontier.leaves.len(), 1);
    assert_eq!(leaf(&run, &frontier, "join").class, LeafClass::Success);
    assert!(frontier.claimants.is_empty(), "{:?}", frontier.claimants);
    assert!(frontier.finished());
}

#[test]
fn a_co_requirement_missing_its_slot_strands_the_sibling_but_not_itself() {
    // The model's `stranded_by`: `right` resolved without `value`, so for
    // `left` that co-requirement is final-absent and `left` is stranded;
    // for `right` itself the requirement is present and false, which is an
    // answer, not a stranding.
    let run = run(JOIN, &[], |node, _| match node {
        "right" => resolved(&[], &[]),
        _ => resolved(&[], &["value"]),
    });
    let frontier = frontier_of(&run, &[]);
    assert_eq!(leaf(&run, &frontier, "left").class, LeafClass::Blocked);
    assert_eq!(leaf(&run, &frontier, "right").class, LeafClass::Success);
    assert_eq!(leaf(&run, &frontier, "right").annotation, None);
    let join = claimant(&run, &frontier, "join");
    assert_eq!(join.class, ClaimantClass::Closed);
    assert!(
        matches!(
            join.misses[0].1,
            AdmissionMiss::InputUnavailable { input: 1 }
        ),
        "{:?}",
        join.misses
    );
}

const GATED_LEAD_IN: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "lead-in"
entries = ["fetch"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.fetch]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.data = { path = "/out/data", kind = "file" }
[ritual.summon.gate]
command = ["true"]
input = [{ from = "fetch.data", target = "/in/data", access = "read" }]
outcomes.go = { exit = 0 }
outcomes.stop = { exit = 1 }
[ritual.summon.review]
command = ["true"]
when = { producer = "gate", outcome = "go" }
input = [{ from = "fetch.data", target = "/in/data", access = "read" }]
"#
);

#[test]
fn a_lead_in_stranded_by_a_decision_is_a_success_not_blocked() {
    let run = run(GATED_LEAD_IN, &[], |node, _| match node {
        "gate" => resolved(&["stop"], &[]),
        _ => resolved(&[], &["data"]),
    });
    let frontier = frontier_of(&run, &[]);
    assert_eq!(leaf(&run, &frontier, "gate").class, LeafClass::Success);
    let review = claimant(&run, &frontier, "review");
    assert_eq!(review.class, ClaimantClass::Closed);
    assert!(
        matches!(
            review.misses[0].1,
            AdmissionMiss::ConditionFalse { atom: 0, fact } if fact == run.of("gate", 0).id
        ),
        "{:?}",
        review.misses
    );
    // `fetch` is claimed by `gate`, so only the gate is a leaf.
    assert_eq!(frontier.leaves.len(), 1);
}

#[test]
fn an_interrupted_run_has_active_waiting_and_closed_claimants() {
    // `left` is still running; `right` failed. `join` needs both, and
    // `right`'s failure is final, so it is closed even while `left` runs.
    let run = run_until(JOIN, &[], |node, _| match node {
        "seed" => Some(resolved(&[], &["value"])),
        _ => None,
    });
    let frontier = frontier_of(&run, &[]);
    assert!(!frontier.finished());
    assert_eq!(
        claimant(&run, &frontier, "left").class,
        ClaimantClass::Active
    );
    assert_eq!(
        claimant(&run, &frontier, "left").activation,
        Some(run.of("left", 0).id)
    );
    // `right` was admitted with `left` and is queued: also active.
    assert_eq!(frontier.claimants_of(ClaimantClass::Active), 2);
    let join = claimant(&run, &frontier, "join");
    assert_eq!(join.class, ClaimantClass::Waiting);
    assert!(
        matches!(join.misses[0].1, AdmissionMiss::NoOccurrence { producer } if producer == node_of(&run.plan, "left")),
        "{:?}",
        join.misses
    );
    assert_eq!(frontier.leaves, Vec::new());
    // The same Activation held by an ambiguity is held, not active.
    let held = frontier_of(&run, &[run.of("left", 0).id]);
    assert_eq!(claimant(&run, &held, "left").class, ClaimantClass::Held);
    assert!(!held.finished());
}

#[test]
fn a_settled_fact_whose_consumer_is_not_yet_admitted_is_admissible() {
    let plan = plan(FAN_OUT);
    let mut facts = AdmissionProjection::default();
    put(
        &mut facts,
        node_of(&plan, "producer"),
        &[],
        &[],
        Some(resolved(&[], &["value"])),
    );
    let frontier = ConsumerScheduler::new(&plan, Vec::new())
        .unwrap()
        .frontier(&facts, &HashSet::new())
        .unwrap();
    assert_eq!(frontier.claimants_of(ClaimantClass::Admissible), 2);
    assert!(
        frontier
            .claimants
            .iter()
            .all(|claimant| claimant.misses.is_empty())
    );
    assert!(!frontier.finished());
}

#[test]
fn a_loop_exhaustion_is_an_exhausted_leaf_and_its_next_visit_closed_by_budget() {
    let run = run(RETRY, &[2], |_, _| resolved(&["retry"], &[]));
    let frontier = frontier_of(&run, &[]);
    // `done` claims the exhaustion; `done` is the one success.
    assert_eq!(run.leaves(), (1, 0, 0));
    let next = claimant(&run, &frontier, "attempt");
    assert_eq!(next.kind, AdmissionKind::Again);
    assert_eq!(next.scope, vec![(0, 3)]);
    assert_eq!(next.class, ClaimantClass::Closed);
    assert_eq!(
        next.misses,
        vec![(0, AdmissionMiss::VisitBudget { budget: 2 })]
    );

    let unhandled = super::run(UNHANDLED_RETRY, &[2], |_, _| resolved(&["retry"], &[]));
    let frontier = frontier_of(&unhandled, &[]);
    assert_eq!(frontier.leaves.len(), 1);
    assert_eq!(frontier.leaves[0].class, LeafClass::Exhausted);
    assert_eq!(frontier.leaves[0].annotation, None);
    assert_eq!(unhandled.leaves(), (0, 1, 0));
}

const UNHANDLED_RETRY: &str = concat!(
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
outcomes.ok = { exit = 0 }
outcomes.retry = { exit = 75 }
"#
);

#[test]
fn a_loop_that_stops_early_closes_its_next_visit_on_the_gate() {
    let run = run(RETRY, &[3], |_, ordinal| {
        if ordinal == 1 {
            resolved(&["retry"], &[])
        } else {
            resolved(&["ok"], &[])
        }
    });
    let frontier = frontier_of(&run, &[]);
    let next = claimant(&run, &frontier, "attempt");
    assert_eq!(next.scope, vec![(0, 3)]);
    assert_eq!(next.class, ClaimantClass::Closed);
    assert!(
        matches!(
            next.misses[0].1,
            AdmissionMiss::ConditionFalse { fact, .. } if fact == run.of("attempt", 2).id
        ),
        "{:?}",
        next.misses
    );
}

#[test]
fn an_unselected_entry_is_closed_as_unselected() {
    let plan = plan(&format!(
        "{}{}",
        HEADER.replace("[\"a\"]", "[\"a\", \"b\"]"),
        "[ritual.summon.a]\ncommand = [\"true\"]\n[ritual.summon.b]\ncommand = [\"true\"]\n"
    ));
    let scheduler = ConsumerScheduler::new(&plan, Vec::new())
        .unwrap()
        .without_entries([node_of(&plan, "b")]);
    let frontier = scheduler
        .frontier(&AdmissionProjection::default(), &HashSet::new())
        .unwrap();
    let b = frontier
        .claimants
        .iter()
        .find(|claimant| claimant.node == node_of(&plan, "b"))
        .unwrap();
    assert_eq!(b.class, ClaimantClass::Closed);
    assert_eq!(b.misses, vec![(0, AdmissionMiss::Unselected)]);
    let a = frontier
        .claimants
        .iter()
        .find(|claimant| claimant.node == node_of(&plan, "a"))
        .unwrap();
    assert_eq!(a.class, ClaimantClass::Admissible);
}

#[test]
fn a_failed_classifier_leaves_its_guarded_reader_closed_on_that_input() {
    let run = run(GUARDED, &[], |node, _| match node {
        "classify" => failed(Disposition::ExecutionFailed),
        _ => resolved(&[], &[]),
    });
    let frontier = frontier_of(&run, &[]);
    let join = claimant(&run, &frontier, "join");
    assert_eq!(join.class, ClaimantClass::Closed);
    assert_eq!(
        join.misses,
        vec![(0, AdmissionMiss::InputUnavailable { input: 0 })]
    );
    assert_eq!(leaf(&run, &frontier, "classify").class, LeafClass::Failure);
}

#[test]
fn a_stopped_group_leaves_its_result_and_never_a_cancelled_member() {
    let stopped = run(FAIL_FAST, &[], |node, _| match node {
        "seed" => resolved(&[], &["value"]),
        _ => resolved(&["fail"], &["note"]),
    });
    let frontier = frontier_of(&stopped, &[]);
    assert!(frontier.finished());
    // `report` consumed the stopped result; `ship` is closed on it.
    assert_eq!(frontier.leaves.len(), 1, "{:?}", frontier.leaves);
    assert_eq!(
        leaf(&stopped, &frontier, "report").class,
        LeafClass::Success
    );
    let ship = claimant(&stopped, &frontier, "ship");
    assert_eq!(ship.class, ClaimantClass::Closed);
    assert!(matches!(
        ship.misses[0].1,
        AdmissionMiss::ConditionFalse { .. }
    ));
}

#[test]
fn every_class_has_a_stable_keyword() {
    assert_eq!(
        [
            LeafClass::Success,
            LeafClass::Failure,
            LeafClass::Exhausted,
            LeafClass::Blocked
        ]
        .map(LeafClass::keyword),
        ["success", "failure", "exhausted", "blocked"]
    );
    assert_eq!(
        [
            ClaimantClass::Active,
            ClaimantClass::Admissible,
            ClaimantClass::Waiting,
            ClaimantClass::Held,
            ClaimantClass::Closed
        ]
        .map(ClaimantClass::keyword),
        ["active", "admissible", "waiting", "held", "closed"]
    );
}

fn claimant_at<'f>(
    run: &Run,
    frontier: &'f DerivedFrontier,
    node: &str,
    scope: &[(usize, u32)],
) -> &'f Claimant {
    let node = node_of(&run.plan, node);
    frontier
        .claimants
        .iter()
        .find(|claimant| claimant.node == node && claimant.scope == scope)
        .unwrap_or_else(|| {
            panic!(
                "no claimant of {node} at {scope:?}: {:?}",
                frontier.claimants
            )
        })
}

#[test]
fn a_continuation_only_member_on_an_exhausted_visit_is_closed_as_not_continuing() {
    let run = run(REVIEW_LOOP, &[2], review_oracle(&["revise", "revise"]));
    let frontier = frontier_of(&run, &[]);
    assert!(frontier.finished());
    let fold = claimant_at(&run, &frontier, "fold", &[(0, 2)]);
    assert_eq!(fold.class, ClaimantClass::Closed);
    assert_eq!(fold.misses, vec![(0, AdmissionMiss::NotContinuing)]);
    let next = claimant_at(&run, &frontier, "review", &[(0, 3)]);
    assert_eq!(
        next.misses,
        vec![(0, AdmissionMiss::VisitBudget { budget: 2 })]
    );
    // `report` claimed the exhaustion: the one success.
    assert_eq!(run.leaves(), (1, 0, 0));
}

#[test]
fn a_missing_state_slot_closes_the_next_visit_on_that_state() {
    let oracle = |node: &str, ordinal: u32| match node {
        "fold" => resolved(&[], &[]),
        other => review_oracle(&["revise", "done"])(other, ordinal),
    };
    let run = run(REVIEW_LOOP, &[3], oracle);
    let frontier = frontier_of(&run, &[]);
    let next = claimant_at(&run, &frontier, "review", &[(0, 2)]);
    assert_eq!(next.kind, AdmissionKind::Again);
    assert_eq!(next.class, ClaimantClass::Closed);
    assert_eq!(
        next.misses,
        vec![(0, AdmissionMiss::StateUnavailable { state: 0 })]
    );
    // `fold` resolved without the plan the next visit needed. Its own
    // result is the reason, not a co-requirement's absence, so it is a
    // success leaf (the model's `stranded_by`: present and false).
    let fold = leaf(&run, &frontier, "fold");
    assert_eq!(fold.class, LeafClass::Success);
}

#[test]
fn an_interrupted_visit_keeps_its_downstream_waiting() {
    // Interrupted while `decide` runs in visit 2.
    let run = run_until(REVIEW_LOOP, &[3], |node, ordinal| {
        (node != "decide" || ordinal == 1).then(|| review_oracle(&["revise"])(node, ordinal))
    });
    let frontier = frontier_of(&run, &[]);
    assert!(!frontier.finished());
    let decide = claimant_at(&run, &frontier, "decide", &[(0, 2)]);
    assert_eq!(decide.class, ClaimantClass::Active);
    assert_eq!(decide.kind, AdmissionKind::When);
    let fold = claimant_at(&run, &frontier, "fold", &[(0, 2)]);
    assert_eq!(fold.class, ClaimantClass::Waiting);
    let report = claimant_at(&run, &frontier, "report", &[]);
    assert_eq!(report.class, ClaimantClass::Waiting);
    let next = claimant_at(&run, &frontier, "review", &[(0, 3)]);
    assert_eq!(next.class, ClaimantClass::Waiting);
    assert!(frontier.leaves.is_empty(), "{:?}", frontier.leaves);
    // The entry's own pending visits are named by their kind.
    let entry = run_until(REVIEW_LOOP, &[3], |node, ordinal| {
        (node != "review" || ordinal == 1).then(|| review_oracle(&["revise"])(node, ordinal))
    });
    let frontier = frontier_of(&entry, &[]);
    let visit = claimant_at(&entry, &frontier, "review", &[(0, 2)]);
    assert_eq!(
        (visit.class, visit.kind),
        (ClaimantClass::Active, AdmissionKind::Again)
    );
    let first = run_until(REVIEW_LOOP, &[3], |node, ordinal| {
        (node != "review").then(|| review_oracle(&["revise"])(node, ordinal))
    });
    let frontier = frontier_of(&first, &[]);
    let visit = claimant_at(&first, &frontier, "review", &[(0, 1)]);
    assert_eq!(
        (visit.class, visit.kind),
        (ClaimantClass::Active, AdmissionKind::FirstVisit)
    );
}

/// Revision 3's F9: a lead-in whose only claimant a gate answered `stop`
/// is a success, not stranded; the gate's own answer is the reason.
#[test]
fn a_lead_in_a_gate_answered_is_a_success_leaf() {
    let text = GATED_LEAD_IN
        .replace("entries = [\"fetch\"]", "entries = [\"fetch\", \"gate\"]")
        .replace(
            "input = [{ from = \"fetch.data\", target = \"/in/data\", access = \"read\" }]\noutcomes.go",
            "outcomes.go",
        );
    let run = run(&text, &[], |node, _| match node {
        "gate" => resolved(&["stop"], &[]),
        _ => resolved(&[], &["data"]),
    });
    let frontier = frontier_of(&run, &[]);
    assert_eq!(frontier.leaves.len(), 2, "{:?}", frontier.leaves);
    assert_eq!(leaf(&run, &frontier, "fetch").class, LeafClass::Success);
    assert_eq!(leaf(&run, &frontier, "gate").class, LeafClass::Success);
}

/// The leaves of a frontier, as (node, class), for comparing two frontiers
/// of the same plan.
fn classes(run: &Run, frontier: &DerivedFrontier) -> Vec<(usize, LeafClass)> {
    frontier
        .leaves
        .iter()
        .map(|leaf| (run.facts.fact(leaf.fact).unwrap().node, leaf.class))
        .collect()
}

#[test]
fn a_fact_a_waiting_claimant_may_still_claim_is_unclaimed_not_a_leaf() {
    // Interrupted while `right` runs: `left` settled and nothing has
    // claimed it yet, but `join` is waiting on `right` and may claim it.
    let interrupted = run_until(JOIN, &[], |node, _| {
        (node != "right").then(|| resolved(&[], &["value"]))
    });
    let frontier = frontier_of(&interrupted, &[]);
    assert!(!frontier.quiescent());
    assert_eq!(
        claimant(&interrupted, &frontier, "join").class,
        ClaimantClass::Waiting
    );
    assert_eq!(frontier.leaves, Vec::new());
    assert_eq!(frontier.unclaimed, vec![interrupted.of("left", 0).id]);
    assert_eq!(interrupted.leaves(), (0, 0, 1));

    // Resumed to quiescence, the same fact is classified by what happened:
    // claimed by `join`, or stranded by `right`'s failure.
    let joined = run(JOIN, &[], |_, _| resolved(&[], &["value"]));
    let frontier = frontier_of(&joined, &[]);
    assert!(frontier.quiescent());
    assert_eq!(frontier.unclaimed, Vec::new());
    assert_eq!(
        classes(&joined, &frontier),
        vec![(node_of(&joined.plan, "join"), LeafClass::Success)]
    );
    let stranded = run(JOIN, &[], |node, _| match node {
        "right" => failed(Disposition::ExecutionFailed),
        _ => resolved(&[], &["value"]),
    });
    let frontier = frontier_of(&stranded, &[]);
    assert!(frontier.quiescent());
    assert_eq!(frontier.unclaimed, Vec::new());
    assert_eq!(leaf(&stranded, &frontier, "left").class, LeafClass::Blocked);
}

#[test]
fn a_settled_failure_a_waiting_claimant_reads_is_no_failure_leaf_yet() {
    // `right` failed while `left` runs. `join` cannot be admitted, but the
    // frontier only knows that once `left` settles, so `right` is not yet
    // a failure leaf; at quiescence it is, with its annotation.
    let interrupted = run_until(JOIN, &[], |node, _| {
        (node == "seed").then(|| resolved(&[], &["value"]))
    });
    // The run stops on `left`, admitted first, with `right` queued; settle
    // `right` as a crash after its result would leave it.
    let mut facts = interrupted.facts.clone();
    let right = interrupted.of("right", 0).id;
    facts
        .settle(right, failed(Disposition::ExecutionFailed))
        .unwrap();
    let frontier = ConsumerScheduler::new(&interrupted.plan, Vec::new())
        .unwrap()
        .frontier(&facts, &HashSet::new())
        .unwrap();
    assert!(!frontier.quiescent());
    assert_eq!(frontier.leaves, Vec::new());
    assert_eq!(frontier.unclaimed, vec![right]);
}

#[test]
fn a_fact_nothing_in_the_plan_can_claim_is_a_leaf_before_quiescence_and_stays_one() {
    // `first` and `second` both read `producer` and nothing reads either.
    // Interrupted while `second` runs, `first`'s fact can never be claimed,
    // so its leaf is already the one quiescence reports.
    for settled in [resolved(&[], &[]), failed(Disposition::ExecutionFailed)] {
        let oracle = |node: &str, _| match node {
            "producer" => resolved(&[], &["value"]),
            "first" => settled.clone(),
            _ => resolved(&[], &[]),
        };
        let interrupted = run_until(super::FAN_OUT, &[], |node, ordinal| {
            (node != "second").then(|| oracle(node, ordinal))
        });
        let early = frontier_of(&interrupted, &[]);
        assert!(!early.quiescent());
        assert_eq!(early.unclaimed, Vec::new());
        let first = node_of(&interrupted.plan, "first");
        let expected = if settled.disposition == Disposition::Resolved {
            LeafClass::Success
        } else {
            LeafClass::Failure
        };
        assert_eq!(classes(&interrupted, &early), vec![(first, expected)]);
        assert_eq!(early.leaves[0].annotation, None);

        let finished = run(super::FAN_OUT, &[], oracle);
        let last = frontier_of(&finished, &[]);
        assert!(last.quiescent());
        assert!(
            classes(&finished, &last).contains(&(first, expected)),
            "{:?}",
            last.leaves
        );
        assert_eq!(last.leaves.len(), 2);
    }
}

#[test]
fn a_branch_whose_only_open_claimant_is_held_is_quiescent() {
    // `second` is held by an ambiguity and nothing reads it: no claimant
    // is active, admissible or waiting, so the branch is quiescent and its
    // leaves are classified, though it is not finished.
    let interrupted = run_until(super::FAN_OUT, &[], |node, _| {
        (node != "second").then(|| resolved(&[], &["value"]))
    });
    let second = interrupted.of("second", 0).id;
    let frontier = frontier_of(&interrupted, &[second]);
    assert!(frontier.quiescent());
    assert!(!frontier.finished());
    assert_eq!(
        claimant(&interrupted, &frontier, "second").class,
        ClaimantClass::Held
    );
    assert_eq!(frontier.unclaimed, Vec::new());
    assert_eq!(
        classes(&interrupted, &frontier),
        vec![(node_of(&interrupted.plan, "first"), LeafClass::Success)]
    );
    // A held claimant something waits on keeps the branch open.
    let join = run_until(JOIN, &[], |node, _| {
        (node != "right").then(|| resolved(&[], &["value"]))
    });
    let held = frontier_of(&join, &[join.of("right", 0).id]);
    assert!(!held.quiescent());
    assert_eq!(held.unclaimed, vec![join.of("left", 0).id]);
}

/// Each potential claimant is one Summon in one scope: the frontier is
/// keyed by (node, scope), and looking a claimant up by that key returns
/// the very claimant the list holds, for every class.
#[test]
fn each_claimant_is_found_by_its_summon_and_scope() {
    let interrupted = run_until(JOIN, &[], |node, _| match node {
        "seed" => Some(resolved(&[], &["value"])),
        _ => None,
    });
    let looped = run(RETRY, &[2], |_, _| resolved(&["retry"], &[]));
    for run in [interrupted, looped] {
        let frontier = frontier_of(&run, &[]);
        assert_ne!(frontier.claimants.len(), 0);
        for claimant in &frontier.claimants {
            assert_eq!(
                frontier.claimant(claimant.node, &claimant.scope),
                Some(claimant),
                "{claimant:?}"
            );
        }
        let keys: HashSet<(usize, VisitPath)> = frontier
            .claimants
            .iter()
            .map(|claimant| (claimant.node, claimant.scope.clone()))
            .collect();
        assert_eq!(keys.len(), frontier.claimants.len(), "one claimant per key");
        assert_eq!(frontier.claimant(usize::MAX, &[]), None);
    }
    let looped = run(RETRY, &[2], |_, _| resolved(&["retry"], &[]));
    let frontier = frontier_of(&looped, &[]);
    let attempt = node_of(&looped.plan, "attempt");
    assert_eq!(
        frontier.claimant(attempt, &[(0, 2)]),
        None,
        "a settled visit is no claimant"
    );
    assert_eq!(
        frontier
            .claimant(attempt, &[(0, 3)])
            .map(|claimant| claimant.class),
        Some(ClaimantClass::Closed)
    );
}
