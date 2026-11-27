//! New findings against revision 4 (FINDINGS.md §7, N1–N5). Each pins the
//! defect under `Config::rev4()` (the literal revision-4 reading) and, where
//! one exists, the refinement that removes it. `tests/rev5_findings.rs`
//! shows each resolved under `Config::rev5()` (revision 5).

mod common;

use admission_model::checker::check;
use admission_model::config::{AttachmentRule, Config, Recovery, SingleAttachment};
use admission_model::specimens::{
    fail_fast_group, feature_loop, final_join, review_loop, side_branch_chain, side_branch_join,
    FeatureOpts,
};
use common::{assert_holds, model, run};

fn with(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::rev4();
    f(&mut c);
    c
}

/// N1 (Major): attachment is not inherited by a consumer of a side branch.
/// `log2`'s only anchor fact is `log#k`, whose visit path (its scope) is root,
/// so `log2` attaches to root, is not a side branch, and is admitted once per
/// review visit with one attachment. That is F2 again, one step downstream,
/// and rule 2's uniqueness premise ("only side branches attach more than once
/// per scope") fails for it.
#[test]
fn n1_attachment_not_inherited_downstream_of_a_side_branch() {
    let m = model(&side_branch_chain(), Config::rev4());
    assert!(m.side[m.id("log")] && !m.side[m.id("log2")]);
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "the checker accepts: {:?}", c.refusals);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: log2 admitted 2 times in scope root")),
        "{:?}",
        p.at_most_once
    );
    assert!(
        p.ceiling.iter().any(|v| v.starts_with("log2: 2")),
        "{:?}",
        p.ceiling
    );
    // The refinement: anchors contribute their attachment, and a consumer of a
    // side-branch fact is a side branch.
    let fixed = with(|c| c.attachment = AttachmentRule::Inherited);
    let m = model(&side_branch_chain(), fixed);
    assert!(m.side[m.id("log2")] && m.side[m.id("tally")]);
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    // Rule 3 for a side-branch producer: `tally`'s non-frontier `log.out` is
    // the `log` of the visit its own anchor came from.
    for t in &e.terminals {
        for f in e.acts(t, "tally") {
            assert_eq!(
                e.attachment(f),
                e.attachment(e.input_fact(t, f, 1)),
                "tally's log.out shares tally's attachment"
            );
        }
    }
    // Without rule 3 for side branches, the same read is ambiguous.
    let rule2 = with(|c| {
        c.attachment = AttachmentRule::Inherited;
        c.side_branches_rule3 = false;
    });
    let (_c, _e, p) = run(&model(&side_branch_chain(), rule2), &[("review", 2)]);
    assert!(
        p.other.iter().any(|v| v.starts_with("ambiguous: log ")),
        "{:#?}",
        p.other
    );
}

/// N2 (Moderate): read without a `GroupStop` condition, §4.8's recovery rule
/// ("a member Activation with no Waking gets the final record `cancelled`")
/// cancels a member although no stop fired. Count forms then run over a
/// cancelled member, so a coordinator crash turns `pass` into the empty
/// outcome set (formerly `group_outcome_unmatched`): the cohort outcome
/// depends on crash timing. The
/// checker, which cancels only after a stop, accepts.
#[test]
fn n2_recovery_cancel_without_group_stop() {
    let lit = with(|c| c.recovery = Recovery::Unconditional);
    let m = model(&fail_fast_group(), lit);
    let (c, e, p) = run(&m, &[]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.admitted_nondeterminism
            .iter()
            .any(|v| v.starts_with("root:cohort:suites recorded differently")),
        "{:#?}",
        p.admitted_nondeterminism
    );
    assert!(e.terminals.iter().any(|t| {
        let suites = t
            .facts
            .keys()
            .copied()
            .find(|f| e.describe(*f) == "root:cohort:suites")
            .unwrap();
        e.result(t, suites) == "{}"
            && !t.facts.keys().any(|f| e.describe(*f).contains(":stop:"))
    }));
    let (_c, _e, p) = run(&model(&fail_fast_group(), Config::rev4()), &[]);
    assert_holds(&p);
}

/// N3 (Minor): the single-attachment rule as worded, "both must descend from
/// ONE fact of L", refuses a join of two consumers that each use §2.2's
/// `any [done, exhausted]` idiom. Statically, `report` descends from
/// `decide: done` or from the exhaustion, never from one fact. Exploration
/// finds no cross-visit join. Every once-per-parent-visit fact of a loop lies
/// in its exiting visit, so "each descends from SOME such fact" is sound.
#[test]
fn n3_single_attachment_one_fact_refuses_final_join() {
    let m = model(&final_join(), Config::rev4());
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("SingleAttachmentViolated"), "{:?}", c.refusals);
    assert_holds(&p);
    let fixed = with(|c| c.single_attachment = SingleAttachment::AnyOnceFact);
    let (c, _e, p) = run(&model(&final_join(), fixed), &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    // The refinement still refuses F3's join.
    assert!(check(&model(&side_branch_join(), fixed)).has("SingleAttachmentViolated"));
}

