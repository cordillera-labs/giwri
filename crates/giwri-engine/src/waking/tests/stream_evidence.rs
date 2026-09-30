use super::*;

// -----------------------------------------------------------------------
// The one-way STDIO boundary
// -----------------------------------------------------------------------

/// Runs `plan` to a terminal fact through a real unsandboxed payload.
fn attempted(engine: &Engine, plan: &ActivationPlan) -> Attempt {
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .retaining(EvidenceRetention::Always)
    .execute(plan, any_effective_runtime())
    .expect("a known outcome")
    .expect_attempted()
}

/// What one recorded stream fact's content actually is.
fn kept(engine: &Engine, digest: Option<giwri_domain::ContentDigest>) -> Option<Vec<u8>> {
    digest.map(|digest| {
        engine
            .store
            .load(&digest)
            .expect("the engine preserved what it recorded")
    })
}

/// A stream a slot claims is a semantic value, observed exactly as a path
/// slot's value is — and the stream nothing claims is a diagnostic
/// fragment that a *resolved* Waking drops, because it exists to explain a
/// failure and there is none to explain.
#[test]
fn a_claimed_stream_resolves_to_a_value_and_an_unclaimed_one_is_dropped_on_success() {
    let engine = engine();
    let plan = shell(
        "printf 'the value' ; printf 'chatter' >&2",
        "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::Resolved);
    let said = attempt.result().stdio().stdout();
    assert_eq!(said.mode(), CaptureRetention::Semantic);
    assert!(said.complete() && !said.truncated());
    assert_eq!(said.retained_bytes(), 9);
    assert_eq!(
        kept(&engine, said.head()).as_deref(),
        Some(b"the value".as_slice())
    );
    assert_eq!(said.tail(), None, "a semantic capture has no tail");

    let candidate = attempt
        .result()
        .candidates()
        .iter()
        .find(|observed| observed.slot() == &name("said"))
        .and_then(SlotObservation::candidate)
        .expect("the claimed stream is a candidate value");
    assert_eq!(candidate.value(), said.head().unwrap());

    let complained = attempt.result().stdio().stderr();
    assert_eq!(complained.mode(), CaptureRetention::Diagnostic);
    assert!(complained.complete());
    assert_eq!(
        (
            complained.head(),
            complained.tail(),
            complained.retained_bytes()
        ),
        (None, None, 0),
        "a resolved Waking's diagnostic fragment is dropped rather than kept"
    );
}

/// A failed Waking keeps the fragment, which is what the mode is for.
#[test]
fn a_failed_waking_retains_its_unclaimed_streams_as_evidence() {
    let engine = engine();
    let plan = shell("printf 'why it failed' >&2 ; exit 3", "");
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    let complained = attempt.result().stdio().stderr();
    assert_eq!(complained.mode(), CaptureRetention::Diagnostic);
    assert_eq!(
        kept(&engine, complained.head()).as_deref(),
        Some(b"why it failed".as_slice())
    );
    assert_eq!(
        complained.tail(),
        None,
        "nothing was dropped, so there is no gap"
    );
    assert!(!complained.truncated());
    assert_eq!(
        complained.limit_bytes(),
        (giwri_sandbox::DIAGNOSTIC_HEAD_BYTES + giwri_sandbox::DIAGNOSTIC_TAIL_BYTES) as u64,
        "the recorded ceiling is the window's own sum"
    );

    let said = attempt.result().stdio().stdout();
    assert_eq!(said.retained_bytes(), 0, "nothing was written to it");
    assert_eq!(said.head(), None);
}

/// A declared `discard` keeps nothing whatever the outcome — and the
/// stream is still drained, which is what makes it a retention decision
/// rather than an execution one.
#[test]
fn a_discarding_waking_drains_its_streams_and_keeps_nothing() {
    let engine = engine();
    let plan = shell(
        "printf 'a credential' >&2 ; exit 3",
        "diagnostic_capture = \"discard\"\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    let complained = attempt.result().stdio().stderr();
    assert_eq!(complained.mode(), CaptureRetention::Discard);
    assert!(
        complained.complete(),
        "the stream was read to its end: `discard` decides only what is kept"
    );
    assert_eq!(
        (
            complained.head(),
            complained.tail(),
            complained.retained_bytes()
        ),
        (None, None, 0)
    );
    assert!(
        !engine
            .store
            .contains(&giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::FileContent,
                b"a credential"
            ))
            .expect("the store answers"),
        "and the bytes reached no content-addressed storage at all"
    );
}

/// A Runtime that declares a secret derives that refusal without anything
/// being authored, which is the whole of §8.4's durable-fragment
/// consequence.
#[test]
fn a_secret_declaring_runtime_derives_the_refusal_to_keep_its_streams() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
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
    .retaining(EvidenceRetention::Always)
    .resolving_secrets(&secrets);

    let graph = secret_fixture(
        "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n",
        "printf leaked >&2 ; exit 3",
    );
    let plan = secret_plan(&graph);
    let runtime = giwri_ritual::effective_runtime(&graph, &name("build")).expect("one Runtime");
    let attempt = executor
        .execute(&plan, runtime)
        .expect("a known outcome")
        .expect_attempted();

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        attempt.result().stdio().stderr().mode(),
        CaptureRetention::Discard,
        "declared secret authority derives the refusal with nothing authored"
    );
    assert!(
        !engine
            .store
            .contains(&giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::FileContent,
                b"leaked"
            ))
            .expect("the store answers")
    );
}

