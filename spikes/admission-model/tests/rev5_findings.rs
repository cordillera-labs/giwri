//! Revision 5 (FINDINGS.md §8). N1–N5 are resolved under `Config::default()`
//! (the literal revision-5 reading) and still exhibited under
//! `Config::rev4()`. Then the revision-5 additions: the §7.2 rule-1
//! restriction, N2's crash-and-recovery model, and the new findings R1–R4.

mod common;

use admission_model::checker::check;
use admission_model::config::{Config, PerScopeRule, Recovery};
use admission_model::engine::{Env, FS};
use admission_model::specimens as s;
use common::{assert_holds, model, run, run_env};

fn with(base: Config, f: impl FnOnce(&mut Config)) -> Config {
    let mut c = base;
    f(&mut c);
    c
}

// ── N1–N5 ────────────────────────────────────────────────────────────────

/// N1: attachment is an inherited set. `log2` and `tally` are per-visit, and
/// `tally`'s non-frontier `log.out` is the `log` of its own attachment.
#[test]
fn n1_resolved_inherited_attachment_sets() {
    let m = model(&s::side_branch_chain(), Config::default());
    for x in ["log", "log2", "tally"] {
        assert!(m.per_visit[m.id(x)], "{x} is per-visit");
    }
    let (c, e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut seen = 0;
    for t in &e.terminals {
        for f in e.acts(t, "tally") {
            assert_eq!(e.attachment(f), e.attachment(e.input_fact(t, f, 1)));
            seen += 1;
        }
    }
    assert!(seen > 0);
    // Revision 4: `log2` attaches to root.
    let (_c, _e, p) = run(
        &model(&s::side_branch_chain(), Config::rev4()),
        &[("review", 2)],
    );
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: log2 admitted 2 times in scope root")),
        "{:?}",
        p.at_most_once
    );
}

/// N3: the join of two `any [done, exhausted]` consumers is accepted.
#[test]
fn n3_resolved_some_once_fact() {
    let (c, _e, p) = run(
        &model(&s::final_join(), Config::default()),
        &[("review", 2)],
    );
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(check(&model(&s::final_join(), Config::rev4())).has("SingleAttachmentViolated"));
    // F3's join is still refused.
    assert!(
        check(&model(&s::side_branch_join(), Config::default())).has("SingleAttachmentViolated")
    );
}

/// N4: per-scope exits count their enclosing budgets only.
#[test]
fn n4_resolved_ceiling_by_class() {
    let m = model(&s::review_loop(false), Config::default());
    assert!(!m.per_visit[m.id("report")]);
    assert_eq!(m.worst_case(m.id("report")), 1);
    let f = model(
        &s::feature_loop(&s::FeatureOpts::default()),
        Config::default(),
    );
    for x in ["deliver", "escalate", "review", "split"] {
        assert!(!f.per_visit[f.id(x)], "{x} is per-scope");
    }
    assert_eq!(f.worst_case(f.id("escalate")), 1);
    assert_eq!(f.worst_case(f.id("deliver")), 1);
    // A side branch still counts every visit.
    let sb = model(&s::side_branch(), Config::default());
    assert_eq!(sb.worst_case(sb.id("log")), 10);
    let m4 = model(&s::review_loop(false), Config::rev4());
    assert_eq!(m4.worst_case(m4.id("report")), 10);
    let f4 = model(&s::feature_loop(&s::FeatureOpts::default()), Config::rev4());
    assert_eq!(f4.worst_case(f4.id("escalate")), 50);
}

/// N5: an outer `again` naming a gate inside a nested loop is refused by
/// §7.2 rule 1, and exploration still shows the defect the rule is about.
#[test]
fn n5_resolved_rule1_own_level() {
    let m = model(&s::overlapping_loops(), Config::default());
    let (c, _e, p) = run(&m, &[("la", 2), ("lb", 2)]);
    assert!(c.has("AgainNamesNestedGate"), "{:?}", c.refusals);
    assert!(p
        .other
        .iter()
        .any(|v| v.starts_with("two-exhaustions: la#2")));
    assert!(check(&model(&s::overlapping_loops(), Config::rev4())).accepted());
}

