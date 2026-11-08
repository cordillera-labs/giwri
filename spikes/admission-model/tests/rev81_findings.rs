//! Revision 8.1 (FINDINGS.md §12, phase 0.5b): the causally latest `P` (U2),
//! most-recent previous-visit reads as owner-chosen semantics (U1), the
//! required-skeleton classification (U3), dispatch fencing (U4), and
//! undeliverable reads refused as such (U5). `Config::default()` is
//! revision 8.1; `Config::rev8()` the previous default.
//!
//! Property 4 under 8.1 (`Config::most_recent_semantics`): no input crosses
//! the reader's enclosing-visit bound, and a previous-visit read returns the
//! latest fact of its producer in an earlier visit of the round, never an
//! older one, and nothing only when there is none.

mod common;

use admission_model::checker::check;
use admission_model::config::{Config, PrevVisitRule, Recovery, ResolutionRule, WalkFirst};
use admission_model::engine::Env;
use admission_model::explore::{explore_shadow, explore_shadow_first, Exploration, Props};
use admission_model::model::Model;
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::{assert_holds, model, run, run_env};

fn reads(e: &Exploration, node: &str, i: usize) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = e
        .terminals
        .iter()
        .flat_map(|t| {
            e.acts(t, node)
                .into_iter()
                .map(|a| (e.describe(a), e.input(t, a, i)))
                .collect::<Vec<_>>()
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

fn feature_small() -> s::FeatureOpts {
    s::FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, false, false],
        ..s::FeatureOpts::default()
    }
}

