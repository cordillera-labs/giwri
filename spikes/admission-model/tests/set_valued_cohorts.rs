//! Set-valued cohort outcomes (`agent-plans/2026-11-26-set-valued-cohort-outcomes.md`):
//! a settled cohort reports every declared outcome that holds, overlap is
//! accepted, and no outcome holding resolves with the empty set.
mod common;

use std::collections::BTreeSet;

use admission_model::checker::check;
use admission_model::cohort::{
    any_of, at_least, evaluate, fewer_than, CohortForm, Eval, Threshold,
};
use admission_model::config::Config;
use admission_model::explore::Exploration;
use admission_model::ritual::{all, exhausted, fail_fast, outcome, Ritual};
use common::{assert_holds, model, run};

fn set(v: &[&str]) -> Eval {
    v.iter().map(|x| (*x).to_string()).collect()
}

fn votes() -> Vec<(String, CohortForm)> {
    vec![
        ("accept".into(), at_least("75%", &["yes"])),
        ("reject".into(), fewer_than("75%", &["yes"])),
        (
            "broken".into(),
            at_least("1", &["execution_failed", "contract_failed"]),
        ),
    ]
}

fn scalars(spec: &[(&str, usize)]) -> Vec<String> {
    spec.iter()
        .flat_map(|(r, k)| std::iter::repeat_n((*r).to_string(), *k))
        .collect()
}

/// Every row of the amendment's §3.3 worked example.
#[test]
fn the_votes_gather_reports_every_outcome_that_holds() {
    let rows: [(&[(&str, usize)], &[&str]); 4] = [
        (&[("yes", 4)], &["accept"]),
        (&[("yes", 3), ("no", 1)], &["accept"]),
        (
            &[("yes", 2), ("no", 1), ("execution_failed", 1)],
            &["broken", "reject"],
        ),
        (
            &[("yes", 3), ("execution_failed", 1)],
            &["accept", "broken"],
        ),
    ];
    for (members, want) in rows {
        assert_eq!(
            evaluate(&votes(), &scalars(members), false),
            set(want),
            "{members:?}"
        );
    }
    let mut with_vacuous = votes();
    with_vacuous.push(("none".into(), CohortForm::Vacuous));
    assert_eq!(
        evaluate(&with_vacuous, &[], false),
        set(&["none", "reject"])
    );
    assert_eq!(evaluate(&votes(), &[], false), set(&["reject"]));
}

