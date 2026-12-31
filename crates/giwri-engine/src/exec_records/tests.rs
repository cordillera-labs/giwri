use super::*;
use crate::activation::ReuseOutcome;
use crate::materialization_cache::{CopyMechanism, MaterializationCache};
use crate::runtime_fixture::any_obtained_runtime;
use crate::slot_observation::SlotFailure;
use crate::terminal::{DispositionDetail, RecordedAttempt, TerminalClassification};
use crate::view_assembly::{BoundScope, MaterializationSource, ViewSpec, assemble};
use giwri_domain::{ClockQuality, ExecutionContinuationId, TreeEntry, TreeRecord};
use giwri_grammar::{ConsumerRitualDocument, ConsumerSummon, NameService, RuntimeDefinition};
use giwri_ritual::ValidatedConsumerRitual;
use giwri_sandbox::TerminalOutcome;
use giwri_store::AssumedDurable;
use giwri_store::{
    Continue, DurabilityObservation, DurabilityObserver, MemoryObjectStore, MemoryRecordRegistry,
    RegistryFailPoint,
};
use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};
use std::time::Duration;

type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

fn store() -> Store {
    ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
}

fn name(value: &str) -> Name {
    Name::new(value).expect("a canonical name")
}

fn without_record_member(bytes: &[u8], name: &str) -> Vec<u8> {
    let parsed = CanonicalJson::parse(bytes).expect("record body parses");
    let mut members = parsed.members().expect("record body is an object").to_vec();
    members.retain(|(member, _)| member != name);
    CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
}

fn with_record_member(bytes: &[u8], name: &str, value: CanonicalJson) -> Vec<u8> {
    let parsed = CanonicalJson::parse(bytes).expect("record body parses");
    let mut members = parsed.members().expect("record body is an object").to_vec();
    members.retain(|(member, _)| member != name);
    members.push((name.to_owned(), value));
    CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
}

/// One `WakingResult` body stating `candidate` and `cleanup`, and the
/// ordinary exact members beside them.
///
/// The two members below are the only ones whose recorded vocabulary a
/// body can get wrong, so this is what the reader that refuses rather than
/// guesses is exercised against.
fn evidence_body(candidate: CanonicalJson, cleanup: CanonicalJson) -> Vec<u8> {
    body(vec![
        member("candidate", candidate),
        member("cleanup", cleanup),
        member(
            "disposition",
            CanonicalJson::string(Disposition::Resolved.key()),
        ),
        member("disposition_detail", CanonicalJson::null()),
        member("elapsed_ms", CanonicalJson::integer(7)),
        member("outcome", exited_value(0)),
        member("retention", CanonicalJson::string("always")),
        member(
            "observed_at",
            timestamp_value(ObservationTimestamp::new(
                1_724_700_009_000,
                ClockQuality::Synchronized,
            )),
        ),
        member(
            "id",
            CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
        ),
        member(
            "secret_delivery",
            SecretDeliveryProvenance::default().to_canonical_value(),
        ),
        member("stdio", StdioFacts::undrained().to_canonical_value()),
        member(
            "waking",
            CanonicalJson::string(WakingId::generate().to_string()),
        ),
    ])
}

/// A recorded detail code reads back through the evidence half too, with
/// its registered terminal-evidence member claimed alongside the code.
#[test]
fn evidence_reads_a_recorded_detail_code_back() {
    let detail = CanonicalJson::object_of_distinct_members(vec![
        member("code", CanonicalJson::string("timeout")),
        member("terminal_evidence", CanonicalJson::null()),
    ]);
    let stated = body(vec![
        member(
            "candidate",
            CanonicalJson::object_of_distinct_members(Vec::new()),
        ),
        member("cleanup", cleanup_value("removed")),
        member(
            "disposition",
            CanonicalJson::string(Disposition::Resolved.key()),
        ),
        member("disposition_detail", detail),
        member("elapsed_ms", CanonicalJson::integer(7)),
        member("outcome", exited_value(0)),
        member("retention", CanonicalJson::string("always")),
        member(
            "observed_at",
            timestamp_value(ObservationTimestamp::new(
                1_724_700_009_000,
                ClockQuality::Synchronized,
            )),
        ),
        member(
            "id",
            CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
        ),
        member(
            "secret_delivery",
            SecretDeliveryProvenance::default().to_canonical_value(),
        ),
        member("stdio", StdioFacts::undrained().to_canonical_value()),
        member(
            "waking",
            CanonicalJson::string(WakingId::generate().to_string()),
        ),
    ]);
    let evidence = WakingResultEvidence::decode(&stated).expect("the detail reads back");
    assert_eq!(evidence.detail(), Some(DetailCode::Timeout));
}

/// A detail code this build does not register is refused naming the
/// member, through the same reader every recorded code arrives by.
#[test]
fn an_unregistered_detail_code_is_refused_by_name() {
    let detail = CanonicalJson::object_of_distinct_members(vec![
        member("code", CanonicalJson::string("necromancy")),
        member("terminal_evidence", CanonicalJson::null()),
    ]);
    let stated = body(vec![
        member(
            "candidate",
            CanonicalJson::object_of_distinct_members(Vec::new()),
        ),
        member("cleanup", cleanup_value("removed")),
        member(
            "disposition",
            CanonicalJson::string(Disposition::Resolved.key()),
        ),
        member("disposition_detail", detail),
        member("elapsed_ms", CanonicalJson::integer(7)),
        member("outcome", exited_value(0)),
        member("retention", CanonicalJson::string("always")),
        member(
            "id",
            CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
        ),
        member(
            "secret_delivery",
            SecretDeliveryProvenance::default().to_canonical_value(),
        ),
        member("stdio", StdioFacts::undrained().to_canonical_value()),
        member(
            "waking",
            CanonicalJson::string(WakingId::generate().to_string()),
        ),
    ]);
    let refused =
        WakingResultEvidence::decode(&stated).expect_err("an unregistered code is refused");
    assert!(
        matches!(&refused, RecordDecodeError::UnreadableValue { member, .. } if member == "code"),
        "{refused:?}"
    );
}

/// The `outcome` member of an attempt that exited with `code`.
fn exited_value(code: i32) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("detail", CanonicalJson::integer(code)),
        member("kind", CanonicalJson::string("exited")),
    ])
}

/// A cleanup member stating an outcome and no detail beside it.
fn cleanup_value(outcome: &str) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![member(
        "outcome",
        CanonicalJson::string(outcome),
    )])
}

/// Cleanup is the one terminal member a body states losslessly, so every
/// outcome reads back as what was written — and an outcome this build does
/// not record is refused rather than interpreted.
#[test]
fn recorded_cleanup_reads_back_every_outcome_and_refuses_an_unrecorded_one() {
    let empty = CanonicalJson::object_of_distinct_members(Vec::new());
    for expected in [
        CleanupOutcome::Removed,
        CleanupOutcome::Retained,
        CleanupOutcome::Failed("the view was busy".to_owned()),
    ] {
        let written = expected.to_canonical_value();
        let evidence =
            WakingResultEvidence::decode(&evidence_body(empty.clone(), written)).unwrap();
        assert_eq!(evidence.cleanup(), &expected);
        assert_eq!(evidence.elapsed_ms(), 7);
        assert_eq!(evidence.exit_code(), Some(0));
        assert!(!evidence.retains_diagnostics(), "it resolved");
        assert_eq!(evidence.disposition(), Disposition::Resolved);
        assert_eq!(evidence.detail(), None);
        assert_eq!(evidence.candidates(), []);
    }

    let satisfied = CanonicalJson::object_of_distinct_members(vec![member(
        "report",
        CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string("file")),
            member(
                "value",
                CanonicalJson::string(
                    store()
                        .preserve(DigestDomain::FileContent, b"hi")
                        .expect("a preserved payload")
                        .digest()
                        .to_string(),
                ),
            ),
        ]),
    )]);
    let evidence =
        WakingResultEvidence::decode(&evidence_body(satisfied, cleanup_value("removed")))
            .expect("a satisfied slot reads back whole");
    assert_eq!(evidence.candidates().len(), 1);
    assert_eq!(evidence.clone(), evidence);
    assert_eq!(evidence.candidates()[0].clone(), evidence.candidates()[0]);
    assert!(format!("{evidence:?}").contains("Satisfied"));

    let unrecorded = evidence_body(empty.clone(), cleanup_value("abandoned"));
    assert_eq!(
        WakingResultEvidence::decode(&unrecorded).unwrap_err(),
        RecordDecodeError::UnreadableValue {
            member: "outcome".to_owned(),
            value: "abandoned".to_owned(),
        }
    );

    // A refusal states its own detail, so a body that claims one without
    // stating it is incomplete rather than generously interpreted.
    let detached = evidence_body(empty, cleanup_value("failed"));
    assert_eq!(
        WakingResultEvidence::decode(&detached).unwrap_err(),
        RecordDecodeError::MissingMember("detail".to_owned())
    );
}

/// The `secret_delivery` member is read through the same trusted reader
/// as every other member, and refuses just as truthfully when its own
/// recorded shape does not decode.
#[test]
fn a_malformed_secret_delivery_member_is_refused() {
    let empty = CanonicalJson::object_of_distinct_members(Vec::new());
    let malformed = body(vec![
        member("candidate", empty),
        member("cleanup", cleanup_value("removed")),
        member(
            "disposition",
            CanonicalJson::string(Disposition::Resolved.key()),
        ),
        member("disposition_detail", CanonicalJson::null()),
        member("elapsed_ms", CanonicalJson::integer(7)),
        member("outcome", exited_value(0)),
        member("retention", CanonicalJson::string("always")),
        member(
            "observed_at",
            timestamp_value(ObservationTimestamp::new(
                1_724_700_009_000,
                ClockQuality::Synchronized,
            )),
        ),
        member(
            "id",
            CanonicalJson::string(RecordId::generate(RecordKind::WakingResult).to_string()),
        ),
        member(
            "secret_delivery",
            CanonicalJson::object_of_distinct_members(vec![
                member("secret", CanonicalJson::array(Vec::new())),
                member(
                    "cleanup",
                    CanonicalJson::object_of_distinct_members(vec![member(
                        "outcome",
                        CanonicalJson::string("not-a-real-outcome"),
                    )]),
                ),
            ]),
        ),
        member("stdio", StdioFacts::undrained().to_canonical_value()),
        member(
            "waking",
            CanonicalJson::string(WakingId::generate().to_string()),
        ),
    ]);
    assert_eq!(
        WakingResultEvidence::decode(&malformed).unwrap_err(),
        RecordDecodeError::UnreadableValue {
            member: "outcome".to_owned(),
            value: "not-a-real-outcome".to_owned(),
        }
    );
}

/// The recorded `candidate` object is keyed by declared slot name, so both
/// its keys and its unsatisfied vocabulary are refused when they name
/// nothing this build admits.
#[test]
fn a_recorded_candidate_that_names_nothing_this_build_admits_is_refused() {
    let cleanup = cleanup_value("removed");
    let unnamed = CanonicalJson::object_of_distinct_members(vec![member(
        "",
        CanonicalJson::object_of_distinct_members(vec![member(
            "unsatisfied",
            CanonicalJson::string("missing"),
        )]),
    )]);
    assert_eq!(
        WakingResultEvidence::decode(&evidence_body(unnamed, cleanup.clone())).unwrap_err(),
        RecordDecodeError::UnreadableValue {
            member: "candidate".to_owned(),
            value: String::new(),
        }
    );

    let unknown_failure = CanonicalJson::object_of_distinct_members(vec![member(
        "report",
        CanonicalJson::object_of_distinct_members(vec![member(
            "unsatisfied",
            CanonicalJson::string("bored"),
        )]),
    )]);
    assert_eq!(
        WakingResultEvidence::decode(&evidence_body(unknown_failure, cleanup)).unwrap_err(),
        RecordDecodeError::UnreadableValue {
            member: "unsatisfied".to_owned(),
            value: "bored".to_owned(),
        }
    );
}

fn view_path(value: &str) -> ViewPath {
    ViewPath::new(value).expect("an absolute view path")
}

fn digest(bytes: &[u8]) -> ContentDigest {
    ContentDigest::compute(DigestDomain::FileContent, bytes)
}

fn encoded(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("canonical bytes are UTF-8")
}

fn fixture(body: &str) -> ValidatedConsumerRitual {
    let document = format!(
        "giwri_schema = \"{giwri_schema_version}\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n{body}",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    );
    let ritual = ConsumerRitualDocument::parse(&document)
        .expect("the document parses")
        .into_plain()
        .unwrap();
    ValidatedConsumerRitual::validate(ritual).expect("the fixture is a valid graph")
}

/// The Summon this fixture declares.
fn summon(body: &str) -> ConsumerSummon {
    fixture(body).ritual().summons[&name("build")].clone()
}

/// The Runtime that Summon selects, resolved by the same graph rule
/// execution uses rather than by a second copy of it.
fn runtime_of(body: &str) -> RuntimeDefinition {
    fixture(body)
        .runtime(&name("build"))
        .expect("every declared Summon resolves to one Runtime")
        .clone()
}

/// One authored Summon body, read twice: once for the Summon and once
/// for the Runtime the same fixture resolves it to.
const CEILING: &str = "timeout = \"15m\"\n";

fn planned() -> ActivationPlan {
    ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon(CEILING),
        &runtime_of(CEILING),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
    )
}

fn envelope() -> EnvelopeSummary {
    EnvelopeSummary::new(
        vec![EnvelopeScope::new(view_path("/dist"), BindingKind::Create)],
        NetworkAuthority::Denied,
        EffectiveResourceCeilings::sandboxed(Duration::from_secs(900)),
    )
}

fn waking_of(plan: &ActivationPlan, id: WakingId) -> Waking {
    Waking::new(
        plan.mint_record(RecordKind::Waking),
        id,
        plan,
        ReuseOutcome::Miss,
        None,
        &any_obtained_runtime(),
        envelope(),
        SandboxKind::Unsandboxed,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    )
}

fn candidate(slot: &str, bytes: &[u8]) -> SlotObservation {
    SlotObservation::satisfied(SlotCandidate::new(
        name(slot),
        giwri_grammar::SlotKind::File,
        digest(bytes),
    ))
}

fn result_of(
    plan: &ActivationPlan,
    waking: WakingId,
    classification: TerminalClassification,
    candidates: Vec<SlotObservation>,
) -> WakingResult {
    WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        waking,
        plan.activation(),
        classification,
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        candidates,
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(9_000),
    )
}

#[test]
fn waking_result_reclamation_references_satisfied_candidates_and_harvested_content() {
    let plan = planned();
    let candidate_digest = digest(b"candidate");
    let harvested_digest = digest(b"harvested");
    let result = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
        vec![candidate("report", b"candidate")],
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        vec![HarvestedValue {
            scope: view_path("/dist"),
            path: view_path("/dist/result.txt"),
            change: HarvestedChange::Added {
                kind: TreeEntryKind::File,
                value: Some(harvested_digest),
            },
        }],
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );

    let (id, references) = WakingResult::content_references_from_body(&result.to_canonical_bytes())
        .expect("reclamation validates the whole body before collecting references");
    assert_eq!(id, result.id());
    assert!(references.contains(&candidate_digest));
    assert!(references.contains(&harvested_digest));
}

/// An observer that stops the first registry transaction it sees at one
/// named boundary, which is how a crash there is reproduced without one.
#[derive(Debug)]
struct StopOnce {
    point: RegistryFailPoint,
    skip: AtomicUsize,
    armed: AtomicBool,
}

impl StopOnce {
    fn at(point: RegistryFailPoint) -> Arc<Self> {
        Self::at_after(point, 0)
    }

