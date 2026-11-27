use giwri_grammar::{CohortOutcome, ConsumerGroup, FailFast, Name};
use giwri_ritual::{MAX_RESULT_CLASSES, MemberResult, analyze_cohort_outcomes};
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
fn sets(sets: &[&[&str]]) -> BTreeSet<BTreeSet<Name>> {
    sets.iter()
        .map(|set| set.iter().map(|name| n(name)).collect())
        .collect()
}

/// Every outcome set any vector of `size` members over `values` settles
/// with, evaluated form by form through the grammar's own `matches`.
fn enumerated(
    rules: &BTreeMap<Name, CohortOutcome>,
    values: &[&MemberResult],
    sizes: std::ops::RangeInclusive<u32>,
    fail_fast: Option<&FailFast>,
) -> BTreeSet<BTreeSet<Name>> {
    let mut found = BTreeSet::new();
    for size in sizes {
        for mut vector in 0..values.len().pow(size) {
            let mut members: Vec<Vec<&str>> = Vec::new();
            for _ in 0..size {
                members.push(
                    values[vector % values.len()]
                        .iter()
                        .map(Name::as_str)
                        .collect(),
                );
                vector /= values.len();
            }
            let stopped = fail_fast.is_some_and(|rule| {
                let count = members
                    .iter()
                    .filter(|names| {
                        rule.stop_on
                            .iter()
                            .any(|atom| names.contains(&atom.spelling()))
                    })
                    .count();
                rule.tolerate
                    .as_ref()
                    .unwrap()
                    .effective()
                    .exceeded(u64::try_from(count).unwrap(), u64::from(size))
            });
            let slices: Vec<&[&str]> = members.iter().map(Vec::as_slice).collect();
            found.insert(
                rules
                    .iter()
                    .filter(|(_, rule)| rule.matches(&slices, stopped))
                    .map(|(name, _)| name.clone())
                    .collect(),
            );
        }
    }
    found
}

#[test]
fn checks_every_feasible_size_and_takes_the_rejection_path_at_zero() {
    let results = alphabet(&["pass", "fail"]);
    let pair = outcomes(&[
        ("all", "{all='pass'}"),
        ("some", "{fewer-than='100%',of='pass'}"),
    ]);
    let report = analyze_cohort_outcomes(&pair, 0..=3, &results, None);
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert!(report.exhaustive);
    assert_eq!(report.outcome_sets, sets(&[&["all"], &["some"]]));
    let overlap = outcomes(&[
        ("all", "{all='pass'}"),
        ("one", "{at-least=1,of='fail'}"),
        ("none", "'vacuous'"),
    ]);
    let report = analyze_cohort_outcomes(&overlap, 0..=2, &results, None);
    assert_eq!(
        report.outcome_sets,
        sets(&[&["none"], &["all"], &["one"]]),
        "vacuous holds alone at n = 0, where a share of no members is false"
    );
    let overlap = outcomes(&[("all", "{all='pass'}"), ("any", "{any='pass'}")]);
    let report = analyze_cohort_outcomes(&overlap, 0..=2, &results, None);
    assert!(
        report
            .outcome_sets
            .contains(&BTreeSet::from([n("all"), n("any")])),
        "overlapping outcomes are accepted and both reported"
    );
    assert!(report.outcome_sets.contains(&BTreeSet::new()));
}

#[test]
fn reports_gaps_and_uncounted_results_only_while_a_gap_exists() {
    let group_text = "members=['one','two']\nfail-fast={stop-on=['fail']}\noutcomes.pass={all='pass'}\noutcomes.stopped='stopped'";
    let value: toml::Value = toml::from_str(group_text).unwrap();
    let group = ConsumerGroup::from_authored(&value, "group").unwrap();
    let results = alphabet(&["pass", "fail", "crash"]);
    let report =
        analyze_cohort_outcomes(&group.outcomes, 2..=2, &results, group.fail_fast.as_ref());
    assert_ne!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(report.uncounted, alphabet(&["crash"]));
    assert!(
        report
            .gaps
            .iter()
            .all(|gap| !gap.results.contains_key(&BTreeSet::from([n("fail")])))
    );
    assert_eq!(report.outcome_sets, sets(&[&[], &["pass"], &["stopped"]]));
    // Complementary outcomes leave no gap, so an uncounted result is not
    // reported: it only ever counts as a non-match.
    let complement = outcomes(&[
        ("enough", "{at-least=1,of='pass'}"),
        ("short", "{fewer-than=1,of='pass'}"),
    ]);
    let report = analyze_cohort_outcomes(&complement, 2..=2, &results, None);
    assert!(report.exhaustive);
    assert!(report.uncounted.is_empty());
}