/// A semantic capture is exact or failed, and a breach outranks whatever
/// the wait saw: the group was ended for it, so the payload's own status is
/// not what gets recorded.
#[test]
fn a_semantic_capture_past_its_ceiling_fails_the_waking_and_outranks_the_exit() {
    let engine = engine();
    let plan = shell(
        "head -c 200000 /dev/zero | tr '\\\\0' x ; exit 0",
        "slots.said = { stream = \"stdout\", limit = \"16B\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::StdioCaptureLimitExceeded
    );
    let said = attempt.result().stdio().stdout();
    assert!(!said.complete() && said.truncated());
    assert_eq!(said.retained_bytes(), 17, "one byte past the ceiling");
    assert_eq!(said.limit_bytes(), 16);
    assert!(
        attempt.result().candidates().is_empty(),
        "a breached capture is no value, so it is no candidate"
    );
}

/// The breach is the fact of the stream that exceeded its ceiling and of
/// no other. The group is ended for it, and every stream of the attempt
/// ends with the group — but a stream that stayed under its own ceiling is
/// recorded as exactly what it said, not as one more byte than it said.
#[test]
fn a_breach_on_one_stream_is_not_recorded_against_the_other() {
    let engine = engine();
    let plan = shell(
        "printf fine >&2 ; head -c 200000 /dev/zero | tr '\\\\0' x ; exit 0",
        "slots.said = { stream = \"stdout\", limit = \"16B\", kind = \"file\" }\n\
             slots.complained = { stream = \"stderr\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::StdioCaptureLimitExceeded
    );
    let said = attempt.result().stdio().stdout();
    assert!(!said.complete() && said.truncated());
    let complained = attempt.result().stdio().stderr();
    assert!(
        !complained.truncated(),
        "the neighbour stayed under its ceiling: nothing of it is missing"
    );
    assert_eq!(complained.retained_bytes(), 4, "and it holds all it said");
}