/// N4 (Minor): the §4.4 work ceiling multiplies a side branch by the budgets
/// of the loops it exits, even when its frontier is a once-per-parent-visit
/// fact. `report` runs once but counts 10; §2.3's `escalate` runs at most once
/// per `prep` visit but counts 5 × 10.
#[test]
fn n4_ceiling_counts_once_per_visit_exits_at_the_budget() {
    let m = model(&review_loop(false), Config::rev4());
    assert!(m.side[m.id("report")]);
    assert_eq!(m.worst_case(m.id("report")), 10);
    let (_c, e, _p) = run(&m, &[("review", 3)]);
    assert!(e.terminals.iter().all(|t| e.acts(t, "report").len() <= 1));
    let f = model(&feature_loop(&FeatureOpts::default()), Config::rev4());
    assert_eq!(f.worst_case(f.id("escalate")), 50);
    assert_eq!(f.worst_case(f.id("deliver")), 5);
    let o = FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        plan_revise: false,
        review_changes: false,
        ..FeatureOpts::default()
    };
    let m = model(&feature_loop(&o), Config::rev4());
    let (_c, e, _p) = run(&m, &[("prep", 2), ("plan", 1), ("implement", 2)]);
    let most = e
        .terminals
        .iter()
        .map(|t| e.acts(t, "escalate").len())
        .max()
        .unwrap();
    assert!(most <= 2, "at most one escalate per prep visit");
}

/// N5 (Moderate): closed membership (F1's fix) turns the formerly overlapping
/// pair `la ⊃ lb` into a nesting, where `la`'s `again` names `ga`, a gate
/// inside `lb` that is not `lb`'s exit gate. Every `lb` visit's `ga` is then a
/// decision point for `la`. §7.2 rule 2 restricts Summons that reach a
/// continuation, not the continuation edge itself, so nothing refuses it.
/// Exploration records two `Exhaustion` facts for one `la` visit, and two
/// decisions for one `LoopVisitKey`.
#[test]
fn n5_outer_again_on_a_non_exit_gate_of_a_nested_loop() {
    use admission_model::specimens::overlapping_loops;
    let m = model(&overlapping_loops(), Config::rev4());
    assert!(m.refusals.is_empty(), "{:?}", m.refusals);
    assert!(m.member_names("la").is_superset(&m.member_names("lb")));
    let (c, _e, p) = run(&m, &[("la", 2), ("lb", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("two-exhaustions: la#2")),
        "{:#?}",
        p.other
    );
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.starts_with("loopvisit-conflict: la#2:la")),
        "{:#?}",
        p.at_most_once
    );
    let fixed = with(|c| c.again_exit_gated = true);
    assert!(check(&model(&overlapping_loops(), fixed)).has("AgainNotExitGated"));
    // The refinement accepts every specimen's nested `again` (none names a
    // nested member) and F5's case, whose nested read is an optional input.
    for r in [
        admission_model::specimens::nested_back_edge(),
        admission_model::specimens::nested_review_loop(),
        feature_loop(&FeatureOpts::default()),
    ] {
        assert!(check(&model(&r, fixed)).accepted(), "{}", r.name);
    }
}

/// The refinements together (`Config::rev4_refined`) wrongly refuse no
/// specimen, and still refuse every mutation the defaults refuse.
#[test]
fn refinements_refuse_no_specimen() {
    use admission_model::specimens as s;
    let r = Config::rev4_refined();
    let fo = FeatureOpts::default;
    let accepted = [
        s::repair(),
        s::review_loop(true),
        s::feature_loop(&fo()),
        s::feature_loop(&FeatureOpts {
            expansion: false,
            ..fo()
        }),
        s::feature_loop(&FeatureOpts {
            suite_crash: true,
            suite_fail: [true, true, true],
            ..fo()
        }),
        s::reviewers_quorum(),
        s::shards(&[0, 1, 2]),
        s::votes(&[0, 1, 2]),
        s::fail_fast_group(),
        s::lead_in_chain(),
        s::two_branch_lead_in(),
        s::gated_lead_in(),
        s::stateless_retry(false, false),
        s::stateless_retry(true, true),
        s::nested_review_loop(),
        s::side_branch(),
        s::side_branch_chain(),
        s::deep_consumer(),
        s::nested_back_edge(),
        s::back_edge_from_fold(),
        s::fold_without_when(),
        s::final_join(),
    ];
    for x in accepted {
        let c = check(&model(&x, r));
        assert!(c.accepted(), "{}: {:?}", x.name, c.refusals);
    }
    let refused = [
        s::side_branch_join(),
        s::split_without_when(),
        s::review_on_implement_work(),
        s::any_over_parallel(),
        s::predicate_names_member(),
        s::non_optional_back_edge(),
        s::optional_from_running_member(),
        s::optional_from_side_branch(),
        s::stateless_retry(true, false),
        s::overlapping_loops(),
    ];
    for x in refused {
        let c = check(&model(&x, r));
        assert!(!c.accepted(), "{} must be refused", x.name);
    }
}
