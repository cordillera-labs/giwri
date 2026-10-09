use super::*;
use crate::content_substrate::open_content_substrate;

#[test]
fn traversal_error_mapping_covers_each_scheduler_failure_family() {
    let name = || Name::new("entry").unwrap();
    let errors = vec![
        TraversalError::UndeclaredEntry(name()),
        TraversalError::NoEntrySelected(std::collections::BTreeSet::from([name()])),
        TraversalError::UndecidableProducer(name()),
        TraversalError::UnsupportedExecution(giwri_engine::UnsupportedExecution::Route(name())),
        TraversalError::Unorderable(std::collections::BTreeSet::from([name()])),
        TraversalError::ResumeOriginMismatch(name()),
        TraversalError::ResumeDispositionMismatch(name()),
        TraversalError::UnknownPriorActivation(name()),
        TraversalError::RouteDecisionUnavailable(name()),
        TraversalError::DecisionCountMismatch {
            expected: 2,
            actual: 1,
        },
        TraversalError::DecisionCompletionUnavailable,
        TraversalError::UnexpectedDecisionCompletion(ActivationId::generate()),
        TraversalError::LoopVisitUnavailable(name()),
        TraversalError::InvalidRouteTargets {
            summon: name(),
            targets: std::collections::BTreeSet::from([Name::new("missing").unwrap()]),
        },
        TraversalError::Decision(ExecError::new(
            "scheduler",
            ExecErrorKind::ExecutionProvenance("fixture refusal".to_owned()),
        )),
    ];

    for error in errors {
        assert!(!traversal_error_to_giwri(error).to_string().is_empty());
    }
}

/// The project root, opened and held, for the tests that call the anchored
/// entry points directly.
///
/// Production opens this once at project resolution and threads it; a test
/// that starts from a fixture directory has to do the same thing, and does
/// it here rather than fifteen times.
fn held(root: &Path) -> ProjectAnchor {
    ProjectAnchor::open(root).expect("a fixture project root opens")
}

fn with_engine<R>(
    ritual_text: &str,
    exercise: impl FnOnce(&mut Engine<'_, '_, AnySandbox>) -> R,
) -> R {
    let project = TempDir::new().unwrap();
    let anchor = held(project.path());
    let config = ProjectConfig::parse(
        r#"
giwri_schema = "0.5.1"
[project]
id = "01920000-0000-7000-8000-000000000001"
name = "engine-fixture"
[capture]
include = []
"#,
    )
    .unwrap();
    let graph = crate::document_loading::load_text(ritual_text.to_owned())
        .unwrap()
        .graph;
    let selected = graph.ritual().entries.clone();
    let invocation_values = resolve_invocation_arguments(&graph, &[]).unwrap();
    let effective = EffectiveConfigurationSnapshot::with_invocation_values(
        &selected,
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        &invocation_values,
    );

    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(&project.path(), &observation).expect("the test store opens");
    let registry =
        DurableRecordRegistry::observed_by_with_content_index(content.clone(), observation, &index);
    let cache = MaterializationCache::under_anchored(&anchor);
    let sandbox = AnySandbox::None(Unsandboxed::new());
    let executor_instance = ExecutorInstanceId::generate();
    let executor = std::sync::Arc::new(Executor::new(
        content.as_ref(),
        &registry,
        &sandbox,
        &cache,
        project.path().join(".giwri/engine-fixture"),
        executor_instance,
    ));
    let capture = RecordId::generate(RecordKind::Capture);
    let tree = ContentDigest::compute(DigestDomain::Tree, b"engine fixture tree");
    let graph_instance = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"engine fixture definition"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"engine fixture ritual"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"engine fixture graph"),
        effective.digest(),
        capture,
        tree,
        giwri_engine::GraphInstanceSource::ExternalLocalPath(PathBuf::from("/fixture/ritual.toml")),
        ObservationTimestamp::observe(ClockQuality::Unknown),
        "test",
        "0.1.0",
        None,
    )
    .unwrap();
    let continuation = ExecutionContinuationId::generate();
    let continuation_record = ExecutionContinuationRecord::root(
        RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid()).unwrap(),
        graph_instance.id(),
    )
    .unwrap();
    let invocation_record = InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &graph_instance,
        &continuation_record,
        &effective,
    )
    .unwrap();
    let admission = AdmissionCapture {
        observation: capture,
        tree,
        warnings: Vec::new(),
    };
    let (completion_sender, completion_receiver) = std::sync::mpsc::channel();
    let mut engine = Engine {
        graph: &graph,
        executor,
        continuation,
        continuation_record: &continuation_record,
        invocation_values: &invocation_values,
        invocation_record: Some(&invocation_record),
        graph_instance: graph_instance.id(),
        graph_instance_record: &graph_instance,
        prior_activations: BTreeSet::new(),
        prior_inputs: BTreeMap::new(),
        retry_coordinates: BTreeMap::new(),
        resolutions: BTreeMap::new(),
        activation_resolutions: BTreeMap::new(),
        activation_by_summon_scope: BTreeMap::new(),
        scoped_prior_activations: BTreeMap::new(),
        recorded_loop_visits: Vec::new(),
        prior_next_loop_visits: BTreeMap::new(),
        activation_records: BTreeMap::new(),
        activation_visits: BTreeMap::new(),
        activation_fork_roots: HashMap::new(),
        route_sources: BTreeMap::new(),
        prior_route_targets: BTreeMap::new(),
        route_decisions_by_activation: BTreeMap::new(),
        obligations_by_source_and_target: BTreeMap::new(),
        obligation_cohorts: HashMap::new(),
        obligation_fork_roots: HashMap::new(),
        captures: BTreeMap::new(),
        content: content.as_ref(),
        registry: &registry,
        project_root: project.path(),
        anchor: &anchor,
        config: &config,
        cache: &cache,
        executor_instance,
        admission,
        events: None,
        max_in_flight: 1,
        completion_sender,
        completion_receiver,
        pending_workers: 0,
        diagnostics: BTreeMap::new(),
        boundaries: BTreeMap::new(),
    };
    exercise(&mut engine)
}

fn activation_record_with_obligations(obligations: Vec<RecordId>) -> ActivationRecord {
    let summon = Name::new("review").unwrap();
    let ritual = crate::document_loading::load_text(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "activation-projection"
entries = ["review"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.review]
command = ["true"]
"#
        .to_owned(),
    )
    .unwrap()
    .graph;
    let mut decider = ScheduledOrigins::default();
    giwri_engine::traverse(&ritual, &BTreeSet::new(), &mut decider).unwrap();
    let context = decider.contexts[&summon]
        .clone()
        .with_obligations(obligations)
        .unwrap();
    ActivationRecord::new(&context, ExecutionContinuationId::generate())
}

#[test]
fn source_resolution_uses_the_legacy_prior_activation_projection_as_a_fallback() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "source-resolution-fallback"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let producer = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                Vec::new(),
            );
            engine
                .activation_by_summon_scope
                .insert((producer.clone(), None), activation);
            engine.prior_activations.insert(activation);
            engine
                .resolutions
                .insert(producer.clone(), resolution.clone());

            assert_eq!(
                engine
                    .resolution_for_source(&producer, None)
                    .map(ActivationResolution::id),
                Some(resolution.id())
            );
        },
    );
}

#[test]
fn next_loop_carries_refuses_missing_resolution_or_output_slot() {
    with_engine(
        include_str!("../../../../examples/bounded-review/ritual.toml"),
        |engine| {
            let entry = Name::new("review").unwrap();
            let carry_name = Name::new("plan").unwrap();
            let tree = engine.graph_instance_record.admission_tree();
            let prior = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                entry.clone(),
                3,
                vec![giwri_engine::LoopCarryValueReference::new(
                    carry_name.clone(),
                    tree,
                    giwri_engine::LoopCarryOrigin::first(
                        giwri_engine::LoopCarryValueOrigin::ProjectCapture {
                            graph_instance: engine.graph_instance,
                            capture: engine.graph_instance_record.admission_capture(),
                        },
                    ),
                )],
            )
            .unwrap();

            assert!(engine.next_loop_carries(&entry, &prior).is_err());

            let producer = Name::new("fold").unwrap();
            let activation = ActivationId::generate();
            engine.activation_by_summon_scope.insert(
                (producer, Some(*prior.id().as_uuid().as_bytes())),
                activation,
            );
            engine.activation_resolutions.insert(
                activation,
                ActivationResolution::new(
                    RecordId::generate(RecordKind::ActivationResolution),
                    activation,
                    giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                    Vec::new(),
                ),
            );

            assert!(engine.next_loop_carries(&entry, &prior).is_err());
        },
    );
}

#[test]
fn visit_typed_carries_refuse_missing_declarations_references_and_invalid_json() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-carry-refusals"
entries = ["review"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
carry.state = { kind = "json", shape = { type = "integer", min = 1, max = 5 }, first = "invocation.rounds", next = "fold.state" }
route = [
  { when = { disposition = "resolved", value = "visit.number", lt = 2 }, to = ["fold"] },
  { when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = [] },
]
[ritual.summon.fold]
command = ["true"]
after = ["review"]
policy.resolved = ["review"]
slots.state = { path = "/state.json", kind = "json", shape = { type = "integer", min = 1, max = 5 } }
"#,
        |engine| {
            let entry = Name::new("review").unwrap();
            let prior = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                entry.clone(),
                2,
                Vec::new(),
            )
            .unwrap();
            let source = giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("state").unwrap(),
            ));

            let unknown_entry = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                Name::new("unknown").unwrap(),
                2,
                Vec::new(),
            )
            .unwrap();
            assert!(
                engine
                    .verified_visit_typed_value(
                        &giwri_grammar::ValueSource::Visit(giwri_grammar::VisitValue::Carry(
                            Name::new("absent").unwrap()
                        ),),
                        &unknown_entry,
                        &giwri_grammar::VisitValue::Carry(Name::new("absent").unwrap()),
                    )
                    .is_err()
            );
            assert!(
                engine
                    .verified_visit_typed_value(
                        &source,
                        &prior,
                        &giwri_grammar::VisitValue::Carry(Name::new("state").unwrap()),
                    )
                    .is_err()
            );

            let next_visit = |digest| {
                giwri_engine::LoopVisitRecord::next(
                    RecordId::generate(RecordKind::LoopVisit),
                    &prior,
                    RecordId::generate(RecordKind::RouteDecision),
                    vec![giwri_engine::LoopCarryValueReference::new(
                        Name::new("state").unwrap(),
                        digest,
                        giwri_engine::LoopCarryOrigin::next(
                            giwri_engine::LoopCarryValueOrigin::ActivationResolution {
                                resolution: RecordId::generate(RecordKind::ActivationResolution),
                                slot: Name::new("state").unwrap(),
                                visit: prior.id(),
                            },
                        ),
                    )],
                )
                .unwrap()
            };
            let absent = ContentDigest::compute(DigestDomain::JsonValue, b"absent carry value");
            assert!(
                engine
                    .verified_visit_typed_value(
                        &source,
                        &next_visit(absent),
                        &giwri_grammar::VisitValue::Carry(Name::new("state").unwrap()),
                    )
                    .is_err()
            );

            let malformed = engine
                .content
                .preserve(DigestDomain::JsonValue, b"not JSON")
                .unwrap()
                .digest();
            assert!(
                engine
                    .verified_visit_typed_value(
                        &source,
                        &next_visit(malformed),
                        &giwri_grammar::VisitValue::Carry(Name::new("state").unwrap()),
                    )
                    .is_err()
            );

            let wrong_domain = engine
                .content
                .preserve(DigestDomain::CollectionValue, b"[]")
                .unwrap()
                .digest();
            assert!(
                engine
                    .verified_visit_typed_value(
                        &source,
                        &next_visit(wrong_domain),
                        &giwri_grammar::VisitValue::Carry(Name::new("state").unwrap()),
                    )
                    .is_err()
            );

            let noncanonical = engine
                .content
                .preserve(DigestDomain::JsonValue, b"{ \"value\": 2 }")
                .unwrap()
                .digest();
            assert!(
                engine
                    .verified_visit_typed_value(
                        &source,
                        &next_visit(noncanonical),
                        &giwri_grammar::VisitValue::Carry(Name::new("state").unwrap()),
                    )
                    .is_err()
            );
        },
    );
}

#[test]
fn semantic_route_values_fail_closed_on_missing_scope_source_content_and_json() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "semantic-route-value-errors"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let invocation_source = SemanticValueSource::Invocation(Name::new("missing").unwrap());
            assert!(
                engine
                    .semantic_route_value(&invocation_source, None)
                    .is_err()
            );

            let visit_source = SemanticValueSource::Visit(giwri_grammar::VisitValue::Number);
            assert!(engine.semantic_route_value(&visit_source, None).is_err());

            let producer = Name::new("build").unwrap();
            let slot = Name::new("score").unwrap();
            let resolution_source = SemanticValueSource::Resolution(
                giwri_grammar::SlotRef::parse("build.score").unwrap(),
            );
            assert!(
                engine
                    .semantic_route_value(&resolution_source, None)
                    .is_err()
            );

            let visit = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                producer.clone(),
                1,
                Vec::new(),
            )
            .unwrap();
            assert!(
                engine
                    .semantic_route_value(&resolution_source, Some(&visit))
                    .is_err()
            );

            let activation = ActivationId::generate();
            engine
                .activation_by_summon_scope
                .insert((producer.clone(), None), activation);
            let absent = ContentDigest::compute(DigestDomain::JsonValue, b"absent route value");
            engine.activation_resolutions.insert(
                activation,
                ActivationResolution::new(
                    RecordId::generate(RecordKind::ActivationResolution),
                    activation,
                    giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                    vec![giwri_engine::SlotCandidate::new(
                        slot.clone(),
                        SlotKind::Json,
                        absent,
                    )],
                ),
            );
            assert!(
                engine
                    .semantic_route_value(&resolution_source, None)
                    .is_err()
            );

            let malformed = engine
                .content
                .preserve(DigestDomain::JsonValue, b"not json")
                .unwrap()
                .digest();
            engine.activation_resolutions.insert(
                activation,
                ActivationResolution::new(
                    RecordId::generate(RecordKind::ActivationResolution),
                    activation,
                    giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                    vec![giwri_engine::SlotCandidate::new(
                        slot,
                        SlotKind::Json,
                        malformed,
                    )],
                ),
            );
            assert!(
                engine
                    .semantic_route_value(&resolution_source, None)
                    .is_err()
            );
        },
    );
}

#[test]
fn route_preparation_reads_a_successful_upstream_resolution() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "route-upstream-resolution"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
slots.score = { path = "/out/score.json", kind = "json", shape = { type = "integer", min = 0, max = 9 } }
policy.resolved = ["decide"]
[ritual.summon.decide]
command = ["true"]
after = ["build"]
input = [{ from = "build.score", target = "/in/score.json", access = "read" }]
route = [{ when = { disposition = "resolved", value = "build.score", eq = 5 }, to = ["finish"] }]
[ritual.summon.finish]
command = ["true"]
after = ["decide"]
"#,
        |engine| {
            let producer = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let slot = Name::new("score").unwrap();
            let value = CanonicalJson::integer(5);
            let digest = engine
                .content
                .preserve(DigestDomain::JsonValue, &value.to_canonical_bytes())
                .unwrap()
                .digest();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                vec![giwri_engine::SlotCandidate::new(
                    slot,
                    SlotKind::Json,
                    digest,
                )],
            );
            engine
                .activation_by_summon_scope
                .insert((producer.clone(), None), activation);
            engine
                .activation_resolutions
                .insert(activation, resolution.clone());

            let source = RouteSourceFacts {
                fate: ActivationFate::Resolved(resolution),
                disposition: Disposition::Resolved,
                classification: Some(TerminalClassification::resolved()),
                waking_result: None,
                input_conflict: None,
            };
            let decide = Name::new("decide").unwrap();
            let rules = engine.graph.policy(&decide).unwrap().route().unwrap();
            let prepared = engine
                .prepare_route_facts(&decide, &source, rules, None)
                .unwrap();
            assert_eq!(
                prepared
                    .semantic_values
                    .get(&SemanticValueSource::Resolution(
                        giwri_grammar::SlotRef::parse("build.score").unwrap()
                    )),
                Some(&value)
            );

            let missing_content = ContentDigest::compute(
                DigestDomain::JsonValue,
                b"route source content removed after resolution",
            );
            let unavailable = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                vec![giwri_engine::SlotCandidate::new(
                    Name::new("score").unwrap(),
                    SlotKind::Json,
                    missing_content,
                )],
            );
            engine
                .activation_resolutions
                .insert(activation, unavailable.clone());
            let unavailable_source = RouteSourceFacts {
                fate: ActivationFate::Resolved(unavailable),
                disposition: Disposition::Resolved,
                classification: Some(TerminalClassification::resolved()),
                waking_result: None,
                input_conflict: None,
            };
            let visit = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                producer.clone(),
                1,
                Vec::new(),
            )
            .unwrap();
            engine.activation_by_summon_scope.insert(
                (producer, Some(*visit.id().as_uuid().as_bytes())),
                activation,
            );
            assert!(
                engine
                    .prepare_route_facts(&decide, &unavailable_source, rules, Some(&visit))
                    .is_err()
            );
        },
    );
}

#[test]
fn typed_recorded_input_materialization_maps_unavailable_content() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-input-materialization-error"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.label]
kind = "json"
shape = { type = "string", max_bytes = 32 }
default = "fixture"
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.label", target = "/in/label.json", access = "read" }]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let summon = &engine.graph.ritual().summons[&name];
            let prepared = engine
                .prepare_typed_inputs_for_activation(ActivationId::generate(), &name, summon)
                .expect("the typed invocation input has a durable descriptor");
            let digest = prepared.provenance()[0].semantic_content();
            let object = engine
                .project_root
                .join(".giwri/store/objects")
                .join(giwri_store::physical_identity(&digest).as_str());
            std::fs::remove_file(object).expect("remove only this fixture's exact CAS object");

            assert!(
                materialize_recorded_inputs_for_summon(
                    &name,
                    engine.content,
                    prepared.provenance(),
                )
                .is_err()
            );
        },
    );
}

#[test]
fn branch_reconstruction_mapping_reports_an_unknown_continuation() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "branch-reconstruction-error"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let location = Path::new("ritual.toml");
            let error = reconstruct_branch_for_awaken(
                location,
                engine.content,
                engine.registry,
                ExecutionContinuationId::generate(),
            )
            .expect_err("an unregistered continuation cannot be reconstructed");
            assert!(error.to_string().contains("ritual.toml"));
        },
    );
}

#[test]
fn route_detail_projection_uses_each_available_terminal_source() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "route-detail-source-projection"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let details = [
                giwri_grammar::RouteDetail {
                    code: giwri_domain::DetailCode::NonzeroExit,
                    evidence: Some(giwri_grammar::RouteDetailEvidence::ExitCode(1)),
                },
                giwri_grammar::RouteDetail {
                    code: giwri_domain::DetailCode::Signalled,
                    evidence: Some(giwri_grammar::RouteDetailEvidence::Signal(9)),
                },
                giwri_grammar::RouteDetail {
                    code: giwri_domain::DetailCode::SlotMissing,
                    evidence: Some(giwri_grammar::RouteDetailEvidence::Slot(
                        Name::new("result").unwrap(),
                    )),
                },
            ];
            let rules = giwri_grammar::RouteRules(
                details
                    .iter()
                    .map(|detail| giwri_grammar::RouteRule {
                        when: RouteWhen::Classified {
                            disposition: Disposition::ExecutionFailed,
                            test: ClassifiedTest::Detail(detail.clone()),
                        },
                        targets: BTreeSet::new(),
                    })
                    .collect(),
            );
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                ActivationId::generate(),
                Disposition::ExecutionFailed,
            );
            let conflict = RecordId::generate(RecordKind::InputConflict);
            let conflicted = RouteSourceFacts {
                fate: ActivationFate::Terminal(terminal.clone()),
                disposition: Disposition::ExecutionFailed,
                classification: Some(TerminalClassification::detailed(
                    DispositionDetail::signalled(9),
                )),
                waking_result: None,
                input_conflict: Some(conflict),
            };
            let prepared = engine
                .prepare_route_facts(&name, &conflicted, &rules, None)
                .expect("a recorded input conflict identifies the typed terminal detail");
            assert!(
                prepared
                    .evaluated_facts
                    .contains(&EvaluatedRouteFact::TerminalDetail {
                        source: conflict,
                        member: Some(RouteDetailEvidenceMember::ExitCode),
                    })
            );
            assert!(
                prepared
                    .evaluated_facts
                    .contains(&EvaluatedRouteFact::TerminalDetail {
                        source: conflict,
                        member: Some(RouteDetailEvidenceMember::Signal),
                    })
            );
            assert!(
                prepared
                    .evaluated_facts
                    .contains(&EvaluatedRouteFact::TerminalDetail {
                        source: conflict,
                        member: Some(RouteDetailEvidenceMember::Slot),
                    })
            );

            let skipped = RouteSourceFacts {
                fate: ActivationFate::Terminal(TerminalDisposition::new(
                    RecordId::generate(RecordKind::TerminalDisposition),
                    ActivationId::generate(),
                    Disposition::Skipped,
                )),
                disposition: Disposition::Skipped,
                classification: None,
                waking_result: None,
                input_conflict: None,
            };
            let skipped_fate = skipped.fate.id();
            let skipped_rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
                when: RouteWhen::Classified {
                    disposition: Disposition::Skipped,
                    test: ClassifiedTest::Detail(details[0].clone()),
                },
                targets: BTreeSet::new(),
            }]);
            let prepared = engine
                .prepare_route_facts(&name, &skipped, &skipped_rules, None)
                .expect("a skipped activation uses its own TerminalDisposition as the source");
            assert!(
                prepared
                    .evaluated_facts
                    .contains(&EvaluatedRouteFact::TerminalDetail {
                        source: skipped_fate,
                        member: Some(RouteDetailEvidenceMember::ExitCode),
                    })
            );
            assert!(
                engine
                    .successful_route_output(&name, &skipped)
                    .expect("a non-resolved fate has no successful output")
                    .is_none()
            );

            let untyped_failure = RouteSourceFacts {
                fate: ActivationFate::Terminal(terminal),
                disposition: Disposition::ExecutionFailed,
                classification: Some(TerminalClassification::detailed(
                    DispositionDetail::signalled(9),
                )),
                waking_result: None,
                input_conflict: None,
            };
            assert!(
                engine
                    .prepare_route_facts(&name, &untyped_failure, &rules, None)
                    .is_err()
            );
        },
    );
}

#[test]
fn route_attempt_predicates_refuse_a_terminal_source_without_a_waking_result() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "attempt-route-without-waking"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
route = [
  { when = { disposition = "execution_failed", attempt = { kind = "exited", code = 2 } }, to = [] },
  { when = "otherwise", to = [] },
]
"#,
        |engine| {
            let build = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let disposition = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                Disposition::ExecutionFailed,
            );
            let source = RouteSourceFacts {
                fate: ActivationFate::Terminal(disposition),
                disposition: Disposition::ExecutionFailed,
                classification: None,
                waking_result: None,
                input_conflict: None,
            };

            let error = engine
                .route_targets_for(&build, activation, &source)
                .expect_err("an attempt predicate cannot invent a missing WakingResult");
            assert!(matches!(
                error.kind(),
                ExecErrorKind::ExecutionProvenance(detail)
                    if detail.contains("no governing WakingResult")
            ));
        },
    );
}

