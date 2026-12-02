//! Revision 8 (FINDINGS.md §11, phase 0.5): the bounded causal walk as the
//! one resolution rule, previous-visit inputs of any member (§2.5), launch at
//! dispatch, fenced recovery, scope-continuation keys, and the ancestor rule
//! for template inputs. `Config::rev8()` is revision 8; `Config::rev7()`
//! the previous default; `Config::rev8_literal()` the other reading of each
//! two-reading sentence; `Config::rev8_refined()` this run's refinements.
//! Revision 8.1 made a new default (`tests/rev81_findings.rs`); every pin
//! here runs under `Config::rev8()`, the revision-8 default.

mod common;

use admission_model::checker::check;
use admission_model::config::{
    Config, ContinuationKeys, LaunchPoint, PrevVisitRule, Recovery, ResolutionRule, TemplateInputs,
    WalkFirst,
};
use admission_model::engine::{Engine, Env, Ev, St, FS};
use admission_model::explore::{explore_shadow, Exploration, Props};
use admission_model::model::Model;
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::{assert_holds, model, run, run_env};

/// Explore under `cfg` with the case rules as the shadow resolution.
fn shadowed<'m>(m: &'m Model, b: &[(&str, u32)]) -> (Exploration<'m>, Props) {
    let c = check(m);
    let mut e = explore_shadow(m, b, Env::default(), Some(ResolutionRule::Cases));
    let p = e.properties(&c.flagged);
    (e, p)
}

/// `node`'s input `i` in every terminal, as (Activation, value) pairs.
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

#[test]
fn presets() {
    let d = Config::rev8();
    assert_eq!(d.resolution, ResolutionRule::Walk);
    assert_eq!(d.walk_first, WalkFirst::Maximal);
    assert_eq!(d.prev_visit, PrevVisitRule::Members);
    assert_eq!(d.launch, LaunchPoint::Dispatch);
    assert_eq!(d.continuation_keys, ContinuationKeys::Scope);
    assert_eq!(d.recovery, Recovery::FencedDispatched);
    assert_eq!(d.template_inputs, TemplateInputs::Ancestors);
    assert!(d.unsafe_fail_fast_refused && !d.walk_previous_bound);
    let r7 = Config::rev7();
    assert_eq!(r7.resolution, ResolutionRule::Cases);
    assert_eq!(r7.prev_visit, PrevVisitRule::EntryOnly);
    assert_eq!(r7.recovery, Recovery::Held);
    let lit = Config::rev8_literal();
    assert_eq!(lit.walk_first, WalkFirst::PerPath);
    assert_eq!(lit.recovery, Recovery::Fenced);
    let rf = Config::rev8_refined();
    assert!(rf.walk_previous_bound);
    assert_eq!(rf.prev_visit, PrevVisitRule::MembersOptional);
}

// ── §5.4: the walk against the case rules ────────────────────────────────

/// The walk resolves every input of §2.2 exactly as the case rules do, in
/// every explored state.
#[test]
fn walk_equals_case_rules_on_the_review_loop() {
    let m = model(&s::review_loop(true), Config::rev8());
    let (e, p) = shadowed(&m, &[("review", 3)]);
    assert!(e.eng.shadow_checks > 100);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
    assert_holds(&p);
}

/// U1's minimal case. `p` runs only when `g` passes. Visit 1 passes and `q`
/// asks for changes; visit 2 fails `g`. The case rules (and §4.4's "visit
/// n−1", and §2.3's comment "absent … when the previous visit did not
/// produce it") give `e#3` nothing; the walk gives `p#1`. The refinement
/// bounding in-loop producers to the previous visit agrees with the cases.
#[test]
fn u1_walk_reaches_back_two_visits() {
    let b = [("e", 3)];
    let m = model(&s::conditional_previous(), Config::rev8());
    let (e, p) = shadowed(&m, &b);
    assert!(check(&m).accepted());
    assert!(
        p.resolution_diffs
            .iter()
            .any(|d| d.contains("e in e#3") && d.contains("\"e#1:p\"")),
        "{:#?}",
        p.resolution_diffs
    );
    assert!(reads(&e, "e", 1).contains(&("e#3:e".into(), "e#1:p".into())));
    assert!(p.stale.contains("e#3:e received e#1:p"), "{:?}", p.stale);
    let m = model(&s::conditional_previous(), Config::rev8_refined());
    let (e, p) = shadowed(&m, &b);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
    assert!(!reads(&e, "e", 1).contains(&("e#3:e".into(), "e#1:p".into())));
    assert_holds(&p);
}

