//! Characterization tests for FINDINGS.md: each pins a defect or an
//! underdetermined rule of the admission plan (revision 3) with a minimal case,
//! and, where one exists, the refinement that removes it.

mod common;

use admission_model::checker::check;
use admission_model::config::{
    BackEdgeDecided, ClaimScope, Config, EntryDecisionScope, LeaveDirection, NestedVisitLookup,
};
use admission_model::explore::LeafClass;
use admission_model::specimens::{
    back_edge_from_fold, deep_consumer, fail_fast_group, feature_loop, fold_without_when,
    gated_lead_in, nested_back_edge, nested_review_loop, review_loop, side_branch,
    side_branch_join, FeatureOpts,
};
use common::{assert_holds, model, run};

/// F1 (Major): §5.2 membership is "nodes on a skeleton path from the entry to
/// a back-edge dependency". An inner loop's continuation-only member (`fold`)
/// is on no path to the outer back edge, so the inner loop is not a subset of
/// the outer one and the forest check refuses a properly nested loop.
#[test]
fn f1_nested_loop_with_continuation_only_member_is_refused_as_overlapping() {
    let lit = model(&nested_review_loop(), Config::default());
    assert!(lit.has_refusal("OverlappingLoops"), "{:?}", lit.refusals);
    let cfg = Config {
        membership_closed: true,
        ..Config::default()
    };
    let m = model(&nested_review_loop(), cfg);
    let (c, _e, p) = run(&m, &[("round", 2), ("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// F2 (Major): an iteration-spanning side branch outside the loop has root
/// context (it is not a member), so it is admitted once per visit in ONE
/// scope under different anchors — contradicting §4.3 "at most once per
/// scope", spike property 1, and the §4.4 work ceiling (product of enclosing
/// budgets = 1). §7.2 says side branches "run once per visit by design".
#[test]
fn f2_side_branch_admitted_per_visit_in_one_scope() {
    let m = model(&side_branch(), Config::default());
    let (c, e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "the checker accepts it: {:?}", c.refusals);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: log admitted 3 times in scope root")),
        "{:?}",
        p.at_most_once
    );
    assert!(
        p.ceiling.iter().any(|v| v.starts_with("log: 3")),
        "{:?}",
        p.ceiling
    );
    assert!(e.terminals.iter().any(|t| e.acts(t, "log").len() == 3));
}

/// F3 (Major): a consumer of a per-visit side branch. (a) Literal §5.4: rule 2
/// assumes one Activation of P per visit; `log` has one per review round in
/// root, so `sink`'s own frontier input is ambiguous and `sink` is never
/// admitted. (b) Even resolving frontier inputs to the anchor, rule 3's
/// uniqueness argument ("continuation exits are exclusive") ignores
/// side-branch exits, which §7.2 leaves unrestricted: joining round 1's log
/// with the final report leaves the loop twice, and rule 5 has no answer.
/// The checker accepts the Ritual in both readings.
#[test]
fn f3_side_branch_join_breaks_rule3_uniqueness() {
    let m = model(&side_branch_join(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "checker accepts: {:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("ambiguous: log resolves to 2 facts (blocks sink)")),
        "{:#?}",
        p.other
    );
    assert!(e
        .terminals
        .iter()
        .filter(|t| e.acts(t, "log").len() == 2)
        .all(|t| e.acts(t, "sink").is_empty()));
    let cfg = Config {
        frontier_inputs_use_anchor: true,
        ..Config::default()
    };
    let m = model(&side_branch_join(), cfg);
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted());
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("join-disagreement: review")),
        "{:#?}",
        p.other
    );
    assert!(e
        .terminals
        .iter()
        .any(|t| e.acts(t, "log").len() == 2 && e.acts(t, "sink").len() == 1));
}

/// F4 (Moderate): §6 claims count only decisions "in the fact's own scope or
/// an enclosing scope". (a) If a loop entry's decision is scoped to its new
/// visit, every lead-in fact and every `previous` source (fold.plan) is a
/// spurious `success` leaf. (b) Even with the entry's decision scoped to the
/// parent visit, a fact consumed only by an inner-loop member is unclaimed.
#[test]
fn f4_claims_miss_deeper_consumers() {
    let cfg = Config {
        entry_decision_scope: EntryDecisionScope::NewVisit,
        ..Config::default()
    };
    let m = model(&review_loop(false), cfg);
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    let spurious = e.terminals.iter().any(|t| {
        e.leaves(t).iter().any(|l| {
            l.class == LeafClass::Success && (l.fact == "root:prepare" || l.fact.ends_with(":fold"))
        })
    });
    assert!(spurious);
    let m = model(&deep_consumer(), Config::default());
    let (_c, e, _p) = run(&m, &[("outer", 1), ("inner", 1)]);
    assert!(e.terminals.iter().any(|t| e
        .leaves(t)
        .iter()
        .any(|l| l.fact == "outer#1:side" && l.class == LeafClass::Success)));
    let fixed = Config {
        claim_scope: ClaimScope::Any,
        ..Config::default()
    };
    let m = model(&deep_consumer(), fixed);
    let (_c, e, _p) = run(&m, &[("outer", 1), ("inner", 1)]);
    assert!(e
        .terminals
        .iter()
        .all(|t| e.leaves(t).iter().all(|l| l.fact != "outer#1:side")));
}

/// F5 (Moderate): rule 1 ("P's fact in visit n−1"), `previous`, and `again`
/// atoms are undefined when P is nested in an inner loop of the entry's loop:
/// visit n−1 holds one P per inner visit.
#[test]
fn f5_back_edge_from_nested_member_is_ambiguous() {
    let m = model(&nested_back_edge(), Config::default());
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("nested-visit-lookup: ic")),
        "{:#?}",
        p.other
    );
    let cfg = Config {
        nested_lookup: NestedVisitLookup::ViaExitHistory,
        ..Config::default()
    };
    let m = model(&nested_back_edge(), cfg);
    let (_c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert_holds(&p);
}

