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
            giwri_grammar::schema_line!(),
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
            giwri_grammar::schema_line!(),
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
