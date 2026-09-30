use super::*;

/// **The load-bearing invariant.** The registry cannot finalize the
/// bootstrap `RuntimeResolution` a fresh unsandboxed attempt now obtains
/// first (R3), so no Waking follows it either, and the sandbox — which
/// records every launch it is asked for — was never reached.
#[test]
fn no_user_process_is_started_when_the_waking_cannot_be_made_authoritative() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
        Watching::stopping(&timeline, RegistryFailPoint::MidTransaction),
    ));
    let sandbox = Watched::refusing(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let plan = shell("printf ran > /dev/null", "");
    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the bootstrap Runtime could not be made authoritative");

    assert!(matches!(failure, ExecutionFailure::RuntimeUnavailable(_)));
    let observed = entries(&timeline);
    assert!(
        !observed.iter().any(|entry| entry.starts_with("launch")),
        "a process was started without a durable Waking: {observed:?}"
    );
    assert_eq!(
        failure.ambiguous_waking(),
        None,
        "nothing was authorized, so nothing can have run"
    );
    assert!(!failure.may_have_executed());
    assert!(registry.is_empty(), "and nothing became authoritative");
    assert!(
        failure
            .to_string()
            .contains("the Runtime could not be durably resolved")
    );
    assert!(std::error::Error::source(&failure).is_some());

    // The same sandbox is reached the moment authorization does finalize,
    // so the assertion above is about the ordering rather than about a
    // sandbox that never works.
    let open = MemoryRecordRegistry::new();
    let reached = Executor::new(
        &engine.store,
        &open,
        &sandbox,
        &engine.cache,
        engine.workspace().join("second"),
        ExecutorInstanceId::generate(),
    );
    drop(
        reached
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted(),
    );
    assert!(
        launched(&timeline),
        "the same sandbox is reached the moment authorization finalizes"
    );
}

/// A Runtime declaring a provider source (Milestone 2.2 O1) routes to
/// that provider's adapter rather than silently executing against host
/// userspace. The one landed adapter is a truthful skeleton that always
/// refuses today, so this attempt yields exactly the same shape of
/// failure R3's bootstrap unavailability does —
/// `ExecutionFailure::RuntimeUnavailable`, no Waking, and the sandbox
/// never reached — proving the zero-Waking law holds for a
/// provider-routed Runtime and not only for the bootstrap one.
#[test]
fn a_runtime_declaring_a_provider_source_routes_away_from_the_host_and_yields_zero_wakings() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::refusing(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let document = concat!(
        "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
        "runtime.hermetic = { source = { oci = \"example.test/base:v1\" } }\n",
        "default-runtime = \"hermetic\"\nname = \"r\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
    );
    let ritual = RitualDocument::parse(document)
        .expect("the document parses")
        .ritual;
    let graph = ValidatedRitual::validate(ritual).expect("the fixture is a valid graph");
    let runtime = giwri_ritual::effective_runtime(&graph, &name("only"))
        .expect("the fixture declares this Summon");

    let plan = shell("printf ran > /dev/null", "");
    let failure = executor
        .execute(&plan, runtime)
        .expect_err("the OCI adapter is a truthful skeleton that always refuses today");

    assert!(matches!(failure, ExecutionFailure::RuntimeUnavailable(_)));
    assert!(
        entries(&timeline).is_empty(),
        "the refusal happens before the sandbox is ever reached, so nothing is logged to it"
    );
    assert_eq!(
        failure.ambiguous_waking(),
        None,
        "nothing was authorized, so nothing can have run"
    );
    assert!(!failure.may_have_executed());
    assert!(
        failure
            .to_string()
            .contains("the Runtime could not be durably resolved")
    );
}

/// The bootstrap Runtime's two admissions finalize durably, and the
/// Waking's own transaction — the third crossing — is the one that is
/// interrupted: `ExecutionFailure::Authorization` distinctly from R3's
/// `RuntimeUnavailable`, with no process ever reached.
#[test]
fn a_waking_that_cannot_be_made_authoritative_is_distinguished_from_a_runtime_failure() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(Arc::new(
        giwri_store::InterruptedAt::arrival(
            giwri_store::DurabilityPoint::Registry(RegistryFailPoint::BeforeFinalizationBarrier),
            3,
        ),
    )));
    let sandbox = Watched::refusing(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let failure = executor
        .execute(
            &shell("printf ran > /dev/null", ""),
            any_effective_runtime(),
        )
        .expect_err("the Waking's own transaction was interrupted");

    assert!(matches!(failure, ExecutionFailure::Authorization(_)));
    assert!(
        failure
            .to_string()
            .contains("the Waking could not be made authoritative")
    );
    assert!(std::error::Error::source(&failure).is_some());
    assert_eq!(failure.ambiguous_waking(), None);
    assert!(!failure.may_have_executed());
    assert!(
        entries(&timeline).is_empty(),
        "no process was started without a durable Waking: the sandbox records only a \
             launch, and nothing here reached one"
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RuntimeResolution))
            .unwrap()
            .len(),
        1,
        "the bootstrap Runtime's two admissions became durable before the interruption"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::Waking))
            .unwrap()
            .is_empty()
    );
}

