//! Revision 8.2 (FINDINGS.md §13, phase 0.5d): V1–V4 folded. Bypassed
//! producers are previous-visit inputs (V3, §4.4 step 3), an outer loop's
//! earlier visit is refused (V1, step 4), exact reuse counts only a
//! previous-visit input whose producer is admitted under every `again`
//! alternative (V2), and the required-cycle refusal names the reads a loop
//! would close (V4). `Config::default()` is revision 8.2; `Config::rev8_1()`
//! the previous default.
//!
//! Property 4 under 8.2 (`Config::most_recent_current`): a previous-visit
//! read returns this visit's `P` when it is behind the reader's anchor, and
//! otherwise the latest earlier `P` in the round.

mod common;

use admission_model::checker::check;
use admission_model::config::{BypassQuantifier, Config, DecidedCurrent, PrevVisitRule};
use admission_model::engine::St;
use admission_model::explore::Exploration;
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::{assert_holds, model, run};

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

fn codes(c: &admission_model::checker::CheckReport) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = c.refusals.iter().map(|r| r.code).collect();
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

/// Every accepted plan specimen and §11 case of the earlier runs.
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
        (s::conditional_previous_nested(), vec![("oe", 2), ("e", 3)]),
    ]
}

/// The other specimens of the earlier runs (most of them refused), whose
/// verdicts 8.2 must keep.
fn refused_specimens() -> Vec<Ritual> {
    vec![
        s::split_without_when(),
        s::review_on_implement_work(),
        s::any_over_parallel(),
        s::predicate_names_member(),
        s::optional_from_running_member(),
        s::optional_from_side_branch(),
        s::parallel_sibling_loops(),
        s::overlapping_loops(),
        s::three_level_exit(true),
        s::three_level_exit(false),
        s::template_cross_visit(),
        s::per_visit_member(),
        s::stateless_retry(true, false),
        s::back_edge_from_nested_side_branch(),
        s::parallel_previous(),
        s::unsafe_fail_fast_member(),
        s::mutual_required_readers(),
    ]
}

#[test]
fn presets() {
    let d = Config::default();
    assert_eq!(d, Config::rev8_2());
    assert_eq!(d.prev_visit, PrevVisitRule::RequiredSkeletonBypass);
    assert_eq!(d.bypass_quantifier, BypassQuantifier::SomeState);
    assert_eq!(d.decided_current, DecidedCurrent::Ancestors);
    assert!(d.most_recent_current && d.outer_previous_refused);
    assert!(d.reuse_previous_every_again && d.reuse_feeds_transitive);
    assert!(d.cycle_suggests_optional && !d.bypass_scope);
    assert_eq!(
        Config {
            prev_visit: PrevVisitRule::RequiredSkeleton,
            decided_current: DecidedCurrent::Skip,
            most_recent_current: false,
            outer_previous_refused: false,
            reuse_previous_every_again: false,
            reuse_feeds_transitive: false,
            cycle_suggests_optional: false,
            ..d
        },
        Config::rev8_1()
    );
    let l = Config::rev8_2_literal();
    assert_eq!(l.bypass_quantifier, BypassQuantifier::EveryState);
    assert_eq!(l.decided_current, DecidedCurrent::Literal);
    assert!(Config::rev8_2_refined().bypass_scope);
}

// ── Regression ───────────────────────────────────────────────────────────

