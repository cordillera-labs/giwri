use super::*;

// -----------------------------------------------------------------------
// M2.1 R6 — the required ordering, and the two known ways not to launch
// -----------------------------------------------------------------------

/// **The R6 ordering law**, asserted as an order rather than as a set of
/// outcomes: the provider operation becomes durable, then the Waking, then
/// a secret source is reached, and only then is a process started.
///
/// Each step's authority precedes the action it authorizes. The secret
/// source cannot be reached earlier even by mistake, because
/// [`SecretAuthority`] cannot be constructed before `record_waking`
/// returns — but a type that makes an order impossible is worth checking
/// against the order actually observed.
#[test]
fn the_full_ordering_runs_provider_then_waking_then_secret_then_launch() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
        Watching::recording(&timeline),
    ));
    let sandbox = Watched::running(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["agent-api"]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    let graph = secret_fixture(
        "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("the attempt ran")
        .expect_attempted();
    assert_eq!(attempt.disposition(), Disposition::Resolved);

    let observed = entries(&timeline);
    let secret = observed
        .iter()
        .position(|entry| entry == "secret:agent-api")
        .expect("the source was reached");
    let launch = observed
        .iter()
        .position(|entry| entry.starts_with("launch:"))
        .expect("a process was started");
    let registry_crossings: Vec<usize> = observed
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.starts_with("registry:"))
        .map(|(index, _)| index)
        .collect();

    assert!(
        registry_crossings
            .first()
            .is_some_and(|first| *first < secret),
        "provider and Waking authority precede any secret access: {observed:?}"
    );
    assert!(
        secret < launch,
        "a secret is resolved before the payload starts: {observed:?}"
    );
    assert!(
        registry_crossings
            .iter()
            .filter(|crossing| **crossing < secret)
            .count()
            >= 3,
        "the two provider records and the Waking are all durable first: {observed:?}"
    );

    // The Waking names the result, and the WakingResult explains the
    // secret without carrying it.
    let results = registry
        .enumerate(Some(RecordKind::RuntimeResolutionResult))
        .unwrap();
    assert_eq!(
        attempt.waking().runtime_resolution_result(),
        results[0].id()
    );
    let provenance = attempt.result().secrets();
    assert_eq!(provenance.secrets().len(), 1);
    assert_eq!(provenance.secrets()[0].reference().as_str(), "agent-api");
    assert!(provenance.secrets()[0].resolved());
    assert_eq!(provenance.cleanup(), Some(&CleanupOutcome::Removed));
}

/// §8.2: a required secret that cannot be resolved after the Waking is
/// authoritative is a **known** result. The payload never launched, so the
/// record carries no exit status, no signal, and no fabricated sandbox
/// refusal — and it reaches its own registered code rather than
/// `spawn_failed`, which would assert a spawn was attempted.
#[test]
fn an_unresolvable_secret_is_a_known_never_launched_result_with_no_invented_evidence() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    // Configured for nothing: an engine that was never told where to look
    // has not failed to find a credential.
    let secrets = WatchedSecrets::configured(&timeline, &[]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    let graph = secret_fixture(
        "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known non-launch is a recorded outcome, not an error")
        .expect_attempted();

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SecretUnresolved
    );
    let outcome = attempt.result().outcome();
    assert!(!outcome.ran());
    assert_eq!(
        outcome,
        &AttemptOutcome::NeverLaunched(PreLaunchFailure::SecretUnresolved {
            reference: name("agent-api"),
            reason: SecretUnavailable::Unconfigured,
            diagnostic: None,
        }),
        "the record names the requirement and the non-secret reason, and \
             spells neither as a sandbox refusal nor as an exit status"
    );
    assert!(!launched(&timeline), "the sandbox was never reached");

    // §8.3: the record explains the requirement and carries nothing of it.
    let provenance = attempt.result().secrets();
    assert_eq!(provenance.secrets().len(), 1);
    assert!(!provenance.secrets()[0].resolved());
    assert_eq!(provenance.secrets()[0].delivery(), "env");

    // And it is a Waking with a result, so ambiguity recovery never sees it.
    assert!(
        !registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty()
    );
}