/// Two Wakings of one Activation carry byte-identical
/// `EffectiveResourceCeilings`, and history can reconstruct them without
/// consulting this binary's constants.
///
/// `docs/waking-resource-ceiling-semantics.md` §5: a retry is another
/// physical Waking of the *same* Activation and therefore retains the exact
/// effective ceilings of that Activation's attempt contract. A retry that
/// quietly received a longer ceiling would not be a faithful retry. The
/// assertion is an explicit equality rather than an inference from
/// provenance retention (`docs/architecture-test-contract-assessment.md`
/// §6.3), and it is made over the canonical bytes, because equality of two
/// values is not the property history depends on — equality of what they
/// encode to is.
#[test]
fn two_wakings_of_one_activation_carry_byte_identical_effective_ceilings() {
    let engine = engine();
    let plan = shell(
        "exit 3",
        "timeout = \"90s\"\n\
             slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
    );

    let first = attempted(&engine, &plan);
    let second = attempted(&engine, &plan);
    assert_eq!(
        first.disposition(),
        Disposition::ExecutionFailed,
        "a failed attempt is what a retry follows"
    );
    assert_eq!(
        first.waking().activation(),
        second.waking().activation(),
        "one Activation, two attempts"
    );
    assert_ne!(first.waking().id(), second.waking().id());

    let ceilings = |attempt: &Attempt| *attempt.waking().envelope().ceilings();
    assert_eq!(ceilings(&first), ceilings(&second));
    assert_eq!(
        body_bytes(first.waking()),
        body_bytes(second.waking()),
        "and the envelopes encode identically, which is the property a later reader has"
    );

    // Reconstruction reads the record. The authored 90s is not any
    // constant this build ships, so a reader that had re-defaulted would
    // say 3600s instead.
    let read =
        Waking::decode(&first.waking().to_canonical_bytes()).expect("a recorded Waking reads back");
    let recorded = read.envelope().ceilings();
    assert_eq!(recorded.wall_clock(), std::time::Duration::from_secs(90));
    assert_ne!(
        recorded.wall_clock(),
        crate::resource_ceilings::DEFAULT_CEILING,
        "the recorded value is the authored one, not a later binary's default"
    );
    assert_eq!(recorded.stdout_bytes(), Some(4_096));
    assert_ne!(
        recorded.stdout_bytes(),
        Some(crate::resource_ceilings::DEFAULT_CAPTURE_LIMIT)
    );
    assert_eq!(*recorded, ceilings(&first));

    // And changing a ceiling is changed execution context rather than an
    // unnoticed retry mutation: it is a different contract, and the key
    // says so before anything runs.
    let longer = shell(
        "exit 3",
        "timeout = \"120s\"\n\
             slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
    );
    assert_ne!(
        longer.effective_ceilings(SandboxKind::Unsandboxed),
        plan.effective_ceilings(SandboxKind::Unsandboxed)
    );
}