    /// Lets `skip` matching boundaries through before aborting the next
    /// one, so a test can record its authorizing Waking through the same
    /// observed registry and still interrupt a later transaction.
    fn at_after(point: RegistryFailPoint, skip: usize) -> Arc<Self> {
        Arc::new(Self {
            point,
            skip: AtomicUsize::new(skip),
            armed: AtomicBool::new(true),
        })
    }
}

impl DurabilityObserver for StopOnce {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        if point != self.point {
            return Continue::Proceed;
        }
        if self.skip.load(AtomicOrdering::SeqCst) > 0 {
            self.skip.fetch_sub(1, AtomicOrdering::SeqCst);
            return Continue::Proceed;
        }
        if self.armed.swap(false, AtomicOrdering::SeqCst) {
            return Continue::Abort;
        }
        Continue::Proceed
    }
}

/// Everything a Waking is required to carry appears, and the first attempt
/// at an Activation names no previous one rather than naming one as null.
#[test]
fn a_waking_body_carries_the_facts_that_identify_the_physical_attempt() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);

    let rendered = encoded(waking.to_canonical_bytes());
    for expected in [
        format!(r#""activation":"{}""#, plan.activation()),
        r#""ambiguous_retry":"safe""#.to_owned(),
        r#""attempt_ordinal":0"#.to_owned(),
        r#""authorized_at":{"clock":"synchronized","utc_ms":1724700000000}"#.to_owned(),
        format!(r#""continuation":"{}""#, plan.continuation()),
        concat!(
            r#""envelope":{"ceilings":{"core_file_bytes":0,"core_file_status":"enforced","#,
            r#""scratch_bytes":1073741824,"scratch_entries":65536,"scratch_poll_ms":500,"#,
            r#""scratch_status":"monitored","#,
            r#""shared_memory_bytes":67108864,"shared_memory_entries":4096,"#,
            r#""shared_memory_status":"enforced","wall_clock_ms":900000},"network":"denied","#,
            r#""scope":[{"kind":"create","path":"/dist"}],"#,
            r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"uncaptured"}}"#
        )
        .to_owned(),
        format!(r#""executor":"{}""#, waking.executor()),
        format!(r#""effective_gid":{}"#, waking.effective_gid()),
        format!(r#""effective_uid":{}"#, waking.effective_uid()),
        format!(r#""resolved_input_set":"{}""#, plan.resolved_inputs()),
        r#""reuse":"miss""#.to_owned(),
        r#""reuse_policy":"never""#.to_owned(),
        r#""sandbox":"unsandboxed""#.to_owned(),
        r#""summon":"build""#.to_owned(),
        format!(r#""waking":"{waking_id}""#),
        r#""schema":5"#.to_owned(),
    ] {
        assert!(
            rendered.contains(&expected),
            "missing {expected} in {rendered}"
        );
    }
    assert!(
        !rendered.contains("previous_waking"),
        "a first attempt follows nothing, and an explicit null would claim otherwise"
    );
    assert!(
        !rendered.contains("reuse_key"),
        "a weak realization identity yields no key, and an explicit null would claim one \
             whose value went unrecorded"
    );

    let earlier = WakingId::generate();
    let retried = waking_of(
        &plan.clone().at(AttemptCoordinates::after(1, earlier)),
        waking_id,
    );
    let retried_bytes = encoded(retried.to_canonical_bytes());
    assert!(retried_bytes.contains(&format!(r#""previous_waking":"{earlier}""#)));
    assert!(retried_bytes.contains(r#""attempt_ordinal":1"#));

    assert_eq!(waking.waking(), waking_id);
    assert_eq!(waking.activation(), plan.activation());
    assert_eq!(waking.continuation(), plan.continuation());
    assert_eq!(
        waking.ambiguous_retry(),
        giwri_grammar::AmbiguousRetry::Safe
    );
    assert_eq!(waking.sandbox(), SandboxKind::Unsandboxed);
    assert_eq!(waking.coordinates(), AttemptCoordinates::first());
    assert_eq!(
        waking.envelope().ceilings().wall_clock(),
        Duration::from_secs(900)
    );
    assert_eq!(waking.id().kind(), RecordKind::Waking);
    assert_eq!(waking.clone(), waking);
    assert!(format!("{waking:?}").contains("Waking"));
}

/// The launch authority is read back exactly as it was written, which is
/// what lets recovery obey the effective policy *this attempt* was
/// authorized under instead of recomputing one from a definition that may
/// have moved on.
#[test]
fn a_recorded_waking_reads_back_as_the_attempt_it_authorized() {
    let plan = planned();
    let first = waking_of(&plan, WakingId::generate());
    let earlier = WakingId::generate();
    let retried = waking_of(
        &plan.clone().at(AttemptCoordinates::after(2, earlier)),
        WakingId::generate(),
    );

    for waking in [&first, &retried] {
        let bytes = waking.to_canonical_bytes();
        let decoded = Waking::decode(&bytes).expect("a Waking reads back");
        assert_eq!(&decoded, waking, "every member survives the round trip");
        assert_eq!(
            decoded.to_canonical_bytes(),
            bytes,
            "and re-encoding is byte-identical, so identity is preserved"
        );
    }
    assert_eq!(
        Waking::decode(&retried.to_canonical_bytes())
            .expect("reads back")
            .coordinates(),
        AttemptCoordinates::after(2, earlier),
        "the retry coordinate that names the attempt this one follows survives"
    );
}

/// A kernel-sandboxed Waking's envelope records where its name-service files
/// came from, and the body reads back as itself; an envelope that states no
/// source — an unsandboxed Waking's, or one recorded before the generated
/// `/etc` existed — has no member and still reads.
#[test]
fn an_envelope_records_its_name_service_source_only_when_giwri_built_etc() {
    let plan = planned();
    for source in [NameService::Generated, NameService::Realization] {
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            WakingId::generate(),
            &plan,
            ReuseOutcome::Miss,
            None,
            &any_obtained_runtime(),
            envelope().resolving_names_through(source),
            SandboxKind::LinuxNamespaces,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        );
        assert_eq!(waking.envelope().name_service(), Some(source));
        let bytes = waking.to_canonical_bytes();
        assert!(
            encoded(bytes.clone()).contains(&format!("\"name_service\":\"{source}\"")),
            "{}",
            encoded(bytes.clone())
        );
        let decoded = Waking::decode(&bytes).expect("reads back");
        assert_eq!(decoded, waking);
        assert_eq!(decoded.to_canonical_bytes(), bytes);

        let corrupted = encoded(bytes).replace(
            &format!("\"name_service\":\"{source}\""),
            "\"name_service\":\"host\"",
        );
        assert!(
            Waking::decode(corrupted.as_bytes()).is_err(),
            "the host is no source"
        );
    }

    let silent = waking_of(&plan, WakingId::generate());
    assert_eq!(silent.envelope().name_service(), None);
    assert!(!encoded(silent.to_canonical_bytes()).contains("name_service"));
}

/// A Waking whose view declared a cache records the declared contract —
/// name and path, sorted — and reads back as itself. A malformed cache
/// member is refused rather than read as some other contract.
#[test]
fn an_envelope_records_its_declared_caches_and_reads_them_back() {
    let plan = planned();
    let cache = |name: &str, path: &str| {
        crate::exec_records::EnvelopeCache::new(
            giwri_grammar::CacheName::new(name).unwrap(),
            giwri_grammar::ViewPath::new(path).unwrap(),
        )
    };
    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        WakingId::generate(),
        &plan,
        ReuseOutcome::Miss,
        None,
        &any_obtained_runtime(),
        envelope().with_caches(vec![cache("npm", "/b"), cache("cargo", "/a")]),
        SandboxKind::LinuxNamespaces,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );
    let bytes = waking.to_canonical_bytes();
    let rendered = encoded(bytes.clone());
    assert!(
        rendered.contains(r#""cache":[{"name":"cargo","path":"/a"},{"name":"npm","path":"/b"}]"#),
        "{rendered}"
    );
    let decoded = Waking::decode(&bytes).expect("reads back");
    assert_eq!(decoded, waking);
    assert_eq!(decoded.to_canonical_bytes(), bytes);

    for corrupted in [
        rendered.replace(r#""name":"cargo""#, r#""name":"a/b""#),
        rendered.replace(r#""path":"/a""#, r#""path":"relative""#),
    ] {
        assert!(Waking::decode(corrupted.as_bytes()).is_err(), "{corrupted}");
    }
    assert!(
        !encoded(waking_of(&plan, WakingId::generate()).to_canonical_bytes()).contains("\"cache\"")
    );
}

/// A reuse keyword this build does not record is refused naming the
/// member, through the same reader every recorded outcome arrives by.
#[test]
fn an_unrecorded_reuse_keyword_is_refused_by_name() {
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let honest = encoded(waking.to_canonical_bytes());
    let start = honest.find("\"reuse\":\"").expect("the member is spelled") + 9;
    let end = start + honest[start..].find('"').expect("the value closes");
    let corrupted = format!("{}unrecorded{}", &honest[..start], &honest[end..]);
    let refused = Waking::decode(corrupted.as_bytes()).expect_err("refused");
    assert!(
        matches!(&refused, RecordDecodeError::UnreadableValue { member, .. } if member == "reuse"),
        "{refused:?}"
    );
}

/// The `hit` spelling is a value this vocabulary admits and this family
/// never records: a substituted Activation runs no process, so a Waking
/// recording one would be an authorization for an attempt that was decided
/// not to happen. It is refused as its own kind rather than folded into
/// "does not name anything", because the value does name something.
#[test]
fn a_waking_that_claims_a_reuse_hit_is_refused_by_name() {
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let honest = encoded(waking.to_canonical_bytes());
    let claimed = honest.replace(r#""reuse":"miss""#, r#""reuse":"hit""#);
    assert_eq!(
        Waking::decode(claimed.as_bytes()).expect_err("a Waking is an attempt that happened"),
        RecordDecodeError::ValueNotRecordedHere {
            member: "reuse".to_owned(),
            value: "hit".to_owned(),
        }
    );
    assert!(
        RecordDecodeError::ValueNotRecordedHere {
            member: "reuse".to_owned(),
            value: "hit".to_owned(),
        }
        .to_string()
        .contains("never records"),
    );
    assert_eq!(
        Waking::decode(
            honest
                .replace(r#""reuse_policy":"never""#, r#""reuse_policy":"sometimes""#)
                .as_bytes()
        )
        .expect_err("that is not a declared policy"),
        RecordDecodeError::UnreadableValue {
            member: "reuse_policy".to_owned(),
            value: "sometimes".to_owned(),
        }
    );
}

/// The contract a strong realization derived, recorded where a later
/// Activation can read it back as a fact rather than recompute it.
#[test]
fn a_waking_records_the_contract_its_realization_identified() {
    let plan = planned();
    let key = crate::reuse_key::ReuseKey::of_recorded(
        &ContentDigest::compute(DigestDomain::ReuseKey, b"a contract").to_string(),
    )
    .expect("a contract digest is a key");
    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        WakingId::generate(),
        &plan,
        ReuseOutcome::Miss,
        Some(key),
        &any_obtained_runtime(),
        envelope(),
        SandboxKind::Unsandboxed,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );
    assert_eq!(waking.reuse_key(), Some(key));
    assert_eq!(waking.policy(), giwri_grammar::ReusePolicy::Never);
    let rendered = encoded(waking.to_canonical_bytes());
    assert!(rendered.contains(&format!(r#""reuse_key":"{key}""#)));
    assert_eq!(
        Waking::decode(&waking.to_canonical_bytes()).expect("it reads back"),
        waking
    );
    assert_eq!(
        Waking::decode(
            rendered
                .replace(&key.to_string(), "not a contract")
                .as_bytes()
        )
        .expect_err("that is not a key"),
        RecordDecodeError::UnreadableValue {
            member: "reuse_key".to_owned(),
            value: "not a contract".to_owned(),
        }
    );
}

/// A resolution says what its values are the values *of*, and the two
/// spellings are discriminable without a tag — which is what lets a body
/// written before substitution existed decode with no migration.
fn assert_resolution_timestamp_projection_and_legacy(resolution: &ActivationResolution) {
    let bytes = resolution.to_canonical_bytes();
    let facts = ActivationResolutionFacts::decode(&bytes).expect("a resolution projects");
    assert_eq!(facts.basis(), resolution.basis());
    assert_eq!(facts.id(), resolution.id());
    assert_eq!(facts.observed_at(), resolution.observed_at());
    assert_eq!(
        facts
            .observed_at()
            .expect("new resolution has a timestamp")
            .clock(),
        ClockQuality::Unknown
    );
    assert_eq!(facts.continuation(), None);
    assert_eq!(
        recorded_slot_values(&bytes).expect("the values project"),
        vec![(name("report"), digest(b"an answer"))],
    );

    let legacy = without_record_member(&bytes, "observed_at");
    let legacy_facts = ActivationResolutionFacts::decode(&legacy)
        .expect("legacy resolution projects without a synthetic time");
    assert_eq!(legacy_facts.observed_at(), None);
    assert!(
        ActivationResolution::content_references_from_body(&legacy).is_ok(),
        "typed root discovery still accepts the legacy body"
    );
}

#[test]
fn a_resolution_states_whether_it_was_attempted_or_substituted() {
    let plan = planned();
    let attempt = WakingId::generate();
    let attempted = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        attempt,
        &[candidate("report", b"an answer")],
    );
    assert_eq!(attempted.basis(), Basis::Waking(attempt));
    assert_eq!(attempted.basis().keyword(), "waking");
    assert_eq!(attempted.basis().waking(), Some(attempt));
    assert_eq!(attempted.basis().source(), None);
    assert_eq!(attempted.basis().to_string(), attempt.to_string());

    let substituted = ActivationResolution::of_substitution(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        attempted.id(),
        attempted.slots().to_vec(),
    );
    assert_eq!(substituted.basis(), Basis::Substitution(attempted.id()));
    assert_eq!(substituted.basis().keyword(), "substitution");
    assert_eq!(substituted.basis().waking(), None);
    assert_eq!(substituted.basis().source(), Some(attempted.id()));
    assert_eq!(
        substituted.referenced_values(),
        attempted.referenced_values(),
        "the values are the resolution, so they are copied rather than named"
    );
    assert_ne!(substituted.id(), attempted.id(), "a fresh current-run fact");
    assert!(format!("{:?}", substituted.basis()).contains("Substitution"));

    assert_resolution_timestamp_projection_and_legacy(&attempted);
    assert_resolution_timestamp_projection_and_legacy(&substituted);

    let continuation = ExecutionContinuationId::generate();
    let owned = attempted.clone().in_continuation(continuation);
    let owned_bytes = owned.to_canonical_bytes();
    let owned_facts = ActivationResolutionFacts::decode(&owned_bytes)
        .expect("the owner survives the recovery projection");
    assert_eq!(owned.continuation(), Some(continuation));
    assert_eq!(owned_facts.continuation(), Some(continuation));
    let foreign_owner = RecordId::generate(RecordKind::Activation).to_string();
    let malformed_owner = encoded(owned_bytes).replace(&continuation.to_string(), &foreign_owner);
    assert_eq!(
        ActivationResolutionFacts::decode(malformed_owner.as_bytes())
            .expect_err("a malformed typed owner is refused"),
        RecordDecodeError::UnreadableValue {
            member: "continuation".to_owned(),
            value: foreign_owner,
        }
    );

    // A substitution basis naming a record of any other family is a claim
    // this build cannot honour.
    let elsewhere = RecordId::generate(RecordKind::Waking);
    let misdirected = encoded(substituted.to_canonical_bytes())
        .replace(&attempted.id().to_string(), &elsewhere.to_string());
    assert_eq!(
        ActivationResolutionFacts::decode(misdirected.as_bytes())
            .expect_err("a Waking record is not a resolution"),
        RecordDecodeError::UnreadableValue {
            member: "basis".to_owned(),
            value: elsewhere.to_string(),
        }
    );

    let unnamed = encoded(attempted.to_canonical_bytes()).replace(
        &format!(r#""{}""#, digest(b"an answer")),
        r#""not a value""#,
    );
    assert!(matches!(
        recorded_slot_values(unnamed.as_bytes()).expect_err("that is not a value"),
        RecordDecodeError::UnreadableValue { .. }
    ));
    let unshaped = encoded(attempted.to_canonical_bytes())
        .replace(&format!(r#""{}""#, digest(b"an answer")), "7");
    assert!(matches!(
        recorded_slot_values(unshaped.as_bytes()).expect_err("a value is a string"),
        RecordDecodeError::UnexpectedShape { .. }
    ));
    let unnamable =
        encoded(attempted.to_canonical_bytes()).replace(r#""report""#, r#""Not A Name""#);
    assert!(matches!(
        recorded_slot_values(unnamable.as_bytes()).expect_err("that is not a slot"),
        RecordDecodeError::UnreadableValue { .. }
    ));
    assert!(recorded_slot_values(b"{").is_err());
}

#[test]
fn a_resolution_preserves_its_selected_gate_outcome_and_reads_legacy_absence() {
    let plan = planned();
    let resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        WakingId::generate(),
        &[candidate("report", b"an answer")],
    )
    .with_outcome(name("pass"));
    let bytes = resolution.to_canonical_bytes();
    assert!(encoded(bytes.clone()).contains(r#""schema":2"#));
    let facts = ActivationResolutionFacts::decode(&bytes)
        .expect("selected outcome is part of the resolution projection");
    assert_eq!(facts.outcome().map(Name::as_str), Some("pass"));
    assert_eq!(
        facts.outcome_selection(),
        None,
        "schema 2 lacks selector evidence"
    );
    assert!(encoded(bytes.clone()).contains(r#""outcome":"pass""#));
    assert_eq!(
        recorded_slot_values(&bytes).expect("reuse lookup reads schema 2"),
        vec![(name("report"), digest(b"an answer"))]
    );
    let malformed =
        encoded(bytes.clone()).replace(r#""outcome":"pass""#, r#""outcome":"bad name""#);
    assert!(
        ActivationResolutionFacts::decode(malformed.as_bytes()).is_err(),
        "an outcome outside the authored Name vocabulary is rejected"
    );
    assert!(recorded_slot_values(malformed.as_bytes()).is_err());
    let wrong_shape = encoded(bytes.clone()).replace(r#""outcome":"pass""#, r#""outcome":7"#);
    assert!(ActivationResolutionFacts::decode(wrong_shape.as_bytes()).is_err());
    assert!(recorded_slot_values(wrong_shape.as_bytes()).is_err());
    assert!(ActivationResolution::content_references_from_body(wrong_shape.as_bytes()).is_err());
    assert!(
        ActivationResolution::content_references_from_body(&bytes).is_ok(),
        "the CAS-reference walk accepts schema 2"
    );

    let legacy_resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        WakingId::generate(),
        &[candidate("report", b"legacy answer")],
    );
    let legacy = legacy_resolution.to_canonical_bytes();
    assert!(encoded(legacy.clone()).contains(r#""schema":1"#));
    assert_eq!(
        ActivationResolutionFacts::decode(&legacy)
            .expect("legacy resolutions have no selected outcome")
            .outcome(),
        None
    );
    assert!(ActivationResolution::content_references_from_body(&legacy).is_ok());

    let schema_one_with_outcome = encoded(bytes.clone()).replace(r#""schema":2"#, r#""schema":1"#);
    assert!(ActivationResolutionFacts::decode(schema_one_with_outcome.as_bytes()).is_err());
    assert!(recorded_slot_values(schema_one_with_outcome.as_bytes()).is_err());
    assert!(
        ActivationResolution::content_references_from_body(schema_one_with_outcome.as_bytes())
            .is_err()
    );

    let schema_two_without_outcome = without_record_member(&bytes, "outcome");
    assert!(ActivationResolutionFacts::decode(&schema_two_without_outcome).is_err());
    assert!(recorded_slot_values(&schema_two_without_outcome).is_err());

    let unsupported_schema = encoded(bytes.clone()).replace(r#""schema":2"#, r#""schema":3"#);
    assert!(ActivationResolutionFacts::decode(unsupported_schema.as_bytes()).is_err());
    assert!(
        ActivationResolution::content_references_from_body(unsupported_schema.as_bytes()).is_err()
    );
}

#[test]
fn schema_three_resolution_round_trips_typed_selection_evidence() {
    let plan = planned();
    let exit = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        WakingId::generate(),
        &[candidate("report", b"an answer")],
    )
    .with_exit_outcome(name("partial"), 7);
    let exit_bytes = exit.to_canonical_bytes();
    assert!(encoded(exit_bytes.clone()).contains(r#""schema":3"#));
    assert!(encoded(exit_bytes.clone()).contains(r#""exit_code":7"#));
    let facts =
        ActivationResolutionFacts::decode(&exit_bytes).expect("schema 3 exit evidence decodes");
    assert_eq!(facts.outcome().map(Name::as_str), Some("partial"));
    assert_eq!(
        facts.outcome_selection(),
        Some(OutcomeSelectionEvidence::Exit { exit_code: 7 })
    );
    assert_eq!(
        recorded_slot_values(&exit_bytes).expect("schema 3 slots remain readable"),
        vec![(name("report"), digest(b"an answer"))]
    );
    assert!(ActivationResolution::content_references_from_body(&exit_bytes).is_ok());

    let outcome_only = exit.clone().with_outcome(name("unproven"));
    assert!(encoded(outcome_only.to_canonical_bytes()).contains(r#""schema":2"#));
    assert_eq!(outcome_only.outcome_selection(), None);
    assert_eq!(
        ActivationResolutionFacts::decode(&outcome_only.to_canonical_bytes())
            .expect("the outcome-only compatibility form remains readable")
            .outcome_selection(),
        None,
        "with_outcome must clear selector evidence from an earlier builder"
    );

    let value = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        WakingId::generate(),
        &[candidate("report", b"a value answer")],
    )
    .with_value_outcome(name("value_pass"));
    let value_bytes = value.to_canonical_bytes();
    let value_facts =
        ActivationResolutionFacts::decode(&value_bytes).expect("schema 3 value evidence decodes");
    assert_eq!(
        value_facts.outcome_selection(),
        Some(OutcomeSelectionEvidence::Value)
    );

    let missing_evidence = without_record_member(&exit_bytes, "outcome_selection");
    assert!(ActivationResolutionFacts::decode(&missing_evidence).is_err());
    assert!(recorded_slot_values(&missing_evidence).is_err());
    let schema_two_with_evidence =
        encoded(exit_bytes.clone()).replace(r#""schema":3"#, r#""schema":2"#);
    assert!(ActivationResolutionFacts::decode(schema_two_with_evidence.as_bytes()).is_err());

    let missing_exit_code =
        encoded(exit_bytes.clone()).replace(r#""exit_code":7,"kind":"exit""#, r#""kind":"exit""#);
    assert!(
        ActivationResolutionFacts::decode(missing_exit_code.as_bytes()).is_err(),
        "an exit-selected outcome requires the physical exit code"
    );
    let too_wide =
        encoded(exit_bytes.clone()).replace(r#""exit_code":7"#, r#""exit_code":2147483648"#);
    assert!(ActivationResolutionFacts::decode(too_wide.as_bytes()).is_err());
    let value_with_exit_code =
        encoded(value_bytes).replace(r#""kind":"value""#, r#""kind":"value","exit_code":0"#);
    assert!(ActivationResolutionFacts::decode(value_with_exit_code.as_bytes()).is_err());
}

#[test]
fn record_terminal_accepts_a_resolved_nonzero_exit_gate_outcome() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let admissions = WakingAdmissions::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);
    record_waking(&store, &registry, &admissions, &waking, None)
        .expect("the attempt is authorized");

    let result = result_for_attempt(
        plan.mint_record(RecordKind::WakingResult),
        waking_id,
        plan.activation(),
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 7 }),
    );
    let resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        &[],
    )
    .with_exit_outcome(name("partial"), 7);
    let fate = ActivationFate::Resolved(resolution);

    record_terminal(&store, &registry, &admissions, &result, Some(&fate))
        .expect("a claimed nonzero exit can be a resolved terminal result");
    let admitted = registry
        .lookup(result.id())
        .expect("the result lookup answers")
        .expect("the terminal result is admitted");
    let bytes = store
        .load(&admitted.digest())
        .expect("the WakingResult body loads");
    WakingResult::validate_body(&bytes)
        .expect("the canonical body validator accepts resolved plus nonzero exit");
    assert_eq!(
        WakingResultConditionFacts::decode(&bytes)
            .expect("routing facts decode")
            .attempt(),
        RecordedAttempt::Exited(7)
    );
}

#[test]
fn terminal_writer_binds_schema_three_selection_to_the_physical_exit() {
    let mismatched = record_terminal_with_selection(
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 8 }),
        Some(OutcomeSelectionEvidence::Exit { exit_code: 7 }),
        false,
    )
    .expect_err("an exit selection cannot disagree with the attempt");
    assert!(mismatched.to_string().contains("exit code"));

    let signalled = record_terminal_with_selection(
        AttemptOutcome::Ended(TerminalOutcome::Signalled { signal: 9 }),
        Some(OutcomeSelectionEvidence::Exit { exit_code: 7 }),
        false,
    )
    .expect_err("a signal cannot prove an exit-selected gate outcome");
    assert!(signalled.to_string().contains("did not exit"));

    let value_on_nonzero = record_terminal_with_selection(
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 7 }),
        Some(OutcomeSelectionEvidence::Value),
        false,
    )
    .expect_err("value selection is defined only for physical exit zero");
    assert!(value_on_nonzero.to_string().contains("exit code 0"));

    record_terminal_with_selection(
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Some(OutcomeSelectionEvidence::Value),
        false,
    )
    .expect("a value-selected outcome may resolve after physical exit zero");

    record_terminal_with_selection(
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 7 }),
        None,
        true,
    )
    .expect("schema-2 outcome-only records retain their historical writer behavior");
}

fn record_terminal_with_selection(
    outcome: AttemptOutcome,
    selection: Option<OutcomeSelectionEvidence>,
    legacy_outcome_only: bool,
) -> Result<(), ExecutionRecordError> {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let admissions = WakingAdmissions::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);
    record_waking(&store, &registry, &admissions, &waking, None)
        .expect("the attempt is authorized");
    let result = result_for_attempt(
        plan.mint_record(RecordKind::WakingResult),
        waking_id,
        plan.activation(),
        TerminalClassification::resolved(),
        outcome,
    );
    let resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        &[],
    );
    let resolution = match selection {
        Some(OutcomeSelectionEvidence::Value) => resolution.with_value_outcome(name("selected")),
        Some(OutcomeSelectionEvidence::Exit { exit_code }) => {
            resolution.with_exit_outcome(name("selected"), exit_code)
        }
        None if legacy_outcome_only => resolution.with_outcome(name("selected")),
        None => resolution,
    };
    record_terminal(
        &store,
        &registry,
        &admissions,
        &result,
        Some(&ActivationFate::Resolved(resolution)),
    )
    .map(|_| ())
}

fn result_for_attempt(
    id: RecordId,
    waking: WakingId,
    activation: ActivationId,
    classification: TerminalClassification,
    outcome: AttemptOutcome,
) -> WakingResult {
    WakingResult::new(
        id,
        waking,
        activation,
        classification,
        outcome,
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(9_000),
    )
}

/// A resolution reached without any attempt has no place in a terminal
/// group, and the widened refusal says which basis it found instead.
#[test]
fn a_terminal_group_refuses_a_fate_reached_by_substitution() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let admissions = WakingAdmissions::new();

    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);
    record_waking(&store, &registry, &admissions, &waking, None).expect("the Waking is authorized");

    let source = RecordId::generate(RecordKind::ActivationResolution);
    let fate = ActivationFate::Resolved(ActivationResolution::of_substitution(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        source,
        Vec::new(),
    ));
    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let refused = record_terminal(&store, &registry, &admissions, &result, Some(&fate))
        .expect_err("a substitution is not this attempt's outcome");
    assert!(matches!(
        refused,
        ExecutionRecordError::Group(TerminalGroupError::DivergentBasis {
            result,
            basis: Basis::Substitution(named),
        }) if result == waking_id && named == source
    ));
    assert!(refused.to_string().contains(&source.to_string()));
}

/// A miss is only true of the attempt it authorized, so the two records
/// become durable together or not at all.
#[test]
fn an_exact_miss_is_admitted_in_the_transaction_that_authorizes_its_attempt() {
    let store = store();
    let registry = MemoryRecordRegistry::new();

    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let decision = crate::reuse_decision::ReuseDecision::new(
        plan.mint_record(RecordKind::ReuseDecision),
        plan.activation(),
        None,
        crate::reuse_decision::ReuseAnswer::Miss {
            reason: crate::reuse_decision::MissReason::WeakRuntimeIdentity,
        },
    );
    record_waking(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &waking,
        Some(&decision),
    )
    .expect("the launch-authorization group records");
    assert!(registry.lookup(waking.id()).expect("a lookup").is_some());
    assert!(registry.lookup(decision.id()).expect("a lookup").is_some());

    // A `never` Summon mints none: the resolved keyword plus the absence
    // of a decision is the whole explanation.
    let alone = waking_of(&planned(), WakingId::generate());
    record_waking(&store, &registry, &WakingAdmissions::new(), &alone, None)
        .expect("an attempt with nothing to explain records alone");
    assert_eq!(
        registry
            .enumerate(Some(RecordKind::ReuseDecision))
            .expect("an enumeration")
            .len(),
        1,
        "exactly the one decision that had something to say"
    );
}

/// A body that is not the body a Waking writes is refused rather than
/// interpreted generously: recovery that guessed at a member would be
/// inventing the history it exists to read.
#[test]
fn a_waking_body_that_does_not_state_a_waking_is_refused() {
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let honest = encoded(waking.to_canonical_bytes());
    assert!(
        Waking::decode(honest.as_bytes()).is_ok(),
        "the unmodified body decodes, so each refusal below is about the change"
    );

    let refuse = |body: String| Waking::decode(body.as_bytes()).expect_err("refused");
    assert_eq!(
        refuse(honest.replace(r#""attempt_ordinal":0"#, r#""attempt_ordinal":3"#)),
        RecordDecodeError::MissingMember("previous_waking".to_owned()),
        "an attempt past the first that follows nothing is a body contradicting itself"
    );
    assert_eq!(
        refuse(honest.replace(
            r#""ambiguous_retry":"safe""#,
            r#""ambiguous_retry":"maybe""#
        )),
        RecordDecodeError::UnreadableValue {
            member: "ambiguous_retry".to_owned(),
            value: "maybe".to_owned(),
        },
        "the policy vocabulary is closed on the way in and on the way out"
    );
    assert_eq!(
        refuse(honest.replace(r#""kind":"create""#, r#""kind":"nope""#)),
        RecordDecodeError::UnreadableValue {
            member: "kind".to_owned(),
            value: "nope".to_owned(),
        }
    );
    assert_eq!(
        refuse(honest.replace(r#""wall_clock_ms":900000"#, r#""wall_clock_ms":-1"#)),
        RecordDecodeError::UnexpectedShape {
            member: "wall_clock_ms".to_owned(),
            expected: "a non-negative whole number",
        }
    );
    assert_eq!(
        refuse(honest.replace(
            r#""attempt_ordinal":0"#,
            r#""attempt_ordinal":9007199254740991"#
        )),
        RecordDecodeError::UnexpectedShape {
            member: "attempt_ordinal".to_owned(),
            expected: "an attempt ordinal",
        }
    );
    assert_eq!(
        refuse(honest.replace(r#""clock":"synchronized""#, r#""clock":"guessed""#)),
        RecordDecodeError::UnreadableValue {
            member: "clock".to_owned(),
            value: "guessed".to_owned(),
        }
    );

    let earlier = WakingId::generate();
    let retried = waking_of(
        &plan.clone().at(AttemptCoordinates::after(1, earlier)),
        WakingId::generate(),
    );
    let previous = encoded(retried.to_canonical_bytes());
    assert!(
        Waking::decode(previous.as_bytes()).is_ok(),
        "the retried body decodes before the predecessor identity is broken"
    );
    let broken = previous.replace(&earlier.to_string(), "not-a-waking");
    assert_eq!(
        Waking::decode(broken.as_bytes()).expect_err("refused"),
        RecordDecodeError::UnreadableValue {
            member: "previous_waking".to_owned(),
            value: "not-a-waking".to_owned(),
        }
    );

    // The mirror of the ordinal-3-follows-nothing case: an ordinal-0 body
    // that names a predecessor is equally self-contradictory, and must be
    // a decode error rather than reaching `AttemptCoordinates::after(0, ..)`.
    let contradictory = previous.replace(r#""attempt_ordinal":1"#, r#""attempt_ordinal":0"#);
    assert_eq!(
        Waking::decode(contradictory.as_bytes()).expect_err("refused"),
        RecordDecodeError::UnexpectedShape {
            member: "attempt_ordinal".to_owned(),
            expected: "a first attempt (ordinal 0) names no previous_waking",
        }
    );
}

/// The independent-record-family layout law, stated where it can regress.
///
/// The Waking body grew the identity the payload observes, then its
/// per-stream contract, then the declared reuse policy and the key its
/// execution contract derives — so the Waking family, and only the Waking
/// family, has advanced its own layout four times. A shared
/// constant would have renumbered every sibling record in this crate for a
/// change none of them made, which is exactly what
/// `docs/gather-population-record-encoding.md` settled against. The
/// observation identity is untouched by any of it: it is still the `UUIDv7`
/// the Waking was minted as, and a body that names layout 1 is refused
/// rather than read as though it were this one.
#[test]
fn only_the_waking_family_advanced_its_layout() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);
    assert_eq!(WAKING_RECORD_SCHEMA, 5);

    let rendered = encoded(waking.to_canonical_bytes());
    assert!(rendered.contains(r#""schema":5"#), "{rendered}");

    let candidates = vec![candidate("workspace", b"tree")];
    for (family, sibling) in [
        (
            "WakingResult",
            encoded(
                result_of(
                    &plan,
                    waking_id,
                    TerminalClassification::resolved(),
                    candidates.clone(),
                )
                .to_canonical_bytes(),
            ),
        ),
        (
            "ActivationResolution",
            encoded(
                ActivationResolution::of_candidates(
                    plan.mint_record(RecordKind::ActivationResolution),
                    plan.activation(),
                    waking_id,
                    &candidates,
                )
                .to_canonical_bytes(),
            ),
        ),
        (
            "TerminalDisposition",
            encoded(
                TerminalDisposition::new(
                    plan.mint_record(RecordKind::TerminalDisposition),
                    plan.activation(),
                    Disposition::ExecutionFailed,
                )
                .to_canonical_bytes(),
            ),
        ),
    ] {
        assert!(
            sibling.contains(r#""schema":1"#),
            "{family} moved with a layout change it did not make: {sibling}"
        );
    }

    for superseded in [1, 2, 3, 4] {
        let older = rendered.replace(r#""schema":5"#, &format!(r#""schema":{superseded}"#));
        assert_eq!(
            Waking::decode(older.as_bytes())
                .expect_err("a superseded development layout is refused, not migrated"),
            RecordDecodeError::UnsupportedSchema(i64::from(superseded)),
            "layout {superseded} must never be read as though it were this one"
        );
    }

    let decoded = Waking::decode(&waking.to_canonical_bytes()).expect("a Waking reads back");
    assert_eq!(decoded, waking);
    assert_eq!(decoded.waking(), waking_id);
    assert_eq!(decoded.id().kind(), RecordKind::Waking);
    assert_eq!(
        (decoded.effective_uid(), decoded.effective_gid()),
        SandboxKind::Unsandboxed.effective_identity(giwri_grammar::PayloadIdentity::User),
        "the recorded identity is the one that realization actually presents"
    );
}

#[test]
fn an_explicit_root_summon_records_namespace_root_identity() {
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon("identity = \"root\"\n"),
        &runtime_of("identity = \"root\"\n"),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
    );
    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        WakingId::generate(),
        &plan,
        ReuseOutcome::Miss,
        None,
        &any_obtained_runtime(),
        envelope(),
        SandboxKind::LinuxNamespaces,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );
    assert_eq!((waking.effective_uid(), waking.effective_gid()), (0, 0));
}

/// A kernel-sandboxed Waking records the fixed engine invariant rather than
/// anything read from the host it happened to run on.
#[test]
fn a_sandboxed_waking_records_the_fixed_payload_identity() {
    let plan = planned();
    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        WakingId::generate(),
        &plan,
        ReuseOutcome::Miss,
        None,
        &any_obtained_runtime(),
        envelope(),
        SandboxKind::LinuxNamespaces,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );
    assert_eq!(
        (waking.effective_uid(), waking.effective_gid()),
        (
            giwri_sandbox::SANDBOX_PAYLOAD_UID,
            giwri_sandbox::SANDBOX_PAYLOAD_GID
        )
    );
    assert_ne!(
        waking.effective_uid(),
        0,
        "no payload observes construction root"
    );
    let rendered = encoded(waking.to_canonical_bytes());
    assert!(rendered.contains(r#""effective_gid":1000"#), "{rendered}");
    assert!(rendered.contains(r#""effective_uid":1000"#), "{rendered}");
}

#[test]
fn a_waking_refuses_an_effective_identity_outside_u32() {
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let honest = encoded(waking.to_canonical_bytes());
    for (member, value, expected) in [
        ("effective_uid", waking.effective_uid(), "a uid"),
        ("effective_gid", waking.effective_gid(), "a gid"),
    ] {
        let malformed = honest.replace(
            &format!(r#""{member}":{value}"#),
            &format!(r#""{member}":4294967296"#),
        );
        assert_eq!(
            Waking::decode(malformed.as_bytes()).expect_err("an out-of-range identity is refused"),
            RecordDecodeError::UnexpectedShape {
                member: member.to_owned(),
                expected,
            }
        );
    }
}

/// The two terminal families read back the facts the frontier is decided
/// from: which attempt, which Activation, and what it came to.
#[test]
fn the_terminal_families_read_back_which_attempt_and_which_activation() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
        vec![candidate("workspace", b"tree")],
    );
    let facts =
        WakingResultFacts::decode(&result.to_canonical_bytes()).expect("the facts read back");
    assert_eq!(facts.id(), result.id());
    assert_eq!(facts.waking(), waking_id);
    assert_eq!(facts.activation(), plan.activation());
    assert_eq!(facts.disposition(), Disposition::ExecutionFailed);
    assert_eq!(facts.clone(), facts);
    assert!(format!("{facts:?}").contains("WakingResultFacts"));

    let resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        result.candidates(),
    );
    let resolved = ActivationResolutionFacts::decode(&resolution.to_canonical_bytes())
        .expect("the facts read back");
    assert_eq!(resolved.id(), resolution.id());
    assert_eq!(resolved.activation(), plan.activation());
    assert_eq!(resolved.basis(), Basis::Waking(waking_id));
    assert_eq!(resolved.clone(), resolved);
    assert!(format!("{resolved:?}").contains("ActivationResolutionFacts"));

    let truncated = encoded(result.to_canonical_bytes()).replace(
        r#""disposition":"execution_failed""#,
        r#""disposition":"invented""#,
    );
    assert_eq!(
        WakingResultFacts::decode(truncated.as_bytes()).expect_err("refused"),
        RecordDecodeError::UnreadableValue {
            member: "disposition".to_owned(),
            value: "invented".to_owned(),
        },
        "the closed disposition vocabulary is closed in both directions"
    );
    let refused = ActivationResolutionFacts::decode(b"{").expect_err("refused");
    assert!(
        refused.to_string().contains("not canonical JSON"),
        "bytes that are not one JSON document are refused rather than read as an empty \
             one: {refused}"
    );
}

/// The envelope states the process-visible contract and no physical
/// mechanism, so moving where a value was materialized cannot perturb it.
#[test]
fn the_envelope_states_the_view_and_never_where_it_lives() {
    let scratch = crate::execution_view::Scratch::new();
    let store = store();
    let cache = MaterializationCache::with_mechanism(scratch.path(), CopyMechanism::Copying);
    let view = assemble(
        &ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, view_path("/dist")),
            BoundScope::fresh(BindingKind::Scratch, view_path("/scratch")),
        ])
        .with_caches(vec![crate::view_assembly::CacheBinding::new(
            giwri_grammar::CacheName::new("cargo").unwrap(),
            view_path("/cache/cargo"),
        )]),
        &store,
        &cache,
        &scratch.path().join("view"),
    )
    .unwrap();

    let summary = EnvelopeSummary::of_view(
        &view,
        NetworkAuthority::Granted,
        EffectiveResourceCeilings::sandboxed(Duration::from_secs(5)),
    );
    assert_eq!(summary.network(), NetworkAuthority::Granted);
    assert_eq!(summary.ceilings().wall_clock(), Duration::from_secs(5));
    assert_eq!(
        summary
            .scopes()
            .iter()
            .map(|scope| (scope.path().as_node(), scope.kind()))
            .collect::<Vec<_>>(),
        [
            ("/dist", BindingKind::Create),
            ("/scratch", BindingKind::Scratch)
        ]
    );

    let rendered = encoded(summary.to_canonical_value().to_canonical_bytes());
    assert!(
        !rendered.contains(&scratch.path().display().to_string()),
        "a host path in the envelope would make reuse identity depend on mechanism"
    );
    assert_eq!(
        rendered,
        concat!(
            r#"{"cache":[{"name":"cargo","path":"/cache/cargo"}],"#,
            r#""ceilings":{"core_file_bytes":0,"core_file_status":"enforced","#,
            r#""scratch_bytes":1073741824,"scratch_entries":65536,"scratch_poll_ms":500,"#,
            r#""scratch_status":"monitored","#,
            r#""shared_memory_bytes":67108864,"shared_memory_entries":4096,"#,
            r#""shared_memory_status":"enforced","wall_clock_ms":5000},"#,
            r#""network":"granted","scope":"#,
            r#"[{"kind":"create","path":"/dist"},{"kind":"scratch","path":"/scratch"}],"#,
            r#""stderr":{"mode":"uncaptured"},"stdout":{"mode":"uncaptured"}}"#
        )
    );
    assert!(format!("{summary:?}").contains("EnvelopeSummary"));
    assert_eq!(summary.clone(), summary);
}

#[test]
fn a_waking_result_carries_the_terminal_fact_of_one_attempt() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let result = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        waking_id,
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
        vec![
            candidate("workspace", b"tree"),
            SlotObservation::unsatisfied_by(name("report"), SlotFailure::Missing),
        ],
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        vec![HarvestedValue {
            scope: view_path("/dist"),
            path: view_path("/dist/one.txt"),
            change: HarvestedChange::Added {
                kind: TreeEntryKind::File,
                value: Some(digest(b"one")),
            },
        }],
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Unknown),
        ObservationDuration::from_millis(9_000),
    );

    let rendered = encoded(result.to_canonical_bytes());
    for expected in [
        r#""disposition":"execution_failed""#,
        r#""disposition_detail":{"code":"nonzero_exit","terminal_evidence":{"exit_code":3}}"#,
        r#""outcome":{"detail":3,"kind":"exited"}"#,
        r#""elapsed_ms":9000"#,
        r#""cleanup":{"outcome":"removed"}"#,
        r#""retention":"always""#,
        r#""observed_at":{"clock":"unknown","utc_ms":1724700009000}"#,
        r#""report":{"unsatisfied":"missing"}"#,
        r#""schema":1"#,
    ] {
        assert!(
            rendered.contains(expected),
            "missing {expected} in {rendered}"
        );
    }
    assert!(
        rendered.contains(&format!(r#""value":"{}""#, digest(b"one"))),
        "harvested evidence names the immutable value it preserved"
    );

    assert_eq!(result.waking(), waking_id);
    assert_eq!(result.activation(), plan.activation());
    assert_eq!(result.candidates().len(), 2);
    assert_eq!(result.harvested().len(), 1);
    assert_eq!(result.cleanup(), &CleanupOutcome::Removed);
    assert_eq!(result.elapsed().elapsed_ms(), 9_000);
    assert_eq!(result.outcome().to_string(), "exited 3");
    assert_eq!(
        result.referenced_values(),
        [digest(b"tree"), digest(b"one")],
        "every value the body names is one the terminal group must find preserved"
    );
    assert!(format!("{result:?}").contains("WakingResult"));
    assert_eq!(result.clone(), result);
}

#[test]
fn an_activation_resolution_exposes_only_the_slots_that_were_satisfied() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let candidates = vec![
        candidate("workspace", b"tree"),
        SlotObservation::unsatisfied_by(name("report"), SlotFailure::Missing),
    ];
    let resolution = ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        &candidates,
    );

    assert_eq!(resolution.slots().len(), 1);
    assert_eq!(resolution.value(&name("workspace")), Some(digest(b"tree")));
    assert_eq!(
        resolution.value(&name("report")),
        None,
        "an unsatisfied slot supplies no downstream value"
    );
    assert_eq!(resolution.basis(), Basis::Waking(waking_id));
    assert_eq!(resolution.activation(), plan.activation());
    assert_eq!(resolution.referenced_values(), [digest(b"tree")]);

    let rendered = encoded(resolution.to_canonical_bytes());
    assert!(rendered.contains(&format!(r#""basis":"{waking_id}""#)));
    assert!(rendered.contains(&format!(r#""slot":{{"workspace":"{}"}}"#, digest(b"tree"))));
    assert!(format!("{resolution:?}").contains("ActivationResolution"));
    assert_eq!(resolution.clone(), resolution);
}

/// The launch-authorization boundary admits one identity and no other, so
/// there is no separate durable launch event to be out of step with it.
#[test]
fn recording_a_waking_admits_exactly_that_one_identity() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());

    let finalized =
        record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None).unwrap();
    assert_eq!(finalized.len(), 1);
    assert_eq!(finalized.admitted()[0].id(), waking.id());
    assert_eq!(
        registry.enumerate(None).unwrap().len(),
        1,
        "no second record stands beside the Waking as its authorization"
    );
    assert!(store.contains(&finalized.admitted()[0].digest()).unwrap());
    assert!(registry.lookup(waking.id()).unwrap().is_some());
}

/// The index answers for what one executor admitted, the scan answers for
/// everything else, and both answer the same.
///
/// The index is a cache of a question storage can always answer, so the
/// specimen is that the two paths agree — an attempt admitted through a
/// shared index authorizes its terminal, and the identical attempt with a
/// fresh index authorizes it too, through the enumeration.
#[test]
fn a_terminal_is_authorized_from_the_index_and_from_the_scan_alike() {
    for admissions in [WakingAdmissions::new(), WakingAdmissions::new()] {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let plan = planned();
        let waking_id = WakingId::generate();
        record_waking(
            &store,
            &registry,
            &admissions,
            &waking_of(&plan, waking_id),
            None,
        )
        .expect("the Waking is authorized");

        // The second pass asks with an index that never saw the admission,
        // which is what a restarted engine has.
        let asking = WakingAdmissions::new();
        let result = result_of(
            &plan,
            waking_id,
            TerminalClassification::resolved(),
            Vec::new(),
        );
        record_terminal(&store, &registry, &asking, &result, None)
            .expect("the scan finds what the index did not remember");

        let again = result_of(
            &plan,
            WakingId::generate(),
            TerminalClassification::resolved(),
            Vec::new(),
        );
        record_terminal(&store, &registry, &admissions, &again, None)
            .expect_err("an attempt nothing admitted is refused, index or no index");
    }
}

/// An index entry naming a record the registry no longer has is a stale
/// shortcut, not an answer: the enumeration runs and finds the truth.
///
/// It cannot be reached by removing a record — nothing removes one — so it
/// is reached the only way it can be, by remembering an identity that was
/// never admitted at all.
#[test]
fn an_index_entry_storage_does_not_know_falls_back_to_the_scan() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);

    let admissions = WakingAdmissions::new();
    admissions.remember(waking_id, RecordId::generate(RecordKind::Waking));
    record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None)
        .expect("the Waking is authorized");
    // The stale entry stands, because `record_waking` was given another
    // index and overwrote nothing.
    assert_ne!(admissions.record_for(waking_id), Some(waking.id()));

    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    record_terminal(&store, &registry, &admissions, &result, None)
        .expect("a stale shortcut costs a scan and never an answer");
}

/// The three groups the lifecycle can record, and the distinction that
/// makes them three rather than one.
#[test]
fn a_terminal_group_records_the_attempt_and_the_activations_fate_together() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let admissions = WakingAdmissions::new();
    store.preserve(DigestDomain::FileContent, b"tree").unwrap();
    record_waking(
        &store,
        &registry,
        &admissions,
        &waking_of(&plan, waking_id),
        None,
    )
    .unwrap();

    let resolved = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        vec![candidate("workspace", b"tree")],
    );
    let fate = ActivationFate::Resolved(ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        resolved.candidates(),
    ));
    let finalized =
        record_terminal(&store, &registry, &admissions, &resolved, Some(&fate)).unwrap();
    assert_eq!(finalized.len(), 2);
    assert_eq!(fate.disposition(), Disposition::Resolved);
    assert_eq!(fate.activation(), plan.activation());
    assert!(registry.lookup(fate.id()).unwrap().is_some());
    assert!(format!("{fate:?}").contains("Resolved"));
    let resolution = fate
        .resolution()
        .expect("a resolved fate carries the values it resolved");
    assert_eq!(fate.id(), resolution.id());
    assert_eq!(fate.domain(), ActivationResolution::DOMAIN);
    assert_eq!(fate.to_canonical_bytes(), resolution.to_canonical_bytes());

    // A failed attempt that settles its Activation records a terminal
    // disposition instead, which carries no semantic value.
    let failed_plan = planned();
    let failed_waking = WakingId::generate();
    record_waking(
        &store,
        &registry,
        &admissions,
        &waking_of(&failed_plan, failed_waking),
        None,
    )
    .unwrap();
    let failed = result_of(
        &failed_plan,
        failed_waking,
        TerminalClassification::detailed(DispositionDetail::timeout()),
        Vec::new(),
    );
    let terminal = ActivationFate::Terminal(TerminalDisposition::new(
        failed_plan.mint_record(RecordKind::TerminalDisposition),
        failed_plan.activation(),
        Disposition::ExecutionFailed,
    ));
    assert_eq!(
        record_terminal(&store, &registry, &admissions, &failed, Some(&terminal))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(terminal.disposition(), Disposition::ExecutionFailed);
    assert_eq!(terminal.activation(), failed_plan.activation());
    assert_eq!(
        terminal.resolution(),
        None,
        "a terminal disposition carries no semantic value for anything downstream"
    );
    assert_eq!(terminal.domain(), TerminalDisposition::DOMAIN);
    assert_ne!(terminal.to_canonical_bytes(), [] as [u8; 0]);
}

/// The third group, which is not a group at all: a retryable failure
/// records alone, and the Activation stays unresolved on purpose.
#[test]
fn a_retryable_failure_records_alone_and_leaves_the_activation_unresolved() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let admissions = WakingAdmissions::new();
    let retryable_plan = planned();
    let retryable_waking = WakingId::generate();
    record_waking(
        &store,
        &registry,
        &admissions,
        &waking_of(&retryable_plan, retryable_waking),
        None,
    )
    .unwrap();
    let retryable = result_of(
        &retryable_plan,
        retryable_waking,
        TerminalClassification::detailed(DispositionDetail::spawn_failed()),
        Vec::new(),
    );
    let alone = record_terminal(&store, &registry, &admissions, &retryable, None).unwrap();
    assert_eq!(alone.len(), 1);
    assert_eq!(alone.admitted()[0].id(), retryable.id());
    assert!(
        registry
            .enumerate(Some(RecordKind::ActivationResolution))
            .unwrap()
            .is_empty(),
        "a retryable failure resolves nothing"
    );
}

/// Every pairing in which the attempt fact and the Activation fact would
/// disagree, refused before anything is preserved.
#[test]
fn a_group_whose_records_disagree_is_refused_and_preserves_nothing() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let other_activation = ActivationId::generate();
    let other_waking = WakingId::generate();
    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );

    let cases = [
        (
            ActivationFate::Terminal(TerminalDisposition::new(
                plan.mint_record(RecordKind::TerminalDisposition),
                other_activation,
                Disposition::Resolved,
            )),
            TerminalGroupError::DivergentActivation {
                result: plan.activation(),
                fate: other_activation,
            },
        ),
        (
            ActivationFate::Terminal(TerminalDisposition::new(
                plan.mint_record(RecordKind::TerminalDisposition),
                plan.activation(),
                Disposition::ContractFailed,
            )),
            TerminalGroupError::DivergentDisposition {
                classified: Disposition::Resolved,
                fate: Disposition::ContractFailed,
            },
        ),
        (
            ActivationFate::Resolved(ActivationResolution::new(
                plan.mint_record(RecordKind::ActivationResolution),
                plan.activation(),
                Basis::Waking(other_waking),
                Vec::new(),
            )),
            TerminalGroupError::DivergentBasis {
                result: waking_id,
                basis: Basis::Waking(other_waking),
            },
        ),
    ];

    for (fate, expected) in cases {
        let error = record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &result,
            Some(&fate),
        )
        .expect_err("the records do not describe one fact");
        assert!(
            matches!(&error, ExecutionRecordError::Group(group) if group == &expected),
            "a disagreement is not a storage failure: {error}"
        );
        assert_eq!(error.to_string(), expected.to_string());
        assert!(std::error::Error::source(&error).is_some());
    }

    assert!(
        registry.is_empty(),
        "a refused group is decided before anything is recorded"
    );
}

#[test]
fn capture_fates_expose_their_record_identity_domain_and_canonical_body() {
    let config = giwri_grammar::ProjectConfig::parse(
        concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n[capture]\ninclude = []\n"),
    )
    .unwrap();
    let source = crate::SourceRootEvidence::new(
        "/fixture",
        &config,
        &giwri_grammar::ReservedPaths::from(&config),
    );
    let record = crate::CaptureRecord::new(
        giwri_domain::CaptureObservationId::generate(),
        ContentDigest::compute(DigestDomain::Tree, b"capture fate"),
        source,
        None,
        giwri_domain::AuthorityContext::new(
            ObservationTimestamp::new(1, giwri_domain::ClockQuality::Unknown),
            giwri_domain::PrincipalCandidates::none().select(),
            giwri_domain::InvocationCause::Direct {
                interface: giwri_domain::Interface::Cli,
            },
            crate::attribution_fixture::fixture_project(),
        ),
    );
    let activation = ActivationId::generate();
    let fate = ActivationFate::Capture {
        activation,
        record: Box::new(record.clone()),
    };

    assert_eq!(fate.activation(), activation);
    assert_eq!(fate.disposition(), Disposition::Resolved);
    assert_eq!(fate.resolution(), None);
    assert_eq!(fate.id(), record.id());
    assert_eq!(fate.domain(), crate::CaptureRecord::DOMAIN);
    assert_eq!(
        fate.to_canonical_bytes(),
        record.to_canonical_bytes().unwrap()
    );
}

/// All-or-nothing across an interruption: the transaction is stopped at a
/// named boundary and the reopened registry exposes neither record.
#[test]
fn an_interrupted_terminal_group_leaves_neither_record_authoritative() {
    let store = store();
    // The authorizing Waking's own transaction crosses the same boundary,
    // so the observer lets that first one through and stops the terminal.
    let observer = StopOnce::at_after(RegistryFailPoint::BeforeFinalizationBarrier, 1);
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
    let plan = planned();
    let waking_id = WakingId::generate();
    let admissions = WakingAdmissions::new();
    store.preserve(DigestDomain::FileContent, b"tree").unwrap();
    record_waking(
        &store,
        &registry,
        &admissions,
        &waking_of(&plan, waking_id),
        None,
    )
    .unwrap();

    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        vec![candidate("workspace", b"tree")],
    );
    let fate = ActivationFate::Resolved(ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        result.candidates(),
    ));

    let interrupted = record_terminal(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &result,
        Some(&fate),
    )
    .expect_err("the transaction was stopped before its barrier");
    assert!(matches!(interrupted, ExecutionRecordError::Storage(_)));

    assert!(registry.lookup(result.id()).unwrap().is_none());
    assert!(
        registry.lookup(fate.id()).unwrap().is_none(),
        "half a terminal group is never authoritative"
    );
    assert_eq!(
        registry.enumerate(None).unwrap().len(),
        1,
        "only the authorizing Waking stands; the interrupted terminal recorded nothing"
    );

    // CAS residue from the abandoned attempt proves nothing was recorded,
    // and the same group succeeds whole once the interruption is spent.
    assert!(store.contains(&digest(b"tree")).unwrap());
    assert_eq!(
        record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &result,
            Some(&fate)
        )
        .unwrap()
        .len(),
        2
    );
    assert!(registry.lookup(result.id()).unwrap().is_some());
    assert!(registry.lookup(fate.id()).unwrap().is_some());
}

/// A terminal fact must be authorized: no admitted Waking naming the
/// attempt means the result is forged history, and an admitted Waking for
/// a different Activation is misattribution. Both are refused before the
/// terminal can become authoritative.
#[test]
fn record_terminal_refuses_a_terminal_without_a_matching_authorized_waking() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();

    // No Waking admitted at all: unauthorized.
    let orphan = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &orphan, None)
        .expect_err("no admitted Waking authorizes this attempt");
    assert!(matches!(
        refused,
        ExecutionRecordError::Group(TerminalGroupError::UnauthorizedAttempt { attempt })
            if attempt == waking_id
    ));
    assert!(
        refused
            .to_string()
            .contains("no admitted Waking authorizes")
    );
    assert!(registry.is_empty());

    // A Waking is admitted for this attempt, but for a different
    // Activation than the result attributes it to: misattribution.
    record_waking(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &waking_of(&plan, waking_id),
        None,
    )
    .unwrap();
    let other_activation = planned();
    let misattributed = result_of(
        &other_activation,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let refused = record_terminal(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &misattributed,
        None,
    )
    .expect_err("the authorizing Waking is for another Activation");
    assert!(matches!(
        refused,
        ExecutionRecordError::Group(TerminalGroupError::MisauthorizedActivation {
            attempt,
            authorized,
            claimed,
        }) if attempt == waking_id
            && authorized == plan.activation()
            && claimed == other_activation.activation()
    ));
    assert!(refused.to_string().contains("was authorized for"));

    // The authorized, correctly attributed terminal records.
    let authorized = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    assert!(
        record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &authorized,
            None
        )
        .is_ok()
    );
}

/// A `Waking` record whose body will not decode stops the authorization
/// read rather than being skipped: a body the engine cannot read is not a
/// body it may treat as absent when deciding whether an attempt was
/// authorized.
#[test]
fn an_undecodable_waking_record_stops_terminal_authorization() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();

    // A body preserved under a Waking identity that is not a Waking record.
    let preserved = store
        .preserve(Waking::DOMAIN, b"not a canonical waking body")
        .expect("preserves the residue");
    let mut transaction = registry.begin().expect("a transaction");
    transaction
        .admit(RecordId::generate(RecordKind::Waking), preserved)
        .expect("staged");
    transaction.finalize().expect("finalized");

    let result = result_of(
        &plan,
        WakingId::generate(),
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
        .expect_err("an unreadable Waking record cannot be read past");
    assert!(matches!(refused, ExecutionRecordError::Storage(_)));
    assert!(std::error::Error::source(&refused).is_some());
}

/// A valid `Waking` body admitted under a different record identity is not
/// authorization: [`record_waking`] admits a body under the identity the
/// body itself states, so a registry key pointing at a body that states
/// another identity is corrupted or forged authority, refused rather than
/// read past.
#[test]
fn a_waking_admitted_under_a_foreign_identity_authorizes_nothing() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);

    // The body is a Waking that decodes, but the admission names it by a
    // different identity than the one the body states.
    let preserved = store
        .preserve(Waking::DOMAIN, &waking.to_canonical_bytes())
        .expect("preserves the body");
    let foreign = RecordId::generate(RecordKind::Waking);
    let mut transaction = registry.begin().expect("a transaction");
    transaction.admit(foreign, preserved).expect("staged");
    transaction.finalize().expect("finalized");

    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let refused = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
        .expect_err("a misadmitted Waking body authorizes nothing");
    assert!(matches!(
        &refused,
        ExecutionRecordError::Storage(error)
            if matches!(error.kind(), giwri_store::StoreErrorKind::RecordIdentityConflict)
    ));
    assert!(refused.to_string().contains(&foreign.to_string()));
    assert!(refused.to_string().contains(&waking.id().to_string()));
    assert!(
        registry.lookup(result.id()).unwrap().is_none(),
        "the refused terminal recorded nothing"
    );

    // The honest admission — the same body under the identity it states —
    // still authorizes the same terminal fact.
    let honest = MemoryRecordRegistry::new();
    record_waking(&store, &honest, &WakingAdmissions::new(), &waking, None).unwrap();
    assert!(record_terminal(&store, &honest, &WakingAdmissions::new(), &result, None).is_ok());
}

/// The containment law covers the fate too: a hand-built resolution naming
/// a value the store cannot provide is refused before anything is
/// admitted, exactly as a result body naming one is.
#[test]
fn a_resolution_referencing_unpreserved_content_never_finalizes() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    record_waking(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &waking_of(&plan, waking_id),
        None,
    )
    .unwrap();

    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        Vec::new(),
    );
    let fate = ActivationFate::Resolved(ActivationResolution::new(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        Basis::Waking(waking_id),
        vec![SlotCandidate::new(
            name("workspace"),
            giwri_grammar::SlotKind::File,
            digest(b"never preserved"),
        )],
    ));

    let error = record_terminal(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &result,
        Some(&fate),
    )
    .expect_err("the resolution names a value the store cannot provide");
    assert!(matches!(
        &error,
        ExecutionRecordError::Storage(storage)
            if matches!(storage.kind(), giwri_store::StoreErrorKind::MissingContent)
    ));
    assert!(registry.lookup(fate.id()).unwrap().is_none());
    assert_eq!(
        registry.enumerate(None).unwrap().len(),
        1,
        "only the authorizing Waking stands; the refused group recorded nothing"
    );

    store
        .preserve(DigestDomain::FileContent, b"never preserved")
        .unwrap();
    assert!(
        record_terminal(
            &store,
            &registry,
            &WakingAdmissions::new(),
            &result,
            Some(&fate)
        )
        .is_ok()
    );
}

/// A body may never become authoritative naming content the store cannot
/// provide, so the group refuses rather than recording a dangling
/// reference.
#[test]
fn a_group_referencing_unpreserved_content_never_finalizes() {
    let store = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    record_waking(
        &store,
        &registry,
        &WakingAdmissions::new(),
        &waking_of(&plan, waking_id),
        None,
    )
    .unwrap();
    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        vec![candidate("workspace", b"never preserved")],
    );

    let error = record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None)
        .expect_err("the referenced value was never preserved");
    assert!(matches!(error, ExecutionRecordError::Storage(_)));
    assert!(
        std::error::Error::source(&error).is_some(),
        "a storage refusal carries what the store said"
    );
    assert!(error.to_string().contains("no preserved value"));
    assert_eq!(
        registry.enumerate(None).unwrap().len(),
        1,
        "only the authorizing Waking stands; the refused terminal recorded nothing"
    );
    assert!(registry.lookup(result.id()).unwrap().is_none());

    store
        .preserve(DigestDomain::FileContent, b"never preserved")
        .unwrap();
    assert!(record_terminal(&store, &registry, &WakingAdmissions::new(), &result, None).is_ok());
}

/// A Waking whose authorization did not finalize is not authoritative, and
/// a caller that sees this must not spawn anything.
#[test]
fn a_waking_whose_authorization_is_interrupted_never_becomes_authoritative() {
    let store = store();
    let observer = StopOnce::at(RegistryFailPoint::MidTransaction);
    let registry = MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer));
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());

    let error = record_waking(&store, &registry, &WakingAdmissions::new(), &waking, None)
        .expect_err("the admission was stopped mid transaction");
    assert!(matches!(error, ExecutionRecordError::Storage(_)));
    assert!(registry.lookup(waking.id()).unwrap().is_none());
    assert!(registry.is_empty());
}

/// The scratch guarantee under the harshest retention there is: eligible
/// state is retained for every disposition and scratch is still absent,
/// because nothing here can reach it to exclude it.
#[test]
fn scratch_never_enters_the_candidate_set_even_under_maximal_retention() {
    let scratch_dir = crate::execution_view::Scratch::new();
    let store = store();
    let cache = MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

    let inherited = store.preserve(DigestDomain::FileContent, b"input").unwrap();
    let tree = store
        .preserve_tree(
            &TreeRecord::new([TreeEntry::new(
                "source.txt",
                TreeEntryKind::File,
                inherited.digest(),
            )
            .unwrap()])
            .unwrap(),
            &[inherited],
        )
        .unwrap();

    let root = scratch_dir.path().join("view");
    let view = assemble(
        &ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                view_path("/input"),
                MaterializationSource::Tree(tree.digest()),
            ),
            BoundScope::fresh(BindingKind::Create, view_path("/dist")),
            BoundScope::fresh(BindingKind::Scratch, view_path("/dist/tmp")),
        ]),
        &store,
        &cache,
        &root,
    )
    .unwrap();

    // A Waking writes an output, and also writes to scratch nested inside
    // the very scope being harvested.
    fs::write(root.join("dist/report.txt"), b"the report").unwrap();
    fs::write(root.join("dist/tmp/huge.bin"), b"disposable").unwrap();

    assert!(
        EvidenceRetention::Always.retains(Disposition::ExecutionFailed),
        "the retention under test must actually retain, or this proves nothing"
    );
    let harvested = harvest_evidence(&store, &view).unwrap();

    let paths: Vec<&str> = harvested
        .iter()
        .map(|value| value.path().as_node())
        .collect();
    assert_eq!(paths, ["/dist/report.txt"]);
    assert!(
        !store.contains(&digest(b"disposable")).unwrap(),
        "scratch bytes are never preserved, whatever the outcome or the policy"
    );
    assert_eq!(
        harvested[0].change(),
        &HarvestedChange::Added {
            kind: TreeEntryKind::File,
            value: Some(digest(b"the report")),
        }
    );
    assert!(store.contains(&digest(b"the report")).unwrap());
    assert_eq!(harvested[0].scope().as_node(), "/dist");
    assert!(format!("{:?}", harvested[0]).contains("HarvestedValue"));
}

