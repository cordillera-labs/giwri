//! Property 7 survey: checker verdict vs exhaustive exploration for every case,
//! property 3 exactness (flagged vs actually varying), and state-space sizes.
//! Prints a table (run with `--nocapture`).
//!
//! Every row whose rule is the revision-8 walk is explored with the revision-7
//! case rules as a shadow, and the `walk≠cases` column counts the admissions
//! whose pinned inputs differ (FINDINGS.md §11.1).
//!
//! Under `Config::default()` (revision 8.3) it asserts:
//! - soundness: every accepted case explores clean, except documented defects;
//! - precision: every refused case shows its defect in exploration, except
//!   structural refusals and documented imprecisions (`Spurious`, which must
//!   explore clean).

mod common;

use admission_model::checker::check;
use admission_model::config::{
    AdmissionIdentity, AlternativeScopes, Config, ContinuationKeys, LaunchPoint, MemberFinal,
    NestedVisitLookup, PerScopeRule, Recovery, ResolutionRule, SingleAttachment, TemplateInputs,
    TimingFlag,
};
use admission_model::engine::Env;
use admission_model::explore::{explore_shadow, Props};
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::model;

/// What the survey asserts about a row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// Accepted, and every property holds.
    Clean,
    /// Refused, and exploration exhibits the defect the refusal is about.
    Exhibited,
    /// Refused by a structural rule (exploration may be clean).
    Structural,
    /// A documented defect (an earlier revision's row, or a new finding):
    /// printed only.
    Documented,
    /// Refused, but exploration is clean: a documented precision loss.
    Spurious,
    /// As `Spurious`, for a row whose only varying inputs are the flagged
    /// timing-dependent ones (§2.3's optional suite reports).
    SpuriousFlagged,
}

