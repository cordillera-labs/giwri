use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{
    CohortAnalysis, ConsumerCohortError, ConsumerGraphError, ConsumerGraphNode,
    analyze_dynamic_cohort, analyze_static_cohort, derive_result_alphabets,
};
use std::collections::{BTreeMap, BTreeSet};

fn analyze(ritual: &ConsumerRitual, group: &str) -> Result<CohortAnalysis, ConsumerCohortError> {
    analyze_static_cohort(ritual, &derive_result_alphabets(ritual).unwrap(), &n(group))
}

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
    let report = analyze(&ritual, "g").unwrap();
    assert!(report.overlaps.is_empty());
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert!(
        report
            .uncounted
            .contains(&BTreeSet::from([n("execution_failed")]))
    );
    assert!(report.uncounted.contains(&BTreeSet::from([n("fail")])));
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
        let error = analyze(&ritual(body), "g").unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
    assert_eq!(
        analyze(&ritual("[summon.a]\ncommand=['true']"), "none").unwrap_err(),
        ConsumerCohortError::UnknownGroup(n("none"))
    );
}

#[test]
fn graph_rejects_overlapping_static_group_outcomes() {
    let ritual = ritual(
        "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.one={at-least=0,of='resolved'}\noutcomes.two={at-least=0,of='execution_failed'}",
    );
    assert!(giwri_ritual::ConsumerGraph::from_ritual(&ritual).is_err());
}

#[test]
fn a_member_outcome_spelled_like_a_disposition_is_refused() {
    let named = ritual(
        "[summon.a]\ncommand=['true']\noutcomes.execution_failed={exit=1}\noutcomes.ok={exit=0}\n[group.g]\nmembers=['a']\noutcomes.done={all='ok'}",
    );
    let error = analyze(&named, "g").unwrap_err();
    assert!(error.to_string().contains("execution_failed"), "{error}");
}

#[test]
fn a_dynamic_cohort_needs_a_known_template() {
    let alphabets = derive_result_alphabets(&ritual("[summon.a]\ncommand=['true']")).unwrap();
    assert_eq!(
        analyze_dynamic_cohort(&alphabets, &n("none"), &BTreeMap::new(), None).unwrap_err(),
        ConsumerCohortError::UnknownMember(n("none"))
    );
}

#[test]
fn group_and_gather_outcomes_are_checked_over_every_population() {
    let sited = |body: &str| {
        ritual(&format!(
            "[summon.a]\ncommand=['true']\nslots.items={{kind='collection',path='/out'}}\n[summon.worker]\ncommand=['true']\ninput=[{{from='expansion.item',target='/item',access='read'}}]\nslots.result={{kind='file',path='/out'}}\n[expansion.site]\ntemplate='worker'\ncollection='a.items'\nkey='id'\n[runtime.r]\n{body}"
        ))
        .clone()
    };
    for (body, accepted) in [
        (
            "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\noutcomes.most={at-least='50%',of='resolved'}\noutcomes.few={fewer-than='50%',of='resolved'}",
            true,
        ),
        (
            "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\noutcomes.most={at-least='50%',of='resolved'}\noutcomes.few={at-least='50%',of='execution_failed'}",
            false,
        ),
        (
            "[group.all]\nmembers=['site']\nfail-fast={stop-on=['execution_failed']}\noutcomes.most={at-least=0,of='resolved'}\noutcomes.few={at-least=1,of='resolved'}",
            false,
        ),
    ] {
        let mut ritual = sited(body);
        ritual.default_runtime = Some(n("r"));
        assert_eq!(
            giwri_ritual::ConsumerGraph::from_ritual(&ritual).is_ok(),
            accepted,
            "{body}"
        );
    }
}

#[test]
fn a_cohort_names_a_declared_expansion_and_template() {
    // Compared by variant: each refusal's payload is the node it names.
    let refused = |body: &str| {
        std::mem::discriminant(
            &giwri_ritual::ConsumerGraph::from_ritual(&ritual(body)).unwrap_err(),
        )
    };
    let variant = std::mem::discriminant::<ConsumerGraphError>;
    let site = "[expansion.site]\ntemplate='worker'\ncollection='a.items'\nkey='id'\n";
    let gather = "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\n";
    let start = "[summon.a]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n";
    let worker = "[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\nslots.result={kind='file',path='/out'}\n";
    let group = "[group.g]\nmembers=['site']\nfail-fast={stop-on=['execution_failed']}\noutcomes.ok={all='resolved'}\n";
    assert_eq!(
        refused(&format!("{start}{site}{group}")),
        variant(&ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(
            n("x")
        )))
    );
    assert_eq!(
        refused(&format!("{start}{gather}outcomes.ok={{all='resolved'}}")),
        variant(&ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(
            n("x")
        )))
    );
    let populated = format!("{start}{worker}{site}");
    assert_eq!(
        refused(&format!("{populated}{gather}outcomes.ok='stopped'")),
        variant(&ConsumerGraphError::StoppedGatherOutcome(n("x")))
    );
    assert_eq!(
        refused(
            &format!("{populated}{group}{gather}outcomes.ok={{all='resolved'}}\n[runtime.r]")
                .replace("[summon.worker]", "[summon.worker]\nruntime='r'")
        ),
        variant(&ConsumerGraphError::GatherOutcomesUnderFailFast(n("x")))
    );
}

