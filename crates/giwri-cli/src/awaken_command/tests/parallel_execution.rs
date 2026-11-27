use super::*;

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
            "{ when = { disposition = \"resolved\", source = \"visit.number\", lt = 2 }, to = [\"again\"] },",
            "{ when = { disposition = \"resolved\", source = \"visit.number\", ge = 2 }, to = [\"finish\"] },",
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
            "{ when = { disposition = \"resolved\", source = \"visit.total\", eq = 1 }, to = [\"fold\"] },",
            "{ when = { disposition = \"resolved\", source = \"visit.total\", eq = 2 }, to = [\"finish\"] },",
            "{ when = { disposition = \"resolved\", source = \"visit.max_visits\", eq = 2 }, to = [] },",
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

/// The producer-routed (0.5.1) bounded-review specimen: legacy-path
/// coverage until plan item 6.6 removes that path.
#[test]
fn legacy_bounded_review_runs_through_the_instrumented_library_engine() {
    let project = project();
    fs::write(
        project.path().join("giwri.toml"),
        "giwri_schema = \"0.5.1\"\n[project]\nid = \"0192b000-0000-7000-8000-00000000000b\"\nname = \"bounded-review\"\n[capture]\ninclude = [\"ritual.toml\", \"plan.md\"]\n",
    )
    .unwrap();
    fs::write(
        project.path().join("ritual.toml"),
        include_str!("../../../tests/fixtures/legacy-0.5.1/bounded-review.toml"),
    )
    .unwrap();
    fs::write(
        project.path().join("plan.md"),
        "# Initial plan\n\nRisk: the initial plan needs review before publication.\n",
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
    .expect("the legacy bounded-review specimen runs in-process");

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
fn decide_batch_propagates_a_panicked_sandbox_worker() {
    with_engine_and_sandbox(
        r#"
giwri_schema = "0.5.1"
[ritual]
name = "sandbox-worker-panic"
entries = ["build"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.build]
command = ["true"]
"#,
        &AnySandbox::PanicsOnLaunch,
        |engine| {
            let name = Name::new("build").unwrap();
            let mut scheduler = ScheduledOrigins::default();
            giwri_engine::traverse(engine.graph, &BTreeSet::new(), &mut scheduler).unwrap();
            let context = scheduler.contexts[&name].clone();
            engine.visit(&context).unwrap();

            let error = engine
                .decide_batch(&[(name, context.activation())])
                .expect_err("a panicked sandbox worker is a scheduler error");

            assert!(error.to_string().contains("worker panicked"), "{error}");
        },
    );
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