/// U1 in the plan's own §2.3, at its exploration budgets: after
/// `implement` exhausts on a failing test visit, `escalate` ("all from the
/// final implementation visit") receives the *previous* visit's review
/// population through the walk; the case rules give it nothing.
#[test]
fn u1_escalate_receives_an_earlier_review_population() {
    let o = feature_small();
    let b = [("prep", 1), ("plan", 1), ("implement", 2)];
    let m = model(&s::feature_loop(&o), Config::rev8());
    let (e, p) = shadowed(&m, &b);
    assert!(
        p.resolution_diffs
            .iter()
            .any(|d| d.starts_with("resolution-diff: escalate in root")),
        "{:#?}",
        p.resolution_diffs
    );
    assert!(reads(&e, "escalate", 5).contains(&(
        "root:escalate".into(),
        "prep#1/implement#1:cohort:code_review_results".into()
    )));
    let m = model(&s::feature_loop(&o), Config::rev8_refined());
    let (_e, p) = shadowed(&m, &b);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
    assert_holds(&p);
}

/// U2: the literal "Unique" check ("every path of the walk finds the same
/// Activation"; per anchor at a join) fails on §2.2. `decide#2` reads
/// `summarize.summary`: the path through `check#2 ← review#2 ← fold#1 ←
/// decide#1` finds `summarize#1`, the path through its anchor `summarize#2`
/// finds `summarize#2`. So `decide#2` is never admitted. Taking the hit that
/// no other hit follows causally ("the most recent") is the default.
#[test]
fn u2_per_path_walk_blocks_the_review_loop() {
    let m = model(&s::review_loop(false), Config::rev8_literal());
    let (_c, e, p) = run(&m, &[("review", 2)]);
    assert!(
        p.other
            .iter()
            .any(|v| v.starts_with("walk-nonunique: summarize has 2 first hits")),
        "{:#?}",
        p.other
    );
    assert!(e.terminals.iter().all(|t| e
        .acts(t, "decide")
        .iter()
        .all(|&d| !e.describe(d).starts_with("review#2"))));
    let m = model(&s::review_loop(false), Config::rev8());
    let (_c, _e, p) = run(&m, &[("review", 2)]);
    assert_holds(&p);
}

// ── §2.5 and §11 case 26 ──────────────────────────────────────────────────