#[test]
fn route_admission_refuses_missing_activation_and_invalid_waking_reference() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "route-admission-errors"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                Vec::new(),
            );
            let source = RouteSourceFacts {
                fate: ActivationFate::Resolved(resolution),
                disposition: Disposition::Resolved,
                classification: Some(TerminalClassification::resolved()),
                waking_result: None,
                input_conflict: None,
            };
            let requested = BTreeSet::new();
            let matching = RouteDecisionMatch::PolicyDisposition {
                disposition: Disposition::Resolved,
                targets: Vec::new(),
            };

            assert!(
                engine
                    .admit_route_selection(
                        &name,
                        activation,
                        &source,
                        matching.clone(),
                        &requested,
                        Vec::new(),
                        None,
                    )
                    .is_err()
            );

            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &BTreeSet::new(), &mut scheduler).unwrap();
            let context = scheduler.contexts[&name].clone();
            let activation = context.activation();
            let activation_record = ActivationRecord::new(&context, engine.continuation);
            engine
                .activation_records
                .insert(activation, activation_record);
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                Vec::new(),
            );
            let source = RouteSourceFacts {
                fate: ActivationFate::Resolved(resolution),
                disposition: Disposition::Resolved,
                classification: Some(TerminalClassification::resolved()),
                waking_result: None,
                input_conflict: None,
            };
            assert!(
                engine
                    .admit_route_selection(
                        &name,
                        activation,
                        &source,
                        matching,
                        &requested,
                        Vec::new(),
                        Some(RecordId::generate(RecordKind::Capture)),
                    )
                    .is_err()
            );
        },
    );
}

#[test]
fn json_slot_projection_refuses_missing_content_after_a_resolved_producer() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "missing-json-slot-content"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
slots.value = { path = "/out/value.json", kind = "json" }
[ritual.summon.consume]
command = ["true"]
after = ["build"]
input = [{ from = "build.value", target = "/in/value.json", access = "read" }]
"#,
        |engine| {
            let producer = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                vec![giwri_engine::SlotCandidate::new(
                    Name::new("value").unwrap(),
                    SlotKind::Json,
                    ContentDigest::compute(DigestDomain::JsonValue, b"missing JSON bytes"),
                )],
            );
            engine
                .activation_by_summon_scope
                .insert((producer.clone(), None), activation);
            engine.activation_resolutions.insert(activation, resolution);
            assert!(
                engine
                    .produced_value(
                        &Name::new("consume").unwrap(),
                        &giwri_grammar::SlotRef::parse("build.value").unwrap(),
                        None,
                    )
                    .is_err()
            );
        },
    );
}

#[test]
fn decide_inner_locates_executor_setup_failure() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "executor-setup-failure"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let workspace_root = engine.project_root.join(".giwri/engine-fixture");
            std::fs::write(&workspace_root, b"blocks workspace directory creation").unwrap();
            assert!(
                engine
                    .decide_inner(&Name::new("build").unwrap(), ActivationId::generate())
                    .is_err()
            );
            engine.max_in_flight = 2;
            assert!(
                engine
                    .decide_batch(&[(Name::new("build").unwrap(), ActivationId::generate())])
                    .is_err()
            );
        },
    );
}

#[test]
fn prepare_refuses_typed_descriptors_that_disagree_with_the_summon_contract() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-descriptor-mismatch"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.settings]
kind = "json"
default = { enabled = true }
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.settings", target = "/in/settings.json", access = "read" }]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let empty = match resolve_inputs(engine.content, activation, &[], None).unwrap() {
                Resolution::Coherent(set) => set.in_continuation(engine.continuation),
                Resolution::Conflicted(_) => panic!("no external inputs cannot conflict"),
            };
            engine.prior_inputs.insert(activation, empty);

            let error = engine
                .prepare_inner(&name, activation)
                .err()
                .expect("the resolved set must carry its declared invocation descriptor");

            assert!(error.to_string().contains("typed descriptors do not match"));
        },
    );
}

#[test]
fn prepare_refuses_a_typed_invocation_record_from_another_graph_instance() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-invocation-instance-mismatch"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.settings]
kind = "json"
default = { enabled = true }
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.settings", target = "/in/settings.json", access = "read" }]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let summon = &engine.graph.ritual().summons[&name];
            let prepared = engine
                .prepare_typed_inputs_for_activation(activation, &name, summon)
                .expect("the default invocation input is well typed");
            let set = match resolve_inputs(engine.content, activation, &[], None).unwrap() {
                Resolution::Coherent(set) => set
                    .with_typed_deliveries(prepared.provenance().to_vec())
                    .in_continuation(engine.continuation),
                Resolution::Conflicted(_) => panic!("no external inputs cannot conflict"),
            };
            engine.prior_inputs.insert(activation, set);
            engine.graph_instance = RecordId::generate(RecordKind::GraphInstance);

            let error = engine
                .prepare_inner(&name, activation)
                .err()
                .expect("an invocation record cannot cross GraphInstance identity");

            assert!(error.to_string().contains("pinned invocation source"));
        },
    );
}

#[test]
fn prepare_reports_missing_cas_for_a_recorded_typed_invocation_value() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-invocation-cas-missing"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.settings]
kind = "json"
default = { enabled = true }
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.settings", target = "/in/settings.json", access = "read" }]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let summon = &engine.graph.ritual().summons[&name];
            let prepared = engine
                .prepare_typed_inputs_for_activation(activation, &name, summon)
                .expect("the default invocation input is well typed");
            let set = match resolve_inputs(engine.content, activation, &[], None).unwrap() {
                Resolution::Coherent(set) => set
                    .with_typed_deliveries(prepared.provenance().to_vec())
                    .in_continuation(engine.continuation),
                Resolution::Conflicted(_) => panic!("no external inputs cannot conflict"),
            };
            engine.prior_inputs.insert(activation, set);
            let objects = engine.project_root.join(".giwri/store/objects");
            std::fs::remove_dir_all(&objects).unwrap();
            std::fs::write(&objects, b"not an object directory").unwrap();

            let error = engine
                .prepare_inner(&name, activation)
                .err()
                .expect("materialization must refuse a typed value absent from the CAS");

            assert!(
                error
                    .to_string()
                    .contains("could not preserve typed input content"),
                "{error}"
            );
        },
    );
}

#[test]
fn prepare_refuses_a_visit_descriptor_not_owned_by_the_activation() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-visit-owner-mismatch"
entries = ["review"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
policy.resolved = ["fold"]
input = [{ from = "visit.number", env = "VISIT_NUMBER" }]
[ritual.summon.fold]
command = ["true"]
after = ["review"]
policy.resolved = ["review"]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 2 }
default = 2
"#,
        |engine| {
            let name = Name::new("review").unwrap();
            let activation = ActivationId::generate();
            let visit = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                name.clone(),
                2,
                Vec::new(),
            )
            .unwrap();
            engine.activation_visits.insert(activation, visit);
            let summon = &engine.graph.ritual().summons[&name];
            let prepared = engine
                .prepare_typed_inputs_for_activation(activation, &name, summon)
                .expect("the recorded visit number has the declared integer shape");
            let set = match resolve_inputs(engine.content, activation, &[], None).unwrap() {
                Resolution::Coherent(set) => set
                    .with_typed_deliveries(prepared.provenance().to_vec())
                    .in_continuation(engine.continuation),
                Resolution::Conflicted(_) => panic!("no external inputs cannot conflict"),
            };
            engine.prior_inputs.insert(activation, set);

            let error = engine
                .prepare_inner(&name, activation)
                .err()
                .expect("only the Activation record or prior lineage can claim its visit");

            assert!(
                error
                    .to_string()
                    .contains("does not match this Activation's LoopVisit")
            );
        },
    );
}

#[test]
fn input_conflicts_settle_immediately_through_decide_and_parallel_dispatch() {
    const CONFLICTING_INPUTS: &str = r#"
giwri_schema = "0.5.1"
[ritual]
name = "input-conflict-immediate"
entries = ["a", "b"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.a]
command = ["true"]
slots.result = { path = "/out.txt", kind = "file" }
policy.resolved = ["consume"]
[ritual.summon.b]
command = ["true"]
slots.result = { path = "/out.txt", kind = "file" }
policy.resolved = ["consume"]
[ritual.summon.consume]
command = ["true"]
input = [
  { from = "a.result", target = "/shared.txt", access = "read" },
  { from = "b.result", target = "/shared.txt", access = "read" },
]
"#;

    let seed_conflict = |engine: &mut Engine<'_, '_, AnySandbox>| {
        let consume = Name::new("consume").unwrap();
        for (producer_text, bytes) in [("a", b"a".as_slice()), ("b", b"b".as_slice())] {
            let producer = Name::new(producer_text).unwrap();
            let activation = ActivationId::generate();
            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                vec![giwri_engine::SlotCandidate::new(
                    Name::new("result").unwrap(),
                    SlotKind::File,
                    ContentDigest::compute(DigestDomain::FileContent, bytes),
                )],
            );
            engine
                .activation_by_summon_scope
                .insert((producer, None), activation);
            engine.activation_resolutions.insert(activation, resolution);
        }
        (consume, ActivationId::generate())
    };

    with_engine(CONFLICTING_INPUTS, |engine| {
        let (consume, activation) = seed_conflict(engine);
        let decided = engine
            .decide_inner(&consume, activation)
            .expect("contradictory immutable input values are an Activation outcome");
        assert_eq!(decided.disposition, Disposition::InputConflicted);
    });

    with_engine(CONFLICTING_INPUTS, |engine| {
        engine.max_in_flight = 2;
        let (consume, activation) = seed_conflict(engine);
        let dispatch = std::thread::scope(|scope| engine.dispatch(scope, &consume, activation))
            .expect("a conflicted Activation settles without dispatching a worker");
        assert!(matches!(
            dispatch,
            giwri_engine::DecisionDispatch::Settled(Disposition::InputConflicted)
        ));
    });
}

#[test]
fn settle_execution_projects_a_substituted_resolution_as_the_route_fate() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "substituted-route-fate"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let resolution = ActivationResolution::of_substitution(
                RecordId::generate(RecordKind::ActivationResolution),
                activation,
                RecordId::generate(RecordKind::ActivationResolution),
                Vec::new(),
            );
            let outcome = giwri_engine::ActivationOutcome::Substituted {
                decision: Box::new(giwri_engine::ReuseDecision::new(
                    RecordId::generate(RecordKind::ReuseDecision),
                    activation,
                    None,
                    giwri_engine::ReuseAnswer::Hit {
                        source: RecordId::generate(RecordKind::ActivationResolution),
                        witnesses: 1,
                    },
                )),
                resolution: resolution.clone(),
            };

            let decided = engine
                .settle_execution(&name, activation, &outcome)
                .expect("substitution settles without a physical attempt");

            assert_eq!(decided.disposition, Disposition::Resolved);
            assert!(
                engine
                    .route_sources
                    .get(&activation)
                    .is_some_and(|source| source.fate.resolution() == Some(&resolution))
            );
        },
    );
}

#[test]
fn typed_visit_preflight_locates_a_missing_carried_value() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-visit-preflight-error"
entries = ["review"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 2
[ritual.summon.review]
command = ["true"]
max_visits = { from = "invocation.rounds" }
carry.state = { kind = "json", shape = { type = "integer", min = 1, max = 5 }, first = "invocation.rounds", next = "fold.state" }
input = [{ from = "visit.state", env = "STATE" }]
route = [
  { when = { disposition = "resolved", value = "visit.number", lt = 2 }, to = ["fold"] },
  { when = { disposition = "resolved", value = "visit.number", ge = 2 }, to = [] },
]
[ritual.summon.fold]
command = ["true"]
after = ["review"]
policy.resolved = ["review"]
slots.state = { path = "/state.json", kind = "json", shape = { type = "integer", min = 1, max = 5 } }
"#,
        |engine| {
            let activation = ActivationId::generate();
            let visit = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                Name::new("review").unwrap(),
                2,
                Vec::new(),
            )
            .unwrap();
            engine.activation_visits.insert(activation, visit);
            let name = Name::new("review").unwrap();
            assert!(
                engine
                    .prepare_typed_inputs_for_activation(
                        activation,
                        &name,
                        &engine.graph.ritual().summons[&name],
                    )
                    .is_err()
            );
        },
    );
}

#[test]
fn typed_input_preflight_reserves_environment_delivered_secret_names() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-secret-reservation"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
secrets = [
  { ref = "agent-token", env = "AGENT_TOKEN" },
  { ref = "upload-token", file = "upload-token" },
]
[ritual.argument.tier]
kind = "json"
shape = { type = "enum", values = ["high"] }
default = "high"
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.tier", env = "MODEL_TIER" }]
"#,
        |engine| {
            let name = Name::new("build").unwrap();
            engine
                .prepare_typed_inputs_for_activation(
                    ActivationId::generate(),
                    &name,
                    &engine.graph.ritual().summons[&name],
                )
                .expect("a distinct typed environment destination coexists with a secret");
        },
    );
}

#[test]
fn typed_preflight_does_not_claim_resolved_outputs_as_invocation_sources() {
    let source = giwri_grammar::ValueSource::parse("build.result").unwrap();
    assert_eq!(TypedPreflightSource::from_value_source(&source), None);
}

#[test]
fn carry_seed_projection_accepts_only_invocation_values_and_project_capture() {
    assert_eq!(
        FirstCarrySeed::from_source(&SemanticValueSource::Invocation(
            Name::new("rounds").unwrap()
        )),
        Some(FirstCarrySeed::Invocation(Name::new("rounds").unwrap()))
    );
    assert_eq!(
        FirstCarrySeed::from_source(&SemanticValueSource::Resolution(
            giwri_grammar::SlotRef::parse("project.capture").unwrap(),
        )),
        Some(FirstCarrySeed::ProjectCapture)
    );
    assert_eq!(
        FirstCarrySeed::from_source(&SemanticValueSource::Resolution(
            giwri_grammar::SlotRef::parse("build.result").unwrap(),
        )),
        None
    );
}

#[test]
fn typed_materialization_maps_a_local_cas_failure_to_input_resolution() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "typed-materialization-storage-error"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.settings]
kind = "json"
default = { enabled = true, round = 2 }
[ritual.summon.build]
command = ["true"]
input = [{ from = "invocation.settings", target = "/in/settings.json", access = "read" }]
"#,
        |engine| {
            let objects = engine.project_root.join(".giwri/store/objects");
            std::fs::remove_dir_all(&objects).unwrap();
            std::fs::write(&objects, b"not an object directory").unwrap();
            let name = Name::new("build").unwrap();
            assert!(
                engine
                    .prepare_typed_inputs_for_activation(
                        ActivationId::generate(),
                        &name,
                        &engine.graph.ritual().summons[&name],
                    )
                    .is_err()
            );
        },
    );
}

#[test]
fn eligible_join_branch_rejects_missing_path_evidence_and_accepts_retained_resolution() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "eligible-join-branch-evidence"
entries = ["left", "right"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["true"]
[ritual.summon.join]
command = ["true"]
after = ["left", "right"]
"#,
        |engine| {
            let selected =
                BTreeSet::from([Name::new("left").unwrap(), Name::new("right").unwrap()]);
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler).unwrap();
            let context = scheduler.contexts[&Name::new("join").unwrap()].clone();
            let edge = match context.origin() {
                giwri_engine::ActivationOrigin::IncomingEdges(edges) => &edges[0],
                giwri_engine::ActivationOrigin::Entry { .. } => panic!("join is not an entry"),
            };
            let source_activation = edge
                .source_activation()
                .expect("the join edge names its source Activation");
            let join = context.summon().clone();

            assert!(engine.eligible_join_branch(&context, edge, None).is_err());

            let obligation = RecordId::generate(RecordKind::EdgeObligation);
            engine
                .obligations_by_source_and_target
                .insert((source_activation, join.clone()), obligation);
            assert!(engine.eligible_join_branch(&context, edge, None).is_err());

            let cohort = RecordId::generate(RecordKind::RouteDecision);
            engine.obligation_cohorts.insert(obligation, Some(cohort));
            assert!(engine.eligible_join_branch(&context, edge, None).is_err());

            let fork_root = RecordId::generate(RecordKind::EdgeObligation);
            engine
                .obligation_fork_roots
                .insert(obligation, Some(fork_root));
            assert!(engine.eligible_join_branch(&context, edge, None).is_err());

            let source_context = &scheduler.contexts[edge.producer()];
            let source_record = ActivationRecord::new(source_context, engine.continuation);
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                source_activation,
                Disposition::ExecutionFailed,
            );
            let invalid_fate = giwri_engine::ActivationFate::Terminal(terminal);
            let decision = giwri_engine::RouteDecisionRecord::new(
                RecordId::generate(RecordKind::RouteDecision),
                &source_record,
                &invalid_fate,
                None,
                None,
                None,
                Vec::new(),
                giwri_engine::RouteDecisionMatch::NoMatch,
                Vec::new(),
                Vec::new(),
            )
            .expect("the synthetic terminal route decision is well formed");
            engine
                .route_decisions_by_activation
                .insert(source_activation, decision);
            assert!(engine.eligible_join_branch(&context, edge, None).is_err());
            engine
                .route_decisions_by_activation
                .remove(&source_activation);

            let resolution = ActivationResolution::new(
                RecordId::generate(RecordKind::ActivationResolution),
                source_activation,
                giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                Vec::new(),
            );
            engine
                .activation_resolutions
                .insert(source_activation, resolution.clone());
            let (actual_cohort, branch) = engine
                .eligible_join_branch(&context, edge, None)
                .expect("a retained resolution satisfies an admitted join path");
            assert_eq!(actual_cohort, cohort);
            assert_eq!(branch.join_obligation(), Some(obligation));
            assert_eq!(
                branch.evidence(),
                giwri_engine::JoinBranchEvidence::Satisfied {
                    fate: resolution.id()
                }
            );
        },
    );
}

#[test]
fn activation_visit_rejects_a_second_activation_for_the_same_unscoped_summon() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "duplicate-unscoped-activation"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let build = Name::new("build").unwrap();
            let mut first = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &BTreeSet::new(), &mut first).unwrap();
            let mut second = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &BTreeSet::new(), &mut second).unwrap();
            let first = first.contexts[&build].clone();
            let second = second.contexts[&build].clone();
            assert_ne!(first.activation(), second.activation());

            engine.visit(&first).unwrap();
            assert!(engine.visit(&second).is_err());
        },
    );
}

#[test]
fn activation_visit_rejects_competing_loop_visits_for_one_activation() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "duplicate-loop-visit"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let build = Name::new("build").unwrap();
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &BTreeSet::new(), &mut scheduler).unwrap();
            let context = scheduler.contexts[&build].clone();
            let first = giwri_engine::LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                build.clone(),
                2,
                Vec::new(),
            )
            .unwrap();
            let second = giwri_engine::LoopVisitRecord::next(
                RecordId::generate(RecordKind::LoopVisit),
                &first,
                RecordId::generate(RecordKind::RouteDecision),
                Vec::new(),
            )
            .unwrap();

            engine
                .visit(&context.clone().with_loop_visit(&first))
                .unwrap();
            assert!(engine.visit(&context.with_loop_visit(&second)).is_err());
        },
    );
}

#[test]
fn inactive_join_closure_requires_a_consistent_retained_cause() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "join-closure-cause"
entries = ["left", "right"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["true"]
[ritual.summon.join]
command = ["true"]
after = ["left", "right"]
"#,
        |engine| {
            let selected =
                BTreeSet::from([Name::new("left").unwrap(), Name::new("right").unwrap()]);
            let mut scheduler = ScheduledOrigins {
                failure: Some(Name::new("right").unwrap()),
                ..ScheduledOrigins::default()
            };
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler).unwrap();
            let join = scheduler.contexts[&Name::new("join").unwrap()].clone();
            let edge = match join.origin() {
                giwri_engine::ActivationOrigin::IncomingEdges(edges) => edges
                    .iter()
                    .find(|edge| edge.producer() == &Name::new("right").unwrap())
                    .unwrap(),
                giwri_engine::ActivationOrigin::Entry { .. } => panic!("join is not an entry"),
            };
            let source = edge.source_activation().unwrap();

            assert!(
                engine
                    .join_branch_closure("test", edge.producer(), source, join.summon())
                    .is_err()
            );

            let source_context = scheduler.contexts[edge.producer()].clone();
            let source_record = ActivationRecord::new(&source_context, engine.continuation);
            let disposition = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                source,
                Disposition::ExecutionFailed,
            );
            let fate = ActivationFate::Terminal(disposition.clone());
            let targets = vec![join.summon().clone()];
            let decision = RouteDecisionRecord::new(
                RecordId::generate(RecordKind::RouteDecision),
                &source_record,
                &fate,
                None,
                None,
                None,
                vec![EvaluatedRouteFact::Disposition {
                    fate: disposition.id(),
                }],
                RouteDecisionMatch::PolicyDisposition {
                    disposition: Disposition::ExecutionFailed,
                    targets: targets.clone(),
                },
                targets.clone(),
                targets,
            )
            .unwrap();
            engine
                .route_decisions_by_activation
                .insert(source, decision);
            assert!(
                engine
                    .join_branch_closure("test", edge.producer(), source, join.summon())
                    .is_err()
            );
        },
    );
}

#[test]
fn eligible_join_decision_rejects_a_malformed_fork_cohort_record() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "eligible-join-invalid-cohort"
entries = ["left", "right"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["true"]
[ritual.summon.join]
command = ["true"]
after = ["left", "right"]
"#,
        |engine| {
            let selected =
                BTreeSet::from([Name::new("left").unwrap(), Name::new("right").unwrap()]);
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler).unwrap();
            let mut context = scheduler.contexts[&Name::new("join").unwrap()].clone();
            let edges = match context.origin() {
                giwri_engine::ActivationOrigin::IncomingEdges(edges) => edges,
                giwri_engine::ActivationOrigin::Entry { .. } => panic!("join is not an entry"),
            };
            let activation = ActivationRecord::new(&context, engine.continuation);
            assert_eq!(
                engine
                    .eligible_join_decision(&context, &activation)
                    .unwrap(),
                None,
                "unobligated legacy fan-in is not a structured join"
            );
            let first_edge = &edges[0];
            let first_source = first_edge.source_activation().unwrap();
            engine.obligations_by_source_and_target.insert(
                (first_source, context.summon().clone()),
                RecordId::generate(RecordKind::EdgeObligation),
            );
            assert!(
                engine
                    .eligible_join_decision(&context, &activation)
                    .is_err()
            );
            engine.obligations_by_source_and_target.clear();

            let wrong_cohort = RecordId::generate(RecordKind::Capture);
            let mut obligations = Vec::new();
            for edge in edges {
                let source = edge.source_activation().unwrap();
                let obligation = RecordId::generate(RecordKind::EdgeObligation);
                let fork_root = RecordId::generate(RecordKind::EdgeObligation);
                engine
                    .obligations_by_source_and_target
                    .insert((source, context.summon().clone()), obligation);
                engine
                    .obligation_cohorts
                    .insert(obligation, Some(wrong_cohort));
                engine
                    .obligation_fork_roots
                    .insert(obligation, Some(fork_root));
                engine.activation_resolutions.insert(
                    source,
                    ActivationResolution::new(
                        RecordId::generate(RecordKind::ActivationResolution),
                        source,
                        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
                        Vec::new(),
                    ),
                );
                obligations.push(obligation);
            }
            engine.obligation_cohorts.insert(
                obligations[1],
                Some(RecordId::generate(RecordKind::RouteDecision)),
            );
            assert!(
                engine
                    .eligible_join_decision(&context, &activation)
                    .is_err()
            );
            engine
                .obligation_cohorts
                .insert(obligations[1], Some(wrong_cohort));
            context = context
                .with_obligations(canonical_obligation_ids(obligations))
                .unwrap();
            let activation = ActivationRecord::new(&context, engine.continuation);

            assert!(
                engine
                    .eligible_join_decision(&context, &activation)
                    .is_err()
            );
        },
    );
}

