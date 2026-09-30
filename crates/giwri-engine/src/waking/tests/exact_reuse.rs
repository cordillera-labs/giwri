use super::*;

// ---------------------------------------------------------------- reuse

/// A realization the provider can identify exactly, so that the half of
/// the lifecycle that runs *after* the provider has answered can be
/// measured without a provider ecosystem's tooling standing behind it.
fn realized(
    identity: &str,
) -> crate::runtime_resolution::ObtainedRuntime<crate::runtime_fixture::WholeTreeRuntime> {
    crate::runtime_resolution::ObtainedRuntime::obtained(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        giwri_domain::ContentDigest::compute(
            DigestDomain::RuntimeDefinition,
            b"the pinned Runtime",
        ),
        crate::runtime_fixture::WholeTreeRuntime::exactly(identity, "/executor/local/base"),
    )
}

/// A realization the provider cannot identify at all, which is what the
/// bootstrap host userspace is.
fn unidentified()
-> crate::runtime_resolution::ObtainedRuntime<crate::runtime_fixture::ScatteredPathsRuntime> {
    crate::runtime_resolution::ObtainedRuntime::obtained(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        giwri_domain::ContentDigest::compute(
            DigestDomain::RuntimeDefinition,
            b"the pinned Runtime",
        ),
        crate::runtime_fixture::ScatteredPathsRuntime::weakly_from(&["/usr"]),
    )
}

/// The plan's own resolved input set, made durable — which §4.1 requires
/// before the attempt that names it, and which the reuse key reads back
/// rather than reconstructing.
fn resolving(store: &Store, registry: &MemoryRecordRegistry, body: &str) -> ActivationPlan {
    let activation = ActivationId::generate();
    // One declared input, because the contract keys each resolved input's
    // value, target and access: a set with none would leave that member
    // stated but never exercised.
    let value = crate::projection::ImmutableValue::file(
        store
            .preserve(DigestDomain::FileContent, b"the source")
            .expect("the value preserves")
            .digest(),
    )
    .expect("a file value");
    let routed = crate::dataflow_fixture::routed("out", "/in/source.txt", value);
    let set = crate::dataflow_fixture::coherent_at(store, activation, &[routed])
        .expect("one input never contradicts itself");
    crate::input_resolution::record_resolved_inputs(store, registry, &set)
        .expect("the set becomes durable");
    ActivationPlan::of_summon(
        activation,
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(body),
        &runtime_of(body),
        None,
        set.id(),
        ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
    )
}

/// A Summon declaring `exact` and one declared output slot, so a
/// substituted Activation has a contract to receive the source's value
/// into.
const EXACT: &str = concat!(
    "command = [\"/bin/sh\", \"-c\", \"printf answer > /dist/report.txt\"]\n",
    "reuse = \"exact\"\n",
    "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
);

/// One plan whose Summon declares `reuse`, with its input set durable.
fn exact_plan(store: &Store, registry: &MemoryRecordRegistry) -> ActivationPlan {
    resolving(store, registry, EXACT)
}

/// The one recorded decision this history holds, when it holds one.
fn decisions(store: &Store, registry: &MemoryRecordRegistry) -> Vec<ReuseDecision> {
    crate::instance_recovery::recorded_family(
        store,
        registry,
        RecordKind::ReuseDecision,
        ReuseDecision::decode,
    )
    .expect("recorded decisions read")
}

fn wakings(store: &Store, registry: &MemoryRecordRegistry) -> Vec<Waking> {
    crate::instance_recovery::recorded_family(store, registry, RecordKind::Waking, Waking::decode)
        .expect("recorded attempts read")
}