/// The ordering, read off the timeline: the Waking's transaction finalizes
/// and only then does a process exist.
#[test]
fn the_waking_finalizes_before_the_launch_and_the_result_finalizes_after_it() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(
        Watching::recording(&timeline),
    ));
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    drop(
        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted(),
    );

    let observed = entries(&timeline);
    let launch = observed
        .iter()
        .position(|entry| entry.starts_with("launch:"))
        .expect("a process was started");
    let authorized = observed
        .iter()
        .position(|entry| entry == "registry:after_finalization_barrier")
        .expect("the Waking's transaction crossed its barrier");
    let terminal = observed
        .iter()
        .rposition(|entry| entry == "registry:after_finalization_barrier")
        .expect("the terminal group crossed its barrier");

    assert!(
        authorized < launch,
        "the Waking must be durable before the process exists: {observed:?}"
    );
    assert!(
        launch < terminal,
        "the terminal group is recorded after the attempt, not before: {observed:?}"
    );
    assert_eq!(
        registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
        1
    );
}

/// R3: an unsandboxed attempt obtains a durable, weak bootstrap
/// `RuntimeResolution`/`RuntimeResolutionResult` before its Waking, and a
/// second, independent attempt performs its own fresh operation rather
/// than reusing the first — §6's "no reuse across Wakings" law, observed
/// through the executor rather than through the provider directly.
#[test]
fn an_unsandboxed_waking_resolves_a_fresh_weak_bootstrap_runtime_before_authorization() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    drop(
        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted(),
    );

    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RuntimeResolution))
            .unwrap()
            .len(),
        1,
        "one authoritative RuntimeResolution precedes the one Waking"
    );
    let results = registry
        .enumerate(Some(RecordKind::RuntimeResolutionResult))
        .unwrap();
    assert_eq!(results.len(), 1);
    let bytes = engine.store.load(&results[0].digest()).unwrap();
    let result = crate::runtime_resolution::RuntimeResolutionResult::decode(&bytes)
        .expect("a body it wrote");
    let realization = result
        .realization()
        .expect("the bootstrap provider never refuses");
    assert_eq!(
        realization.identity().strength(),
        crate::runtime_realization::RealizationStrength::Weak,
        "the bootstrap realization never claims a comparable identity"
    );
    assert!(
        !realization.provenance().is_empty(),
        "coarse non-secret provenance is still stated"
    );

    // A second, independent attempt (a fresh Activation, as every call to
    // `shell` mints) performs its own operation: the first's weak
    // realization is never treated as available for another Waking.
    drop(
        executor
            .execute(&shell("exit 0", ""), any_effective_runtime())
            .expect("the second attempt completed")
            .expect_attempted(),
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RuntimeResolution))
            .unwrap()
            .len(),
        2,
        "the second attempt performed its own authoritative operation rather than reusing \
             the first's weak realization"
    );
    assert_eq!(
        registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
        2
    );
}

/// The bootstrap Runtime resolution seam is gated strictly on
/// [`SandboxKind::Unsandboxed`]: an executor whose sandbox claims
/// kernel-enforced isolation never performs — or falls back to — the
/// bootstrap path merely because that sandbox happens to refuse the
/// launch. Sandbox unavailability stays a refusal recorded upstream of
/// this executor (see `giwri_sandbox::probe`); it is never silently
/// downgraded into an unsandboxed attempt here.
#[test]
fn every_attempt_names_the_runtime_resolution_result_it_actually_used() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::claiming_isolation(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let attempt = executor
        .execute(&shell("exit 0", ""), any_effective_runtime())
        .expect("a refused launch is still a known, recorded outcome")
        .expect_attempted();
    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);

    // R6 makes the provider step every path's, not the bootstrap path's:
    // §9.1 requires *every* Waking to name the successful result whose
    // realization it used, and the sandbox kind does not change that.
    let results = registry
        .enumerate(Some(RecordKind::RuntimeResolutionResult))
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(
        attempt.waking().runtime_resolution_result(),
        results[0].id(),
        "the Waking names the result it ran under, not some other one"
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::RuntimeResolution))
            .unwrap()
            .len(),
        1,
        "and the durable authority for that provider work exists too"
    );
}

/// A staging failure is infrastructure and produces no Waking at all, so
/// there is nothing for recovery to treat as potentially executed.
#[test]
fn a_view_that_cannot_be_staged_produces_no_waking_and_no_process() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::refusing(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    // A `read` scope with no resolved value cannot be assembled.
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon("command = [\"/bin/true\"]\n"),
        &runtime_of("command = [\"/bin/true\"]\n"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(BindingKind::Read, view_path("/input"))]),
    );

    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the view is unassemblable");
    assert!(matches!(failure, ExecutionFailure::Staging(_)));
    assert!(!failure.may_have_executed());
    assert!(
        registry
            .enumerate(Some(RecordKind::Waking))
            .unwrap()
            .is_empty(),
        "a staging failure is not a half-created Waking"
    );
    assert!(
        !registry
            .enumerate(Some(RecordKind::RuntimeResolutionResult))
            .unwrap()
            .is_empty(),
        "the provider operation preceding it is nonetheless durable: it happened, \
             and a record of externally observable work is not withdrawn because a \
             later step failed"
    );
    assert!(entries(&timeline).is_empty());
    assert!(failure.to_string().contains("no Waking was authorized"));
    assert!(std::error::Error::source(&failure).is_some());
}