#[test]
fn activation_fork_projection_ignores_a_gather_edge_without_a_source_activation() {
    with_engine(
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"gather-fork-projection\"\n",
            "entries = [\"plain\", \"list\"]\ndefault-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "[ritual.summon.plain]\ncommand = [\"true\"]\n",
            "[ritual.summon.list]\ncommand = [\"ls\"]\n",
            "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
            "[ritual.expansion.each]\ntemplate = \"work\"\n",
            "collection = \"list.items\"\nkey = \"item_id\"\n",
            "item = { target = \"/item\", access = \"read\" }\n",
            "[ritual.summon.work]\ncommand = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"tree\" }\n",
            "[ritual.gather.results]\nexpansion = \"each\"\n",
            "member-slot = \"out\"\nslots.population = { kind = \"collection\" }\n",
            "[ritual.summon.report]\ncommand = [\"true\"]\n",
            "input = [{ from = \"results.population\", target = \"/population\", access = \"read\" }]\n",
        ),
        |engine| {
            let selected = BTreeSet::from([Name::new("plain").unwrap()]);
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler)
                .expect("an unselected Gather branch does not block the selected entry");
            let report = scheduler.contexts[&Name::new("report").unwrap()].clone();
            assert_eq!(engine.project_activation_fork_root(&report), None);
        },
    );
}

#[test]
fn activation_visit_refuses_conflicting_fork_identity_and_wrong_family_obligations() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "activation-visit-projection-errors"
entries = ["left", "right"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["true"]
[ritual.summon.join]
command = ["true"]
after = ["left", "right"]
"#,
        |engine| {
            let selected =
                BTreeSet::from([Name::new("left").unwrap(), Name::new("right").unwrap()]);
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler).unwrap();
            let left = scheduler.contexts[&Name::new("left").unwrap()].clone();
            engine.activation_fork_roots.insert(
                left.activation(),
                Some(RecordId::generate(RecordKind::EdgeObligation)),
            );
            assert!(engine.visit(&left).is_err());

            let join = scheduler.contexts[&Name::new("join").unwrap()].clone();
            let edges = match join.origin() {
                giwri_engine::ActivationOrigin::IncomingEdges(edges) => edges,
                giwri_engine::ActivationOrigin::Entry { .. } => panic!("join is not an entry"),
            };
            for edge in edges {
                engine.obligations_by_source_and_target.insert(
                    (edge.source_activation().unwrap(), join.summon().clone()),
                    RecordId::generate(RecordKind::Capture),
                );
            }
            assert!(engine.visit(&join).is_err());
        },
    );
}

#[test]
fn skipped_join_projection_refuses_missing_or_inconsistent_path_facts() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "skipped-join-projection"
entries = ["left", "right"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.left]
command = ["true"]
[ritual.summon.right]
command = ["false"]
[ritual.summon.join]
command = ["true"]
after = ["left", "right"]
"#,
        |engine| {
            let selected =
                BTreeSet::from([Name::new("left").unwrap(), Name::new("right").unwrap()]);
            let mut scheduler = ScheduledOrigins {
                failure: Some(Name::new("right").unwrap()),
                ..ScheduledOrigins::default()
            };
            giwri_engine::traverse(engine.graph, &selected, &mut scheduler).unwrap();
            let context = scheduler.contexts[&Name::new("join").unwrap()].clone();
            let edges = match context.origin() {
                giwri_engine::ActivationOrigin::IncomingEdges(edges) => edges,
                giwri_engine::ActivationOrigin::Entry { .. } => panic!("join is not an entry"),
            };
            let left = edges
                .iter()
                .find(|edge| edge.producer().as_str() == "left")
                .unwrap();
            let right = edges
                .iter()
                .find(|edge| edge.producer().as_str() == "right")
                .unwrap();
            assert!(left.activated());
            assert!(!right.activated());
            let left_activation = left.source_activation().unwrap();
            let right_activation = right.source_activation().unwrap();
            let left_root = RecordId::generate(RecordKind::EdgeObligation);
            let right_root = RecordId::generate(RecordKind::EdgeObligation);
            let cohort = RecordId::generate(RecordKind::RouteDecision);
            engine
                .activation_fork_roots
                .insert(left_activation, Some(left_root));
            engine
                .activation_fork_roots
                .insert(right_activation, Some(right_root));
            engine.obligation_cohorts.insert(left_root, Some(cohort));
            engine.obligation_cohorts.insert(right_root, Some(cohort));
            let join_obligation = RecordId::generate(RecordKind::EdgeObligation);
            engine
                .obligations_by_source_and_target
                .insert((left_activation, context.summon().clone()), join_obligation);
            engine
                .obligation_fork_roots
                .insert(join_obligation, Some(left_root));
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                right_activation,
                Disposition::ExecutionFailed,
            )
            .in_continuation(engine.continuation);
            engine.route_sources.insert(
                right_activation,
                RouteSourceFacts {
                    fate: ActivationFate::Terminal(terminal),
                    disposition: Disposition::ExecutionFailed,
                    classification: Some(TerminalClassification::detailed(
                        DispositionDetail::upstream_not_activated(),
                    )),
                    waking_result: None,
                    input_conflict: None,
                },
            );

            engine.activation_fork_roots.remove(&left_activation);
            engine.activation_fork_roots.remove(&right_activation);
            assert_eq!(
                engine.skipped_join_decision(&context).unwrap(),
                None,
                "legacy skipped fan-in without path tokens is not a structured join"
            );
            engine
                .activation_fork_roots
                .insert(left_activation, Some(left_root));
            engine
                .activation_fork_roots
                .insert(right_activation, Some(right_root));

            engine.activation_fork_roots.remove(&right_activation);
            assert!(engine.skipped_join_decision(&context).is_err());
            engine
                .activation_fork_roots
                .insert(right_activation, Some(right_root));

            engine.obligation_cohorts.remove(&right_root);
            assert!(engine.skipped_join_decision(&context).is_err());
            engine.obligation_cohorts.insert(right_root, Some(cohort));

            engine
                .obligations_by_source_and_target
                .remove(&(left_activation, context.summon().clone()));
            assert!(engine.skipped_join_decision(&context).is_err());
            engine
                .obligations_by_source_and_target
                .insert((left_activation, context.summon().clone()), join_obligation);

            engine.route_sources.remove(&right_activation);
            assert!(engine.skipped_join_decision(&context).is_err());
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                right_activation,
                Disposition::ExecutionFailed,
            )
            .in_continuation(engine.continuation);
            engine.route_sources.insert(
                right_activation,
                RouteSourceFacts {
                    fate: ActivationFate::Terminal(terminal),
                    disposition: Disposition::ExecutionFailed,
                    classification: Some(TerminalClassification::detailed(
                        DispositionDetail::upstream_not_activated(),
                    )),
                    waking_result: None,
                    input_conflict: None,
                },
            );

            engine
                .obligation_fork_roots
                .insert(join_obligation, Some(right_root));
            assert!(engine.skipped_join_decision(&context).is_err());
            engine
                .obligation_fork_roots
                .insert(join_obligation, Some(left_root));

            engine
                .obligation_cohorts
                .insert(left_root, Some(RecordId::generate(RecordKind::Capture)));
            assert!(engine.skipped_join_decision(&context).is_err());
            engine.obligation_cohorts.insert(left_root, Some(cohort));

            let wrong_family_cohort = RecordId::generate(RecordKind::Capture);
            engine
                .obligation_cohorts
                .insert(left_root, Some(wrong_family_cohort));
            engine
                .obligation_cohorts
                .insert(right_root, Some(wrong_family_cohort));
            assert!(engine.skipped_join_decision(&context).is_err());
            engine.obligation_cohorts.insert(left_root, Some(cohort));
            engine.obligation_cohorts.insert(right_root, Some(cohort));

            engine
                .activation_fork_roots
                .insert(right_activation, Some(left_root));
            assert!(engine.skipped_join_decision(&context).is_err());
            engine
                .activation_fork_roots
                .insert(right_activation, Some(right_root));

            let (decision, occurrences) = engine
                .skipped_join_decision(&context)
                .unwrap()
                .expect("one failed fork branch closes the join");
            assert!(matches!(
                decision.outcome(),
                giwri_engine::JoinDecisionOutcome::Skipped { blocked_paths }
                    if blocked_paths == &[left_root]
            ));
            assert_eq!(occurrences.len(), 1);
        },
    );
}

#[test]
fn activation_path_projections_fail_closed_and_accept_consistent_join_scopes() {
    let summon = Name::new("review").unwrap();
    let first = RecordId::generate(RecordKind::EdgeObligation);
    let second = RecordId::generate(RecordKind::EdgeObligation);
    let cohort = RecordId::generate(RecordKind::RouteDecision);
    let root = RecordId::generate(RecordKind::EdgeObligation);

    assert!(activation_cohort_from_record(&summon, None, &HashMap::new()).is_err());
    assert!(activation_fork_root_from_record(&summon, None, &HashMap::new()).is_err());

    let single = activation_record_with_obligations(vec![first]);
    assert!(activation_cohort_from_record(&summon, Some(&single), &HashMap::new()).is_err());
    assert!(activation_fork_root_from_record(&summon, Some(&single), &HashMap::new()).is_err());

    let joined = activation_record_with_obligations(vec![first, second]);
    let same_cohort = HashMap::from([(first, Some(cohort)), (second, Some(cohort))]);
    assert_eq!(
        activation_cohort_from_record(&summon, Some(&joined), &same_cohort).unwrap(),
        Some(cohort)
    );
    let disagreeing_cohorts = HashMap::from([
        (first, Some(cohort)),
        (second, Some(RecordId::generate(RecordKind::RouteDecision))),
    ]);
    assert!(activation_cohort_from_record(&summon, Some(&joined), &disagreeing_cohorts).is_err());

    let same_root = HashMap::from([(first, Some(root)), (second, Some(root))]);
    assert_eq!(
        activation_fork_root_from_record(&summon, Some(&joined), &same_root).unwrap(),
        Some(root)
    );
    let distinct_roots = HashMap::from([
        (first, Some(root)),
        (second, Some(RecordId::generate(RecordKind::EdgeObligation))),
    ]);
    assert_eq!(
        activation_fork_root_from_record(&summon, Some(&joined), &distinct_roots).unwrap(),
        None
    );
}
use giwri_store::{
    AssumedDurable, ContentIndex, Continue, DurabilityObserver, DurableRecordRegistry,
    MemoryObjectStore, RecordRegistry, RecordingDurability, RegistryFailPoint,
};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use tempfile::TempDir;

#[test]
fn public_typed_values_keep_their_typed_source_and_prepared_stdin_is_absent_by_default() {
    let collection_source = giwri_grammar::ValueSource::parse("visit.items").unwrap();
    let collection = giwri_engine::VerifiedTypedValue::collection(
        collection_source.clone(),
        RecordId::generate(RecordKind::LoopVisit),
        CanonicalJson::array([CanonicalJson::string("one")]),
    )
    .unwrap();
    assert_eq!(collection.source(), &collection_source);

    let file_source = giwri_grammar::ValueSource::parse("review.plan").unwrap();
    let file = giwri_engine::VerifiedTypedValue::file(
        file_source.clone(),
        RecordId::generate(RecordKind::ActivationResolution),
        ContentDigest::compute(DigestDomain::FileContent, b"plan"),
    )
    .unwrap();
    assert_eq!(file.source(), &file_source);
    assert_eq!(giwri_engine::PreparedTypedInputs::default().stdin(), None);
}

#[test]
fn semantic_source_activation_prefers_exact_scope_and_uses_only_global_fallback() {
    let producer = Name::new("review").unwrap();
    let exact = ActivationId::generate();
    let global = ActivationId::generate();
    let scope = [7; 16];
    let activations = BTreeMap::from([
        ((producer.clone(), None), global),
        ((producer.clone(), Some(scope)), exact),
    ]);

    assert_eq!(
        activation_for_source(&producer, Some(scope), &activations),
        Some(exact)
    );
    assert_eq!(
        activation_for_source(&producer, Some([8; 16]), &activations),
        Some(global)
    );
    assert_eq!(
        activation_for_source(&producer, None, &activations),
        Some(global)
    );
    assert_eq!(
        activation_for_source(&Name::new("other").unwrap(), Some(scope), &activations),
        None
    );
}

#[test]
fn consumer_checks_workflow_authority_classification_and_binding() {
    use giwri_domain::{
        AuthorityClass, AuthorityTarget, EnginePrivateRoot, LogicalPath, ReservedNamespace,
        WorkflowBinding,
    };

    assert!(std::hint::black_box(AuthorityClass::Delegable).is_delegable());
    assert!(!std::hint::black_box(AuthorityClass::EngineReserved).is_delegable());

    let private_root = EnginePrivateRoot::giwri_state();
    assert_eq!(private_root.location().as_str(), ".giwri");
    let private_path = LogicalPath::new(".giwri/store/blob").unwrap();
    let ordinary_path = LogicalPath::new(".giwri-old/store").unwrap();
    assert_eq!(
        std::hint::black_box(&private_root).classifies(&private_path),
        AuthorityClass::EngineReserved
    );
    assert_eq!(
        std::hint::black_box(&private_root).classifies(&ordinary_path),
        AuthorityClass::Delegable
    );
    assert_eq!(
        AuthorityTarget::ProjectPath(private_path.clone()).class(),
        AuthorityClass::EngineReserved
    );
    assert_eq!(
        AuthorityTarget::ProjectPath(ordinary_path.clone()).class(),
        AuthorityClass::Delegable
    );
    let binding = WorkflowBinding::new(AuthorityTarget::ProjectPath(ordinary_path.clone()))
        .expect("ordinary project paths are delegable");
    assert_eq!(std::hint::black_box(&binding).path(), &ordinary_path);
    assert!(matches!(
        WorkflowBinding::new(AuthorityTarget::ProjectPath(private_path)),
        Err(giwri_domain::BindingError::EngineReservedPath(_))
    ));
    assert!(matches!(
        WorkflowBinding::new(AuthorityTarget::Reserved(ReservedNamespace::Provenance)),
        Err(giwri_domain::BindingError::EngineReserved(
            ReservedNamespace::Provenance
        ))
    ));
}

#[test]
fn consumer_checks_pinned_invocation_value_shape_validation() {
    let name = Name::new("rounds").unwrap();
    let declarations = BTreeMap::from([(
        name.clone(),
        giwri_engine::ArgumentDeclaration::new(
            Some(giwri_grammar::JsonShape::Integer { min: 1, max: 3 }),
            None,
        )
        .unwrap(),
    )]);
    let pinned = BTreeMap::from([(
        name,
        (
            giwri_engine::InvocationValueOrigin::Provided,
            CanonicalJson::integer(4),
        ),
    )]);

    assert!(matches!(
        giwri_engine::InvocationValues::from_pinned(&declarations, &pinned),
        Err(giwri_engine::InvocationValuesError::ShapeViolation { .. })
    ));
}

#[test]
fn consumer_checks_route_membership_comparison_on_a_typed_value() {
    let path = giwri_grammar::ValuePath::parse("invocation.tier").unwrap();
    let rules = giwri_grammar::RouteRules(vec![giwri_grammar::RouteRule {
        when: giwri_grammar::RouteWhen::Classified {
            disposition: Disposition::Resolved,
            test: giwri_grammar::ClassifiedTest::Value {
                source: path.clone(),
                comparison: giwri_grammar::RouteComparison::In(vec![
                    CanonicalJson::string("mid"),
                    CanonicalJson::string("high"),
                ]),
            },
        },
        targets: BTreeSet::from([Name::new("selected").unwrap()]),
    }]);
    let terminal = giwri_engine::TerminalClassification::resolved();
    let values = BTreeMap::from([(path.source, CanonicalJson::string("high"))]);
    let facts = giwri_engine::RouteFactInputs::new(&terminal, None, None, &values);

    let decision = giwri_engine::evaluate_route(&rules, facts).unwrap();
    assert_eq!(
        decision.selected_targets(),
        &BTreeSet::from([Name::new("selected").unwrap()])
    );
}

#[test]
fn consumer_checks_edge_obligation_decoder_rejects_an_invalid_environment_target() {
    let graph = RecordId::generate(RecordKind::GraphInstance);
    let continuation = giwri_engine::ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph,
    )
    .unwrap();
    let invocation_values = RecordId::generate(RecordKind::InvocationValues);
    let binding = giwri_engine::EdgeBindingReference::new(
        giwri_engine::EdgeBindingDestination::Environment(
            giwri_grammar::EnvironmentVariableName::new("TIER".to_owned()).unwrap(),
        ),
        giwri_engine::EdgeBindingSourceReference::InvocationArgument {
            invocation_values,
            argument: Name::new("tier").unwrap(),
        },
    )
    .unwrap();
    let record = giwri_engine::EdgeObligationRecord::new(
        RecordId::generate(RecordKind::EdgeObligation),
        &continuation,
        giwri_engine::EdgeObligationOrigin::InitialEntry { invocation_values },
        None,
        Name::new("review").unwrap(),
        None,
        None,
        vec![binding],
    )
    .unwrap();
    let invalid = String::from_utf8(record.to_canonical_bytes())
        .unwrap()
        .replace("TIER", "invalid-name");

    assert!(giwri_engine::EdgeObligationRecord::decode(invalid.as_bytes()).is_err());
}

#[test]
fn consumer_checks_every_observation_identity_codec() {
    macro_rules! check_codec {
        ($identity:ty) => {{
            let id = <$identity>::generate();
            let text = id.to_string();
            assert_eq!(text.parse::<$identity>().unwrap(), id);
            assert_eq!(<$identity>::from_uuid(id.as_uuid()).unwrap(), id);
            let encoded = serde_json::to_string(&id).unwrap();
            assert_eq!(encoded, format!("\"{text}\""));
            assert_eq!(serde_json::from_str::<$identity>(&encoded).unwrap(), id);
        }};
    }

    check_codec!(giwri_domain::GraphInstanceId);
    check_codec!(giwri_domain::ExecutionContinuationId);
    check_codec!(giwri_domain::ActivationId);
    check_codec!(giwri_domain::WakingId);
    check_codec!(giwri_domain::ExpansionInstanceId);
    check_codec!(giwri_domain::MappedOccurrenceId);
    check_codec!(giwri_domain::GateId);
    check_codec!(giwri_domain::AttentionId);
    check_codec!(giwri_domain::ExecutorInstanceId);
    check_codec!(giwri_domain::CaptureObservationId);
    check_codec!(giwri_domain::PromotionEventId);
    check_codec!(giwri_domain::IntermentEventId);
    check_codec!(giwri_domain::ResurrectionEventId);
    check_codec!(giwri_domain::PublishAttemptId);
}

#[test]
fn consumer_checks_project_and_authored_identifier_codecs() {
    macro_rules! check_string_id {
        ($identity:ty, $value:literal) => {{
            let id = <$identity>::new($value).unwrap();
            assert_eq!(id.as_str(), $value);
            assert_eq!(id.to_string(), $value);
            assert_eq!($value.parse::<$identity>().unwrap(), id);
            let encoded = serde_json::to_string(&id).unwrap();
            assert_eq!(serde_json::from_str::<$identity>(&encoded).unwrap(), id);
            assert!(serde_json::from_str::<$identity>("42").is_err());
            for invalid in ["", " padded", "padded ", "line\nbreak"] {
                assert!(<$identity>::new(invalid).is_err());
                assert!(invalid.parse::<$identity>().is_err());
            }
        }};
    }

    check_string_id!(giwri_domain::PrincipalId, "principal.consumer");
    check_string_id!(giwri_domain::GraphDefinitionId, "graph.consumer");
    check_string_id!(giwri_domain::ExpansionSiteId, "expansion.consumer");
    check_string_id!(giwri_domain::StorageObjectId, "object.consumer");

    let project = giwri_domain::ProjectId::generate();
    assert_eq!(
        giwri_domain::ProjectId::from_uuid(project.as_uuid()).unwrap(),
        project
    );
    assert_eq!(
        project
            .to_string()
            .parse::<giwri_domain::ProjectId>()
            .unwrap(),
        project
    );
    let encoded = serde_json::to_string(&project).unwrap();
    assert_eq!(
        serde_json::from_str::<giwri_domain::ProjectId>(&encoded).unwrap(),
        project
    );
    assert!("not-a-uuid".parse::<giwri_domain::ProjectId>().is_err());
    assert!(serde_json::from_str::<giwri_domain::ProjectId>("42").is_err());
}

#[test]
fn awakening_execution_policy_enforces_local_worker_limits() {
    assert_eq!(AwakeningExecutionPolicy::default().max_in_flight(), 2);
    assert_eq!(AwakeningExecutionPolicy::new(1).unwrap().max_in_flight(), 1);
    assert_eq!(
        AwakeningExecutionPolicy::new(64).unwrap().max_in_flight(),
        64
    );
    assert!(AwakeningExecutionPolicy::new(0).is_err());
    assert!(AwakeningExecutionPolicy::new(65).is_err());
}

#[test]
fn secret_selection_parser_locates_each_malformed_component() {
    for malformed in ["no-separator", "credential=", "credential=TOKEN=extra"] {
        assert!(
            parse_secret_selection(malformed).is_err(),
            "accepted malformed selection {malformed:?}"
        );
    }
    for malformed in ["bad reference=TOKEN", "credential=not-valid"] {
        assert!(
            parse_secret_selection(malformed).is_err(),
            "accepted malformed reference or variable {malformed:?}"
        );
    }

    let (reference, selection) =
        parse_secret_selection("registry_token=GIWRI_SECRET_TOKEN").unwrap();
    assert_eq!(reference.as_str(), "registry_token");
    assert_eq!(selection.variable(), "GIWRI_SECRET_TOKEN");
}

#[test]
fn awaken_runs_independent_entries_concurrently_under_the_worker_cap() {
    let project = project();
    let alpha_started = project.path().join("alpha-started");
    let beta_started = project.path().join("beta-started");
    let wait_for = |mine: &Path, other: &Path| {
        format!(
            "touch '{}'\nfor attempt in $(seq 1 300); do\n  \
             if test -e '{}'; then exit 0; fi\n  sleep 0.01\ndone\nexit 1",
            mine.display(),
            other.display()
        )
    };
    let script_line = |name: &str, script: String| {
        format!(
            "[ritual.summon.{name}]\ncommand = [\"sh\", \"-c\", {}]\n",
            toml::Value::String(script)
        )
    };
    let ritual_text = format!(
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"parallel-entries\"\nentries = [\"alpha\", \"beta\"]\n",
            "default-runtime = \"local\"\n\n",
            "[ritual.runtime.local]\ncapabilities = []\n\n",
            "{}\n{}"
        ),
        script_line("alpha", wait_for(&alpha_started, &beta_started)),
        script_line("beta", wait_for(&beta_started, &alpha_started)),
    );
    let ritual = write_ritual(project.path(), &ritual_text);
    let result = run_anchored_with_arguments_and_policy(
        &held(project.path()),
        &ritual,
        &["alpha".to_owned(), "beta".to_owned()],
        &BTreeMap::new(),
        true,
        &[],
        AwakeningExecutionPolicy::new(2).unwrap(),
        None,
        &mut Vec::new(),
    )
    .expect("both independently selected Awakenings reach the barrier together");

    assert!(
        result.1,
        "both barrier participants must resolve successfully"
    );
    assert!(alpha_started.is_file());
    assert!(beta_started.is_file());

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let continuations = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap();
    let [continuation] = continuations.as_slice() else {
        panic!("the fresh execution has one root continuation");
    };
    let continuation =
        ExecutionContinuationRecord::decode(&content.load(&continuation.digest()).unwrap())
            .unwrap();
    assert_eq!(continuation.max_in_flight(), Some(2));
}