/// A Waking that ran under kernel-enforced isolation, declared `exact`,
/// resolved, and still has its value — the four things source eligibility
/// asks — written straight into history because the fixture executor
/// cannot claim confinement it does not provide.
fn source_of(
    store: &Store,
    registry: &MemoryRecordRegistry,
    plan: &ActivationPlan,
    key: crate::reuse_key::ReuseKey,
    value: &[u8],
) -> RecordId {
    let source_plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        plan.continuation(),
        plan.summon().clone(),
        &summon(EXACT),
        &runtime_of(EXACT),
        None,
        plan.resolved_inputs(),
        plan.view().clone(),
    );
    let waking = Waking::new(
        source_plan.mint_record(RecordKind::Waking),
        WakingId::generate(),
        &source_plan,
        ReuseOutcome::Miss,
        Some(key),
        &crate::runtime_fixture::any_obtained_runtime(),
        EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                std::time::Duration::from_secs(1),
            ),
        ),
        SandboxKind::LinuxNamespaces,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );
    record_waking(store, registry, &WakingAdmissions::new(), &waking, None)
        .expect("the source attempt is authorized");
    let held = store
        .preserve(DigestDomain::FileContent, value)
        .expect("the value preserves")
        .digest();
    let resolution = ActivationResolution::new(
        RecordId::generate(RecordKind::ActivationResolution),
        source_plan.activation(),
        crate::exec_records::Basis::Waking(waking.waking()),
        vec![SlotCandidate::new(
            name("report"),
            giwri_grammar::SlotKind::File,
            held,
        )],
    );
    let body = store
        .preserve(
            ActivationResolution::DOMAIN,
            &resolution.to_canonical_bytes(),
        )
        .expect("the body preserves");
    let mut transaction = registry.begin().expect("a transaction");
    transaction
        .admit(resolution.id(), body)
        .expect("the resolution admits");
    transaction.finalize().expect("the group finalizes");
    resolution.id()
}

/// Every attempt whose realization the provider could identify records the
/// contract it ran under — whatever the declared policy, so a Summon later
/// switched to `exact` is answerable from facts — and a `never` Summon
/// mints no decision, because the resolved keyword and that absence are
/// together the whole explanation.
#[test]
fn a_strong_realization_records_its_contract_and_a_never_summon_explains_itself() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let plan = resolving(
        &engine.store,
        &registry,
        "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n",
    );
    assert_eq!(plan.reuse(), giwri_grammar::ReusePolicy::Never);

    let attempt = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect("the attempt reached a known outcome")
        .expect_attempted();
    assert!(
        attempt.waking().reuse_key().is_some(),
        "a strong realization identifies the contract this attempt ran under"
    );
    assert_eq!(attempt.waking().policy(), giwri_grammar::ReusePolicy::Never);
    assert_eq!(attempt.waking().reuse(), ReuseOutcome::Miss);
    assert!(
        decisions(&engine.store, &registry).is_empty(),
        "a declared `never` is explained by the keyword and this absence"
    );
}

/// One accessor answers where an Activation's values are, however it
/// reached them — so a caller pushing a resolution downstream never has to
/// know whether a process ran.
#[test]
fn one_accessor_answers_where_an_activations_values_are() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let outcome = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized)
    .execute(&shell("exit 0", ""), any_effective_runtime())
    .expect("the attempt reached a known outcome");
    assert!(
        outcome.resolution().is_some(),
        "an attempt that resolved carries the values it resolved"
    );
    assert_eq!(
        outcome.expect_attempted().disposition(),
        Disposition::Resolved
    );
}

/// A provider that cannot say which userspace it realized has nothing to
/// compare, so an `exact` Summon under one misses before any lookup and
/// its attempt records no contract at all.
#[test]
fn a_weak_realization_yields_no_contract_and_a_named_miss() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let plan = exact_plan(&engine.store, &registry);
    let attempt = executor
        .realized(&plan, any_effective_runtime(), &unidentified())
        .expect("the attempt reached a known outcome")
        .expect_attempted();
    assert_eq!(attempt.waking().reuse_key(), None);
    assert_eq!(attempt.waking().policy(), giwri_grammar::ReusePolicy::Exact);

    let recorded = decisions(&engine.store, &registry);
    assert_eq!(recorded.len(), 1, "an exact miss says why, and once");
    assert_eq!(recorded[0].activation(), plan.activation());
    assert_eq!(recorded[0].key(), None);
    assert_eq!(
        recorded[0].answer(),
        ReuseAnswer::Miss {
            reason: MissReason::WeakRuntimeIdentity
        }
    );
}

