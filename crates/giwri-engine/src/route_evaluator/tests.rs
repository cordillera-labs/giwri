use super::*;
use crate::{
    AttemptOutcome, CleanupOutcome, DispositionDetail, EvidenceRetention, SecretDeliveryProvenance,
    StdioFacts, TerminalClassification, WakingResult,
};
use giwri_domain::{
    ActivationId, ClockQuality, ObservationDuration, ObservationTimestamp, RecordId, RecordKind,
    WakingId,
};
use giwri_grammar::ValueSource;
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
        Ok(RouteDecisionMatch::Rules(rules)) if rules.len() == 1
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
        Ok(RouteDecisionMatch::Fallback(_))
    ));

    let ordinary_only = rules("[{ when = { output = 'choice', eq = 'go' }, to = ['report'] }]");
    assert_eq!(
        evaluate_route(
            &ordinary_only,
            inputs(&terminal, None, Some(&nonmatching_output), &values),
        )
        .unwrap()
        .decision_match(&ordinary_only),
        Ok(RouteDecisionMatch::NoMatch)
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
        r#"[{ when = { disposition = "resolved", value = "invocation.tier", eq = "gold" }, to = ["left"] }, { when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["right", "shared"] }]"#,
    );
    let b = rules(
        r#"[{ when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["right", "shared"] }, { when = { disposition = "resolved", value = "invocation.tier", eq = "gold" }, to = ["left"] }]"#,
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
        r#"[{ when = { disposition = "execution_failed", attempt = { kind = "exited", code = 2 } }, to = ["two"] }, { when = { disposition = "execution_failed", attempt = { kind = "exited", code = 3 } }, to = ["three"] }]"#,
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
        r#"[{ when = { output = "assessment.score", ge = 80 }, to = ["publish"] }, { when = { disposition = "resolved", value = "review.result.verdict", eq = "accept" }, to = ["advance"] }, { when = { output = "assessment.passed", eq = true }, to = ["report"] }]"#,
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
    assert!(result.matched_rule_indices().is_empty());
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
        r#"[{ when = { disposition = "resolved", value = "visit.number", lt = 4 }, to = ["lt"] }, { when = { disposition = "resolved", value = "visit.number", le = 3 }, to = ["le"] }, { when = { disposition = "resolved", value = "visit.number", gt = 2 }, to = ["gt"] }, { when = { disposition = "resolved", value = "visit.number", ge = 3 }, to = ["ge"] }, { when = { disposition = "resolved", value = "invocation.tier", in = ["gold", "silver"] }, to = ["in"] }]"#,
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
        r#"[{ when = { disposition = "resolved", value = "invocation.mode", eq = "safe" }, to = ["safe"] }]"#,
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
        r#"[{ when = { disposition = "resolved", attempt = { kind = "exited", code = 0 } }, to = ["next"] }]"#,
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
        r#"[{ when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = ["next"] }]"#,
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
    assert!(result.matched_rule_indices().is_empty());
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