#[test]
fn public_awaken_library_entry_point_uses_the_recorded_default_worker_cap() {
    let project = project();
    let ritual = write_ritual(
        project.path(),
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"library-awaken\"\nentries = [\"build\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\ncapabilities = []\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
        ),
    );

    let (payload, success) = run_anchored_with_arguments(
        &held(project.path()),
        &ritual,
        &["build".to_owned()],
        &BTreeMap::new(),
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the public library entry point executes an ordinary Ritual");

    assert!(success, "the Summon resolves: {payload:?}");
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let continuations = registry
        .enumerate(Some(RecordKind::ExecutionContinuation))
        .unwrap();
    let [continuation] = continuations.as_slice() else {
        panic!("the library invocation admits one root continuation");
    };
    let continuation =
        ExecutionContinuationRecord::decode(&content.load(&continuation.digest()).unwrap())
            .unwrap();
    assert_eq!(continuation.max_in_flight(), Some(2));
}

#[test]
fn bounded_recurrence_runs_with_one_synchronous_coordinator_worker() {
    let project = project();
    let ritual = write_ritual(
        project.path(),
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"serial-recurrence\"\nentries = [\"iterate\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\ncapabilities = []\n\n",
            "[ritual.argument.rounds]\nkind = \"json\"\n",
            "shape = { type = \"integer\", min = 2, max = 2 }\ndefault = 2\n\n",
            "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
            "after = [\"again\"]\n",
            "max_visits = { from = \"invocation.rounds\" }\n",
            "route = [",
            "{ when = { disposition = \"resolved\", value = \"visit.number\", lt = 2 }, to = [\"again\"] },",
            "{ when = { disposition = \"resolved\", value = \"visit.number\", ge = 2 }, to = [\"finish\"] },",
            "]\n\n[ritual.summon.again]\ncommand = [\"true\"]\n",
            "after = [\"iterate\"]\npolicy.resolved = [\"iterate\"]\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"iterate\"]\n",
        ),
    );

    let (payload, success) = run_anchored_with_arguments_and_policy(
        &held(project.path()),
        &ritual,
        &["iterate".to_owned()],
        &BTreeMap::new(),
        true,
        &[],
        AwakeningExecutionPolicy::new(1).unwrap(),
        None,
        &mut Vec::new(),
    )
    .expect("bounded routing works with one coordinator-owned worker");

    assert!(success, "the recurrent Ritual succeeds: {payload:?}");
    assert_eq!(
        payload
            .visits
            .iter()
            .filter(|visit| visit.summon == "iterate")
            .count(),
        2
    );
    assert_eq!(
        payload
            .visits
            .iter()
            .filter(|visit| visit.summon == "again")
            .count(),
        2
    );
    assert_eq!(payload.outcome.as_ref().unwrap().successes, 1);
}

#[test]
fn bounded_recurrence_records_and_advances_an_invocation_seeded_carry() {
    let project = project();
    let ritual = write_ritual(
        project.path(),
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"carried-recurrence\"\nentries = [\"review\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\ncapabilities = []\n\n",
            "[ritual.argument.rounds]\nkind = \"json\"\n",
            "shape = { type = \"integer\", min = 2, max = 2 }\ndefault = 2\n\n",
            "[ritual.argument.seed]\nkind = \"json\"\n",
            "shape = { type = \"integer\", min = 1, max = 5 }\ndefault = 1\n\n",
            "[ritual.summon.review]\ncommand = [\"sh\", \"-c\", \"printf 1 > out/result.json\"]\n",
            "max_visits = { from = \"invocation.rounds\" }\n",
            "carry.total = { kind = \"json\", shape = { type = \"integer\", min = 1, max = 5 }, first = \"invocation.seed\", next = \"fold.total\" }\n",
            "input = [{ from = \"visit.total\", env = \"TOTAL\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/result.json\", kind = \"json\", shape = { type = \"integer\", min = 1, max = 1 } }\n",
            "route = [",
            "{ when = { disposition = \"resolved\", value = \"visit.total\", eq = 1 }, to = [\"fold\"] },",
            "{ when = { disposition = \"resolved\", value = \"visit.total\", eq = 2 }, to = [\"finish\"] },",
            "{ when = { disposition = \"resolved\", value = \"visit.max_visits\", eq = 2 }, to = [] },",
            "]\n\n",
            "[ritual.summon.fold]\ncommand = [\"sh\", \"-c\", \"printf 2 > out/total.json\"]\n",
            "after = [\"review\"]\npolicy.resolved = [\"review\"]\n",
            "input = [{ from = \"review.result\", target = \"/in/result.json\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.total = { path = \"/out/total.json\", kind = \"json\", shape = { type = \"integer\", min = 1, max = 5 } }\n\n",
            "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            "input = [{ from = \"review.result\", target = \"/in/result.json\", access = \"read\" }]\n",
        ),
    );

    let (payload, success) = run(
        project.path(),
        &ritual,
        &[],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the statically valid carry advances across the back edge");

    assert!(success, "the carried recurrence resolves: {payload:?}");
    assert!(payload.visits.iter().any(|visit| visit.summon == "review"));

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let records = registry
        .enumerate(Some(RecordKind::LoopVisit))
        .expect("the loop visit records are enumerable");
    let visits: Vec<_> = records
        .iter()
        .map(|record| LoopVisitRecord::decode(&content.load(&record.digest()).unwrap()).unwrap())
        .collect();
    assert_eq!(visits.len(), 2);
    assert_ne!(
        visits[0].carries()[0].value(),
        visits[1].carries()[0].value()
    );
    assert!(matches!(
        visits[0].carries()[0].origin().source(),
        LoopCarryValueOrigin::InvocationArgument { .. }
    ));
    assert!(matches!(
        visits[0].carries()[0].origin().stage(),
        giwri_engine::LoopCarryStage::First
    ));
    assert!(matches!(
        visits[1].carries()[0].origin().stage(),
        giwri_engine::LoopCarryStage::Next
    ));
    assert!(matches!(
        visits[1].carries()[0].origin().source(),
        LoopCarryValueOrigin::ActivationResolution { slot, .. } if slot.as_str() == "total"
    ));
}

#[test]
fn shipped_bounded_review_runs_through_the_instrumented_library_engine() {
    let project = project();
    fs::write(
        project.path().join("giwri.toml"),
        include_str!("../../../../examples/bounded-review/giwri.toml"),
    )
    .unwrap();
    fs::write(
        project.path().join("ritual.toml"),
        include_str!("../../../../examples/bounded-review/ritual.toml"),
    )
    .unwrap();
    fs::write(
        project.path().join("README.md"),
        include_str!("../../../../examples/bounded-review/README.md"),
    )
    .unwrap();
    fs::write(
        project.path().join("plan.md"),
        include_str!("../../../../examples/bounded-review/plan.md"),
    )
    .unwrap();
    let ritual_path = project.path().join("ritual.toml");
    let arguments = BTreeMap::from([(Name::new("max_rounds").unwrap(), CanonicalJson::integer(3))]);

    let (payload, success) = run_anchored_with_arguments(
        &held(project.path()),
        &ritual_path,
        &["review".to_owned()],
        &arguments,
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the shipped bounded-review example runs in-process");

    assert!(success, "the example resolves through its terminal route");
    assert!(payload.visits.iter().any(|visit| visit.summon == "review"));
}

#[test]
fn a_routed_fork_dispatches_its_selected_successors_concurrently() {
    let project = project();
    let left_started = project.path().join("left-started");
    let right_started = project.path().join("right-started");
    let wait_for = |mine: &Path, other: &Path| {
        format!(
            "touch '{}'\nfor attempt in $(seq 1 300); do\n  \\
             if test -e '{}'; then exit 0; fi\n  sleep 0.01\ndone\nexit 1",
            mine.display(),
            other.display()
        )
    };
    let script_line = |name: &str, script: String| {
        format!(
            "[ritual.summon.{name}]\ncommand = [\"sh\", \"-c\", {}]\nafter = [\"fork\"]\n",
            toml::Value::String(script)
        )
    };
    let ritual_text = format!(
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nname = \"routed-parallel\"\nentries = [\"fork\"]\n",
            "default-runtime = \"local\"\n\n",
            "[ritual.runtime.local]\ncapabilities = []\n\n",
            "[ritual.summon.fork]\ncommand = [\"true\"]\n",
            "route = [{{ when = \"otherwise\", to = [\"left\", \"right\"] }}]\n\n",
            "{}\n{}"
        ),
        script_line("left", wait_for(&left_started, &right_started)),
        script_line("right", wait_for(&right_started, &left_started)),
    );
    let ritual = write_ritual(project.path(), &ritual_text);
    let result = run_anchored_with_arguments_and_policy(
        &held(project.path()),
        &ritual,
        &["fork".to_owned()],
        &BTreeMap::new(),
        true,
        &[],
        AwakeningExecutionPolicy::new(2).unwrap(),
        None,
        &mut Vec::new(),
    )
    .expect("both route-selected successors reach the shared barrier");

    assert!(result.1, "the routed fork resolves: {:?}", result.0);
    assert!(left_started.is_file());
    assert!(right_started.is_file());
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let decision = registry
        .enumerate(Some(RecordKind::RouteDecision))
        .unwrap()
        .iter()
        .map(|entry| RouteDecisionRecord::decode(&content.load(&entry.digest()).unwrap()).unwrap())
        .find(|decision| decision.route_site().as_str() == "fork")
        .expect("the fork's dispatch has a durable route decision");
    assert_eq!(
        decision
            .requested_targets()
            .iter()
            .map(Name::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["left", "right"])
    );
}

#[test]
fn bounded_worker_map_overlaps_up_to_limit_and_preserves_input_order() {
    let inputs = [0, 1, 2, 3];
    let active = AtomicUsize::new(0);
    let peak = AtomicUsize::new(0);
    let pair_barrier = Barrier::new(2);

    let outputs = bounded_parallel_map(&inputs, 2, |input| {
        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
        peak.fetch_max(now, Ordering::SeqCst);
        pair_barrier.wait();
        active.fetch_sub(1, Ordering::SeqCst);
        input * 10
    })
    .expect("workers return without panicking");

    assert_eq!(outputs, [0, 10, 20, 30]);
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}

#[test]
fn bounded_worker_map_honors_single_worker_cap() {
    let inputs = [0, 1, 2, 3, 4];
    let active = AtomicUsize::new(0);
    let peak = AtomicUsize::new(0);

    let outputs = bounded_parallel_map(&inputs, 1, |input| {
        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
        peak.fetch_max(now, Ordering::SeqCst);
        active.fetch_sub(1, Ordering::SeqCst);
        input + 1
    })
    .expect("workers return without panicking");

    assert_eq!(outputs, [1, 2, 3, 4, 5]);
    assert_eq!(peak.load(Ordering::SeqCst), 1);
}

#[test]
fn bounded_worker_map_reports_panics_after_joining_every_worker() {
    let inputs = [0, 1, 2];
    let finished = AtomicUsize::new(0);
    let result = bounded_parallel_map(&inputs, 3, |input| {
        assert_ne!(*input, 1, "worker panic fixture");
        finished.fetch_add(1, Ordering::SeqCst);
    });

    assert!(result.is_err());
    assert_eq!(finished.load(Ordering::SeqCst), 2);
}

#[test]
fn execute_worker_batch_maps_a_panicked_worker_into_scheduler_error() {
    let error = execute_worker_batch(&[1], 1, |_| -> () { panic!("simulated worker panic") })
        .expect_err("a panicked worker cannot return a batch result");

    assert!(error.to_string().contains("worker panicked"));
}

#[test]
fn coordinator_maps_panicked_workers_and_closed_completion_channels() {
    assert!(worker_batch_result::<()>(Err(())).is_err());
    assert!(catch_worker_execution(|| panic!("worker panic fixture")).is_err());

    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    drop(sender);
    assert!(receive_worker_completion(&receiver).is_err());
}

#[test]
fn durable_skip_reports_a_store_failure_for_an_obligation_owned_path() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "skip-storage-failure"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let summon = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            engine.activation_fork_roots.insert(
                activation,
                Some(RecordId::generate(RecordKind::EdgeObligation)),
            );

            let objects = engine.project_root.join(".giwri/store/objects");
            std::fs::remove_dir_all(&objects).unwrap();
            std::fs::write(&objects, b"not an object directory").unwrap();

            assert!(engine.skip(&summon, activation).is_err());
        },
    );
}

#[test]
fn obligation_ids_are_sorted_independently_of_incoming_edge_order() {
    let first = RecordId::generate(RecordKind::EdgeObligation);
    let second = RecordId::generate(RecordKind::EdgeObligation);
    let mut expected = vec![first, second];
    expected.sort_by_key(ToString::to_string);
    let mut incoming_edge_order = expected.clone();
    incoming_edge_order.reverse();

    assert_eq!(canonical_obligation_ids(incoming_edge_order), expected);
}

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
            "route = [{ when = { disposition = \"resolved\", value = \"invocation.mode\", eq = \"safe\" }, to = [\"accepted\"] }]\n\n",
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
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn invocation_arguments_resolve_defaults_and_build_the_v2_configuration() {
    let loaded = crate::document_loading::load_text(
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"args\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n\n",
            "[ritual.argument.region]\nkind = \"json\"\ndefault = \"west\"\n\n",
            "[ritual.argument.retries]\nkind = \"json\"\n",
        )
        .to_owned(),
    )
    .unwrap();

    let values = resolve_invocation_arguments(
        &loaded.graph,
        &["retries=3".to_owned(), "region=\"east\"".to_owned()],
    )
    .unwrap();
    assert_eq!(values.values().len(), 2);
    assert_eq!(
        String::from_utf8(
            values
                .get(&Name::new("region").unwrap())
                .unwrap()
                .canonical_bytes()
                .to_vec()
        )
        .unwrap(),
        "\"east\""
    );
    let config = EffectiveConfigurationSnapshot::with_invocation_values(
        &[Name::new("build").unwrap()],
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        &values,
    );
    assert_eq!(config.arguments().unwrap().len(), 2);
}

#[test]
fn invocation_arguments_reject_bad_json_duplicates_unknowns_and_missing_values() {
    let loaded = crate::document_loading::load_text(
        concat!(
            "giwri_schema = \"0.5.1\"\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"args\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n\n",
            "[ritual.argument.count]\nkind = \"json\"\nshape = { type = \"integer\", min = 0, max = 5 }\n",
        )
        .to_owned(),
    )
    .unwrap();
    let resolve = |values: &[&str]| {
        resolve_invocation_arguments(
            &loaded.graph,
            &values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        )
    };
    for values in [
        vec!["count"],
        vec!["bad name=1"],
        vec!["count=not-json"],
        vec!["count=6"],
        vec!["count=1", "count=2"],
        vec!["missing=1"],
        vec![],
    ] {
        assert!(resolve(&values).is_err(), "{values:?}");
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this conformance test constructs valid carried visit history and checks all visit route-value selectors"
)]
fn visit_scoped_route_values_read_the_recorded_carry_and_counters() {
    let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let carry_name = Name::new("score").unwrap();
    let json_value = CanonicalJson::integer(7);
    let json_digest = content
        .preserve(DigestDomain::JsonValue, &json_value.to_canonical_bytes())
        .unwrap()
        .digest();
    let tree = ContentDigest::compute(DigestDomain::Tree, b"first visit tree");
    let graph = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"definition"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"normalized"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"graph"),
        ContentDigest::compute(DigestDomain::EffectiveConfiguration, b"configuration"),
        RecordId::generate(RecordKind::Capture),
        tree,
        GraphInstanceSource::ExternalLocalPath(PathBuf::from("/fixture/ritual.toml")),
        ObservationTimestamp::new(1, ClockQuality::Unknown),
        "test",
        "0.1.0",
        None,
    )
    .unwrap();
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph.id(),
    )
    .unwrap();
    let first = giwri_engine::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &graph,
        &continuation,
        Name::new("review").unwrap(),
        5,
        vec![giwri_engine::LoopCarryValueReference::new(
            carry_name.clone(),
            tree,
            giwri_engine::LoopCarryOrigin::first(
                giwri_engine::LoopCarryValueOrigin::ProjectCapture {
                    graph_instance: graph.id(),
                    capture: graph.admission_capture(),
                },
            ),
        )],
    )
    .unwrap();
    let visit = giwri_engine::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        vec![giwri_engine::LoopCarryValueReference::new(
            carry_name.clone(),
            json_digest,
            giwri_engine::LoopCarryOrigin::next(
                giwri_engine::LoopCarryValueOrigin::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: carry_name.clone(),
                    visit: first.id(),
                },
            ),
        )],
    )
    .unwrap();
    let carries = BTreeMap::from([(
        carry_name.clone(),
        giwri_grammar::CarryDeclaration {
            kind: SlotKind::Json,
            shape: Some(giwri_grammar::JsonShape::Integer { min: 1, max: 10 }),
            first: SemanticValueSource::Invocation(Name::new("initial").unwrap()),
            next: SlotRef::parse("fold.score").unwrap(),
        },
    )]);

    let causal_key = visit.causal_key();
    assert_eq!(causal_key.scope_continuation(), continuation.id());
    assert_eq!(causal_key.cycle_entry().as_str(), "review");
    assert_eq!(causal_key.ordinal(), 2);
    assert_eq!(
        visit.content_references().collect::<Vec<_>>(),
        [json_digest]
    );

    assert_eq!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(carry_name)),
            &visit,
            &carries,
        )
        .unwrap(),
        json_value
    );
    assert_eq!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Number),
            &visit,
            &carries,
        )
        .unwrap(),
        CanonicalJson::integer(2)
    );
    assert_eq!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::MaxVisits),
            &visit,
            &carries,
        )
        .unwrap(),
        CanonicalJson::integer(5)
    );

    let local_root = TempDir::new().unwrap();
    let local_content = ContentStore::new(LocalObjectStore::create(local_root.path()).unwrap());
    assert_eq!(
        local_content
            .preserve(DigestDomain::JsonValue, &json_value.to_canonical_bytes())
            .unwrap()
            .digest(),
        json_digest,
        "the durable local store preserves the same semantic value identity"
    );
    assert_eq!(
        semantic_visit_route_value(
            &local_content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &visit,
            &carries,
        )
        .unwrap(),
        json_value,
        "visit-scoped routing reads carried JSON through the production object store"
    );

    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("not_carried").unwrap()
            )),
            &visit,
            &carries,
        )
        .is_err()
    );
    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &first,
            &carries,
        )
        .is_err()
    );
    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Invocation(Name::new("initial").unwrap()),
            &visit,
            &carries,
        )
        .is_err()
    );

    let missing_blob_digest = ContentDigest::compute(DigestDomain::JsonValue, b"absent payload");
    let missing_blob_visit = giwri_engine::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        vec![giwri_engine::LoopCarryValueReference::new(
            Name::new("score").unwrap(),
            missing_blob_digest,
            giwri_engine::LoopCarryOrigin::next(
                giwri_engine::LoopCarryValueOrigin::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: Name::new("score").unwrap(),
                    visit: first.id(),
                },
            ),
        )],
    )
    .unwrap();
    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &missing_blob_visit,
            &carries,
        )
        .is_err()
    );
    assert!(
        semantic_visit_route_value(
            &local_content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &missing_blob_visit,
            &carries,
        )
        .is_err(),
        "a missing carried object is mapped to a provenance refusal for the local store too"
    );

    let invalid_json_digest = content
        .preserve(DigestDomain::JsonValue, b"not canonical JSON")
        .unwrap()
        .digest();
    assert_eq!(
        local_content
            .preserve(DigestDomain::JsonValue, b"not canonical JSON")
            .unwrap()
            .digest(),
        invalid_json_digest
    );
    let invalid_json_visit = giwri_engine::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        vec![giwri_engine::LoopCarryValueReference::new(
            Name::new("score").unwrap(),
            invalid_json_digest,
            giwri_engine::LoopCarryOrigin::next(
                giwri_engine::LoopCarryValueOrigin::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: Name::new("score").unwrap(),
                    visit: first.id(),
                },
            ),
        )],
    )
    .unwrap();
    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &invalid_json_visit,
            &carries,
        )
        .is_err()
    );
    assert!(
        semantic_visit_route_value(
            &local_content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &invalid_json_visit,
            &carries,
        )
        .is_err(),
        "a malformed carried JSON object is rejected after loading from the local store"
    );

    let wrong_shape_digest = content
        .preserve(
            DigestDomain::JsonValue,
            &CanonicalJson::string("not an integer").to_canonical_bytes(),
        )
        .unwrap()
        .digest();
    let wrong_shape_visit = giwri_engine::LoopVisitRecord::next(
        RecordId::generate(RecordKind::LoopVisit),
        &first,
        RecordId::generate(RecordKind::RouteDecision),
        vec![giwri_engine::LoopCarryValueReference::new(
            Name::new("score").unwrap(),
            wrong_shape_digest,
            giwri_engine::LoopCarryOrigin::next(
                giwri_engine::LoopCarryValueOrigin::ActivationResolution {
                    resolution: RecordId::generate(RecordKind::ActivationResolution),
                    slot: Name::new("score").unwrap(),
                    visit: first.id(),
                },
            ),
        )],
    )
    .unwrap();
    assert!(
        semantic_visit_route_value(
            &content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &wrong_shape_visit,
            &carries,
        )
        .is_err()
    );
    let wrong_shape_bytes = CanonicalJson::string("not an integer").to_canonical_bytes();
    assert_eq!(
        local_content
            .preserve(DigestDomain::JsonValue, &wrong_shape_bytes)
            .unwrap()
            .digest(),
        wrong_shape_digest
    );
    assert!(
        semantic_visit_route_value(
            &local_content,
            &SemanticValueSource::Visit(giwri_grammar::VisitValue::Carry(
                Name::new("score").unwrap()
            )),
            &wrong_shape_visit,
            &carries,
        )
        .is_err(),
        "the local store path enforces the pinned JSON shape"
    );
}