/// Case 26: `code#n` receives `code#(n−1)`'s work and `review#(n−1)`'s
/// notes, and nothing on attempt 1; `review#n` receives `code#n`'s work.
#[test]
fn case26_coding_agent() {
    let m = model(&s::coding_agent(), Config::rev8());
    assert_eq!(m.prev_fixpoints, vec![vec!["review→code[2]".to_string()]]);
    let code = m.id("code");
    assert!(m.nodes[code].inputs[1].back_edge && m.nodes[code].inputs[2].back_edge);
    assert!(!m.nodes[m.id("review")].inputs[0].back_edge);
    assert_eq!(m.scope_name("code"), Some("attempt".into()));
    let (c, e, p) = run(&m, &[("attempt", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let work = reads(&e, "code", 1);
    let notes = reads(&e, "code", 2);
    for n in 1..=3 {
        let me = format!("attempt#{n}:code");
        let (w, r) = if n == 1 {
            ("Absent".to_string(), "Absent".to_string())
        } else {
            (
                format!("attempt#{}:code", n - 1),
                format!("attempt#{}:review", n - 1),
            )
        };
        assert!(work.contains(&(me.clone(), w)), "{work:?}");
        assert!(notes.contains(&(me, r)), "{notes:?}");
    }
    for (a, v) in reads(&e, "review", 0) {
        assert_eq!(a.replace(":review", ":code"), v);
    }
    let (_e, p) = shadowed(&m, &[("attempt", 3)]);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
}

/// Case 26, nested: attempt 1 of every outer round receives nothing from the
/// last round (the walk stops at the start of `prep#2`), and
/// `prep.state.work` carries the final attempt's work across rounds.
#[test]
fn case26_coding_agent_nested() {
    let m = model(&s::coding_agent_nested(), Config::rev8());
    let b = [("prep", 2), ("attempt", 2)];
    let (c, e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let mut saw_round_two = false;
    for t in &e.terminals {
        for a in e.acts(t, "code") {
            let d = e.describe(a);
            if !d.ends_with("attempt#1:code") {
                continue;
            }
            assert_eq!(e.input(t, a, 1), "Absent", "{d}");
            assert_eq!(e.input(t, a, 2), "Absent", "{d}");
            if d.starts_with("prep#2/") {
                saw_round_two = true;
                // `prep.state.work` is `prep#2`'s state: round 1's last code.
                let carried = e.input(t, a, 4);
                assert!(carried.starts_with("prep#1/attempt#"), "{carried}");
                assert!(carried.ends_with(":code"), "{carried}");
            } else {
                assert_eq!(e.input(t, a, 4), "External");
            }
        }
    }
    assert!(saw_round_two);
    let (_e, p) = shadowed(&m, &b);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
}

// ── §4.4: the classification fixpoint (U3) ────────────────────────────────

/// "Iterated to a fixpoint", applied to every candidate at once from no
/// previous-visit inputs, never terminates: it alternates between every
/// cycle edge and none, on §2.5 and on §2.3 alike. The fixpoint *equation*
/// has exactly one solution for every plan specimen.
#[test]
fn u3_naive_iteration_oscillates_but_the_fixpoint_is_unique() {
    for r in [
        s::coding_agent(),
        s::coding_agent_nested(),
        s::feature_loop(&s::FeatureOpts::default()),
        s::review_loop(false),
    ] {
        let m = model(&r, Config::rev8());
        assert_eq!(
            m.prev_fixpoints.len(),
            1,
            "{}: {:?}",
            r.name,
            m.prev_fixpoints
        );
        assert!(!m.has_refusal("AmbiguousPreviousVisit"));
        let it = m.prev_visit_iteration(4);
        if r.name != "review-loop" {
            assert!(
                it[0] != it[1] && it[0] == it[2] && it[1] == it[3],
                "{}: {it:?}",
                r.name
            );
            assert!(it[1].is_empty(), "{}: {it:?}", r.name);
        }
    }
    // U3, ambiguous: a reviewer that also reads the attempt's context. Since
    // previous-visit inputs of any member are back-edge dependencies (and
    // so make their producer a member), "`review` reads the previous
    // attempt's `code.work`, `code` this attempt's `review.notes`" is a
    // second fixpoint. Excluding non-optional inputs (`code.work` is a
    // requirement of `review`) leaves the intended one.
    let m = model(&s::coding_agent_review_context(), Config::rev8());
    assert_eq!(m.prev_fixpoints.len(), 2, "{:?}", m.prev_fixpoints);
    assert!(m.has_refusal("AmbiguousPreviousVisit"));
    let m = model(&s::coding_agent_review_context(), Config::rev8_refined());
    assert_eq!(m.prev_fixpoints, vec![vec!["review→code[2]".to_string()]]);
    assert!(check(&m).accepted());
}

/// U3: two members anchored on the entry that read each other optionally
/// have two fixpoints; nothing in §4.4 picks one. The model refuses.
#[test]
fn u3_mutual_readers_are_ambiguous() {
    for cfg in [Config::rev8(), Config::rev8_refined()] {
        let m = model(&s::mutual_readers(), cfg);
        assert_eq!(m.prev_fixpoints.len(), 2, "{:?}", m.prev_fixpoints);
        assert!(m.has_refusal("AmbiguousPreviousVisit"), "{:?}", m.refusals);
    }
}

/// U3: a member reading a producer in a loop nested downstream of it. The
/// entry `ie` reads `m.out` non-optionally; read as a candidate, it gives a
/// second fixpoint that rotates `m` into the inner loop (refused as
/// overlapping). Excluding non-optional inputs leaves one fixpoint: `m`'s
/// read is a previous-visit input of `outer`, descending by `inner`'s exit.
#[test]
fn u3_nested_downstream_reader() {
    let b = [("oe", 2), ("ie", 2)];
    let m = model(&s::nested_downstream_reader(), Config::rev8());
    assert_eq!(m.prev_fixpoints.len(), 2, "{:?}", m.prev_fixpoints);
    assert!(m.has_refusal("AmbiguousPreviousVisit"));
    let m = model(&s::nested_downstream_reader(), Config::rev8_refined());
    assert_eq!(m.prev_fixpoints, vec![vec!["ic→m[1]".to_string()]]);
    let mi = m.id("m");
    assert_eq!(m.nodes[mi].inputs[1].be_loop, Some(m.loop_of("oe")));
    let (c, e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    // `m` in `oe#2` gets the `ic` of the inner visit that exited `oe#1`.
    for t in &e.terminals {
        for a in e.acts(t, "m") {
            if e.describe(a) == "oe#2:m" {
                let og = e
                    .acts(t, "og")
                    .into_iter()
                    .find(|&g| e.describe(g) == "oe#1:og")
                    .unwrap();
                let exit = e.anchors(og);
                let got = e.input(t, a, 1);
                assert!(
                    exit.contains(&got) || got.starts_with("oe#1/ie#2"),
                    "{got} {exit:?}"
                );
            }
        }
    }
    let (_e, p) = shadowed(&m, &b);
    assert!(p.resolution_diffs.is_empty(), "{:#?}", p.resolution_diffs);
}

/// A non-entry member's previous-visit input from a producer that can still
/// be running when the next visit starts is refused, as §4.4's located
/// message says.
#[test]
fn previous_visit_input_from_a_running_member_is_refused() {
    let mut r = s::coding_agent();
    r.summon("audit").input("code.work").ok(&["report"]);
    r.get("code").opt("audit.report");
    let c = check(&model(&r, Config::rev8()));
    assert!(c.has("UndecidedBackEdgeInput"), "{:?}", c.refusals);
}

// ── §4.8: dispatch, recovery (cases 27 and 28) ───────────────────────────

fn terminals_with(e: &Exploration, f: impl Fn(&St) -> bool) -> usize {
    e.terminals.iter().filter(|t| f(t)).count()
}

/// Case 27: a member dispatched to a worker, a `GroupStop` recorded before
/// the worker records its Waking: the worker sees the stop flag, records no
/// Waking, and the member's final record is `cancelled`.
#[test]
fn case27_stop_between_dispatch_and_waking() {
    let m = model(&s::fail_fast_group(), Config::rev8());
    let env = Env {
        dispatch: true,
        ..Env::default()
    };
    let (c, e, p) = run_env(&m, &[], env);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(terminals_with(&e, |t| t.prelaunch.iter().any(|f| !t.wakings.contains(f))) > 0);
    // Without crashes, dispatch adds only the cancellation of members that
    // were already running (a Waking recorded before the stop), which the
    // atomic environment cannot express. Every atomic final is reachable,
    // and a pre-launch cancel is fact-identical to the atomic `running:
    // false` cancel.
    let (_c, e0, _p) = run(&m, &[]);
    let finals = |e: &Exploration| {
        let mut v: Vec<Vec<String>> = e
            .terminals
            .iter()
            .map(|t| {
                e.render(t)
                    .into_iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect()
            })
            .collect();
        v.sort();
        v.dedup();
        v
    };
    let (a, b) = (finals(&e), finals(&e0));
    assert!(b.iter().all(|x| a.contains(x)));
    for x in a.iter().filter(|x| !b.contains(x)) {
        assert!(x.iter().any(|f| f.contains("running: true")), "{x:?}");
    }
}

/// Round 3, M2: revision 7 as the landed code runs it. The worker registers
/// the launch claim when it records the Waking, outside the coordinator's
/// serialization, so a member can launch after its `GroupStop`, or collide
/// with the coordinator's cancel claim in normal operation.
#[test]
fn m2_revision7_worker_launches_after_the_stop() {
    let cfg = Config {
        launch: LaunchPoint::WorkerWaking,
        ..Config::rev7()
    };
    let m = model(&s::fail_fast_group(), cfg);
    let env = Env {
        dispatch: true,
        ..Env::default()
    };
    let (_c, _e, p) = run_env(&m, &[], env);
    assert!(
        p.final_records
            .iter()
            .any(|v| v.starts_with("launch-after-stop")),
        "{:#?}",
        p.final_records
    );
    assert!(p.conflict_terminals > 0);
}

/// Case 28: a coordinator crash while a fail-fast group stops. On resume the
/// launched member closes `cancelled { started: true, outcome: unknown }`
/// (fenced), the group result is recorded, and the run always ends without an
/// operator: no held member, no open terminal.
#[test]
fn case28_fenced_cancellation_always_terminates() {
    let m = model(&s::fail_fast_group(), Config::rev8());
    let (_c, e, p) = run_env(&m, &[], Env::crash_dispatch());
    assert_holds(&p);
    assert_eq!(p.held_terminals, 0);
    assert!(p.fenced_terminals > 0);
    assert!(p.not_quiescent.is_empty());
    assert!(e
        .terminals
        .iter()
        .all(|t| t.held.is_empty() && t.lost.is_empty()));
    // Every terminal records the group result.
    assert!(e.terminals.iter().all(|t| t
        .facts
        .keys()
        .any(|&f| e.describe(f) == "root:cohort:suites")));
    // Revision 7 held such a member until an operator acted.
    let m7 = model(&s::fail_fast_group(), Config::rev7());
    let (_c, _e, p7) = run_env(
        &m7,
        &[],
        Env {
            crashes: 1,
            ..Env::default()
        },
    );
    assert!(p7.held_terminals > 0);
}

/// U4: read literally, recovery claims a dispatched member with no Waking
/// `cancelled` "through the launch-or-cancel key", but the launch claim
/// registered at dispatch already won the key, and the worker died with the
/// coordinator. Nothing writes the final record: the group result waits
/// forever, which is M1's symptom.
#[test]
fn u4_dispatched_member_is_stuck_under_literal_recovery() {
    let m = model(&s::fail_fast_group(), Config::rev8_literal());
    let (_c, e, p) = run_env(&m, &[], Env::crash_dispatch());
    assert!(!p.not_quiescent.is_empty());
    assert!(terminals_with(&e, |t| !t.orphans.is_empty()) > 0);
}

/// Case 28: an `unsafe` fail-fast member is refused at validation.
#[test]
fn case28_unsafe_fail_fast_member_is_refused() {
    let c = check(&model(&s::unsafe_fail_fast_member(), Config::rev8()));
    assert!(c.has("UnsafeFailFastMember"), "{:?}", c.refusals);
    let c = check(&model(&s::unsafe_fail_fast_member(), Config::rev7()));
    assert!(c.accepted(), "{:?}", c.refusals);
}

// ── §5.5: resume keys (case 29) ───────────────────────────────────────────

fn crash_anywhere(dispatch: bool) -> Env {
    Env {
        crashes: 1,
        crash_anywhere: true,
        dispatch,
        ..Env::default()
    }
}

/// Case 29: a crash after an `AdmissionDecision` and before any Waking.
/// Resume mints a new continuation. Keyed on the plain continuation
/// (revision 7), every pending admission is admitted again; on the scope
/// continuation, nothing is.
#[test]
fn case29_resume_does_not_readmit() {
    let plain = Config {
        continuation_keys: ContinuationKeys::Plain,
        ..Config::rev7()
    };
    let (_c, _e, p) = run_env(&model(&s::repair(), plain), &[], crash_anywhere(false));
    assert!(
        p.at_most_once
            .iter()
            .any(|v| v.starts_with("multi-admission")),
        "{:#?}",
        p.at_most_once
    );
    let (_c, _e, p) = run_env(
        &model(&s::repair(), Config::rev8()),
        &[],
        crash_anywhere(false),
    );
    assert_holds(&p);
}

/// Case 29: resume after a `GroupStop`, driven along one path: `work`
/// resolves, `unit` fails (the stop fires), and the coordinator crashes
/// before cancelling `integ`. Keyed on the plain continuation, the new
/// coordinator re-admits every Activation and writes a second `GroupStop`
/// for the same occurrence under its own key. On the scope continuation it
/// finds the recorded stop and only cancels `integ`. Full exploration of the
/// crash at every point is clean under scope keys.
#[test]
fn case29_resume_sees_the_group_stop() {
    let after_crash = |cfg: Config| {
        let m = model(&s::fail_fast_pair(), cfg);
        let mut eng = Engine::new(&m, &[]);
        eng.env = crash_anywhere(false);
        let mut st = St::default();
        eng.step(&mut st);
        let st = eng.branch(st).into_iter().next().unwrap();
        let find = |eng: &Engine, st: &St, n: &str| {
            *st.facts.keys().find(|f| eng.describe(**f) == n).unwrap()
        };
        let work = find(&eng, &st, "root:work");
        let st = eng.apply(&st, Ev::Settle(work)).into_iter().next().unwrap();
        let unit = find(&eng, &st, "root:unit");
        let mut st = eng.apply(&st, Ev::Launch(unit)).into_iter().next().unwrap();
        st.facts.insert(unit, FS::Pending(1)); // `fail`
        let st = eng.apply_raw(&st, Ev::Settle(unit));
        assert!(st
            .facts
            .keys()
            .any(|&f| eng.describe(f) == "root:stop:suites"));
        let st = eng.apply_raw(&st, Ev::Crash);
        (st.viol.clone(), eng.events(&st))
    };
    let plain = Config {
        continuation_keys: ContinuationKeys::Plain,
        ..Config::rev8()
    };
    let (viol, _) = after_crash(plain);
    assert!(
        viol.iter()
            .any(|v| v.starts_with("duplicate-record") && v.contains("GroupStop")),
        "{viol:?}"
    );
    assert!(
        viol.iter().any(|v| v.starts_with("multi-admission")),
        "{viol:?}"
    );
    let (viol, evs) = after_crash(Config::rev8());
    assert!(viol.is_empty(), "{viol:?}");
    assert!(
        evs.iter().all(|e| matches!(e, Ev::Cancel(_, false))),
        "{evs:?}"
    );
    let m = model(&s::fail_fast_pair(), Config::rev8());
    let (_c, _e, p) = run_env(&m, &[], crash_anywhere(true));
    assert_holds(&p);
    assert_eq!(p.held_terminals, 0);
}

// ── §5.2 "Templates" (round 3, Mo6) ──────────────────────────────────────

/// A template input from a non-ancestor of the site is refused, optional or
/// not (S2's and T4's cases); exploration shows the cross-visit read it is
/// about. A site ancestor (T2's `plan.draft`, an exited nested loop) is
/// accepted and clean.
#[test]
fn mo6_template_inputs_come_from_site_ancestors() {
    for r in [
        s::template_cross_visit(),
        s::template_cross_visit_with(true),
    ] {
        let m = model(&r, Config::rev8());
        let (c, _e, p) = run(&m, &[("review", 2)]);
        assert!(
            c.has("TemplateInputNotAncestor"),
            "{}: {:?}",
            r.name,
            c.refusals
        );
        // U5 again: under the walk the read is causal and bounded by the
        // reader's visit, so the refused shape is clean (a precision rule).
        assert_holds(&p);
        assert!(p.varying_inputs.is_empty(), "{}", r.name);
        // Under the revision-7 case rules it is the cross-visit join.
        let cfg = Config {
            template_inputs: TemplateInputs::Ancestors,
            ..Config::rev7()
        };
        let (c, _e, p) = run(&model(&r, cfg), &[("review", 2)]);
        assert!(
            c.has("TemplateInputNotAncestor"),
            "{}: {:?}",
            r.name,
            c.refusals
        );
        assert!(
            p.other.iter().any(|v| v.starts_with("cross-visit-join")),
            "{}",
            r.name
        );
    }
    let mut t2 = s::feature_loop(&s::FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        outer_revise: false,
        review_changes: false,
        ..s::FeatureOpts::default()
    });
    t2.get("code_review").input("plan.draft");
    let cases: Vec<(Ritual, Vec<(&str, u32)>)> = vec![
        (t2, vec![("prep", 1), ("plan", 2), ("implement", 2)]),
        (s::nested_expansion(false), vec![("outer", 2), ("inner", 2)]),
        (s::nested_expansion(true), vec![("outer", 2), ("inner", 2)]),
    ];
    for (r, b) in cases {
        let m = model(&r, Config::rev8());
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
}