/// One per terminal class, through real processes, with the exit status
/// deliberately never deciding success on its own.
#[test]
fn every_terminal_class_is_reached_through_a_real_process() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
    let cases = [
        // A zero exit whose declared contract is satisfied.
        (
            shell("printf done > dist/report.txt", slot),
            Disposition::Resolved,
            None,
        ),
        // A zero exit whose declared contract is not.
        (
            shell("exit 0", slot),
            Disposition::ContractFailed,
            Some(DetailCode::SlotMissing),
        ),
        // A non-zero exit, whatever the contract says.
        (
            shell("printf done > dist/report.txt; exit 3", slot),
            Disposition::ExecutionFailed,
            Some(DetailCode::NonzeroExit),
        ),
        // A signal is not an exit status.
        (
            shell("kill -9 $$", slot),
            Disposition::ExecutionFailed,
            Some(DetailCode::Signalled),
        ),
        // The wall-clock ceiling.
        (
            shell("sleep 30", &format!("{slot}timeout = \"1s\"\n")),
            Disposition::ExecutionFailed,
            Some(DetailCode::Timeout),
        ),
        // An image that is not there: isolation was fine, the payload was
        // not, and no process ever ran under the authorized Waking.
        (
            plan_of("command = [\"/nonexistent/payload\"]\n"),
            Disposition::ExecutionFailed,
            Some(DetailCode::SpawnFailed),
        ),
    ];

    for (plan, disposition, code) in cases {
        let ran = format!("{:?}", plan.command());
        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the attempt completed")
            .expect_attempted();
        assert_eq!(attempt.disposition(), disposition, "for {ran}");
        assert_eq!(
            attempt
                .result()
                .classification()
                .detail()
                .map(DispositionDetail::code),
            code,
            "for {ran}"
        );
        assert!(
            registry.lookup(attempt.result().id()).unwrap().is_some(),
            "a normal node failure still records its terminal attempt fact"
        );
        assert_eq!(
            attempt.result().outcome().ran(),
            code != Some(DetailCode::SpawnFailed),
            "for {ran}"
        );
    }
}

/// Exit status alone is never success, stated as the pair of runs it
/// separates.
#[test]
fn a_zero_exit_with_an_unsatisfied_slot_is_not_a_resolved_activation() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let slots = concat!(
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        "slots.items = { path = \"/dist/items.json\", kind = \"collection\" }\n",
    );

    // The process succeeds, writes one slot, and writes the other as
    // something the collection adapter refuses.
    let partial = executor
        .execute(
            &shell(
                "printf done > dist/report.txt; printf 'not json' > dist/items.json",
                slots,
            ),
            any_effective_runtime(),
        )
        .expect("the attempt completed")
        .expect_attempted();

    assert_eq!(partial.disposition(), Disposition::ContractFailed);
    assert_eq!(
        partial
            .result()
            .classification()
            .detail()
            .map(DispositionDetail::code),
        Some(DetailCode::SlotAdapterFailed)
    );
    assert!(
        partial.fate().is_some(),
        "a contract failure still settles an Activation with no further attempt authorized"
    );
    assert!(matches!(partial.fate(), Some(ActivationFate::Terminal(_))));

    // Per-slot independence: the other slot still yielded a candidate,
    // which is what an `evidence-from` binding would ask for.
    let report = observed_slots(&partial)
        .iter()
        .find(|observation| observation.slot() == &name("report"))
        .expect("the report slot was observed");
    let value = report
        .candidate()
        .expect("a satisfied slot beside an unsatisfied one")
        .value();
    assert!(engine.store.contains(&value).unwrap());

    // And the same graph with both slots satisfied resolves, so the
    // assertion above is about the contract rather than about the run.
    let whole = executor
        .execute(
            &shell(
                "printf done > dist/report.txt; printf '[1,2]' > dist/items.json",
                slots,
            ),
            any_effective_runtime(),
        )
        .expect("the attempt completed")
        .expect_attempted();
    assert_eq!(whole.disposition(), Disposition::Resolved);
    let resolution = whole
        .fate()
        .and_then(ActivationFate::resolution)
        .expect("a resolved attempt resolves its Activation");
    assert_eq!(resolution.slots().len(), 2);
    assert_eq!(
        resolution.basis(),
        crate::exec_records::Basis::Waking(whole.waking().waking())
    );
}