#[test]
fn invocation_typed_env_and_canonical_json_file_reach_a_real_payload() {
    let project = project();
    let document = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"typed-delivery\"\nentries = [\"build\"]\n\n",
        "[ritual.argument.tier]\nkind = \"json\"\n",
        "shape = { type = \"enum\", values = [\"high\"] }\n\n",
        "[ritual.argument.settings]\nkind = \"json\"\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"printf '%s|' \\\"$MODEL_TIER\\\" > out/report.txt; cat in/settings.json >> out/report.txt\"]\n",
        "input = [",
        "{ from = \"invocation.tier\", env = \"MODEL_TIER\" }, ",
        "{ from = \"invocation.settings\", target = \"/in/settings.json\", access = \"read\" }",
        "]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    );
    let ritual = write_ritual(project.path(), document);
    let anchor = held(project.path());
    let workspace_root = default_workspace_root();
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let (payload, sound) = run_observed_with_local_config(
        &anchor,
        &ritual,
        &[],
        &[
            "tier=\"high\"".to_owned(),
            "settings={\"round\":2,\"enabled\":true}".to_owned(),
        ],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        &workspace_root,
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
    )
    .expect("the invocation-typed payload runs");
    assert!(sound);
    assert_eq!(payload.visits.len(), 1);
    assert_eq!(payload.visits[0].disposition, "resolved");

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let input_sets = registry
        .enumerate(Some(RecordKind::ResolvedInputSet))
        .unwrap();
    let [input_set] = input_sets.as_slice() else {
        panic!("the one payload Waking has one durable typed input set");
    };
    let inputs =
        giwri_engine::ResolvedInputSet::decode(&content.load(&input_set.digest()).unwrap())
            .unwrap();
    assert_eq!(inputs.typed_deliveries().len(), 2);
    assert!(inputs.typed_deliveries().iter().any(|delivery| {
        delivery.source().to_string() == "invocation.tier"
            && matches!(delivery.target(), giwri_engine::TypedDeliveryTarget::Environment(name) if name.as_str() == "MODEL_TIER")
            && delivery.encoding() == giwri_engine::TypedDeliveryEncoding::JsonEnvironmentUtf8
    }));
    assert!(inputs.typed_deliveries().iter().any(|delivery| {
        delivery.source().to_string() == "invocation.settings"
            && matches!(delivery.target(), giwri_engine::TypedDeliveryTarget::View(path) if path.as_node() == "/in/settings.json")
            && delivery.encoding() == giwri_engine::TypedDeliveryEncoding::CanonicalJsonFile
    }));

    let resolutions = registry
        .enumerate(Some(RecordKind::ActivationResolution))
        .unwrap();
    let [resolution] = resolutions.as_slice() else {
        panic!("the completed payload has one resolution");
    };
    let slots =
        giwri_engine::recorded_slot_values(&content.load(&resolution.digest()).unwrap()).unwrap();
    let report = slots
        .into_iter()
        .find_map(|(slot, value)| (slot.as_str() == "report").then_some(value))
        .unwrap();
    assert_eq!(
        content.load(&report).unwrap(),
        br#"high|{"enabled":true,"round":2}"#,
    );
}

#[test]
fn a_real_payload_resolves_a_shape_checked_json_output_slot() {
    let project = project();
    let document = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"json-output\"\nentries = [\"assess\"]\n\n",
        "[ritual.summon.assess]\n",
        "command = [\"sh\", \"-c\", \"printf '{\\\"score\\\":7,\\\"verdict\\\":\\\"revise\\\"}' > out/result.json\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/result.json\", kind = \"json\", ",
        "shape = { type = \"object\", fields = { verdict = { type = \"enum\", values = [\"revise\", \"done\"] }, score = { type = \"integer\", min = 0, max = 10 } } } }\n",
    );
    let ritual = write_ritual(project.path(), document);
    let anchor = held(project.path());
    let workspace_root = default_workspace_root();
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let (payload, sound) = run_observed_with_local_config(
        &anchor,
        &ritual,
        &[],
        &[],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        &workspace_root,
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
    )
    .expect("the shape-valid JSON output is resolved");
    assert!(sound);
    assert_eq!(payload.visits.len(), 1);
    assert_eq!(payload.visits[0].disposition, "resolved");

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let resolutions = registry
        .enumerate(Some(RecordKind::ActivationResolution))
        .unwrap();
    let [resolution] = resolutions.as_slice() else {
        panic!("the resolved Activation has one resolution record");
    };
    let slots =
        giwri_engine::recorded_slot_values(&content.load(&resolution.digest()).unwrap()).unwrap();
    let value = slots
        .into_iter()
        .find_map(|(slot, digest)| (slot.as_str() == "result").then_some(digest))
        .unwrap();
    assert_eq!(
        content.load(&value).unwrap(),
        br#"{"score":7,"verdict":"revise"}"#
    );
}

#[test]
fn json_input_projection_preserves_typed_source_and_materializes_canonical_file() {
    let root = TempDir::new().unwrap();
    let content = source_test_store(root.path());
    let bytes = br#"{"enabled":true,"round":2}"#;
    let json = content
        .preserve(DigestDomain::JsonValue, bytes)
        .unwrap()
        .digest();

    let first = json_file_projection(&content, json).unwrap();
    let second = json_file_projection(&content, json).unwrap();
    assert_eq!(first, second);
    assert_eq!(json.domain(), DigestDomain::JsonValue);
    assert_eq!(first.kind(), TreeEntryKind::File);
    assert_eq!(first.content().domain(), DigestDomain::FileContent);
    assert_eq!(first.semantic_content(), json);
    assert_eq!(content.load(&json).unwrap(), bytes);
    assert_eq!(content.load(&first.content()).unwrap(), bytes);
    assert_ne!(
        json,
        first.content(),
        "semantic and file identities stay distinct"
    );
}

#[test]
fn missing_json_input_cannot_be_projected_into_a_file() {
    let root = TempDir::new().unwrap();
    let content = source_test_store(root.path());
    let missing = ContentDigest::compute(DigestDomain::JsonValue, b"\"absent\"");
    assert!(json_file_projection(&content, missing).is_err());
    assert!(
        !content
            .contains(&ContentDigest::compute(
                DigestDomain::FileContent,
                b"\"absent\""
            ))
            .unwrap()
    );
}

/// A file with the packaged helper's trust shape — a regular, non-symlink
/// file owned by root and writable by neither group nor other — that every
/// Linux host has by construction. procfs creates this entry root:root
/// 0444 and it can never be a symlink, so it stands in for a helper the
/// host will confine without this suite needing to create a root-owned
/// file. A distribution binary such as `/bin/true` does not: its ownership
/// and symlink-ness follow the host's filesystem layout, which made these
/// tests pass locally and fail on hosts laid out differently.
const TRUSTED_FILE: &str = "/proc/version";

#[test]
fn resumed_capture_uses_the_admission_grant_not_the_live_manifest_grant() {
    let current = ProjectConfig::parse(
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\nexclude = [\"old-private\"]\nunmapped = \"refuse\"\n",
        )
        .unwrap();
    let pinned = capture_config_with_pinned_grant(
        &current,
        Some(&["src/".to_owned()]),
        &["src/generated/".to_owned()],
        Some(&["giwri.toml".to_owned()]),
    )
    .unwrap();

    assert_eq!(
        pinned
            .capture
            .include
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["src/"]
    );
    assert_eq!(
        pinned
            .capture
            .exclude
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["src/generated/"]
    );
    assert_eq!(
        pinned.capture.unmapped,
        giwri_grammar::UnmappedPolicy::Refuse
    );
}

#[test]
fn resumed_capture_refuses_incomplete_or_unrecognized_admission_grants() {
    let current = ProjectConfig::parse(
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\n",
        )
        .unwrap();

    assert!(capture_config_with_pinned_grant(&current, None, &[], Some(&[])).is_err());
    assert!(capture_config_with_pinned_grant(&current, Some(&[]), &[], None).is_err());
    assert!(
        capture_config_with_pinned_grant(
            &current,
            Some(&["/outside".to_owned()]),
            &[],
            Some(&["giwri.toml".to_owned()]),
        )
        .is_err()
    );
    assert!(
        capture_config_with_pinned_grant(
            &current,
            Some(&["src".to_owned()]),
            &[],
            Some(&[".giwri/".to_owned()]),
        )
        .is_err()
    );
}

/// Aborts the registry transaction the `n`th time it reaches `point`,
/// letting every earlier occurrence proceed. This is how the two ways
/// [`Executor::execute`] can fail *after* a Waking has been authorized —
/// authorization itself failing, versus its terminal group failing once
/// the Waking already exists — are told apart in a test: the Waking's
/// own admission is one registry transaction, and the terminal group's is
/// the next.
pub(super) struct StopAtNthTransaction {
    point: RegistryFailPoint,
    remaining: AtomicU32,
}

impl StopAtNthTransaction {
    pub(super) fn new(point: RegistryFailPoint, n: u32) -> Self {
        Self {
            point,
            remaining: AtomicU32::new(n),
        }
    }
}

impl DurabilityObserver for StopAtNthTransaction {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        if point == self.point && self.remaining.fetch_sub(1, Ordering::SeqCst) == 1 {
            Continue::Abort
        } else {
            Continue::Proceed
        }
    }
}

pub(super) const LINEAR: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
    // Unsandboxed sets the payload's working directory to the view
    // root but does not remap `/`, so `/dist` here would be the real
    // host root — the command therefore addresses the view through a
    // path relative to that cwd, exactly as `dist/`.
    "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
    "policy.resolved = [\"report\"]\n\n",
    "[ritual.summon.report]\n",
    "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]\n",
    "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
);

pub(super) const STDIN_RITUAL: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"stdin\"\nentries = [\"produce\"]\n\n",
    "[ritual.summon.produce]\n",
    "command = [\"sh\", \"-c\", \"printf 'the declared value'\"]\n",
    "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
    "policy.resolved = [\"consume\"]\n\n",
    "[ritual.summon.consume]\ncommand = [\"sh\", \"-c\", \"cat\"]\n",
    "ambiguous_retry = \"safe\"\n",
    "stdin = { from = \"produce.said\" }\n",
    "slots.echoed = { stream = \"stdout\", kind = \"file\" }\n",
);

const TWO_ENTRIES: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
    "[ritual.summon.a]\ncommand = [\"true\"]\n\n",
    "[ritual.summon.b]\ncommand = [\"true\"]\n",
);

/// A project directory that disposes of what a Waking sealed inside it.
///
/// An executed Waking assembles a read-only execution view under this
/// root, and a read-only directory refuses the removal of its own
/// children — so a bare `TempDir` cannot delete one, and reports nothing
/// when it fails to. The disposal is `giwri_engine::discard_tree`, the same
/// primitive the engine discards a view with: write authority is restored
/// first so read scopes cannot refuse their own disposal.
pub(super) struct Project(TempDir);

impl Project {
    pub(super) fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        // Relaxed, not removed: `TempDir` still owns the removal, and a
        // failure here is not worth a panic while a test is unwinding.
        drop(giwri_engine::discard_tree(self.0.path()));
    }
}

/// An initialized project: the `giwri.toml` every real project root
/// carries, because admission Capture reads the `[capture]` envelope from
/// it before any entry runs.
pub(super) fn project() -> Project {
    let directory = TempDir::new().unwrap();
    fs::write(
            directory.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();
    Project(directory)
}

fn source_test_store(root: &Path) -> ContentStore<LocalObjectStore> {
    ContentStore::new(LocalObjectStore::create(root).expect("the fixture store opens"))
}

fn source_test_tree(
    content: &ContentStore<LocalObjectStore>,
    entries: Vec<giwri_domain::TreeEntry>,
    children: &[giwri_store::Preserved],
) -> ContentDigest {
    let tree = giwri_domain::TreeRecord::new(entries).expect("the fixture tree is ordered");
    content
        .preserve_tree(&tree, children)
        .expect("the fixture tree is preserved")
        .digest()
}

#[test]
fn graph_instance_source_distinguishes_portable_and_external_paths_and_capture_state() {
    let project = project();
    let ritual_path = write_ritual(project.path(), "source text");
    let anchored = held(project.path());
    let content = source_test_store(project.path());

    let external_directory = TempDir::new().unwrap();
    let external_path = external_directory.path().join("external.toml");
    fs::write(&external_path, "external source").unwrap();
    let external = graph_instance_source(
        &external_path,
        &anchored,
        ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"unused"),
        b"external source",
        &content,
    )
    .unwrap();
    assert_eq!(
        external,
        GraphInstanceSource::ExternalLocalPath(external_path)
    );

    let empty_tree = source_test_tree(&content, Vec::new(), &[]);
    let missing = graph_instance_source(
        &ritual_path,
        &anchored,
        empty_tree,
        b"source text",
        &content,
    )
    .unwrap();
    assert!(matches!(
        missing,
        GraphInstanceSource::ProjectRelative {
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
            ..
        }
    ));

    let bytes = content
        .preserve(giwri_domain::DigestDomain::FileContent, b"source text")
        .unwrap();
    let entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, bytes.digest()).unwrap();
    let same_tree = source_test_tree(&content, vec![entry.clone()], std::slice::from_ref(&bytes));
    let same = graph_instance_source(&ritual_path, &anchored, same_tree, b"source text", &content)
        .unwrap();
    assert!(matches!(
        same,
        GraphInstanceSource::ProjectRelative {
            captured_kind: Some(TreeEntryKind::File),
            matches_loaded_text: Some(true),
            ..
        }
    ));

    let different = graph_instance_source(
        &ritual_path,
        &anchored,
        same_tree,
        b"different loaded source",
        &content,
    )
    .unwrap();
    assert!(matches!(
        different,
        GraphInstanceSource::ProjectRelative {
            matches_loaded_text: Some(false),
            ..
        }
    ));

    let directory = content
        .preserve_tree(&giwri_domain::TreeRecord::new(Vec::new()).unwrap(), &[])
        .unwrap();
    let directory_entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::Directory, directory.digest())
            .unwrap();
    let directory_tree = source_test_tree(
        &content,
        vec![directory_entry],
        std::slice::from_ref(&directory),
    );
    let captured_directory = graph_instance_source(
        &ritual_path,
        &anchored,
        directory_tree,
        b"source text",
        &content,
    )
    .unwrap();
    assert!(matches!(
        captured_directory,
        GraphInstanceSource::ProjectRelative {
            captured_kind: Some(TreeEntryKind::Directory),
            matches_loaded_text: None,
            ..
        }
    ));
}

#[test]
fn graph_instance_source_refuses_unresolvable_or_nonportable_paths_and_missing_children() {
    let project = project();
    let ritual_path = write_ritual(project.path(), "source text");
    let anchored = held(project.path());
    let content = source_test_store(project.path());
    let tree = source_test_tree(&content, Vec::new(), &[]);

    let missing = project.path().join("missing.toml");
    assert!(graph_instance_source(&missing, &anchored, tree, b"", &content).is_err());

    let missing_tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"not stored");
    assert!(graph_instance_source(&ritual_path, &anchored, missing_tree, b"", &content).is_err());

    let nonportable_path = project.path().join("bad\\logical-name.toml");
    fs::write(&nonportable_path, "not portable").unwrap();
    let error =
        graph_instance_source(&nonportable_path, &anchored, tree, b"", &content).unwrap_err();
    assert!(error.contains("valid LogicalPath"));

    let moved = project.path().with_extension("held");
    fs::rename(project.path(), &moved).unwrap();
    let error = graph_instance_source(&ritual_path, &anchored, tree, b"", &content).unwrap_err();
    assert!(error.contains("held project root"));
    fs::rename(moved, project.path()).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt as _;
        let invalid_path = project
            .path()
            .join(std::ffi::OsString::from_vec(vec![b'n', 0xff, b'm']));
        fs::write(&invalid_path, "not portable").unwrap();
        let error =
            graph_instance_source(&invalid_path, &anchored, tree, b"", &content).unwrap_err();
        assert!(error.contains("not UTF-8"));
    }

    let missing_child = ContentDigest::compute(giwri_domain::DigestDomain::FileContent, b"absent");
    let broken_entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, missing_child).unwrap();
    let broken_record = giwri_domain::TreeRecord::new(vec![broken_entry]).unwrap();
    let broken_tree = content
        .preserve(giwri_domain::DigestDomain::Tree, &broken_record.encode())
        .unwrap()
        .digest();
    let error =
        graph_instance_source(&ritual_path, &anchored, broken_tree, b"", &content).unwrap_err();
    assert_ne!(error, "");
}

pub(super) fn write_ritual(project: &Path, text: &str) -> std::path::PathBuf {
    let path = project.join("r.toml");
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn an_unreadable_machine_config_stops_awaken_before_loading_the_ritual() {
    let project = project();
    let missing = project.path().join("missing-local-config.toml");
    let search = crate::local_config::LocalConfigSearch::new(Some(missing.clone()), None, None);
    let error = run_observed_with_local_config(
        &held(project.path()),
        &project.path().join("not-read.r.toml"),
        &[],
        &[],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut super::unlinked_association_answer,
        2,
    )
    .expect_err("an explicitly named but absent machine config is a refusal");

    assert_eq!(crate::error_code::code(&error), "unreadable_file");
    assert_eq!(error.location(), missing.display().to_string());
    assert_eq!(
        super::unlinked_association_answer(
            &crate::history_association::AssociationQuestion::NoBinding
        )
        .unwrap(),
        crate::history_association::AssociationAnswer::Unlinked
    );
    let admission_error =
        super::graph_instance_admission_error(&missing, "fixture refusal".to_owned());
    assert_eq!(
        crate::error_code::code(&admission_error),
        "graph_instance_admission"
    );
    assert!(admission_error.to_string().contains("fixture refusal"));
}

#[test]
fn a_linear_ritual_resolves_every_summon_unsandboxed() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(sound, "{payload:?}");
    assert_eq!(payload.sandbox, "unsandboxed");
    assert_eq!(payload.visits.len(), 2);
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved")
    );
    assert!(render_summary(&payload).starts_with("ritual succeeded: 1 successes out of 1"));
}

/// A producer whose declared value the consumer reads on its standard
/// input, and whose own captured output is a declared value in turn.
///
/// Both directions of the one-way boundary in one traversal: a `stream`
/// slot finalizing what a payload wrote, and a `stdin` declaration
/// materializing that value as the next payload's standard input.
const READS_STANDARD_INPUT: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"produce\"]\n\n",
    "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"printf 'the declared value'\"]\n",
    "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
    "policy.resolved = [\"consume\"]\n\n",
    "[ritual.summon.consume]\ncommand = [\"sh\", \"-c\", \"cat\"]\n",
    "stdin = { from = \"produce.said\" }\n",
    "slots.echoed = { stream = \"stdout\", kind = \"file\" }\n",
);

/// The value crosses the boundary twice and arrives byte for byte, and the
/// resolved input set records where it came from without claiming it
/// landed anywhere in the view.
#[test]
fn a_declared_value_reaches_the_next_payloads_standard_input() {
    let project = project();
    let path = write_ritual(project.path(), READS_STANDARD_INPUT);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();

    assert!(sound, "{payload:?}");
    assert_eq!(payload.visits.len(), 2);
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved"),
        "{payload:?}"
    );
}

/// One Runtime declaring a payload-secret requirement, delivered through
/// the companion path variable rather than a plaintext environment merge.
const DECLARES_A_SECRET: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\ndefault-runtime = \"agent\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
    "[ritual.runtime.agent]\ncapabilities = []\n",
    "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\n",
    "[ritual.summon.only]\ncommand = [\"true\"]\n",
);

/// `--secret` resolves a declared requirement from the named invocation
/// variable. `CARGO_PKG_NAME` is real and always set for a test binary,
/// so this is a real read of the real invoking environment rather than a
/// value the test fabricated — the same fixture discipline `giwri-engine`'s
/// own secret tests use.
#[test]
fn a_declared_secret_resolves_through_the_secret_flag() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=CARGO_PKG_NAME".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound, "{payload:?}");
}

/// A Runtime that declares a secret and receives no `--secret` selection
/// for it is truthfully `unconfigured`, never silently ambient.
#[test]
fn an_unconfigured_declared_secret_never_launches() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
        .expect("the attempt itself is authorized and its known outcome is reported");
    assert!(!sound, "{payload:?}");
    assert_eq!(payload.visits[0].disposition, "execution_failed");

    // The registered detail code is all the durable record keeps; the
    // live reason must reach the operator instead of evaporating.
    let diagnostic = payload.visits[0]
        .diagnostic
        .as_deref()
        .expect("a known never-launched attempt explains itself");
    assert!(
        diagnostic.contains("could not be delivered"),
        "the diagnostic carries the live prose reason: {diagnostic}"
    );
    assert!(
        render_summary(&payload).contains(diagnostic),
        "and the human summary repeats it beside the disposition"
    );
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition != "resolved" || visit.diagnostic.is_none()),
        "an attempt whose payload ran carries no diagnostic"
    );
}

/// `--secret` must be `<reference>=<VARIABLE>`, and a malformed selection
/// is refused before any Waking is even authorized.
#[test]
fn a_malformed_secret_selection_is_a_located_refusal() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);

    let no_equals = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&no_equals),
        "malformed_secret_selection"
    );
    assert_eq!(no_equals.location(), "--secret");

    let empty_variable = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&empty_variable),
        "malformed_secret_selection"
    );

    let bad_reference = run(
        project.path(),
        &path,
        &[],
        true,
        &["not a name=CARGO_PKG_NAME".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&bad_reference),
        "malformed_secret_selection"
    );

    // A second `=` in the suffix used to be silently folded into the
    // variable name instead of being refused here, deferring the failure
    // into later secret resolution.
    let extra_equals = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=API=KEY".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&extra_equals),
        "malformed_secret_selection"
    );
    assert_eq!(extra_equals.location(), "--secret");

    let leading_digit = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=1BAD".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&leading_digit),
        "malformed_secret_selection"
    );

    let non_portable_character = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=BAD-NAME".to_owned()],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&non_portable_character),
        "malformed_secret_selection"
    );
}

/// A variable name using only the portable set — ASCII letters, digits,
/// and `_`, not starting with a digit — is accepted at `--secret`
/// parsing, the same shape `giwri-grammar`'s
/// [`giwri_grammar::EnvironmentVariableName`] already requires for an
/// authored secret delivery. `a_declared_secret_resolves_through_the_secret_flag`
/// already exercises this end to end with `CARGO_PKG_NAME`; this asserts
/// the same acceptance for an underscore-bearing name that is not itself
/// set in the invoking environment, so the run itself still succeeds and
/// only the later resolution is `unconfigured` — parsing never refuses
/// it as `malformed_secret_selection`.
#[test]
fn an_underscore_bearing_variable_name_is_accepted_by_selection_parsing() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=GIWRI_R4_TEST_VARIABLE_THAT_IS_NEVER_SET".to_owned()],
        None,
        &mut Vec::new(),
    )
    .expect("selection parsing accepts the portable name; only resolution can fail");
    assert!(!sound, "{payload:?}");
    assert_eq!(payload.visits[0].disposition, "execution_failed");
}

/// Every invocation stages a private workspace, and every invocation must
/// take it away again. Before this was a drop guard, a test suite left
/// thousands of `/tmp/giwri-awaken/<uuid>` directories behind, one per
/// `awaken`, because only the ordinary path ever removed anything.
///
/// Both directions are asserted from the same seam: a run that resolves
/// everything, and a run that fails after the workspace already exists —
/// the project root becomes unwritable, which the content store refuses,
/// which is several steps past the creation this test is about.
#[test]
fn an_invocation_removes_its_workspace_whichever_way_it_ends() {
    use std::os::unix::fs::PermissionsExt as _;

    fn left_behind(root: &Path) -> usize {
        fs::read_dir(root).unwrap().count()
    }

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // Never the shared system temporary directory: a test in this suite
    // must not put anything into a place it does not own.
    let workspace_root = TempDir::new().unwrap();

    let (_, sound) = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        workspace_root.path(),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(
        left_behind(workspace_root.path()),
        0,
        "a completed invocation leaves nothing beneath the temporary root"
    );

    // A project of its own, because the engine-private root the first run
    // already created beneath the first project would be writable whatever
    // the project directory's own mode says.
    let refusing = TempDir::new().unwrap();
    // The invocation establishes what it may observe before it opens any
    // substrate, so the refused project still needs the configuration that
    // says so — the refusal under test is the unwritable substrate, not a
    // missing envelope.
    fs::write(
            refusing.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();
    let refused_path = write_ritual(refusing.path(), LINEAR);
    let mut permissions = fs::metadata(refusing.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(refusing.path(), permissions.clone()).unwrap();
    let error = run_observed(
        &held(refusing.path()),
        &refused_path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        workspace_root.path(),
        &mut Vec::new(),
    )
    .unwrap_err();
    permissions.set_mode(0o755);
    fs::set_permissions(refusing.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
    assert_eq!(
        left_behind(workspace_root.path()),
        0,
        "and a failing one leaves nothing either"
    );
}

/// `report`'s `file`-kind slot is produced but never consumed by
/// [`LINEAR`]; a third Summon reading it downstream is the only way to
/// reach the `file`-kind branch of `view_spec` rather than only its
/// `tree`-kind sibling.
#[test]
fn a_downstream_summon_may_read_a_file_kind_slot() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"produce\"]\n\n",
        "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"echo hi > work/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/work/\" }]\n",
        "slots.report = { path = \"/work/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"cat\", \"in.txt\"]\n",
        "input = [{ from = \"produce.report\", target = \"/in.txt\", access = \"read\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(sound, "{payload:?}");
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved")
    );
}

/// Two entries whose Summons disagree at one shared target contradict:
/// the consumer's Activation is `input_conflicted`, recorded rather than
/// returned as an error, and its own downstream successor is skipped by
/// the ordinary AND-join rather than by a second rule.
#[test]
fn contradicting_inputs_at_one_target_are_input_conflicted_not_an_error() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "]\n",
    );
    let path = write_ritual(project.path(), text);
    let (payload, sound) = run(
        project.path(),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(!sound);
    let consume = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "consume")
        .unwrap();
    assert_eq!(consume.disposition, "input_conflicted");
    assert!(consume.attempted);
}