/// The canonical envelope bytes of one recorded Waking.
fn body_bytes(waking: &Waking) -> Vec<u8> {
    let rendered = waking.to_canonical_bytes();
    let text = String::from_utf8(rendered).expect("canonical bytes are text");
    let start = text
        .find(r#""envelope":"#)
        .expect("every Waking states one");
    let end = text[start..]
        .find(r#","environment""#)
        .expect("the envelope is followed by the environment");
    text.as_bytes()[start..start + end].to_vec()
}

/// A configured ceiling and an observed use are two facts in two records,
/// and the payload's own prose is neither.
///
/// `docs/waking-resource-ceiling-semantics.md` §6: the configured ceiling is
/// authoritative execution policy and lives on the Waking's envelope before
/// the payload exists; what the payload actually used is evidence and lives
/// on the result beside it. A command writing "out of memory" is evidence
/// from the command, not proof that a GIWRI ceiling caused anything, and
/// nothing here reads it.
#[test]
fn a_configured_ceiling_an_observed_use_and_the_payloads_prose_stay_three_things() {
    let engine = engine();
    let plan = shell(
        "printf 'fatal: out of memory' >&2 ; printf ok ; exit 0",
        "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(
        attempt.disposition(),
        Disposition::Resolved,
        "classification reads the outcome and the contract, never the payload's prose"
    );
    assert!(attempt.result().classification().detail().is_none());

    let ceilings = plan.effective_ceilings(SandboxKind::Unsandboxed);
    assert_eq!(
        ceilings.stdout_bytes(),
        Some(4_096),
        "the configured ceiling is resolved before the payload and recorded on the envelope"
    );
    let said = attempt.result().stdio().stdout();
    assert_eq!(said.retained_bytes(), 2, "what it used is a separate fact");
    assert!(
        said.retained_bytes() < ceilings.stdout_bytes().expect("a claimed stream"),
        "and the two are compared rather than conflated"
    );
    assert!(said.complete() && !said.truncated());
}

/// An empty stream is a value in both kinds, and for `collection` it is the
/// empty collection rather than a refused adapter.
#[test]
fn an_empty_stream_resolves_to_the_empty_value_of_its_declared_kind() {
    let engine = engine();
    for (kind, expected) in [("file", b"".as_slice()), ("collection", b"[]".as_slice())] {
        let plan = shell(
            "true",
            &format!("slots.said = {{ stream = \"stdout\", kind = \"{kind}\" }}\n"),
        );
        let attempt = attempted(&engine, &plan);
        assert_eq!(
            attempt.disposition(),
            Disposition::Resolved,
            "a command that printed nothing is a command that found nothing, not a \
                 producer that wrote something wrong: {kind}"
        );
        let said = attempt.result().stdio().stdout();
        assert_eq!(said.retained_bytes(), 0);
        let candidate = attempt
            .result()
            .candidates()
            .iter()
            .find(|observed| observed.slot() == &name("said"))
            .and_then(SlotObservation::candidate)
            .expect("an empty stream is a value");
        assert_eq!(
            engine.store.load(&candidate.value()).unwrap(),
            expected,
            "for {kind}"
        );
    }
}

/// A stream a `collection` slot claims that is not one JSON array is the
/// one and only slot failure a stream can produce.
#[test]
fn a_malformed_collection_stream_is_the_one_slot_failure_a_stream_produces() {
    let engine = engine();
    let plan = shell(
        "printf 'not an array'",
        "slots.said = { stream = \"stdout\", kind = \"collection\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ContractFailed);
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::SlotAdapterFailed
    );
}

/// The envelope records the *process-visible* contract and nothing else:
/// whether a slot claimed each stream and under what ceiling, never which
/// retention policy governed an unclaimed one.
#[test]
fn the_envelope_records_which_streams_were_claimed_and_under_what_ceiling() {
    let claimed = shell(
        "true",
        "slots.said = { stream = \"stdout\", limit = \"4KiB\", kind = \"file\" }\n",
    );
    let envelope = EnvelopeSummary::of_view(
        &ExecutionView::new(PathBuf::from("/nowhere"), Vec::new(), Vec::new()),
        NetworkAuthority::Denied,
        claimed.effective_ceilings(SandboxKind::LinuxNamespaces),
    );
    assert_eq!(
        envelope.stdout(),
        crate::exec_records::StreamEnvelope::Captured
    );
    assert_eq!(
        envelope.ceilings().stdout_bytes(),
        Some(4_096),
        "the claimed stream's effective ceiling is stated once, in the ceilings"
    );
    assert_eq!(envelope.ceilings().stderr_bytes(), None);

    let unbounded = shell(
        "true",
        "slots.said = { stream = \"stderr\", kind = \"file\" }\n",
    );
    assert_eq!(
        unbounded
            .effective_ceilings(SandboxKind::LinuxNamespaces)
            .stderr_bytes(),
        Some(crate::resource_ceilings::DEFAULT_CAPTURE_LIMIT),
        "an omitted ceiling records the executor's stated default, so no later \
             binary's constants are needed to explain it"
    );

    // The retention policy is deliberately invisible here: `retain` and
    // `discard` are the same process-visible contract.
    let retained = shell("true", "diagnostic_capture = \"retain\"\n");
    let discarded = shell("true", "diagnostic_capture = \"discard\"\n");
    assert_eq!(
        retained.effective_ceilings(SandboxKind::LinuxNamespaces),
        discarded.effective_ceilings(SandboxKind::LinuxNamespaces)
    );
}

/// A ceiling this engine cannot enforce is not a ceiling: the transport is
/// established before the launch, and failing to establish it refuses the
/// attempt rather than weakening the claim the envelope already records.
#[test]
fn a_capture_transport_that_cannot_be_established_refuses_before_the_payload() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    // There is no such directory, so no FIFO can be created in it.
    .placing_ephemeral_captures_in(engine.root.join("no-such-directory"));

    let plan = shell("printf ran", "");
    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("a known outcome")
        .expect_attempted();

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::CaptureUnenforceable,
        "not `spawn_failed`, which would assert a spawn was attempted"
    );
    assert!(
        !launched(&timeline),
        "and no payload ran, which is what the code asserts"
    );
}