/// R4: the payload's process environment is exactly the selected
/// Runtime's authored `env`, and nothing ambient crosses into it — not
/// even a variable this very test process carries, which stands in for
/// an engine-operational variable such as `GIWRI_SANDBOX_HELPER` that
/// must never leak merely because the engine process received it.
#[test]
fn the_effective_environment_reaches_the_payload_and_nothing_ambient_does() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    // Reading (never setting — `std::env::set_var` is `unsafe` and this
    // workspace forbids `unsafe` outright) proves `CARGO_PKG_NAME` really
    // is set in this process, so its absence from the payload below is
    // evidence of exclusion rather than of a value that was never there
    // to leak.
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());

    let document = concat!(
        "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
        "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
        "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", ",
        "\"printf '%s|%s' $GREETING $CARGO_PKG_NAME > dist/report.txt; ",
        "cd / && printf anchored > \\\"$GIWRI_SCOPE_DIST/anchor.txt\\\"\"]\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        "slots.anchor = { path = \"/dist/anchor.txt\", kind = \"file\" }\n",
    );
    let ritual = RitualDocument::parse(document)
        .expect("the document parses")
        .ritual;
    let graph = ValidatedRitual::validate(ritual).expect("the fixture is a valid graph");
    let summon = graph.ritual().summons[&name("build")].clone();
    let runtime = graph
        .runtime(&name("build"))
        .expect("the Summon resolves to the declared Runtime")
        .clone();

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon,
        &runtime,
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, view_path("/dist")),
            BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
        ]),
    );

    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();
    assert_eq!(attempt.disposition(), Disposition::Resolved);

    let report = observed_slots(&attempt)
        .iter()
        .find(|observation| observation.slot() == &name("report"))
        .expect("the report slot was observed");
    let value = report.candidate().expect("the slot is satisfied").value();
    let written = String::from_utf8(engine.store.load(&value).unwrap()).unwrap();
    let fields: Vec<&str> = written.split('|').collect();
    assert_eq!(
        fields[0], "hi",
        "the Runtime's authored env variable reached the payload"
    );
    assert_eq!(
        fields[1], "",
        "nothing ambient -- not even a variable this test process itself carries -- \
             crossed into the payload"
    );

    // The scope anchor survives a payload that changed directory: the
    // companion variable names the scope's absolute location in the
    // payload's own world, under this realization the assembled host path.
    let anchor = observed_slots(&attempt)
        .iter()
        .find(|observation| observation.slot() == &name("anchor"))
        .expect("the anchor slot was observed");
    let value = anchor.candidate().expect("the slot is satisfied").value();
    assert_eq!(engine.store.load(&value).unwrap(), b"anchored");
}

/// Under a kernel-sandboxed realization the same companion variables name
/// the view paths themselves: one authored command is portable across
/// realizations because its anchors move with the world it runs in.
#[test]
fn sandboxed_scope_anchors_are_the_view_paths_themselves() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::claiming_isolation(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let plan = shell(
        "true",
        "slots.out = { path = \"/dist\", kind = \"tree\" }\n",
    );
    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("the refusal is a recorded attempt")
        .expect_attempted();
    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);

    let told = sandbox.last();
    let environment = told.environment();
    assert_eq!(
        environment["GIWRI_SCOPE_DIST"], "/dist",
        "inside the namespace the scope is exactly its authored view path"
    );
    assert_eq!(
        environment["GIWRI_SCOPE_DIST_TMP"], "/dist/tmp",
        "and a nested scratch scope is anchored the same way"
    );
}

/// Two authored paths that mangle to one companion variable would leave
/// one scope's anchor silently pointing at the other, so the attempt is a
/// known non-launch naming both paths — under either realization.
#[test]
fn colliding_scope_anchors_are_a_known_non_launch_naming_both_paths() {
    for sandboxed in [false, true] {
        let engine = engine();
        let registry = MemoryRecordRegistry::new();
        let timeline: Timeline = Arc::default();
        let sandbox = if sandboxed {
            Watched::claiming_isolation(&timeline)
        } else {
            Watched::running(&timeline)
        };
        let executor = Executor::new(
            &engine.store,
            &registry,
            &sandbox,
            &engine.cache,
            engine.workspace(),
            ExecutorInstanceId::generate(),
        );

        let graph = fixture(
            "command = [\"/bin/sh\", \"-c\", \"true\"]\n\
                 binding = [\n\
                   { kind = \"create\", path = \"/a-b\" },\n\
                   { kind = \"create\", path = \"/a_b\" },\n\
                 ]\n",
        );
        let summon = graph.ritual().summons[&name("build")].clone();
        let runtime = graph
            .runtime(&name("build"))
            .expect("the Summon resolves to the declared Runtime")
            .clone();
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon,
            &runtime,
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([
                BoundScope::fresh(BindingKind::Create, view_path("/a-b")),
                BoundScope::fresh(BindingKind::Create, view_path("/a_b")),
            ]),
        );

        let attempt = executor
            .execute(&plan, any_effective_runtime())
            .expect("the refusal is a recorded attempt")
            .expect_attempted();
        assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
        // A debug-rendered discriminant rather than `matches!`: the
        // macro's untaken arm is an untaken branch this always-matching
        // fixture could never cover, and the rendering carries the same
        // fact.
        let rendered = format!("{:?}", attempt.result().outcome());
        assert!(
            rendered.starts_with("NeverLaunched(Sandbox(Refused("),
            "a colliding anchor is a refusal: {rendered}"
        );
        assert!(
            rendered.contains("/a-b") && rendered.contains("/a_b"),
            "the refusal names both colliding paths: {rendered}"
        );
    }
}