#[test]
fn each_unanalyzable_member_is_refused_by_name() {
    let site = "[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n";
    let fenced = "fail-fast={stop-on=['execution_failed']}\noutcomes.stop='stopped'";
    for (body, expected, message) in [
        (
            format!("{site}[group.g]\nmembers=['worker']\noutcomes.ok={{all='resolved'}}"),
            ConsumerCohortError::TemplateMember(n("worker")),
            "template 'worker' must be grouped through its expansion site",
        ),
        (
            format!("{site}[group.g]\nmembers=['site']\noutcomes.ok={{all='resolved'}}"),
            ConsumerCohortError::ExpansionMember(n("site")),
            "expansion 'site' requires a population range",
        ),
        (
            format!(
                "[summon.a]\npublish={{from='b.out', destination='dist/'}}\n[group.g]\nmembers=['a']\n{fenced}"
            ),
            ConsumerCohortError::EffectfulMember(n("a")),
            "fail-fast member 'a' has external-effect authority",
        ),
        (
            format!(
                "[runtime.r]\ncapabilities=['network']\n[summon.a]\ncommand=['true']\nruntime='r'\n[group.g]\nmembers=['a']\n{fenced}"
            ),
            ConsumerCohortError::EffectfulMember(n("a")),
            "fail-fast member 'a' has external-effect authority",
        ),
        (
            format!("[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\n{fenced}"),
            ConsumerCohortError::MissingRuntime(n("a")),
            "fail-fast member 'a' has no resolved Runtime",
        ),
    ] {
        let error = analyze(&ritual(&body), "g").unwrap_err();
        assert_eq!(error, expected, "{body}");
        assert_eq!(error.to_string(), message);
    }
    assert_eq!(
        analyze(&ritual("[summon.a]\ncommand=['true']"), "none")
            .unwrap_err()
            .to_string(),
        "unknown group 'none'"
    );
}

#[test]
fn a_capture_member_needs_no_runtime_to_be_fenced() {
    let ritual = ritual(
        "[summon.a]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}\n[group.g]\nmembers=['a']\nfail-fast={stop-on=['execution_failed']}\noutcomes.stop='stopped'\noutcomes.ok={all='resolved'}",
    );
    assert!(analyze(&ritual, "g").is_ok());
}

#[test]
fn cohort_compilation_refuses_each_unmodelled_membership() {
    use giwri_ritual::{ConsumerCohortModelError, compile_consumer_cohorts};
    let site = "[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n";
    let fenced = "fail-fast={stop-on=['execution_failed']}\noutcomes.stop='stopped'";
    for (body, expected) in [
        (
            format!("{site}[group.g]\nmembers=['site','source']\n{fenced}"),
            ConsumerCohortModelError::InvalidExpansionGroup(n("g")),
        ),
        (
            format!("{site}[group.g]\nmembers=['site']\noutcomes.ok={{all='resolved'}}"),
            ConsumerCohortModelError::InvalidExpansionGroup(n("g")),
        ),
        (
            format!("{site}[group.g]\nmembers=['worker']\noutcomes.ok={{all='resolved'}}"),
            ConsumerCohortModelError::TemplateMember(n("worker")),
        ),
        (
            format!(
                "{site}[gather.all]\nexpansion='elsewhere'\nmember-slot='out'\nslots.population={{kind='collection'}}"
            ),
            ConsumerCohortModelError::UnknownSite(n("elsewhere")),
        ),
    ] {
        let ritual = ritual(&body);
        let alphabets = derive_result_alphabets(&ritual).unwrap();
        assert_eq!(
            compile_consumer_cohorts(&ritual, &alphabets).map(|_| ()),
            Err(expected),
            "{body}"
        );
    }
}
