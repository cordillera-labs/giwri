//! F1–F11. Each test asserts that the defect is gone under `Config::default()`
//! (now the revision-8 reading, which keeps every revision-4 fix; F2 and F3
//! are resolved by computed scope instead of attachment), and that it is
//! still exhibited under the revision-3 setting that produced it. A setting
//! of the case rules (F5, F8) only acts under `ResolutionRule::Cases`, so it
//! is flipped on `Config::rev7()`; under the walk it has no effect.

mod common;

use std::collections::BTreeSet;

use admission_model::checker::check;
use admission_model::config::{
    AdmissionIdentity, BackEdgeDecided, ClaimScope, CoConjunct, Config, EntryDecisionScope,
    LeafRule, LeaveDirection, MemberFinal, NestedVisitLookup, ScopeRule, SingleAttachment,
    TimingFlag,
};
use admission_model::explore::LeafClass;
use admission_model::specimens::{
    back_edge_from_fold, deep_consumer, fail_fast_group, feature_loop, fold_without_when,
    gated_lead_in, nested_back_edge, nested_review_loop, review_loop, side_branch,
    side_branch_join, two_branch_lead_in, FeatureOpts,
};
use common::{assert_holds, classes, model, run};

fn with(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::default();
    f(&mut c);
    c
}

/// A case-rule setting, flipped on the last revision that had case rules.
fn with7(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::rev7();
    f(&mut c);
    c
}

/// F1 (Major): membership closed under nesting.
#[test]
fn f1_membership_closed_under_nesting() {
    let m = model(&nested_review_loop(), Config::default());
    let (c, _e, p) = run(&m, &[("round", 2), ("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let old = model(&nested_review_loop(), with(|c| c.membership_closed = false));
    assert!(old.has_refusal("OverlappingLoops"), "{:?}", old.refusals);
}

/// F2 (Major): a side branch has the scope of the loop it reads from, so it
/// is admitted once per visit and the ceiling counts it at the budget.
/// Revisions 4–5 reached the same admissions through attachment, which
/// `Config::rev5()` still shows.
#[test]
fn f2_side_branch_scoped_to_its_loop() {
    let m = model(&side_branch(), Config::default());
    assert_eq!(m.scope_name("log").as_deref(), Some("review"));
    let (c, e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let visits = |e: &admission_model::explore::Exploration| -> BTreeSet<String> {
        let t = e
            .terminals
            .iter()
            .find(|t| e.acts(t, "log").len() == 3)
            .expect("three review visits");
        e.acts(t, "log").iter().map(|f| e.attachment(*f)).collect()
    };
    let want: BTreeSet<String> = ["review#1", "review#2", "review#3"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(visits(&e), want, "one scope path per admission");
    let m5 = model(&side_branch(), Config::rev5());
    let (_c, e5, p5) = run(&m5, &[("review", 3)]);
    assert_holds(&p5);
    assert_eq!(
        visits(&e5),
        want,
        "revision 5: one attachment per admission"
    );
    for old in [
        with(|c| c.scope = ScopeRule::Membership),
        Config {
            admission_identity: AdmissionIdentity::Scope,
            ..Config::rev5()
        },
    ] {
        let (c, _e, p) = run(&model(&side_branch(), old), &[("review", 3)]);
        assert!(c.accepted());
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
    }
}

/// F3 (Major): joining the side branch with the loop's real exit is refused by
/// the uniform-lifting rule (revision 6) and by the single-attachment rule
/// (revisions 4–5), and exploration confirms the cross-visit join the refusal
/// is about. Under revision 3 the checker accepted it, and the join either
/// never resolved (a) or stranded silently (b).
#[test]
fn f3_side_branch_join_refused() {
    let m = model(&side_branch_join(), Config::default());
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-visit-join: sink in review#1")),
        "{:#?}",
        p.other
    );
    let m = model(&side_branch_join(), Config::rev5());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("SingleAttachmentViolated"), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-attachment-join: sink joins review#1 and review#2")),
        "{:#?}",
        p.other
    );
    // Rule 0: the same-visit pairing resolves without ambiguity.
    assert!(e
        .terminals
        .iter()
        .any(|t| e.acts(t, "log").len() == 2 && e.acts(t, "sink").len() == 1));
    assert!(!p.other.iter().any(|v| v.starts_with("ambiguous: log")));
    // (a) Revision 3: rule 2 for a frontier input, no check.
    let m = model(&side_branch_join(), Config::rev3());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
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
    // (b) With rule 0 but without the check: the cross pairing strands.
    let b = Config {
        single_attachment: SingleAttachment::Off,
        ..Config::rev5()
    };
    let (c, _e, p) = run(&model(&side_branch_join(), b), &[("review", 2)]);
    assert!(c.accepted());
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("join-disagreement: review")),
        "{:#?}",
        p.other
    );
}

/// F4 (Moderate): claims in any scope; the entry decision scoped to the parent.
#[test]
fn f4_claims_in_any_scope() {
    let m = model(&deep_consumer(), Config::default());
    let (_c, e, p) = run(&m, &[("outer", 1), ("inner", 1)]);
    assert_holds(&p);
    assert!(e
        .terminals
        .iter()
        .all(|t| e.leaves(t).iter().all(|l| l.fact != "outer#1:side")));
    let m = model(&review_loop(false), Config::default());
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    assert!(e.terminals.iter().all(|t| e
        .leaves(t)
        .iter()
        .all(|l| l.fact != "root:prepare" && !l.fact.ends_with(":fold"))));
    // Revision 3: own-or-enclosing claims.
    let old = with(|c| c.claim_scope = ClaimScope::OwnOrEnclosing);
    let m = model(&deep_consumer(), old);
    let (_c, e, _p) = run(&m, &[("outer", 1), ("inner", 1)]);
    assert!(e.terminals.iter().any(|t| e
        .leaves(t)
        .iter()
        .any(|l| l.fact == "outer#1:side" && l.class == LeafClass::Success)));
    // Revision 3 left the entry decision's scope open; the new-visit reading.
    let old = with(|c| {
        c.claim_scope = ClaimScope::OwnOrEnclosing;
        c.entry_decision_scope = EntryDecisionScope::NewVisit;
    });
    let m = model(&review_loop(false), old);
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    assert!(e.terminals.iter().any(|t| e.leaves(t).iter().any(|l| {
        l.class == LeafClass::Success && (l.fact == "root:prepare" || l.fact.ends_with(":fold"))
    })));
}

/// F5 (Moderate): back-edge lookups descend through the inner loop's exiting
/// visit.
#[test]
fn f5_nested_back_edge_descends_by_exit() {
    let m = model(&nested_back_edge(), Config::default());
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let old = with7(|c| c.nested_lookup = NestedVisitLookup::Literal);
    let (c, _e, p) = run(
        &model(&nested_back_edge(), old),
        &[("outer", 2), ("inner", 2)],
    );
    assert!(c.accepted());
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("nested-visit-lookup: ic")),
        "{:#?}",
        p.other
    );
}