/// An `exact` Activation whose contract no eligible source shares runs,
/// and the miss becomes durable in the same transaction that authorized
/// the attempt it explains.
#[test]
fn an_exact_miss_is_recorded_beside_the_attempt_it_authorized() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let plan = exact_plan(&engine.store, &registry);
    let attempt = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect("the attempt reached a known outcome")
        .expect_attempted();
    let key = attempt
        .waking()
        .reuse_key()
        .expect("a strong realization identifies the contract");

    let recorded = decisions(&engine.store, &registry);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].key(), Some(key));
    assert_eq!(
        recorded[0].answer(),
        ReuseAnswer::Miss {
            reason: MissReason::NoSource
        }
    );
}

/// The whole of a hit: no Waking, no `WakingResult`, no fault decision,
/// and a current-run resolution carrying the source's values under a basis
/// that names where they came from.
#[test]
fn an_eligible_source_resolves_the_activation_without_any_attempt() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    // The contract this Activation would run under, learned by running it
    // once rather than by recomputing it here.
    let first = exact_plan(&engine.store, &registry);
    let key = executor
        .realized(&first, any_effective_runtime(), &realized("sha256:one"))
        .expect("the first attempt reached a known outcome")
        .expect_attempted()
        .waking()
        .reuse_key()
        .expect("a strong realization identifies the contract");
    let source = source_of(&engine.store, &registry, &first, key, b"the prior answer");
    let attempts_before = wakings(&engine.store, &registry).len();
    let results_before = registry
        .enumerate(Some(RecordKind::WakingResult))
        .expect("an enumeration")
        .len();

    let plan = exact_plan(&engine.store, &registry);
    let outcome = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect("the Activation is resolved");
    let decision = outcome
        .decision()
        .expect("an eligible source resolves the Activation by substitution")
        .clone();
    let resolution = outcome
        .resolution()
        .expect("and hands it the values it was resolved with")
        .clone();

    assert_eq!(
        wakings(&engine.store, &registry).len(),
        attempts_before,
        "no process ran, so no attempt was authorized"
    );
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .expect("an enumeration")
            .len(),
        results_before,
        "and there is no terminal attempt fact either"
    );
    assert_eq!(
        decision.answer(),
        ReuseAnswer::Hit {
            source,
            witnesses: 1
        }
    );
    assert_eq!(decision.key(), Some(key));
    assert_eq!(resolution.activation(), plan.activation());
    assert_eq!(
        resolution.basis(),
        crate::exec_records::Basis::Substitution(source)
    );
    assert_eq!(
        resolution.value(&name("report")),
        Some(giwri_domain::ContentDigest::compute(
            DigestDomain::FileContent,
            b"the prior answer"
        )),
        "the values are the resolution, so they are this Activation's now"
    );
    assert!(registry.lookup(decision.id()).expect("a lookup").is_some());
    assert!(
        registry
            .lookup(resolution.id())
            .expect("a lookup")
            .is_some()
    );

    // A retry never substitutes, whatever the store holds: the attempt
    // exists because the Activation is being tried again.
    let retried = plan.at(AttemptCoordinates::after(1, WakingId::generate()));
    let attempt = executor
        .realized(&retried, any_effective_runtime(), &realized("sha256:one"))
        .expect("a retry runs")
        .expect_attempted();
    assert_eq!(
        attempt.waking().reuse_key(),
        Some(key),
        "a retry still records the contract, so a later source may be one"
    );
    let retry_miss = decisions(&engine.store, &registry)
        .into_iter()
        .find(|decision| {
            decision.answer()
                == ReuseAnswer::Miss {
                    reason: MissReason::RetryAttempt,
                }
        })
        .expect("a retry records why it did not substitute");
    assert_eq!(retry_miss.key(), Some(key));
}