/// §7.2 rule 1 accepts every specimen's `again`, including §2.3's `prep`
/// (`review: revise`, with `review`'s context `prep`), and a directly nested
/// loop's `Exhaustion`, which revision 4 refused as ungated.
#[test]
fn rule1_accepts_own_level_and_nested_exhaustion() {
    let f = model(
        &s::feature_loop(&s::FeatureOpts::default()),
        Config::default(),
    );
    assert_eq!(f.ctx_name("review").as_deref(), Some("prep"));
    assert!(check(&f).accepted(), "{:?}", check(&f).refusals);
    let m = model(&s::again_on_inner_exhaustion(), Config::default());
    let (c, e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(e
        .terminals
        .iter()
        .any(|t| e.acts(t, "outer").len() == 2 && e.acts(t, "ship").len() == 1));
    let c4 = check(&model(&s::again_on_inner_exhaustion(), Config::rev4()));
    assert!(c4.has("UngatedAgain"), "{:?}", c4.refusals);
}

// ── N2: crash and recovery ───────────────────────────────────────────────

fn crash_env() -> Env {
    Env {
        crashes: 1,
        divergent: true,
    }
}

/// Revision 5: one final record per member, no cancellation without a
/// `GroupStop`, launch and cancel claims resolve with one effect, divergent
/// claims are recorded conflicts, and the group result waits for a held
/// member. A runner's outcome can arrive after recovery. A held member whose
/// runner is lost leaves the run open: the expected liveness boundary.
#[test]
fn n2_resolved_launch_or_cancel_and_held_recovery() {
    let m = model(&s::fail_fast_group(), Config::default());
    let (c, e, p) = run_env(&m, &[], crash_env());
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(p.conflict_terminals > 0, "divergent claims were explored");
    assert!(
        p.recovered_after_crash > 0,
        "outcomes arrive after recovery"
    );
    assert!(p.held_terminals > 0, "a lost runner leaves the run held");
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
        let held = !t.lost.is_empty();
        let result = t
            .facts
            .keys()
            .any(|f| e.describe(*f) == "root:cohort:suites");
        assert_eq!(held, !result, "the group result waits for held members");
    }
    // Without a modelled crash, the defaults explore clean too.
    let (_c, _e, p) = run(&m, &[]);
    assert_holds(&p);
}

/// Revision 4, conditioned reading (`AfterStopOnly`): recovery writes a
/// launched member's `cancelled`, and its runner's later report is a second
/// writer. Unconditional reading: a crash cancels without a stop.
#[test]
fn n2_exhibited_under_rev4() {
    let m = model(&s::fail_fast_group(), Config::rev4());
    let (_c, _e, p) = run_env(&m, &[], crash_env());
    assert!(
        p.final_records.iter().any(|v| v.starts_with("two-writers")),
        "{:#?}",
        p.final_records
    );
    let lit = with(Config::rev4(), |c| c.recovery = Recovery::Unconditional);
    let (_c, _e, p) = run_env(&model(&s::fail_fast_group(), lit), &[], crash_env());
    assert!(
        p.final_records
            .iter()
            .any(|v| v.starts_with("cancel-without-stop")),
        "{:#?}",
        p.final_records
    );
    assert!(p
        .admitted_nondeterminism
        .iter()
        .any(|v| v.starts_with("root:cohort:suites recorded differently")));
}

// ── New findings against revision 5 ──────────────────────────────────────

/// R1: the per-scope proof for a nested exit. After normalization `esc`'s
/// attachment is one visit of `inner`, from its `Exhaustion`, so it is
/// per-scope; but that exhaustion is once per `outer` visit, and `outer`
/// continues after it. `esc` runs twice at the root under one scope.
#[test]
fn r1_nested_exit_misclassified_per_scope() {
    let m = model(&s::nested_exit(), Config::default());
    assert!(!m.per_visit[m.id("esc")]);
    assert_eq!(m.worst_case(m.id("esc")), 1);
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.contains("multi-admission: esc admitted 2 times in scope root")),
        "{:?}",
        p.at_most_once
    );
    assert!(
        p.ceiling.iter().any(|v| v.starts_with("esc: 2")),
        "{:?}",
        p.ceiling
    );
    // Refinement: every attached loop needs its own once fact.
    let fixed = with(Config::default(), |c| c.per_scope = PerScopeRule::EveryLoop);
    let m = model(&s::nested_exit(), fixed);
    assert!(m.per_visit[m.id("esc")]);
    assert_eq!(m.worst_case(m.id("esc")), 3, "outer's budget only");
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    // The refinement keeps §2.3's exits per-scope.
    let f = model(&s::feature_loop(&s::FeatureOpts::default()), fixed);
    assert!(!f.per_visit[f.id("escalate")] && !f.per_visit[f.id("deliver")]);
}

