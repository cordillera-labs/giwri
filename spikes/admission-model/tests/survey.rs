//! Property 7 survey: checker verdict vs exhaustive exploration for every case,
//! property 3 exactness (flagged vs actually varying), and state-space sizes.
//! Prints a table (run with `--nocapture`); asserts soundness on the accepted
//! cases that are not documented findings.

mod common;

use admission_model::config::Config;
use admission_model::explore::Props;
use admission_model::ritual::Ritual;
use admission_model::specimens as s;
use common::{model, run};

type Case = (&'static str, Ritual, Config, Vec<(&'static str, u32)>);

fn row(name: &str, r: &Ritual, cfg: Config, budgets: &[(&str, u32)]) -> (bool, Props) {
    let m = model(r, cfg);
    let (c, e, p) = run(&m, budgets);
    let codes: Vec<&str> = c.refusals.iter().map(|x| x.code).collect();
    let mut viol: Vec<String> = vec![];
    for (k, set) in [
        ("at-most-once", &p.at_most_once),
        ("admitted-nondet", &p.admitted_nondeterminism),
        ("stale", &p.stale),
        ("ceiling", &p.ceiling),
        ("undecided", &p.undecided),
        ("other", &p.other),
    ] {
        if !set.is_empty() {
            viol.push(format!("{k}×{}", set.len()));
        }
    }
    if !p.unflagged_varying.is_empty() {
        viol.push(format!("unflagged-varying {:?}", p.unflagged_varying));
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
    println!(
        "| {name} | {budgets:?} | {} | {} | {} | {} | {} | flagged-not-varying {:?} | {:?} |",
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
        c.sizes
    );
    (c.accepted(), p)
}

#[test]
fn survey() {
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
    let clean_cases: Vec<Case> = vec![
        ("repair", s::repair(), d(), vec![]),
        (
            "review-loop",
            s::review_loop(true),
            d(),
            vec![("review", 3)],
        ),
        (
            "feature (expansion, all suites fail)",
            s::feature_loop(&all_fail),
            d(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
        ),
        (
            "feature (two outer rounds)",
            s::feature_loop(&s::FeatureOpts {
                populations: vec![0, 1],
                suite_fail: [true, false, false],
                ..fo()
            }),
            d(),
            vec![("prep", 2), ("plan", 2), ("implement", 2)],
        ),
        (
            "feature (static group)",
            s::feature_loop(&s::FeatureOpts {
                expansion: false,
                ..all_fail.clone()
            }),
            d(),
            vec![("prep", 1), ("plan", 2), ("implement", 2)],
        ),
        (
            "feature (crashes, pop≤3)",
            s::feature_loop(&crashy),
            d(),
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
        ),
        (
            "feature (budgets 3)",
            s::feature_loop(&s::FeatureOpts {
                populations: vec![0, 1],
                suite_fail: [true, false, false],
                ..fo()
            }),
            d(),
            vec![("prep", 1), ("plan", 3), ("implement", 3)],
        ),
        ("reviewers", s::reviewers_quorum(), d(), vec![]),
        ("shards pop≤4", s::shards(&[0, 1, 2, 3, 4]), d(), vec![]),
        ("votes pop≤4", s::votes(&[0, 1, 2, 3, 4]), d(), vec![]),
        ("fail-fast group", s::fail_fast_group(), d(), vec![]),
        (
            "lead-in chain",
            s::lead_in_chain(),
            d(),
            vec![("review", 3)],
        ),
        (
            "two-branch lead-in",
            s::two_branch_lead_in(),
            d(),
            vec![("review", 3)],
        ),
        (
            "stateless retry",
            s::stateless_retry(false, false),
            d(),
            vec![("job", 3)],
        ),
        (
            "retry + reuse + iteration",
            s::stateless_retry(true, true),
            d(),
            vec![("job", 3)],
        ),
    ];
    println!("| case | budgets | states | terminals | checker | exploration | varying | exactness | abstract sizes |");
    println!("|---|---|---|---|---|---|---|---|---|");
    for (name, r, cfg, b) in clean_cases {
        let (acc, p) = row(name, &r, cfg, &b);
        assert!(acc, "{name} must be accepted");
        assert!(p.all_hold(), "{name}: {p:#?}");
    }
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
    let finding_cases: Vec<Case> = vec![
        ("F2 side branch", s::side_branch(), d(), vec![("review", 3)]),
        (
            "F3 side-branch join",
            s::side_branch_join(),
            d(),
            vec![("review", 2)],
        ),
        (
            "F3 join (anchor inputs)",
            s::side_branch_join(),
            Config {
                frontier_inputs_use_anchor: true,
                ..d()
            },
            vec![("review", 2)],
        ),
        (
            "F5 nested back-edge",
            s::nested_back_edge(),
            d(),
            vec![("outer", 2), ("inner", 2)],
        ),
        (
            "F6 late member results",
            s::fail_fast_group(),
            Config {
                late_member_results: true,
                ..d()
            },
            vec![],
        ),
        (
            "F7 back-edge from fold",
            s::back_edge_from_fold(),
            d(),
            vec![("review", 3)],
        ),
        (
            "F1 nested review (closed)",
            s::nested_review_loop(),
            Config {
                membership_closed: true,
                ..d()
            },
            vec![("round", 2), ("review", 2)],
        ),
        ("any over parallel", s::any_over_parallel(), d(), vec![]),
        (
            "optional from running member",
            s::optional_from_running_member(),
            d(),
            vec![("review", 2)],
        ),
        (
            "optional from side branch",
            s::optional_from_side_branch(),
            d(),
            vec![("review", 2)],
        ),
        (
            "non-optional back-edge",
            s::non_optional_back_edge(),
            d(),
            vec![("review", 2)],
        ),
        (
            "split without when (closed)",
            split_small,
            Config {
                membership_closed: true,
                ..d()
            },
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
        ),
        (
            "review on implement.work (closed)",
            review_small,
            Config {
                membership_closed: true,
                ..d()
            },
            vec![("prep", 1), ("plan", 1), ("implement", 2)],
        ),
        (
            "Mo3 retry exact reuse",
            s::stateless_retry(true, false),
            d(),
            vec![("job", 3)],
        ),
    ];
    for (name, r, cfg, b) in finding_cases {
        row(name, &r, cfg, &b);
    }
}