/// F6 (Moderate): §4.8 merge precedence ("a member's own settlement wins over
/// cancellation") makes `cancelled` defeasible. A consumer admitted on the
/// group result pins a cancelled member's artifact as absent, and the
/// member's real result then arrives. §4.1's "settled or never admissible"
/// treats cancelled as final, so the checker accepts.
#[test]
fn f6_merge_precedence_makes_pinned_absence_stale() {
    let cfg = Config {
        late_member_results: true,
        ..Config::default()
    };
    let m = model(&fail_fast_group(), cfg);
    let (c, _e, p) = run(&m, &[]);
    assert!(c.accepted());
    assert!(
        p.undecided
            .iter()
            .any(|v| v.starts_with("late-appearance: root:fixit")),
        "{:#?}",
        p.undecided
    );
    let o = FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        review_changes: false,
        plan_revise: false,
        outer_revise: false,
        ..FeatureOpts::default()
    };
    let m = model(&feature_loop(&o), cfg);
    let (_c, _e, p) = run(&m, &[("prep", 1), ("plan", 1), ("implement", 2)]);
    assert!(
        p.undecided.iter().any(|v| v.contains(":implement input")),
        "{:#?}",
        p.undecided
    );
}

/// F7 (Minor): §4.4 requires a back-edge input to be decided "by the decision
/// point of visit n−1"; §4.1 requires it at visit n's anchor. A back-edge input
/// from `fold` (after the decision point, before visit n's anchor) is refused
/// by the first and is deterministic in every run.
#[test]
fn f7_back_edge_decided_at_decision_point_is_imprecise() {
    let m = model(&back_edge_from_fold(), Config::default());
    let (c, _e, p) = run(&m, &[("review", 3)]);
    assert!(c.has("UndecidedBackEdgeInput"), "{:?}", c.refusals);
    assert_holds(&p);
    let cfg = Config {
        back_edge_decided: BackEdgeDecided::Anchor,
        ..Config::default()
    };
    assert!(check(&model(&back_edge_from_fold(), cfg)).accepted());
}

/// F8 (Minor): "the visit through which the anchor history leaves L_P" read
/// in the walk's direction is visit 1 (the walk leaves into the lead-in), so
/// `report` would receive round 1's plan instead of the deciding round's.
#[test]
fn f8_rule3_leave_direction() {
    let cfg = Config {
        leave: LeaveDirection::WalkExit,
        ..Config::default()
    };
    let m = model(&review_loop(false), cfg);
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    let wrong = e.terminals.iter().any(|t| {
        e.acts(t, "report").first().is_some_and(|&rep| {
            e.input(t, rep, 0) == "root:prepare" && e.acts(t, "review").len() == 2
        })
    });
    assert!(wrong, "walk-direction exit hands report visit 1's plan");
}

/// F9 (Minor): §6 defines `blocked` as "impossible only because a
/// co-requirement is final-absent", then lists "a resolved lead-in of a loop
/// whose visit 1 never came". A lead-in stranded by a gate *decision* (atom
/// false, nothing absent) is `success` under the definition.
#[test]
fn f9_gated_lead_in_is_success_not_blocked() {
    let m = model(&gated_lead_in(), Config::default());
    let (_c, e, _p) = run(&m, &[("review", 1)]);
    let t = e
        .terminals
        .iter()
        .find(|t| e.result(t, e.acts(t, "gate")[0]) == "stop")
        .unwrap();
    let leaves = e.leaves(t);
    assert!(
        leaves
            .iter()
            .any(|l| l.fact == "root:left" && l.class == LeafClass::Success),
        "{leaves:?}"
    );
}

/// F10 (Minor): continuation-only skipping adds "this visit is not exhausted",
/// not "a continuation follows". A `fold` without `when` runs on every `done`
/// visit, and its unclaimed plan is a `success` leaf.
#[test]
fn f10_continuation_only_without_when_runs_on_done_visits() {
    let m = model(&fold_without_when(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let t = e
        .terminals
        .iter()
        .find(|t| {
            e.acts(t, "decide")
                .iter()
                .any(|d| e.describe(*d) == "review#1:decide" && e.result(t, *d) == "done")
        })
        .unwrap();
    assert!(
        e.leaves(t)
            .iter()
            .any(|l| l.fact == "review#1:fold" && l.class == LeafClass::Success),
        "{:?}",
        e.leaves(t)
    );
}