/// A retryable failure records its terminal attempt fact and nothing else,
/// which is the recorded state meaning another Waking may still be allowed.
#[test]
fn a_retryable_failure_records_alone_and_leaves_the_activation_unresolved() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let plan = shell("exit 1", "").authorizing(AttemptAuthority::AnotherPermitted);
    let first = executor
        .execute(&plan, any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();

    assert_eq!(first.disposition(), Disposition::ExecutionFailed);
    assert!(first.left_activation_unresolved());
    assert_eq!(first.fate(), None);
    assert!(registry.lookup(first.result().id()).unwrap().is_some());
    assert!(
        registry
            .enumerate(Some(RecordKind::ActivationResolution))
            .unwrap()
            .is_empty()
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::TerminalDisposition))
            .unwrap()
            .is_empty(),
        "an Activation another attempt may still settle is not terminal"
    );

    // A second Waking of the same Activation, which settles it.
    let retry = shell("exit 1", "")
        .at(AttemptCoordinates::after(1, first.waking().waking()))
        .authorizing(AttemptAuthority::Final);
    let second = executor
        .execute(&retry, any_effective_runtime())
        .expect("the retry completed")
        .expect_attempted();

    assert!(!second.left_activation_unresolved());
    assert!(matches!(second.fate(), Some(ActivationFate::Terminal(_))));
    assert_eq!(
        second.waking().coordinates().previous(),
        Some(first.waking().waking()),
        "the attempt relationship is recorded rather than derived from a clock"
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .len(),
        2,
        "each attempt has its own terminal fact"
    );
}

/// Private execution state is removed and the outcome is a recorded field
/// rather than a silence.
#[test]
fn private_execution_state_is_removed_and_the_outcome_recorded() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let plan = shell(
        "printf keep > dist/report.txt; printf junk > dist/tmp/scratch.bin",
        "",
    );
    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();

    assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
    assert!(
        !engine
            .workspace()
            .join(plan.activation().to_string())
            .exists(),
        "the private execution state is gone"
    );
    assert!(
        attempt
            .result()
            .to_canonical_bytes()
            .windows(9)
            .any(|window| window == b"\"cleanup\""),
        "and the record says so"
    );

    // The scratch bytes were never preserved, whatever the outcome was.
    let scratch_value = ContentDigest::compute(DigestDomain::FileContent, b"junk");
    assert!(!engine.store.contains(&scratch_value).unwrap());
    assert!(
        retained_evidence(&attempt)
            .iter()
            .all(|value| !value.path().as_node().starts_with("/dist/tmp")),
        "scratch is not eligible state and never enters the retained set"
    );
    assert!(!retained_evidence(&attempt).is_empty());
}

/// The retention seam: §13's second question, asked of the same eligible
/// state. Under `only_when_resolved` a failed attempt keeps none of it, and
/// the same attempt under the default keeps all of it.
#[test]
fn retention_decides_whether_a_failed_attempt_keeps_its_eligible_state() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let script = "printf partial > dist/report.txt; exit 5";

    let frugal = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace().join("frugal"),
        ExecutorInstanceId::generate(),
    )
    .retaining(EvidenceRetention::OnlyWhenResolved);
    let discarded = frugal
        .execute(&shell(script, ""), any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();
    assert_eq!(discarded.disposition(), Disposition::ExecutionFailed);
    assert!(
        retained_evidence(&discarded).is_empty(),
        "a policy that retains nothing from a failure retains nothing"
    );

    let keeping = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace().join("keeping"),
        ExecutorInstanceId::generate(),
    )
    .retaining(EvidenceRetention::Always);
    let kept = keeping
        .execute(&shell(script, ""), any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();
    assert_eq!(kept.disposition(), Disposition::ExecutionFailed);
    assert!(
        !retained_evidence(&kept).is_empty(),
        "and the default keeps what an evidence-from binding would ask for"
    );
    assert!(
        engine
            .store
            .contains(&ContentDigest::compute(
                DigestDomain::FileContent,
                b"partial"
            ))
            .unwrap()
    );
}

/// The state the ordering law deliberately leaves open. The engine cannot
/// observe, so no terminal fact is recorded, and the Waking stays
/// *potentially executed* rather than being renamed a known failure.
#[test]
fn a_waking_the_engine_cannot_observe_is_left_ambiguous_rather_than_failed() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    // The bootstrap Runtime's two admissions and the Waking's own
    // transaction finalize; the terminal group's is stopped, so a Waking
    // exists and no result ever will.
    let observer = Arc::new(StopSecond {
        seen: Mutex::new(0),
    });
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let plan = shell("exit 0", "");
    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the terminal group could not be recorded");

    let waking = failure
        .ambiguous_waking()
        .expect("a Waking was authorized before the failure");
    assert!(failure.may_have_executed());
    assert!(failure.to_string().contains("may have executed"));

    let wakings = registry.enumerate(Some(RecordKind::Waking)).unwrap();
    assert_eq!(wakings.len(), 1, "the Waking is authoritative");
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty(),
        "and no terminal fact was synthesized to make retry policy applicable"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::TerminalDisposition))
            .unwrap()
            .is_empty()
    );
    assert!(launched(&timeline));
    assert_eq!(waking.as_uuid().get_version_num(), 7);
}

