use giwri_grammar::{CohortOutcome, ConsumerGroup, Name};
use giwri_ritual::{MemberResult, analyze_cohort_outcomes};
use std::collections::{BTreeMap, BTreeSet};

fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}
fn alphabet(results: &[&str]) -> BTreeSet<MemberResult> {
    results
        .iter()
        .map(|labels| labels.split('+').map(n).collect())
        .collect()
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
    let results = alphabet(&["pass", "fail"]);
    let pair = outcomes(&[
        ("all", "{all='pass'}"),
        ("some", "{fewer-than='100%',of='pass'}"),
    ]);
    let report = analyze_cohort_outcomes(&pair, 0..=3, &results, None);
    assert!(report.overlaps.is_empty());
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(report.vacuous_at_zero, BTreeSet::from([n("all")]));
    let overlap = outcomes(&[
        ("all", "{all='pass'}"),
        ("zero", "{at-least=0,of='fail'}"),
        ("empty", "'empty'"),
    ]);
    let report = analyze_cohort_outcomes(&overlap, 0..=2, &results, None);
    assert!(!report.overlaps.iter().any(|overlap| overlap.members == 0));
    assert!(report.overlaps.iter().any(|overlap| overlap.members == 1));
}

#[test]
fn reports_gaps_uncounted_and_accounts_for_fail_fast() {
    let group_text = "members=['one','two']\nfail-fast={stop-on=['fail']}\noutcomes.pass={all='pass'}\noutcomes.stopped='stopped'";
    let value: toml::Value = toml::from_str(group_text).unwrap();
    let group = ConsumerGroup::from_authored(&value, "group").unwrap();
    let results = alphabet(&["pass", "fail", "crash"]);
    let report =
        analyze_cohort_outcomes(&group.outcomes, 2..=2, &results, group.fail_fast.as_ref());
    assert!(report.overlaps.is_empty());
    assert_ne!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(report.uncounted, alphabet(&["crash"]));
    assert!(
        report
            .gaps
            .iter()
            .all(|gap| !gap.results.contains_key(&BTreeSet::from([n("fail")])))
    );
}

#[test]
fn exact_percentages_and_result_classes_match_exhaustive_vectors() {
    let results = alphabet(&["pass", "fail", "crash"]);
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
        let report = analyze_cohort_outcomes(&rules, 0..=3, &results, None);
        for size in 0_u32..=3 {
            let mut any_overlap = false;
            let mut any_gap = false;
            for mut vector in 0..3_usize.pow(size) {
                let mut vector_results = Vec::new();
                for _ in 0..size {
                    vector_results.push(values[vector % 3]);
                    vector /= 3;
                }
                let hits = rules
                    .values()
                    .filter(|rule| rule.matches(&vector_results, false))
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

#[test]
fn a_member_with_several_matching_labels_is_counted_once() {
    let results = alphabet(&["security+performance", "security", "none"]);
    // Two of the named labels on one member still make one vote, so a single
    // member cannot satisfy a threshold of two.
    let rules = outcomes(&[
        ("enough", "{at-least=2,of=['security','performance']}"),
        ("short", "{fewer-than=2,of=['security','performance']}"),
    ]);
    let report = analyze_cohort_outcomes(&rules, 0..=3, &results, None);
    assert!(report.overlaps.is_empty());
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    // Labels that can hold together make otherwise separate forms overlap.
    let rules = outcomes(&[
        ("secure", "{all='security'}"),
        ("fast", "{all='performance'}"),
    ]);
    let report = analyze_cohort_outcomes(&rules, 1..=1, &results, None);
    assert_eq!(report.overlaps.len(), 1);
}

#[test]
fn overlaps_match_exhaustive_enumeration_under_every_stop_rule() {
    let forms = [
        "{at-least=1,of=['a','b']}",
        "{at-least='67%',of='a'}",
        "{fewer-than=2,of='b'}",
        "{fewer-than='50%',of=['b','c']}",
        "{all='c'}",
        "{any='a'}",
        "{at-least=1,of='absent'}",
        "'stopped'",
    ];
    let results = alphabet(&["a", "b", "c", "a+b"]);
    let values: Vec<_> = results.iter().collect();
    let group = |tolerate: &str| {
        let text = format!(
            "members=['one','two']\nfail-fast={{stop-on=['b'],tolerate={tolerate}}}\noutcomes.s='stopped'"
        );
        let value: toml::Value = toml::from_str(&text).unwrap();
        ConsumerGroup::from_authored(&value, "group")
            .unwrap()
            .fail_fast
    };
    for fail_fast in [None, group("0"), group("1"), group("'34%'")] {
        for (i, first) in forms.iter().enumerate() {
            for second in &forms[i + 1..] {
                let rules = outcomes(&[("first", first), ("second", second)]);
                let report = analyze_cohort_outcomes(&rules, 0..=3, &results, fail_fast.as_ref());
                for size in 0_u32..=3 {
                    let expected = (0..4_usize.pow(size)).any(|mut vector| {
                        let mut members = Vec::new();
                        for _ in 0..size {
                            members.push(values[vector % 4]);
                            vector /= 4;
                        }
                        let stopped = fail_fast.as_ref().is_some_and(|rule| {
                            let count = members
                                .iter()
                                .filter(|labels| labels.contains(&n("b")))
                                .count();
                            rule.tolerate
                                .as_ref()
                                .unwrap()
                                .effective()
                                .exceeded(u64::try_from(count).unwrap(), u64::from(size))
                        });
                        let holds = |name: &str| {
                            let counted: Vec<&str> = members
                                .iter()
                                .map(|labels| match &rules[&n(name)] {
                                    CohortOutcome::AtLeast { of, .. }
                                    | CohortOutcome::FewerThan { of, .. } => {
                                        of.intersection(labels).next().map_or("-", |l| l.as_str())
                                    }
                                    CohortOutcome::All(label) | CohortOutcome::Any(label) => {
                                        if labels.contains(label) {
                                            label.as_str()
                                        } else {
                                            "-"
                                        }
                                    }
                                    CohortOutcome::Empty | CohortOutcome::Stopped => "-",
                                })
                                .collect();
                            rules[&n(name)].matches(&counted, stopped)
                        };
                        !stopped && holds("first") && holds("second")
                    });
                    assert_eq!(
                        report.overlaps.iter().any(|o| o.members == u64::from(size)),
                        expected,
                        "{first} {second} {size}"
                    );
                }
            }
        }
    }
}

#[test]
fn coverage_reports_stop_at_their_budget() {
    let results = alphabet(&["a", "b", "c", "d", "e", "f"]);
    let rules = outcomes(&[
        ("a", "{at-least=90,of='a'}"),
        ("b", "{at-least=90,of='b'}"),
        ("c", "{at-least=90,of='c'}"),
        ("d", "{at-least=90,of='d'}"),
        ("e", "{at-least=90,of='e'}"),
    ]);
    let report = analyze_cohort_outcomes(&rules, 89..=89, &results, None);
    assert!(report.overlaps.is_empty());
    assert!(report.gaps_truncated);
    let report = analyze_cohort_outcomes(&rules, 0..=89, &results, None);
    assert!(report.gaps_truncated);
    // With no member result at all, only the empty membership exists.
    let report = analyze_cohort_outcomes(&rules, 0..=1, &BTreeSet::new(), None);
    assert_eq!(report.gaps.len(), 1);
}