/// Every difference an `edit` scope can carry, preserved and stated
/// against the base the scope was initialized with — and `read` content
/// left alone, because it is input rather than product.
#[test]
fn every_kind_of_difference_is_harvested_against_the_state_it_started_from() {
    let scratch_dir = crate::execution_view::Scratch::new();
    let store = store();
    let cache = MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

    let kept = store.preserve(DigestDomain::FileContent, b"kept").unwrap();
    let changed = store
        .preserve(DigestDomain::FileContent, b"before")
        .unwrap();
    let doomed = store
        .preserve(DigestDomain::FileContent, b"doomed")
        .unwrap();
    let tree = store
        .preserve_tree(
            &TreeRecord::new([
                TreeEntry::new("changed.txt", TreeEntryKind::File, changed.digest()).unwrap(),
                TreeEntry::new("doomed.txt", TreeEntryKind::File, doomed.digest()).unwrap(),
                TreeEntry::new("kept.txt", TreeEntryKind::File, kept.digest()).unwrap(),
            ])
            .unwrap(),
            &[changed, doomed, kept],
        )
        .unwrap();

    let root = scratch_dir.path().join("view");
    let view = assemble(
        &ViewSpec::new([BoundScope::inheriting(
            BindingKind::Edit,
            view_path("/work"),
            MaterializationSource::Tree(tree.digest()),
        )]),
        &store,
        &cache,
        &root,
    )
    .unwrap();

    fs::write(root.join("work/changed.txt"), b"after").unwrap();
    fs::remove_file(root.join("work/doomed.txt")).unwrap();
    fs::create_dir(root.join("work/added")).unwrap();
    fs::write(root.join("work/added/new.txt"), b"new").unwrap();
    std::os::unix::fs::symlink("new.txt", root.join("work/added/link")).unwrap();

    let harvested = harvest_evidence(&store, &view).unwrap();
    let by_path: BTreeMap<&str, &HarvestedChange> = harvested
        .iter()
        .map(|value| (value.path().as_node(), value.change()))
        .collect();

    assert_eq!(
        by_path["/work/changed.txt"],
        &HarvestedChange::Modified {
            kind: TreeEntryKind::File,
            value: Some(digest(b"after")),
        }
    );
    assert_eq!(by_path["/work/doomed.txt"], &HarvestedChange::Removed);
    assert_eq!(
        by_path["/work/added"],
        &HarvestedChange::Added {
            kind: TreeEntryKind::Directory,
            value: None,
        },
        "a directory is a difference with no content of its own"
    );
    assert_eq!(
        by_path["/work/added/new.txt"],
        &HarvestedChange::Added {
            kind: TreeEntryKind::File,
            value: Some(digest(b"new")),
        }
    );
    assert_eq!(
        by_path["/work/added/link"],
        &HarvestedChange::Added {
            kind: TreeEntryKind::Symlink,
            value: Some(digest(b"new.txt")),
        },
        "a symlink is preserved as its raw unresolved target"
    );
    assert!(
        !by_path.contains_key("/work/kept.txt"),
        "unchanged inherited content is not something the Waking produced"
    );

    assert!(store.contains(&digest(b"after")).unwrap());
    assert!(store.contains(&digest(b"new")).unwrap());
    assert_eq!(HarvestedChange::Removed.value(), None);
    assert_eq!(HarvestedChange::Removed.keyword(), "removed");
    assert_eq!(by_path["/work/added/new.txt"].keyword(), "added");
    assert_eq!(by_path["/work/changed.txt"].keyword(), "modified");
}

