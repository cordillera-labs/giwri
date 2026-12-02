//! Revision 8.3 (FINDINGS.md §14, phase 0.5f): W1–W5 folded. One definition
//! of "a visit holds `M`" and "`P` upstream in `M`'s visit" drives §4.4
//! step 3 and §4.1's current-visit check; "feeds" for exact reuse runs
//! through `again` and `when` atoms. `Config::default()` is revision 8.3
//! as worded (`Config::rev8_3()`); `Config::rev8_2()` the previous default.

mod common;

use admission_model::checker::check;
use admission_model::config::Config;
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

fn codes(m: &admission_model::model::Model) -> Vec<&'static str> {
    check(m).refusals.iter().map(|r| r.code).collect()
}

/// Every specimen of every run (79 Rituals), argument variants included.
fn every_specimen() -> Vec<Ritual> {
    let mut all = vec![
        s::repair(),
        s::reviewers_quorum(),
        s::fail_fast_group(),
        s::lead_in_chain(),
        s::two_branch_lead_in(),
        s::gated_lead_in(),
        s::side_branch(),
        s::side_branch_join(),
        s::split_without_when(),
        s::review_on_implement_work(),
        s::any_over_parallel(),
        s::predicate_names_member(),
        s::non_optional_back_edge(),
        s::optional_from_running_member(),
        s::optional_from_side_branch(),
        s::parallel_sibling_loops(),
        s::overlapping_loops(),
        s::nested_back_edge(),
        s::deep_consumer(),
        s::back_edge_from_fold(),
        s::fold_without_when(),
        s::nested_review_loop(),
        s::side_branch_chain(),
        s::final_join(),
        s::again_on_inner_exhaustion(),
        s::again_on_inner_exit_gate(),
        s::again_on_direct_member(),
        s::nested_exit(),
        s::per_visit_cohorts(),
        s::per_visit_loop(),
        s::per_visit_member(),
        s::alternatives_disagree(),
        s::template_cross_visit(),
        s::back_edge_from_nested_side_branch(),
        s::alphabet_lifting_nested(),
        s::coding_agent(),
        s::coding_agent_nested(),
        s::coding_agent_review_context(),
        s::mutual_readers(),
        s::nested_downstream_reader(),
        s::conditional_previous(),
        s::unsafe_fail_fast_member(),
        s::fail_fast_pair(),
        s::mutual_required_readers(),
        s::nested_outer_previous(),
        s::parallel_previous(),
        s::reuse_conditional_previous(),
        s::conditional_previous_nested(),
        s::same_visit_bypass(),
        s::nested_outer_state(),
        s::reuse_always_previous(),
        s::transitive_bypass(),
        s::bypass_racing(),
        s::bypass_side_branch(),
        s::loopless_required_readers(),
        s::bypass_side_reader(),
        s::bypass_mixed(),
        s::reuse_data_gate(),
        s::reuse_data_gate_varying(),
        s::side_reads_gate(),
        s::review_loop(false),
        s::review_loop(true),
        s::feature_loop(&s::FeatureOpts::default()),
        s::shards(&[0, 1, 2]),
        s::votes(&[0, 1, 2]),
        s::stateless_retry(true, false),
        s::stateless_retry(true, true),
        s::stateless_retry(false, false),
    ];
    for w in ["exits", "sides", "mixed", "alts"] {
        all.push(s::sibling_loops_join(w));
    }
    for b in [false, true] {
        all.push(s::template_cross_visit_with(b));
        all.push(s::three_level_exit(b));
        all.push(s::alphabet_lifting(b));
        all.push(s::nested_expansion(b));
    }
    all
}

fn feature_small() -> s::FeatureOpts {
    s::FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, false, false],
        ..s::FeatureOpts::default()
    }
}

