use super::*;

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

            let decided = engine.settle_execution(&name, activation, &outcome);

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
  { when = { disposition = "resolved", source = "visit.number", lt = 2 }, to = ["fold"] },
  { when = { disposition = "resolved", source = "visit.number", ge = 2 }, to = [] },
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