/// The engine's own ambiguity vocabulary is a recorded convenience, not
/// the only way to reach [`ExecutionFailure::Unobserved`]. Here nothing
/// interrupts a single registry transaction: the payload really spawns,
/// really exits `0`, and really leaves its declared slot unreadable — a
/// genuine `SlotObservationError::Unreadable`, converted through the
/// private `ObservationFailure` seam `finish` returns through, which no
/// other test in the workspace drives end to end (every other test
/// reaching that conversion constructs `ObservationFailure` directly).
/// A permission-denied read is infrastructure the engine could not
/// perform, not a workflow outcome, so it is `Unobserved` rather than a
/// terminal `WakingResult` inventing either a resolved or a failed slot.
#[test]
fn a_real_unreadable_slot_after_a_real_process_is_unobserved_not_invented() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
    let plan = shell(
        "printf x > dist/report.txt && chmod 000 dist/report.txt",
        slot,
    );

    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the process exited 0 but its declared slot could not be read back");

    assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
    assert!(failure.may_have_executed());
    assert!(failure.to_string().contains("may have executed"));
    assert!(
        std::error::Error::source(&failure).is_some(),
        "the cause that left the attempt unobserved is reachable as the source"
    );
    let waking = failure
        .ambiguous_waking()
        .expect("the process really ran under an authoritative Waking");
    assert_eq!(waking.as_uuid().get_version_num(), 7);

    assert_eq!(
        registry.enumerate(Some(RecordKind::Waking)).unwrap().len(),
        1,
        "the Waking is authoritative: a process really was spawned under it"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty(),
        "a permission-denied read invents neither a resolved nor a failed slot"
    );
    assert!(launched(&timeline), "the payload really was launched");
}

/// The sibling of the real slot-observation failure above: the declared
/// slot is perfectly readable, but a second, undeclared file the same
/// `create` binding also produced is not, so `finish` reaches the
/// genuinely different `HarvestEvidenceError` arm of the same private
/// `ObservationFailure` conversion instead of the `SlotObservationError`
/// one — a real process, through this exact `Executor` instantiation,
/// rather than a unit-constructed value.
#[test]
fn a_real_unreadable_harvest_candidate_after_a_real_process_is_unobserved_not_invented() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    let slot = "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n";
    let plan = shell(
        "printf x > dist/report.txt && printf y > dist/other.txt \
             && chmod 000 dist/other.txt",
        slot,
    );

    let failure = executor.execute(&plan, any_effective_runtime()).expect_err(
        "the declared slot could be read but an undeclared sibling in the same scope \
             could not be harvested",
    );

    assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
    assert!(failure.may_have_executed());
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
}

/// Lets the bootstrap Runtime's two admissions and the Waking's own
/// transaction through (R3 now performs three registry transactions
/// before a Waking exists: the `RuntimeResolution`, its
/// `RuntimeResolutionResult`, and the Waking itself) and stops the next
/// one — the terminal group's.
#[derive(Debug)]
struct StopSecond {
    seen: Mutex<u32>,
}

impl DurabilityObserver for StopSecond {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        if point != RegistryFailPoint::BeforeTransaction {
            return Continue::Proceed;
        }
        let mut seen = self.seen.lock().expect("the count is not poisoned");
        *seen += 1;
        if *seen >= 4 {
            return Continue::Abort;
        }
        Continue::Proceed
    }
}

/// The Waking records the envelope, the policy, the kind of isolation, and
/// the executor that ran it — everything an analysis needs to know what it
/// is comparing.
#[test]
fn a_waking_records_the_envelope_the_policy_the_isolation_and_the_executor() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let timeline: Timeline = Arc::default();
    let sandbox = Watched::running(&timeline);
    let instance = ExecutorInstanceId::generate();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        instance,
    )
    .clocked(ClockQuality::Synchronized);
    assert_eq!(executor.instance(), instance);

    let plan = shell("exit 0", "runtime = \"net\"\ntimeout = \"2m\"\n");
    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("the attempt completed")
        .expect_attempted();
    let waking = attempt.waking();

    assert_eq!(waking.activation(), plan.activation());
    assert_eq!(waking.continuation(), plan.continuation());
    assert_eq!(waking.executor(), instance);
    assert_eq!(
        waking.sandbox(),
        SandboxKind::Unsandboxed,
        "sandbox-less execution is a different envelope and says so"
    );
    assert!(!waking.sandbox().is_kernel_enforced());
    assert_eq!(
        waking.ambiguous_retry(),
        giwri_grammar::AmbiguousRetry::Unsafe,
        "a network capability makes replay of an unreported attempt unsafe by default"
    );
    assert_eq!(
        waking.envelope().ceilings().wall_clock(),
        std::time::Duration::from_secs(120)
    );
    assert_eq!(waking.envelope().network(), NetworkAuthority::Granted);
    assert_eq!(waking.coordinates(), AttemptCoordinates::first());
    assert!(
        waking
            .envelope()
            .scopes()
            .iter()
            .any(|scope| scope.kind() == BindingKind::Scratch),
        "the envelope states every scope the process could see"
    );
    assert!(attempt.result().elapsed().elapsed_ms() < 60_000);
}