/// As above, but the record of the witnessed conflict itself never
/// becomes durable: a genuine infrastructure failure in
/// `record_input_conflict`, reported as `input_conflicted` in the
/// *error* sense rather than recorded as the ordinary terminal
/// disposition.
#[test]
fn a_conflict_record_that_never_becomes_durable_is_a_located_infrastructure_error() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "]\n",
    );
    let path = write_ritual(project.path(), text);
    // The admission Capture and pinned graph-root pair are the first two
    // crossings. `a` and `b` each then cross six times (their Activation,
    // resolved input set, the bootstrap Runtime's `RuntimeResolution`
    // and `RuntimeResolutionResult` (R3), their Waking, then their
    // terminal group), and their two policy decisions; `consume`'s Activation
    // is crossing seventeen and its conflict record is crossing eighteen,
    // which this observer aborts.
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        18,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "input_conflicted");
}

/// Locks CAS objects immediately after a chosen transaction has become
/// durable. This lets the test reach consumer input resolution only after
/// its Activation provenance is safely recorded.
struct LockObjectsAfterTransaction {
    objects_directory: std::path::PathBuf,
    remaining: AtomicU32,
}

impl DurabilityObserver for LockObjectsAfterTransaction {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        use std::os::unix::fs::PermissionsExt as _;

        if point == RegistryFailPoint::AfterFinalizationBarrier
            && self.remaining.fetch_sub(1, Ordering::SeqCst) == 1
        {
            let mut permissions = fs::metadata(&self.objects_directory)
                .expect("the fixture object store remains present")
                .permissions();
            permissions.set_mode(0o000);
            fs::set_permissions(&self.objects_directory, permissions)
                .expect("the fixture object directory can be sealed");
        }
        Continue::Proceed
    }
}

/// As the conflict-recording infrastructure failure above, but for
/// `resolve_inputs` itself: two independent Summons each resolve a real
/// `tree` slot, a downstream consumer declares one input nested inside
/// the other (a genuine `Contains` overlap, which composing requires
/// actually reading the broader tree's content to check), and the
/// project's object store is made unreadable the instant both producers
/// have finished — before the consumer is ever decided.
#[test]
fn resolve_inputs_failing_inside_a_real_run_is_a_located_infrastructure_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\n",
        "command = [\"sh\", \"-c\", \"mkdir -p dist/dir && echo hi > dist/dir/f.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.b]\n",
        "command = [\"sh\", \"-c\", \"mkdir -p dist/dir && echo hi > dist/dir/f.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.artifacts\", target = \"/x/\", access = \"read\" },\n",
        "  { from = \"b.artifacts\", target = \"/x/dir/\", access = \"read\" },\n",
        "]\n",
    );
    let path = write_ritual(project.path(), text);
    let objects_directory = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store")
        .join("objects");
    // Capture + graph root (2), then two complete producer Activations
    // (6 transactions each) and their two policy decisions, then the
    // consumer's Activation (17).
    let observer = Arc::new(LockObjectsAfterTransaction {
        objects_directory: objects_directory.clone(),
        remaining: AtomicU32::new(17),
    });

    let error = run_observed(
        &held(project.path()),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    let mut permissions = fs::metadata(&objects_directory).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&objects_directory, permissions).unwrap();

    assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
}

#[test]
fn several_entries_require_explicit_selection() {
    let project = project();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "no_entry_selected");

    let error = run(
        project.path(),
        &path,
        &["nope".to_owned()],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "undeclared_entry");

    let (payload, sound) = run(
        project.path(),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
}

#[test]
fn an_invalid_entry_name_is_a_located_error() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(
        project.path(),
        &path,
        &["not a name".to_owned()],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "invalid_entry_name");
}

#[test]
fn a_workspace_root_the_engine_cannot_create_beneath_reports_a_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);

    // A dedicated, per-test workspace root (never the shared system
    // temporary directory every concurrently running test and every
    // real `awaken` invocation also uses), locked down before the
    // executor's own per-invocation subdirectory can be created beneath
    // it.
    let workspace_parent = TempDir::new().unwrap();
    let mut permissions = fs::metadata(workspace_parent.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(workspace_parent.path(), permissions.clone()).unwrap();

    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        workspace_parent.path(),
        &mut Vec::new(),
    )
    .unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(workspace_parent.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_project_root_the_engine_cannot_write_beneath_reports_a_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let mut permissions = fs::metadata(project.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(project.path(), permissions.clone()).unwrap();

    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(project.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_registry_the_engine_cannot_create_reports_its_own_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    LocalObjectStore::observed_by(project.path(), DurabilityObservation::unobserved()).unwrap();

    let store_directory = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store");
    let mut permissions = fs::metadata(&store_directory).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(&store_directory, permissions.clone()).unwrap();

    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(&store_directory, permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

/// The object store is the second substrate component to open: the
/// shared metadata file's content-index role creates fine beneath a
/// writable `store`, and then the object store's own layout is refused
/// because a file squats where its directories belong.
#[test]
fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);

    let store_directory = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store");
    fs::create_dir_all(&store_directory).unwrap();
    fs::write(store_directory.join("objects"), b"a file, not a directory").unwrap();

    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_broken_document_fails_before_any_execution() {
    let project = project();
    let path = write_ritual(project.path(), "giwri_schema = ");
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "syntax");
}

/// An `edit` binding with no corresponding declared input has no base to
/// edit. Static graph validation reasons about scope refinement and
/// overlap, never about assembly-time source availability, so this
/// Ritual is a legitimate authored document that only fails once
/// `awaken` actually tries to stage it — a genuine infrastructure/
/// declaration failure this slice reports as `execution_staging_failed`,
/// never a silent success.
#[test]
fn an_edit_binding_with_no_base_fails_staging_rather_than_execution() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"broken\"]\n\n",
        "[ritual.summon.broken]\ncommand = [\"true\"]\n",
        "binding = [{ kind = \"edit\", path = \"/foo/\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "execution_staging_failed");
}

/// Without the flag, the run is sandboxed or it does not happen. Which of
/// those two a host produces is a property of the host — a machine with the
/// package installed and its profile loaded provides isolation, a build
/// host or CI runner does not — so this asserts the law rather than either
/// outcome: no invocation without `--unsandboxed` ever runs unsandboxed.
#[test]
fn without_unsandboxed_a_run_is_either_isolated_or_refused() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // Asserted without branching on the host's answer, so that both hosts
    // exercise the same statement: the outcome is rendered and the one
    // thing it must never say is looked for. A refusal names
    // `--unsandboxed` as its locus, so the field is matched rather than
    // the word.
    let outcome = format!(
        "{:?}",
        run(
            project.path(),
            &path,
            &[],
            false,
            &[],
            None,
            &mut Vec::new()
        )
    );
    assert!(
        !outcome.contains("sandbox: \"unsandboxed\""),
        "without the flag a run is isolated or refused, never degraded: {outcome}"
    );

    // BSIE-S1 strengthens the same law one step further, and states the
    // stronger half deterministically rather than leaving it to whatever
    // this host happens to provide: "isolated" now means a helper the host
    // will actually confine, so *no* origin admits one it will not. The
    // helper below is a file this test created, which is therefore owned by
    // the test user rather than root — the honest state of any helper
    // outside a package — and every origin in the resolution order is
    // asked about it, so a future fourth origin that quietly warned and ran
    // would fail here rather than pass unnoticed.
    let dir = TempDir::new().unwrap();
    let helper = dir.path().join("giwri-sandbox-helper");
    std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
    for origin in giwri_sandbox::HelperOrigin::ALL {
        let installed = InstalledHelper::new(&helper, origin);
        assert!(
            select_resolved_sandbox(Ok(installed), project.path(), &mut Vec::new()).is_err(),
            "a {origin} helper this host will not confine must never run a payload by default"
        );
    }
}

#[test]
fn a_failing_command_is_reported_as_a_terminal_disposition_not_an_error() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
    );
    let path = write_ritual(project.path(), text);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(!sound);
    assert_eq!(payload.visits[0].disposition, "execution_failed");
    let outcome = payload
        .outcome
        .as_ref()
        .expect("authoritative outcome projection");
    assert_eq!(outcome.successes, 0);
    assert_eq!(outcome.failures, 1);
    assert_eq!(outcome.success_fraction.as_deref(), Some("0/1"));
    assert!(render_summary(&payload).contains("not resolved"));
}

/// A two-Summon Ritual whose producer fails, so its downstream consumer
/// is skipped by the ordinary AND-join.
const PRODUCER_FAILS: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
    "[ritual.summon.build]\ncommand = [\"false\"]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n\n",
    "[ritual.summon.report]\ncommand = [\"true\"]\n",
    "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
);

/// A failed producer's default policy activates nothing, so its
/// `from`-consuming downstream Summon is `skipped` by the ordinary
/// AND-join — reported as `attempted: false`, and (under `--events`) as
/// its own `activation_skipped` event, never `decide`d at all.
#[test]
fn a_downstream_consumer_of_a_failed_producer_is_skipped_not_attempted() {
    let project = project();
    let path = write_ritual(project.path(), PRODUCER_FAILS);
    let mut events = Vec::new();
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut events),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(!sound);
    let report = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "report")
        .unwrap();
    assert_eq!(report.disposition, "skipped");
    assert!(!report.attempted);

    let rendered = String::from_utf8(events).unwrap();
    assert!(
        rendered.contains("\"kind\":\"activation_skipped\""),
        "{rendered}"
    );
    assert!(rendered.contains("\"summon\":\"report\""), "{rendered}");
}

/// A `Write` sink that refuses every write: the broken end of an
/// `--events` pipe, observed on the very first event.
struct RefuseEveryWrite;

impl std::io::Write for RefuseEveryWrite {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("the event sink is closed"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// An invocation that promised to stream every authoritative fact and
/// cannot deliver even the first one must fail, never report success
/// over a truncated stream.
#[test]
fn a_sink_that_refuses_the_first_event_fails_the_invocation() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let mut sink = RefuseEveryWrite;
    std::io::Write::flush(&mut sink).expect("refusal is per write; flush buffers nothing");
    let error = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut sink),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "event_stream_unwritable");
}

/// A `Write` sink that accepts every event until the stream carries an
/// `activation_skipped` event, then refuses. `write_event`'s `writeln!`
/// may split one NDJSON line across several `write` calls (the formatted
/// content, then the newline), so this matches on the accumulated bytes
/// rather than on any single call or call count.
struct FailOnSkip {
    buffered: String,
}

impl std::io::Write for FailOnSkip {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.buffered.push_str(&String::from_utf8_lossy(buf));
        if self.buffered.contains("activation_skipped") {
            return Err(std::io::Error::other("the event sink closed at the skip"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The skip notification is as much a promised fact as a terminal
/// disposition: a sink that swallows the run's Waking events but refuses
/// the `activation_skipped` line still fails the invocation.
#[test]
fn a_sink_that_refuses_the_skip_event_fails_the_invocation() {
    let project = project();
    let path = write_ritual(project.path(), PRODUCER_FAILS);
    let mut sink = FailOnSkip {
        buffered: String::new(),
    };
    std::io::Write::flush(&mut sink).expect("refusal is per write; flush buffers nothing");
    let error = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut sink),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "event_stream_unwritable");
}

/// The same skip with no `--events` sink at all: the notification has
/// nowhere to go and the invocation still completes and reports the skip
/// in its terminal payload.
#[test]
fn a_skip_with_no_event_sink_completes_without_a_stream() {
    let project = project();
    let path = write_ritual(project.path(), PRODUCER_FAILS);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(!sound);
    let report = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "report")
        .unwrap();
    assert_eq!(report.disposition, "skipped");
    assert!(!report.attempted);
}

/// With no `--entry` given, a single-entry Ritual auto-selects its sole
/// entry — and the terminal payload reports that effective selection, not
/// the empty argv it was derived from.
#[test]
fn a_sole_declared_entry_is_reported_even_when_none_was_selected() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["build".to_owned()]);
}

/// A repeated `--entry` flag selects its entry once, and the terminal
/// payload reports the deduplicated selection the traversal actually
/// received, in canonical name order.
#[test]
fn duplicate_entry_flags_are_reported_once_in_canonical_order() {
    let project = project();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let (payload, sound) = run(
        project.path(),
        &path,
        &["b".to_owned(), "a".to_owned(), "a".to_owned()],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
}

#[test]
fn an_evidence_from_input_is_a_located_refusal() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        "input = [{ evidence-from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "unsupported_evidence_input"
    );
}

#[test]
fn unsupported_semantic_input_is_refused_before_instance_admission() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/result.json\", kind = \"json\", shape = { type = \"enum\", values = [\"ok\"] } }\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [{ from = \"build.result\", env = \"RESULT\" }]\n",
    );
    let path = write_ritual(project.path(), text);

    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
        .expect_err("the bounded routed runtime refuses unresolved typed delivery");

    assert_eq!(crate::error_code::code(&error), "unsupported_execution");
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation)
        .expect("the opened preflight project has a readable store");
    let registry =
        DurableRecordRegistry::observed_by_with_content_index(content, observation, index.as_ref());
    assert!(
        registry
            .enumerate(Some(RecordKind::GraphInstance))
            .expect("the GraphInstance family enumerates")
            .is_empty(),
        "preflight refusal must happen before durable instance admission"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::Capture))
            .expect("the Capture family enumerates")
            .is_empty(),
        "preflight refusal must not observe or persist an admission Capture"
    );
}

/// The instance-initial project state is a real pinned value, not a
/// refusal: an entry that binds `project.capture` reads what the admission
/// Capture observed, and reads it from the Capture observation rather than
/// from an Activation resolution no boundary transition ever produced.
#[test]
fn project_capture_is_pinned_at_admission_and_bound_by_its_consumers() {
    let project = project();
    fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/seen.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.seen = { path = \"/out/seen.txt\", kind = \"file\" }\n",
    );
    let path = write_ritual(project.path(), text);
    let (rendered, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(sound, "the admitted project state resolves the entry");
    assert_eq!(rendered.visits.len(), 1);
    assert_eq!(rendered.visits[0].disposition, "resolved");
}

/// Exactly one Capture admits the instance, however many consumers bind
/// `project.capture` and wherever in the graph they sit. Two consumers at
/// two different ranks are the shape that would expose a lazily scheduled
/// hidden Capture: each would observe on first reference, and the count
/// would follow the traversal.
#[test]
fn one_capture_admits_the_instance_however_many_consumers_bind_it() {
    let project = project();
    fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"first\"]\n\n",
        "[ritual.summon.first]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/one.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.one = { path = \"/out/one.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"second\"]\n\n",
        "[ritual.summon.second]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/two.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.two = { path = \"/out/two.txt\", kind = \"file\" }\n",
    );
    let path = write_ritual(project.path(), text);
    let (rendered, sound) =
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap();
    assert!(sound);
    assert_eq!(rendered.visits.len(), 2);

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let captures = registry
        .enumerate(Some(giwri_domain::RecordKind::Capture))
        .unwrap();
    assert_eq!(
        captures.len(),
        1,
        "admission Capture happens once per GraphInstance, not once per consumer"
    );
}

/// What an invocation may observe is established before anything else it
/// does: a project whose `[capture]` envelope cannot be read never opens a
/// substrate, never admits an instance, and never reaches a traversal, so
/// no entry runs and no Waking is attempted.
///
/// The refusal is the ordinary unreadable-file one every command gives for
/// the same file, because it is the same reading — taken once, here, and
/// carried to admission rather than taken again there.
#[test]
fn an_unreadable_capture_envelope_never_begins_execution() {
    let project = project();
    let configuration = project.path().join("giwri.toml");
    fs::remove_file(&configuration).unwrap();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "unreadable_file");
    assert_eq!(error.location(), configuration.display().to_string());
}

/// An envelope that reads fine but a Capture that cannot be made durable
/// is the same admission failure: the instance-initial fact was never
/// recorded, so there is nothing for `project.capture` to name.
#[test]
fn an_unrecordable_admission_capture_stops_the_instance() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        1,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &std::env::temp_dir(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
}

/// A malformed `giwri.toml` stops the invocation for the same reason and in
/// the same place: what it is allowed to observe has not been established,
/// so nothing observes anything.
#[test]
fn an_unparseable_capture_envelope_never_begins_execution() {
    let project = project();
    fs::write(project.path().join("giwri.toml"), "giwri_schema = ").unwrap();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_ne!(
        crate::error_code::code(&error),
        "graph_instance_admission",
        "the envelope is refused where it is read, before an instance is admitted"
    );
    assert_ne!(error.to_string(), "");
}

/// A useless authored narrowing is a warning on an admission that
/// succeeded, and it reaches the caller as soon as the envelope parses.
/// A project whose own scope demands `refuse` never reaches an Activation:
/// admission refuses first, with its own code rather than the generic
/// admission failure.
#[test]
fn an_unmapped_node_under_refuse_stops_the_instance_before_any_activation() {
    let project = project();
    fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"r.toml\"]\nunmapped = \"refuse\"\n"
            ),
        )
        .unwrap();
    fs::write(project.path().join("unspoken.txt"), "nobody said\n").unwrap();
    let path = write_ritual(project.path(), TWO_ENTRIES);

    let mut warnings = Vec::new();
    let refused = run(
        project.path(),
        &path,
        &["a".to_owned()],
        true,
        &[],
        None,
        &mut warnings,
    )
    .expect_err("the project's own scope demands the refusal");

    assert_eq!(
        crate::error_code::code(&refused),
        "capture_unmapped_refused",
        "not folded into graph_instance_admission: {refused}"
    );
    assert_eq!(refused.location(), project.path().display().to_string());
    assert!(
        refused.to_string().contains("unspoken.txt"),
        "the refusal names the node: {refused}"
    );
    assert!(
        warnings.is_empty(),
        "a refused admission reports no host warning, because it recorded nothing"
    );
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the substrate opens");
    assert!(
        index.enumerate().unwrap().is_empty(),
        "refusal leaves no CAS objects"
    );
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    for kind in [
        RecordKind::Capture,
        RecordKind::GraphInstance,
        RecordKind::ExecutionContinuation,
        RecordKind::Activation,
    ] {
        assert_eq!(
            registry.enumerate(Some(kind)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }
    let source_digest = ContentDigest::compute(
        giwri_domain::DigestDomain::DefinitionText,
        &fs::read(path).expect("the loaded definition remains on disk"),
    );
    assert!(
        !content.contains(&source_digest).unwrap(),
        "refusal happens before the source DefinitionText is preserved"
    );
}

#[test]
fn a_useless_admission_narrowing_warns_without_stopping_the_instance() {
    let project = project();
    fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src\"]\nexclude = [\"docs/api\", \"docs\"]\n"
            ),
        )
        .unwrap();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let mut warnings = Vec::new();
    let (_, sound) = run(
        project.path(),
        &path,
        &["a".to_owned()],
        true,
        &[],
        None,
        &mut warnings,
    )
    .unwrap();
    assert!(sound);
    // Both families reach the operator on this path: the authored
    // narrowing, seeded from the configuration before anything ran, and the
    // admission walk's own observation that the grant never spoke for the
    // Ritual document sitting beside it.
    assert_eq!(
        warnings
            .iter()
            .map(|warning| (warning.code.as_str(), warning.location.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("exclude_covered_by_exclude", "capture.exclude[0]"),
            ("capture_unmapped", "r.toml"),
        ]
    );

    // And the same warning survives an invocation that never gets as far as
    // admitting anything. The warning belongs to the configuration, which
    // is read first; a stage that fails after it — a document that will not
    // load, a sandbox helper the host will not provide — has nothing to say
    // about whether the narrowing was useless.
    let mut warnings = Vec::new();
    run(
        project.path(),
        &project.path().join("absent.toml"),
        &["a".to_owned()],
        true,
        &[],
        None,
        &mut warnings,
    )
    .expect_err("there is no such Ritual document");
    assert_eq!(
        warnings.len(),
        1,
        "the configuration's warning outlives the refusal that followed it"
    );
    assert_eq!(warnings[0].code, "exclude_covered_by_exclude");
}

#[test]
fn capture_warnings_survive_a_malformed_secret_selection() {
    let project = project();
    fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n"
            ),
        )
        .unwrap();
    let mut warnings = Vec::new();

    let error = run(
        project.path(),
        &project.path().join("not-loaded.toml"),
        &[],
        true,
        &["malformed".to_owned()],
        None,
        &mut warnings,
    )
    .expect_err("the malformed selection is refused");

    assert_eq!(
        crate::error_code::code(&error),
        "malformed_secret_selection"
    );
    assert_eq!(
        warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect::<Vec<_>>(),
        ["exclude_covered_by_exclude"],
        "the config warning is seeded before parsing --secret"
    );
}

#[test]
fn a_collection_input_is_a_located_refusal() {
    let project = project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"list\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"sh\", \"-c\", \"echo '[]' > out/manifest.json\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.items = { path = \"/out/manifest.json\", kind = \"collection\" }\n",
        "policy.resolved = [\"use-items\"]\n\n",
        "[ritual.summon.use-items]\ncommand = [\"true\"]\n",
        "input = [{ from = \"list.items\", target = \"/in/\", access = \"read\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let error = run(project.path(), &path, &[], true, &[], None, &mut Vec::new()).unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "unsupported_collection_input"
    );
}

/// A `Write` adapter that snapshots how many durability boundaries a
/// shared [`RecordingDurability`] had already reached immediately before
/// each fragment of an NDJSON line is written.
struct Ordered<'a> {
    buffer: &'a mut Vec<u8>,
    recorder: Arc<RecordingDurability>,
    snapshots: Vec<usize>,
}

impl std::io::Write for Ordered<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.snapshots.push(self.recorder.points().len());
        self.buffer.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Activation provenance and the run-root records precede input
/// resolution. Losing the resolved-input record still stops the attempt
/// before any authority exists to run it, and is a dataflow-infrastructure
/// failure rather than an authorization failure.
#[test]
fn an_unrecordable_resolved_input_set_stops_the_activation_before_authorization() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        4,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
}