/// A harvested entry that is no longer there when its content is preserved
/// is the engine failing to observe, not a difference it may quietly omit.
#[test]
fn an_entry_that_cannot_be_read_while_harvesting_is_reported_rather_than_skipped() {
    let scratch_dir = crate::execution_view::Scratch::new();
    let store = store();
    let cache = MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);
    let root = scratch_dir.path().join("view");
    let view = assemble(
        &ViewSpec::new([BoundScope::fresh(BindingKind::Create, view_path("/dist"))]),
        &store,
        &cache,
        &root,
    )
    .unwrap();

    fs::write(root.join("dist/present.txt"), b"present").unwrap();
    assert!(
        preserve_leaf(&store, &view, &view_path("/dist/present.txt")).is_ok(),
        "an entry that is there is preserved, or this proves nothing"
    );

    let error = preserve_leaf(&store, &view, &view_path("/dist/absent.txt"))
        .expect_err("the entry is not there");
    assert!(
        matches!(error, HarvestEvidenceError::Unreadable { .. }),
        "an entry that cannot be read is the engine's failure: {error}"
    );
    assert!(
        error
            .to_string()
            .starts_with("/dist/absent.txt could not be read for harvesting"),
        "and the report names the entry"
    );
}

/// A `read` scope has no harvest root at all, so its content cannot be
/// re-preserved merely for having appeared in a view.
#[test]
fn read_content_is_never_harvested_however_much_of_it_a_view_holds() {
    let scratch_dir = crate::execution_view::Scratch::new();
    let store = store();
    let cache = MaterializationCache::with_mechanism(scratch_dir.path(), CopyMechanism::Copying);

    let input = store.preserve(DigestDomain::FileContent, b"input").unwrap();
    let tree = store
        .preserve_tree(
            &TreeRecord::new([
                TreeEntry::new("source.txt", TreeEntryKind::File, input.digest()).unwrap(),
            ])
            .unwrap(),
            &[input],
        )
        .unwrap();

    let view = assemble(
        &ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            view_path("/input"),
            MaterializationSource::Tree(tree.digest()),
        )]),
        &store,
        &cache,
        &scratch_dir.path().join("view"),
    )
    .unwrap();

    assert!(
        view.harvest_roots().is_empty(),
        "a read scope is input, and has no persistence-eligible root at all"
    );
    assert_eq!(
        harvest_evidence(&store, &view).unwrap(),
        [] as [crate::exec_records::harvest_evidence::HarvestedValue; 0]
    );
}