/// Every accepted specimen stays accepted and explores clean under 8.2,
/// with the same classification as 8.1 and no bypassed read.
#[test]
fn every_specimen_holds_under_8_2() {
    for (r, b) in accepted_specimens() {
        let m = model(&r, Config::default());
        assert!(m.bypassed.is_empty(), "{}: {:?}", r.name, m.bypassed);
        let m81 = model(&r, Config::rev8_1());
        assert_eq!(m.prev_fixpoints, m81.prev_fixpoints, "{}", r.name);
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
}

/// No other specimen changes its verdict or refusal codes (`mutual_required_readers`
/// keeps `UnboundedCycle`; only its message now names the reads).
#[test]
fn verdicts_unchanged_under_8_2() {
    for r in refused_specimens() {
        let c82 = check(&model(&r, Config::default()));
        let c81 = check(&model(&r, Config::rev8_1()));
        assert_eq!(codes(&c82), codes(&c81), "{}", r.name);
    }
}

// ── V3: bypassed producers are previous-visit inputs ─────────────────────

/// §11 fixture 32: on a `g: fail` visit `m#2` receives `e#1:p`; on a
/// `g: pass` visit, this visit's `p`. The read is classified previous-visit,
/// accepted, and explores with no stale read and no cross-visit join. The
/// classification is stable when computed again on the classified model.
#[test]
fn v3_bypass_is_a_previous_visit_input() {
    let m = model(&s::same_visit_bypass(), Config::default());
    let x = m.id("m");
    assert_eq!(m.bypassed.iter().copied().collect::<Vec<_>>(), vec![(x, 0)]);
    assert!(m.nodes[x].inputs[0].back_edge);
    assert_eq!(m.nodes[x].inputs[0].be_loop, Some(m.loop_of("e")));
    assert!(!m.has_refusal("PreviousVisitUnstable"));
    assert!(!m.has_refusal("UndeliverableInput"));
    let (c, e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(p.undecided.is_empty() && p.other.is_empty(), "{p:#?}");
    let r = reads(&e, "m", 0);
    for want in [
        ("e#1:m", "Absent"),
        ("e#2:m", "e#1:p"),
        ("e#2:m", "e#2:p"),
        ("e#3:m", "e#1:p"),
        ("e#3:m", "e#2:p"),
        ("e#3:m", "e#3:p"),
    ] {
        assert!(
            r.contains(&(want.0.into(), want.1.into())),
            "{want:?} in {r:?}"
        );
    }
    // 8.2's property 4 is not vacuous: with 8.1's form (always an earlier
    // visit), this visit's `p` after `g: pass` is a violation.
    let old = Config {
        most_recent_current: false,
        ..Config::default()
    };
    let (_c, _e, p) = run(&model(&s::same_visit_bypass(), old), &[("e", 2)]);
    assert!(
        p.stale
            .contains("e#2:m received e#2:p but the latest earlier p in the round is e#1:p"),
        "{:#?}",
        p.stale
    );
}

/// §4.1 in the reader's current visit: a bypassed read whose producer may
/// still be running under the bypassing alternative stays refused. With the
/// current-visit check skipped (8.1's treatment of previous-visit inputs),
/// it would be accepted, and it explores clean: the walk never meets
/// `p#n` under `g: fail`, however early it finished, so the refusal is a
/// guard rather than a soundness need. A producer that is never impossible
/// is not bypassed at all, and stays a same-visit timing refusal.
#[test]
fn v3_decided_in_the_current_visit() {
    let m = model(&s::bypass_mixed(), Config::default());
    assert!(m.bypassed.contains(&(m.id("m"), 0)));
    let c = check(&m);
    assert!(c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    let skip = Config {
        decided_current: DecidedCurrent::Skip,
        ..Config::default()
    };
    let m = model(&s::bypass_mixed(), skip);
    let (c, _e, p) = run(&m, &[("e", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let m = model(&s::bypass_racing(), Config::default());
    assert!(m.bypassed.is_empty());
    let c = check(&m);
    assert!(c.has("UndecidedOptionalInput"), "{:?}", c.refusals);
    let (_c, _e, p) = run(&m, &[("e", 2)]);
    assert!(p.stale.contains("e#2:m received e#1:p"), "{:#?}", p.stale);
}

/// A bypassed read by a side branch whose producer never reaches the next
/// visit: this visit's `p` after `g: pass`, absent after `g: fail`. Not
/// undeliverable, and clean.
#[test]
fn v3_bypass_side_branch_is_clean() {
    let m = model(&s::bypass_side_branch(), Config::default());
    let (c, e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(reads(&e, "m", 0)
        .iter()
        .all(|(a, v)| v == "Absent" || v == &a.replace(":m", ":p")));
}

// ── W1: §4.1's decided rule as worded ────────────────────────────────────

/// 8.2's §4.1 applied literally to every previous-visit input in the
/// reader's current visit refuses §2.5 (`code` reads `code.work` and
/// `review.notes`, both still to run in this attempt), the nested
/// downstream reader and mutual readers. The reading that applies it only
/// to producers that can be upstream (`DecidedCurrent::Ancestors`) accepts
/// them all.
#[test]
fn w1_literal_decided_rule_refuses_downstream_reads() {
    for r in [
        s::coding_agent(),
        s::coding_agent_nested(),
        s::coding_agent_review_context(),
        s::nested_downstream_reader(),
        s::mutual_readers(),
    ] {
        let c = check(&model(&r, Config::rev8_2_literal()));
        assert!(
            c.has("UndecidedOptionalInput"),
            "{}: {:?}",
            r.name,
            c.refusals
        );
        assert!(
            check(&model(&r, Config::default())).accepted(),
            "{}",
            r.name
        );
    }
    let c = check(&model(&s::coding_agent(), Config::rev8_2_literal()));
    assert!(c
        .refusals
        .iter()
        .any(|r| r.msg == "code input 2: review may still be running at the anchor"));
}

// ── W2: bypass by a non-member ───────────────────────────────────────────

/// A side branch `m` living in `e`'s visit reads `p`, which the gate `q`
/// runs after. Step 3 requires `m` and `p` to share a loop, and `m` is not
/// a member, so the read stays same-visit, and on a `g: fail` visit the walk
/// returns the previous visit's `p`. The refinement (`bypass_scope`)
/// classifies it, and it is clean.
#[test]
fn w2_bypass_by_a_non_member() {
    let b = [("e", 3)];
    let m = model(&s::bypass_side_reader(), Config::default());
    assert!(m.bypassed.is_empty());
    assert!(!m.loops[m.loop_of("e")].members.contains(&m.id("m")));
    let (c, e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(p.stale.contains("e#2:m received e#1:p"), "{:#?}", p.stale);
    assert!(
        p.other
            .contains("cross-visit-join: m in e#2 consumes e#1:p from e#1"),
        "{:#?}",
        p.other
    );
    assert!(reads(&e, "m", 0).contains(&("e#2:m".into(), "e#1:p".into())));
    let m = model(&s::bypass_side_reader(), Config::rev8_2_refined());
    assert!(m.bypassed.contains(&(m.id("m"), 0)));
    assert_eq!(m.nodes[m.id("m")].inputs[0].be_loop, Some(m.loop_of("e")));
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    // The refinement classifies nothing new on the accepted specimens.
    for (r, _b) in accepted_specimens() {
        let m = model(&r, Config::rev8_2_refined());
        assert!(m.bypassed.is_empty(), "{}: {:?}", r.name, m.bypassed);
        assert!(check(&m).accepted(), "{}", r.name);
    }
}

// ── W3: "makes P impossible", over which states ──────────────────────────

/// The bypass one step removed: `m`'s only alternative is its required
/// read of `k`, and `k` runs after `p` or on `g: fail`. Read as "in every
/// state satisfying the alternative", no alternative of `m` makes `p`
/// impossible, the read stays same-visit, and V3 is back. Read as "in some
/// state", it is classified and clean.
#[test]
fn w3_quantifier_of_the_bypass_clause() {
    let b = [("e", 3)];
    let m = model(&s::transitive_bypass(), Config::default());
    assert!(m.bypassed.contains(&(m.id("m"), 1)));
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let every = Config {
        bypass_quantifier: BypassQuantifier::EveryState,
        ..Config::default()
    };
    let m = model(&s::transitive_bypass(), every);
    assert!(m.bypassed.is_empty());
    let (c, _e, p) = run(&m, &b);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert!(p.stale.contains("e#2:m received e#1:p"), "{:#?}", p.stale);
    // On the direct shape both readings agree.
    let m = model(&s::same_visit_bypass(), every);
    assert!(m.bypassed.contains(&(m.id("m"), 0)));
}

// ── V1: an outer loop's earlier visit ────────────────────────────────────

/// §11 fixture 31: refused with the `state` message; the same Ritual
/// reading `oe.state.notes` is accepted and delivers `og`'s notes from the
/// previous outer visit (the initial value on visit 1).
#[test]
fn v1_outer_previous_visit_is_refused() {
    let m = model(&s::nested_outer_previous(), Config::default());
    let c = check(&m);
    assert_eq!(codes(&c), vec!["OuterVisitUnreachable"], "{:?}", c.refusals);
    assert!(c.refusals[0].msg.contains("which encloses ic's loop ie"));
    assert!(c.refusals[0].msg.contains("Declare oe.state"));
    let m = model(&s::nested_outer_state(), Config::default());
    let (c, e, p) = run(&m, &[("oe", 2), ("ie", 2)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "ic", 1);
    assert_eq!(
        r,
        vec![
            ("oe#1/ie#1:ic".into(), "External".into()),
            ("oe#1/ie#2:ic".into(), "External".into()),
            ("oe#2/ie#1:ic".into(), "oe#1:og".into()),
            ("oe#2/ie#2:ic".into(), "oe#1:og".into()),
        ]
    );
    // A nested-loop member reading its OWN loop's earlier visit is not
    // affected: §2.3 and the nested coding agent stay accepted (above).
}

// ── V2: exact-reuse eligibility ──────────────────────────────────────────

fn outcomes(e: &Exploration, t: &St) -> Vec<String> {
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
}

/// §11 fixture 33: refused; with `p` admitted on every visit, accepted, and
/// a `b` visit can be followed by an `a` visit (no lock-in). Under 8.1 with
/// the same "feeds" reading it is accepted, so the eligibility rule is what
/// changed. Under the model's 8.1 "feeds" reading (an outcome `again` names
/// directly) the rule never applied to this case at all.
#[test]
fn v2_exact_reuse_eligibility() {
    let c = check(&model(&s::reuse_conditional_previous(), Config::default()));
    assert_eq!(
        codes(&c),
        vec!["ExactReuseWithoutVaryingInput"],
        "{:?}",
        c.refusals
    );
    let feeds81 = Config {
        reuse_feeds_transitive: true,
        ..Config::rev8_1()
    };
    assert!(check(&model(&s::reuse_conditional_previous(), feeds81)).accepted());
    assert!(check(&model(&s::reuse_conditional_previous(), Config::rev8_1())).accepted());
    let no_prev = Config {
        reuse_previous_every_again: false,
        ..Config::default()
    };
    assert!(check(&model(&s::reuse_conditional_previous(), no_prev)).accepted());
    let m = model(&s::reuse_always_previous(), Config::default());
    let (c, e, p) = run(&m, &[("job", 4)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    assert!(e.terminals.iter().any(|t| outcomes(&e, t)
        .windows(2)
        .any(|w| w[0] == "b" && w[1] == "a")));
    // The stateless retry without a varying input is still refused, and
    // with `iteration.number` still accepted.
    assert!(
        check(&model(&s::stateless_retry(true, false), Config::default()))
            .has("ExactReuseWithoutVaryingInput")
    );
    assert!(check(&model(&s::stateless_retry(true, true), Config::default())).accepted());
}

// ── V4: the cycle refusal recognizes the closable read ───────────────────

/// The required-skeleton cycle refusal names the non-optional reads a loop
/// closes once they are optional: §4.4's `review` reading
/// `decide.assessment`, §2.5's `code` reading `review.notes` required, and
/// either read of mutual required readers. A cycle with no loop suggests
/// nothing.
#[test]
fn v4_cycle_refusal_names_the_closable_read() {
    let m = model(&s::non_optional_back_edge(), Config::default());
    assert_eq!(
        m.closable_reads,
        vec!["decide→review[2] in review".to_string()]
    );
    assert!(m.refusals.iter().any(|r| r.code == "UnboundedCycle"
        && r.msg
            .contains("optional = true to read the most recent earlier visit's")));
    let mut r = s::coding_agent();
    let code = r.get("code");
    let k = code
        .inputs
        .iter()
        .position(|i| i.source == admission_model::ritual::src("review.notes"))
        .unwrap();
    code.inputs[k].optional = false;
    let m = model(&r, Config::default());
    assert!(m.has_refusal("UnboundedCycle"));
    assert_eq!(
        m.closable_reads,
        vec![format!("review→code[{k}] in attempt")]
    );
    let m = model(&s::mutual_required_readers(), Config::default());
    assert_eq!(
        m.closable_reads,
        vec!["a→b[1] in e".to_string(), "b→a[1] in e".to_string()]
    );
    let m = model(&s::loopless_required_readers(), Config::default());
    assert!(m.has_refusal("UnboundedCycle"));
    assert!(m.closable_reads.is_empty());
    // 8.1's refusal says nothing.
    assert!(model(&s::non_optional_back_edge(), Config::rev8_1())
        .closable_reads
        .is_empty());
}
