//! Revision 6 (FINDINGS.md §9): one computed scope per node replaces
//! attachment. Every side-branch and attachment case (F2, F3, N1, N3–N5,
//! R1–R4) is resolved under `Config::default()`, the literal revision-6
//! reading; N2 is adapted to per-continuation claim registration; and the
//! new findings of this run (S1–S4) are pinned.

mod common;

use admission_model::checker::check;
use admission_model::config::{Config, ScopeRule};
use admission_model::engine::{Env, FS};
use admission_model::model::Model;
use admission_model::specimens as s;
use common::{assert_holds, model, run, run_env};

fn with(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = Config::default();
    f(&mut c);
    c
}

fn scope(m: &Model, x: &str) -> Option<String> {
    m.scope_name(x)
}

fn review(n: &str) -> Option<String> {
    Some(n.to_string())
}

// ── F2, F3: the side branch and its join ─────────────────────────────────

/// F2: `log` is no member of `review`, but its frontier fact `review.notes`
/// is not a once fact of `review`, so it stays local: `log`'s scope is
/// `review`. It is admitted once per visit, and the ceiling counts it at the
/// budget. With the scope taken from membership (revision 3–5), it is root
/// and runs three times there.
#[test]
fn f2_side_branch_has_the_scope_of_its_loop() {
    let m = model(&s::side_branch(), Config::default());
    assert_eq!(m.ctx_name("log"), None, "log is no member");
    assert_eq!(scope(&m, "log"), review("review"));
    assert_eq!(m.worst_case(m.id("log")), 10);
    let (c, e, p) = run(&m, &[("review", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let t = e
        .terminals
        .iter()
        .find(|t| e.acts(t, "log").len() == 3)
        .expect("three review visits");
    let mut logs: Vec<String> = e.acts(t, "log").iter().map(|f| e.describe(*f)).collect();
    logs.sort();
    assert_eq!(logs, ["review#1:log", "review#2:log", "review#3:log"]);
    let old = model(&s::side_branch(), with(|c| c.scope = ScopeRule::Membership));
    let (_c, _e, p) = run(&old, &[("review", 3)]);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: log admitted 3 times in scope root")),
        "{:?}",
        p.at_most_once
    );
}

/// F3: `sink` joins `log` (local to each `review` visit) with `report`
/// (lifted out of the exiting visit). The uniform-lifting rule refuses it,
/// and nothing else does. Without the rule, `sink` takes scope `review` and
/// its `review#1` admission waits for the `report` of `review#2`: exploration
/// shows the cross-visit join.
#[test]
fn f3_side_branch_join_refused_by_uniform_lifting() {
    let m = model(&s::side_branch_join(), Config::default());
    assert_eq!(scope(&m, "sink"), review("review"));
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
    assert_eq!(c.refusals.len(), 1, "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-visit-join: sink in review#1")),
        "{:#?}",
        p.other
    );
    assert!(!p.other.iter().any(|v| v.starts_with("ambiguous")));
    let off = with(|c| c.uniform_lifting = false);
    let (c, _e, p) = run(&model(&s::side_branch_join(), off), &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(p
        .other
        .iter()
        .any(|v| v.starts_with("cross-visit-join: sink in review#1")));
}

// ── N1: consumers inherit the scope ──────────────────────────────────────

/// N1: `log2` reads `log.out` and `tally` reads `log2.out` and `log.out`.
/// Each frontier fact stays local to `review`, so each consumer has scope
/// `review`. `tally`'s non-frontier `log.out` resolves by rule 2 to the `log`
/// of its own visit.
#[test]
fn n1_consumers_of_a_side_branch_inherit_its_scope() {
    let m = model(&s::side_branch_chain(), Config::default());
    for x in ["log", "log2", "tally"] {
        assert_eq!(scope(&m, x), review("review"), "{x}");
    }
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = 0;
    for t in &e.terminals {
        for f in e.acts(t, "tally") {
            let visit = e.describe(f).replace(":tally", "");
            assert_eq!(e.input(t, f, 1), format!("{visit}:log"));
            seen += 1;
        }
    }
    assert!(seen > 0);
}

/// N1's second half: joins across two sequential sibling loops.
/// - Two real exits: the frontier is the later one, scope root, clean.
/// - Two side branches: lifted scopes `la` and `lb` are not on one nesting
///   chain, refused; exploration shows the join admitted once per pair.
/// - `la`'s side branch with `lb`'s exit: on one chain (scope `la`), but
///   `eb` descends from `la`'s exit through `lb`'s lead-in, so the
///   uniform-lifting rule refuses it; exploration shows the cross-visit join.
#[test]
fn n1_sibling_loop_joins() {
    let b = [("la", 2), ("lb", 2)];
    let m = model(&s::sibling_loops_join("exits"), Config::default());
    assert_eq!(scope(&m, "join"), None);
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);

    let m = model(&s::sibling_loops_join("sides"), Config::default());
    let (c, _e, p) = run(&m, &b);
    assert!(c.has("ScopesNotOnOneChain"), "{:?}", c.refusals);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: join")),
        "{:?}",
        p.at_most_once
    );

    let m = model(&s::sibling_loops_join("mixed"), Config::default());
    assert_eq!(scope(&m, "join"), Some("la".into()));
    let (c, _e, p) = run(&m, &b);
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-visit-join: join in la#1")),
        "{:#?}",
        p.other
    );
}

