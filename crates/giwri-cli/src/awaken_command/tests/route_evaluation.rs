use super::*;

#[test]
fn cli_route_evaluation_exposes_matched_rule_identity_and_targets() {
    let route_rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Output {
            path: giwri_grammar::OutputPath::parse("assessment").unwrap(),
            comparison: giwri_grammar::RouteComparison::Eq(CanonicalJson::string("accept")),
        },
        targets: BTreeSet::from([Name::new("report").unwrap()]),
    }]);
    let terminal = TerminalClassification::resolved();
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        Name::new("assessment").unwrap(),
        CanonicalJson::string("accept"),
    )]));
    let evaluation = evaluate_route(
        &route_rules,
        RouteFactInputs::new(&terminal, None, Some(&output), &BTreeMap::new()),
    )
    .unwrap();

    assert_eq!(evaluation.matched_rule_indices(), &[0]);
    assert_eq!(evaluation.matched_rule_identities().len(), 1);
    assert_eq!(output.slots().len(), 1);
    assert_eq!(evaluation, evaluation.clone());
    assert_eq!(
        evaluation.selected_targets(),
        &BTreeSet::from([Name::new("report").unwrap()])
    );
    assert!(matches!(
        evaluation.decision_match(&route_rules),
        RouteDecisionMatch::Rules(rules) if rules.len() == 1
    ));
}

#[test]
fn cli_route_evaluation_supports_every_numeric_comparison() {
    let terminal = TerminalClassification::resolved();
    let numeric_output = SuccessfulJsonOutput::new(BTreeMap::from([(
        Name::new("score").unwrap(),
        CanonicalJson::integer(5),
    )]));
    let comparison = |comparison, target: &str| giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Output {
            path: giwri_grammar::OutputPath::parse("score").unwrap(),
            comparison,
        },
        targets: BTreeSet::from([Name::new(target).unwrap()]),
    };
    let numeric_rules = giwri_grammar::RouteRules(vec![
        comparison(
            giwri_grammar::RouteComparison::Eq(CanonicalJson::integer(5)),
            "eq",
        ),
        comparison(
            giwri_grammar::RouteComparison::In(vec![
                CanonicalJson::integer(5),
                CanonicalJson::integer(6),
            ]),
            "in",
        ),
        comparison(giwri_grammar::RouteComparison::Lt(6), "lt"),
        comparison(giwri_grammar::RouteComparison::Le(5), "le"),
        comparison(giwri_grammar::RouteComparison::Gt(4), "gt"),
        comparison(giwri_grammar::RouteComparison::Ge(5), "ge"),
    ]);
    let numeric = evaluate_route(
        &numeric_rules,
        RouteFactInputs::new(&terminal, None, Some(&numeric_output), &BTreeMap::new()),
    )
    .unwrap();
    assert_eq!(numeric.selected_targets().len(), 6);
}

#[test]
fn cli_route_evaluation_reads_typed_semantic_value_paths() {
    let terminal = TerminalClassification::resolved();
    let semantic_path = giwri_grammar::ValuePath::parse("invocation.mode.detail").unwrap();
    let semantic_rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Classified {
            disposition: Disposition::Resolved,
            test: giwri_grammar::ClassifiedTest::Value {
                source: semantic_path,
                comparison: giwri_grammar::RouteComparison::Eq(CanonicalJson::string("safe")),
            },
        },
        targets: BTreeSet::from([Name::new("semantic").unwrap()]),
    }]);
    let semantic_values = BTreeMap::from([(
        giwri_grammar::ValueSource::parse("invocation.mode").unwrap(),
        CanonicalJson::parse(br#"{"detail":"safe"}"#).unwrap(),
    )]);
    assert_eq!(
        evaluate_route(
            &semantic_rules,
            RouteFactInputs::new(&terminal, None, None, &semantic_values),
        )
        .unwrap()
        .selected_targets(),
        &BTreeSet::from([Name::new("semantic").unwrap()])
    );
}

#[test]
fn awaken_records_invocation_value_selectors_used_by_route_rules() {
    let project = project();
    let ritual = write_ritual(
        project.path(),
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"invocation-route\"\nentries = [\"choose\"]\n",
            "default-runtime = \"local\"\n",
            "[ritual.runtime.local]\ncapabilities = []\n\n",
            "[ritual.argument.mode]\nkind = \"json\"\n",
            "shape = { type = \"string\", max_bytes = 16 }\n",
            "default = \"safe\"\n\n",
            "[ritual.summon.choose]\ncommand = [\"printf\", \"ready\"]\n",
            "slots.value = { stream = \"stdout\", kind = \"file\" }\n",
            "route = [{ when = { disposition = \"resolved\", source = \"invocation.mode\", eq = \"safe\" }, to = [\"accepted\"] }]\n\n",
            "[ritual.summon.accepted]\ncommand = [\"true\"]\n",
            "input = [{ from = \"choose.value\", target = \"/in/value\", access = \"read\" }]\n",
        ),
    );

    let (payload, succeeded) = run_anchored_with_arguments(
        &held(project.path()),
        &ritual,
        &["choose".to_owned()],
        &BTreeMap::new(),
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the route reads the admitted default invocation value");

    assert!(succeeded, "the selected branch resolves: {payload:?}");
    assert_eq!(payload.visits.len(), 2);
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved")
    );
}