/// The declared value reaches the payload's standard input exactly, and it
/// reaches it as a *descriptor*: the payload is handed no path, so the
/// ephemeral file the engine materialized is not something it can name.
#[test]
fn a_declared_value_reaches_the_payloads_standard_input_exactly() {
    let engine = engine();
    let value = engine
        .store
        .preserve(
            giwri_domain::DigestDomain::FileContent,
            b"the declared value",
        )
        .expect("the value is preserved");
    let plan = shell(
        "cat",
        "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
    )
    .reading(value.digest());
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::Resolved);
    assert_eq!(
        kept(&engine, attempt.result().stdio().stdout().head()).as_deref(),
        Some(b"the declared value".as_slice()),
        "what the payload read is exactly what was declared"
    );
}

/// A payload that declares no standard input reads an empty one, not the
/// engine's own.
#[test]
fn a_payload_declaring_no_standard_input_reads_an_empty_one() {
    let engine = engine();
    let plan = shell(
        "wc -c",
        "slots.said = { stream = \"stdout\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::Resolved);
    let said = kept(&engine, attempt.result().stdio().stdout().head())
        .expect("the claimed stream is a value");
    assert_eq!(String::from_utf8(said).unwrap().trim(), "0");
}

/// A declared value the store cannot produce refuses before the launch,
/// beside a FIFO that cannot be created and for the same reason: the
/// payload would otherwise run with an empty standard input under a record
/// saying it read a declared value.
#[test]
fn a_standard_input_value_the_store_cannot_produce_refuses_before_the_payload() {
    let engine = engine();
    let timeline: Timeline = Arc::default();
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::running(&timeline);
    let executor = Executor::new(
        &engine.store,
        &registry,
        &sandbox,
        &engine.cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    );

    // A content identity nothing was ever preserved under.
    let absent = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::FileContent,
        b"never preserved",
    );
    let plan = shell("cat", "").reading(absent);
    let attempt = executor
        .execute(&plan, any_effective_runtime())
        .expect("a known outcome")
        .expect_attempted();

    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::CaptureUnenforceable
    );
    assert!(!launched(&timeline));
}