/// The sandbox specification is built from the view and the plan, and from
/// nothing ambient.
#[test]
fn the_specification_grants_each_scope_the_authority_its_binding_kind_carries() {
    let engine = engine();
    let plan = shell("exit 0", "runtime = \"net\"\n");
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
        Vec::new(),
        &composed(&plan),
        SandboxSecretDelivery::none(),
        &StreamRouting::default(),
    );
    let grants: Vec<(&str, Writability)> = spec
        .scopes()
        .iter()
        .map(|grant| (grant.view_path().as_node(), grant.writability()))
        .collect();
    assert_eq!(
        grants,
        [
            ("/dist", Writability::Writable),
            ("/dist/tmp", Writability::Writable)
        ]
    );
    assert_eq!(spec.network(), NetworkAuthority::Granted);
    assert_eq!(spec.timeout(), DEFAULT_CEILING);
    assert_eq!(spec.argv(), plan.command());
    assert!(
        spec.environment().is_empty(),
        "the selected Runtime declares no env, so the specification is told none"
    );
    spec.validate().expect("the specification is realizable");

    let one = scope_grant(&view.scopes()[0]);
    assert_eq!(one.writability(), Writability::Writable);
    assert_eq!(one.host_path(), view.scopes()[0].host_path());
    drop(view.discard());
}

/// The specification carries the ceilings the envelope records, and carries
/// them the way each mechanism takes them: the one admitted `setrlimit`
/// slot as an rlimit, the writable-scratch footprint as the mount bound it
/// is.
///
/// Both are read from the same resolution the record is built from — one
/// implementation, called twice — so a backend can never be given a
/// contract the Waking did not state.
#[test]
fn the_specification_carries_exactly_the_ceilings_the_envelope_records() {
    let engine = engine();
    let plan = shell(
        "exit 0",
        "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
    );
    let view = assemble(
        plan.view(),
        &engine.store,
        &engine.cache,
        &engine.root.join("view"),
    )
    .unwrap();

    for sandbox in [SandboxKind::LinuxNamespaces, SandboxKind::Unsandboxed] {
        let ceilings = plan.effective_ceilings(sandbox);
        let spec = sandbox_spec(
            &view,
            &plan,
            sandbox,
            engine.root.join("sandbox"),
            Vec::new(),
            &composed(&plan),
            SandboxSecretDelivery::none(),
            &StreamRouting::default(),
        );
        assert_eq!(spec.timeout(), ceilings.wall_clock());
        assert_eq!(spec.ceilings(), &ceilings.backend_ceilings());
        assert_eq!(
            spec.ceilings(),
            &std::collections::BTreeMap::from([(giwri_sandbox::ResourceCeiling::CoreFileBytes, 0)]),
            "this plan populates the one admitted slot and none of the five R0 measured \
                 and did not admit"
        );
        assert_eq!(spec.scratch(), ceilings.scratch());
        assert!(!spec.scratch().is_unbounded());
        assert_eq!(
            ceilings.stdout_bytes(),
            Some(4_096),
            "the authored stream ceiling survives into the resolved set on both backends"
        );
    }

    // The two differ in exactly one thing, and it is the thing the
    // unsandboxed backend cannot do rather than a number it was given.
    let confined = plan.effective_ceilings(SandboxKind::LinuxNamespaces);
    let weak = plan.effective_ceilings(SandboxKind::Unsandboxed);
    assert_eq!(weak.wall_clock(), confined.wall_clock());
    assert_eq!(weak.stdout_bytes(), confined.stdout_bytes());
    assert_eq!(weak.scratch(), confined.scratch());
    assert_eq!(
        weak.core_file_status(),
        crate::resource_ceilings::EnforcementStatus::NotEstablished
    );
    assert_eq!(
        weak.scratch_status(),
        crate::resource_ceilings::EnforcementStatus::NotEstablished
    );
    assert_ne!(weak, confined);
    drop(view.discard());
}

/// The specification is told exactly the selected Runtime's authored
/// `env`, composed through [`EffectiveEnvironment::compose`] with the
/// (currently empty) provider-default contribution.
#[test]
fn the_specification_is_told_the_selected_runtimes_authored_environment() {
    let engine = engine();
    let document = concat!(
        "giwri_schema = \"0.5.0\"\n\n[ritual]\n",
        "runtime.envful = { capabilities = [], env = { GREETING = \"hi\" } }\n",
        "default-runtime = \"envful\"\nname = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"/bin/true\"]\n",
    );
    let ritual = RitualDocument::parse(document)
        .expect("the document parses")
        .ritual;
    let graph = ValidatedRitual::validate(ritual).expect("the fixture is a valid graph");
    let summon = graph.ritual().summons[&name("build")].clone();
    let runtime = graph
        .runtime(&name("build"))
        .expect("the Summon resolves to the declared Runtime")
        .clone();
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon,
        &runtime,
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
    );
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
        Vec::new(),
        &composed(&plan),
        SandboxSecretDelivery::none(),
        &StreamRouting::default(),
    );
    assert_eq!(
        spec.environment(),
        &BTreeMap::from([("GREETING".to_owned(), "hi".to_owned())])
    );
    drop(view.discard());
}