#[test]
fn retention_decides_which_outcomes_keep_their_eligible_state() {
    for disposition in Disposition::ALL {
        let key = disposition.key();
        assert!(EvidenceRetention::Always.retains(disposition), "for {key}");
        assert_eq!(
            EvidenceRetention::OnlyWhenResolved.retains(disposition),
            disposition == Disposition::Resolved,
            "for {key}"
        );
    }
    assert_eq!(EvidenceRetention::default(), EvidenceRetention::Always);
    assert_eq!(EvidenceRetention::Always.keyword(), "always");
    assert_eq!(
        EvidenceRetention::OnlyWhenResolved.keyword(),
        "only_when_resolved"
    );
}

#[test]
fn a_cleanup_outcome_is_recorded_whatever_it_was() {
    let cases = [
        (
            CleanupOutcome::Removed,
            "removed",
            r#"{"outcome":"removed"}"#,
        ),
        (
            CleanupOutcome::Retained,
            "retained",
            r#"{"outcome":"retained"}"#,
        ),
        (
            CleanupOutcome::Failed("/views/w0: permission denied".to_owned()),
            "failed",
            r#"{"detail":"/views/w0: permission denied","outcome":"failed"}"#,
        ),
    ];
    for (outcome, keyword, encoding) in cases {
        assert_eq!(outcome.keyword(), keyword);
        assert_eq!(
            encoded(outcome.to_canonical_value().to_canonical_bytes()),
            encoding
        );
    }
    assert_eq!(CleanupOutcome::Removed.to_string(), "removed");
    assert_eq!(CleanupOutcome::Retained.to_string(), "retained");
    assert_eq!(
        CleanupOutcome::Failed("busy".to_owned()).to_string(),
        "failed: busy"
    );
}