/// A Waking whose outcome the engine could not observe records a
/// diagnostic fragment: the bytes its readers already had, under an
/// identity of their own that references the Waking.
///
/// The ambiguity is unchanged by it. No terminal fact appears, the failure
/// is still `Unobserved`, and nothing about replay is decided differently —
/// the fragment is annotation, and this measures that it is written *and*
/// that it changes nothing.
#[test]
fn a_waking_that_loses_observation_records_what_its_streams_had_said() {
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

    // The same unreadable-slot fault the specimen above drives, with a
    // payload that said something first.
    let plan = shell(
        "printf 'what it managed to say' >&2 ; \
             printf x > dist/report.txt && chmod 000 dist/report.txt",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );
    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the declared slot could not be read back");

    let waking = failure
        .ambiguous_waking()
        .expect("the payload really ran under an authoritative Waking");
    assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));

    let fragment = registry
        .enumerate(Some(RecordKind::StdioFragment))
        .expect("the registry answers");
    assert_eq!(fragment.len(), 1, "exactly one fragment, for this Waking");
    let decoded = StdioFragment::decode(
        &engine
            .store
            .load(&fragment[0].digest())
            .expect("the body is preserved"),
    )
    .expect("a fragment this build wrote reads back");

    assert_eq!(decoded.waking(), waking);
    assert_ne!(
        decoded.id().to_string(),
        waking.to_string(),
        "a fragment never carries the Waking's own identity"
    );
    assert_eq!(
        kept(&engine, decoded.stdio().stderr().head()).as_deref(),
        Some(b"what it managed to say".as_slice())
    );
    assert!(
        !decoded.stdio().stderr().complete(),
        "the engine stopped watching, so it saw no stream reach its end"
    );

    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .expect("the registry answers")
            .is_empty(),
        "and the ambiguity is untouched: no terminal fact was invented"
    );
}

/// A Waking that never launched leaves no fragment. There is nothing to
/// say, and a record of silence would be a record of a payload that never
/// existed.
#[test]
fn an_attempt_that_never_launched_records_no_fragment() {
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
    )
    .placing_ephemeral_captures_in(engine.root.join("no-such-directory"));

    let attempt = executor
        .execute(&shell("printf ran", ""), any_effective_runtime())
        .expect("a known outcome")
        .expect_attempted();
    assert_eq!(
        attempt.result().classification().detail().unwrap().code(),
        DetailCode::CaptureUnenforceable
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::StdioFragment))
            .expect("the registry answers")
            .is_empty()
    );
}

/// A capture larger than the resident budget spills, and the terminal
/// boundary reads it back from there — a diagnostic fragment wide enough to
/// have dropped something keeps a head *and* a tail, separately addressed.
#[test]
fn a_large_capture_spills_and_a_wide_fragment_keeps_both_ends() {
    let engine = engine();
    let says = giwri_sandbox::CAPTURE_BUDGET_BYTES + 4_096;
    let plan = shell(
        &format!(
            "head -c {says} /dev/zero | tr '\\\\0' p ; \
                 head -c {says} /dev/zero | tr '\\\\0' d >&2 ; printf END >&2 ; exit 3"
        ),
        "slots.said = { stream = \"stdout\", limit = \"1GiB\", kind = \"file\" }\n",
    );
    let attempt = attempted(&engine, &plan);

    assert_eq!(attempt.disposition(), Disposition::ExecutionFailed);
    let said = attempt.result().stdio().stdout();
    assert_eq!(
        kept(&engine, said.head()).map(|bytes| bytes.len()),
        Some(says),
        "a spilled semantic capture is read back whole from its spill"
    );

    let complained = attempt.result().stdio().stderr();
    assert!(complained.truncated(), "the window could not hold it all");
    assert_eq!(
        kept(&engine, complained.head()).map(|bytes| bytes.len()),
        Some(giwri_sandbox::DIAGNOSTIC_HEAD_BYTES)
    );
    let tail = kept(&engine, complained.tail()).expect("something was dropped, so there is a tail");
    assert_eq!(tail.len(), giwri_sandbox::DIAGNOSTIC_TAIL_BYTES);
    assert!(
        tail.ends_with(b"END"),
        "the tail is the end, which is where a failure explains itself"
    );
    assert_ne!(
        complained.head(),
        complained.tail(),
        "the two ends are separate values, so the discontinuity is structural"
    );
}

