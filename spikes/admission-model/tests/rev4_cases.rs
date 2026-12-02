//! The plan's §11 cases 17–25, each under `Config::default()` (revision 6).

mod common;

use std::collections::BTreeSet;

use admission_model::checker::check;
use admission_model::config::Config;
use admission_model::engine::FS;
use admission_model::explore::LeafClass;
use admission_model::specimens::{
    back_edge_from_fold, deep_consumer, fail_fast_group, feature_loop, fold_without_when,
    gated_lead_in, nested_back_edge, nested_review_loop, review_on_implement_work, side_branch,
    side_branch_join, split_without_when, two_branch_lead_in, FeatureOpts,
};
use common::{assert_holds, classes, model, run};

/// Case 17: §2.2's loop nested in an outer loop is accepted. Under membership
/// closure, `split` without `when` and `review` anchored on `implement.work`
/// reach their intended refusals, and nothing is refused as overlapping.
#[test]
fn case17_nested_continuation_only_member() {
    let m = model(&nested_review_loop(), Config::default());
    assert!(m.member_names("round").contains("fold"));
    let (c, _e, p) = run(&m, &[("round", 2), ("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let c = check(&model(&split_without_when(), Config::default()));
    assert!(c.has("NonExclusiveAlternatives"), "{:?}", c.refusals);
    assert!(!c.has("OverlappingLoops"));
    let c = check(&model(&review_on_implement_work(), Config::default()));
    assert!(
        c.has("ExitNotGated") && c.has("ExitNotExclusiveWithAgain"),
        "{:?}",
        c.refusals
    );
    assert!(!c.has("OverlappingLoops"));
}

/// Case 18: `log` has scope `review`: it is admitted once per visit, each in
/// its own visit path, and the work ceiling counts it at the budget.
#[test]
fn case18_side_branch_per_visit() {
    let m = model(&side_branch(), Config::default());
    assert_eq!(
        m.worst_case(m.id("log")),
        10,
        "declared max_visits of review"
    );
    let (c, e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for t in &e.terminals {
        let logs = e.acts(t, "log");
        let atts: BTreeSet<String> = logs.iter().map(|f| e.describe(*f)).collect();
        assert_eq!(atts.len(), logs.len(), "one visit path per admission");
        assert!(atts.iter().all(|a| a.starts_with("review#")));
        assert_eq!(logs.len(), e.acts(t, "review").len(), "one log per visit");
    }
}

/// Case 19: `sink` joining `log` with `report` is refused by the
/// uniform-lifting rule.
#[test]
fn case19_side_branch_join_refused() {
    let c = check(&model(&side_branch_join(), Config::default()));
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
    assert_eq!(c.refusals.len(), 1, "{:?}", c.refusals);
}

/// Case 20: An outer fact read only inside an inner loop is claimed.
#[test]
fn case20_deep_consumer_claimed() {
    let m = model(&deep_consumer(), Config::default());
    let (c, e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for t in &e.terminals {
        assert!(e.leaves(t).iter().all(|l| !l.fact.ends_with(":side")));
    }
}

/// Case 21: An outer entry reading an inner gate's notes resolves through the inner
/// loop's exiting visit: the `ic` that `og` consumed.
#[test]
fn case21_nested_back_edge_lookup() {
    let m = model(&nested_back_edge(), Config::default());
    let (c, e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = 0;
    for t in &e.terminals {
        for o in e.acts(t, "outer") {
            if e.describe(o) != "outer#2:outer" {
                continue;
            }
            let og = e
                .acts(t, "og")
                .into_iter()
                .find(|g| e.describe(*g) == "outer#1:og")
                .unwrap();
            // `og` anchors on `ic: ready` or on the inner exhaustion; either
            // way the exiting visit's `ic` is the one in that anchor's visit.
            let anchor = e.anchors(og);
            assert_eq!(anchor.len(), 1);
            let expect = anchor[0].replace("exhaustion:inner", "ic");
            assert!(expect.starts_with("outer#1/inner#") && expect.ends_with(":ic"));
            assert_eq!(e.input(t, o, 1), expect, "the exiting visit's ic");
            seen += 1;
        }
    }
    assert!(seen > 0);
}

/// Case 22: A member that finishes while being stopped has one final record, and no
/// pinned absence contradicts the final facts.
#[test]
fn case22_one_final_record() {
    let m = model(&fail_fast_group(), Config::default());
    let (c, e, p) = run(&m, &[]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut settled_after_stop = false;
    let mut cancelled = false;
    for t in &e.terminals {
        let stopped = t.facts.keys().any(|f| e.describe(*f).contains(":stop:"));
        for s in ["unit", "integ", "e2e"] {
            let f = e.acts(t, s);
            assert_eq!(f.len(), 1, "one Activation, one final record");
            match &t.facts[&f[0]] {
                FS::Cancelled { .. } => cancelled = true,
                FS::Settled(_) if stopped => settled_after_stop = true,
                FS::Settled(_) => {}
                FS::Pending(_) => panic!("no final record"),
            }
        }
    }
    assert!(cancelled && settled_after_stop);
}

/// Case 23: A back-edge input from `fold` is accepted.
#[test]
fn case23_back_edge_from_fold() {
    let m = model(&back_edge_from_fold(), Config::default());
    let (c, e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for t in &e.terminals {
        for r in e.acts(t, "review") {
            let d = e.describe(r);
            let note = e.input(t, r, 2);
            if d == "review#1:review" {
                assert_eq!(note, "Absent");
            } else {
                let prev = d.chars().nth(7).unwrap().to_digit(10).unwrap() - 1;
                assert_eq!(note, format!("review#{prev}:fold"));
            }
        }
    }
}

/// Case 24: A lead-in stranded by `gate: stop` is a `success` leaf. A lead-in
/// stranded by a crashed co-requirement is `blocked`.
#[test]
fn case24_gated_lead_in() {
    let m = model(&gated_lead_in(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let t = e
        .terminals
        .iter()
        .find(|t| e.result(t, e.acts(t, "gate")[0]) == "stop")
        .unwrap();
    assert_eq!(classes(&e, t), vec![LeafClass::Success, LeafClass::Success]);
    let m = model(&two_branch_lead_in(), Config::default());
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    assert!(e.terminals.iter().any(|t| {
        e.result(t, e.acts(t, "right")[0]) == "execution_failed"
            && classes(&e, t) == vec![LeafClass::Blocked, LeafClass::Failure]
    }));
}

/// Case 25: `fold` without `when` is not admitted on a `done` visit or on the final
/// visit.
#[test]
fn case25_fold_without_when() {
    let m = model(&fold_without_when(), Config::default());
    assert!(m.co_skip[m.id("fold")]);
    for budget in 1..=3 {
        let (c, e, p) = run(&m, &[("review", budget)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
        for t in &e.terminals {
            let folds = e.acts(t, "fold").len();
            let revises = e
                .acts(t, "decide")
                .iter()
                .filter(|d| e.result(t, **d) == "revise")
                .count();
            let reviews = e.acts(t, "review").len();
            assert_eq!(folds, reviews - 1, "one fold per continuation");
            assert!(folds <= revises);
        }
    }
}

/// The §2.3 feature loop still holds with every revision-5 rule on.
#[test]
fn feature_loop_under_revision_4() {
    let o = FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, true, false],
        ..FeatureOpts::default()
    };
    let m = model(&feature_loop(&o), Config::default());
    let (c, _e, p) = run(&m, &[("prep", 1), ("plan", 2), ("implement", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}
