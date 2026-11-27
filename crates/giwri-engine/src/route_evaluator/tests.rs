use super::*;
use crate::{
    AttemptOutcome, CleanupOutcome, DispositionDetail, EvidenceRetention, SecretDeliveryProvenance,
    StdioFacts, TerminalClassification, WakingResult,
};
use giwri_domain::{
    ActivationId, ClockQuality, ObservationDuration, ObservationTimestamp, RecordId, RecordKind,
    WakingId,
};
use giwri_grammar::{RouteDetail, RouteDetailEvidence, ValueSource};
use giwri_sandbox::TerminalOutcome;

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn rules(source: &str) -> RouteRules {
    let document: toml::Value = toml::from_str(&format!("route = {source}")).unwrap();
    let value = &document["route"];
    RouteRules::from_authored(value, "route").unwrap()
}

fn json(source: &str) -> CanonicalJson {
    CanonicalJson::parse(source.as_bytes()).unwrap()
}

fn inputs<'a>(
    terminal: &'a TerminalClassification,
    waking_result: Option<&'a WakingResultRoutingFacts>,
    own_successful_output: Option<&'a SuccessfulJsonOutput>,
    semantic_values: &'a BTreeMap<ValueSource, CanonicalJson>,
) -> RouteFactInputs<'a> {
    RouteFactInputs::new(
        terminal,
        waking_result,
        own_successful_output,
        semantic_values,
    )
}

fn durable_facts(
    classification: TerminalClassification,
    outcome: AttemptOutcome,
) -> WakingResultRoutingFacts {
    WakingResultRoutingFacts::decode(
        &WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            WakingId::generate(),
            ActivationId::generate(),
            classification,
            outcome,
            Vec::new(),
            StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(4),
        )
        .to_canonical_bytes(),
    )
    .unwrap()
}