/// The engine's own observation failures render and chain, including the
/// one a stream reader raises.
#[test]
fn an_unobservable_stream_renders_as_the_engine_side_fault_it_is() {
    let failure = ObservationFailure::Streams(io::Error::other("the reader came apart"));
    assert!(
        failure
            .to_string()
            .contains("a payload stream could not be observed"),
        "{failure}"
    );
    assert!(std::error::Error::source(&failure).is_some());
    assert!(format!("{failure:?}").contains("Streams"));
}

/// A Waking that lost observation and had nothing drained records nothing.
/// A record of silence would be a record of a payload that never existed.
#[test]
fn a_lost_attempt_with_nothing_drained_writes_no_fragment() {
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
    let plan = shell("true", "");
    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        plan.mint_waking(),
        &plan,
        crate::activation::ReuseOutcome::Miss,
        None,
        &ObtainedRuntimeReference::new(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            &composed(&plan),
        ),
        EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            plan.effective_ceilings(SandboxKind::Unsandboxed),
        ),
        SandboxKind::Unsandboxed,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::observe(ClockQuality::Synchronized),
    );

    drop(executor);
    diagnose(&engine.store, &registry, &waking, &[]);
    diagnose(
        &engine.store,
        &registry,
        &waking,
        &[(StreamName::Stdout, ObservedStream::undrained())],
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::StdioFragment))
            .expect("the registry answers")
            .is_empty(),
        "nothing was drained, so there is nothing to say"
    );
}

/// A capture the engine cannot keep is the engine failing to observe, not
/// the payload failing: no terminal fact is invented, and the diagnostic
/// write that would have explained it is attempted and its own failure
/// swallowed rather than escalated.
#[test]
fn a_capture_the_store_will_not_keep_leaves_the_attempt_unobserved() {
    let engine = engine();
    let armed = Arc::new(AtomicBool::new(false));
    let timeline: Timeline = Arc::default();
    // Refusing everything preserved *after* the launch: the Waking that
    // authorized the attempt is durable, and the terminal boundary's own
    // writes are not.
    let store = ContentStore::observed_by(
        AssumedDurable::new(MemoryObjectStore::new()),
        DurabilityObservation::by(Watching::refusing_after(&timeline, &armed)),
    );
    let cache = MaterializationCache::with_mechanism(&engine.root, CopyMechanism::Copying);
    let registry = MemoryRecordRegistry::new();
    let sandbox = Watched::arming(&timeline, &armed);
    let executor = Executor::new(
        &store,
        &registry,
        &sandbox,
        &cache,
        engine.workspace(),
        ExecutorInstanceId::generate(),
    )
    .retaining(EvidenceRetention::Always);

    let plan = shell("printf 'why it failed' >&2 ; exit 3", "");
    let failure = executor
        .execute(&plan, any_effective_runtime())
        .expect_err("the engine could not keep what it observed");

    assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
    assert!(failure.may_have_executed());
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .expect("the registry answers")
            .is_empty(),
        "no terminal fact is invented for an attempt the engine could not observe"
    );
    assert!(
        registry
            .enumerate(Some(RecordKind::StdioFragment))
            .expect("the registry answers")
            .is_empty(),
        "and the fragment that would have explained it could not be kept either, \
             which is logged rather than escalated: the ambiguity is unchanged"
    );
}

/// A spilled capture the engine cannot read back is an engine-side fault
/// located at the spill, rather than a value quietly reported as empty.
#[test]
fn a_spill_that_cannot_be_read_back_is_the_engine_failing_to_observe() {
    let scratch = tempfile::tempdir().expect("a scratch directory");
    let absent = scratch.path().join("no-such-spill");

    assert_eq!(
        resident(&CapturedBytes::Resident(b"held".to_vec())).unwrap(),
        b"held",
        "a resident capture is already in hand"
    );

    let refused =
        resident(&CapturedBytes::Spilled(absent.clone())).expect_err("there is no spill to read");
    assert!(
        matches!(&refused, SlotObservationError::Unreadable { path, .. } if path == &absent),
        "{refused}"
    );
}