#[test]
fn a_harvest_that_cannot_be_performed_is_infrastructure_rather_than_an_outcome() {
    let unobservable = HarvestEvidenceError::from(HarvestError::Unreadable {
        scope: view_path("/dist"),
        source: io::Error::other("gone"),
    });
    assert!(unobservable.to_string().contains("could not be observed"));
    assert!(std::error::Error::source(&unobservable).is_some());

    let unreadable = HarvestEvidenceError::Unreadable {
        path: view_path("/dist/one.txt"),
        source: io::Error::other("gone"),
    };
    assert!(
        unreadable
            .to_string()
            .contains("could not be read for harvesting")
    );
    assert!(std::error::Error::source(&unreadable).is_some());

    let storage = HarvestEvidenceError::from(StoreError::new(
        "a-content-identity",
        giwri_store::StoreErrorKind::MissingContent,
    ));
    assert!(storage.to_string().contains("could not be preserved"));
    assert!(std::error::Error::source(&storage).is_some());
}

/// A duration too large to state in milliseconds saturates rather than
/// leaving the record unable to say anything about it.
#[test]
fn an_unrepresentable_duration_saturates_rather_than_refusing_to_be_recorded() {
    let ceiling = "9007199254740991".to_owned();
    assert_eq!(
        encoded(milliseconds(u128::MAX).to_canonical_bytes()),
        ceiling
    );
    assert_eq!(
        encoded(elapsed_millis(ObservationDuration::from_millis(u64::MAX)).to_canonical_bytes()),
        ceiling
    );
    assert_eq!(
        encoded(milliseconds(7).to_canonical_bytes()),
        "7",
        "an ordinary interval is stated exactly"
    );
    assert_eq!(
        encoded(
            elapsed_millis(ObservationDuration::from_millis(9_007_199_254_740_991))
                .to_canonical_bytes()
        ),
        ceiling,
        "the largest exactly representable count is itself, not a clamp of something else"
    );
}