/// A real sandbox is rooted in an engine-owned directory of its own; the
/// development one starts the payload in the view, because binding nothing
/// is the only view it can give.
#[test]
fn the_sandbox_root_follows_the_kind_of_isolation_that_will_be_applied() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let attempt_root = engine.root.join("attempt");
    let view = assemble(
        &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        &engine.store,
        &engine.cache,
        &engine.root.join("view"),
    )
    .unwrap();

    let timeline: Timeline = Arc::default();
    let unsandboxed = Watched::running(&timeline);
    let development = Executor::new(
        &engine.store,
        &registry,
        &unsandboxed,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );
    assert_eq!(
        development.sandbox_root(&attempt_root, &view),
        view.root(),
        "binding nothing means the directory the payload starts in is the whole view"
    );

    let isolating = Watched::claiming_isolation(&timeline);
    let isolated = Executor::new(
        &engine.store,
        &registry,
        &isolating,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );
    assert_eq!(
        isolated.sandbox_root(&attempt_root, &view),
        attempt_root.join("sandbox"),
        "a tmpfs over the view root would hide the content the binds are sourced from"
    );
    drop(view.discard());
}

/// Cleanup that cannot complete is recorded as the failure it was rather
/// than swallowed.
#[test]
fn a_cleanup_that_cannot_complete_is_recorded_rather_than_swallowed() {
    let engine = engine();
    let view = assemble(
        &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        &engine.store,
        &engine.cache,
        &engine.root.join("view"),
    )
    .unwrap();

    assert_eq!(
        discard(&view, &engine.root.join("attempt")),
        CleanupOutcome::Removed
    );
    assert_eq!(
        discard(&view, &engine.root.join("attempt")),
        CleanupOutcome::Removed,
        "an attempt directory that is already gone is removed, not a failure"
    );

    // A view whose parent denies removal cannot be discarded, and the
    // outcome says which path refused.
    let held = engine.root.join("held");
    std::fs::create_dir_all(held.join("view/dist")).unwrap();
    std::fs::write(held.join("view/dist/one"), b"x").unwrap();
    let stubborn = ExecutionView::new(
        held.join("view"),
        vec![ResolvedScope::new(
            view_path("/dist"),
            BindingKind::Create,
            held.join("view/dist"),
        )],
        Vec::new(),
    );
    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert!(
        std::fs::remove_dir_all(held.join("view")).is_err(),
        "this test requires a runner that cannot remove from a read-only directory"
    );

    let outcome = discard(&stubborn, &held.join("attempt"));
    let detail = outcome
        .failure()
        .expect("a refused removal is a recorded failure, not a silence");
    assert!(detail.contains("view"));
    assert_eq!(CleanupOutcome::Removed.failure(), None);
    assert_eq!(CleanupOutcome::Retained.failure(), None);

    // A view that goes but an attempt directory that stays is the other
    // half of the same fact, and is recorded rather than rounded to
    // success.
    let stuck = engine.root.join("stuck");
    std::fs::create_dir_all(stuck.join("attempt")).unwrap();
    std::fs::create_dir_all(engine.root.join("free/dist")).unwrap();
    let removable = ExecutionView::new(
        engine.root.join("free"),
        vec![ResolvedScope::new(
            view_path("/dist"),
            BindingKind::Create,
            engine.root.join("free/dist"),
        )],
        Vec::new(),
    );
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o500)).unwrap();
    let refused = discard(&removable, &stuck.join("attempt"));
    assert!(
        refused
            .failure()
            .is_some_and(|detail| detail.contains("attempt")),
        "the attempt directory refused removal and the outcome says which: {refused}"
    );
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o700)).unwrap();

    std::fs::set_permissions(&held, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn an_observation_failure_renders_and_carries_what_prevented_it() {
    let slots = ObservationFailure::from(SlotObservationError::Storage(
        giwri_store::StoreError::new("id", giwri_store::StoreErrorKind::MissingContent),
    ));
    let harvest = ObservationFailure::from(HarvestEvidenceError::Unreadable {
        path: view_path("/dist/one"),
        source: std::io::Error::other("gone"),
    });
    let record = ObservationFailure::from(ExecutionRecordError::Storage(
        giwri_store::StoreError::new("id", giwri_store::StoreErrorKind::MissingContent),
    ));

    for failure in [slots, harvest, record] {
        assert!(!failure.to_string().is_empty());
        assert!(std::error::Error::source(&failure).is_some());
        assert!(format!("{failure:?}").len() > 2);
    }
}
