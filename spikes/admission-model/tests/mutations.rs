//! Spike plan §4: review-finding mutations (each refused statically, or
//! exhibiting the defect under the revision-2 rule and fixed under revisions 3
//! and 4; `Config::default()` is revision 4)
//! and guardrail mutations (each refused). Property 7 soundness is checked
//! alongside: where the checker refuses for timing, exploration must show it.

mod common;

use admission_model::checker::check;
use admission_model::config::{
    CheckerMode, Config, DecisionPointRule, GroupBody, HistoryRule, LeafRule,
};
use admission_model::explore::LeafClass;
use admission_model::specimens::{
    any_over_parallel, fail_fast_group, feature_loop, non_optional_back_edge,
    optional_from_running_member, optional_from_side_branch, overlapping_loops,
    parallel_sibling_loops, predicate_names_member, review_loop, review_on_implement_work,
    split_without_when, stateless_retry, FeatureOpts,
};
use common::{classes, model, run};

fn small_feature() -> FeatureOpts {
    FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        review_changes: false,
        ..FeatureOpts::default()
    }
}

#[test]
fn m1_rev2_skeleton_refuses_retry_inputs() {
    let cfg = Config {
        back_edge_inputs_in_skeleton: true,
        ..Config::default()
    };
    let m = model(&feature_loop(&FeatureOpts::default()), cfg);
    assert!(m.has_refusal("UnboundedCycle"), "{:?}", m.refusals);
    let m3 = model(&feature_loop(&FeatureOpts::default()), Config::default());
    assert!(!m3.has_refusal("UnboundedCycle"));
}

#[test]
fn m2_unscoped_history_leaks_stale_notes() {
    let cfg = Config {
        history: HistoryRule::Rev2Unscoped,
        ..Config::default()
    };
    let m = model(&feature_loop(&small_feature()), cfg);
    let (_c, e, p) = run(&m, &[("prep", 2), ("plan", 2), ("implement", 1)]);
    let mut leaked = false;
    for t in &e.terminals {
        for f in e.acts(t, "plan") {
            if e.describe(f) == "prep#2/plan#1:plan" && e.input(t, f, 1).starts_with("prep#1/") {
                leaked = true;
            }
        }
    }
    assert!(leaked, "revision 2 hands prep#2/plan#1 the notes of prep#1");
    assert!(!p.stale.is_empty());
    let m3 = model(&feature_loop(&small_feature()), Config::default());
    let (_c, _e, p3) = run(&m3, &[("prep", 2), ("plan", 2), ("implement", 1)]);
    assert!(p3.stale.is_empty(), "{:?}", p3.stale);
}

#[test]
fn m3_rev2_counts_stranded_summarize_as_success() {
    let cfg = Config {
        leaves: LeafRule::Rev2NoBlocked,
        ..Config::default()
    };
    let m = model(&review_loop(true), cfg);
    let (_c, e, _p) = run(&m, &[("review", 1)]);
    let t = e
        .terminals
        .iter()
        .find(|t| {
            e.acts(t, "check")
                .iter()
                .any(|f| e.result(t, *f) == "execution_failed")
        })
        .unwrap();
    assert_eq!(classes(&e, t), vec![LeafClass::Success, LeafClass::Failure]);
}

#[test]
fn m4_joint_space_refuses_the_specimens() {
    let cfg = Config {
        checker_mode: CheckerMode::JointSpace,
        ..Config::default()
    };
    for r in [review_loop(false), feature_loop(&FeatureOpts::default())] {
        let c = check(&model(&r, cfg));
        assert!(
            c.has("NonExclusiveAlternatives"),
            "{}: {:?}",
            r.name,
            c.refusals
        );
        assert!(check(&model(&r, Config::default())).accepted());
    }
}

#[test]
fn mo1_fold_as_decision_point_wastes_fold() {
    let cfg = Config {
        decision_point: DecisionPointRule::FullFrontier,
        ..Config::default()
    };
    let m = model(&review_loop(false), cfg);
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    assert!(
        e.terminals.iter().any(|t| e
            .acts(t, "fold")
            .iter()
            .any(|f| e.describe(*f).starts_with("review#2:"))),
        "fold runs on the final visit"
    );
}