/// F6 (Moderate): one final record per member; no pinned absence goes stale.
#[test]
fn f6_one_final_record_per_member() {
    let o = FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        review_changes: false,
        plan_revise: false,
        outer_revise: false,
        ..FeatureOpts::default()
    };
    let b = [("prep", 1), ("plan", 1), ("implement", 2)];
    let (c, _e, p) = run(&model(&fail_fast_group(), Config::default()), &[]);
    assert!(c.accepted());
    assert_holds(&p);
    let (_c, _e, p) = run(&model(&feature_loop(&o), Config::default()), &b);
    assert_holds(&p);
    let old = with(|c| c.member_final = MemberFinal::MergePrecedence);
    let (c, _e, p) = run(&model(&fail_fast_group(), old), &[]);
    assert!(c.accepted());
    assert!(
        p.undecided
            .iter()
            .any(|v| v.starts_with("late-appearance: root:fixit")),
        "{:#?}",
        p.undecided
    );
    let (_c, _e, p) = run(&model(&feature_loop(&o), old), &b);
    assert!(
        p.undecided.iter().any(|v| v.contains(":implement input")),
        "{:#?}",
        p.undecided
    );
}

/// F7 (Minor): a back-edge input from `fold` is decided at visit n's anchor.
#[test]
fn f7_back_edge_decided_at_anchor() {
    let m = model(&back_edge_from_fold(), Config::default());
    let (c, _e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let old = with(|c| c.back_edge_decided = BackEdgeDecided::DecisionPoint);
    assert!(check(&model(&back_edge_from_fold(), old)).has("UndecidedBackEdgeInput"));
}

/// F8 (Minor): "exiting visit" in execution order.
#[test]
fn f8_rule3_exiting_visit() {
    let deciding_plan = |cfg: Config| {
        let m = model(&review_loop(false), cfg);
        let (_c, e, _p) = run(&m, &[("review", 2)]);
        e.terminals.iter().all(|t| {
            let reviews = e.acts(t, "review");
            let last = *reviews.iter().max_by_key(|f| e.describe(**f)).unwrap();
            e.acts(t, "report")
                .first()
                .is_none_or(|&rep| e.input(t, rep, 0) == e.state(t, last, 0))
        })
    };
    assert!(deciding_plan(Config::default()));
    assert!(deciding_plan(Config::rev7()));
    assert!(!deciding_plan(
        with7(|c| c.leave = LeaveDirection::WalkExit)
    ));
    // The walk has no direction to choose: the setting is inert under it.
    assert!(deciding_plan(with(|c| c.leave = LeaveDirection::WalkExit)));
}

/// F9 (Minor): a gate-stranded lead-in is `success`; a lead-in stranded by a
/// crashed co-requirement is `blocked`.
#[test]
fn f9_gated_lead_in_is_success() {
    let left_class = |cfg: Config| {
        let m = model(&gated_lead_in(), cfg);
        let (_c, e, _p) = run(&m, &[("review", 1)]);
        let t = e
            .terminals
            .iter()
            .find(|t| e.result(t, e.acts(t, "gate")[0]) == "stop")
            .unwrap()
            .clone();
        e.leaves(&t)
            .into_iter()
            .find(|l| l.fact == "root:left")
            .unwrap()
            .class
    };
    assert_eq!(left_class(Config::default()), LeafClass::Success);
    assert_eq!(
        left_class(with(|c| c.leaves = LeafRule::Rev3LeadInExample)),
        LeafClass::Blocked
    );
    let m = model(&two_branch_lead_in(), Config::default());
    let (_c, e, _p) = run(&m, &[("review", 2)]);
    let t = e
        .terminals
        .iter()
        .find(|t| {
            e.result(t, e.acts(t, "left")[0]) == "resolved"
                && e.result(t, e.acts(t, "right")[0]) == "execution_failed"
        })
        .unwrap();
    assert_eq!(classes(&e, t), vec![LeafClass::Blocked, LeafClass::Failure]);
}

/// F10 (Minor): "a continuation follows". A `fold` without `when` is admitted
/// neither on a `done` visit nor on the final visit.
#[test]
fn f10_continuation_follows() {
    let m = model(&fold_without_when(), Config::default());
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for t in &e.terminals {
        for f in e.acts(t, "fold") {
            let visit = e.describe(f).replace(":fold", "");
            assert_ne!(visit, "review#2", "fold on the final visit");
            let d = e
                .acts(t, "decide")
                .into_iter()
                .find(|d| e.describe(*d) == format!("{visit}:decide"))
                .unwrap();
            assert_eq!(e.result(t, d), "revise", "fold on a done visit");
        }
        assert!(e.leaves(t).iter().all(|l| !l.fact.ends_with(":fold")));
    }
    let old = with(|c| c.co_conjunct = CoConjunct::NotExhausted);
    let m = model(&fold_without_when(), old);
    let (_c, e, _p) = run(&m, &[("review", 2)]);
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

/// F11 (Minor): the timing flag over reachable states is exact when the
/// alphabet makes one suite the only possible stop trigger.
#[test]
fn f11_reachable_timing_flag_is_exact() {
    let o = FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, false, false],
        ..FeatureOpts::default()
    };
    let b = [("prep", 1), ("plan", 2), ("implement", 3)];
    // At implement budget 3 the revision-8 walk hands `implement#3` the
    // review population of `implement#1` (finding U1, `tests/rev8_findings`),
    // which property 4 reports; the timing flag is unaffected. So the flag
    // is checked under the refined walk, which equals the case rules.
    let (c, _e, p) = run(&model(&feature_loop(&o), Config::rev8_refined()), &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(
        p.flagged_not_varying.is_empty(),
        "{:?}",
        p.flagged_not_varying
    );
    assert!(!c.flagged.contains(&("implement".to_string(), 3)));
    assert!(c.flagged.contains(&("implement".to_string(), 4)));
    let old = Config {
        timing_flag: TimingFlag::Syntactic,
        ..Config::rev8_refined()
    };
    let (_c, _e, p) = run(&model(&feature_loop(&o), old), &b);
    assert!(
        p.flagged_not_varying
            .contains(&("implement".to_string(), 3)),
        "{:?}",
        p.flagged_not_varying
    );
}
