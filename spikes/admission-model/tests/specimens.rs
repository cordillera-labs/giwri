//! Properties 1–7 on the specimens the plan claims are legal (spike plan §4).

mod common;

use std::collections::BTreeSet;

use admission_model::config::Config;
use admission_model::explore::LeafClass;
use admission_model::specimens::{
    fail_fast_group, feature_loop, lead_in_chain, repair, review_loop, reviewers_quorum, shards,
    stateless_retry, two_branch_lead_in, votes, FeatureOpts,
};
use common::{assert_holds, classes, model, run};

#[test]
fn repair_specimen() {
    let m = model(&repair(), Config::default());
    let (c, e, p) = run(&m, &[]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = BTreeSet::new();
    for t in &e.terminals {
        let b = e.acts(t, "b");
        let Some(&b) = b.first() else { continue };
        let br = e.result(t, b);
        seen.insert(br.clone());
        let cs = e.acts(t, "c");
        let ds = e.acts(t, "d");
        match br.as_str() {
            "resolved" => assert!(ds.len() == 1 && cs.is_empty()),
            "contract_failed:slot_kind_mismatch" | "contract_failed:slot_missing" => {
                assert!(ds.is_empty() && cs.len() == 1);
                let a = e.acts(t, "a")[0];
                assert_eq!(
                    e.input(t, cs[0], 0),
                    e.describe(a),
                    "C receives the A that B consumed"
                );
                let evidence = e.input(t, cs[0], 2);
                if br.ends_with("slot_kind_mismatch") {
                    assert_ne!(evidence, "Absent");
                } else {
                    assert_eq!(evidence, "Absent");
                }
                assert_eq!(classes(&e, t), vec![LeafClass::Success]);
            }
            "execution_failed" => {
                let leaves = e.leaves(t);
                assert_eq!(leaves.len(), 1, "{leaves:?}");
                assert_eq!(leaves[0].class, LeafClass::Failure);
                assert!(
                    leaves[0]
                        .annotation
                        .as_deref()
                        .unwrap_or("")
                        .contains("d required b.file"),
                    "{leaves:?}"
                );
            }
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
}

#[test]
fn review_loop_specimen() {
    let m = model(&review_loop(false), Config::default());
    for budget in 1..=3 {
        let (c, e, p) = run(&m, &[("review", budget)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
        let mut exhausted_seen = false;
        for t in &e.terminals {
            for f in e.acts(t, "fold") {
                assert!(
                    !e.describe(f).contains(&format!("review#{budget}:")),
                    "fold not admitted on the final visit"
                );
            }
            let reviews = e.acts(t, "review");
            let last = *reviews.iter().max_by_key(|f| e.describe(**f)).unwrap();
            if let Some(&rep) = e.acts(t, "report").first() {
                assert_eq!(
                    e.input(t, rep, 0),
                    e.state(t, last, 0),
                    "report receives the deciding visit's plan"
                );
                if e.alt(t, rep) == 1 {
                    exhausted_seen = true;
                    assert!(e.describe(last).contains(&format!("review#{budget}:")));
                }
            }
            for r in &reviews {
                let d = e.describe(*r);
                if d.contains("review#1:") {
                    assert_eq!(
                        e.state(t, *r, 0),
                        e.describe(e.acts(t, "prepare")[0]),
                        "initial"
                    );
                }
            }
        }
        assert!(exhausted_seen, "exhaustion reachable at budget {budget}");
    }
}

#[test]
fn review_loop_check_crash_is_failure_plus_blocked() {
    let m = model(&review_loop(true), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = false;
    for t in &e.terminals {
        let crashed = e
            .acts(t, "check")
            .into_iter()
            .any(|f| e.result(t, f) == "execution_failed");
        if crashed {
            seen = true;
            assert_eq!(
                classes(&e, t),
                vec![LeafClass::Blocked, LeafClass::Failure],
                "{:?}",
                e.leaves(t)
            );
        }
    }
    assert!(seen);
}

fn feature_checks(opts: &FeatureOpts, budgets: &[(&str, u32)]) {
    let m = model(&feature_loop(opts), Config::default());
    let (c, e, p) = run(&m, budgets);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut outer_exhaustion = false;
    for t in &e.terminals {
        for f in e.acts(t, "plan") {
            let d = e.describe(f);
            if d.ends_with("plan#1:plan") {
                assert_eq!(
                    e.input(t, f, 1),
                    "Absent",
                    "{d}: no notes on visit 1 of every feature round"
                );
                let prep_visit = d.split('/').next().unwrap().to_string();
                assert_eq!(
                    e.state(t, f, 0),
                    format!("{prep_visit}:prep"),
                    "initial re-selected per prep visit"
                );
            } else {
                let notes = e.input(t, f, 1);
                let expect = d.replace("plan#2:plan", "plan#1:plan_check");
                assert_eq!(notes, expect, "plan#2 receives plan#1's notes");
            }
        }
        for f in e.acts(t, "escalate") {
            let imp = e.acts(t, "implement");
            let last = imp.iter().map(|i| e.describe(*i)).max().unwrap();
            let shards = e.input(t, f, 1);
            assert!(
                shards.starts_with(last.trim_end_matches(":implement")),
                "{shards} from {last}"
            );
        }
        if e.render(t).keys().any(|k| k.ends_with(":exhaustion:prep")) {
            outer_exhaustion = true;
            assert!(e
                .leaves(t)
                .iter()
                .any(|l| l.class == LeafClass::Exhausted && l.fact.ends_with("exhaustion:prep")));
        }
    }
    if budgets.iter().any(|(n, b)| *n == "prep" && *b == 1) && opts.outer_revise {
        assert!(outer_exhaustion);
    }
}

#[test]
fn feature_loop_specimen_expansion() {
    let o = FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, false, false],
        ..FeatureOpts::default()
    };
    feature_checks(&o, &[("prep", 1), ("plan", 2), ("implement", 2)]);
    feature_checks(&o, &[("prep", 2), ("plan", 2), ("implement", 1)]);
}

#[test]
fn feature_loop_specimen_static_group() {
    let o = FeatureOpts {
        expansion: false,
        suite_fail: [true, true, false],
        ..FeatureOpts::default()
    };
    feature_checks(&o, &[("prep", 1), ("plan", 1), ("implement", 2)]);
}

#[test]
fn feature_loop_specimen_suite_crashes() {
    let o = FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        suite_crash: true,
        plan_revise: false,
        outer_revise: false,
        review_changes: false,
        ..FeatureOpts::default()
    };
    feature_checks(&o, &[("prep", 1), ("plan", 1), ("implement", 2)]);
}

#[test]
fn cohort_specimens() {
    for r in [
        reviewers_quorum(),
        shards(&[0, 1, 2, 3]),
        votes(&[0, 1, 2, 3]),
        fail_fast_group(),
    ] {
        let m = model(&r, Config::default());
        let (c, _e, p) = run(&m, &[]);
        assert!(c.accepted(), "{}: {:?}", m.name, c.refusals);
        assert_holds(&p);
    }
}

#[test]
fn lead_in_specimens() {
    let m = model(&lead_in_chain(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for t in &e.terminals {
        let reviews = e.acts(t, "review");
        if e.acts(t, "prepare")
            .iter()
            .all(|f| e.result(t, *f) != "resolved")
        {
            assert!(reviews.is_empty(), "a failed lead-in mints no LoopVisit");
        }
        let ins: BTreeSet<String> = reviews.iter().map(|r| e.input(t, *r, 1)).collect();
        assert!(
            ins.len() <= 1,
            "a lead-in input is read identically on every visit: {ins:?}"
        );
    }
    let m = model(&two_branch_lead_in(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = false;
    for t in &e.terminals {
        let l = e.result(t, e.acts(t, "left")[0]);
        let r = e.result(t, e.acts(t, "right")[0]);
        if l == "resolved" && r == "execution_failed" {
            seen = true;
            assert_eq!(
                classes(&e, t),
                vec![LeafClass::Blocked, LeafClass::Failure],
                "{:?}",
                e.leaves(t)
            );
        }
    }
    assert!(seen);
}

#[test]
fn stateless_retry_specimens() {
    for (reuse, varying) in [(false, false), (true, true)] {
        let m = model(&stateless_retry(reuse, varying), Config::default());
        let (c, e, p) = run(&m, &[("job", 3)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
        assert!(e
            .terminals
            .iter()
            .any(|t| !e.acts(t, "publish_result").is_empty()));
    }
}