#[test]
fn outcome_sets_match_exhaustive_vectors() {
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
        outcomes(&[
            ("accept", "{at-least='75%',of='pass'}"),
            ("reject", "{fewer-than='75%',of='pass'}"),
            ("broken", "{any='crash'}"),
            ("none", "'vacuous'"),
        ]),
    ];
    let values: Vec<_> = results.iter().collect();
    for rules in cases {
        let report = analyze_cohort_outcomes(&rules, 0..=3, &results, None);
        assert!(!report.gaps_truncated);
        assert_eq!(
            report.outcome_sets,
            enumerated(&rules, &values, 0..=3, None)
        );
        assert_eq!(
            report.gaps.is_empty(),
            !report.outcome_sets.contains(&BTreeSet::new())
        );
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
    assert_eq!(report.outcome_sets, sets(&[&["enough"], &["short"]]));
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    // Labels that can hold together make otherwise separate forms co-hold.
    let rules = outcomes(&[
        ("secure", "{all='security'}"),
        ("fast", "{all='performance'}"),
    ]);
    let report = analyze_cohort_outcomes(&rules, 1..=1, &results, None);
    assert_eq!(
        report.outcome_sets,
        sets(&[&[], &["secure"], &["fast", "secure"]])
    );
}

#[test]
fn outcome_sets_match_exhaustive_enumeration_under_every_stop_rule() {
    let forms = [
        "{at-least=1,of=['a','b']}",
        "{at-least='67%',of='a'}",
        "{fewer-than=2,of='b'}",
        "{fewer-than='50%',of=['b','c']}",
        "{all='c'}",
        "{any='a'}",
        "{at-least=1,of='absent'}",
        "'stopped'",
        "'vacuous'",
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
                assert_eq!(
                    report.outcome_sets,
                    enumerated(&rules, &values, 0..=3, fail_fast.as_ref()),
                    "{first} {second}"
                );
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
    assert!(report.gaps_truncated);
    assert_eq!(
        report.outcome_sets,
        sets(&[&[]]),
        "no threshold of 90 can hold among 89 members"
    );
    let report = analyze_cohort_outcomes(&rules, 0..=89, &results, None);
    assert!(report.gaps_truncated);
    // With no member result at all, only the empty membership exists.
    let report = analyze_cohort_outcomes(&rules, 0..=1, &BTreeSet::new(), None);
    assert_eq!(report.gaps.len(), 1);
}

#[test]
fn past_the_budget_outcome_sets_are_over_approximated_pairwise() {
    // The votes Gather over every population an expansion can have.
    let results = alphabet(&["yes", "no", "crash"]);
    let rules = outcomes(&[
        ("accept", "{at-least='75%',of='yes'}"),
        ("reject", "{fewer-than='75%',of='yes'}"),
        ("broken", "{any='crash'}"),
    ]);
    let report = analyze_cohort_outcomes(&rules, 0..=1_000, &results, None);
    assert!(report.gaps_truncated);
    assert!(report.exhaustive, "accept and reject are exact complements");
    assert_eq!(
        report.outcome_sets,
        sets(&[
            &["accept"],
            &["reject"],
            &["broken"],
            &["accept", "broken"],
            &["broken", "reject"],
        ]),
        "every pairwise compatible set, but never accept with reject, and no empty set"
    );
    // A fail-fast stop that can fire adds the stopped set; with a gap the
    // empty set is kept too.
    let value: toml::Value = toml::from_str(
        "members=['t']\nfail-fast={stop-on=['crash'],tolerate=3}\noutcomes.s='stopped'\noutcomes.accept={all='yes'}",
    )
    .unwrap();
    let group = ConsumerGroup::from_authored(&value, "group").unwrap();
    let report = analyze_cohort_outcomes(
        &group.outcomes,
        0..=1_000,
        &results,
        group.fail_fast.as_ref(),
    );
    assert!(report.gaps_truncated && !report.exhaustive);
    assert_eq!(report.outcome_sets, sets(&[&[], &["accept"], &["s"]]));
}

#[test]
fn over_approximation_stops_once_it_exceeds_the_result_class_limit() {
    let results = alphabet(&["a", "b"]);
    let defs: Vec<(String, String)> = (1..=13)
        .map(|k| (format!("k{k}"), format!("{{at-least={k},of='a'}}")))
        .collect();
    let defs: Vec<(&str, &str)> = defs
        .iter()
        .map(|(name, form)| (name.as_str(), form.as_str()))
        .collect();
    let report = analyze_cohort_outcomes(&outcomes(&defs), 0..=1_000, &results, None);
    assert!(report.gaps_truncated);
    assert!(report.outcome_sets.len() > MAX_RESULT_CLASSES);
    assert!(report.outcome_sets.len() < 2 * MAX_RESULT_CLASSES);
}