#[test]
fn mo2a_trigger_lists_make_bodies_order_dependent() {
    let cfg = Config {
        group_body: GroupBody::WithTriggers,
        ..Config::default()
    };
    let (c, _e, p) = run(&model(&fail_fast_group(), cfg), &[]);
    assert!(c.accepted());
    assert!(
        !p.admitted_nondeterminism.is_empty(),
        "bodies differ across orders"
    );
    let (_c, _e, p3) = run(&model(&fail_fast_group(), Config::default()), &[]);
    assert!(
        p3.admitted_nondeterminism.is_empty(),
        "{:?}",
        p3.admitted_nondeterminism
    );
}

#[test]
fn mo3_stateless_retry_exact_reuse_without_varying_input() {
    let m = model(&stateless_retry(true, false), Config::default());
    let (c, e, _p) = run(&m, &[("job", 3)]);
    assert!(c.has("ExactReuseWithoutVaryingInput"), "{:?}", c.refusals);
    for t in &e.terminals {
        let first = e
            .acts(t, "job")
            .into_iter()
            .find(|f| e.describe(*f) == "job#1:job")
            .unwrap();
        if e.result(t, first) == "retry" {
            assert!(
                e.acts(t, "publish_result").is_empty(),
                "replayed until exhaustion"
            );
            assert_eq!(e.acts(t, "job").len(), 3);
        }
    }
}

/// Under revision 4's closed membership these two mutations hit their intended
/// guardrails. Under revision 3's membership they were refused, but as
/// `OverlappingLoops` (finding F1): the suites left `prep`'s membership.
#[test]
fn guardrail_split_without_when() {
    let c = check(&model(&split_without_when(), Config::default()));
    assert!(c.has("NonExclusiveAlternatives"), "{:?}", c.refusals);
    let rev3 = Config {
        membership_closed: false,
        ..Config::default()
    };
    let lit = check(&model(&split_without_when(), rev3));
    assert!(lit.has("OverlappingLoops"), "{:?}", lit.refusals);
}

#[test]
fn guardrail_review_anchored_on_implement_work() {
    let c = check(&model(&review_on_implement_work(), Config::default()));
    assert!(c.has("ExitNotGated"), "{:?}", c.refusals);
    assert!(c.has("ExitNotExclusiveWithAgain"), "{:?}", c.refusals);
    let rev3 = Config {
        membership_closed: false,
        ..Config::default()
    };
    let lit = check(&model(&review_on_implement_work(), rev3));
    assert!(lit.has("OverlappingLoops"), "{:?}", lit.refusals);
}

#[test]
fn guardrail_any_over_parallel_producers() {
    let c = check(&model(&any_over_parallel(), Config::default()));
    assert!(c.has("NonExclusiveAlternatives"), "{:?}", c.refusals);
}

#[test]
fn guardrail_predicate_names_member() {
    let c = check(&model(&predicate_names_member(), Config::default()));
    assert!(c.has("PredicateNamesCohortMember"), "{:?}", c.refusals);
}

#[test]
fn guardrail_non_optional_back_edge() {
    let c = check(&model(&non_optional_back_edge(), Config::default()));
    assert!(c.has("NonOptionalBackEdgeInput"), "{:?}", c.refusals);
}

#[test]
fn guardrail_optional_from_running_member() {
    let m = model(&optional_from_running_member(), Config::default());
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    assert!(
        !p.undecided.is_empty() || !p.varying_inputs.is_empty(),
        "exploration exhibits the timing dependence"
    );
}

#[test]
fn guardrail_optional_from_side_branch() {
    let m = model(&optional_from_side_branch(), Config::default());
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    assert!(!p.undecided.is_empty() || !p.varying_inputs.is_empty());
}

#[test]
fn guardrail_parallel_sibling_loops() {
    let m = model(&parallel_sibling_loops(), Config::default());
    assert!(m.has_refusal("ParallelSiblingLoops"), "{:?}", m.refusals);
}

/// Revision 3's membership refuses the overlapping pair. Revision 4's closed
/// membership nests `lb` in `la` instead (finding N5, `tests/rev4_findings.rs`).
#[test]
fn guardrail_overlapping_loops() {
    let rev3 = Config {
        membership_closed: false,
        ..Config::default()
    };
    let m = model(&overlapping_loops(), rev3);
    assert!(m.has_refusal("OverlappingLoops"), "{:?}", m.refusals);
    let m = model(&overlapping_loops(), Config::default());
    assert!(!m.has_refusal("OverlappingLoops"), "{:?}", m.refusals);
}
