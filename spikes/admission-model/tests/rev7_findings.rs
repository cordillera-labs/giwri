//! Revision 7 (FINDINGS.md §10): S1–S5 folded in. `Config::default()` is the
//! literal revision-7 reading; `Config::rev6()` is the previous default, so
//! each of S1–S5 still reproduces under it. Also pins where revision 7's
//! wording differs from the 0.2e refinements, and this run's findings.

mod common;

use admission_model::checker::check;
use admission_model::config::{AlternativeScopes, Config, TemplateInputs};
use admission_model::model::Model;
use admission_model::specimens as s;
use common::{assert_holds, model, run};

fn with(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::default();
    f(&mut c);
    c
}

fn scope(m: &Model, x: &str) -> Option<String> {
    m.scope_name(x)
}

fn some(x: &str) -> Option<String> {
    Some(x.to_string())
}

// ── S1: the deepest scope over all alternatives, on one chain ────────────

/// S1: `report`'s alternatives lift to `round` and to the root. Revision 7
/// takes the deepest; revision 6 refused it.
#[test]
fn s1_deepest_scope_over_alternatives() {
    let b = [("round", 2), ("review", 2)];
    let m = model(&s::alternatives_disagree(), Config::default());
    assert_eq!(scope(&m, "report"), some("round"));
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let c = check(&model(&s::alternatives_disagree(), Config::rev6()));
    assert!(c.has("AlternativeScopesDisagree"), "{:?}", c.refusals);
    assert_eq!(c.refusals.len(), 1, "{:?}", c.refusals);
}

/// Revision 7 also requires the lifted scopes to lie on one chain *across*
/// alternatives. The 0.2e refinement only dropped the agreement check, so it
/// took an arbitrary one of two sibling loops' scopes.
#[test]
fn s1_alternatives_on_two_sibling_chains_are_refused() {
    let r = s::sibling_loops_join("alts");
    let c = check(&model(&r, Config::default()));
    assert!(c.has("ScopesNotOnOneChain"), "{:?}", c.refusals);
    let old = with(|c| c.alternative_scopes = AlternativeScopes::Deepest);
    let c = check(&model(&r, old));
    assert!(!c.has("ScopesNotOnOneChain"), "{:?}", c.refusals);
}

// ── S2: template inputs ──────────────────────────────────────────────────

/// S2 under revision 7's wording: template inputs count as frontier facts
/// "for scope consistency". `report.out` lifts to the root, which encloses
/// `w`'s scope `review`, so scope consistency passes, and the uniform-lifting
/// rule (§5.4 rule 5) still sees only the site. The cross-visit join stays.
/// Counting the inputs for rule 5 too (the 0.2e refinement) refuses it.
#[test]
fn s2_revision7_wording_leaves_the_cross_visit_join() {
    let m = model(&s::template_cross_visit(), Config::default());
    assert_eq!(scope(&m, "w"), some("review"));
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-visit-join: w in review#1")),
        "{:#?}",
        p.other
    );
    let c = check(&model(&s::template_cross_visit(), Config::rev7_refined()));
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
    let c = check(&model(&s::template_cross_visit(), Config::rev6()));
    assert!(c.accepted(), "{:?}", c.refusals);
}

