//! Differential tests for state-free CAS-backed slot projection.
//! The graph-level model does not parse TOML or manipulate CAS bytes; it tests
//! the authoritative source fact, visit selection, admission order and
//! command/projection independence. See FINDINGS.md §15.

mod common;

use admission_model::checker::check;
use admission_model::config::Config;
use admission_model::engine::{Engine, Ev, St, Val, FS};
use admission_model::explore::Exploration;
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::{assert_holds, model, run};

fn current() -> Config {
    // Revision 8.4's X1 refinement was exercised in the reference spike.
    Config::rev8_3_refined()
}

fn no_legacy_state(r: &Ritual) {
    assert!(
        r.summons.iter().all(|s| s.states.is_empty()),
        "the rewritten authored model must contain no recurrence state"
    );
}

/// A canonical snapshot of one terminal history (not execution completion
/// order). Includes admissions, exact source facts, outcomes and absences.
fn signatures(e: &Exploration<'_>) -> Vec<Vec<String>> {
    let render = |v: &Val| match v {
        Val::Fact(f) => e.describe(*f),
        other => format!("{other:?}"),
    };
    let mut terminals = vec![];
    for t in &e.terminals {
        let mut rows: Vec<String> = t
            .facts
            .iter()
            .map(|(&f, _)| format!("fact {} = {}", e.describe(f), e.result(t, f)))
            .collect();
        for (&f, a) in &t.acts {
            let inputs: Vec<_> = a.inputs.iter().map(&render).collect();
            let sources: Vec<_> = a.states.iter().map(&render).collect();
            rows.push(format!(
                "admission {} alt={} again={} inputs={inputs:?} sources={sources:?}",
                e.describe(f),
                a.alt,
                a.again
            ));
        }
        rows.sort();
        terminals.push(rows);
    }
    terminals.sort();
    terminals.dedup();
    terminals
}

#[test]
fn review_loop_projection_matches_legacy_traces_for_success_exhaustion_and_failure() {
    for crash in [false, true] {
        let legacy = s::review_loop(crash);
        let projected = s::review_loop_projected(crash);
        no_legacy_state(&projected);
        let old = model(&legacy, current());
        let new = model(&projected, current());
        assert!(check(&old).accepted(), "legacy: {:?}", check(&old).refusals);
        assert!(
            check(&new).accepted(),
            "projection: {:?}",
            check(&new).refusals
        );
        for budget in 1..=2 {
            let budgets = [("review", budget)];
            let (_, old_e, old_props) = run(&old, &budgets);
            let (_, new_e, new_props) = run(&new, &budgets);
            assert_holds(&old_props);
            assert_holds(&new_props);
            assert_eq!(
                signatures(&old_e),
                signatures(&new_e),
                "budget={budget} check_crash={crash}"
            );
            for terminal in &new_e.terminals {
                let Some(&report) = new_e.acts(terminal, "report").first() else {
                    continue;
                };
                let ending = new_e
                    .acts(terminal, "review")
                    .into_iter()
                    .max_by_key(|&f| new_e.describe(f))
                    .expect("report needs a review visit");
                assert_eq!(
                    new_e.input(terminal, report, 0),
                    new_e.projected(terminal, ending, "plan"),
                    "the final report must read the actual reviewed plan"
                );
            }
        }
    }
}

#[test]
fn nested_feature_projection_matches_original_parent_qualified_traces() {
    let opts = s::FeatureOpts {
        expansion: false,
        populations: vec![],
        suite_fail: [false, false, false],
        suite_crash: false,
        plan_revise: false,
        outer_revise: true,
        review_changes: false,
    };
    let original = s::feature_loop(&opts);
    let projected = s::feature_loop_projected(&opts);
    no_legacy_state(&projected);
    let old = model(&original, current());
    let new = model(&projected, current());
    assert!(check(&old).accepted(), "legacy: {:?}", check(&old).refusals);
    assert!(
        check(&new).accepted(),
        "projection: {:?}",
        check(&new).refusals
    );
    let budgets = [("prep", 2), ("plan", 1), ("implement", 1)];
    let (_, a, pa) = run(&old, &budgets);
    let (_, b, pb) = run(&new, &budgets);
    assert_holds(&pa);
    assert_holds(&pb);
    assert_eq!(signatures(&a), signatures(&b));
    for terminal in &b.terminals {
        for plan in b.acts(terminal, "plan") {
            if b.describe(plan).contains("prep#2/plan#1:") {
                assert!(
                    b.projected(terminal, plan, "seed").contains("prep#2:prep"),
                    "a restarted inner loop must use its current outer round"
                );
            }
        }
    }
}

#[test]
fn optional_self_reads_need_no_projection_or_state() {
    for (r, loop_name, slot, index) in [
        (s::coding_agent_self_read(), "attempt", "code", 1),
        (s::transcript_self_read(), "review", "review", 1),
    ] {
        no_legacy_state(&r);
        assert!(r.summons.iter().all(|s| s.projections.is_empty()));
        let m = model(&r, current());
        let (c, e, props) = run(&m, &[(loop_name, 2)]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&props);
        let mut had_second = false;
        for t in &e.terminals {
            for f in e.acts(t, slot) {
                let name = e.describe(f);
                let source = e.input(t, f, index);
                if name.contains(&format!("{loop_name}#1:")) {
                    assert_eq!(source, "Absent", "first visit source is explicitly absent");
                }
                if name.contains(&format!("{loop_name}#2:")) {
                    had_second = true;
                    assert!(source.contains(&format!("{loop_name}#1:")));
                }
            }
        }
        assert!(had_second, "{slot}: continuation was not reached");
    }
}