/// §8.2's retry law: a known secret failure follows *ordinary* retry
/// policy, and `ambiguous_retry` is not consulted even when it is `unsafe`.
/// `ambiguous_retry` governs a Waking with no result; this Waking has one.
#[test]
fn a_known_secret_failure_follows_ordinary_retry_policy_even_under_unsafe() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &[]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    let graph = secret_fixture(
        "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
        "exit 0",
    );
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    // Another attempt is authorized: the failure records alone and leaves
    // the Activation open, exactly as any other known failure would.
    let permitted = secret_plan(&graph).authorizing(AttemptAuthority::AnotherPermitted);
    let attempt = executor
        .execute(&permitted, runtime)
        .expect("a known outcome")
        .expect_attempted();
    assert_eq!(attempt.waking().ambiguous_retry(), AmbiguousRetry::Unsafe);
    assert!(
        attempt.left_activation_unresolved(),
        "ordinary retry policy decides, and it permitted another attempt"
    );

    // No further attempt is authorized: this one settles the Activation as
    // an execution failure — not as `abandoned/ambiguous_retry_unsafe`,
    // which is what consulting `ambiguous_retry` would have produced.
    let final_attempt = executor
        .execute(&secret_plan(&graph), runtime)
        .expect("a known outcome")
        .expect_attempted();
    let fate = final_attempt
        .fate()
        .expect("a final known failure settles the Activation");
    assert_eq!(fate.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::TerminalDisposition))
            .unwrap()
            .len(),
        1
    );
}

/// The whole §8 path on the bootstrap realization: both adapters reach the
/// payload, the file lands owner-only outside every declared scope, the
/// payload is told where it is by the companion variable, and the removal
/// of the ephemeral state is a recorded fact rather than an assumption.
#[test]
fn a_delivered_secret_reaches_the_payload_and_its_removal_is_recorded() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["agent-api", "github"]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets)
    .retaining(EvidenceRetention::Always);

    let expected = std::env::var(FIXTURE_VARIABLE).expect("cargo sets this");
    let graph = secret_fixture(
        "secrets = [\n  { ref = \"agent-api\", env = \"AGENT_API_KEY\" },\n  \
             { ref = \"github\", file = \"github-token\" },\n]\n",
        // Writes what it received into the one create scope, so the claim is
        // about what the payload actually got rather than about the plan.
        "printf '%s|%s|%s' $AGENT_API_KEY $(cat $GIWRI_SECRET_FILE_GITHUB) \
             $GIWRI_SECRET_FILE_GITHUB > dist/received",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("the attempt ran")
        .expect_attempted();
    assert_eq!(attempt.disposition(), Disposition::Resolved);

    let received = retained_evidence(&attempt)
        .iter()
        .find(|value| value.path().as_node() == "/dist/received")
        .and_then(|value| value.change().value())
        .and_then(|digest| engine.store.load(&digest).ok())
        .expect("the payload's own record of what it received");
    let received = String::from_utf8(received).expect("text");
    let fields: Vec<&str> = received.split('|').collect();
    assert_eq!(fields[0], expected, "the environment adapter delivered");
    assert_eq!(fields[1], expected, "the file adapter delivered");
    assert!(
        !fields[2].is_empty() && std::path::Path::new(fields[2]).is_absolute(),
        "the companion variable named an absolute path: {received}"
    );

    // §8.0's law about where that path was, and that it is gone.
    let placed = std::path::Path::new(fields[2]);
    assert!(!placed.exists(), "the ephemeral directory was removed");
    assert!(
        !placed.starts_with(&engine.root),
        "and it was never inside the engine's own workspace"
    );
    assert_eq!(
        attempt.result().secrets().cleanup(),
        Some(&CleanupOutcome::Removed),
        "removal is a recorded fact, not an assumption"
    );

    // §8.3: nothing durable carries the value.
    for record in registry.enumerate(None).unwrap() {
        let body = engine
            .store
            .load(&record.digest())
            .expect("a preserved body");
        assert!(!String::from_utf8_lossy(&body).contains(&expected));
    }
}

