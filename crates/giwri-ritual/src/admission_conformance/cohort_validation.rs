use giwri_grammar::{CohortOutcome, ConsumerGroup, Name};
use giwri_ritual::analyze_cohort_outcomes;
use std::collections::{BTreeMap, BTreeSet};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn outcomes(defs: &[(&str, &str)]) -> BTreeMap<Name, CohortOutcome> {
    defs.iter()
        .map(|(name, text)| {
            let value: toml::Value = toml::from_str(&format!("outcome = {text}")).unwrap();
            (
                n(name),
                CohortOutcome::from_authored(&value["outcome"], name).unwrap(),
            )
        })
        .collect()
}

#[test]
fn checks_every_feasible_size_and_empty_precedence() {
    let alphabet = BTreeSet::from([n("pass"), n("fail")]);
    let pair = outcomes(&[
        ("all", "{all='pass'}"),
        ("some", "{fewer-than='100%',of='pass'}"),
    ]);
    let report = analyze_cohort_outcomes(&pair, 0..=3, &alphabet, None);
    assert!(report.overlaps.is_empty());
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(report.vacuous_at_zero, BTreeSet::from([n("all")]));
    let overlap = outcomes(&[
        ("all", "{all='pass'}"),
        ("zero", "{at-least=0,of='fail'}"),
        ("empty", "'empty'"),
    ]);
    let report = analyze_cohort_outcomes(&overlap, 0..=2, &alphabet, None);
    assert!(!report.overlaps.iter().any(|overlap| overlap.members == 0));
    assert!(report.overlaps.iter().any(|overlap| overlap.members == 1));
}

#[test]
fn reports_gaps_uncounted_and_accounts_for_fail_fast() {
    let group_text = "members=['one','two']\nfail-fast={stop-on=['fail']}\noutcomes.pass={all='pass'}\noutcomes.stopped='stopped'";
    let value: toml::Value = toml::from_str(group_text).unwrap();
    let group = ConsumerGroup::from_authored(&value, "group").unwrap();
    let alphabet = BTreeSet::from([n("pass"), n("fail"), n("crash")]);
    let report =
        analyze_cohort_outcomes(&group.outcomes, 2..=2, &alphabet, group.fail_fast.as_ref());
    assert!(report.overlaps.is_empty());
    assert_ne!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(report.uncounted, BTreeSet::from([n("crash")]));
    assert!(
        report
            .gaps
            .iter()
            .all(|gap| !gap.results.contains_key(&n("fail")))
    );
}

#[test]
fn exact_percentages_and_result_classes_match_exhaustive_vectors() {
    let alphabet = BTreeSet::from([n("pass"), n("fail"), n("crash")]);
    let cases = [
        outcomes(&[
            ("yes", "{at-least='66.666666666666666666%',of='pass'}"),
            ("no", "{fewer-than='66.666666666666666666%',of='pass'}"),
        ]),
        outcomes(&[
            ("a", "{at-least=1,of=['pass','fail']}"),
            ("b", "{at-least=1,of=['pass','crash']}"),
        ]),
        outcomes(&[("all", "{all='pass'}"), ("any", "{any='fail'}")]),
    ];
    let values = ["pass", "fail", "crash"];
    for rules in cases {
        let report = analyze_cohort_outcomes(&rules, 0..=3, &alphabet, None);
        for size in 0_u32..=3 {
            let mut any_overlap = false;
            let mut any_gap = false;
            for mut vector in 0..3_usize.pow(size) {
                let mut results = Vec::new();
                for _ in 0..size {
                    results.push(values[vector % 3]);
                    vector /= 3;
                }
                let hits = rules
                    .values()
                    .filter(|rule| rule.matches(&results, false))
                    .count();
                any_overlap |= hits > 1;
                any_gap |= hits == 0;
            }
            assert_eq!(
                report.overlaps.iter().any(|o| o.members == u64::from(size)),
                any_overlap
            );
            assert_eq!(
                report.gaps.iter().any(|g| g.members == u64::from(size)),
                any_gap
            );
        }
    }
}