#[test]
fn cli_route_evaluation_classifies_fallback_decisions() {
    let terminal = TerminalClassification::resolved();
    let output = SuccessfulJsonOutput::new(BTreeMap::new());
    let fallback_rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Otherwise,
        targets: BTreeSet::from([Name::new("fallback").unwrap()]),
    }]);
    let fallback = evaluate_route(
        &fallback_rules,
        RouteFactInputs::new(&terminal, None, Some(&output), &BTreeMap::new()),
    )
    .unwrap();
    assert!(matches!(
        fallback.decision_match(&fallback_rules),
        RouteDecisionMatch::Fallback(_)
    ));
}

#[test]
fn cli_route_evaluation_without_a_match_or_fallback_selects_no_targets() {
    let terminal = TerminalClassification::resolved();
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        Name::new("assessment").unwrap(),
        CanonicalJson::string("revise"),
    )]));
    let rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Output {
            path: giwri_grammar::OutputPath::parse("assessment").unwrap(),
            comparison: giwri_grammar::RouteComparison::Eq(CanonicalJson::string("done")),
        },
        targets: BTreeSet::from([Name::new("report").unwrap()]),
    }]);

    let evaluation = evaluate_route(
        &rules,
        RouteFactInputs::new(&terminal, None, Some(&output), &BTreeMap::new()),
    )
    .unwrap();

    assert!(evaluation.selected_targets().is_empty());
    assert_eq!(
        evaluation.decision_match(&rules),
        RouteDecisionMatch::NoMatch
    );
}

#[test]
fn cli_route_evaluation_matches_detail_evidence_exactly() {
    let signalled = TerminalClassification::detailed(DispositionDetail::signalled(9));
    let detail_rule = |signal, target: &str| giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Classified {
            disposition: Disposition::ExecutionFailed,
            test: giwri_grammar::ClassifiedTest::Detail(giwri_grammar::RouteDetail {
                code: giwri_domain::DetailCode::Signalled,
                evidence: Some(giwri_grammar::RouteDetailEvidence::Signal(signal)),
            }),
        },
        targets: BTreeSet::from([Name::new(target).unwrap()]),
    };
    let detail_rules = giwri_grammar::RouteRules(vec![
        detail_rule(8, "wrong-signal"),
        detail_rule(9, "matching-signal"),
    ]);
    assert_eq!(
        evaluate_route(
            &detail_rules,
            RouteFactInputs::new(&signalled, None, None, &BTreeMap::new()),
        )
        .unwrap()
        .selected_targets(),
        &BTreeSet::from([Name::new("matching-signal").unwrap()])
    );
}

#[test]
fn command_consumer_checks_physical_attempt_disposition_compatibility() {
    use std::hint::black_box;

    let cases = [
        (
            giwri_grammar::RouteAttempt::Exited(0),
            Disposition::Resolved,
            true,
        ),
        (
            giwri_grammar::RouteAttempt::Exited(0),
            Disposition::ContractFailed,
            true,
        ),
        (
            giwri_grammar::RouteAttempt::Exited(4),
            Disposition::Resolved,
            false,
        ),
        (
            giwri_grammar::RouteAttempt::TimedOut,
            Disposition::ExecutionFailed,
            true,
        ),
        (
            giwri_grammar::RouteAttempt::NeverLaunched(
                giwri_grammar::PreLaunchMatch::CaptureUnenforceable,
            ),
            Disposition::Skipped,
            false,
        ),
    ];
    for (attempt, disposition, expected) in cases {
        assert_eq!(
            black_box(attempt).permits_disposition(black_box(disposition)),
            expected
        );
    }
}

#[test]
fn cli_route_evaluation_errors_keep_stable_nonempty_diagnostics() {
    let errors = [
        giwri_engine::RouteEvaluationError::MissingWakingResult,
        giwri_engine::RouteEvaluationError::MissingSuccessfulOutput,
        giwri_engine::RouteEvaluationError::MissingValue("invocation.mode".to_owned()),
        giwri_engine::RouteEvaluationError::MissingField("assessment.verdict".to_owned()),
        giwri_engine::RouteEvaluationError::ExpectedScalar("assessment".to_owned()),
        giwri_engine::RouteEvaluationError::InvalidComparison("score".to_owned()),
        giwri_engine::RouteEvaluationError::ScalarTypeMismatch("score".to_owned()),
        giwri_engine::RouteEvaluationError::ExpectedInteger("visit.number".to_owned()),
        giwri_engine::RouteEvaluationError::MultipleFallbacks,
        giwri_engine::RouteEvaluationError::InconsistentWakingResult,
        giwri_engine::RouteEvaluationError::UnrepresentableRuleIdentity("invalid rule".to_owned()),
    ];

    for error in errors {
        assert_ne!(error.to_string(), "");
    }
}