/// §9.1's per-Waking provenance, and the reason there is deliberately no
/// graph-wide binding: two Wakings of one `GraphInstance` may name different
/// results, each strong, when the provider genuinely re-resolved between
/// them. GIWRI records the variation rather than manufacturing an
/// equivalence claim over it.
#[test]
fn two_wakings_of_one_instance_may_name_different_strong_realization_results() {
    use crate::runtime_fixture::{QueuedProvider, WholeTreeRuntime};
    use crate::runtime_resolution::{HeldRuntimes, RuntimeAcquisition};

    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let continuation = ExecutionContinuationId::generate();
    let executor_id = ExecutorInstanceId::generate();
    let runtime = any_effective_runtime();

    // A mutable provider: two strong realizations, genuinely different,
    // because the source it resolves from moved between the two operations.
    let provider = QueuedProvider::answering(
        "mutable",
        vec![
            Ok(WholeTreeRuntime::exactly("sha256:aaaa", "/held/one")),
            Ok(WholeTreeRuntime::exactly("sha256:bbbb", "/held/two")),
        ],
    );

    let mut held = HeldRuntimes::new();
    let request = ResolutionRequest::new(runtime, continuation, executor_id);
    let mut wakings = Vec::new();
    for attempt in 0..2 {
        // The first realization stops being available, so the executor
        // performs a second authoritative operation rather than reusing it.
        provider.holding(false);
        let result = {
            let (acquisition, obtained) = held
                .obtain(
                    &engine.store,
                    &registry,
                    &provider,
                    &request,
                    ClockQuality::Unknown,
                )
                .expect("the provider realized");
            assert_eq!(acquisition, RuntimeAcquisition::Resolved, "{attempt}");
            obtained.result()
        };
        let body = "command = [\"/bin/true\"]\n";
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            continuation,
            name("build"),
            &summon(body),
            &runtime_of(body),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        );
        wakings.push(Waking::new(
            plan.mint_record(RecordKind::Waking),
            plan.mint_waking(),
            &plan,
            ReuseOutcome::Miss,
            None,
            &ObtainedRuntimeReference::new(result, &EffectiveEnvironment::default()),
            EnvelopeSummary::new(
                Vec::new(),
                NetworkAuthority::Denied,
                EffectiveResourceCeilings::sandboxed(DEFAULT_CEILING),
            ),
            SandboxKind::Unsandboxed,
            executor_id,
            ObservationTimestamp::observe(ClockQuality::Unknown),
        ));
    }

    assert_eq!(provider.asked(), 2, "the provider really re-resolved");
    assert_ne!(
        wakings[0].runtime_resolution_result(),
        wakings[1].runtime_resolution_result(),
        "each Waking names the operation that actually supplied it, and no \
             graph-wide binding claims they were the same environment"
    );
    // Both results are strong, and both are durable: the divergence is
    // recorded rather than reconciled.
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .unwrap()
            .len(),
        2
    );
}

/// The sandboxed realization's whole §8.0 path, above the kernel: both
/// adapters become part of the specification, the facility is the one
/// GIWRI names, the payload is told where the file will be, and none of it
/// is merged into the composed environment the engine retains.
#[test]
fn a_sandboxed_attempt_delivers_its_secrets_through_the_private_facility() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    // Claims kernel enforcement and refuses the launch, which is what lets
    // the delivery be asserted on a host that cannot sandbox.
    let sandbox = Watched::claiming_isolation(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["agent-api", "github"]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    let expected = std::env::var(FIXTURE_VARIABLE).expect("cargo sets this");
    let graph = secret_fixture(
        "secrets = [\n  { ref = \"agent-api\", env = \"AGENT_API_KEY\" },\n  \
             { ref = \"github\", file = \"github-token\" },\n]\n",
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known outcome")
        .expect_attempted();
    let spec = sandbox.last();

    assert_eq!(
        spec.secrets()
            .facility()
            .map(giwri_grammar::ViewPath::as_node),
        Some("/run/giwri-secrets")
    );
    assert_eq!(
        spec.secrets().files()["github-token"].expose_for_delivery(),
        expected
    );
    assert_eq!(
        spec.secrets().environment()["AGENT_API_KEY"].expose_for_delivery(),
        expected
    );
    assert_eq!(
        spec.environment()["GIWRI_SECRET_FILE_GITHUB"],
        "/run/giwri-secrets/github-token",
        "the payload is told where GIWRI put it, because it could not have authored it"
    );
    assert!(!spec.environment().contains_key("AGENT_API_KEY"));

    // The facility dies with the mount namespace, so removal is complete
    // without a step that could fail to run.
    assert_eq!(
        attempt.result().secrets().cleanup(),
        Some(&CleanupOutcome::Removed)
    );
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SpawnFailed,
        "the sandbox refused the launch, which is a spawn that was attempted"
    );
}

/// A resolved secret that cannot be *delivered* is the same known
/// non-launch as one that could not be resolved: the payload did not start,
/// and §8.2 requires the record to say so rather than invent a failure.
#[test]
fn a_secret_that_resolves_and_cannot_be_delivered_is_the_same_known_non_launch() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::claiming_isolation(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["github"]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    // A file name a secret requirement admits and an execution view path
    // does not: the backslash is the one such case.
    let graph = secret_fixture(
        "secrets = [{ ref = \"github\", file = \"a\\\\b\" }]\n",
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known outcome")
        .expect_attempted();
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SecretUnresolved
    );
    assert!(!attempt.result().outcome().ran());
    assert!(!launched(&timeline));
}