/// §9.1's record-encoding consequence, stated as the test that keeps it
/// honest: the body names the successful `RuntimeResolutionResult` this
/// attempt used and explains where each effective environment variable came
/// from — and the Waking's own historical identity is still the `UUIDv7` it
/// was minted as, unchanged by any of it.
#[test]
fn a_waking_body_names_the_runtime_result_it_used_without_changing_its_identity() {
    let plan = planned();
    let waking_id = WakingId::generate();
    let result = RecordId::generate(RecordKind::RuntimeResolutionResult);
    let environment = EffectiveEnvironment::compose(
        &BTreeMap::from([("PATH".to_owned(), "/bin".to_owned())]),
        &BTreeMap::from([("LANG".to_owned(), "C".to_owned())]),
    );
    let reference = ObtainedRuntimeReference::new(result, &environment);
    assert_eq!(reference.result(), result);
    assert_eq!(reference.clone(), reference);
    assert!(format!("{reference:?}").contains("ObtainedRuntimeReference"));

    let waking = Waking::new(
        plan.mint_record(RecordKind::Waking),
        waking_id,
        &plan,
        ReuseOutcome::Miss,
        None,
        &reference,
        envelope(),
        SandboxKind::Unsandboxed,
        ExecutorInstanceId::generate(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
    );

    assert_eq!(waking.runtime_resolution_result(), result);
    assert_eq!(
        waking.environment(),
        &BTreeMap::from([
            ("LANG".to_owned(), EnvironmentVariableSource::Authored),
            (
                "PATH".to_owned(),
                EnvironmentVariableSource::ProviderDefault
            ),
        ])
    );

    let rendered = encoded(waking.to_canonical_bytes());
    assert!(rendered.contains(&format!(r#""runtime_resolution_result":"{result}""#)));
    assert!(rendered.contains(r#""environment":{"LANG":"authored","PATH":"provider_default"}"#));
    assert!(
        !rendered.contains("/bin") && !rendered.contains(r#""C""#),
        "the provenance explains, and states no value"
    );

    // The identity law §9.1 insists on: the body changed, the observation
    // identity did not, and it is still the UUIDv7 it was minted as.
    assert_eq!(waking.waking(), waking_id);
    assert_eq!(waking.id().kind(), RecordKind::Waking);
    let decoded = Waking::decode(&waking.to_canonical_bytes()).expect("a Waking reads back");
    assert_eq!(decoded, waking);
    assert_eq!(decoded.to_canonical_bytes(), waking.to_canonical_bytes());
    assert_eq!(decoded.waking(), waking_id);
}

/// The environment member's names are data, so its reader enumerates — and
/// a body whose provenance is the wrong shape, or names a source this build
/// does not list, is refused rather than interpreted generously.
#[test]
fn a_recorded_environment_provenance_this_build_cannot_read_is_refused() {
    let plan = planned();
    let waking = waking_of(&plan, WakingId::generate());
    let bytes = waking.to_canonical_bytes();
    let text = String::from_utf8(bytes).expect("canonical bytes are UTF-8");

    let unknown = text.replace(r#""environment":{}"#, r#""environment":{"PATH":"ambient"}"#);
    assert_eq!(
        Waking::decode(unknown.as_bytes()).unwrap_err(),
        RecordDecodeError::UnreadableValue {
            member: "PATH".to_owned(),
            value: "ambient".to_owned(),
        }
    );

    let shaped = text.replace(r#""environment":{}"#, r#""environment":{"PATH":7}"#);
    assert_eq!(
        Waking::decode(shaped.as_bytes()).unwrap_err(),
        RecordDecodeError::UnexpectedShape {
            member: "PATH".to_owned(),
            expected: "a string",
        }
    );
}

/// §8.3's durable half: the terminal fact explains this attempt's secret
/// requirements — what was required, how, from where, whether it resolved,
/// and whether the ephemeral state was removed — and carries no value.
#[test]
fn a_waking_result_carries_the_non_secret_provenance_of_its_secret_delivery() {
    let plan = planned();
    let graph = giwri_ritual::ValidatedConsumerRitual::validate(
        giwri_grammar::ConsumerRitualDocument::parse(concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\ndefault-runtime = \"agent\"\n\
                 name = \"r\"\nentries = [\"only\"]\n[ritual.runtime.agent]\n\
                 secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\
                 [ritual.summon.only]\ncommand = [\"true\"]\n"
        ))
        .expect("the fixture parses")
        .into_plain()
        .unwrap(),
    )
    .expect("the fixture validates");
    let requirement = &graph
        .runtime(&name("only"))
        .expect("one pinned Runtime")
        .secrets[0];

    let provenance = SecretDeliveryProvenance::of(vec![
        crate::secret_resolution::SecretProvenance::unresolved(
            requirement,
            "invocation-environment",
        ),
    ])
    .with_cleanup(CleanupOutcome::Removed);

    let observed_at = ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized);
    let result = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        provenance.clone(),
        observed_at,
        ObservationDuration::from_millis(4),
    );

    assert_eq!(result.secrets(), &provenance);
    assert_eq!(result.observed_at(), observed_at);
    let rendered = encoded(result.to_canonical_bytes());
    assert!(rendered.contains(r#""secret_delivery":{"#), "{rendered}");
    assert!(rendered.contains(r#""ref":"agent-api""#), "{rendered}");
    assert!(rendered.contains(r#""delivery":"env""#), "{rendered}");
    assert!(rendered.contains(r#""resolved":false"#), "{rendered}");

    // The read direction: `why waking` reads exactly this back through
    // `WakingResultEvidence`, and never sees a secret value because none
    // was ever written.
    let evidence = WakingResultEvidence::decode(&result.to_canonical_bytes())
        .expect("the evidence half reads the same body back");
    assert_eq!(evidence.observed_at(), observed_at);
    assert_eq!(evidence.secrets().cleanup(), Some(&CleanupOutcome::Removed));
    let recorded = &evidence.secrets().secrets()[0];
    assert_eq!(recorded.reference().as_str(), "agent-api");
    assert_eq!(recorded.delivery(), "env");
    assert_eq!(recorded.target(), "AGENT_API_KEY");
    assert_eq!(recorded.source(), "invocation-environment");
    assert!(!recorded.resolved());
}

/// A history read validates the whole body before it believes a projection
/// of it.
///
/// Three bodies the projections accept and the family never wrote: one
/// carrying a top-level member this build has never heard of, one whose
/// `terminal_evidence` is not the shape its code registers, and one whose
/// identity belongs to another family. A projection does not close the body
/// and does not look inside the evidence, so each of them renders as
/// authoritative history with the offending part silently dropped — which is
/// exactly the failure a full pass in front of it removes.
#[test]
fn a_waking_result_body_is_validated_whole_before_any_projection_is_believed() {
    let plan = planned();
    let truthful = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );
    let written = String::from_utf8(truthful.to_canonical_bytes()).expect("canonical UTF-8");
    WakingResult::validate_body(written.as_bytes()).expect("what was written validates");

    let unheard_of = written.replacen('{', r#"{"invented":"member","#, 1);
    let misshapen = written.replace(
        r#""terminal_evidence":{"exit_code":3}"#,
        r#""terminal_evidence":{"signal":9}"#,
    );
    let foreign = written.replace(
        &truthful.id().to_string(),
        &RecordId::generate(RecordKind::Waking).to_string(),
    );
    let mismatched = written.replace(
        r#""disposition":"execution_failed""#,
        r#""disposition":"cancelled""#,
    );

    for (why, body) in [
        ("an unclaimed top-level member", &unheard_of),
        ("evidence of the wrong registered shape", &misshapen),
        ("an identity of another family", &foreign),
        (
            "a code that does not belong to the disposition",
            &mismatched,
        ),
    ] {
        assert!(
            WakingResult::validate_body(body.as_bytes()).is_err(),
            "{why} was admitted as a whole WakingResult"
        );
    }

    // And the projections, unchanged, still read what they read — the fix is
    // that a history read runs the full pass in front of them, not that the
    // projections stopped being projections.
    assert!(WakingResultEvidence::decode(unheard_of.as_bytes()).is_ok());
    assert!(WakingResultFacts::decode(unheard_of.as_bytes()).is_ok());
}

#[test]
fn waking_result_projections_refuse_malformed_members_they_read() {
    let plan = planned();
    let result = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::resolved(),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );
    let written = result.to_canonical_bytes();

    for (member, malformed) in [
        (
            "id",
            CanonicalJson::string(RecordId::generate(RecordKind::Waking).to_string()),
        ),
        ("waking", CanonicalJson::string("not-a-waking-id")),
        ("activation", CanonicalJson::string("not-an-activation-id")),
        ("disposition", CanonicalJson::string("unknown-disposition")),
        ("disposition_detail", CanonicalJson::integer(1)),
        ("outcome", CanonicalJson::string("unknown-outcome")),
        ("candidate", CanonicalJson::string("not-an-object")),
        ("stdio", CanonicalJson::string("not-an-object")),
        ("retention", CanonicalJson::string("unknown-retention")),
        ("harvested", CanonicalJson::string("not-an-array")),
        ("cleanup", CanonicalJson::string("not-an-object")),
        ("secret_delivery", CanonicalJson::string("not-an-object")),
        ("observed_at", CanonicalJson::string("not-a-timestamp")),
        ("elapsed_ms", CanonicalJson::string("not-a-count")),
    ] {
        let malformed = with_record_member(&written, member, malformed);
        assert!(
            WakingResult::validate_body(&malformed).is_err(),
            "whole-body validation accepted malformed {member}"
        );
    }

    for (member, malformed) in [
        ("id", CanonicalJson::string("not-a-record-id")),
        ("waking", CanonicalJson::string("not-a-waking-id")),
        ("activation", CanonicalJson::string("not-an-activation-id")),
        ("disposition", CanonicalJson::string("unknown-disposition")),
    ] {
        let malformed = with_record_member(&written, member, malformed);
        assert!(
            WakingResultFacts::decode(&malformed).is_err(),
            "condition facts accepted malformed {member}"
        );
    }

    for (member, malformed) in [
        ("id", CanonicalJson::string("not-a-record-id")),
        ("waking", CanonicalJson::string("not-a-waking-id")),
        ("disposition", CanonicalJson::string("unknown-disposition")),
        ("elapsed_ms", CanonicalJson::string("not-a-count")),
        ("observed_at", CanonicalJson::string("not-a-timestamp")),
        ("candidate", CanonicalJson::string("not-an-object")),
        ("stdio", CanonicalJson::string("not-an-object")),
        ("cleanup", CanonicalJson::string("not-an-object")),
        ("secret_delivery", CanonicalJson::string("not-an-object")),
    ] {
        let malformed = with_record_member(&written, member, malformed);
        assert!(
            WakingResultEvidence::decode(&malformed).is_err(),
            "attempt evidence accepted malformed {member}"
        );
    }
}

#[test]
fn structured_prelaunch_reason_must_agree_with_terminal_detail() {
    let plan = planned();
    let contradictory = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::spawn_failed()),
        AttemptOutcome::NeverLaunched(crate::PreLaunchFailure::SecretUnresolved {
            reference: name("agent-api"),
            reason: crate::SecretUnavailable::Unconfigured,
            diagnostic: None,
        }),
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );
    assert!(matches!(
        WakingResult::validate_body(&contradictory.to_canonical_bytes()),
        Err(crate::RecordDecodeError::UnexpectedShape { member, .. })
            if member == "outcome.reason"
    ));
    assert!(WakingResultConditionFacts::decode(&contradictory.to_canonical_bytes()).is_err());
}

#[test]
fn condition_facts_read_the_validated_attempt_without_reconstructing_sandbox_error() {
    let plan = planned();
    let outcome = AttemptOutcome::NeverLaunched(crate::PreLaunchFailure::Sandbox(
        giwri_sandbox::SandboxError::Refused("free-form host text".to_owned()),
    ));
    let result = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::spawn_failed()),
        outcome,
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );
    let bytes = result.to_canonical_bytes();
    assert!(!String::from_utf8_lossy(&bytes).contains("free-form host text"));
    let facts = WakingResultConditionFacts::decode(&bytes).unwrap();
    assert_eq!(facts.id(), result.id());
    assert_eq!(facts.activation(), plan.activation());
    assert_eq!(
        facts.classification().disposition(),
        Disposition::ExecutionFailed
    );
    assert_eq!(
        facts.attempt(),
        crate::RecordedAttempt::NeverLaunched(Some(giwri_domain::PreLaunchReason::SandboxRefused,))
    );
}

/// The full pass covers the whole evidence vocabulary and both harvested
/// shapes, not the one code that happened to be written first.
///
/// Each registered [`DetailCode`] carries an evidence shape the registry
/// assigns it, and a body whose `terminal_evidence` is a different shape is
/// one this engine never wrote — including the two directions that are easy
/// to get wrong in opposite ways: a value where the code carries none, and
/// none where the code carries one.
#[test]
fn every_registered_evidence_and_harvested_shape_is_held_to_the_shape_it_registers() {
    let plan = planned();
    let truthful = WakingResult::new(
        plan.mint_record(RecordKind::WakingResult),
        WakingId::generate(),
        plan.activation(),
        TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
        AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
        Vec::new(),
        StdioFacts::undrained(),
        EvidenceRetention::Always,
        Vec::new(),
        CleanupOutcome::Removed,
        SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Synchronized),
        ObservationDuration::from_millis(4),
    );
    WakingResult::validate_body(&truthful.to_canonical_bytes())
        .expect("the shape this test varies from is itself valid");

    // Every registered evidence shape, through the same pass: the check is
    // the whole vocabulary's, not one code's.
    for detail in [
        DispositionDetail::nonzero_exit(7),
        DispositionDetail::signalled(9),
        DispositionDetail::timeout(),
        DispositionDetail::slot_missing(name("report")),
    ] {
        let outcome = outcome_for_evidence_shape(detail.code());
        let shaped = WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::detailed(detail),
            outcome,
            Vec::new(),
            StdioFacts::undrained(),
            EvidenceRetention::OnlyWhenResolved,
            vec![
                HarvestedValue {
                    scope: view_path("/dist"),
                    path: view_path("/dist/one.txt"),
                    change: HarvestedChange::Added {
                        kind: TreeEntryKind::File,
                        value: Some(digest(b"one")),
                    },
                },
                HarvestedValue {
                    scope: view_path("/dist"),
                    path: view_path("/dist/gone.txt"),
                    change: HarvestedChange::Removed,
                },
                HarvestedValue {
                    scope: view_path("/dist"),
                    path: view_path("/dist/inner"),
                    change: HarvestedChange::Modified {
                        kind: TreeEntryKind::Directory,
                        value: None,
                    },
                },
            ],
            CleanupOutcome::Removed,
            SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_009_000, ClockQuality::Unknown),
            ObservationDuration::from_millis(9),
        );
        let bytes = shaped.to_canonical_bytes();
        WakingResult::validate_body(&bytes).expect("every registered shape validates");

        // And each one refused when its evidence is not the shape its own
        // code registers: a value where the code carries none, and none
        // where the code carries one.
        let written = String::from_utf8(bytes).expect("canonical UTF-8");
        let swapped = if written.contains(r#""terminal_evidence":null"#) {
            written.replace(
                r#""terminal_evidence":null"#,
                r#""terminal_evidence":{"exit_code":1}"#,
            )
        } else {
            let opened = written
                .find(r#""terminal_evidence":"#)
                .expect("the member is written");
            let closed = written[opened..].find('}').expect("its object closes") + opened + 1;
            format!(
                "{}\"terminal_evidence\":null{}",
                &written[..opened],
                &written[closed..]
            )
        };
        assert!(
            WakingResult::validate_body(swapped.as_bytes()).is_err(),
            "evidence of the wrong registered shape was admitted: {swapped}"
        );
    }
}

fn outcome_for_evidence_shape(code: DetailCode) -> AttemptOutcome {
    let terminal = match code {
        DetailCode::NonzeroExit => TerminalOutcome::Exited { code: 7 },
        DetailCode::Signalled => TerminalOutcome::Signalled { signal: 9 },
        DetailCode::Timeout => TerminalOutcome::TimedOut {
            limit: std::time::Duration::from_millis(1),
        },
        DetailCode::SlotMissing => TerminalOutcome::Exited { code: 0 },
        _ => unreachable!("the fixture enumerates only these registered detail codes"),
    };
    AttemptOutcome::Ended(terminal)
}

/// A harvested entry is held to the shape its own change registers.
///
/// `kind` and `value` are written when — and only when — the change added or
/// modified something, so a body stating either for a removal, or omitting
/// the kind for an addition, is one the encoder has no way to produce.
#[test]
fn a_harvested_entry_states_only_what_its_own_change_can_carry() {
    let plan = planned();
    let written = String::from_utf8(
        WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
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
    .expect("canonical UTF-8");

    // A removal that states a kind it cannot have, and an addition that
    // states none: both are shapes the encoder has no way to write.
    let harvested = |body: &str| {
        let removal = written.replace(r#""harvested":[]"#, &format!(r#""harvested":[{body}]"#));
        WakingResult::validate_body(removal.as_bytes()).is_err()
    };
    assert!(harvested(
        r#"{"change":"removed","kind":"file","path":"/d/x","scope":"/d"}"#
    ));
    assert!(harvested(
        r#"{"change":"added","path":"/d/x","scope":"/d"}"#
    ));
    assert!(harvested(
        r#"{"change":"added","kind":"invented","path":"/d/x","scope":"/d"}"#
    ));
    assert!(harvested(
        r#"{"change":"added","kind":"file","path":"not-a-view-path","scope":"/d"}"#
    ));
    assert!(harvested(
        r#"{"change":"added","kind":"file","path":"/d/x","scope":"/d","value":"nonsense"}"#
    ));
    assert!(harvested(
        r#"{"change":"invented","kind":"file","path":"/d/x","scope":"/d"}"#
    ));
    assert!(!harvested(
        r#"{"change":"removed","path":"/d/x","scope":"/d"}"#
    ));
}

/// The two remaining ways a body can state something this encoder cannot
/// write: an evidence number outside the range a canonical integer holds,
/// and an attempt outcome of a kind this build never emits.
#[test]
fn a_body_stating_what_the_encoder_cannot_write_is_refused() {
    let plan = planned();
    let written = String::from_utf8(
        WakingResult::new(
            plan.mint_record(RecordKind::WakingResult),
            WakingId::generate(),
            plan.activation(),
            TerminalClassification::detailed(DispositionDetail::nonzero_exit(3)),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 3 }),
            vec![candidate("workspace", b"tree")],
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
    .expect("canonical UTF-8");
    WakingResult::validate_body(written.as_bytes()).expect("the shape it varies from is valid");

    let wide = written.replace(r#""exit_code":3"#, r#""exit_code":2147483648"#);
    assert!(
        WakingResult::validate_body(wide.as_bytes()).is_err(),
        "an exit code wider than the encoder can write was admitted"
    );

    let invented = written.replace(r#""kind":"exited""#, r#""kind":"invented""#);
    assert!(
        WakingResult::validate_body(invented.as_bytes()).is_err(),
        "an attempt outcome of a kind this build never writes was admitted"
    );

    // And the nested members read by the codecs that own them: a
    // `secret_delivery` envelope that is not the shape its own decoder
    // writes is refused here rather than skipped past.
    let opened = written
        .find(r#""secret_delivery":"#)
        .expect("the member is written");
    let closed = written[opened..].find('}').expect("its object closes") + opened + 1;
    let hollow = format!(
        "{}\"secret_delivery\":{{}}{}",
        &written[..opened],
        &written[closed..]
    );
    assert!(
        WakingResult::validate_body(hollow.as_bytes()).is_err(),
        "a secret-delivery envelope of the wrong shape was admitted"
    );
}

/// The per-stream vocabularies are closed and read back exactly, because a
/// Waking records the effective values and every reader of that record
/// inverts the same table that wrote them.
#[test]
fn the_stream_vocabularies_round_trip_their_recorded_spellings() {
    for mode in CaptureRetention::ALL {
        assert_eq!(CaptureRetention::of_keyword(mode.keyword()), Some(mode));
        assert_eq!(mode.to_string(), mode.keyword());
    }
    assert_eq!(CaptureRetention::of_keyword("kept"), None);
    assert_ne!(CaptureRetention::Semantic, CaptureRetention::Discard);
    assert!(format!("{:?}", CaptureRetention::Diagnostic).contains("Diagnostic"));

    assert_eq!(StreamEnvelope::default(), StreamEnvelope::Uncaptured);
    assert_eq!(StreamEnvelope::Uncaptured.keyword(), "uncaptured");
    assert_eq!(StreamEnvelope::of_ceiling(None), StreamEnvelope::Uncaptured);
    assert_eq!(
        StreamEnvelope::of_ceiling(Some(7)),
        StreamEnvelope::Captured
    );
    assert_eq!(StreamEnvelope::Captured.keyword(), "captured");
    assert!(format!("{:?}", StreamEnvelope::Uncaptured).contains("Uncaptured"));
}

/// The envelope's member names are a closed set, asserted rather than
/// inferred from a rendering.
///
/// The reuse key digests this encoder's output wholesale, so anything that
/// joined the envelope would join the key unnoticed — retention policy, an
/// observation, a second spelling of a ceiling. Five members and no others:
/// the ceilings as one value, the network authority, the visible scopes,
/// and each stream's mode. `ceiling_ms` and the per-stream `limit_bytes`
/// were absorbed into `ceilings` rather than kept beside it, which is what
/// makes "one value, one encoder" true rather than aspirational.
#[test]
fn the_envelopes_member_names_are_a_closed_set() {
    let envelope = EnvelopeSummary::new(
        vec![EnvelopeScope::new(view_path("/dist"), BindingKind::Create)],
        NetworkAuthority::Granted,
        EffectiveResourceCeilings::resolved(
            Duration::from_secs(5),
            Some(4_096),
            Some(4_096),
            giwri_sandbox::SandboxKind::Unsandboxed,
        ),
    );
    let encoded = envelope.to_canonical_value();
    let members = encoded.members().expect("an envelope encodes as an object");
    assert_eq!(
        members
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        vec!["ceilings", "network", "scope", "stderr", "stdout"]
    );
    for stream in ["stderr", "stdout"] {
        let member = members
            .iter()
            .find(|(name, _)| name == stream)
            .map(|(_, value)| value)
            .expect("both streams are stated");
        assert_eq!(
            member
                .members()
                .expect("a stream encodes as an object")
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            vec!["mode"],
            "a stream states its mode and no ceiling of its own"
        );
    }
}

/// Both stream members of the envelope read back, and a mode this build
/// never wrote is refused rather than read as one it did.
#[test]
fn the_envelope_reads_its_stream_members_back_and_refuses_an_unknown_mode() {
    let envelope = EnvelopeSummary::new(
        Vec::new(),
        NetworkAuthority::Denied,
        EffectiveResourceCeilings::resolved(
            Duration::from_secs(5),
            Some(4_096),
            None,
            giwri_sandbox::SandboxKind::LinuxNamespaces,
        ),
    );
    assert_eq!(envelope.stdout(), StreamEnvelope::Captured);
    assert_eq!(envelope.stderr(), StreamEnvelope::Uncaptured);

    let rendered = String::from_utf8(envelope.to_canonical_value().to_canonical_bytes())
        .expect("canonical bytes");
    let parsed_body = giwri_domain::CanonicalJson::parse(rendered.as_bytes()).expect("it parses");
    let read = BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode)
        .expect("what was written reads back");
    assert_eq!(read, envelope);

    let foreign = rendered.replace("\"uncaptured\"", "\"maybe\"");
    let parsed_body = giwri_domain::CanonicalJson::parse(foreign.as_bytes()).expect("it parses");
    assert!(matches!(
        BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode).unwrap_err(),
        RecordDecodeError::Malformed(_)
    ));

    // A body whose stream mode disagrees with the ceiling it is derived
    // from is a body no conforming encoder wrote: reading it would pick
    // one of two contracts and record the choice as a fact.
    let disagreeing = rendered.replace(
        r#""stdout":{"mode":"captured"}"#,
        r#""stdout":{"mode":"uncaptured"}"#,
    );
    let parsed_body =
        giwri_domain::CanonicalJson::parse(disagreeing.as_bytes()).expect("it parses");
    let refused = BodyReader::item("envelope", &parsed_body, EnvelopeSummary::decode)
        .expect_err("the two spellings must agree");
    assert!(format!("{refused}").contains("stdout is recorded uncaptured"));
}

#[test]
fn the_envelope_round_trips_both_payload_identities_and_refuses_unknown_identity() {
    for identity in [
        giwri_grammar::PayloadIdentity::User,
        giwri_grammar::PayloadIdentity::Root,
    ] {
        let envelope = EnvelopeSummary::new(
            Vec::new(),
            NetworkAuthority::Denied,
            EffectiveResourceCeilings::resolved(
                Duration::from_secs(5),
                None,
                None,
                giwri_sandbox::SandboxKind::LinuxNamespaces,
            ),
        )
        .identifying_payload_as(identity);

        assert_eq!(envelope.payload_identity(), Some(identity));
        let bytes = envelope.to_canonical_value().to_canonical_bytes();
        let body = giwri_domain::CanonicalJson::parse(&bytes).expect("the body parses");
        let decoded = BodyReader::item("envelope", &body, EnvelopeSummary::decode)
            .expect("each declared identity reads back");
        assert_eq!(decoded.payload_identity(), Some(identity));
    }

    let envelope = EnvelopeSummary::new(
        Vec::new(),
        NetworkAuthority::Denied,
        EffectiveResourceCeilings::resolved(
            Duration::from_secs(5),
            None,
            None,
            giwri_sandbox::SandboxKind::LinuxNamespaces,
        ),
    )
    .identifying_payload_as(giwri_grammar::PayloadIdentity::Root);
    let bytes = envelope.to_canonical_value().to_canonical_bytes();
    let rendered = String::from_utf8(bytes).expect("canonical UTF-8");
    let malformed = rendered.replace(
        r#""payload_identity":"root"#,
        r#""payload_identity":"other"#,
    );
    let body = giwri_domain::CanonicalJson::parse(malformed.as_bytes())
        .expect("the altered body remains JSON");
    assert!(BodyReader::item("envelope", &body, EnvelopeSummary::decode).is_err());
}

/// One attempt now owns two ephemeral directories, and the record carries
/// one cleanup fact. The join keeps the worse of the two, because "removed"
/// beside a failure would claim residue was cleared when some of it was
/// not.
#[test]
fn two_removals_join_to_the_worse_of_them() {
    let failed = CleanupOutcome::Failed("the view would not go".to_owned());
    let other = CleanupOutcome::Failed("nor would the capture".to_owned());

    assert_eq!(
        CleanupOutcome::Removed.merged(CleanupOutcome::Removed),
        CleanupOutcome::Removed
    );
    assert_eq!(
        CleanupOutcome::Removed.merged(CleanupOutcome::Retained),
        CleanupOutcome::Retained
    );
    assert_eq!(
        CleanupOutcome::Retained.merged(CleanupOutcome::Removed),
        CleanupOutcome::Retained
    );
    assert_eq!(failed.clone().merged(CleanupOutcome::Removed), failed);
    assert_eq!(CleanupOutcome::Removed.merged(failed.clone()), failed);
    assert_eq!(CleanupOutcome::Retained.merged(failed.clone()), failed);
    assert_eq!(
        failed.clone().merged(other),
        failed,
        "and the first failure is the one that is kept, so the answer is stable"
    );
}

/// A staged terminal group is checked exactly as a recorded one is, lands
/// only in the staging store, and publishes into the CAS only through the
/// claim's binding: every staged object first, then both records together.
/// Publishing again after a crash anywhere in it converges.
#[test]
fn a_staged_terminal_publishes_only_through_its_binding_and_converges() {
    let cas = store();
    let staging = store();
    let registry = MemoryRecordRegistry::new();
    let plan = planned();
    let waking_id = WakingId::generate();
    let waking = waking_of(&plan, waking_id);
    record_waking(&cas, &registry, &WakingAdmissions::new(), &waking, None).unwrap();
    let slot = staging
        .preserve(DigestDomain::FileContent, b"partial")
        .unwrap()
        .digest();
    let result = result_of(
        &plan,
        waking_id,
        TerminalClassification::resolved(),
        vec![SlotObservation::satisfied(SlotCandidate::new(
            name("report"),
            giwri_grammar::SlotKind::File,
            slot,
        ))],
    );
    let fate = ActivationFate::Resolved(ActivationResolution::of_candidates(
        plan.mint_record(RecordKind::ActivationResolution),
        plan.activation(),
        waking_id,
        result.candidates(),
    ));

    let (result_body, fate_body) = stage_terminal(
        &cas,
        &staging,
        &registry,
        &WakingAdmissions::new(),
        &result,
        Some(&fate),
    )
    .unwrap();
    let fate_body = fate_body.expect("a fate stages its body");
    assert!(staging.contains(&result_body).unwrap());
    assert!(
        !cas.contains(&slot).unwrap(),
        "staging never touches the CAS"
    );
    assert!(!cas.contains(&result_body).unwrap());
    assert!(registry.lookup(result.id()).unwrap().is_none());

    let binding = crate::SettlementBinding::new(
        waking_id,
        (result.id(), result_body),
        (fate.id(), fate_body),
        [slot, result_body, fate_body],
    )
    .unwrap();
    let interrupted = ContentStore::observed_by(
        AssumedDurable::new(MemoryObjectStore::new()),
        DurabilityObservation::unobserved(),
    );
    let crashing = MemoryRecordRegistry::observed_by(DurabilityObservation::by(StopOnce::at(
        RegistryFailPoint::MidTransaction,
    )));
    assert!(publish_staged_terminal(&interrupted, &staging, &crashing, &binding).is_err());
    assert!(crashing.lookup(result.id()).unwrap().is_none());
    assert!(
        interrupted.contains(&slot).unwrap(),
        "the values went first"
    );

    for _ in 0..2 {
        assert_eq!(
            publish_staged_terminal(&cas, &staging, &registry, &binding)
                .unwrap()
                .len(),
            2
        );
    }
    assert!(cas.contains(&slot).unwrap());
    assert!(registry.lookup(fate.id()).unwrap().is_some());

    let empty = store();
    let missing = publish_staged_terminal(&store(), &empty, &MemoryRecordRegistry::new(), &binding)
        .unwrap_err();
    assert!(
        missing.to_string().contains("no preserved value"),
        "{missing}"
    );
}

/// An attempt's unpublished caches are read back as they were written, one
/// with none keeps the body it has always had, and a member this build would
/// not write is refused.
#[test]
fn unpublished_caches_are_an_optional_closed_member() {
    let plan = planned();
    let result = || {
        result_of(
            &plan,
            WakingId::generate(),
            TerminalClassification::resolved(),
            Vec::new(),
        )
    };
    let bare = result();
    let written = String::from_utf8(bare.to_canonical_bytes()).unwrap();
    assert!(!written.contains("unpublished_caches"), "{written}");
    assert_eq!(
        written.as_bytes(),
        bare.with_unpublished_caches(Vec::new())
            .to_canonical_bytes()
    );
    assert_eq!(
        WakingResultEvidence::decode(written.as_bytes())
            .unwrap()
            .unpublished_caches(),
        []
    );

    let caches: Vec<_> = [
        UnpublishedReason::Fallback,
        UnpublishedReason::Discarded,
        UnpublishedReason::Miss,
    ]
    .into_iter()
    .map(|reason| {
        UnpublishedCache::new(
            giwri_grammar::CacheName::new("c").unwrap(),
            reason,
            "why".to_owned(),
        )
    })
    .collect();
    let stating = result()
        .with_unpublished_caches(caches.clone())
        .to_canonical_bytes();
    WakingResult::validate_body(&stating).expect("what was written validates");
    assert_eq!(
        WakingResultEvidence::decode(&stating)
            .unwrap()
            .unpublished_caches(),
        caches
    );

    let stating = String::from_utf8(stating).unwrap();
    for (from, to) in [
        (r#""reason":"miss""#, r#""reason":"lost""#),
        (r#""cache":"c""#, r#""cache":"../c""#),
        (r#""detail":"why","#, ""),
        (r#""detail":"why","#, r#""detail":"why","more":1,"#),
        (r#""unpublished_caches":["#, r#""unpublished_caches":[1,"#),
    ] {
        let malformed = stating.replace(from, to);
        assert_ne!(malformed, stating, "{from}");
        assert!(
            WakingResult::validate_body(malformed.as_bytes()).is_err(),
            "{to}"
        );
        assert!(
            WakingResultEvidence::decode(malformed.as_bytes()).is_err(),
            "{to}"
        );
    }
    let start = stating.find(r#""unpublished_caches":["#).unwrap();
    let end = start + stating[start..].find(']').unwrap() + 1;
    let mut scalar = stating.clone();
    scalar.replace_range(start..end, r#""unpublished_caches":1"#);
    assert!(WakingResult::validate_body(scalar.as_bytes()).is_err());
}