/// T2: revision 7 counts *every* template input, including skeleton
/// ancestors of the site, so a template reading an artifact local to an
/// inner or earlier loop is refused, although a Summon reads it through
/// history (§5.4 rule 3). §2.3's `code_review` reading `plan.draft`, as
/// `split` does, is refused; the 0.2e refinement prunes ancestors and
/// accepts it, and exploration is clean.
#[test]
fn t2_template_reading_an_inner_loop_artifact() {
    let mut r = s::feature_loop(&s::FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        plan_revise: true,
        outer_revise: false,
        review_changes: false,
        ..s::FeatureOpts::default()
    });
    r.get("code_review").input("plan.draft");
    let b = [("prep", 1), ("plan", 2), ("implement", 2)];
    let c = check(&model(&r, Config::default()));
    assert!(
        c.refusals
            .iter()
            .all(|x| x.code == "ScopeInconsistent" && x.msg.starts_with("code_review")),
        "{:?}",
        c.refusals
    );
    assert!(!c.accepted());
    let (c, _e, p) = run(&model(&r, Config::rev7_refined()), &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// Expansion inside a nested loop, with a Gather over it that gates the
/// inner loop. The template reads an outer artifact and its own visit's
/// artifact. Template, site and Gather all have scope `inner`.
#[test]
fn expansion_inside_a_nested_loop() {
    let b = [("outer", 2), ("inner", 2)];
    for cfg in [Config::default(), Config::rev7_refined()] {
        let m = model(&s::nested_expansion(true), cfg);
        for x in ["fan", "w", "gw"] {
            assert_eq!(scope(&m, x), some("inner"), "{x}");
        }
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
    }
}

/// T2 in nested form: the site follows `inner`'s exit inside `outer`, and
/// the template reads `inner.d`. Revision 7 refuses it (`ScopeInconsistent`);
/// exploration is clean, and the refinement accepts it.
#[test]
fn t2_expansion_after_a_nested_loop_reads_its_artifact() {
    let b = [("outer", 2), ("inner", 2)];
    let m = model(&s::nested_expansion(false), Config::default());
    assert_eq!(scope(&m, "w"), some("outer"));
    let (c, _e, p) = run(&m, &b);
    assert!(
        c.refusals
            .iter()
            .all(|x| x.code == "ScopeInconsistent" && x.msg.starts_with("w:")),
        "{:?}",
        c.refusals
    );
    assert!(!c.accepted());
    assert_holds(&p);
    let (c, _e, p) = run(
        &model(&s::nested_expansion(false), Config::rev7_refined()),
        &b,
    );
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

// ── S3: alphabet-independent lifting ─────────────────────────────────────

/// S3: under revision 7 `seen`'s scope is `job` whether or not `post` can
/// crash. Under revision 6 it moves with `post`'s alphabet.
#[test]
fn s3_scope_does_not_follow_failure_alphabets() {
    for fails in [true, false] {
        let m = model(&s::alphabet_lifting(fails), Config::default());
        assert_eq!(scope(&m, "seen"), some("job"), "post can fail: {fails}");
        assert_eq!(m.worst_case(m.id("seen")), 3);
        let (c, _e, p) = run(&m, &[("job", 3)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
    }
    let m = model(&s::alphabet_lifting(false), Config::rev6());
    assert_eq!(scope(&m, "seen"), None);
    let m = model(&s::alphabet_lifting(true), Config::rev6());
    assert_eq!(scope(&m, "seen"), some("job"));
}

/// S3 hunt: the conservative lifting rescopes no plan specimen. §2.2
/// `report`, §2.3 `escalate` and `deliver` stay at the root with ceiling 1;
/// `review` keeps `prep`, `split` keeps `implement`. Crashing suites too.
#[test]
fn s3_rescopes_no_plan_specimen() {
    let m = model(&s::review_loop(true), Config::default());
    assert_eq!(scope(&m, "report"), None);
    assert_eq!(m.worst_case(m.id("report")), 1);
    let fo = s::FeatureOpts::default;
    for o in [
        fo(),
        s::FeatureOpts {
            suite_crash: true,
            suite_fail: [true, true, true],
            ..fo()
        },
        s::FeatureOpts {
            expansion: false,
            ..fo()
        },
    ] {
        let f = model(&s::feature_loop(&o), Config::default());
        for x in ["deliver", "escalate"] {
            assert_eq!(scope(&f, x), None, "{x}");
            assert_eq!(f.worst_case(f.id(x)), 1, "{x}");
        }
        assert_eq!(scope(&f, "review"), some("prep"));
        assert_eq!(scope(&f, "split"), some("implement"));
        assert!(check(&f).accepted(), "{:?}", check(&f).refusals);
    }
}

/// T3: the conservative lifting can refuse, not only rescope. `outer`'s
/// `again` names `g: done` of the nested stateless loop `job`. With `post`
/// unable to fail, `done` is a once fact of `job`, lifts to `outer`, and
/// revision 6 accepts it; exploration is clean. Revision 7 assumes `post`
/// can fail, so `recover` may continue `job` after `done`: rule 1 refuses
/// it, and so does scope consistency on the entry's `again` frontier.
#[test]
fn t3_conservative_lifting_refuses_a_sound_again() {
    let b = [("outer", 2), ("job", 2)];
    let (c, _e, p) = run(&model(&s::alphabet_lifting_nested(), Config::rev6()), &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let c = check(&model(&s::alphabet_lifting_nested(), Config::default()));
    assert!(c.has("AgainNamesNestedGate"), "{:?}", c.refusals);
    assert!(
        c.refusals.iter().all(
            |r| matches!(r.code, "AgainNamesNestedGate" | "ScopeInconsistent")
                && r.msg.starts_with("outer")
        ),
        "{:#?}",
        c.refusals
    );
}

// ── S4, S5 ───────────────────────────────────────────────────────────────

/// S4: rule 2 accepts an exit anchored on a nested once fact that lifts out
/// of the exited loop. Revision 6 refused it.
#[test]
fn s4_rule2_by_lifting() {
    let b = [("outer", 2), ("mid", 2), ("inner", 2)];
    let (c, _e, p) = run(&model(&s::three_level_exit(false), Config::default()), &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let c = check(&model(&s::three_level_exit(false), Config::rev6()));
    assert!(c.has("ExitNotGated"), "{:?}", c.refusals);
}

/// S5: an `again` atom no reachable state satisfies goes to §7.3, not to
/// rule 1. Revision 6 ran rule 1 on it and reported `UngatedAgain`.
#[test]
fn s5_satisfiability_before_rule1() {
    let o = s::FeatureOpts {
        plan_revise: false,
        ..s::FeatureOpts::default()
    };
    let c = check(&model(&s::feature_loop(&o), Config::default()));
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(c.noted("plan's again names plan_check"), "{:?}", c.notes);
    let c = check(&model(&s::feature_loop(&o), Config::rev6()));
    assert!(c.has("UngatedAgain"), "{:?}", c.refusals);
}

// ── Every verdict ────────────────────────────────────────────────────────

#[test]
fn rev7_refuses_no_specimen() {
    for cfg in [Config::default(), Config::rev7_refined()] {
        let fo = s::FeatureOpts::default;
        let accepted = [
            s::repair(),
            s::review_loop(true),
            s::feature_loop(&fo()),
            s::feature_loop(&s::FeatureOpts {
                expansion: false,
                ..fo()
            }),
            s::feature_loop(&s::FeatureOpts {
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
            s::again_on_inner_exhaustion(),
            s::again_on_direct_member(),
            s::again_on_inner_exit_gate(),
            s::nested_exit(),
            s::per_visit_cohorts(),
            s::sibling_loops_join("exits"),
            s::alternatives_disagree(),
            s::three_level_exit(true),
            s::three_level_exit(false),
            s::alphabet_lifting(true),
            s::alphabet_lifting(false),
            s::nested_expansion(true),
        ];
        for x in accepted {
            let c = check(&model(&x, cfg));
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
            s::per_visit_member(),
            s::per_visit_loop(),
            s::sibling_loops_join("sides"),
            s::sibling_loops_join("mixed"),
            s::sibling_loops_join("alts"),
            s::back_edge_from_nested_side_branch(),
        ];
        for x in refused {
            assert!(
                !check(&model(&x, cfg)).accepted(),
                "{} must be refused",
                x.name
            );
        }
    }
}

/// The template-input setting of each preset.
#[test]
fn presets() {
    assert_eq!(Config::rev6().template_inputs, TemplateInputs::Off);
    assert_eq!(
        Config::default().template_inputs,
        TemplateInputs::ScopeConsistency
    );
    assert_eq!(
        Config::rev7_refined().template_inputs,
        TemplateInputs::Pruned
    );
    assert_eq!(Config::rev6().alternative_scopes, AlternativeScopes::Agree);
    assert_eq!(
        Config::default().alternative_scopes,
        AlternativeScopes::DeepestOnOneChain
    );
}

/// T4: an optional template input crosses visits under every reading:
/// revision 6, revision 7's wording (scope consistency passes, as the root
/// encloses `review`), and the 0.2e refinement (non-optional inputs only).
/// Nothing else sees it either: templates have no alternative, so the
/// decided-at-the-anchor check never runs on them. Counting optional inputs
/// too, ancestors pruned, refuses it.
#[test]
fn t4_optional_template_input_crosses_visits() {
    let r = s::template_cross_visit_with(true);
    let frontier = with(|c| c.template_inputs = TemplateInputs::Frontier);
    for cfg in [Config::default(), frontier, Config::rev6()] {
        let (c, _e, p) = run(&model(&r, cfg), &[("review", 2)]);
        assert!(c.accepted(), "{:?}: {:?}", cfg.template_inputs, c.refusals);
        assert!(
            p.other
                .iter()
                .any(|v| v.starts_with("cross-visit-join: w in review#1")),
            "{:#?}",
            p.other
        );
    }
    let c = check(&model(&r, Config::rev7_refined()));
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
}