#[test]
fn route_evaluation_errors_render_all_operator_diagnostics() {
    let cases = [
        (
            RouteEvaluationError::MissingWakingResult,
            "an attempt route predicate requires its governing WakingResult facts",
        ),
        (
            RouteEvaluationError::MissingSuccessfulOutput,
            "an output route predicate requires successful JSON output",
        ),
        (
            RouteEvaluationError::MissingValue("invocation.tier".to_owned()),
            "required route value 'invocation.tier' is absent",
        ),
        (
            RouteEvaluationError::MissingField("result.verdict".to_owned()),
            "required route JSON field 'result.verdict' is absent",
        ),
        (
            RouteEvaluationError::ExpectedScalar("result".to_owned()),
            "route value 'result' must be a JSON scalar",
        ),
        (
            RouteEvaluationError::InvalidComparison("result".to_owned()),
            "route comparison at 'result' has invalid operands",
        ),
        (
            RouteEvaluationError::ScalarTypeMismatch("result".to_owned()),
            "route value 'result' has a different scalar type than its comparison",
        ),
        (
            RouteEvaluationError::ExpectedInteger("visit.number".to_owned()),
            "route value 'visit.number' must be an exact integer",
        ),
        (
            RouteEvaluationError::MultipleFallbacks,
            "route rules contain more than one otherwise fallback",
        ),
        (
            RouteEvaluationError::InconsistentWakingResult,
            "the governing WakingResult classification differs from the source terminal fate",
        ),
        (
            RouteEvaluationError::UnrepresentableRuleIdentity("invalid".to_owned()),
            "matched route rule has no canonical identity: invalid",
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(error.to_string(), expected);
        assert!(std::error::Error::source(&error).is_none());
    }
}

#[test]
fn successful_json_output_exposes_its_named_slots() {
    let slots = BTreeMap::from([(name("decision"), json(r#"{"ready":true}"#))]);
    let output = SuccessfulJsonOutput::new(slots.clone());
    assert_eq!(output.slots(), &slots);
}

#[test]
fn route_evaluation_rejects_inconsistent_waking_facts_and_duplicate_fallbacks() {
    let resolved = resolved_facts();
    let failed = TerminalClassification::detailed(DispositionDetail::nonzero_exit(1));
    assert_eq!(
        evaluate_route(
            &RouteRules(Vec::new()),
            inputs(&failed, Some(&resolved), None, &BTreeMap::new()),
        ),
        Err(RouteEvaluationError::InconsistentWakingResult)
    );

    let fallback = rules(r#"[{ when = "otherwise", to = ["recover"] }]"#)
        .0
        .remove(0);
    let duplicated = RouteRules(vec![fallback.clone(), fallback]);
    assert_eq!(
        evaluate_route(
            &duplicated,
            inputs(
                resolved.classification(),
                Some(&resolved),
                None,
                &BTreeMap::new(),
            ),
        ),
        Err(RouteEvaluationError::MultipleFallbacks)
    );
}

#[test]
fn a_matched_direct_threshold_without_a_canonical_identity_is_located() {
    let route = RouteRules(vec![RouteRule {
        when: RouteWhen::Output {
            path: OutputPath::parse("score").unwrap(),
            comparison: RouteComparison::Ge(i64::MIN),
        },
        targets: BTreeSet::from([name("accepted")]),
    }]);
    let terminal = TerminalClassification::resolved();
    let output =
        SuccessfulJsonOutput::new(BTreeMap::from([(name("score"), CanonicalJson::integer(0))]));

    let error = evaluate_route(
        &route,
        inputs(&terminal, None, Some(&output), &BTreeMap::new()),
    )
    .expect_err("the matched predicate cannot be recorded as canonical rule identity");

    assert!(matches!(
        error,
        RouteEvaluationError::UnrepresentableRuleIdentity(_)
    ));
}

#[test]
fn null_scalars_and_slot_detail_evidence_compare_without_coercion() {
    let terminal =
        TerminalClassification::detailed(DispositionDetail::slot_missing(name("result")));
    let slot_route = RouteRules(vec![RouteRule {
        when: RouteWhen::Classified {
            disposition: Disposition::ContractFailed,
            test: ClassifiedTest::Detail(RouteDetail {
                code: giwri_domain::DetailCode::SlotMissing,
                evidence: Some(RouteDetailEvidence::Slot(name("result"))),
            }),
        },
        targets: BTreeSet::from([name("repair")]),
    }]);
    let slot_result =
        evaluate_route(&slot_route, inputs(&terminal, None, None, &BTreeMap::new())).unwrap();
    assert_eq!(
        slot_result.selected_targets(),
        &BTreeSet::from([name("repair")])
    );

    let output =
        SuccessfulJsonOutput::new(BTreeMap::from([(name("result"), CanonicalJson::null())]));
    let resolved = TerminalClassification::resolved();
    let null_route = RouteRules(vec![RouteRule {
        when: RouteWhen::Output {
            path: OutputPath::parse("result").unwrap(),
            comparison: RouteComparison::Eq(CanonicalJson::null()),
        },
        targets: BTreeSet::from([name("null")]),
    }]);
    let null_result = evaluate_route(
        &null_route,
        inputs(&resolved, None, Some(&output), &BTreeMap::new()),
    );
    assert!(null_result.is_ok());
}

#[test]
fn detail_routes_fail_closed_when_the_fate_has_no_detail_or_a_different_code() {
    let route = |disposition, code| {
        RouteRules(vec![RouteRule {
            when: RouteWhen::Classified {
                disposition,
                test: ClassifiedTest::Detail(RouteDetail {
                    code,
                    evidence: None,
                }),
            },
            targets: BTreeSet::from([name("matched")]),
        }])
    };

    let empty_values = BTreeMap::new();
    let no_detail =
        RouteFactInputs::from_disposition(Disposition::ExecutionFailed, None, None, &empty_values);
    assert!(
        evaluate_route(
            &route(
                Disposition::ExecutionFailed,
                giwri_domain::DetailCode::Timeout,
            ),
            no_detail,
        )
        .unwrap()
        .selected_targets()
        .is_empty()
    );

    let exited = TerminalClassification::detailed(DispositionDetail::nonzero_exit(7));
    assert!(
        evaluate_route(
            &route(
                Disposition::ExecutionFailed,
                giwri_domain::DetailCode::Signalled
            ),
            inputs(&exited, None, None, &BTreeMap::new()),
        )
        .unwrap()
        .selected_targets()
        .is_empty()
    );
}

#[test]
fn route_evaluation_refuses_missing_output_slots_and_non_scalar_values() {
    let terminal = TerminalClassification::resolved();
    let route = rules(r#"[{ when = { output = "decision.ready", eq = true }, to = ["next"] }]"#);
    assert!(matches!(
        evaluate_route(
            &route,
            inputs(
                &terminal,
                None,
                Some(&SuccessfulJsonOutput::new(BTreeMap::new())),
                &BTreeMap::new(),
            )
        ),
        Err(RouteEvaluationError::MissingValue(_))
    ));

    let object_output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("decision"),
        json(r#"{"ready":{"nested":true}}"#),
    )]));
    let nested_route =
        rules(r#"[{ when = { output = "decision.ready", eq = true }, to = ["next"] }]"#);
    assert!(matches!(
        evaluate_route(
            &nested_route,
            inputs(&terminal, None, Some(&object_output), &BTreeMap::new())
        ),
        Err(RouteEvaluationError::ExpectedScalar(_))
    ));
}

#[test]
fn detail_evidence_requires_the_same_typed_evidence_member() {
    assert!(detail_evidence_matches(
        &TerminalEvidence::ExitCode(3),
        &RouteDetailEvidence::ExitCode(3)
    ));
    assert!(detail_evidence_matches(
        &TerminalEvidence::Signal(9),
        &RouteDetailEvidence::Signal(9)
    ));
    assert!(detail_evidence_matches(
        &TerminalEvidence::Slot(name("result")),
        &RouteDetailEvidence::Slot(name("result"))
    ));
    assert!(!detail_evidence_matches(
        &TerminalEvidence::ExitCode(3),
        &RouteDetailEvidence::Signal(3)
    ));
    assert!(!detail_evidence_matches(
        &TerminalEvidence::Signal(9),
        &RouteDetailEvidence::Slot(name("result"))
    ));
}

#[test]
fn the_internal_predicate_matcher_never_selects_fallback_rules_as_ordinary_rules() {
    let terminal = TerminalClassification::resolved();
    let values = BTreeMap::new();
    let facts = inputs(&terminal, None, None, &values);
    assert_eq!(matches_when(&RouteWhen::Otherwise, facts), Ok(false));
}

#[test]
fn route_evaluation_converts_match_kind_without_conflating_empty_and_no_match() {
    let rules_with_fallback = rules(
        "[{ when = { output = 'choice', eq = 'go' }, to = [] }, { when = 'otherwise', to = ['report'] }]",
    );
    let terminal = TerminalClassification::resolved();
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(name("choice"), json("\"go\""))]));
    let values = BTreeMap::new();
    let matching_empty = evaluate_route(
        &rules_with_fallback,
        inputs(&terminal, None, Some(&output), &values),
    )
    .unwrap();
    assert!(matching_empty.selected_targets().is_empty());
    assert!(matches!(
        matching_empty.decision_match(&rules_with_fallback),
        RouteDecisionMatch::Rules(rules) if rules.len() == 1
    ));

    let nonmatching_output =
        SuccessfulJsonOutput::new(BTreeMap::from([(name("choice"), json("\"stop\""))]));
    let fallback = evaluate_route(
        &rules_with_fallback,
        inputs(&terminal, None, Some(&nonmatching_output), &values),
    )
    .unwrap();
    assert!(matches!(
        fallback.decision_match(&rules_with_fallback),
        RouteDecisionMatch::Fallback(_)
    ));

    let ordinary_only = rules("[{ when = { output = 'choice', eq = 'go' }, to = ['report'] }]");
    assert_eq!(
        evaluate_route(
            &ordinary_only,
            inputs(&terminal, None, Some(&nonmatching_output), &values),
        )
        .unwrap()
        .decision_match(&ordinary_only),
        RouteDecisionMatch::NoMatch
    );
}

fn resolved_facts() -> WakingResultRoutingFacts {
    durable_facts(
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
    )
}

#[test]
fn overlapping_rules_union_targets_and_are_independent_of_declaration_order() {
    let values = BTreeMap::from([
        (
            ValueSource::parse("invocation.tier").unwrap(),
            json(r#""gold""#),
        ),
        (ValueSource::parse("visit.number").unwrap(), json("3")),
    ]);
    let terminal = resolved_facts();
    let a = rules(
        r#"[{ when = { disposition = "resolved", source = "invocation.tier", eq = "gold" }, to = ["left"] }, { when = { disposition = "resolved", source = "visit.number", ge = 2 }, to = ["right", "shared"] }]"#,
    );
    let b = rules(
        r#"[{ when = { disposition = "resolved", source = "visit.number", ge = 2 }, to = ["right", "shared"] }, { when = { disposition = "resolved", source = "invocation.tier", eq = "gold" }, to = ["left"] }]"#,
    );
    let a = evaluate_route(
        &a,
        inputs(terminal.classification(), Some(&terminal), None, &values),
    )
    .unwrap();
    let b = evaluate_route(
        &b,
        inputs(terminal.classification(), Some(&terminal), None, &values),
    )
    .unwrap();
    assert_eq!(a.matched_rule_indices(), &[0, 1]);
    assert_eq!(a.matched_rule_identities(), b.matched_rule_identities());
    assert_eq!(a, b);
    assert_eq!(
        a.selected_targets(),
        &BTreeSet::from([name("left"), name("right"), name("shared")])
    );
    assert_eq!(a.selected_targets(), b.selected_targets());
}

#[test]
fn otherwise_runs_only_after_no_ordinary_match_including_empty_target_match() {
    let terminal = resolved_facts();
    let empty_match = rules(
        r#"[{ when = { disposition = "execution_failed", detail = { code = "timeout" } }, to = [] }, { when = "otherwise", to = ["fallback"] }]"#,
    );
    let empty = evaluate_route(
        &empty_match,
        inputs(
            terminal.classification(),
            Some(&terminal),
            None,
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(empty.matched_rule_indices(), &[1]);
    assert_eq!(
        empty.selected_targets(),
        &BTreeSet::from([name("fallback")])
    );

    let suppressed = rules(
        r#"[{ when = { output = "decision.ready", eq = true }, to = [] }, { when = "otherwise", to = ["fallback"] }]"#,
    );
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("decision"),
        json(r#"{"ready":true}"#),
    )]));
    let result = evaluate_route(
        &suppressed,
        inputs(
            terminal.classification(),
            Some(&terminal),
            Some(&output),
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(result.matched_rule_indices(), &[0]);
    assert!(result.selected_targets().is_empty());
}

#[test]
fn detail_evidence_and_attempt_subtypes_use_durable_route_facts() {
    let signal_classification = TerminalClassification::detailed(DispositionDetail::signalled(9));
    let signal = durable_facts(
        signal_classification.clone(),
        AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
    );
    let route = rules(
        r#"[{ when = { disposition = "execution_failed", detail = { code = "signalled", signal = 9 } }, to = ["signal"] }, { when = { disposition = "execution_failed", attempt = { kind = "signalled", signal = 9 } }, to = ["attempt"] }]"#,
    );
    let result = evaluate_route(
        &route,
        inputs(
            &signal_classification,
            Some(&signal),
            None,
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(
        result.selected_targets(),
        &BTreeSet::from([name("attempt"), name("signal")])
    );

    let exited_classification =
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3));
    let exited = durable_facts(
        exited_classification.clone(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
    );
    let attempt_route = rules(
        r#"[{ when = { disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } }, to = ["two"] }, { when = { disposition = "execution_failed", attempt = { kind = "exited", exit_code = 3 } }, to = ["three"] }]"#,
    );
    let result = evaluate_route(
        &attempt_route,
        inputs(
            &exited_classification,
            Some(&exited),
            None,
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(result.matched_rule_indices(), &[1]);
    assert_eq!(result.selected_targets(), &BTreeSet::from([name("three")]));
}

#[test]
fn output_and_value_paths_compare_scalars_without_coercion() {
    let terminal = resolved_facts();
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("assessment"),
        json(r#"{"score": 82, "passed": true}"#),
    )]));
    let values = BTreeMap::from([(
        ValueSource::parse("review.result").unwrap(),
        json(r#"{"verdict":"accept"}"#),
    )]);
    let route = rules(
        r#"[{ when = { output = "assessment.score", ge = 80 }, to = ["publish"] }, { when = { disposition = "resolved", source = "review.result.verdict", eq = "accept" }, to = ["advance"] }, { when = { output = "assessment.passed", eq = true }, to = ["report"] }]"#,
    );
    let result = evaluate_route(
        &route,
        inputs(
            terminal.classification(),
            Some(&terminal),
            Some(&output),
            &values,
        ),
    )
    .unwrap();
    assert_eq!(result.matched_rule_indices(), &[0, 1, 2]);
    assert_eq!(
        result.selected_targets(),
        &BTreeSet::from([name("advance"), name("publish"), name("report")])
    );

    let mismatched =
        rules(r#"[{ when = { output = "assessment.score", eq = "82" }, to = ["wrong-type"] }]"#);
    assert!(matches!(
        evaluate_route(
            &mismatched,
            inputs(
                terminal.classification(),
                Some(&terminal),
                Some(&output),
                &values
            )
        ),
        Err(RouteEvaluationError::ScalarTypeMismatch(_))
    ));

    let scalar_nonmatch =
        rules(r#"[{ when = { output = "assessment.score", eq = 99 }, to = ["not-selected"] }]"#);
    let result = evaluate_route(
        &scalar_nonmatch,
        inputs(
            terminal.classification(),
            Some(&terminal),
            Some(&output),
            &values,
        ),
    )
    .unwrap();
    assert_eq!(result.matched_rule_indices(), [] as [usize; 0]);
    assert!(result.selected_targets().is_empty());
}

#[test]
fn membership_and_each_integer_boundary_operator_use_exact_scalars() {
    let terminal = resolved_facts();
    let values = BTreeMap::from([
        (ValueSource::parse("visit.number").unwrap(), json("3")),
        (
            ValueSource::parse("invocation.tier").unwrap(),
            json(r#""gold""#),
        ),
    ]);
    let route = rules(
        r#"[{ when = { disposition = "resolved", source = "visit.number", lt = 4 }, to = ["lt"] }, { when = { disposition = "resolved", source = "visit.number", le = 3 }, to = ["le"] }, { when = { disposition = "resolved", source = "visit.number", gt = 2 }, to = ["gt"] }, { when = { disposition = "resolved", source = "visit.number", ge = 3 }, to = ["ge"] }, { when = { disposition = "resolved", source = "invocation.tier", in = ["gold", "silver"] }, to = ["in"] }]"#,
    );
    let result = evaluate_route(
        &route,
        inputs(terminal.classification(), Some(&terminal), None, &values),
    )
    .unwrap();
    assert_eq!(
        result.selected_targets(),
        &BTreeSet::from([name("ge"), name("gt"), name("in"), name("le"), name("lt"),])
    );
}

#[test]
fn absent_declared_value_and_required_field_fail_closed() {
    let terminal = resolved_facts();
    let source_route = rules(
        r#"[{ when = { disposition = "resolved", source = "invocation.mode", eq = "safe" }, to = ["safe"] }]"#,
    );
    assert!(matches!(
        evaluate_route(
            &source_route,
            inputs(
                terminal.classification(),
                Some(&terminal),
                None,
                &BTreeMap::new()
            )
        ),
        Err(RouteEvaluationError::MissingValue(_))
    ));

    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("assessment"),
        json(r#"{"score": 82}"#),
    )]));
    let field_route =
        rules(r#"[{ when = { output = "assessment.verdict", eq = "accept" }, to = ["advance"] }]"#);
    assert!(matches!(
        evaluate_route(
            &field_route,
            inputs(
                terminal.classification(),
                Some(&terminal),
                Some(&output),
                &BTreeMap::new()
            )
        ),
        Err(RouteEvaluationError::MissingField(_))
    ));

    let resolved = TerminalClassification::resolved();
    let absent_terminal = rules(
        r#"[{ when = { disposition = "resolved", attempt = { kind = "exited", exit_code = 0 } }, to = ["next"] }]"#,
    );
    assert!(matches!(
        evaluate_route(
            &absent_terminal,
            inputs(&resolved, None, None, &BTreeMap::new())
        ),
        Err(RouteEvaluationError::MissingWakingResult)
    ));

    let absent_output =
        rules(r#"[{ when = { output = "assessment.score", ge = 80 }, to = ["advance"] }]"#);
    assert!(matches!(
        evaluate_route(
            &absent_output,
            inputs(&resolved, None, None, &BTreeMap::new())
        ),
        Err(RouteEvaluationError::MissingSuccessfulOutput)
    ));
}

#[test]
fn output_predicates_nonmatch_on_unresolved_no_waking_terminals() {
    let terminal = TerminalClassification::detailed(DispositionDetail::nonzero_exit(1));
    let output_rule = RouteRule {
        when: RouteWhen::Output {
            path: OutputPath::parse("decision.ready").unwrap(),
            comparison: RouteComparison::Eq(json("true")),
        },
        targets: BTreeSet::from([name("advance")]),
    };
    let fallback = rules(r#"[{ when = "otherwise", to = ["recover"] }]"#)
        .0
        .remove(0);
    let route = RouteRules(vec![output_rule, fallback.clone()]);
    let present_output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("decision"),
        json(r#"{"ready":true}"#),
    )]));

    for own_output in [None, Some(&present_output)] {
        let result = evaluate_route(
            &route,
            inputs(&terminal, None, own_output, &BTreeMap::new()),
        )
        .unwrap();
        assert_eq!(
            result.selected_targets(),
            &BTreeSet::from([name("recover")])
        );
        assert_eq!(result.matched_rule_identities().len(), 1);
        assert_eq!(
            result.matched_rule_identities().first(),
            Some(&giwri_ritual::normalized_route_rule_identity(&fallback).unwrap())
        );
    }
}

#[test]
fn directly_constructed_invalid_comparisons_return_errors_instead_of_panicking() {
    let terminal = resolved_facts();
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(
        name("decision"),
        json(r#"{"ready":true}"#),
    )]));
    for comparison in [
        RouteComparison::Eq(json("{}")),
        RouteComparison::In(Vec::new()),
        RouteComparison::In(vec![json("[]")]),
        RouteComparison::In(vec![json("true"), json("1")]),
    ] {
        let malformed = RouteRules(vec![RouteRule {
            when: RouteWhen::Output {
                path: OutputPath::parse("decision.ready").unwrap(),
                comparison,
            },
            targets: BTreeSet::from([name("advance")]),
        }]);
        assert!(matches!(
            evaluate_route(
                &malformed,
                inputs(
                    terminal.classification(),
                    Some(&terminal),
                    Some(&output),
                    &BTreeMap::new(),
                )
            ),
            Err(RouteEvaluationError::InvalidComparison(_))
        ));
    }
}

#[test]
fn ordering_requires_an_exact_integer_and_disposition_mismatch_is_a_nonmatch() {
    let terminal = resolved_facts();
    let fractional = BTreeMap::from([(ValueSource::parse("visit.number").unwrap(), json("3.5"))]);
    let integer_route = rules(
        r#"[{ when = { disposition = "resolved", source = "visit.number", ge = 2 }, to = ["next"] }]"#,
    );
    assert!(matches!(
        evaluate_route(
            &integer_route,
            inputs(
                terminal.classification(),
                Some(&terminal),
                None,
                &fractional
            )
        ),
        Err(RouteEvaluationError::ExpectedInteger(_))
    ));

    let mismatching = rules(
        r#"[{ when = { disposition = "execution_failed", detail = { code = "timeout" } }, to = ["recover"] }]"#,
    );
    let result = evaluate_route(
        &mismatching,
        inputs(
            terminal.classification(),
            Some(&terminal),
            None,
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(result.matched_rule_indices(), [] as [usize; 0]);
    assert!(result.selected_targets().is_empty());
}

#[test]
fn disposition_and_detail_routes_cover_a_no_waking_terminal_fate() {
    let terminal = TerminalClassification::detailed(DispositionDetail::input_conflicted(vec![]));
    let route = rules(
        r#"[{ when = { disposition = "input_conflicted", detail = { code = "input_conflicted" } }, to = ["resolve-conflict"] }]"#,
    );
    let result = evaluate_route(&route, inputs(&terminal, None, None, &BTreeMap::new())).unwrap();
    assert_eq!(
        result.selected_targets(),
        &BTreeSet::from([name("resolve-conflict")])
    );
}

#[test]
fn fallback_routes_do_not_require_attempt_classification_evidence() {
    let route = rules(r#"[{ when = "otherwise", to = ["recover"] }]"#);
    let result = evaluate_route(
        &route,
        RouteFactInputs::from_disposition(
            Disposition::ExecutionFailed,
            None,
            None,
            &BTreeMap::new(),
        ),
    )
    .unwrap();
    assert_eq!(
        result.selected_targets(),
        &BTreeSet::from([name("recover")])
    );
}

#[test]
fn an_observed_condition_holds_only_on_the_facts_it_tests() {
    use giwri_grammar::{AdmissionValuePath, AdmissionValueSource, RouteAttempt, SlotRef};
    use giwri_ritual::AdmissionCondition;
    let value = |source: AdmissionValueSource| AdmissionCondition::Value {
        path: AdmissionValuePath {
            source,
            fields: vec![name("ok")],
        },
        comparison: RouteComparison::Eq(CanonicalJson::boolean(true)),
    };
    let slot = value(AdmissionValueSource::Slot(SlotRef::parse("a.v").unwrap()));
    let output = SuccessfulJsonOutput::new(BTreeMap::from([(name("v"), json(r#"{"ok":true}"#))]));
    let resolved = Disposition::Resolved;
    assert!(observed_condition_holds(
        &slot,
        resolved,
        Some(&output),
        None
    ));
    let empty = SuccessfulJsonOutput::new(BTreeMap::new());
    assert!(!observed_condition_holds(
        &slot,
        resolved,
        Some(&empty),
        None
    ));
    assert!(!observed_condition_holds(
        &slot,
        Disposition::ExecutionFailed,
        None,
        None
    ));
    assert!(!observed_condition_holds(
        &value(AdmissionValueSource::Invocation(name("v"))),
        resolved,
        Some(&output),
        None
    ));
    let disposition = |detail, attempt| AdmissionCondition::Disposition {
        producer: name("a"),
        disposition: Disposition::ExecutionFailed,
        detail,
        attempt,
    };
    let failed = durable_facts(
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(2)),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 2 }),
    );
    let failure = Disposition::ExecutionFailed;
    let exited = disposition(None, Some(RouteAttempt::Exited(2)));
    assert!(observed_condition_holds(
        &exited,
        failure,
        None,
        Some(&failed)
    ));
    assert!(
        !observed_condition_holds(&exited, failure, None, None),
        "an attempt test needs the governing WakingResult"
    );
    let detail = disposition(
        Some(RouteDetail {
            code: giwri_domain::DetailCode::NonzeroExit,
            evidence: Some(RouteDetailEvidence::ExitCode(2)),
        }),
        None,
    );
    assert!(observed_condition_holds(
        &detail,
        failure,
        None,
        Some(&failed)
    ));
    for unobserved in [
        disposition(None, None),
        AdmissionCondition::Exhausted(name("a")),
        AdmissionCondition::Outcome {
            producer: name("a"),
            any_of: BTreeSet::from([name("x")]),
        },
    ] {
        assert!(!observed_condition_holds(
            &unobserved,
            failure,
            None,
            Some(&failed)
        ));
    }
}