/// Every accepted plan specimen and §11 case of the earlier runs, with its
/// exploration budgets.
fn accepted_specimens() -> Vec<(Ritual, Vec<(&'static str, u32)>)> {
    vec![
        (s::repair(), vec![]),
        (s::review_loop(false), vec![("review", 3)]),
        (s::review_loop(true), vec![("review", 2)]),
        (
            s::feature_loop(&feature_small()),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
        ),
        (s::reviewers_quorum(), vec![]),
        (s::fail_fast_group(), vec![]),
        (s::lead_in_chain(), vec![("review", 3)]),
        (s::two_branch_lead_in(), vec![("review", 3)]),
        (s::gated_lead_in(), vec![("review", 2)]),
        (s::stateless_retry(false, false), vec![("job", 3)]),
        (s::stateless_retry(true, true), vec![("job", 3)]),
        (s::nested_review_loop(), vec![("round", 2), ("review", 2)]),
        (s::side_branch(), vec![("review", 3)]),
        (s::deep_consumer(), vec![("outer", 2), ("inner", 2)]),
        (s::nested_back_edge(), vec![("outer", 2), ("inner", 2)]),
        (s::back_edge_from_fold(), vec![("review", 3)]),
        (s::fold_without_when(), vec![("review", 3)]),
        (s::final_join(), vec![("review", 2)]),
        (s::nested_exit(), vec![("outer", 2), ("inner", 2)]),
        (s::coding_agent(), vec![("attempt", 3)]),
        (s::coding_agent_nested(), vec![("prep", 2), ("attempt", 2)]),
        (s::coding_agent_review_context(), vec![("attempt", 3)]),
        (s::nested_downstream_reader(), vec![("oe", 2), ("ie", 2)]),
        (s::conditional_previous(), vec![("e", 3)]),
        (s::mutual_readers(), vec![("e", 3)]),
    ]
}

#[test]
fn presets() {
    let d = Config::default();
    assert_eq!(d.resolution, ResolutionRule::Walk);
    assert_eq!(d.walk_first, WalkFirst::Latest);
    assert_eq!(d.prev_visit, PrevVisitRule::RequiredSkeleton);
    assert_eq!(d.recovery, Recovery::FencedDispatched);
    assert!(d.undeliverable_refused && d.most_recent_semantics);
    assert!(!d.walk_previous_bound);
    let r8 = Config::rev8();
    assert_eq!(r8.walk_first, WalkFirst::Maximal);
    assert_eq!(r8.prev_visit, PrevVisitRule::Members);
    assert!(!r8.undeliverable_refused && !r8.most_recent_semantics);
    assert_eq!(
        Config {
            walk_first: WalkFirst::Maximal,
            prev_visit: PrevVisitRule::Members,
            undeliverable_refused: false,
            most_recent_semantics: false,
            ..d
        },
        r8
    );
}

// ── §5.4: the walk is the oracle (U1, U2) ────────────────────────────────

/// 8.1's "causally latest `P` in the history", implemented literally
/// (every `P` in the bounded history, not only first hits), equals
/// revision 8's maximal first hits in every explored state.
#[test]
fn latest_equals_maximal_first_hits() {
    for (r, b) in accepted_specimens() {
        let m = model(&r, Config::default());
        let c = check(&m);
        let mut e = explore_shadow_first(&m, &b, Env::default(), WalkFirst::Maximal);
        let p = e.properties(&c.flagged);
        assert!(e.eng.shadow_checks > 0, "{}", r.name);
        assert!(
            p.resolution_diffs.is_empty(),
            "{}: {:#?}",
            r.name,
            p.resolution_diffs
        );
    }
}

/// Properties 1–8 (uniqueness and determinism included) hold on every
/// accepted specimen under 8.1, with property 4 in its 8.1 form.
#[test]
fn every_specimen_holds_under_8_1() {
    for (r, b) in accepted_specimens() {
        let m = model(&r, Config::default());
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
}

/// U1 as owner-chosen semantics: `e#3` receives `p#1` when visit 2 skipped
/// `p`. Revision 8's property calls that stale; 8.1's property holds.
#[test]
fn u1_most_recent_previous_visit_read() {
    let b = [("e", 3)];
    let m = model(&s::conditional_previous(), Config::default());
    let (_c, e, p) = run(&m, &b);
    assert_holds(&p);
    let r = reads(&e, "e", 1);
    assert!(r.contains(&("e#3:e".into(), "e#1:p".into())), "{r:?}");
    assert!(r.contains(&("e#3:e".into(), "e#2:p".into())), "{r:?}");
    assert!(r.contains(&("e#1:e".into(), "Absent".into())), "{r:?}");
    let m8 = model(&s::conditional_previous(), Config::rev8());
    let (_c, _e, p8) = run(&m8, &b);
    assert!(p8.stale.contains("e#3:e received e#1:p"), "{:?}", p8.stale);
    // The 8.1 property is not vacuous: revision 8's proposed previous-visit
    // bound, which gives `e#3` nothing, violates it.
    let bounded = Config {
        walk_previous_bound: true,
        ..Config::default()
    };
    let (_c, _e, pb) = run(&model(&s::conditional_previous(), bounded), &b);
    assert!(
        pb.stale
            .contains("e#3:e received nothing but the latest earlier p in the round is e#1:p"),
        "{:?}",
        pb.stale
    );
}

/// U1 in §2.3: `escalate` and `implement` get the most recent review
/// population in the round, and every property holds, at budgets 3 too.
#[test]
fn u1_feature_loop_at_budgets_three() {
    let o = feature_small();
    let m = model(&s::feature_loop(&o), Config::default());
    let (c, e, p) = run(&m, &[("prep", 1), ("plan", 1), ("implement", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(reads(&e, "escalate", 5).contains(&(
        "root:escalate".into(),
        "prep#1/implement#1:cohort:code_review_results".into()
    )));
    let o = s::FeatureOpts {
        populations: vec![1],
        ..o
    };
    let m = model(&s::feature_loop(&o), Config::default());
    let (_c, _e, p) = run(&m, &[("prep", 1), ("plan", 3), ("implement", 3)]);
    assert_holds(&p);
}

/// U2: the per-path reading still blocks §2.2; 8.1's latest `P` admits
/// `decide#2` with `summarize#2`.
#[test]
fn u2_latest_admits_the_second_decision() {
    let m = model(&s::review_loop(false), Config::default());
    let (_c, e, p) = run(&m, &[("review", 2)]);
    assert_holds(&p);
    let r = reads(&e, "decide", 0);
    assert!(
        r.iter()
            .any(|(a, v)| a == "review#2:decide" && v == "review#2:summarize"),
        "{r:?}"
    );
}

// ── §4.4: the required-skeleton classification (U3) ──────────────────────

fn rev8_unique(r: &Ritual) -> Option<Vec<String>> {
    let m = model(r, Config::rev8());
    (m.prev_fixpoints.len() == 1).then(|| m.prev_fixpoints[0].clone())
}

/// One classification on every specimen, equal to revision 8's unique
/// fixpoint wherever there was one.
#[test]
fn u3_one_classification_everywhere() {
    for (r, _b) in accepted_specimens() {
        let m = model(&r, Config::default());
        assert_eq!(m.prev_fixpoints.len(), 1, "{}", r.name);
        assert!(!m.has_refusal("AmbiguousPreviousVisit"), "{}", r.name);
        if let Some(f8) = rev8_unique(&r) {
            assert_eq!(m.prev_fixpoints[0], f8, "{}", r.name);
        }
    }
    for r in [
        s::feature_loop(&s::FeatureOpts::default()),
        s::split_without_when(),
        s::review_on_implement_work(),
        s::optional_from_running_member(),
        s::optional_from_side_branch(),
        s::three_level_exit(true),
        s::three_level_exit(false),
        s::template_cross_visit(),
        s::per_visit_member(),
    ] {
        let m = model(&r, Config::default());
        assert_eq!(m.prev_fixpoints.len(), 1, "{}", r.name);
        assert!(!m.has_refusal("AmbiguousPreviousVisit"), "{}", r.name);
    }
}

/// The two-solution cases of FINDINGS.md §11 each get one classification:
/// the intended one for §2.5 with the reviewer's context read and for the
/// nested downstream reader, and both reads previous-visit for mutual
/// optional readers. All three are accepted and explore clean.
#[test]
fn u3_two_solution_cases_have_one_answer() {
    let m = model(&s::coding_agent_review_context(), Config::default());
    assert_eq!(m.prev_fixpoints, vec![vec!["review→code[2]".to_string()]]);
    let m = model(&s::nested_downstream_reader(), Config::default());
    assert_eq!(m.prev_fixpoints, vec![vec!["ic→m[1]".to_string()]]);
    assert_eq!(m.nodes[m.id("m")].inputs[1].be_loop, Some(m.loop_of("oe")));
    let m = model(&s::mutual_readers(), Config::default());
    assert_eq!(
        m.prev_fixpoints,
        vec![vec!["a→b[1]".to_string(), "b→a[1]".to_string()]]
    );
    let (c, e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    for (a, v) in reads(&e, "a", 1) {
        if a == "e#1:a" {
            assert_eq!(v, "Absent");
        } else if v != "Absent" {
            let n: u32 = a[2..3].parse().unwrap();
            assert_eq!(v, format!("e#{}:b", n - 1), "{a}");
        }
    }
}

/// Mutual REQUIRED readers are a required-skeleton cycle: refused.
#[test]
fn u3_mutual_required_readers_are_refused() {
    let m = model(&s::mutual_required_readers(), Config::default());
    assert!(m.has_refusal("UnboundedCycle"), "{:?}", m.refusals);
    let c = check(&m);
    assert!(!c.accepted());
}

// ── U5: undeliverable reads ──────────────────────────────────────────────

/// A side branch read inside or after its loop is undeliverable. A member
/// that can still be running at the anchor is in the history through an
/// earlier visit, so it stays a timing refusal.
#[test]
fn u5_undeliverable_reads() {
    let c = check(&model(&s::optional_from_side_branch(), Config::default()));
    assert!(c.has("UndeliverableInput"), "{:?}", c.refusals);
    assert!(!c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    let c = check(&model(
        &s::optional_from_running_member(),
        Config::default(),
    ));
    assert!(c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    assert!(!c.has("UndeliverableInput"), "{:?}", c.refusals);
    // §4.4's located message: `code` reading the side branch `audit`.
    let mut r = s::coding_agent();
    r.summon("audit").input("code.work").ok(&["report"]);
    r.get("code").opt("audit.report");
    let c = check(&model(&r, Config::default()));
    assert!(c.has("UndeliverableInput"), "{:?}", c.refusals);
    assert!(!c.has("UndecidedBackEdgeInput"), "{:?}", c.refusals);
}

// ── §4.8: the dispatch claim is the fence (U4) ───────────────────────────

/// Every crash case terminates without an operator: no held member, no
/// open terminal, no orphan, under one crash at any point (with dispatch),
/// and under two crashes on the fail-fast pair.
type CrashCase = (Ritual, Vec<(&'static str, u32)>, Env);

#[test]
fn u4_fence_terminates_every_crash_case() {
    let anywhere = |crashes: u8| Env {
        crashes,
        crash_anywhere: true,
        dispatch: true,
        ..Env::default()
    };
    let cases: Vec<CrashCase> = vec![
        (s::fail_fast_group(), vec![], Env::crash_dispatch()),
        (
            s::fail_fast_group(),
            vec![],
            Env {
                crashes: 1,
                ..Env::default()
            },
        ),
        (s::fail_fast_pair(), vec![], anywhere(1)),
        (s::fail_fast_pair(), vec![], anywhere(2)),
        (s::repair(), vec![], anywhere(1)),
        (s::coding_agent(), vec![("attempt", 2)], anywhere(1)),
    ];
    for (r, b, env) in cases {
        let m = model(&r, Config::default());
        let (_c, e, p) = run_env(&m, &b, env);
        assert_holds(&p);
        assert_eq!(p.held_terminals, 0, "{}", r.name);
        assert!(
            e.terminals
                .iter()
                .all(|t| t.held.is_empty() && t.lost.is_empty() && t.orphans.is_empty()),
            "{}",
            r.name
        );
    }
    // The literal revision-8 recovery still strands a dispatched member.
    let m = model(&s::fail_fast_group(), Config::rev8_literal());
    let (_c, _e, p) = run_env(&m, &[], Env::crash_dispatch());
    assert!(!p.not_quiescent.is_empty());
}

// ── New defects (§12.2) ──────────────────────────────────────────────────

fn props<'m>(m: &'m Model, b: &[(&str, u32)]) -> (Exploration<'m>, Props) {
    let c = check(m);
    let mut e = explore_shadow(m, b, Env::default(), Some(ResolutionRule::Cases));
    let p = e.properties(&c.flagged);
    (e, p)
}

/// V1 (nested restart): an inner member's optional read of an OUTER loop's
/// later producer is classified a previous-visit input of `outer` (§4.4:
/// "the innermost loop containing both"), and accepted, but the walk is
/// bounded by the reader's enclosing visit `oe#n` and never reaches
/// `oe#(n−1)`. The read is always absent; the case rules give `og#(n−1)`.
#[test]
fn v1_inner_member_reads_outer_previous_visit() {
    let b = [("oe", 2), ("ie", 2)];
    let m = model(&s::nested_outer_previous(), Config::default());
    let ic = m.id("ic");
    assert!(m.nodes[ic].inputs[1].back_edge);
    assert_eq!(m.nodes[ic].inputs[1].be_loop, Some(m.loop_of("oe")));
    let c = check(&m);
    assert!(c.accepted(), "{:?}", c.refusals);
    let (e, p) = props(&m, &b);
    assert!(reads(&e, "ic", 1).iter().all(|(_, v)| v == "Absent"));
    assert!(
        p.stale
            .iter()
            .any(|v| v.starts_with("oe#2/ie#1:ic received nothing") && v.ends_with("is oe#1:og")),
        "{:#?}",
        p.stale
    );
    assert!(
        p.resolution_diffs.iter().any(|d| d.contains("oe#1:og")),
        "{:#?}",
        p.resolution_diffs
    );
}

/// H2 (decided at admission, latest fact two visits back): `p` runs in
/// parallel with the gate. When visit n−1 continues through `g: fail`, the
/// walk deterministically returns `p#(n−2)` while `p#(n−1)` exists. The
/// checker refuses the read, as undecided at the decision point.
#[test]
fn h2_parallel_producer_is_refused() {
    let m = model(&s::parallel_previous(), Config::default());
    let c = check(&m);
    assert!(c.has("UndecidedBackEdgeInput"), "{:?}", c.refusals);
    let (_e, p) = props(&m, &[("e", 3)]);
    assert!(
        p.stale
            .iter()
            .any(|v| v.contains("received e#1:p but the latest earlier p in the round is e#2:p")),
        "{:#?}",
        p.stale
    );
}

/// V2 (reuse keys): a stateless retry whose only varying input is a
/// previous-visit read of a conditional producer. After a visit that skips
/// `p`, every later visit reads the same `p` Activation, so exact reuse
/// replays that visit's outcome until exhaustion. Under the previous-visit
/// bound (revision 8 refined) the key changes on the next visit.
#[test]
fn v2_previous_visit_input_need_not_vary() {
    let b = [("job", 4)];
    let m = model(&s::reuse_conditional_previous(), Config::default());
    let (c, e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "job", 1);
    for n in 2..=4 {
        assert!(
            r.contains(&(format!("job#{n}:job"), "job#1:p".into())),
            "{r:?}"
        );
    }
    // Once a visit k ≥ 2 says `b`, every later visit is forced to `b`.
    let outcomes = |t: &admission_model::engine::St| -> Vec<String> {
        let mut v: Vec<(String, String)> = e
            .acts(t, "job")
            .into_iter()
            .map(|a| {
                let o = e
                    .eng
                    .spec(a, &t.facts[&a])
                    .and_then(|sp| sp.outcome.clone())
                    .unwrap_or_default();
                (e.describe(a), o)
            })
            .collect();
        v.sort();
        v.into_iter().map(|x| x.1).collect()
    };
    assert!(e.terminals.iter().any(|t| {
        let js = outcomes(t);
        js.len() == 4 && js[1..].iter().all(|v| v == "b")
    }));
    assert!(e.terminals.iter().all(|t| outcomes(t)
        .windows(2)
        .skip(1)
        .all(|w| !(w[0] == "b" && w[1] == "a"))));
}

/// H4 (nested restart with U1): within an outer round the inner read
/// reaches back past a visit that skipped `p`; it never reaches the last
/// round. Every property holds.
#[test]
fn h4_nested_conditional_previous_is_clean() {
    let b = [("oe", 2), ("e", 3)];
    let m = model(&s::conditional_previous_nested(), Config::default());
    let (c, e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "e", 1);
    assert!(r.contains(&("oe#2/e#1:e".into(), "Absent".into())), "{r:?}");
    assert!(r
        .iter()
        .all(|(a, v)| !a.starts_with("oe#2") || !v.starts_with("oe#1")));
    assert!(
        r.contains(&("oe#1/e#3:e".into(), "oe#1/e#1:p".into())),
        "{r:?}"
    );
}

/// V3 (decided at admission, same-visit read): `m`'s optional read of `p`
/// is classified same-visit (`p` is a required ancestor through one
/// alternative), and decided at the anchor (under `g: fail`, `p` cannot be
/// admitted in this visit). But the walk does not stop at the visit: `m#2`
/// receives `p#1`. §3.1 and §5.4's table say a Summon earlier in the same
/// visit gives this visit's fact; the case rules give nothing.
#[test]
fn v3_same_visit_read_reaches_an_earlier_visit() {
    let b = [("e", 2)];
    let m = model(&s::same_visit_bypass(), Config::default());
    assert!(!m.nodes[m.id("m")].inputs[0].back_edge);
    let c = check(&m);
    assert!(c.accepted(), "{:?}", c.refusals);
    let (e, p) = props(&m, &b);
    assert!(reads(&e, "m", 0).contains(&("e#2:m".into(), "e#1:p".into())));
    assert!(p.stale.contains("e#2:m received e#1:p"), "{:#?}", p.stale);
    assert!(
        p.resolution_diffs.iter().any(|d| d.contains("m in e#2")),
        "{:#?}",
        p.resolution_diffs
    );
}