/// The accepted plan specimens and §11 cases of earlier runs.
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
        (s::nested_outer_state(), vec![("oe", 2), ("ie", 2)]),
        (s::reuse_always_previous(), vec![("job", 4)]),
        (s::same_visit_bypass(), vec![("e", 3)]),
        (s::bypass_side_branch(), vec![("e", 3)]),
    ]
}

#[test]
fn presets() {
    assert_eq!(Config::default(), Config::rev8_3());
    assert_eq!(
        Config {
            holds_rule: true,
            bypass_scope: true,
            ..Config::rev8_2()
        },
        Config::rev8_3()
    );
    assert_eq!(
        Config {
            reuse_feeds_data: true,
            ..Config::rev8_3()
        },
        Config::rev8_3_refined()
    );
}

/// 8.3 as worded equals the 0.5d refinement (`rev8_2_refined()`) on every
/// specimen of every run: the same classification, the same forced reads
/// and the same refusal codes. `side_reads_gate` is the one difference,
/// and it is 8.3's first clause for non-members, which 0.5d did not propose.
#[test]
fn literal_equals_the_0_5d_refinement() {
    for r in every_specimen() {
        let (a, b) = (
            model(&r, Config::rev8_3()),
            model(&r, Config::rev8_2_refined()),
        );
        if r.name == "side-reads-gate" {
            assert_ne!(a.prev_fixpoints, b.prev_fixpoints);
            continue;
        }
        assert_eq!(a.prev_fixpoints, b.prev_fixpoints, "{}", r.name);
        assert_eq!(a.bypassed, b.bypassed, "{}", r.name);
        assert_eq!(codes(&a), codes(&b), "{}", r.name);
        assert!(!a.has_refusal("PreviousVisitUnstable"), "{}", r.name);
    }
}