/// A contract that cannot compose decides nothing about reuse: no view was
/// staged, no attempt was authorized, and no decision was minted about a
/// program that could never have run.
#[test]
fn a_contract_that_cannot_compose_is_a_staging_failure_and_mints_no_decision() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let coherent = exact_plan(&engine.store, &registry);
    let plan = ActivationPlan::of_summon(
        coherent.activation(),
        coherent.continuation(),
        coherent.summon().clone(),
        &summon(EXACT),
        &runtime_of(EXACT),
        None,
        coherent.resolved_inputs(),
        ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, view_path("/dist")),
            BoundScope::fresh(BindingKind::Scratch, view_path("/dist")),
        ]),
    );

    let failure = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect_err("two kinds at one node are not one contract");
    assert!(matches!(failure, ExecutionFailure::Staging(_)));
    assert!(!failure.may_have_executed());
    assert!(
        decisions(&engine.store, &registry).is_empty(),
        "nothing was decided, because there was no contract to decide about"
    );
    assert!(
        wakings(&engine.store, &registry).is_empty(),
        "and no attempt was authorized"
    );
}

/// The input set §4.1 makes authoritative is read back rather than
/// reconstructed, so a history that cannot supply it stops before any
/// decision is reached — deliberately not as a miss.
#[test]
fn a_contract_that_cannot_be_read_stops_before_any_decision() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    // No record states these inputs at all.
    let orphaned = plan_of(EXACT);
    let failure = executor
        .realized(&orphaned, any_effective_runtime(), &realized("sha256:one"))
        .expect_err("no admitted record states these inputs");
    assert!(matches!(failure, ExecutionFailure::Lookup(_)));
    assert!(
        failure
            .to_string()
            .contains("reuse planning reached no answer")
    );
    assert!(std::error::Error::source(&failure).is_some());
    assert!(!failure.may_have_executed());
    assert_eq!(failure.ambiguous_waking(), None);

    // A record states them and this build cannot read what it says.
    let body = engine
        .store
        .preserve(crate::input_resolution::ResolvedInputSet::DOMAIN, b"{}")
        .expect("bytes preserve");
    let id = RecordId::generate(RecordKind::ResolvedInputSet);
    let mut transaction = registry.begin().expect("a transaction");
    transaction.admit(id, body).expect("it admits");
    transaction.finalize().expect("it finalizes");
    let unreadable = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(EXACT),
        &runtime_of(EXACT),
        None,
        id,
        ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
    );
    let failure = executor
        .realized(
            &unreadable,
            any_effective_runtime(),
            &realized("sha256:one"),
        )
        .expect_err("that is not an input set this build can read");
    assert!(matches!(failure, ExecutionFailure::Lookup(_)));
    assert!(
        decisions(&engine.store, &registry).is_empty(),
        "a search that could not be performed is not a miss"
    );
}

/// A history whose own `Waking` family this build cannot read has
/// established nothing about whether a source exists, so planning stops
/// rather than recording a search it never performed.
#[test]
fn a_source_projection_that_cannot_be_read_stops_before_any_decision() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let plan = exact_plan(&engine.store, &registry);
    let body = engine
        .store
        .preserve(Waking::DOMAIN, b"{\"schema\":4}")
        .expect("bytes preserve");
    let mut transaction = registry.begin().expect("a transaction");
    transaction
        .admit(RecordId::generate(RecordKind::Waking), body)
        .expect("it admits");
    transaction.finalize().expect("it finalizes");

    let failure = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect_err("this build cannot read that attempt");
    assert!(matches!(failure, ExecutionFailure::Lookup(_)));
    assert!(
        registry
            .enumerate(Some(RecordKind::ReuseDecision))
            .expect("an enumeration")
            .is_empty(),
        "a search that could not be performed is not a miss"
    );
}

/// A substitution group the store will not accept leaves the Activation
/// exactly as unresolved as it was: nothing ran, and nothing was recorded.
#[test]
fn a_substitution_the_store_refuses_leaves_the_activation_unresolved() {
    let engine = engine();
    let armed = Arc::new(AtomicBool::new(false));
    let timeline: Timeline = Arc::default();
    let store = ContentStore::observed_by(
        AssumedDurable::new(MemoryObjectStore::new()),
        DurabilityObservation::by(Watching::refusing_after(&timeline, &armed)),
    );
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let first = exact_plan(&store, &registry);
    let key = executor
        .realized(&first, any_effective_runtime(), &realized("sha256:one"))
        .expect("the first attempt reached a known outcome")
        .expect_attempted()
        .waking()
        .reuse_key()
        .expect("a strong realization identifies the contract");
    source_of(&store, &registry, &first, key, b"the prior answer");

    let plan = exact_plan(&store, &registry);
    // Everything preserved from here is refused, so the substitution's own
    // bodies never become durable.
    armed.store(true, Ordering::SeqCst);
    let failure = executor
        .realized(&plan, any_effective_runtime(), &realized("sha256:one"))
        .expect_err("the group could not be made authoritative");
    assert!(matches!(failure, ExecutionFailure::Substitution(_)));
    assert!(failure.to_string().contains("the Activation is"));
    assert!(std::error::Error::source(&failure).is_some());
    assert!(
        !failure.may_have_executed(),
        "nothing ran, so nothing can have run"
    );
    assert_eq!(failure.ambiguous_waking(), None);
    assert!(
        registry
            .enumerate(Some(RecordKind::ActivationResolution))
            .expect("an enumeration")
            .len()
            == 1,
        "only the source stands; the refused group recorded nothing"
    );
}