/// §8.0's placement law is checked against the directory that was actually
/// created, so a configured placement parent inside an engine-private root
/// is refused — and nothing is written, so the recorded removal outcome is
/// not a claim about a directory that ever held a value.
#[test]
fn an_ephemeral_placement_the_law_refuses_never_launches_the_payload() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["github"]);
    std::fs::create_dir_all(engine.workspace()).expect("an engine-private workspace");
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets)
    // The engine's own workspace: exactly where §8.0 forbids one.
    .placing_ephemeral_secrets_in(engine.workspace());

    let graph = secret_fixture(
        "secrets = [{ ref = \"github\", file = \"github-token\" }]\n",
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known outcome")
        .expect_attempted();
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SecretUnresolved
    );
    assert_eq!(
        attempt.result().secrets().cleanup(),
        Some(&CleanupOutcome::Removed),
        "a refused placement is removed before the refusal, so nothing remains"
    );
    assert!(!launched(&timeline));
}

/// The provider-default half of R4's composition: a realization that
/// contributes an environment supplies it, and the authored `env` still
/// wins a name collision.
#[test]
fn a_realizations_own_environment_contribution_composes_beneath_the_authored_one() {
    use crate::runtime_fixture::WholeTreeRuntime;

    let realization = WholeTreeRuntime::exactly("sha256:aaaa", "/held/one");
    let contributed = provider_default(&realization);
    assert_eq!(contributed["PATH"], "/usr/bin:/bin");

    let composed = EffectiveEnvironment::compose(
        &contributed,
        &BTreeMap::from([("PATH".to_owned(), "/opt/bin".to_owned())]),
    );
    assert_eq!(composed.as_process_environment()["PATH"], "/opt/bin");
    assert_eq!(
        composed.source_of("PATH"),
        Some(crate::EnvironmentVariableSource::Authored)
    );
}

/// §9's law, at the seam this crate owns: what a sandboxed Waking sees as
/// base userspace is exactly what its resolved realization projects, and
/// the translation adds nothing, drops nothing, and reorders nothing.
#[test]
fn a_specification_projects_exactly_the_userspace_its_realization_states() {
    use crate::runtime_fixture::{ScatteredPathsRuntime, WholeTreeRuntime};

    let whole = runtime_projections(&WholeTreeRuntime::exactly("sha256:aaaa", "/held/one"));
    assert_eq!(
        whole,
        [giwri_sandbox::RuntimeProjection::new(
            PathBuf::from("/held/one"),
            PathBuf::from("/"),
        )],
        "a rootfs-shaped provider states one tree at the process root"
    );
    assert!(whole[0].is_whole_tree());

    let scattered = runtime_projections(&ScatteredPathsRuntime::weakly_from(&[
        "/nix/store",
        "/etc/static",
    ]));
    assert_eq!(
        scattered
            .iter()
            .map(|projection| projection.target().display().to_string())
            .collect::<Vec<_>>(),
        ["/nix/store", "/etc/static"],
        "a provider that is not rootfs-shaped is carried across unchanged and in order"
    );
    assert_eq!(
        scattered[0].source(),
        Path::new("/executor/local/nix/store")
    );

    let engine = engine();
    let plan = shell("exit 0", "");
    let view = assemble(
        plan.view(),
        &engine.store,
        &engine.cache,
        &engine.root.join("view"),
    )
    .unwrap();
    let spec = sandbox_spec(
        &view,
        &plan,
        giwri_sandbox::SandboxKind::LinuxNamespaces,
        engine.root.join("sandbox"),
        whole.clone(),
        &composed(&plan),
        SandboxSecretDelivery::none(),
        &StreamRouting::default(),
    );
    assert_eq!(spec.runtime(), whole.as_slice());
    drop(view.discard());
}

/// The bootstrap realization's delivery is a real write to a real
/// filesystem, and a write can be refused. A declared file name longer than
/// any filesystem component is the reproducible way: the requirement is
/// well formed on the authored surface and unwritable on this host, nothing
/// was launched, and the directory is still removed — with the removal
/// recorded, because §8.0 makes that a fact the record carries.
#[test]
fn an_ephemeral_file_the_filesystem_refuses_never_launches_and_is_still_removed() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let secrets = WatchedSecrets::configured(&timeline, &["one"]);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .resolving_secrets(&secrets);

    let graph = secret_fixture(
        &format!(
            "secrets = [{{ ref = \"one\", file = \"{}\" }}]\n",
            "t".repeat(300)
        ),
        "exit 0",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");

    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known outcome")
        .expect_attempted();
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SecretUnresolved
    );
    assert_eq!(
        attempt.result().secrets().cleanup(),
        Some(&CleanupOutcome::Removed),
        "what had already been written is gone, and the record says so"
    );
    assert!(!launched(&timeline), "the payload never started");
}