// ── N3, N4, N5 ───────────────────────────────────────────────────────────

/// N3: two consumers that both lifted out of `review` join without refusal.
#[test]
fn n3_final_join_accepted() {
    let m = model(&s::final_join(), Config::default());
    for x in ["report", "summary2", "archive"] {
        assert_eq!(scope(&m, x), None, "{x}");
    }
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// N4: the ceiling is the product of the budgets on the scope chain. `report`,
/// `escalate` and `deliver` lift to the root (1); the side branch `log` stays
/// in `review` (10).
#[test]
fn n4_ceiling_by_scope() {
    let m = model(&s::review_loop(false), Config::default());
    assert_eq!(scope(&m, "report"), None);
    assert_eq!(m.worst_case(m.id("report")), 1);
    let f = model(
        &s::feature_loop(&s::FeatureOpts::default()),
        Config::default(),
    );
    for x in ["deliver", "escalate"] {
        assert_eq!(scope(&f, x), None, "{x}");
        assert_eq!(f.worst_case(f.id(x)), 1, "{x}");
    }
    assert_eq!(scope(&f, "review"), Some("prep".into()));
    assert_eq!(scope(&f, "split"), Some("implement".into()));
    assert!(check(&f).accepted(), "{:?}", check(&f).refusals);
    let sb = model(&s::side_branch(), Config::default());
    assert_eq!(sb.worst_case(sb.id("log")), 10);
}

/// N5: `la`'s `again` names `ga: again`, whose fact stays local to `lb`
/// (`lb` continues after it). §7.2 rule 1 by lifted scope refuses it.
#[test]
fn n5_overlapping_pair_refused_by_lifted_rule1() {
    let m = model(&s::overlapping_loops(), Config::default());
    let (c, _e, p) = run(&m, &[("la", 2), ("lb", 2)]);
    assert!(c.has("AgainNamesNestedGate"), "{:?}", c.refusals);
    assert!(p
        .other
        .iter()
        .any(|v| v.starts_with("two-exhaustions: la#2")));
}

// ── R1–R4 ────────────────────────────────────────────────────────────────

/// R1: `exhausted inner` lifts from `inner` to `outer` and stops there,
/// because `outer` can continue after it. `esc` has scope `outer`, and its
/// ceiling is `outer`'s budget. `escalate` in §2.3 lifts to the root.
#[test]
fn r1_nested_exit_gets_scope_outer() {
    let m = model(&s::nested_exit(), Config::default());
    assert_eq!(scope(&m, "esc"), Some("outer".into()));
    assert_eq!(m.worst_case(m.id("esc")), 3, "outer's declared maximum");
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let f = model(
        &s::feature_loop(&s::FeatureOpts::default()),
        Config::default(),
    );
    assert_eq!(scope(&f, "escalate"), None);
}

/// R2: cohort results, Gathers and their consumers are nodes, so they get
/// the scope of the side branches they summarize.
#[test]
fn r2_cohorts_over_side_branches_are_scoped() {
    let m = model(&s::per_visit_cohorts(), Config::default());
    for x in ["s1", "s2", "g", "tally", "fan", "w", "gw", "tally2"] {
        assert_eq!(scope(&m, x), review("review"), "{x}");
    }
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// R3: `m2`, a member of `q`, anchors on `log`, which is local to `review`.
/// Scope consistency refuses it. A later loop's entry reading `log` directly
/// is refused the same way.
#[test]
fn r3_per_visit_member_refused_by_scope_consistency() {
    let c = check(&model(&s::per_visit_member(), Config::default()));
    assert!(
        c.refusals
            .iter()
            .any(|r| r.code == "ScopeInconsistent" && r.msg.starts_with("m2")),
        "{:?}",
        c.refusals
    );
    let c = check(&model(&s::per_visit_loop(), Config::default()));
    assert!(
        c.refusals
            .iter()
            .any(|r| r.code == "ScopeInconsistent" && r.msg.starts_with("relog")),
        "{:?}",
        c.refusals
    );
}

/// R4: `ic: restart` excludes `inner`'s `again`, so it lifts to `outer`, and
/// rule 1 accepts it. Exploration is clean.
#[test]
fn r4_once_inner_outcome_accepted() {
    for r in [s::again_on_inner_exit_gate(), s::again_on_direct_member()] {
        let m = model(&r, Config::default());
        let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
}

// ── N2 / R5 adapted to §4.8 revision 6 ───────────────────────────────────

/// One coordinator: launch and cancel claims register through the
/// per-continuation serialization, so a launch is never registered after a
/// `GroupStop`, and no divergent claim arises, with or without a crash.
/// Recovery stays as in revision 5: held members, no cancel without a stop,
/// one final record each.
#[test]
fn n2_single_coordinator_never_diverges() {
    let m = model(&s::fail_fast_group(), Config::default());
    let env = Env {
        crashes: 1,
        divergent: false,
    };
    let (c, e, p) = run_env(&m, &[], env);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert_eq!(p.conflict_terminals, 0, "no divergent claim");
    assert!(p.held_terminals > 0 && p.recovered_after_crash > 0);
    for t in &e.terminals {
        for x in ["unit", "integ", "e2e"] {
            for f in e.acts(t, x) {
                let w = t.writes.get(&f).copied().unwrap_or(0);
                if t.lost.contains(&f) {
                    assert_eq!(w, 0);
                    assert!(matches!(t.facts[&f], FS::Pending(_)));
                } else {
                    assert_eq!(w, 1, "{} has one final record", e.describe(f));
                }
            }
        }
    }
    let (_c, _e, p) = run(&m, &[]);
    assert_holds(&p);
}

/// Merging two coordinators' records for one continuation is the only way
/// both claims exist. The divergent claim is recorded, changes no final
/// record, and is what stops projection for reconciliation (§12 Q7).
#[test]
fn r5_divergent_claim_only_when_merging_coordinators() {
    let m = model(&s::fail_fast_group(), Config::default());
    let (_c, e, p) = run_env(&m, &[], Env::merged());
    assert_holds(&p);
    assert!(p.conflict_terminals > 0);
    for t in &e.terminals {
        for &f in &t.conflicts {
            assert_eq!(t.writes.get(&f).copied().unwrap_or(0), 1);
        }
    }
}

// ── No specimen refused; every mutation still refused ────────────────────

/// The refinements S1, S2 and S4 together.
fn rev6_refined() -> Config {
    with(|c| {
        c.alternatives_agree = false;
        c.template_inputs_frontier = true;
        c.exit_gate_lifted = true;
    })
}

#[test]
fn rev6_refuses_no_specimen() {
    for cfg in [Config::default(), rev6_refined()] {
        rev6_verdicts(cfg);
    }
}

fn rev6_verdicts(cfg: Config) {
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
    ];
    for x in refused {
        assert!(
            !check(&model(&x, cfg)).accepted(),
            "{} must be refused",
            x.name
        );
    }
}

/// §5.2 computed scope also lets `report` lose its `when` legally (§11 case 5):
/// it is then a side branch with scope `review`, and the coverage report says so.
#[test]
fn report_without_when_is_a_side_branch() {
    let mut r = s::review_loop(false);
    r.get("report").when = None;
    let m = model(&r, Config::default());
    assert_eq!(scope(&m, "report"), review("review"));
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(c.noted("report: side branch"), "{:?}", c.notes);
}

// ── New findings against revision 6 ──────────────────────────────────────

/// S1 (Minor, precision): alternatives that lift to different scopes are
/// refused, although taking the deepest one explores clean.
#[test]
fn s1_alternatives_that_lift_differently_are_refused() {
    let m = model(&s::alternatives_disagree(), Config::default());
    let (c, _e, p) = run(&m, &[("round", 2), ("review", 2)]);
    assert!(c.has("AlternativeScopesDisagree"), "{:?}", c.refusals);
    assert_eq!(c.refusals.len(), 1, "{:?}", c.refusals);
    assert_eq!(scope(&m, "report"), Some("round".into()), "the deepest");
    assert_holds(&p);
    let deepest = with(|c| c.alternatives_agree = false);
    let (c, _e, p) = run(
        &model(&s::alternatives_disagree(), deepest),
        &[("round", 2), ("review", 2)],
    );
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// S2 (Moderate): a template input lifted out of the member's visit. `w`'s
/// scope is its site's (`review`); its `report.out` is a root fact from the
/// exiting visit. The template has no frontier, so neither scope consistency
/// nor uniform lifting sees the read, and the `review#1` member waits for
/// `review#2`'s `report`. Treating template inputs as frontier facts for the
/// scope checks refuses it.
#[test]
fn s2_template_input_crosses_visits() {
    let m = model(&s::template_cross_visit(), Config::default());
    assert_eq!(scope(&m, "w"), review("review"));
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("cross-visit-join: w in review#1")),
        "{:#?}",
        p.other
    );
    let fixed = with(|c| c.template_inputs_frontier = true);
    let c = check(&model(&s::template_cross_visit(), fixed));
    assert!(c.has("UniformLiftingViolated"), "{:?}", c.refusals);
}

/// Exhaustion lifting through two levels: it stops at the first loop that
/// can continue after it.
/// S4 (Minor, precision): with `mid` unable to continue after `exhausted
/// inner`, `og` (a member of `outer`) anchors on it. That fact lifts out of
/// `mid`, so it never co-occurs with `mid` continuing, but §7.2 rule 2 still
/// lists only `mid`'s own exit gates and exhaustion, and refuses `og`.
/// Exploration is clean; the rule-2 analogue of R4's fix accepts it.
#[test]
fn exhaustion_lifts_through_two_levels() {
    let b = [("outer", 2), ("mid", 2), ("inner", 2)];
    let m = model(&s::three_level_exit(true), Config::default());
    assert_eq!(scope(&m, "esc"), Some("mid".into()));
    assert_eq!(m.worst_case(m.id("esc")), 4);
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let m = model(&s::three_level_exit(false), Config::default());
    assert_eq!(scope(&m, "esc"), Some("outer".into()));
    assert_eq!(m.worst_case(m.id("esc")), 2);
    let (c, _e, p) = run(&m, &b);
    assert!(
        c.refusals
            .iter()
            .all(|r| r.code == "ExitNotGated" && r.msg.starts_with("og exits mid")),
        "{:?}",
        c.refusals
    );
    assert!(!c.accepted());
    assert_holds(&p);
    let fixed = with(|c| c.exit_gate_lifted = true);
    let (c, _e, p) = run(&model(&s::three_level_exit(false), fixed), &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// S3 (Minor): lifting, and so identity and ceiling, follows derived failure
/// alphabets. `seen` takes `g: done`. If `post` can crash, `recover` can
/// continue `job` after `done`, so `seen` stays in `job`; if not, `done` is a
/// once fact and `seen` lifts to the root. Both explore clean.
#[test]
fn s3_lifting_follows_failure_alphabets() {
    for (fails, want) in [(true, Some("job".to_string())), (false, None)] {
        let m = model(&s::alphabet_lifting(fails), Config::default());
        assert_eq!(scope(&m, "seen"), want, "post can fail: {fails}");
        let (c, _e, p) = run(&m, &[("job", 3)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
    }
}

/// Back-edge inputs and scope: `iside` becomes a member of `outer` through
/// `outer`'s back-edge input, but its frontier fact stays local to `inner`.
/// Scope consistency refuses it; exploration shows it admitted once per
/// `inner` visit inside one `outer` visit.
#[test]
fn back_edge_input_from_a_nested_side_branch_is_refused() {
    let m = model(&s::back_edge_from_nested_side_branch(), Config::default());
    assert_eq!(m.ctx_name("iside").as_deref(), Some("outer"));
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(
        c.refusals
            .iter()
            .any(|r| r.code == "ScopeInconsistent" && r.msg.starts_with("iside")),
        "{:?}",
        c.refusals
    );
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: iside")),
        "{:?}",
        p.at_most_once
    );
}