/// One outcome answers the four questions a caller has, for both rows —
/// which is what lets a caller push a resolution downstream without
/// knowing whether a process ran.
#[test]
fn an_outcome_answers_the_same_questions_however_it_was_reached() {
    let engine = engine();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Unsandboxed::new();
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized);

    let attempted = executor
        .execute(&shell("exit 0", ""), any_effective_runtime())
        .expect("the attempt reached a known outcome");
    assert_eq!(attempted.disposition(), Disposition::Resolved);
    assert!(attempted.waking().is_some());
    assert_eq!(
        attempted.undelivered_launch(),
        None,
        "a payload that ended has no non-launch to explain"
    );
    assert!(attempted.resolution().is_some());

    // A realization the development sandbox refuses: the Waking is
    // authorized, the engine observes that nothing started, and the prose
    // reaches the caller once.
    let refused = executor
        .realized(
            &shell("exit 0", ""),
            any_effective_runtime(),
            &unidentified(),
        )
        .expect("a known non-launch is a known outcome");
    assert_eq!(refused.disposition(), Disposition::ExecutionFailed);
    assert!(
        refused
            .undelivered_launch()
            .is_some_and(|failure| failure.contains("private mount namespace")),
        "the engine's own account of why nothing started"
    );
    assert!(refused.resolution().is_none());

    let substituted = ActivationOutcome::Substituted {
        decision: ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            ActivationId::generate(),
            None,
            ReuseAnswer::Hit {
                source: RecordId::generate(RecordKind::ActivationResolution),
                witnesses: 1,
            },
        ),
        resolution: ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            ActivationId::generate(),
            RecordId::generate(RecordKind::ActivationResolution),
            Vec::new(),
        ),
    };
    assert_eq!(
        substituted.disposition(),
        Disposition::Resolved,
        "a hit decides only that this Activation's values are a prior resolution's"
    );
    assert_eq!(substituted.waking(), None, "no process ran");
    assert!(substituted.decision().is_some());
    assert!(
        attempted.decision().is_none(),
        "an attempt's own decision is recorded beside the Waking it authorized"
    );
    assert_eq!(
        substituted.undelivered_launch(),
        None,
        "nothing was launched and nothing failed to launch either"
    );
    assert!(substituted.resolution().is_some());
    assert!(format!("{substituted:?}").contains("Substituted"));
    assert_eq!(substituted, substituted.clone());
}

/// A caller that arranged a physical attempt and was handed a
/// substitution has had its premise falsified, and answering an absence
/// would let it go on asserting about nothing.
#[test]
#[should_panic(expected = "resolved by substitution")]
fn expecting_an_attempt_of_a_substituted_activation_is_a_falsified_premise() {
    let decision = ReuseDecision::new(
        RecordId::generate(RecordKind::ReuseDecision),
        ActivationId::generate(),
        None,
        ReuseAnswer::Hit {
            source: RecordId::generate(RecordKind::ActivationResolution),
            witnesses: 1,
        },
    );
    let resolution = ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        ActivationId::generate(),
        RecordId::generate(RecordKind::ActivationResolution),
        Vec::new(),
    );
    let substituted = ActivationOutcome::Substituted {
        decision,
        resolution,
    };
    assert!(substituted.resolution().is_some());
    drop(substituted.expect_attempted());
}
