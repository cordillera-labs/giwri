//! DNF, frontier/decision-point, and loop-forest unit tests (spike phase 1.2).

mod common;

use std::collections::BTreeSet;

use admission_model::config::Config;
use admission_model::model::{dnf, Model};
use admission_model::ritual::{all, any, outcome, Atom};
use admission_model::specimens::{feature_loop, review_loop, FeatureOpts};

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn dnf_distributes_all_over_any() {
    let p = all(vec![
        any(vec![outcome("a", "x"), outcome("b", "y")]),
        outcome("c", "z"),
    ]);
    let d = dnf(&p);
    assert_eq!(d.len(), 2);
    assert_eq!(
        d[0],
        vec![
            Atom::Outcome("a".into(), "x".into()),
            Atom::Outcome("c".into(), "z".into())
        ]
    );
    assert_eq!(
        d[1],
        vec![
            Atom::Outcome("b".into(), "y".into()),
            Atom::Outcome("c".into(), "z".into())
        ]
    );
    assert_eq!(
        dnf(&any(vec![any(vec![outcome("a", "x")]), outcome("b", "y")])).len(),
        2
    );
}

fn fr(m: &Model, node: &str, again: bool, i: usize) -> (BTreeSet<String>, BTreeSet<String>) {
    let n = m.id(node);
    let alt = if again {
        &m.again_alts[n][i]
    } else {
        &m.alts[n][i]
    };
    (
        m.names(&alt.frontier).into_iter().collect(),
        m.names(&alt.dp).into_iter().collect(),
    )
}

#[test]
fn review_loop_frontiers_match_plan_table() {
    let m = Model::compile(&review_loop(false), &Config::default());
    assert!(m.refusals.is_empty(), "{:?}", m.refusals);
    // §5.3 table: review visit n+1 / decide: revise → frontier fold, decision point decide.
    assert_eq!(
        fr(&m, "review", true, 0),
        (set(&["fold"]), set(&["decide"]))
    );
    // visit 1: prepare.plan through `initial`.
    assert_eq!(fr(&m, "review", false, 0).0, set(&["prepare"]));
    assert_eq!(fr(&m, "decide", false, 0).0, set(&["summarize", "check"]));
    assert_eq!(fr(&m, "report", false, 1).0, set(&["exhausted:review"]));
}

#[test]
fn feature_loop_frontiers_match_plan_table() {
    let m = Model::compile(&feature_loop(&FeatureOpts::default()), &Config::default());
    assert!(m.refusals.is_empty(), "{:?}", m.refusals);
    assert_eq!(
        fr(&m, "implement", true, 0),
        (set(&["test_shards"]), set(&["test_shards"]))
    );
    assert_eq!(
        fr(&m, "implement", true, 1),
        (set(&["code_review_results"]), set(&["code_review_results"]))
    );
    assert_eq!(
        fr(&m, "escalate", false, 0).0,
        set(&["exhausted:implement"])
    );
    assert_eq!(fr(&m, "review", false, 0).0, set(&["code_review_results"]));
    assert_eq!(fr(&m, "split", false, 0).0, set(&["test_shards"]));
    assert_eq!(fr(&m, "implement", false, 0).0, set(&["plan_check"]));
    assert_eq!(fr(&m, "implement", false, 1).0, set(&["exhausted:plan"]));
    assert_eq!(fr(&m, "plan", false, 0).0, set(&["prep"]));
}

#[test]
fn feature_loop_forest() {
    let m = Model::compile(&feature_loop(&FeatureOpts::default()), &Config::default());
    assert_eq!(m.member_names("plan"), set(&["plan", "plan_check"]));
    let imp = m.member_names("implement");
    for n in [
        "implement",
        "unit_tests",
        "integration_tests",
        "e2e_tests",
        "test_shards",
        "split",
        "code_reviews",
        "code_review",
        "code_review_results",
    ] {
        assert!(imp.contains(n), "{n} ∈ implement loop: {imp:?}");
    }
    assert!(!imp.contains("review"));
    let prep = m.member_names("prep");
    assert!(prep.contains("review") && prep.contains("plan") && prep.contains("implement"));
    assert!(!prep.contains("deliver") && !prep.contains("escalate"));
    assert_eq!(
        m.ctx_name("deliver"),
        None,
        "deliver is not on a path to prep's back-edge dependencies"
    );
    assert_eq!(m.ctx_name("escalate"), None);
    assert_eq!(m.ctx_name("review"), Some("prep".into()));
    assert_eq!(m.ctx_name("split"), Some("implement".into()));
    let pl = m.loop_of("plan");
    let il = m.loop_of("implement");
    assert_eq!(m.loops[pl].parent, Some(m.loop_of("prep")));
    assert_eq!(m.loops[il].parent, Some(m.loop_of("prep")));
}

#[test]
fn back_edge_inputs_identified() {
    let m = Model::compile(&feature_loop(&FeatureOpts::default()), &Config::default());
    let plan = &m.nodes[m.id("plan")];
    let be: Vec<bool> = plan.inputs.iter().map(|i| i.back_edge).collect();
    assert_eq!(
        be,
        vec![false, true, false],
        "plan_check.notes is plan's back-edge input"
    );
    let imp = &m.nodes[m.id("implement")];
    assert_eq!(imp.inputs.iter().filter(|i| i.back_edge).count(), 5);
}

#[test]
fn continuation_only_fold() {
    let m = Model::compile(&review_loop(false), &Config::default());
    assert!(m.co[m.id("fold")] && m.co_skip[m.id("fold")]);
    assert!(!m.co[m.id("decide")] && !m.co[m.id("summarize")]);
}