/// R3: when the bootstrap Runtime's own `RuntimeResolution` cannot be
/// made durable, `awaken` reports it distinctly from an authorization
/// failure — no Waking is even attempted, because no provider work was
/// ever authorized.
#[test]
fn a_bootstrap_runtime_resolution_failure_is_reported_distinctly() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // The fifth crossing is `build`'s own `RuntimeResolution` admission:
    // Capture, root, Activation, and the resolved empty input set precede
    // it.
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        5,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "execution_runtime_unavailable"
    );
}

#[test]
fn an_authorization_failure_stops_the_waking_before_it_ever_runs() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // Capture, the graph root, Activation, resolved inputs, and both
    // bootstrap Runtime records precede `build`'s Waking.
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        7,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "execution_authorization_failed"
    );
}

#[test]
fn an_unobserved_terminal_group_is_distinguished_from_an_authorization_failure() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // One crossing beyond the authorization-failure case: its Waking
    // finalizes, and its terminal group is stopped instead.
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        8,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "execution_unobserved");
}

/// This crate links its own compiled copy of `giwri_engine`'s generic
/// `Executor` and the `Attempt`/`ExecutionFailure` surface it returns.
/// The production code above only ever pattern-matches
/// `ExecutionFailure`'s variants and reads `Attempt::disposition()`/
/// `fate()`; it never calls the other accessors those types expose. This
/// test calls `giwri_engine::Executor` the same direct way `giwri_engine`'s
/// own tests do, and exercises the rest of that surface, so this crate's
/// separately linked copy of it is exercised too.
#[test]
fn the_attempt_and_execution_failure_surface_this_crate_never_calls_directly_still_works() {
    let first_project = project();
    let path = write_ritual(first_project.path(), LINEAR);
    let document = fs::read_to_string(&path).unwrap();
    let ritual = giwri_grammar::RitualDocument::parse(&document)
        .unwrap()
        .ritual;
    let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(first_project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(first_project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(first_project.path());
    // The same concrete `Sandbox` wrapper `select_sandbox` hands the
    // production `Engine`, rather than `Unsandboxed` directly: a
    // different concrete `Sandbox` type parameter is a distinct
    // monomorphization of `Executor::execute` with its own separate
    // coverage, and this test's point is to exercise the copy this
    // crate's production code and its other tests already share.
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name.clone(),
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        first_project.path().join("work"),
        ExecutorInstanceId::generate(),
    );
    let attempt = executor
        .execute(&plan, runtime)
        .expect("the attempt completed")
        .expect_attempted();

    assert_eq!(attempt.disposition(), Disposition::Resolved);
    assert!(!attempt.left_activation_unresolved());
    assert_eq!(attempt.waking().waking().as_uuid().get_version_num(), 7);
    assert!(registry.lookup(attempt.result().id()).unwrap().is_some());
    assert_eq!(giwri_engine::observed_slots(&attempt).len(), 1);
    let _ = giwri_engine::retained_evidence(&attempt);

    // A second attempt, whose own registry transaction (the third
    // crossing, after the bootstrap Runtime's two admissions) is
    // interrupted, distinctly from that success.
    let second_project = project();
    let second_objects = LocalObjectStore::create(second_project.path()).unwrap();
    let second_content = Arc::new(ContentStore::new(second_objects));
    let second_registry = DurableRecordRegistry::observed_by(
        second_project.path(),
        second_content.clone(),
        DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            3,
        ))),
    )
    .unwrap();
    let second_executor = Executor::new(
        &second_content,
        &second_registry,
        &sandbox,
        &cache,
        second_project.path().join("work"),
        ExecutorInstanceId::generate(),
    );
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let failure = second_executor
        .execute(&plan, runtime)
        .expect_err("the Waking's own transaction was interrupted");

    assert!(matches!(failure, ExecutionFailure::Authorization(_)));
    assert_eq!(failure.ambiguous_waking(), None);
    assert!(!failure.may_have_executed());
    assert!(
        failure
            .to_string()
            .contains("the Waking could not be made authoritative")
    );
}

/// `giwri-cli` links its own compiled copy of the private
/// `ObservationFailure` conversion path `giwri_engine::waking::Executor`
/// reports a genuinely unreadable slot through. This drives a real
/// process — through this crate's own linked `Executor::execute` — that
/// really exits `0` and really leaves its declared slot unreadable, so
/// that copy is exercised by an actual failure rather than only by
/// pattern-matching `ExecutionFailure`'s already-known variants, which is
/// all the production mapping above ever does.
#[test]
fn an_unreadable_slot_after_a_real_process_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", ",
        "\"printf x > dist/report.txt && chmod 000 dist/report.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );
    let ritual = giwri_grammar::RitualDocument::parse(document)
        .unwrap()
        .ritual;
    let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor
        .execute(&plan, runtime)
        .expect_err("the process exited 0 but its declared slot could not be read back");

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "a permission-denied slot read is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    assert!(failure.to_string().contains("may have executed"));
    assert!(
        failure.ambiguous_waking().is_some(),
        "the process really ran under an authoritative Waking"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty(),
        "a permission-denied read invents no terminal outcome"
    );
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the permission-denied read that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the read error too"
    );
}

/// The sibling of the slot-observation case above: the declared slot is
/// perfectly readable, but a second, undeclared file the same `create`
/// binding also produced is not, so the failure surfaces during harvest
/// rather than during slot observation — a genuinely different arm of
/// the same private `ObservationFailure` conversion path, driven the
/// same direct way through this crate's own linked `Executor::execute`.
#[test]
fn an_unreadable_harvest_candidate_after_a_real_process_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", ",
        "\"printf x > dist/report.txt && printf y > dist/other.txt \
              && chmod 000 dist/other.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );
    let ritual = giwri_grammar::RitualDocument::parse(document)
        .unwrap()
        .ritual;
    let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor.execute(&plan, runtime).expect_err(
        "the declared slot could be read but an undeclared sibling in the same scope \
             could not be harvested",
    );

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "a permission-denied harvest read is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty(),
        "a permission-denied read invents no terminal outcome"
    );
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the permission-denied read that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the read error too"
    );
}

/// The third arm of the same private `ObservationFailure` conversion
/// path: the process really runs and every observation of it succeeds,
/// but the terminal group's own registry transaction cannot be made
/// durable, so the boxed cause this crate's linked `Executor::execute`
/// hands back is an `ExecutionRecordError` rather than a filesystem one.
#[test]
fn a_terminal_group_that_cannot_be_recorded_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        "giwri_schema = \"0.5.1\"\n\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n",
    );
    let ritual = giwri_grammar::RitualDocument::parse(document)
        .unwrap()
        .ritual;
    let graph = giwri_ritual::ValidatedRitual::validate(ritual).unwrap();
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(&graph, &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    // The bootstrap Runtime's two admissions and the Waking's own
    // transaction are the first three crossings; the terminal group's is
    // the fourth, which this observer stops.
    let registry = DurableRecordRegistry::observed_by(
        project.path(),
        content.clone(),
        DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            4,
        ))),
    )
    .unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(Vec::new()),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor
        .execute(&plan, runtime)
        .expect_err("the terminal group's own transaction was interrupted");

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "an unrecordable terminal group is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the storage failure that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the storage \
             failure too"
    );
}

#[test]
fn select_real_sandbox_chooses_by_availability_alone() {
    let selected = select_real_sandbox(
        LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"),
        &giwri_sandbox::Availability::Available,
    )
    .unwrap();
    assert_eq!(selected.kind(), SandboxKind::LinuxNamespaces);

    // A representative diagnosis, produced by a real probe of a helper that
    // is definitely not there. Probing the packaged path would make this
    // assertion a property of the machine running the suite rather than of
    // the composition: a host with the package installed answers
    // `Available`.
    let scratch = TempDir::new().unwrap();
    let absent = scratch.path().join("giwri-sandbox-helper");
    let unavailable = probe(
        &LinuxNamespaceSandbox::unconfined_at(&absent),
        scratch.path().join("sandbox-probe"),
    );
    assert!(!unavailable.is_available());
    assert!(
        unavailable
            .to_string()
            .contains(&absent.display().to_string()),
        "the refusal names the helper that was probed: {unavailable}"
    );

    let refused = select_real_sandbox(LinuxNamespaceSandbox::unconfined_at(&absent), &unavailable)
        .unwrap_err();
    assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
}

/// The trusted path constructs through `confined`: /bin/true is root-owned
/// and unwritable — the trust shape of a packaged install — so selection
/// reaches the probe with no warning, and the probe then refuses a binary
/// that speaks no sandbox protocol.
#[test]
fn a_helper_the_host_confines_is_selected_without_a_trust_warning() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    let installed = InstalledHelper::new(TRUSTED_FILE, giwri_sandbox::HelperOrigin::Packaged);
    let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
        .expect_err("a trusted file that is not a helper answers no report");
    assert_eq!(
        crate::error_code::code(&refused),
        "sandbox_unavailable",
        "{refused:?}"
    );
    assert!(
        warnings.is_empty(),
        "a helper the host confines warns about nothing: {warnings:?}"
    );
}

/// Absence is unavailability, not an operator's insecure choice: no
/// warning, no tamper refusal, and the probe names what is missing.
#[test]
fn an_absent_helper_is_unavailability_with_no_trust_verdict() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    let installed = InstalledHelper::new(
        scratch.path().join("absent-helper"),
        giwri_sandbox::HelperOrigin::Override,
    );
    let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
        .expect_err("nothing is installed to select");
    assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
    assert!(
        warnings.is_empty(),
        "absence is not an insecure choice to warn about: {warnings:?}"
    );
}

/// Every way the helper can fail to resolve is a refusal, attributed to
/// whichever of the two things the operator got wrong.
#[test]
fn an_unresolvable_helper_is_refused_and_located_where_the_fault_is() {
    let stated = unresolvable_helper(&HelperResolutionError::OverrideRelative(
        "target/debug/giwri-sandbox-helper".into(),
    ));
    assert_eq!(crate::error_code::code(&stated), "sandbox_unavailable");
    let rendered = stated.to_string();
    assert!(
        rendered.contains(giwri_sandbox::HELPER_PATH_VARIABLE),
        "a bad override is located at the variable, not the flag: {rendered}"
    );
    assert!(rendered.contains("absolute path"), "{rendered}");

    let absent = unresolvable_helper(&HelperResolutionError::OverrideAbsent(
        "/nowhere/giwri-sandbox-helper".into(),
    ));
    assert!(
        absent
            .to_string()
            .contains(giwri_sandbox::HELPER_PATH_VARIABLE)
    );

    let uninstalled = unresolvable_helper(&HelperResolutionError::NotInstalled(vec![
        giwri_sandbox::PACKAGED_HELPER_PATH.into(),
    ]));
    let rendered = uninstalled.to_string();
    assert_eq!(crate::error_code::code(&uninstalled), "sandbox_unavailable");
    assert!(
        rendered.contains("--unsandboxed"),
        "nothing installed is the flag's question, not the variable's: {rendered}"
    );
    assert!(rendered.contains(giwri_sandbox::PACKAGED_HELPER_PATH));
}

/// Both ways the default path can refuse, and the one way it does not.
/// Neither refusal depends on what happens to be installed: the resolution
/// is handed in.
#[test]
fn the_default_path_refuses_whether_the_helper_cannot_be_named_or_cannot_be_run() {
    let scratch = TempDir::new().unwrap();

    let mut warnings = Vec::new();
    let unnamed = select_resolved_sandbox(
        Err(HelperResolutionError::NotInstalled(vec![
            giwri_sandbox::PACKAGED_HELPER_PATH.into(),
        ])),
        scratch.path(),
        &mut warnings,
    )
    .expect_err("a helper that cannot be named cannot be probed");
    assert_eq!(crate::error_code::code(&unnamed), "sandbox_unavailable");
    assert!(
        warnings.is_empty(),
        "an unresolvable helper shadows nothing"
    );

    // A helper that *is* named and is not there: this reaches the real
    // probe, which is the composition under test. The path is one this test
    // owns and has not created, so the probe refuses on every host —
    // naming the packaged path here would instead assert that the machine
    // running the suite has no giwri package installed.
    let missing = scratch.path().join("giwri-sandbox-helper");
    let named = select_resolved_sandbox(
        Ok(InstalledHelper::new(
            &missing,
            giwri_sandbox::HelperOrigin::Packaged,
        )),
        scratch.path(),
        &mut warnings,
    )
    .expect_err("a helper that is not there cannot provide isolation");
    assert_eq!(crate::error_code::code(&named), "sandbox_unavailable");
    assert!(
        named.to_string().contains(&missing.display().to_string()),
        "the refusal names the helper that was probed: {named}"
    );
    assert!(
        warnings.is_empty(),
        "a resolution that named nothing to shadow warns about nothing"
    );
}

/// BSIE-S1: a helper the host will not confine never runs a payload on the
/// default path, whatever its origin. A packaged one is a tamper indicator
/// and refuses as `sandbox_helper_unauthenticated`; an override or
/// development one is not tamper but is equally unconfinable, and refuses
/// as `sandbox_helper_unconfined` located at the flag that is the
/// operator's actual remedy.
#[test]
fn an_unconfinable_helper_is_refused_whatever_its_origin() {
    // A file this test can create is owned by the test user, not root, so
    // it fails authentication — the honest state of any helper on a dev
    // host, which is exactly what the policy must decide on.
    let dir = TempDir::new().unwrap();
    let helper = dir.path().join("giwri-sandbox-helper");
    std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
    let scratch = TempDir::new().unwrap();

    // Packaged and unauthenticated: refused as a tamper indicator, before
    // any probe, with the stable machine code.
    let packaged = InstalledHelper::new(helper.clone(), giwri_sandbox::HelperOrigin::Packaged);
    let mut warnings = Vec::new();
    let refused = select_resolved_sandbox(Ok(packaged), scratch.path(), &mut warnings)
        .expect_err("an unauthenticated packaged helper is refused");
    assert_eq!(
        crate::error_code::code(&refused),
        "sandbox_helper_unauthenticated"
    );
    assert!(refused.to_string().contains("will confine"));

    // Override and development: also refused, and refused before the probe,
    // because whether this host could otherwise establish namespaces is not
    // the question — the helper it would establish them through is one no
    // profile can attach to. The refusal is a different fact from the
    // packaged one and says so, and it is located at `--unsandboxed`
    // because that flag is the remedy: an explicitly chosen run whose
    // recorded sandbox kind is the truth about it.
    for origin in [
        giwri_sandbox::HelperOrigin::Override,
        giwri_sandbox::HelperOrigin::Development,
    ] {
        let installed = InstalledHelper::new(helper.clone(), origin);
        let mut warnings = Vec::new();
        let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
            .expect_err("an unconfinable helper never runs a payload by default");
        assert_eq!(
            crate::error_code::code(&refused),
            "sandbox_helper_unconfined",
            "{origin} is unconfinable but is not the tamper case"
        );
        let rendered = refused.to_string();
        assert!(
            rendered.contains("--unsandboxed"),
            "the refusal is located at the operator's remedy: {rendered}"
        );
        assert!(
            rendered.contains(origin.keyword()),
            "the refusal names the origin it decided on: {rendered}"
        );
        assert!(
            rendered.contains(&helper.display().to_string()),
            "the refusal names the helper it inspected: {rendered}"
        );
        assert!(
            rendered.contains("not root"),
            "the refusal carries the library's own diagnosis: {rendered}"
        );
        assert!(
            warnings.is_empty(),
            "an unconfinable helper is refused, not warned about and used: {warnings:?}"
        );
    }
}

/// The one case that does warn: the packaged helper was chosen while a
/// development-layout helper also existed. The warning is appended
/// before the probe ever runs, so it survives even when the probe itself
/// goes on to refuse.
#[test]
fn a_shadowed_development_helper_appends_a_warning_before_probing() {
    let scratch = TempDir::new().unwrap();
    let installed = InstalledHelper::new(
        giwri_sandbox::PACKAGED_HELPER_PATH,
        giwri_sandbox::HelperOrigin::Packaged,
    )
    .with_shadowed(Some(giwri_sandbox::ShadowedHelper::new(
        giwri_sandbox::PACKAGED_HELPER_PATH,
        "/build/target/debug/giwri-sandbox-helper",
    )));
    let mut warnings = Vec::new();
    let _ = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, "sandbox_helper_shadowed");
    assert!(
        warnings[0]
            .message
            .contains(giwri_sandbox::PACKAGED_HELPER_PATH)
    );
    assert!(
        warnings[0]
            .message
            .contains("/build/target/debug/giwri-sandbox-helper")
    );
}

/// The flag is the only thing that selects an unsandboxed run, and the
/// default composes the resolution with the probe rather than assuming a
/// path.
#[test]
fn only_the_flag_selects_an_unsandboxed_run() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    assert_eq!(
        select_sandbox(true, scratch.path(), &mut warnings)
            .unwrap()
            .kind(),
        SandboxKind::Unsandboxed
    );
    assert!(warnings.is_empty(), "an unsandboxed run selects no helper");

    // Without the flag, this composes the helper resolution with a real
    // probe, and what that answers is a property of the host: a machine
    // with the package installed and its profile loaded resolves and probes
    // a working helper, and one without resolves nothing runnable. The law
    // holds either way, and it is the law that is asserted — no path
    // through this function but the flag yields an unsandboxed run.
    //
    // Asserted without branching on which answer this host gives: a
    // refusal has no kind at all, and a selection's kind is the real one.
    let selected = select_sandbox(false, scratch.path(), &mut warnings);
    assert_ne!(
        selected.as_ref().ok().map(AnySandbox::kind),
        Some(SandboxKind::Unsandboxed),
        "no path through this function but the flag yields an unsandboxed run"
    );
}

#[test]
fn any_sandbox_delegates_kind_and_launch_to_the_selected_implementation() {
    let real = AnySandbox::Real(LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"));
    assert_eq!(real.kind(), SandboxKind::LinuxNamespaces);
    let scratch = TempDir::new().unwrap();
    assert!(
        real.launch(
            &SandboxSpec::new(
                scratch.path().to_path_buf(),
                vec!["true".to_owned()],
                std::time::Duration::from_secs(1),
            )
            // Stated so the refusal under test is the missing helper
            // rather than the specification: an unbounded scratch surface
            // is refused before the helper is looked for.
            .scratch_bounded_by(giwri_sandbox::ScratchBound::new(1024 * 1024, 64)),
        )
        .is_err(),
        "no helper is installed at this path"
    );

    let none = AnySandbox::None(Unsandboxed::new());
    assert_eq!(none.kind(), SandboxKind::Unsandboxed);
}

#[test]
fn every_disposition_keyword_is_stable() {
    assert_eq!(disposition_keyword(Disposition::Resolved), "resolved");
    assert_eq!(
        disposition_keyword(Disposition::ExecutionFailed),
        "execution_failed"
    );
    assert_eq!(
        disposition_keyword(Disposition::ContractFailed),
        "contract_failed"
    );
    assert_eq!(
        disposition_keyword(Disposition::InputConflicted),
        "input_conflicted"
    );
    assert_eq!(disposition_keyword(Disposition::Abandoned), "abandoned");
    assert_eq!(disposition_keyword(Disposition::Skipped), "skipped");
    assert_eq!(
        disposition_keyword(Disposition::PublishAmbiguous),
        "publish_ambiguous",
        "uncertain partial publication is its own terminal outcome, never a Waking's ambiguity"
    );
    assert_eq!(
        Disposition::ALL.map(disposition_keyword).len(),
        Disposition::ALL.len(),
        "every declared disposition has a keyword rather than a panicking arm"
    );
}

#[test]
fn traversal_errors_the_engine_itself_cannot_reach_still_map_to_stable_codes() {
    let undeclared = traversal_error_to_giwri(TraversalError::UndeclaredEntry(
        giwri_grammar::Name::new("missing").unwrap(),
    ));
    assert_eq!(crate::error_code::code(&undeclared), "undeclared_entry");

    let unselected = traversal_error_to_giwri(TraversalError::NoEntrySelected(
        [giwri_grammar::Name::new("one").unwrap()].into(),
    ));
    assert_eq!(crate::error_code::code(&unselected), "no_entry_selected");

    let undecidable = traversal_error_to_giwri(TraversalError::UndecidableProducer(
        giwri_grammar::Name::new("gather").unwrap(),
    ));
    assert_eq!(
        crate::error_code::code(&undecidable),
        "undecidable_producer"
    );

    let unorderable = traversal_error_to_giwri(TraversalError::Unorderable(
        [giwri_grammar::Name::new("a").unwrap()].into(),
    ));
    assert_eq!(crate::error_code::code(&unorderable), "graph_unorderable");

    let resume_name = giwri_grammar::Name::new("report").unwrap();
    for (error, expected) in [
        (
            TraversalError::ResumeOriginMismatch(resume_name.clone()),
            "origin",
        ),
        (
            TraversalError::ResumeDispositionMismatch(resume_name.clone()),
            "fate",
        ),
        (
            TraversalError::UnknownPriorActivation(resume_name),
            "unknown or unvisited",
        ),
    ] {
        let mapped = traversal_error_to_giwri(error);
        assert_eq!(crate::error_code::code(&mapped), "graph_instance_admission");
        assert_eq!(mapped.location(), "resume");
        assert!(mapped.to_string().contains(expected));
    }
}

#[test]
fn resume_preflight_refuses_reachable_evidence_and_collection_inputs() {
    let evidence = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"evidence\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        "input = [{ evidence-from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    );
    let evidence_graph = crate::document_loading::load_text(evidence.to_owned())
        .expect("the evidence Ritual parses")
        .graph;
    let evidence_error = preflight_resume(
        &evidence_graph,
        &std::collections::BTreeSet::from([Name::new("build").unwrap()]),
        &BTreeMap::new(),
        &BTreeMap::new(),
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        true,
    )
    .expect_err("resume cannot faithfully restore evidence-from inputs");
    assert!(evidence_error.contains("unsupported evidence-from inputs"));
    assert!(evidence_error.contains("diagnose"));

    let collection = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"collection\"\nentries = [\"list\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"true\"]\n",
        "slots.items = { path = \"/manifest.json\", kind = \"collection\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [{ from = \"list.items\", target = \"/in/\", access = \"read\" }]\n",
    );
    let collection_graph = crate::document_loading::load_text(collection.to_owned())
        .expect("the collection Ritual parses")
        .graph;
    let collection_error = preflight_resume(
        &collection_graph,
        &std::collections::BTreeSet::from([Name::new("list").unwrap()]),
        &BTreeMap::new(),
        &BTreeMap::new(),
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        true,
    )
    .expect_err("resume cannot faithfully restore collection inputs");
    assert!(collection_error.contains("unsupported collection input"));
    assert!(collection_error.contains("consume"));

    preflight_resume(
        &collection_graph,
        &std::collections::BTreeSet::from([Name::new("list").unwrap()]),
        &BTreeMap::new(),
        &BTreeMap::new(),
        &[],
        &BTreeMap::new(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        false,
    )
    .expect("a no-work projection does not inspect unreachable input shapes");
}

#[derive(Default)]
pub(super) struct ScheduledOrigins {
    failure: Option<Name>,
    pub(super) contexts: BTreeMap<Name, giwri_engine::ActivationContext>,
}

impl giwri_engine::ActivationDecider for ScheduledOrigins {
    type Error = std::convert::Infallible;

    fn visit(&mut self, context: &giwri_engine::ActivationContext) -> Result<(), Self::Error> {
        self.contexts
            .insert(context.summon().clone(), context.clone());
        Ok(())
    }

    fn decide(&mut self, summon: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
        Ok(if self.failure.as_ref() == Some(summon) {
            Disposition::ExecutionFailed
        } else {
            Disposition::Resolved
        })
    }

    fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn table_decider_defaults_remain_non_recurrent_and_leave_durable_routing_unspecified() {
    use giwri_engine::ActivationDecider as _;

    let review = Name::new("review").unwrap();
    let finish = Name::new("finish").unwrap();
    let failed = Name::new("failed").unwrap();
    let first = ActivationId::generate();
    let second = ActivationId::generate();
    let mut decider = ScheduledOrigins {
        failure: Some(failed.clone()),
        ..ScheduledOrigins::default()
    };

    assert!(!decider.supports_bounded_cycles());
    assert!(!decider.supports_bounded_cycle_resume());
    assert_eq!(decider.max_in_flight(), 1);
    assert!(matches!(decider.first_loop_visit(&review), Ok(None)));
    assert!(matches!(
        std::thread::scope(|scope| decider.dispatch(scope, &review, first)),
        Ok(giwri_engine::DecisionDispatch::Settled(
            Disposition::Resolved
        ))
    ));
    assert!(matches!(decider.receive_completion(), Ok(None)));
    assert!(matches!(
        decider.decide_batch(&[(review.clone(), first), (failed.clone(), second)]),
        Ok(outcomes) if outcomes == [Disposition::Resolved, Disposition::ExecutionFailed]
    ));
    assert!(matches!(
        decider.replay(&review, first, Disposition::Resolved),
        Ok(())
    ));
    assert_eq!(
        decider.disposition_for_routing(&review, first, Disposition::ExecutionFailed),
        Some(Disposition::ExecutionFailed)
    );
    assert!(matches!(
        decider.route_targets(&review, first, Disposition::Resolved),
        Ok(None)
    ));
    assert!(matches!(
        decider.policy_targets(
            &review,
            first,
            Disposition::Resolved,
            BTreeSet::from([finish]),
        ),
        Ok(None)
    ));
}

#[test]
fn engine_replays_only_pinned_route_targets_and_their_next_visit() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "prior-route-targets"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let build = Name::new("build").unwrap();
            let activation = ActivationId::generate();
            let disposition = Disposition::Resolved;
            let visit = LoopVisitRecord::first(
                RecordId::generate(RecordKind::LoopVisit),
                engine.graph_instance_record,
                engine.continuation_record,
                build.clone(),
                2,
                Vec::new(),
            )
            .unwrap();

            assert_eq!(
                engine.route_targets(&build, activation, disposition),
                Ok(None)
            );
            assert_eq!(
                engine.route_targets_in_visit(&build, activation, disposition, &visit),
                Ok(None)
            );
            assert_eq!(
                engine.policy_targets_in_visit(
                    &build,
                    activation,
                    disposition,
                    BTreeSet::new(),
                    &visit,
                ),
                Ok(None)
            );
            assert_eq!(
                engine.policy_targets(&build, activation, disposition, BTreeSet::new()),
                Ok(None)
            );

            let targets = BTreeSet::from([Name::new("finish").unwrap()]);
            engine
                .prior_route_targets
                .insert((build.clone(), activation), targets.clone());
            assert_eq!(
                engine.route_targets(&build, activation, disposition),
                Ok(Some(targets.clone()))
            );
            let without_next = engine
                .route_targets_in_visit(&build, activation, disposition, &visit)
                .unwrap()
                .unwrap();
            assert_eq!(without_next.targets(), &targets);
            assert_eq!(without_next.next_loop_visit(), None);
            let policy_without_next = engine
                .policy_targets_in_visit(&build, activation, disposition, BTreeSet::new(), &visit)
                .unwrap()
                .unwrap();
            assert_eq!(policy_without_next.targets(), &targets);
            assert_eq!(
                engine
                    .policy_targets(&build, activation, disposition, BTreeSet::new())
                    .unwrap()
                    .unwrap()
                    .targets(),
                &targets
            );

            let next = LoopVisitRecord::next(
                RecordId::generate(RecordKind::LoopVisit),
                &visit,
                RecordId::generate(RecordKind::RouteDecision),
                Vec::new(),
            )
            .unwrap();
            engine
                .prior_next_loop_visits
                .insert(activation, next.clone());
            for selection in [
                engine
                    .route_targets_in_visit(&build, activation, disposition, &visit)
                    .unwrap()
                    .unwrap(),
                engine
                    .policy_targets_in_visit(
                        &build,
                        activation,
                        disposition,
                        BTreeSet::new(),
                        &visit,
                    )
                    .unwrap()
                    .unwrap(),
            ] {
                assert_eq!(selection.targets(), &targets);
                assert_eq!(selection.next_loop_visit(), Some(&next));
            }
        },
    );
}