type Case = (
    &'static str,
    Ritual,
    Config,
    Vec<(&'static str, u32)>,
    Env,
    Expect,
);

fn exhibits(p: &Props) -> bool {
    !p.all_hold() || !p.varying_inputs.is_empty()
}

fn row(name: &str, r: &Ritual, cfg: Config, budgets: &[(&str, u32)], env: Env) -> (bool, Props) {
    let m = model(r, cfg);
    let walk = cfg.resolution == ResolutionRule::Walk;
    let c = check(&m);
    let mut e = explore_shadow(&m, budgets, env, walk.then_some(ResolutionRule::Cases));
    let p = e.properties(&c.flagged);
    let codes: Vec<&str> = c.refusals.iter().map(|x| x.code).collect();
    let mut viol: Vec<String> = vec![];
    for (k, set) in [
        ("at-most-once", &p.at_most_once),
        ("admitted-nondet", &p.admitted_nondeterminism),
        ("stale", &p.stale),
        ("ceiling", &p.ceiling),
        ("undecided", &p.undecided),
        ("other", &p.other),
        ("final-records", &p.final_records),
    ] {
        if !set.is_empty() {
            viol.push(format!("{k}×{}", set.len()));
        }
    }
    if !p.unflagged_varying.is_empty() {
        viol.push(format!("unflagged-varying {:?}", p.unflagged_varying));
    }
    if p.held_terminals > 0 {
        viol.push(format!("(held terminals {})", p.held_terminals));
    }
    if p.conflict_terminals > 0 {
        viol.push(format!("(conflict terminals {})", p.conflict_terminals));
    }
    if p.fenced_terminals > 0 {
        viol.push(format!("(fenced terminals {})", p.fenced_terminals));
    }
    // Property 6 invariants on every terminal.
    for t in &e.terminals {
        for l in e.leaves(t) {
            assert!(!l.fact.is_empty());
        }
        let cancelled: Vec<String> = t
            .facts
            .iter()
            .filter(|(_, fs)| matches!(fs, admission_model::engine::FS::Cancelled { .. }))
            .map(|(f, _)| e.describe(*f))
            .collect();
        assert!(
            e.leaves(t).iter().all(|l| !cancelled.contains(&l.fact)),
            "a cancelled member is never a leaf"
        );
    }
    let mut codes = codes;
    codes.dedup();
    let diffs = if walk {
        format!("{} of {}", p.resolution_diffs.len(), e.eng.shadow_checks)
    } else {
        "—".to_string()
    };
    println!(
        "| {name} | {budgets:?} | {} | {} | {} | {} | {} | {:?} | {diffs} |",
        p.states,
        p.terminals,
        if codes.is_empty() {
            "accept".to_string()
        } else {
            codes.join(",")
        },
        if viol.is_empty() {
            "clean".to_string()
        } else {
            viol.join("; ")
        },
        p.varying_inputs.len(),
        p.flagged_not_varying,
    );
    (c.accepted(), p)
}

#[allow(clippy::too_many_lines)]
#[test]
fn survey() {
    use Expect::{Clean, Documented, Exhibited, Spurious, SpuriousFlagged, Structural};
    let d = Config::default;
    let fo = s::FeatureOpts::default;
    let all_fail = s::FeatureOpts {
        suite_fail: [true, true, true],
        ..fo()
    };
    let crashy = s::FeatureOpts {
        suite_fail: [true, true, true],
        suite_crash: true,
        populations: vec![0, 1, 2, 3],
        ..fo()
    };
    let one_failer = s::FeatureOpts {
        populations: vec![0, 1],
        suite_fail: [true, false, false],
        ..fo()
    };
    let small = s::FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        plan_revise: false,
        review_changes: false,
        ..fo()
    };
    let mut split_small = s::feature_loop(&small);
    split_small.get("split").when = None;
    let mut review_small = s::feature_loop(&small);
    review_small.get("review").when = None;
    review_small
        .get("review")
        .inputs
        .retain(|i| !matches!(&i.source, admission_model::ritual::Source::Slot(p, _) if p == "code_review_results"));
    let mut t2_feature = s::feature_loop(&s::FeatureOpts {
        populations: vec![1],
        suite_fail: [true, false, false],
        outer_revise: false,
        review_changes: false,
        ..fo()
    });
    t2_feature.get("code_review").input("plan.draft");
    let rev6 = Config::rev6;
    let rev3 = Config::rev3;
    let rev4 = Config::rev4;
    let rev5 = Config::rev5;
    let no = Env::default;
    let crash = Env {
        crashes: 1,
        divergent: true,
        ..Env::default()
    };
    let cases: Vec<Case> = vec![
        // ── Specimens (revision 6) ──
        ("repair", s::repair(), d(), vec![], no(), Clean),
        (
            "review-loop",
            s::review_loop(true),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        (
            "feature (expansion, all suites fail)",
            s::feature_loop(&all_fail),
            d(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "feature (two outer rounds)",
            s::feature_loop(&one_failer),
            d(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "feature (static group)",
            s::feature_loop(&s::FeatureOpts {
                expansion: false,
                ..all_fail.clone()
            }),
            d(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "feature (crashes, pop≤3)",
            s::feature_loop(&crashy),
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "U1 feature (budgets 3)",
            s::feature_loop(&one_failer),
            d(),
            vec![("prep", 1), ("plan", 3), ("implement", 3)],
            no(),
            Clean,
        ),
        (
            "rev8: U1 feature (budgets 3)",
            s::feature_loop(&one_failer),
            Config::rev8(),
            vec![("prep", 1), ("plan", 3), ("implement", 3)],
            no(),
            Documented,
        ),
        (
            "feature (budgets 3, rev8_refined)",
            s::feature_loop(&one_failer),
            Config::rev8_refined(),
            vec![("prep", 1), ("plan", 3), ("implement", 3)],
            no(),
            Clean,
        ),
        ("reviewers", s::reviewers_quorum(), d(), vec![], no(), Clean),
        (
            "shards pop≤4",
            s::shards(&[0, 1, 2, 3, 4]),
            d(),
            vec![],
            no(),
            Clean,
        ),
        (
            "votes pop≤4",
            s::votes(&[0, 1, 2, 3, 4]),
            d(),
            vec![],
            no(),
            Clean,
        ),
        (
            "fail-fast group",
            s::fail_fast_group(),
            d(),
            vec![],
            no(),
            Clean,
        ),
        (
            "lead-in chain",
            s::lead_in_chain(),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        (
            "two-branch lead-in",
            s::two_branch_lead_in(),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        (
            "gated lead-in",
            s::gated_lead_in(),
            d(),
            vec![("review", 2)],
            no(),
            Clean,
        ),
        (
            "stateless retry",
            s::stateless_retry(false, false),
            d(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        (
            "retry + reuse + iteration",
            s::stateless_retry(true, true),
            d(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        // ── §11 cases 17–25 (revision 6) ──
        (
            "17 nested review loop",
            s::nested_review_loop(),
            d(),
            vec![("round", 2), ("review", 2)],
            no(),
            Clean,
        ),
        (
            "18 side branch",
            s::side_branch(),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        (
            "19 side-branch join",
            s::side_branch_join(),
            d(),
            vec![("review", 2)],
            no(),
            Exhibited,
        ),
        (
            "20 deep consumer",
            s::deep_consumer(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "21 nested back-edge",
            s::nested_back_edge(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "23 back-edge from fold",
            s::back_edge_from_fold(),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        (
            "25 fold without when",
            s::fold_without_when(),
            d(),
            vec![("review", 3)],
            no(),
            Clean,
        ),
        // ── Guardrail and review-finding mutations (revision 6) ──
        (
            "any over parallel",
            s::any_over_parallel(),
            d(),
            vec![],
            no(),
            Exhibited,
        ),
        (
            "U5 optional from running member",
            s::optional_from_running_member(),
            d(),
            vec![("review", 2)],
            no(),
            Spurious,
        ),
        (
            "U5 optional from side branch (undeliverable)",
            s::optional_from_side_branch(),
            d(),
            vec![("review", 2)],
            no(),
            Spurious,
        ),
        (
            "non-optional back-edge",
            s::non_optional_back_edge(),
            d(),
            vec![("review", 2)],
            no(),
            Structural,
        ),
        (
            "split without when",
            split_small,
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            no(),
            Exhibited,
        ),
        (
            "review on implement.work",
            review_small,
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            no(),
            Exhibited,
        ),
        (
            "Mo3 retry exact reuse",
            s::stateless_retry(true, false),
            d(),
            vec![("job", 3)],
            no(),
            Structural,
        ),
        // ── Revision 6: the side-branch and attachment test set ──
        (
            "again on inner exhaustion",
            s::again_on_inner_exhaustion(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "again on a direct member",
            s::again_on_direct_member(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "N1 side-branch chain",
            s::side_branch_chain(),
            d(),
            vec![("review", 2)],
            no(),
            Clean,
        ),
        (
            "N1 sibling join, two exits",
            s::sibling_loops_join("exits"),
            d(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Clean,
        ),
        (
            "N1 sibling join, two side branches",
            s::sibling_loops_join("sides"),
            d(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Exhibited,
        ),
        (
            "N1 sibling join, side branch + later exit",
            s::sibling_loops_join("mixed"),
            d(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Exhibited,
        ),
        (
            "N2 single coordinator, one crash (fenced)",
            s::fail_fast_group(),
            d(),
            vec![],
            Env {
                crashes: 1,
                divergent: false,
                ..Env::default()
            },
            Clean,
        ),
        (
            "R5 merged coordinators' records",
            s::fail_fast_group(),
            d(),
            vec![],
            Env::merged(),
            Clean,
        ),
        (
            "N3 final join",
            s::final_join(),
            d(),
            vec![("review", 2)],
            no(),
            Clean,
        ),
        (
            "N5 overlapping pair (rule 1)",
            s::overlapping_loops(),
            d(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Exhibited,
        ),
        (
            "R1 nested exit",
            s::nested_exit(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "R2 per-visit cohorts",
            s::per_visit_cohorts(),
            d(),
            vec![("review", 2)],
            no(),
            Clean,
        ),
        (
            "R3 per-visit member",
            s::per_visit_member(),
            d(),
            vec![("review", 2), ("q", 2)],
            no(),
            Exhibited,
        ),
        (
            "R4 again on inner exit gate",
            s::again_on_inner_exit_gate(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "back-edge input from a nested side branch",
            s::back_edge_from_nested_side_branch(),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Exhibited,
        ),
        // ── Revision-6 findings, resolved under revision 7 ──
        (
            "S1 alternatives lift differently",
            s::alternatives_disagree(),
            d(),
            vec![("round", 2), ("review", 2)],
            no(),
            Clean,
        ),
        (
            "S1 alternatives on sibling chains",
            s::sibling_loops_join("alts"),
            d(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Exhibited,
        ),
        (
            "S2 template input across visits (Mo6 refused)",
            s::template_cross_visit(),
            d(),
            vec![("review", 2)],
            no(),
            Spurious,
        ),
        (
            "S2 (rev7_refined)",
            s::template_cross_visit(),
            Config::rev7_refined(),
            vec![("review", 2)],
            no(),
            Exhibited,
        ),
        (
            "S3 post can fail (seen in job)",
            s::alphabet_lifting(true),
            d(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        (
            "S3 post cannot fail (seen in job)",
            s::alphabet_lifting(false),
            d(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        (
            "three-level exit, mid continues",
            s::three_level_exit(true),
            d(),
            vec![("outer", 2), ("mid", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "S4 three-level exit, outer continues",
            s::three_level_exit(false),
            d(),
            vec![("outer", 2), ("mid", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "S5 feature, plan never revises",
            s::feature_loop(&small),
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            no(),
            Clean,
        ),
        // ── Revision-7 findings ──
        (
            "T2 code_review reads plan.draft",
            t2_feature.clone(),
            d(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "T2 (rev7_refined)",
            t2_feature.clone(),
            Config::rev7_refined(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        (
            "T4 optional template input across visits (Mo6 refused)",
            s::template_cross_visit_with(true),
            d(),
            vec![("review", 2)],
            no(),
            Spurious,
        ),
        (
            "T4 (rev7_refined)",
            s::template_cross_visit_with(true),
            Config::rev7_refined(),
            vec![("review", 2)],
            no(),
            Exhibited,
        ),
        (
            "expansion inside a nested loop",
            s::nested_expansion(true),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "T2 expansion after a nested loop",
            s::nested_expansion(false),
            d(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "T2 nested (rev7_refined)",
            s::nested_expansion(false),
            Config::rev7_refined(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "T3 again on a nested once fact, post cannot fail",
            s::alphabet_lifting_nested(),
            d(),
            vec![("outer", 2), ("job", 2)],
            no(),
            Spurious,
        ),
        (
            "feature, revision-7 refinements",
            s::feature_loop(&one_failer),
            Config::rev7_refined(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        // ── Revision 8 (phase 0.5) ──
        (
            "26 coding agent (§2.5)",
            s::coding_agent(),
            d(),
            vec![("attempt", 3)],
            no(),
            Clean,
        ),
        (
            "26 coding agent nested, prep.state.work",
            s::coding_agent_nested(),
            d(),
            vec![("prep", 2), ("attempt", 2)],
            no(),
            Clean,
        ),
        (
            "U3 §2.5 review also reads attempt.context",
            s::coding_agent_review_context(),
            d(),
            vec![("attempt", 3)],
            no(),
            Clean,
        ),
        (
            "rev8: U3 §2.5 review also reads attempt.context",
            s::coding_agent_review_context(),
            Config::rev8(),
            vec![("attempt", 3)],
            no(),
            Structural,
        ),
        (
            "U3 §2.5 review reads attempt.context (rev8_refined)",
            s::coding_agent_review_context(),
            Config::rev8_refined(),
            vec![("attempt", 3)],
            no(),
            Clean,
        ),
        (
            "U3 mutual readers",
            s::mutual_readers(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8: U3 mutual readers",
            s::mutual_readers(),
            Config::rev8(),
            vec![("e", 2)],
            no(),
            Structural,
        ),
        (
            "U3 mutual required readers",
            s::mutual_required_readers(),
            d(),
            vec![("e", 2)],
            no(),
            Structural,
        ),
        (
            "U3 nested downstream reader",
            s::nested_downstream_reader(),
            d(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Clean,
        ),
        (
            "rev8: U3 nested downstream reader",
            s::nested_downstream_reader(),
            Config::rev8(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Structural,
        ),
        (
            "U3 nested downstream reader (rev8_refined)",
            s::nested_downstream_reader(),
            Config::rev8_refined(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Clean,
        ),
        (
            "U1 conditional previous producer",
            s::conditional_previous(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8: U1 conditional previous producer",
            s::conditional_previous(),
            Config::rev8(),
            vec![("e", 3)],
            no(),
            Documented,
        ),
        (
            "U1 conditional previous (rev8_refined)",
            s::conditional_previous(),
            Config::rev8_refined(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "U2 review loop, per-path walk (rev8_literal)",
            s::review_loop(true),
            Config::rev8_literal(),
            vec![("review", 3)],
            no(),
            Documented,
        ),
        (
            "27 stop between dispatch and Waking",
            s::fail_fast_group(),
            d(),
            vec![],
            Env {
                dispatch: true,
                ..Env::default()
            },
            Clean,
        ),
        (
            "28 crash while stopping, dispatch (fenced)",
            s::fail_fast_group(),
            d(),
            vec![],
            Env::crash_dispatch(),
            Clean,
        ),
        (
            "U4 crash while stopping, dispatch (rev8_literal)",
            s::fail_fast_group(),
            Config::rev8_literal(),
            vec![],
            Env::crash_dispatch(),
            Documented,
        ),
        (
            "28 unsafe fail-fast member",
            s::unsafe_fail_fast_member(),
            d(),
            vec![],
            no(),
            Structural,
        ),
        (
            "29 fail-fast pair, crash anywhere + dispatch",
            s::fail_fast_pair(),
            d(),
            vec![],
            Env {
                crashes: 1,
                crash_anywhere: true,
                dispatch: true,
                ..Env::default()
            },
            Clean,
        ),
        (
            "29 repair, crash anywhere, scope keys",
            s::repair(),
            d(),
            vec![],
            Env {
                crashes: 1,
                crash_anywhere: true,
                ..Env::default()
            },
            Clean,
        ),
        (
            "feature crashes, crash + dispatch (fenced)",
            s::feature_loop(&s::FeatureOpts {
                populations: vec![1],
                suite_fail: [true, true, false],
                plan_revise: false,
                outer_revise: false,
                review_changes: false,
                ..fo()
            }),
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            Env::crash_dispatch(),
            Clean,
        ),
        (
            "feature, revision-8 refinements",
            s::feature_loop(&one_failer),
            Config::rev8_refined(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        // ── Revision 8.1 (phase 0.5b): the hunt, under 8.1 ──
        (
            "rev8.1: V1 inner member reads outer previous visit",
            s::nested_outer_previous(),
            Config::rev8_1(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Documented,
        ),
        (
            "rev8.1: H2 parallel producer, latest two visits back",
            s::parallel_previous(),
            Config::rev8_1(),
            vec![("e", 3)],
            no(),
            Exhibited,
        ),
        (
            "rev8.1: V2 exact reuse, conditional previous producer",
            s::reuse_conditional_previous(),
            Config::rev8_1(),
            vec![("job", 4)],
            no(),
            Clean,
        ),
        (
            "rev8.1: H4 nested conditional previous",
            s::conditional_previous_nested(),
            Config::rev8_1(),
            vec![("oe", 2), ("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8.1: V3 same-visit read, producer bypassed",
            s::same_visit_bypass(),
            Config::rev8_1(),
            vec![("e", 3)],
            no(),
            Documented,
        ),
        // ── Revision 8.2 (phase 0.5d) ──
        (
            "V1 inner member reads outer previous visit",
            s::nested_outer_previous(),
            d(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Exhibited,
        ),
        (
            "V1 the same read through oe.state.notes",
            s::nested_outer_state(),
            d(),
            vec![("oe", 2), ("ie", 2)],
            no(),
            Clean,
        ),
        (
            "H2 parallel producer, latest two visits back",
            s::parallel_previous(),
            d(),
            vec![("e", 3)],
            no(),
            Exhibited,
        ),
        (
            "V2 exact reuse, conditional previous producer",
            s::reuse_conditional_previous(),
            d(),
            vec![("job", 4)],
            no(),
            Structural,
        ),
        (
            "V2 exact reuse, producer on every visit",
            s::reuse_always_previous(),
            d(),
            vec![("job", 4)],
            no(),
            Clean,
        ),
        (
            "H4 nested conditional previous",
            s::conditional_previous_nested(),
            d(),
            vec![("oe", 2), ("e", 3)],
            no(),
            Clean,
        ),
        (
            "V3 same-visit read, producer bypassed",
            s::same_visit_bypass(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "W3 bypass one step removed",
            s::transitive_bypass(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8.2 literal: W3 bypass one step removed",
            s::transitive_bypass(),
            Config::rev8_2_literal(),
            vec![("e", 3)],
            no(),
            Documented,
        ),
        (
            "V3 bypass racing a parallel producer",
            s::bypass_racing(),
            d(),
            vec![("e", 2)],
            no(),
            Exhibited,
        ),
        (
            "V3 bypass, producer sometimes running",
            s::bypass_mixed(),
            d(),
            vec![("e", 2)],
            no(),
            Spurious,
        ),
        (
            "V3 bypass by a side branch (never upstream of the gate)",
            s::bypass_side_branch(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "W2 bypass by a non-member reader",
            s::bypass_side_reader(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8.2: W2 bypass by a non-member reader",
            s::bypass_side_reader(),
            Config::rev8_2(),
            vec![("e", 3)],
            no(),
            Documented,
        ),
        (
            "W2 bypass by a non-member reader (rev8_2_refined)",
            s::bypass_side_reader(),
            Config::rev8_2_refined(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8.2 literal: §2.5 coding agent",
            s::coding_agent(),
            Config::rev8_2_literal(),
            vec![("attempt", 3)],
            no(),
            Documented,
        ),
        // ── Revision 8.3 (phase 0.5f) ──
        (
            "8.3 side branch reads the gate (non-upstream member)",
            s::side_reads_gate(),
            d(),
            vec![("e", 3)],
            no(),
            Clean,
        ),
        (
            "rev8.2: side branch reads the gate",
            s::side_reads_gate(),
            Config::rev8_2(),
            vec![("e", 3)],
            no(),
            Exhibited,
        ),
        (
            "X1 exact reuse fed through a data read",
            s::reuse_data_gate(),
            d(),
            vec![("job", 4)],
            no(),
            Documented,
        ),
        (
            "X1 exact reuse fed through a data read (rev8_3_refined)",
            s::reuse_data_gate(),
            Config::rev8_3_refined(),
            vec![("job", 4)],
            no(),
            Structural,
        ),
        (
            "X1 with iteration.number (rev8_3_refined)",
            s::reuse_data_gate_varying(),
            Config::rev8_3_refined(),
            vec![("job", 4)],
            no(),
            Clean,
        ),
        (
            "V4 loopless required readers",
            s::loopless_required_readers(),
            d(),
            vec![],
            no(),
            Structural,
        ),
        (
            "rev8: feature (two outer rounds)",
            s::feature_loop(&one_failer),
            Config::rev8(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Documented,
        ),
        // ── Revision 7, for comparison ──
        (
            "rev7: feature (budgets 3)",
            s::feature_loop(&one_failer),
            Config::rev7(),
            vec![("prep", 1), ("plan", 3), ("implement", 3)],
            no(),
            Clean,
        ),
        (
            "rev7: optional from running member",
            s::optional_from_running_member(),
            Config::rev7(),
            vec![("review", 2)],
            no(),
            Exhibited,
        ),
        (
            "rev7: optional from side branch",
            s::optional_from_side_branch(),
            Config::rev7(),
            vec![("review", 2)],
            no(),
            Exhibited,
        ),
        (
            "rev7: N2 single coordinator, one crash (held)",
            s::fail_fast_group(),
            Config::rev7(),
            vec![],
            Env {
                crashes: 1,
                ..Env::default()
            },
            Clean,
        ),
        (
            "rev7: M2 worker launches after the stop",
            s::fail_fast_group(),
            Config {
                launch: LaunchPoint::WorkerWaking,
                ..Config::rev7()
            },
            vec![],
            Env {
                dispatch: true,
                ..Env::default()
            },
            Documented,
        ),
        (
            "rev7: Mo5 repair, crash anywhere, plain keys",
            s::repair(),
            Config {
                continuation_keys: ContinuationKeys::Plain,
                ..Config::rev7()
            },
            vec![],
            Env {
                crashes: 1,
                crash_anywhere: true,
                ..Env::default()
            },
            Documented,
        ),
        (
            "rev7: S2 template input across visits",
            s::template_cross_visit(),
            Config::rev7(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev7: T2 code_review reads plan.draft",
            t2_feature,
            Config::rev7(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
            no(),
            SpuriousFlagged,
        ),
        (
            "rev7: T4 optional template input across visits",
            s::template_cross_visit_with(true),
            Config::rev7(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev7: T2 expansion after a nested loop",
            s::nested_expansion(false),
            Config::rev7(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Spurious,
        ),
        // ── Revision 6, for comparison ──
        (
            "rev6: S1 alternatives disagree",
            s::alternatives_disagree(),
            rev6(),
            vec![("round", 2), ("review", 2)],
            no(),
            Spurious,
        ),
        (
            "rev6: S1 (0.2e deepest)",
            s::alternatives_disagree(),
            Config {
                alternative_scopes: AlternativeScopes::Deepest,
                ..rev6()
            },
            vec![("round", 2), ("review", 2)],
            no(),
            Clean,
        ),
        (
            "rev6: S2 template input across visits",
            s::template_cross_visit(),
            rev6(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev6: S3 post can fail (seen in job)",
            s::alphabet_lifting(true),
            rev6(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        (
            "rev6: S3 post cannot fail (seen at root)",
            s::alphabet_lifting(false),
            rev6(),
            vec![("job", 3)],
            no(),
            Clean,
        ),
        (
            "rev6: S4 three-level exit, outer continues",
            s::three_level_exit(false),
            rev6(),
            vec![("outer", 2), ("mid", 2), ("inner", 2)],
            no(),
            Spurious,
        ),
        (
            "rev6: S5 feature, plan never revises",
            s::feature_loop(&small),
            rev6(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
            no(),
            SpuriousFlagged,
        ),
        (
            "rev6: T3 again on a nested once fact",
            s::alphabet_lifting_nested(),
            rev6(),
            vec![("outer", 2), ("job", 2)],
            no(),
            Clean,
        ),
        (
            "rev6: feature, refinements (0.2e)",
            s::feature_loop(&one_failer),
            Config {
                alternative_scopes: AlternativeScopes::Deepest,
                template_inputs: TemplateInputs::Frontier,
                exit_gate_lifted: true,
                ..rev6()
            },
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        // ── Revision 5, for comparison ──
        (
            "rev5: N2 crash + divergent claims",
            s::fail_fast_group(),
            rev5(),
            vec![],
            crash,
            Clean,
        ),
        (
            "rev5: R1 nested exit",
            s::nested_exit(),
            rev5(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Documented,
        ),
        (
            "rev5: R1 nested exit (every loop)",
            s::nested_exit(),
            Config {
                per_scope: PerScopeRule::EveryLoop,
                ..rev5()
            },
            vec![("outer", 2), ("inner", 2)],
            no(),
            Clean,
        ),
        (
            "rev5: R2 per-visit cohorts",
            s::per_visit_cohorts(),
            rev5(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev5: R2 (records inherit)",
            s::per_visit_cohorts(),
            Config {
                records_inherit: true,
                ..rev5()
            },
            vec![("review", 2)],
            no(),
            Clean,
        ),
        (
            "rev5: R3 per-visit member",
            s::per_visit_member(),
            rev5(),
            vec![("review", 2), ("q", 2)],
            no(),
            Documented,
        ),
        (
            "rev5: R3 (per-visit gated)",
            s::per_visit_member(),
            Config {
                per_visit_gated: true,
                ..rev5()
            },
            vec![("review", 2), ("q", 2)],
            no(),
            Exhibited,
        ),
        (
            "rev5: R4 again on inner exit gate",
            s::again_on_inner_exit_gate(),
            rev5(),
            vec![("outer", 2), ("inner", 2)],
            no(),
            Spurious,
        ),
        (
            "rev5: feature, refinements (rev5_refined)",
            s::feature_loop(&one_failer),
            Config::rev5_refined(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Clean,
        ),
        // ── Revision 4, for comparison ──
        (
            "rev4: N1 side-branch chain",
            s::side_branch_chain(),
            rev4(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev4: N2 crash (AfterStopOnly)",
            s::fail_fast_group(),
            rev4(),
            vec![],
            crash,
            Documented,
        ),
        (
            "rev4: N2 crash (Unconditional)",
            s::fail_fast_group(),
            Config {
                recovery: Recovery::Unconditional,
                ..rev4()
            },
            vec![],
            crash,
            Documented,
        ),
        (
            "rev4: N3 final join",
            s::final_join(),
            rev4(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev4: N5 overlapping pair, nested",
            s::overlapping_loops(),
            rev4(),
            vec![("la", 2), ("lb", 2)],
            no(),
            Documented,
        ),
        // ── Revision 3, for comparison ──
        (
            "rev3: F2 side branch",
            s::side_branch(),
            Config {
                admission_identity: AdmissionIdentity::Scope,
                ..rev5()
            },
            vec![("review", 3)],
            no(),
            Documented,
        ),
        (
            "rev3: F3 side-branch join",
            s::side_branch_join(),
            rev3(),
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev3: F3 join (rule 0, no check)",
            s::side_branch_join(),
            Config {
                single_attachment: SingleAttachment::Off,
                ..rev5()
            },
            vec![("review", 2)],
            no(),
            Documented,
        ),
        (
            "rev3: F5 nested back-edge",
            s::nested_back_edge(),
            Config {
                nested_lookup: NestedVisitLookup::Literal,
                ..rev5()
            },
            vec![("outer", 2), ("inner", 2)],
            no(),
            Documented,
        ),
        (
            "rev3: F6 merge precedence",
            s::fail_fast_group(),
            Config {
                member_final: MemberFinal::MergePrecedence,
                ..rev5()
            },
            vec![],
            no(),
            Documented,
        ),
        (
            "rev3: F7 back-edge from fold",
            s::back_edge_from_fold(),
            rev3(),
            vec![("review", 3)],
            no(),
            Documented,
        ),
        (
            "rev3: two outer rounds (F11 flag)",
            s::feature_loop(&one_failer),
            Config {
                timing_flag: TimingFlag::Syntactic,
                ..rev5()
            },
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
            no(),
            Documented,
        ),
    ];
    println!("| case | budgets | states | terminals | checker | exploration | varying | flagged-not-varying | walk≠cases |");
    println!("|---|---|---|---|---|---|---|---|---|");
    let mut bad = vec![];
    for (name, r, cfg, b, env, expect) in cases {
        let (acc, p) = row(name, &r, cfg, &b, env);
        let ok = match expect {
            Clean => acc && p.all_hold() && p.flagged_not_varying.is_empty(),
            Exhibited => !acc && exhibits(&p),
            Structural => !acc,
            Spurious => !acc && !exhibits(&p),
            SpuriousFlagged => {
                !acc && p.all_hold()
                    && p.unflagged_varying.is_empty()
                    && p.flagged_not_varying.is_empty()
            }
            Documented => true,
        };
        if !ok {
            bad.push(name);
        }
        // Soundness under revision 8: an accepted row explores clean, unless
        // it is a documented defect.
        if acc && expect != Documented && !p.all_hold() {
            bad.push(name);
        }
    }
    assert!(bad.is_empty(), "survey expectations failed: {bad:?}");
}