/// The cohort result of every terminal, as `+`-joined outcome names.
fn cohort_results(e: &Exploration, cohort: &str) -> BTreeSet<String> {
    let suffix = format!(":cohort:{cohort}");
    e.terminals
        .iter()
        .flat_map(|t| {
            t.facts
                .keys()
                .filter(|f| e.describe(**f).ends_with(&suffix))
                .map(|f| e.result(t, *f))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn has_fact(e: &Exploration, t: &admission_model::engine::St, name: &str) -> bool {
    let suffix = format!(":{name}");
    t.facts.keys().any(|f| e.describe(*f).ends_with(&suffix))
}

fn suites(stopped: bool) -> Ritual {
    let mut r = Ritual::new(if stopped {
        "set-stopped"
    } else {
        "set-stop-undeclared"
    });
    for s in ["s1", "s2"] {
        r.summon(s)
            .input("project.capture")
            .out("pass", &[])
            .out("fail", &[]);
    }
    let mut outcomes = vec![("passed", admission_model::cohort::all("pass"))];
    if stopped {
        outcomes.push(("halted", CohortForm::Stopped));
        r.summon("recover")
            .when(outcome("suites", "halted"))
            .ok(&[]);
    }
    r.group(
        "suites",
        &["s1", "s2"],
        fail_fast(&["fail"], Threshold::Count(0)),
        outcomes,
    );
    r.summon("ship").when(outcome("suites", "passed")).ok(&[]);
    r
}

/// After a stop only `"stopped"` holds; with it undeclared the group
/// resolves with the empty set and every consumer of a label is excluded.
#[test]
fn a_fail_fast_stop_yields_stopped_or_the_empty_set() {
    for stopped in [true, false] {
        let m = model(&suites(stopped), Config::default());
        let (c, e, p) = run(&m, &[]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
        let want = if stopped { "halted" } else { "{}" };
        assert_eq!(
            cohort_results(&e, "suites"),
            BTreeSet::from(["passed".to_string(), want.to_string()])
        );
        for t in &e.terminals {
            let halted = !t
                .facts
                .keys()
                .filter(|f| e.describe(**f).ends_with(":cohort:suites"))
                .any(|f| e.result(t, *f) == "passed");
            assert_eq!(has_fact(&e, t, "ship"), !halted);
            assert_eq!(has_fact(&e, t, "recover"), stopped && halted);
        }
    }
}

fn ballot(vacuous: bool) -> Ritual {
    let mut r = Ritual::new(if vacuous {
        "set-vacuous"
    } else {
        "set-no-vacuous"
    });
    r.summon("split").input("project.capture").ok(&["items"]);
    r.site("fan", "voter", "split.items", &[0, 2]);
    r.summon("voter")
        .input("expansion.item")
        .out("yes", &[])
        .out("no", &[])
        .crash();
    let mut outcomes: Vec<(&str, CohortForm)> = votes()
        .into_iter()
        .map(|(name, form)| {
            (
                match name.as_str() {
                    "accept" => "accept",
                    "reject" => "reject",
                    _ => "broken",
                },
                form,
            )
        })
        .collect();
    if vacuous {
        outcomes.push(("none", CohortForm::Vacuous));
    }
    r.gather("tally", "fan", outcomes);
    r.summon("merge").when(outcome("tally", "accept")).ok(&[]);
    r.summon("repair").when(outcome("tally", "broken")).ok(&[]);
    r
}

/// Overlapping outcomes are accepted; n = 0 takes the rejection path and
/// `"vacuous"` co-holds with it; a consumer of a label the set lacks is proven
/// excluded rather than left waiting.
#[test]
fn overlapping_gather_outcomes_and_vacuous_membership() {
    for vacuous in [true, false] {
        let m = model(&ballot(vacuous), Config::default());
        let (c, e, p) = run(&m, &[]);
        assert!(c.accepted(), "{:?}", c.refusals);
        assert_holds(&p);
        let results = cohort_results(&e, "tally");
        let zero = if vacuous { "reject+none" } else { "reject" };
        assert!(results.contains(zero), "{results:?}");
        assert!(
            results.contains("accept+broken") || results.contains("reject+broken"),
            "{results:?}"
        );
        let mut failed = false;
        for t in &e.terminals {
            // A site without a membership has no tally, and none of its labels.
            let tally = t
                .facts
                .keys()
                .find(|f| e.describe(**f).ends_with(":cohort:tally"));
            failed |= tally.is_none();
            let result = tally.map_or_else(String::new, |f| e.result(t, *f));
            let labels: BTreeSet<&str> = result.split('+').collect();
            assert_eq!(
                has_fact(&e, t, "repair"),
                labels.contains("broken"),
                "{result}"
            );
            assert_eq!(
                has_fact(&e, t, "merge"),
                labels.contains("accept"),
                "{result}"
            );
        }
        assert!(failed, "one run has no membership");
    }
}

/// A crash outcome to retry on: `again` keys on `broken`, and the exits on
/// its exact complement `sound`, so exit and continuation stay exclusive.
fn retried_fan_out() -> Ritual {
    let mut r = Ritual::new("set-retry-on-broken");
    r.summon("plan")
        .max(2)
        .again(outcome("tally", "broken"))
        .input("project.capture")
        .ok(&["items"]);
    r.site("fan", "voter", "plan.items", &[1]);
    r.summon("voter")
        .input("expansion.item")
        .out("yes", &[])
        .crash();
    r.gather(
        "tally",
        "fan",
        vec![
            ("accept", at_least("75%", &["yes"])),
            ("broken", any_of("execution_failed")),
            ("sound", fewer_than("1", &["execution_failed"])),
        ],
    );
    r.summon("ship")
        .when(all(vec![
            outcome("tally", "sound"),
            outcome("tally", "accept"),
        ]))
        .ok(&[]);
    r.summon("escalate").when(exhausted("plan")).ok(&[]);
    r
}

#[test]
fn a_loop_retries_the_fan_out_on_its_crash_outcome() {
    let m = model(&retried_fan_out(), Config::default());
    let verdict = check(&m);
    assert!(verdict.accepted(), "{:?}", verdict.refusals);
    let (_, e, p) = run(&m, &[("plan", 2)]);
    assert_holds(&p);
    assert!(
        e.terminals.iter().any(|t| {
            t.facts
                .keys()
                .filter(|f| e.describe(**f).ends_with(":cohort:tally"))
                .count()
                == 2
                && has_fact(&e, t, "ship")
        }),
        "a crashed first visit is retried and the second ships"
    );
    assert!(e.terminals.iter().any(|t| has_fact(&e, t, "escalate")));
}

/// Decisions 6 and 7 and the cancelled/unproducible criteria are refused.
#[test]
fn trivial_thresholds_reserved_names_and_bad_criteria_are_refused() {
    let refused = |r: &Ritual, code: &str| {
        let c = check(&model(r, Config::default()));
        assert!(c.has(code), "{}: {:?}", r.name, c.refusals);
    };
    let mut r = ballot(false);
    r.gathers[0]
        .outcomes
        .push(("always".into(), at_least("0%", &["yes"])));
    refused(&r, "TrivialCohortThreshold");
    let mut r = ballot(false);
    r.gathers[0].outcomes.push(("skipped".into(), any_of("no")));
    refused(&r, "OutcomeNamedLikeDisposition");
    let mut r = ballot(false);
    r.get("voter").out("cancelled", &[]);
    refused(&r, "OutcomeNamedLikeDisposition");
    let mut r = ballot(false);
    r.gathers[0]
        .outcomes
        .push(("gone".into(), any_of("cancelled")));
    refused(&r, "CancelledInCohortCriterion");
    let mut r = Ritual::new("set-unproducible");
    for s in ["s1", "s2"] {
        r.summon(s).input("project.capture").ok(&[]);
    }
    r.group(
        "g",
        &["s1", "s2"],
        None,
        vec![("passed", admission_model::cohort::all("pass"))],
    );
    refused(&r, "UnproducibleCohortLabel");
}