#[test]
fn an_unstructured_skip_supports_a_configured_event_sink_without_route_authority() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "skip-event"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
        "#,
        |engine| {
            engine.events = Some(Box::leak(Box::new(std::io::sink())));
            let build = Name::new("build").unwrap();
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(
                engine.graph,
                &BTreeSet::from([build.clone()]),
                &mut scheduler,
            )
            .unwrap();
            let context = scheduler.contexts.get(&build).unwrap().clone();
            engine.visit(&context).unwrap();
            engine.skip(&build, context.activation()).unwrap();
            engine.events = None;
        },
    );
}

#[test]
fn a_forked_skip_records_its_disposition_before_writing_the_optional_event() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "routed-skip-event"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            engine.events = Some(Box::leak(Box::new(std::io::sink())));
            let build = Name::new("build").unwrap();
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(
                engine.graph,
                &BTreeSet::from([build.clone()]),
                &mut scheduler,
            )
            .unwrap();
            let context = scheduler.contexts.get(&build).unwrap().clone();
            engine.visit(&context).unwrap();
            engine.activation_fork_roots.insert(
                context.activation(),
                Some(RecordId::generate(RecordKind::EdgeObligation)),
            );
            engine.skip(&build, context.activation()).unwrap();
            engine.events = None;
            assert!(engine.route_sources.contains_key(&context.activation()));
        },
    );
}

#[test]
fn a_forked_skip_event_refusal_keeps_its_durable_disposition() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "routed-skip-event-refusal"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            let sink = Box::leak(Box::new(FailOnSkip {
                buffered: String::new(),
            }));
            engine.events = Some(sink);
            let build = Name::new("build").unwrap();
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(
                engine.graph,
                &BTreeSet::from([build.clone()]),
                &mut scheduler,
            )
            .unwrap();
            let context = scheduler.contexts.get(&build).unwrap().clone();
            engine.visit(&context).unwrap();
            engine.activation_fork_roots.insert(
                context.activation(),
                Some(RecordId::generate(RecordKind::EdgeObligation)),
            );

            let error = engine
                .skip(&build, context.activation())
                .expect_err("refusal to write a forked skip event propagates");

            assert!(error.to_string().contains("closed at the skip"));
            assert!(engine.route_sources.contains_key(&context.activation()));
            engine.events = None;
        },
    );
}

#[test]
fn completion_poll_with_no_pending_workers_is_empty() {
    with_engine(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "empty-completion-poll"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        |engine| {
            assert!(matches!(engine.receive_completion(), Ok(None)));
        },
    );
}

#[test]
fn route_decision_constructors_keep_legacy_policy_outcomes_typed_and_keyed() {
    let review = Name::new("review").unwrap();
    let ritual = crate::document_loading::load_text(
        r#"
giwri_schema = "0.5.1"

[ritual]
name = "route-decision-record"
entries = ["review"]
default-runtime = "local"

[ritual.runtime.local]

[ritual.summon.review]
command = ["true"]
"#
        .to_owned(),
    )
    .expect("the one-entry ritual validates")
    .graph;
    let mut decider = ScheduledOrigins::default();
    giwri_engine::traverse(&ritual, &BTreeSet::new(), &mut decider)
        .expect("the fixture creates a scheduler Activation context");

    let continuation = ExecutionContinuationId::generate();
    let source = ActivationRecord::new(&decider.contexts[&review], continuation);
    let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
    let fate = ActivationFate::Resolved(
        ActivationResolution::new(
            resolution_id,
            source.activation_id(),
            giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
            Vec::new(),
        )
        .in_continuation(continuation),
    );
    let fact = vec![EvaluatedRouteFact::Disposition {
        fate: resolution_id,
    }];
    let targets = vec![Name::new("finish").unwrap()];
    let matching = RouteDecisionMatch::PolicyDisposition {
        disposition: Disposition::Resolved,
        targets: targets.clone(),
    };
    let decision = RouteDecisionRecord::new(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        fact.clone(),
        matching.clone(),
        targets.clone(),
        targets.clone(),
    )
    .expect("legacy policy selection is a typed route fact");
    let explicit_time = ObservationTimestamp::new(42, ClockQuality::Unsynchronized);
    let explicit = RouteDecisionRecord::new_at(
        RecordId::generate(RecordKind::RouteDecision),
        &source,
        &fate,
        None,
        None,
        None,
        fact,
        matching,
        targets.clone(),
        targets,
        explicit_time,
    )
    .expect("the explicit-time constructor enforces the same invariants");

    let key = decision.causal_key();
    assert_eq!(key.continuation(), source.continuation());
    assert_eq!(key.source_activation(), source.activation_id());
    assert_eq!(key.route_site(), &review);
    assert_eq!(key.visit(), None);
    assert!(matches!(
        decision.matching(),
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets,
        } if targets == decision.requested_targets()
    ));
    assert_eq!(decision.admitted_targets(), decision.requested_targets());
    assert_eq!(decision.content_references().next(), None);
    assert_eq!(explicit.observed_at(), explicit_time);

    assert_route_decision_decode_refuses_unknown_predicate_member(&decision);
}

fn assert_route_decision_decode_refuses_unknown_predicate_member(decision: &RouteDecisionRecord) {
    let mut members = CanonicalJson::parse(&decision.to_canonical_bytes())
        .unwrap()
        .members()
        .unwrap()
        .to_vec();
    let malformed_rule = CanonicalJson::object_of_distinct_members(vec![
        (
            "to".to_owned(),
            CanonicalJson::array([CanonicalJson::string("finish")]),
        ),
        (
            "when".to_owned(),
            CanonicalJson::object_of_distinct_members(vec![
                ("kind".to_owned(), CanonicalJson::string("output")),
                ("unknown".to_owned(), CanonicalJson::boolean(true)),
            ]),
        ),
    ]);
    let matching = CanonicalJson::object_of_distinct_members(vec![
        ("kind".to_owned(), CanonicalJson::string("rules")),
        ("rules".to_owned(), CanonicalJson::array([malformed_rule])),
    ]);
    members
        .iter_mut()
        .find(|(member, _)| member == "matching")
        .expect("the closed record contains matching")
        .1 = matching;
    assert!(
        RouteDecisionRecord::decode(
            &CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
        )
        .is_err(),
        "persisted route predicates are revalidated when decoded"
    );
}

#[test]
fn resume_preflight_refuses_a_retry_that_could_rewrite_an_admitted_route() {
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"retry-route\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "policy.execution_failed = [\"diagnose\"]\n",
        "policy.resolved = [\"finish\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        "after = [\"build\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
        "after = [\"build\"]\n",
    );
    let graph = crate::document_loading::load_text(text.to_owned())
        .expect("the retry-routing Ritual parses")
        .graph;

    let mut origins = ScheduledOrigins {
        failure: Some(Name::new("build").unwrap()),
        ..ScheduledOrigins::default()
    };
    let prior_traversal =
        giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
            .expect("the initial failure routes diagnosis and skips finish");
    let prior: BTreeMap<_, _> = prior_traversal
        .visits()
        .iter()
        .map(|visit| {
            let disposition = match visit.summon().as_str() {
                "build" | "diagnose" => None,
                "finish" => Some(Disposition::Skipped),
                other => panic!("unexpected fixture Summon {other}"),
            };
            (
                visit.summon().clone(),
                giwri_engine::ResumedActivation::new(
                    visit.activation(),
                    origins.contexts[visit.summon()].origin().clone(),
                    disposition,
                ),
            )
        })
        .collect();
    let last_reported = BTreeMap::from([(
        prior[&Name::new("build").unwrap()].activation(),
        Disposition::ExecutionFailed,
    )]);

    let error = preflight_resume(
        &graph,
        &std::collections::BTreeSet::new(),
        &prior,
        &BTreeMap::new(),
        &[],
        &BTreeMap::new(),
        &last_reported,
        &BTreeMap::new(),
        true,
    )
    .expect_err("the retry could invalidate an already-admitted successor origin");
    assert!(error.contains("unresolved Activation 'build'"), "{error}");
    assert!(
        error.contains("already-admitted successor 'diagnose'"),
        "{error}"
    );
    assert!(
        error.contains("no child continuation was admitted"),
        "{error}"
    );
}

#[test]
fn resume_preflight_ignores_skip_only_policy_routes_for_eligible_retries() {
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"skip-policy\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "policy.execution_failed = []\n",
        "policy.resolved = []\n",
        "policy.contract_failed = []\n",
        "policy.skipped = [\"finish\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
        "after = [\"build\"]\n",
    );
    let graph = crate::document_loading::load_text(text.to_owned())
        .expect("the skip-policy Ritual parses")
        .graph;
    let mut origins = ScheduledOrigins {
        failure: Some(Name::new("build").unwrap()),
        ..ScheduledOrigins::default()
    };
    let traversal =
        giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
            .expect("the failure does not route finish");
    let prior: BTreeMap<_, _> = traversal
        .visits()
        .iter()
        .map(|visit| {
            let disposition = match visit.summon().as_str() {
                "build" => None,
                "finish" => Some(Disposition::Skipped),
                other => panic!("unexpected fixture Summon {other}"),
            };
            (
                visit.summon().clone(),
                giwri_engine::ResumedActivation::new(
                    visit.activation(),
                    origins.contexts[visit.summon()].origin().clone(),
                    disposition,
                ),
            )
        })
        .collect();
    let last_reported = BTreeMap::from([(
        prior[&Name::new("build").unwrap()].activation(),
        Disposition::ExecutionFailed,
    )]);

    assert!(
        preflight_resume(
            &graph,
            &std::collections::BTreeSet::new(),
            &prior,
            &BTreeMap::new(),
            &[],
            &BTreeMap::new(),
            &last_reported,
            &BTreeMap::new(),
            true,
        )
        .expect("Skipped is not a possible result from an eligible retry"),
        "the unresolved build is eligible execution work"
    );
}

#[test]
fn no_work_does_not_refuse_an_ineligible_activation_for_a_possible_future_route() {
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"skip-route\"\nentries = [\"gate\"]\n\n",
        "[ritual.summon.gate]\ncommand = [\"true\"]\n",
        "policy.execution_failed = []\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "after = [\"gate\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
        "after = [\"build\"]\n",
    );
    let graph = crate::document_loading::load_text(text.to_owned())
        .expect("the skip-only Ritual parses")
        .graph;
    let mut origins = ScheduledOrigins {
        failure: Some(Name::new("gate").unwrap()),
        ..ScheduledOrigins::default()
    };
    let traversal =
        giwri_engine::traverse(&graph, &std::collections::BTreeSet::new(), &mut origins)
            .expect("the gate failure leaves build and finish ineligible");
    let prior: BTreeMap<_, _> = traversal
        .visits()
        .iter()
        .map(|visit| {
            let disposition = match visit.summon().as_str() {
                "gate" => Some(Disposition::ExecutionFailed),
                "build" | "finish" => None,
                other => panic!("unexpected fixture Summon {other}"),
            };
            (
                visit.summon().clone(),
                giwri_engine::ResumedActivation::new(
                    visit.activation(),
                    origins.contexts[visit.summon()].origin().clone(),
                    disposition,
                ),
            )
        })
        .collect();
    let prior_route_targets = prior
        .iter()
        .map(|(summon, activation)| ((summon.clone(), activation.activation()), BTreeSet::new()))
        .collect();

    assert!(
        !preflight_resume(
            &graph,
            &std::collections::BTreeSet::new(),
            &prior,
            &BTreeMap::new(),
            &[],
            &BTreeMap::new(),
            &BTreeMap::new(),
            &prior_route_targets,
            true,
        )
        .expect("ineligible skip-only visits are not a retry or execution work"),
        "the composed branch has no work"
    );
}

#[test]
fn graph_instance_admission_construction_errors_keep_the_source_location() {
    let error = graph_instance_admission_result::<(), _>(
        Path::new("ritual.toml"),
        Err("fixture construction failure"),
    )
    .unwrap_err();

    assert_eq!(error.location(), "ritual.toml");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains("fixture construction failure"));
}

#[test]
fn input_resolution_and_conflict_infrastructure_failures_map_to_stable_codes() {
    let name = giwri_grammar::Name::new("build").unwrap();

    let resolution_error = map_input_resolution_error(
        &name,
        &giwri_engine::InputResolutionError::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        )),
    );
    assert_eq!(
        crate::error_code::code(&GiwriError::from(resolution_error)),
        "input_resolution_failed"
    );

    let conflict_error = map_input_conflict_error(
        &name,
        &giwri_engine::ConflictGroupOutcome::Resolution(
            giwri_engine::InputResolutionError::Storage(giwri_store::StoreError::new(
                "somewhere",
                giwri_store::StoreErrorKind::MissingContent,
            )),
        ),
    );
    assert_eq!(
        crate::error_code::code(&GiwriError::from(conflict_error)),
        "input_conflicted"
    );
}

/// Proves `resolve_inputs` itself — not just this module's mapping of
/// its error — genuinely fails when composing two declared inputs needs
/// to read a tree that was never preserved: two inputs overlap in a
/// `Contains` relation, and the broader one's tree digest is real in
/// shape but never written to this content store, so descending into it
/// to check the narrower one hits an honest `MissingContent` failure.
#[test]
fn resolve_inputs_itself_fails_when_a_broader_overlapping_tree_is_unavailable() {
    let content = ContentStore::new(giwri_store::MemoryObjectStore::new());
    let never_preserved =
        giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"never preserved");

    let broad_value = ImmutableValue::tree(never_preserved).unwrap();
    let narrow_value = ImmutableValue::tree(never_preserved).unwrap();
    let provenance =
        giwri_domain::RecordId::generate(giwri_domain::RecordKind::ActivationResolution);

    let broad = RoutedInput::new(
        giwri_ritual::EdgeBinding {
            slot: giwri_grammar::Name::new("out").unwrap(),
            source: giwri_ritual::ValueSource::Resolution,
            target: giwri_grammar::ViewPath::new("/a/").unwrap(),
            access: giwri_grammar::AccessMode::Read,
        },
        PredecessorValue::new(
            giwri_ritual::ValueSource::Resolution,
            provenance,
            giwri_grammar::Name::new("out").unwrap(),
            broad_value,
        )
        .unwrap(),
    )
    .unwrap();
    let narrow = RoutedInput::new(
        giwri_ritual::EdgeBinding {
            slot: giwri_grammar::Name::new("out").unwrap(),
            source: giwri_ritual::ValueSource::Resolution,
            target: giwri_grammar::ViewPath::new("/a/b").unwrap(),
            access: giwri_grammar::AccessMode::Read,
        },
        PredecessorValue::new(
            giwri_ritual::ValueSource::Resolution,
            provenance,
            giwri_grammar::Name::new("out").unwrap(),
            narrow_value,
        )
        .unwrap(),
    )
    .unwrap();

    let error = resolve_inputs(&content, ActivationId::generate(), &[broad, narrow], None)
        .expect_err("the broader tree was never preserved in this content store");
    let mapped = map_input_resolution_error(&giwri_grammar::Name::new("consume").unwrap(), &error);
    assert_eq!(
        crate::error_code::code(&GiwriError::from(mapped)),
        "input_resolution_failed"
    );
}

/// Proves the ordering the NDJSON contract requires by interleaving a
/// real [`RecordingDurability`] with the exact substrate `awaken` writes
/// through: every fragment of every event line is written only after the
/// durability observer has already reached at least one boundary, and
/// the count of reached boundaries never goes backwards across the
/// stream. A version of this module that emitted an event before
/// `Executor::execute` finished recording the Waking and its terminal
/// group would write its first fragment at snapshot `0`, which this test
/// would catch.
/// The `--events` contract: a consumer must be able to distinguish a
/// complete stream from one truncated by output failure, so a stream
/// write that fails must fail the command rather than let traversal
/// continue to a successful exit over a partial stream.
#[test]
fn a_failed_event_stream_write_fails_the_command() {
    struct RefusingStream;
    impl std::io::Write for RefusingStream {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the consumer went away",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Succeeds for a budget of complete lines, then refuses: the shape a
    /// consumer disappearing mid-stream leaves behind.
    // Fails only on the write that carries the `activation_skipped` event,
    // so the `skip` path's propagation is exercised deterministically —
    // independent of the order in which the terminal and skip events reach
    // the stream, which is not a stable property to count writes against.
    struct FailOnSkip;
    impl std::io::Write for FailOnSkip {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if buf
                .windows(b"activation_skipped".len())
                .any(|w| w == b"activation_skipped")
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "the consumer went away before the skip event",
                ));
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // The machine code is unique to `ExecErrorKind::EventStream`, so it
    // pins the variant; the rendered text pins the operator-facing
    // explanation.
    let expect_event_stream_refusal = |refused: &GiwriError| {
        assert_eq!(crate::error_code::code(refused), "event_stream_unwritable");
        let rendered = refused.to_string();
        assert!(
            rendered.contains("not the complete event stream"),
            "expected the event-stream refusal rendering, got: {rendered}"
        );
    };

    // A stream that fails on the very first event: the `decide` path.
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let mut sink = RefusingStream;
    assert!(std::io::Write::flush(&mut sink).is_ok());

    let refused = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut sink),
        &mut Vec::new(),
    )
    .expect_err("a truncated event stream must not become a successful exit");
    expect_event_stream_refusal(&refused);

    // A stream that dies after the first event: the failing Summon's
    // terminal event is written, and the skip event for its dependent is
    // where the stream refuses — the `skip` path.
    let project = self::project();
    let text = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
        "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let mut sink = FailOnSkip;
    assert!(std::io::Write::flush(&mut sink).is_ok());

    let refused = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut sink),
        &mut Vec::new(),
    )
    .expect_err("a skip event lost to the stream must not become a successful exit");
    expect_event_stream_refusal(&refused);
}

#[test]
fn events_are_emitted_only_after_their_records_finalize() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let recorder = Arc::new(RecordingDurability::watching());
    let observation = DurabilityObservation::by(recorder.clone());
    let mut buffer = Vec::new();
    let mut sink = Ordered {
        buffer: &mut buffer,
        recorder: recorder.clone(),
        snapshots: Vec::new(),
    };

    let (payload, sound) = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        Some(&mut sink),
        observation,
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    std::io::Write::flush(&mut sink).unwrap();

    let snapshots = sink.snapshots.clone();
    drop(sink);
    assert!(!snapshots.is_empty(), "no event fragments were written");
    assert!(
        snapshots.iter().all(|&reached| reached > 0),
        "an event fragment was written before any durability boundary was reached: \
             {snapshots:?}"
    );
    assert!(
        snapshots.windows(2).all(|pair| pair[0] <= pair[1]),
        "durability boundaries reached went backwards across the event stream: {snapshots:?}"
    );
    assert!(
        (recorder.points().len()) >= snapshots.last().copied().unwrap_or(0),
        "the observer reached fewer boundaries after the run than an event line witnessed"
    );

    let rendered = String::from_utf8(buffer).unwrap();
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), payload.visits.len());
    for (line, visit) in lines.iter().zip(&payload.visits) {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(value["protocol_version"], 1);
        assert_eq!(value["kind"], "waking_terminal");
        assert_eq!(value["detail"]["summon"], visit.summon);
        assert_eq!(value["detail"]["disposition"], visit.disposition);
    }
}
