use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{ConsumerCohortError, analyze_static_cohort};

fn ritual(body: &str) -> ConsumerRitual {
    let value: toml::Value =
        toml::from_str(&format!("name='test'\nentries=['a']\n{body}")).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}
fn n(value: &str) -> Name {
    Name::new(value).unwrap()
}

#[test]
fn static_group_uses_member_results_and_exact_fixed_population() {
    let ritual = ritual(
        "[summon.a]\ncommand=['true']\noutcomes.pass={exit=0}\noutcomes.fail={exit=1}\n[summon.b]\ncommand=['true']\noutcomes.pass={exit=0}\noutcomes.fail={exit=1}\n[group.g]\nmembers=['a','b']\noutcomes.pass={all='pass'}\noutcomes.fail={fewer-than='100%',of='pass'}",
    );
    let report = analyze_static_cohort(&ritual, &n("g")).unwrap();
    assert!(report.overlaps.is_empty());
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert!(report.uncounted.contains(&n("execution_failed")));
    assert!(report.uncounted.contains(&n("fail")));
}

#[test]
fn rejects_invalid_members_and_fail_fast_declarations() {
    for (body, expected) in [
        (
            "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['missing']\noutcomes.ok={all='resolved'}",
            "missing",
        ),
        (
            "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.stop='stopped'",
            "stopped",
        ),
        (
            "[summon.a]\ncommand=['true']\nambiguous_retry='unsafe'\n[group.g]\nmembers=['a']\nfail-fast={stop-on=['execution_failed']}\noutcomes.stop='stopped'",
            "unsafe",
        ),
    ] {
        let error = analyze_static_cohort(&ritual(body), &n("g")).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
    assert!(matches!(
        analyze_static_cohort(&ritual("[summon.a]\ncommand=['true']"), &n("none")),
        Err(ConsumerCohortError::UnknownGroup(_))
    ));
}

#[test]
fn graph_rejects_overlapping_static_group_outcomes() {
    let ritual = ritual(
        "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.one={at-least=0,of='resolved'}\noutcomes.two={at-least=0,of='execution_failed'}",
    );
    assert!(giwri_ritual::ConsumerGraph::from_ritual(&ritual).is_err());
}