/// R2: attachment stops at a record. The group and Gather results over
/// per-visit members are not Activations, so `tally` and `tally2` inherit
/// nothing and both admissions share attachment root.
#[test]
fn r2_attachment_not_inherited_through_records() {
    let m = model(&s::per_visit_cohorts(), Config::default());
    assert!(m.per_visit[m.id("tally")] && m.per_visit[m.id("tally2")]);
    let (c, _e, p) = run(&m, &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    for x in ["tally", "tally2"] {
        assert!(
            p.at_most_once
                .iter()
                .any(|v| v.contains(&format!("multi-admission: {x} admitted 2 times"))),
            "{x}: {:?}",
            p.at_most_once
        );
    }
    let fixed = with(Config::default(), |c| c.records_inherit = true);
    let (c, _e, p) = run(&model(&s::per_visit_cohorts(), fixed), &[("review", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// R3: a per-visit fact entering a loop body. A later sibling loop's entry
/// reading `log` is gated by §7.2 rule 2 (it is a continuation), but `m2`, a
/// member of `q` reading `log.out`, is not: `log` is no member of `review`.
/// `m2` runs once per review visit inside `q#1`, so `q`'s decision point
/// fires twice and `q#2` is minted under two anchors.
#[test]
fn r3_per_visit_fact_enters_a_loop_body() {
    let c = check(&model(&s::per_visit_loop(), Config::default()));
    assert!(c.has("ExitNotGated"), "{:?}", c.refusals);
    let m = model(&s::per_visit_member(), Config::default());
    assert!(m.per_visit[m.id("m2")] && m.ctx_name("m2").as_deref() == Some("q"));
    let (c, _e, p) = run(&m, &[("review", 2), ("q", 2)]);
    eprintln!("R3: {:#?} {:#?}", p.at_most_once, p.other);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.starts_with("loopvisit-conflict: q#2")),
        "{:?}",
        p.at_most_once
    );
    // Refinement: a per-visit Summon must not reach a continuation.
    let fixed = with(Config::default(), |c| c.per_visit_gated = true);
    let c = check(&model(&s::per_visit_member(), fixed));
    assert!(c.has("PerVisitReachesContinuation"), "{:?}", c.refusals);
    assert!(
        c.refusals
            .iter()
            .all(|r| r.code == "PerVisitReachesContinuation"),
        "{:?}",
        c.refusals
    );
}

/// R4: rule 1 refuses an outer `again` on an inner gate outcome that
/// excludes the inner `again`. Exploration finds no defect; the documented
/// workaround (a direct member) is accepted and clean.
#[test]
fn r4_rule1_refuses_once_inner_outcome() {
    let m = model(&s::again_on_inner_exit_gate(), Config::default());
    let (c, _e, p) = run(&m, &[("outer", 2), ("inner", 2)]);
    assert!(c.has("AgainNamesNestedGate"), "{:?}", c.refusals);
    assert_eq!(c.refusals.len(), 1, "{:?}", c.refusals);
    assert_holds(&p);
    assert!(check(&model(
        &s::again_on_inner_exit_gate(),
        Config::rev4_refined()
    ))
    .accepted());
    let (c, _e, p) = run(
        &model(&s::again_on_direct_member(), Config::default()),
        &[("outer", 2), ("inner", 2)],
    );
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// R5: the launch-or-cancel race is routine. With no crash at all, a
/// coordinator that has not seen the `GroupStop` launches while another
/// cancels, and the loser is a divergent claim. The model shows it has no
/// effect on any final record, but "handled as today" stops projection for
/// explicit reconciliation (`docs/bounded-recurrence-v1-contract.md:152`).
#[test]
fn r5_launch_cancel_race_without_crash() {
    let m = model(&s::fail_fast_group(), Config::default());
    let env = Env {
        crashes: 0,
        divergent: true,
    };
    let (_c, e, p) = run_env(&m, &[], env);
    assert_holds(&p);
    assert_eq!(p.held_terminals, 0);
    assert!(p.conflict_terminals > 0);
    for t in &e.terminals {
        for &f in &t.conflicts {
            assert_eq!(t.writes.get(&f).copied().unwrap_or(0), 1);
        }
    }
}

/// The defaults and the refinements refuse no specimen, and still refuse
/// every mutation.
#[test]
fn rev5_refuses_no_specimen() {
    let fo = s::FeatureOpts::default;
    for cfg in [Config::default(), Config::rev5_refined()] {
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