#[test]
fn direct_projection_is_available_before_command_settlement_and_survives_failure() {
    let r = s::early_cas_projection();
    no_legacy_state(&r);
    let m = model(&r, current());
    assert!(check(&m).accepted(), "{:?}", check(&m).refusals);
    let mut engine = Engine::new(&m, &[]);
    let mut state = St::default();
    engine.step(&mut state);
    let find = |eng: &Engine<'_>, st: &St, name: &str| -> Option<u32> {
        st.facts
            .keys()
            .copied()
            .find(|f| eng.m.nodes[eng.it.key(*f).node].name == name)
    };
    let prepare = find(&engine, &state, "prepare").expect("prepare admitted");
    assert!(find(&engine, &state, "audit").is_none());
    state.facts.insert(prepare, FS::Pending(0)); // select success
    let mut state = engine.apply_raw(&state, Ev::Settle(prepare));
    let audit = find(&engine, &state, "audit").expect("audit admitted");
    let preview = find(&engine, &state, "preview")
        .expect("preview admitted while audit Waking remains pending");
    assert!(matches!(state.facts[&audit], FS::Pending(_)));
    assert!(matches!(state.facts[&preview], FS::Pending(_)));
    assert_eq!(state.acts[&audit].states[0], Val::Fact(prepare));
    assert_eq!(state.acts[&preview].inputs[0], Val::Fact(prepare));

    // Audit crashes *after* preview has already been admitted.
    state.facts.insert(audit, FS::Pending(1)); // second alphabet entry = crash
    let finished = engine.apply_raw(&state, Ev::Settle(audit));
    assert_eq!(finished.facts[&audit], FS::Settled(1));
    assert_eq!(finished.acts[&preview].inputs[0], Val::Fact(prepare));
    assert!(matches!(finished.facts[&preview], FS::Pending(_)));
}

#[test]
fn rejected_projection_shapes_fail_closed() {
    let mut outside = Ritual::new("no-loop");
    outside
        .summon("p")
        .project_visits("alias", "project.capture", "p.result")
        .ok(&["result"]);
    let m = model(&outside, current());
    assert!(
        m.refusals
            .iter()
            .any(|r| r.code == "ProjectionVisitsWithoutLoop"),
        "first/previous requires a declared bounded recurrence"
    );

    let mut collision = Ritual::new("collision");
    collision
        .summon("p")
        .project("out", "project.capture")
        .ok(&["out"]);
    let m = model(&collision, current());
    assert!(m
        .refusals
        .iter()
        .any(|r| r.code == "ProjectionSlotCollision"));

    let mut invalid_previous = Ritual::new("bad-previous");
    invalid_previous
        .summon("p")
        .max(2)
        .again(admission_model::ritual::outcome("p", "retry"))
        .project_visits("alias", "project.capture", "invocation.missing")
        .out("retry", &[]);
    let m = model(&invalid_previous, current());
    assert!(m
        .refusals
        .iter()
        .any(|r| r.code == "ProjectionPreviousNotOutput"));
}

/// A successful fold in visit 1 cannot substitute for a failed fold in visit
/// 2. This distinguishes an explicit immediate predecessor projection from
/// the deliberately "latest causal producer" semantics of optional self-reads.
#[test]
fn failed_immediate_previous_never_falls_back_to_an_older_cas_fact() {
    let mut ritual = s::review_loop_projected(false);
    let fold = ritual
        .summons
        .iter_mut()
        .find(|s| s.name == "fold")
        .expect("fold exists");
    fold.crash();
    let m = model(&ritual, current());
    let (check, e, props) = run(&m, &[("review", 3)]);
    assert!(check.accepted(), "{:?}", check.refusals);
    assert_holds(&props);

    let mut observed = false;
    for t in &e.terminals {
        let folds = e.acts(t, "fold");
        let had_first_success = folds
            .iter()
            .any(|&f| e.describe(f).contains("review#1:") && e.result(t, f) == "resolved");
        let had_second_failure = folds
            .iter()
            .any(|&f| e.describe(f).contains("review#2:") && e.result(t, f) == "execution_failed");
        if had_first_success && had_second_failure {
            observed = true;
            assert!(
                e.acts(t, "review")
                    .iter()
                    .all(|&f| !e.describe(f).contains("review#3:")),
                "no third visit may run with fold#1 when fold#2 failed"
            );
        }
    }
    assert!(observed, "a failed second fold is reachable");
}

#[test]
fn constant_direct_projection_does_not_satisfy_exact_reuse_variation_guard() {
    let mut r = Ritual::new("constant-alias");
    r.summon("job")
        .max(3)
        .again(admission_model::ritual::outcome("job", "retry"))
        .project("seed", "project.capture")
        .input("job.seed")
        .reuse()
        .out("retry", &[]);
    let m = model(&r, current());
    let c = check(&m);
    assert!(
        c.refusals
            .iter()
            .any(|r| r.code == "ExactReuseWithoutVaryingInput"),
        "an admission-phase alias to a constant CAS fact does not vary by visit"
    );
}