/// No specimen changes verdict between 8.2 and 8.3, except
/// `side_reads_gate` (refused under 8.2, accepted under 8.3). One refused
/// guardrail gains a code: `review_on_implement_work` (named "feature"),
/// where `escalate`'s optional read of the review Gather is now a bypassed
/// read of a non-member, refused as `UndecidedBackEdgeInput` too.
#[test]
fn verdicts_against_8_2() {
    let mut changed = vec![];
    for r in every_specimen() {
        let (a, b) = (model(&r, Config::rev8_3()), model(&r, Config::rev8_2()));
        let (ca, cb) = (codes(&a), codes(&b));
        if r.name == "side-reads-gate" {
            assert!(ca.is_empty(), "{ca:?}");
            assert_eq!(cb, vec!["UndecidedOptionalInput"]);
            continue;
        }
        assert_eq!(ca.is_empty(), cb.is_empty(), "{}", r.name);
        if ca != cb {
            changed.push((r.name.clone(), ca, cb));
        }
    }
    assert_eq!(changed.len(), 1, "{changed:#?}");
    assert!(changed[0].1.contains(&"UndecidedBackEdgeInput"));
    let m = model(&s::review_on_implement_work(), Config::rev8_3());
    assert!(m.bypassed.contains(&(m.id("escalate"), 5)));
    for (r, b) in accepted_specimens() {
        let m = model(&r, Config::default());
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
}

// ── Fixtures 34–36 ───────────────────────────────────────────────────────

/// Fixture 34 (W2): the non-member reader is classified and clean.
#[test]
fn fixture_34_side_branch_bypass() {
    let m = model(&s::bypass_side_reader(), Config::default());
    let x = m.id("m");
    assert!(m.bypassed.contains(&(x, 0)));
    assert_eq!(m.nodes[x].inputs[0].be_loop, Some(m.loop_of("e")));
    let (c, e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "m", 0);
    assert!(r.contains(&("e#2:m".into(), "e#1:p".into())), "{r:?}");
    assert!(r.contains(&("e#2:m".into(), "e#2:p".into())), "{r:?}");
}

/// Fixture 35 (W3): the transitive bypass is classified and clean.
#[test]
fn fixture_35_transitive_bypass() {
    let m = model(&s::transitive_bypass(), Config::default());
    assert!(m.bypassed.contains(&(m.id("m"), 1)));
    let (c, _e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
}

/// Fixture 36 (W1): downstream reads stay accepted, and explore clean.
#[test]
fn fixture_36_downstream_reads_accepted() {
    for (r, b) in [
        (s::coding_agent(), vec![("attempt", 3)]),
        (s::coding_agent_nested(), vec![("prep", 2), ("attempt", 2)]),
        (s::coding_agent_review_context(), vec![("attempt", 3)]),
        (s::nested_downstream_reader(), vec![("oe", 2), ("ie", 2)]),
        (s::mutual_readers(), vec![("e", 3)]),
    ] {
        let m = model(&r, Config::default());
        let (c, _e, p) = run(&m, &b);
        assert!(c.accepted(), "{}: {:?}", r.name, c.refusals);
        assert_holds(&p);
    }
    // The guard still refuses an upstream producer that may be running.
    assert!(check(&model(&s::bypass_mixed(), Config::default())).has("UndecidedOptionalInput"));
}

/// 8.3's first clause for a non-member: a side branch's optional read of
/// the loop gate's disposition is previous-visit (absent on visit 1, then
/// the previous visit's gate), accepted and clean.
#[test]
fn non_member_reads_a_non_upstream_member() {
    let m = model(&s::side_reads_gate(), Config::default());
    let x = m.id("s");
    assert!(m.nodes[x].inputs[1].back_edge);
    let (c, e, p) = run(&m, &[("e", 3)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "s", 1);
    assert!(r.contains(&("e#1:s".into(), "Absent".into())), "{r:?}");
    assert!(r.contains(&("e#2:s".into(), "e#1:q".into())), "{r:?}");
    assert!(
        r.iter().all(|(a, v)| v == "Absent" || a[2..3] > v[2..3]),
        "{r:?}"
    );
}

/// W5: the V1 message names the `initial`.
#[test]
fn v1_message_names_initial() {
    let c = check(&model(&s::nested_outer_previous(), Config::default()));
    assert!(c.refusals[0]
        .msg
        .contains("Declare oe.state with an initial and previous = og"));
}

// ── X1: "feeds" and data reads ───────────────────────────────────────────

/// `job` declares exact reuse with no varying input, and feeds `again`
/// only through the gate's data read of `job.out`. 8.3 accepts it. Every
/// `job` Activation has the same inputs, so every visit after the first
/// replays `job#1`, and the loop's only fresh work is `g` re-judging the
/// same artifact. Counting data reads (`rev8_3_refined()`) refuses it, and
/// accepts it with `iteration.number`.
#[test]
fn x1_data_read_feeds_again() {
    let m = model(&s::reuse_data_gate(), Config::default());
    let (c, e, p) = run(&m, &[("job", 4)]);
    assert!(c.accepted(), "{:?}", c.refusals);
    assert_holds(&p);
    let r = reads(&e, "job", 0);
    assert_eq!(r.len(), 4, "{r:?}");
    assert!(r.iter().all(|(_, v)| v == "External"), "{r:?}");
    assert!(
        check(&model(&s::reuse_data_gate(), Config::rev8_3_refined()))
            .has("ExactReuseWithoutVaryingInput")
    );
    assert!(check(&model(
        &s::reuse_data_gate_varying(),
        Config::rev8_3_refined()
    ))
    .accepted());
    // The same shape with the outcome named by again is refused by 8.3.
    assert!(
        check(&model(&s::stateless_retry(true, false), Config::default()))
            .has("ExactReuseWithoutVaryingInput")
    );
    // The refinement changes no other specimen's verdict.
    for r in every_specimen() {
        if r.name == "reuse-data-gate" {
            continue;
        }
        let (a, b) = (
            model(&r, Config::rev8_3()),
            model(&r, Config::rev8_3_refined()),
        );
        assert_eq!(codes(&a), codes(&b), "{}", r.name);
    }
}
