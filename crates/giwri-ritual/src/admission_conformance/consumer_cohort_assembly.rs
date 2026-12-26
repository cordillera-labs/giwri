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
    assert_eq!(report.gaps, [] as [giwri_ritual::CohortGap; 0]);
    assert_eq!(
        report.outcome_sets,
        BTreeSet::from([BTreeSet::from([n("pass")]), BTreeSet::from([n("fail")])])
    );
    // Complementary outcomes leave no gap, so no result is reported as
    // uncounted even though `fail` and `execution_failed` are named nowhere.
    assert!(report.uncounted.is_empty());
}

#[test]
fn rejects_invalid_members_and_fail_fast_declarations() {
    for (body, expected) in [
        (
            "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['missing']\noutcomes.ok={all={disposition='resolved'}}",
            "missing",
        ),
        (
            "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.stop='stopped'",
            "stopped",
        ),
        (
            "[summon.a]\ncommand=['true']\nambiguous_retry='unsafe'\n[group.g]\nmembers=['a']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'",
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

fn parsed(body: &str) -> Result<ConsumerRitual, giwri_grammar::DefinitionError> {
    let value: toml::Value =
        toml::from_str(&format!("name='test'\nentries=['a']\n{body}")).unwrap();
    ConsumerRitual::from_authored(&value, "ritual")
}

#[test]
fn graph_accepts_overlapping_static_group_outcomes_and_refuses_trivial_thresholds() {
    // Overlap is legal: both outcomes hold when the member resolves.
    let overlapping = ritual(
        "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.one={at-least=1,of={disposition='resolved'}}\noutcomes.two={all={disposition='resolved'}}",
    );
    let report = analyze(&overlapping, "g").unwrap();
    assert!(
        report
            .outcome_sets
            .contains(&BTreeSet::from([n("one"), n("two")]))
    );
    assert!(giwri_ritual::ConsumerGraph::from_ritual(&overlapping).is_ok());
    // A zero threshold says nothing a plain dependency does not.
    let error = parsed(
        "[summon.a]\ncommand=['true']\n[group.g]\nmembers=['a']\noutcomes.one={at-least=0,of={disposition='resolved'}}\noutcomes.two={at-least=0,of={disposition='execution_failed'}}",
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "ritual.group.g.outcomes.one.at-least: invalid gate outcome: a zero threshold always holds or never does; depend on the cohort with no outcome condition instead"
    );
}

#[test]
fn an_outcome_spelled_like_a_disposition_is_refused_on_every_summon() {
    // No group is needed: a bare name is always an authored label.
    for body in [
        "[summon.a]\ncommand=['true']\noutcomes.execution_failed={exit=1}\noutcomes.ok={exit=0}",
        "[summon.a]\ncommand=['true']\noutcomes.execution_failed={exit=1}\noutcomes.ok={exit=0}\n[group.g]\nmembers=['a']\noutcomes.done={all='ok'}",
    ] {
        let error = parsed(body).unwrap_err();
        assert_eq!(
            error.to_string(),
            "ritual.summon.a.outcomes.execution_failed: invalid gate outcome: 'execution_failed' is a disposition name, reserved; choose another outcome name",
            "{body}"
        );
    }
}

#[test]
fn a_criterion_label_no_member_declares_is_refused() {
    let unproducible = ritual(
        "[summon.a]\ncommand=['true']\noutcomes.ok={exit=0}\n[group.g]\nmembers=['a']\noutcomes.done={all='okay'}",
    );
    assert_eq!(
        giwri_ritual::ConsumerGraph::from_ritual(&unproducible).unwrap_err(),
        ConsumerGraphError::InvalidCohort {
            group: n("g"),
            error: ConsumerCohortError::UnproducibleLabel(n("okay")),
        }
    );
    assert_eq!(
        ConsumerCohortError::UnproducibleLabel(n("okay")).to_string(),
        "no member declares the outcome 'okay' a criterion counts"
    );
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
            "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\noutcomes.most={at-least='50%',of={disposition='resolved'}}\noutcomes.few={fewer-than='50%',of={disposition='resolved'}}",
            true,
        ),
        (
            // Overlapping outcomes are accepted.
            "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\noutcomes.most={at-least='50%',of={disposition='resolved'}}\noutcomes.few={at-least='50%',of={disposition='execution_failed'}}",
            true,
        ),
        (
            "[group.all]\nmembers=['site']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.most={at-least=1,of={disposition='resolved'}}\noutcomes.few={all={disposition='resolved'}}",
            true,
        ),
        (
            // A dynamic group is checked for unproducible labels too.
            "[group.all]\nmembers=['site']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.most={any='ok'}",
            false,
        ),
        (
            // The template declares no outcome, so no member produces `ok`.
            "[gather.all]\nexpansion='site'\nmember-slot='result'\nslots.population={kind='collection'}\noutcomes.most={at-least='50%',of='ok'}",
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
    let group = "[group.g]\nmembers=['site']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.ok={all={disposition='resolved'}}\n";
    assert_eq!(
        refused(&format!("{start}{site}{group}")),
        variant(&ConsumerGraphError::UnknownNode(ConsumerGraphNode::Named(
            n("x")
        )))
    );
    assert_eq!(
        refused(&format!(
            "{start}{gather}outcomes.ok={{all={{disposition='resolved'}}}}"
        )),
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
            &format!("{populated}{group}{gather}outcomes.ok={{all={{disposition='resolved'}}}}\n[runtime.r]")
                .replace("[summon.worker]", "[summon.worker]\nruntime='r'")
        ),
        variant(&ConsumerGraphError::GatherOutcomesUnderFailFast(n("x")))
    );
}

#[test]
fn each_unanalyzable_member_is_refused_by_name() {
    let site = "[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n";
    let fenced = "fail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'";
    for (body, expected, message) in [
        (
            format!(
                "{site}[group.g]\nmembers=['worker']\noutcomes.ok={{all={{disposition='resolved'}}}}"
            ),
            ConsumerCohortError::TemplateMember(n("worker")),
            "template 'worker' must be grouped through its expansion site",
        ),
        (
            format!(
                "{site}[group.g]\nmembers=['site']\noutcomes.ok={{all={{disposition='resolved'}}}}"
            ),
            ConsumerCohortError::ExpansionMember(n("site")),
            "expansion 'site' requires a population range",
        ),
        (
            format!(
                "[summon.a]\npublish={{from='b.out', destination='dist/'}}\n[group.g]\nmembers=['a']\n{fenced}"
            ),
            ConsumerCohortError::EffectfulMember(n("a")),
            "fail-fast member 'a' has external-effect authority; a command may declare ambiguous_retry = \"safe\" to allow stopping it",
        ),
        (
            format!(
                "[runtime.r]\ncapabilities=['network']\n[summon.a]\ncommand=['true']\nruntime='r'\n[group.g]\nmembers=['a']\n{fenced}"
            ),
            ConsumerCohortError::EffectfulMember(n("a")),
            "fail-fast member 'a' has external-effect authority; a command may declare ambiguous_retry = \"safe\" to allow stopping it",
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

/// The author answers for abandoning a networked command partway, whether a
/// crash or a fail-fast stop is what abandons it.
#[test]
fn a_networked_member_declared_safe_may_be_stopped() {
    let member = |policy: &str| {
        ritual(&format!(
            "[runtime.r]\ncapabilities=['network']\n[summon.a]\ncommand=['true']\nruntime='r'\n{policy}\n[group.g]\nmembers=['a']\nfail-fast={{stop-on=[{{disposition='execution_failed'}}]}}\noutcomes.stop='stopped'"
        ))
    };
    assert!(analyze(&member("ambiguous_retry='safe'"), "g").is_ok());
    assert_eq!(
        analyze(&member("ambiguous_retry='unsafe'"), "g").unwrap_err(),
        ConsumerCohortError::UnsafeMember(n("a"))
    );
}

#[test]
fn a_capture_member_needs_no_runtime_to_be_fenced() {
    let ritual = ritual(
        "[summon.a]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}\n[group.g]\nmembers=['a']\nfail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'\noutcomes.ok={all={disposition='resolved'}}",
    );
    assert!(analyze(&ritual, "g").is_ok());
}

#[test]
fn cohort_compilation_refuses_each_unmodelled_membership() {
    use giwri_ritual::{ConsumerCohortModelError, compile_consumer_cohorts};
    let site = "[summon.source]\ncommand=['true']\nslots.items={kind='collection',path='/out'}\n[summon.worker]\ncommand=['true']\ninput=[{from='expansion.item',target='/item',access='read'}]\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'\n";
    let fenced = "fail-fast={stop-on=[{disposition='execution_failed'}]}\noutcomes.stop='stopped'";
    for (body, expected) in [
        (
            format!("{site}[group.g]\nmembers=['site','source']\n{fenced}"),
            ConsumerCohortModelError::InvalidExpansionGroup(n("g")),
        ),
        (
            format!(
                "{site}[group.g]\nmembers=['site']\noutcomes.ok={{all={{disposition='resolved'}}}}"
            ),
            ConsumerCohortModelError::InvalidExpansionGroup(n("g")),
        ),
        (
            format!(
                "{site}[group.g]\nmembers=['worker']\noutcomes.ok={{all={{disposition='resolved'}}}}"
            ),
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
