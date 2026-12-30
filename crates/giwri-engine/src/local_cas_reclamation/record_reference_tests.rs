use super::*;
use crate::record_encoding::{body, body_with_schema, member, timestamp_value};
use crate::{
    ActivationResolution, CaptureRetention, EffectiveConfigurationSnapshot, EntrySelectionSource,
    GraphInstanceSource, SlotCandidate, SlotObservation, StdioFacts, StdioFragment, StreamFact,
};
use giwri_domain::{
    ActivationId, AuthorityContext, CanonicalJson, CaptureObservationId, ClockQuality,
    ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId, Interface,
    InvocationCause, ObservationTimestamp, PrincipalCandidates, RecordId, RecordKind, TreeEntry,
    TreeEntryKind, TreeRecord, WakingId,
};
use giwri_grammar::{AmbiguousRetry, Name, ReusePolicy, SchemaVersion, SlotKind};
use giwri_history::{
    Ancestry, Bloodline, BloodlineAdvance, BloodlineId, Grimoire, GrimoireDerivation,
    HistoryIdentity, HistoryName, HistoryRecord, NormalizedDomains, ObservedFrontier, ParentSet,
    RitualRevision, RitualRevisionId, TetherResolution,
};
use giwri_sandbox::NetworkAuthority;
use giwri_store::{ContentStore, LocalObjectStore, MemoryRecordRegistry, RegisteredRecord};
use tempfile::TempDir;

fn local_store() -> (TempDir, ContentStore<LocalObjectStore>) {
    let root = TempDir::new().expect("a local fixture directory");
    let objects = LocalObjectStore::create(root.path()).expect("creates the local CAS");
    (root, ContentStore::new(objects))
}

fn digest(domain: DigestDomain, payload: &[u8]) -> ContentDigest {
    ContentDigest::compute(domain, payload)
}

fn authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        PrincipalCandidates::none().select(),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        giwri_domain::ProjectId::generate(),
    )
}

fn decode_body(
    content: &ContentStore<LocalObjectStore>,
    id: RecordId,
    domain: DigestDomain,
    bytes: &[u8],
) -> Result<Vec<ContentDigest>, LocalCasReclamationError> {
    let preserved = content
        .preserve(domain, bytes)
        .expect("preserves the typed record body");
    decode_record_references(content, RegisteredRecord::new(id, preserved.digest()))
}

fn assert_no_references(
    content: &ContentStore<LocalObjectStore>,
    id: RecordId,
    domain: DigestDomain,
    bytes: &[u8],
) {
    assert_eq!(
        decode_body(content, id, domain, bytes).expect("the canonical body decodes"),
        [] as [giwri_domain::ContentDigest; 0]
    );
}

fn text<T: ToString + ?Sized>(value: &T) -> CanonicalJson {
    CanonicalJson::string(value.to_string())
}

fn immutable_value(kind: TreeEntryKind, content: ContentDigest) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("content", text(&content)),
        member("kind", text(kind.as_str())),
    ])
}

fn resolved_input(
    provenance: RecordId,
    slot: &str,
    target: &str,
    value: ContentDigest,
) -> CanonicalJson {
    CanonicalJson::object_of_distinct_members(vec![
        member("access", text("read")),
        member("provenance", text(&provenance)),
        member("slot", text(slot)),
        member("source", text("capture")),
        member("target", text(target)),
        member("value", immutable_value(TreeEntryKind::File, value)),
    ])
}

fn graph_instance(source: GraphInstanceSource) -> GraphInstanceRecord {
    let configuration =
        EffectiveConfigurationSnapshot::new(&[], EntrySelectionSource::AutomaticSoleEntry);
    GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        digest(DigestDomain::DefinitionText, b"exact loaded ritual text"),
        digest(DigestDomain::NormalizedDefinition, b"identity only: ritual"),
        Some(digest(
            DigestDomain::NormalizedFaultOverlay,
            b"identity only: overlay",
        )),
        Some(digest(
            DigestDomain::NormalizedRunMetadata,
            b"identity only: metadata",
        )),
        configuration.digest(),
        RecordId::generate(RecordKind::Capture),
        digest(DigestDomain::Tree, b"admission tree"),
        source,
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        "fixture-profile",
        "0.1.0",
        None,
    )
    .expect("the typed GraphInstance fixture is valid")
}

fn graph_with_continuation() -> (GraphInstanceRecord, crate::ExecutionContinuationRecord) {
    let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(
        std::path::PathBuf::from("/outside/ritual"),
    ));
    let continuation = crate::ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .expect("the fixture continuation is valid");
    (instance, continuation)
}

#[test]
fn loop_visit_is_decoded_by_its_typed_family_traversal() {
    let (_root, content) = local_store();
    let (instance, continuation) = graph_with_continuation();
    let visit = crate::LoopVisitRecord::first(
        RecordId::generate(RecordKind::LoopVisit),
        &instance,
        &continuation,
        continuation.id(),
        "entry".parse::<Name>().unwrap(),
        None,
        2,
        crate::record_encoding::current_timestamp(),
    )
    .unwrap();

    assert_no_references(
        &content,
        visit.id(),
        crate::LoopVisitRecord::DOMAIN,
        &visit.to_canonical_bytes(),
    );
}

#[test]
fn graph_instance_pins_captured_file_and_tree_values_but_not_identity_digests() {
    let (_root, content) = local_store();
    for (kind, captured_value, matches_loaded_text) in [
        (
            TreeEntryKind::File,
            digest(DigestDomain::FileContent, b"captured source file"),
            Some(true),
        ),
        (
            TreeEntryKind::Directory,
            digest(DigestDomain::Tree, b"captured source directory"),
            None,
        ),
    ] {
        let instance = graph_instance(GraphInstanceSource::ProjectRelative {
            path: giwri_domain::LogicalPath::new("ritual.toml").expect("a logical source path"),
            captured_kind: Some(kind),
            captured_value: Some(captured_value),
            matches_loaded_text,
        });
        let expected = vec![
            instance.definition_text(),
            instance.effective_configuration(),
            instance.admission_tree(),
            captured_value,
        ];

        let references = decode_body(
            &content,
            instance.id(),
            GraphInstanceRecord::DOMAIN,
            &instance.to_canonical_bytes(),
        )
        .expect("a project-relative typed source decodes");

        assert_eq!(references, expected);
        for identity_only in [
            instance.normalized_ritual(),
            instance
                .normalized_fault_overlay()
                .expect("overlay identity"),
            instance
                .normalized_run_metadata()
                .expect("metadata identity"),
        ] {
            assert!(!references.contains(&identity_only));
        }
    }
}

#[test]
fn capture_record_directly_roots_its_tree() {
    let (_root, content) = local_store();
    let config = giwri_grammar::ProjectConfig::parse(concat!(
        giwri_grammar::schema_line!(),
        "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n",
        "[capture]\ninclude = []\n"
    ))
    .expect("a minimal project manifest parses");
    let source = crate::SourceRootEvidence::new(
        "/fixture/project",
        &config,
        &giwri_grammar::ReservedPaths::from(&config),
    );
    let tree = digest(DigestDomain::Tree, b"capture root tree");
    let capture = crate::CaptureRecord::new(
        CaptureObservationId::generate(),
        tree,
        source,
        None,
        authority(),
    );

    assert_eq!(
        decode_body(
            &content,
            capture.id(),
            crate::CaptureRecord::DOMAIN,
            &capture
                .to_canonical_bytes()
                .expect("the authority envelope encodes"),
        )
        .expect("the typed Capture body decodes"),
        vec![tree]
    );
}

#[test]
fn resolved_input_set_references_each_input_and_stdin_value() {
    let (_root, content) = local_store();
    let id = RecordId::generate(RecordKind::ResolvedInputSet);
    let capture = RecordId::generate(RecordKind::Capture);
    let input_value = digest(DigestDomain::FileContent, b"input projection");
    let stdin_value = digest(DigestDomain::FileContent, b"standard input");
    let bytes = body(vec![
        member("activation", text(&ActivationId::generate())),
        member("id", text(&id)),
        member(
            "inputs",
            CanonicalJson::array([resolved_input(
                capture,
                "input",
                "/workspace/input.txt",
                input_value,
            )]),
        ),
        member(
            "stdin",
            CanonicalJson::object_of_distinct_members(vec![
                member("provenance", text(&capture)),
                member("slot", text("stdin")),
                member("source", text("capture")),
                member("value", immutable_value(TreeEntryKind::File, stdin_value)),
            ]),
        ),
    ]);

    assert_eq!(
        decode_body(&content, id, ResolvedInputSet::DOMAIN, &bytes)
            .expect("the complete input-set body is valid"),
        vec![input_value, stdin_value]
    );
}

#[test]
fn json_input_reference_keeps_semantic_and_projected_file_content() {
    let (_root, content) = local_store();
    let id = RecordId::generate(RecordKind::ResolvedInputSet);
    let provenance = RecordId::generate(RecordKind::ActivationResolution);
    let json = digest(DigestDomain::JsonValue, b"1");
    let file = digest(DigestDomain::FileContent, b"1");
    let value = CanonicalJson::object_of_distinct_members(vec![
        member("content", text(&file)),
        member("kind", text(TreeEntryKind::File.as_str())),
        member("semantic", text(&json)),
    ]);
    let input = CanonicalJson::object_of_distinct_members(vec![
        member("access", text("read")),
        member("provenance", text(&provenance)),
        member("slot", text("score")),
        member("source", text("resolution")),
        member("target", text("/score.json")),
        member("value", value),
    ]);
    let bytes = body(vec![
        member("activation", text(&ActivationId::generate())),
        member("id", text(&id)),
        member("inputs", CanonicalJson::array([input])),
    ]);

    assert_eq!(
        decode_body(&content, id, ResolvedInputSet::DOMAIN, &bytes).unwrap(),
        vec![file, json]
    );
}

#[test]
fn waking_result_validated_projection_includes_candidate_harvested_and_stdio() {
    let (_root, content) = local_store();
    let id = RecordId::generate(RecordKind::WakingResult);
    let candidate = digest(DigestDomain::FileContent, b"candidate");
    let harvested = digest(DigestDomain::FileContent, b"harvested output");
    let stdout_head = digest(DigestDomain::FileContent, b"stdout head");
    let stdout_tail = digest(DigestDomain::FileContent, b"stdout tail");
    let result = WakingResult::new(
        id,
        giwri_domain::WakingId::generate(),
        ActivationId::generate(),
        crate::TerminalClassification::resolved(),
        crate::AttemptOutcome::Ended(giwri_sandbox::TerminalOutcome::Exited { code: 0 }),
        vec![SlotObservation::satisfied(SlotCandidate::new(
            Name::new("report").expect("a slot name"),
            SlotKind::File,
            candidate,
        ))],
        StdioFacts::new(
            StreamFact::new(
                CaptureRetention::Diagnostic,
                true,
                true,
                20,
                20,
                Some(stdout_head),
                Some(stdout_tail),
            ),
            StreamFact::undrained(),
        ),
        crate::EvidenceRetention::Always,
        Vec::new(),
        crate::CleanupOutcome::Removed,
        crate::SecretDeliveryProvenance::default(),
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        giwri_domain::ObservationDuration::from_millis(10),
    );
    let generated = CanonicalJson::parse(&result.to_canonical_bytes()).expect("valid result body");
    let mut members = generated
        .members()
        .expect("the result body is an object")
        .iter()
        .filter(|(name, _)| name != "schema" && name != "harvested")
        .cloned()
        .collect::<Vec<_>>();
    members.push(member(
        "harvested",
        CanonicalJson::array([CanonicalJson::object_of_distinct_members(vec![
            member("change", text("added")),
            member("kind", text("file")),
            member("path", text("/dist/report.txt")),
            member("scope", text("/dist")),
            member("value", text(&harvested)),
        ])]),
    ));
    let bytes = body(members);

    assert_eq!(
        decode_body(&content, id, WakingResult::DOMAIN, &bytes)
            .expect("the complete terminal body validates before projection"),
        vec![candidate, stdout_head, stdout_tail, harvested]
    );
}

#[test]
fn activation_resolution_projects_slot_values_and_refuses_malformed_or_unclaimed_body() {
    let (_root, content) = local_store();
    let id = RecordId::generate(RecordKind::ActivationResolution);
    let activation = ActivationId::generate();
    let first = digest(DigestDomain::FileContent, b"first slot");
    let second = digest(DigestDomain::Tree, b"second slot");
    let resolution = ActivationResolution::new(
        id,
        activation,
        crate::Basis::Waking(giwri_domain::WakingId::generate()),
        vec![
            SlotCandidate::new(
                Name::new("report").expect("a slot name"),
                SlotKind::File,
                first,
            ),
            SlotCandidate::new(
                Name::new("tree").expect("a slot name"),
                SlotKind::Tree,
                second,
            ),
        ],
    );
    let bytes = resolution.to_canonical_bytes();

    assert_eq!(
        decode_body(&content, id, ActivationResolution::DOMAIN, &bytes)
            .expect("all recorded slots decode as content references"),
        vec![first, second]
    );

    let canonical = CanonicalJson::parse(&bytes).expect("valid resolution body");
    let mut unknown_members = canonical
        .members()
        .expect("the resolution body is an object")
        .iter()
        .filter(|(name, _)| name != "schema")
        .cloned()
        .collect::<Vec<_>>();
    unknown_members.push(member("future", CanonicalJson::boolean(true)));
    let unclaimed = body(unknown_members);
    assert!(matches!(
        decode_body(&content, id, ActivationResolution::DOMAIN, &unclaimed),
        Err(LocalCasReclamationError::MalformedRecordBody { .. })
    ));

    for malformed_slots in [
        CanonicalJson::object_of_distinct_members(vec![member("not a slot name", text(&first))]),
        CanonicalJson::object_of_distinct_members(vec![member(
            "report",
            text("not-a-content-digest"),
        )]),
        CanonicalJson::object_of_distinct_members(vec![member(
            "report",
            CanonicalJson::boolean(true),
        )]),
    ] {
        let mut malformed_members = canonical
            .members()
            .expect("the resolution body is an object")
            .iter()
            .filter(|(name, _)| name != "schema" && name != "slot")
            .cloned()
            .collect::<Vec<_>>();
        malformed_members.push(member("slot", malformed_slots));
        let malformed = body(malformed_members);
        assert!(matches!(
            decode_body(&content, id, ActivationResolution::DOMAIN, &malformed),
            Err(LocalCasReclamationError::MalformedRecordBody { .. })
        ));
    }
}

#[test]
fn malformed_history_body_is_refused_instead_of_becoming_an_empty_reference_set() {
    let (_root, content) = local_store();
    let id = RecordId::generate(RecordKind::Grimoire);

    let error = decode_body(
        &content,
        id,
        DigestDomain::HistoryGrimoire,
        b"not canonical history",
    )
    .expect_err("a malformed historical authority body cannot be skipped");

    assert!(matches!(
        error,
        LocalCasReclamationError::MalformedRecordBody {
            kind: RecordKind::Grimoire,
            ..
        }
    ));
}

#[test]
fn history_record_variants_decode_with_only_the_revision_snapshot_as_a_cas_edge() {
    let (_root, content) = local_store();

    let history_authority = authority();
    let grimoire_id = giwri_history::GrimoireId::generate();
    let revision_id = RitualRevisionId::generate();
    let snapshot = digest(DigestDomain::DefinitionText, b"revision document snapshot");
    let normalized = NormalizedDomains::new(
        "fixture",
        digest(DigestDomain::NormalizedDefinition, b"normalized ritual"),
        None,
        None,
    )
    .expect("normalized identity digests use their own domains");
    let revision = RitualRevision::new(
        revision_id,
        grimoire_id,
        Ancestry::Root,
        snapshot,
        normalized,
        SchemaVersion::new("0.1.0").expect("a valid schema version"),
        history_authority.clone(),
        None,
        None,
    )
    .expect("a valid revision body");
    let history_records = [
        HistoryRecord::Grimoire(Grimoire::new(grimoire_id, history_authority.clone(), None)),
        HistoryRecord::RitualRevision(revision.clone()),
        HistoryRecord::TetherResolution(TetherResolution::new(
            giwri_history::TetherResolutionId::generate(),
            revision_id,
            ParentSet::assert("fixture", vec![RitualRevisionId::generate()])
                .expect("a nonempty parent set"),
            history_authority.clone(),
        )),
        HistoryRecord::Bloodline(Bloodline::new(
            BloodlineId::generate(),
            grimoire_id,
            HistoryName::new("fixture", "stable").expect("a valid history name"),
            history_authority.clone(),
        )),
        HistoryRecord::BloodlineAdvance(BloodlineAdvance::new(
            giwri_history::BloodlineAdvanceId::generate(),
            BloodlineId::generate(),
            revision_id,
            ObservedFrontier::first_selection(),
            history_authority.clone(),
        )),
        HistoryRecord::GrimoireDerivation(GrimoireDerivation::new(
            giwri_history::GrimoireDerivationId::generate(),
            revision_id,
            RitualRevisionId::generate(),
            history_authority,
        )),
    ];
    for history in history_records {
        let expected = match &history {
            HistoryRecord::RitualRevision(body) => vec![body.document_snapshot()],
            HistoryRecord::Grimoire(_)
            | HistoryRecord::TetherResolution(_)
            | HistoryRecord::Bloodline(_)
            | HistoryRecord::BloodlineAdvance(_)
            | HistoryRecord::GrimoireDerivation(_) => Vec::new(),
        };
        let bytes = history
            .to_canonical_bytes()
            .expect("the history body encodes canonically");
        assert_eq!(
            decode_body(&content, history.id(), history.digest_domain(), &bytes)
                .expect("each history variant decodes through HistoryRecord"),
            expected,
            "typed direct edges for {}",
            history.id().kind()
        );
    }
}

#[test]
fn provenance_decoders_ignore_record_identity_edges() {
    let (_root, content) = local_store();
    let graph_instance = RecordId::generate(RecordKind::GraphInstance);
    let continuation = ExecutionContinuationRecord::root(
        RecordId::generate(RecordKind::ExecutionContinuation),
        graph_instance,
    )
    .expect("a root continuation with its GraphInstance identity");
    assert_no_references(
        &content,
        continuation.id(),
        ExecutionContinuationRecord::DOMAIN,
        &continuation.to_canonical_bytes(),
    );

    let activation = ActivationId::generate();
    let continuation_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let activation_record_id = RecordId::new(RecordKind::Activation, activation.as_uuid())
        .expect("the ActivationId is a UUIDv7 record identity");
    let activation_body = crate::ActivationRecord::admitted(
        activation_record_id,
        continuation_id,
        "build".parse::<Name>().unwrap(),
        RecordId::generate(RecordKind::AdmissionDecision),
        None,
        crate::record_encoding::current_timestamp(),
    )
    .unwrap()
    .to_canonical_bytes();
    assert_no_references(
        &content,
        activation_record_id,
        crate::ActivationRecord::DOMAIN,
        &activation_body,
    );
}

/// A preserved provider input is retained evidence on either outcome: a
/// success and a refusal each keep the exact bytes the provider was handed,
/// and a tree-domain input is returned for the walk to descend.
#[test]
fn a_runtime_result_keeps_its_provider_input_on_either_outcome() {
    let (_root, content) = local_store();
    let resolution = RecordId::generate(RecordKind::RuntimeResolution);
    let observed = ObservationTimestamp::new(1_724_700_001_000, ClockQuality::Synchronized);
    let file = digest(DigestDomain::FileContent, b"rendered expression");
    let tree = digest(DigestDomain::Tree, b"captured environment");

    let refused = crate::RuntimeResolutionResult::failed(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        resolution,
        crate::ProviderRefusal::new(
            Name::new("unrealized").expect("a valid provider refusal code"),
            crate::ProviderFacts::none(),
        )
        .given(file),
        observed,
    );
    assert_eq!(
        decode_body(
            &content,
            refused.id(),
            crate::RuntimeResolutionResult::DOMAIN,
            &refused.to_canonical_bytes()
        )
        .expect("a refusal decodes"),
        vec![file]
    );

    let resolved = crate::RuntimeResolutionResult::resolved(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        resolution,
        crate::RealizationFacts::of(
            &crate::runtime_fixture::WholeTreeRuntime::exactly("sha256:aaa", "/held").given(tree),
        ),
        observed,
    );
    assert_eq!(
        decode_body(
            &content,
            resolved.id(),
            crate::RuntimeResolutionResult::DOMAIN,
            &resolved.to_canonical_bytes()
        )
        .expect("a success decodes"),
        vec![tree]
    );
}

#[test]
fn runtime_resolution_and_result_decoders_ignore_identity_digests() {
    let (_root, content) = local_store();
    let runtime_resolution_id = RecordId::generate(RecordKind::RuntimeResolution);
    let runtime_resolution = body(vec![
        member(
            "authorized_at",
            timestamp_value(ObservationTimestamp::new(
                1_724_700_000_000,
                ClockQuality::Synchronized,
            )),
        ),
        member("continuation", text(&ExecutionContinuationId::generate())),
        member("executor", text(&ExecutorInstanceId::generate())),
        member("id", text(&runtime_resolution_id)),
        member("provider", text("container")),
        member("runtime", text("build")),
        member(
            "runtime_definition",
            text(&digest(
                DigestDomain::RuntimeDefinition,
                b"runtime identity",
            )),
        ),
    ]);
    assert_no_references(
        &content,
        runtime_resolution_id,
        crate::RuntimeResolution::DOMAIN,
        &runtime_resolution,
    );

    let result_id = RecordId::generate(RecordKind::RuntimeResolutionResult);
    let refused = crate::RuntimeResolutionResult::failed(
        result_id,
        runtime_resolution_id,
        crate::ProviderRefusal::new(
            Name::new("unavailable").expect("a valid provider refusal code"),
            crate::ProviderFacts::none(),
        ),
        ObservationTimestamp::new(1_724_700_001_000, ClockQuality::Synchronized),
    );
    assert_no_references(
        &content,
        result_id,
        crate::RuntimeResolutionResult::DOMAIN,
        &refused.to_canonical_bytes(),
    );
}

#[test]
fn waking_record_decoder_validates_its_projection_without_cas_edges() {
    let (_root, content) = local_store();
    let result_id = RecordId::generate(RecordKind::RuntimeResolutionResult);
    let waking_id = WakingId::generate();
    let waking_record_id = RecordId::generate(RecordKind::Waking);
    let ceilings = crate::EffectiveResourceCeilings::sandboxed(std::time::Duration::from_secs(60));
    let envelope = crate::EnvelopeSummary::new(Vec::new(), NetworkAuthority::Denied, ceilings);
    let waking_body = body_with_schema(
        crate::WAKING_RECORD_SCHEMA,
        vec![
            member("activation", text(&ActivationId::generate())),
            member("ambiguous_retry", text(AmbiguousRetry::Safe.keyword())),
            member("attempt_ordinal", CanonicalJson::integer(0)),
            member(
                "authorized_at",
                timestamp_value(ObservationTimestamp::new(
                    1_724_700_000_000,
                    ClockQuality::Synchronized,
                )),
            ),
            member("continuation", text(&ExecutionContinuationId::generate())),
            member("effective_gid", CanonicalJson::integer(0)),
            member("effective_uid", CanonicalJson::integer(0)),
            member(
                "environment",
                CanonicalJson::object_of_distinct_members(Vec::new()),
            ),
            member("envelope", envelope.to_canonical_value()),
            member("executor", text(&ExecutorInstanceId::generate())),
            member("id", text(&waking_record_id)),
            member(
                "resolved_input_set",
                text(&RecordId::generate(RecordKind::ResolvedInputSet)),
            ),
            member("reuse", text("miss")),
            member("reuse_policy", text(ReusePolicy::Never.keyword())),
            member("runtime_resolution_result", text(&result_id)),
            member(
                "sandbox",
                text(giwri_sandbox::SandboxKind::Unsandboxed.keyword()),
            ),
            member("summon", text("build")),
            member("waking", text(&waking_id)),
        ],
    );
    assert_no_references(
        &content,
        waking_record_id,
        crate::Waking::DOMAIN,
        &waking_body,
    );
}

#[test]
fn boundary_and_reuse_record_decoders_have_no_cas_payload_edges() {
    let (_root, content) = local_store();
    let disposition = crate::TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        ActivationId::generate(),
        giwri_grammar::Disposition::Cancelled,
    );
    assert_no_references(
        &content,
        disposition.id(),
        crate::TerminalDisposition::DOMAIN,
        &disposition.to_canonical_bytes(),
    );

    let failure_activation = ActivationId::generate();
    let failure_authority = AuthorityContext::new(
        ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
        PrincipalCandidates::none().select(),
        InvocationCause::Boundary {
            continuation: ExecutionContinuationId::generate(),
            activation: failure_activation,
        },
        giwri_domain::ProjectId::generate(),
    );
    let failure = crate::BoundaryFailure::new(
        RecordId::generate(RecordKind::BoundaryFailure),
        failure_activation,
        crate::BoundaryCrossing::Capture,
        "ritual.toml",
        "fixture refusal",
        Vec::new(),
        failure_authority,
    );
    assert_no_references(
        &content,
        failure.id(),
        crate::BoundaryFailure::DOMAIN,
        &failure
            .to_canonical_bytes()
            .expect("authority envelope encodes"),
    );

    let reuse = crate::ReuseDecision::new(
        RecordId::generate(RecordKind::ReuseDecision),
        ActivationId::generate(),
        None,
        crate::ReuseAnswer::Miss {
            reason: crate::MissReason::WeakRuntimeIdentity,
        },
    );
    assert_no_references(
        &content,
        reuse.id(),
        crate::ReuseDecision::DOMAIN,
        &reuse.to_canonical_bytes(),
    );
}

#[test]
fn unsupported_families_and_decoder_fallback_guards_fail_closed() {
    let (_root, content) = local_store();
    let unsupported = [
        RecordKind::Promotion,
        RecordKind::Interment,
        RecordKind::Resurrection,
    ];
    for kind in unsupported {
        let error = decode_record_references(
            &content,
            RegisteredRecord::new(
                RecordId::generate(kind),
                digest(DigestDomain::FileContent, b"unused unsupported body"),
            ),
        )
        .expect_err("an undecoded admitted family blocks reclamation");
        assert!(
            matches!(error, LocalCasReclamationError::UnsupportedRecordFamily(found) if found == kind),
            "{kind}: {error}"
        );
    }

    // The 0.6 families are decoded by their owning decoders, so a body
    // that is not one is refused as malformed, never skipped.
    for (kind, domain, body) in [
        (
            RecordKind::AdmissionDecision,
            DigestDomain::AdmissionDecision,
            &b"not a decision"[..],
        ),
        (
            RecordKind::Exhaustion,
            DigestDomain::Exhaustion,
            b"not an exhaustion",
        ),
        (
            RecordKind::GroupStop,
            DigestDomain::GroupStop,
            b"not a group stop",
        ),
    ] {
        let stored = content
            .preserve(domain, body)
            .expect("stores a malformed body");
        let error = decode_record_references(
            &content,
            RegisteredRecord::new(RecordId::generate(kind), stored.digest()),
        )
        .expect_err("a malformed 0.6 body blocks reclamation");
        assert!(
            matches!(error, LocalCasReclamationError::MalformedRecordBody { kind: found, .. } if found == kind),
            "{kind}: {error}"
        );
    }

    let id = RecordId::generate(RecordKind::GraphInstance);
    for error in [
        super::decode_typed_body(id, RecordKind::Promotion, &[]).expect_err("unsupported family"),
        super::decode_provenance(RecordKind::ResolvedInputSet, &[])
            .expect_err("provenance fallback guard"),
        super::decode_inputs(RecordKind::Activation, &[]).expect_err("input fallback guard"),
        super::decode_execution(RecordKind::GraphInstance, &[])
            .expect_err("execution fallback guard"),
        super::decode_boundary(RecordKind::GraphInstance, &[])
            .expect_err("boundary fallback guard"),
        super::decode_consumer_control(RecordKind::GraphInstance, &[])
            .expect_err("consumer-control fallback guard"),
    ] {
        assert!(matches!(
            error,
            LocalCasReclamationError::UnsupportedRecordFamily(_)
        ));
    }
}

#[test]
fn publish_attempt_roots_source_preserved_pre_state_and_merged_result() {
    let (_cas_root, content) = local_store();
    let project_root = TempDir::new().expect("an isolated publishing project");
    let destination = TempDir::new().expect("an external destination");
    std::fs::write(
        destination.path().join("destination.txt"),
        b"external state",
    )
    .expect("writes destination state");
    let source_file = content
        .preserve(DigestDomain::FileContent, b"source addition")
        .expect("preserves the source file");
    let source_tree_record =
        TreeRecord::new([
            TreeEntry::new("source.txt", TreeEntryKind::File, source_file.digest())
                .expect("a valid source leaf"),
        ])
        .expect("a valid source tree");
    let source_tree = content
        .preserve_tree(&source_tree_record, &[source_file])
        .expect("preserves the source tree")
        .digest();
    let base = content
        .preserve_tree(&TreeRecord::new([]).expect("an empty base tree"), &[])
        .expect("preserves the base tree")
        .digest();
    let cache = crate::MaterializationCache::under(project_root.path());
    let registry = MemoryRecordRegistry::new();
    let outcome = crate::publish_merge(
        crate::Displacement {
            source_tree: &source_tree,
            base: Some(&base),
            destination: destination.path(),
            project_root: project_root.path(),
        },
        authority(),
        &content,
        &cache,
        &registry,
    )
    .expect("independent source and destination additions merge");
    let attempt = outcome.record();
    let pre_state = attempt
        .preserved_pre_state()
        .expect("the previous destination state is preserved");
    let merged = attempt
        .merged_result()
        .expect("the resolved merge result is preserved");

    assert_eq!(
        decode_body(
            &content,
            attempt.id(),
            crate::PublishAttempt::DOMAIN,
            &attempt
                .to_canonical_bytes()
                .expect("the publish authority envelope encodes"),
        )
        .expect("the publish record decodes"),
        vec![source_tree, pre_state, merged]
    );
}

#[test]
fn stdio_fragment_roots_both_stream_heads_and_diagnostic_tails() {
    let (_root, content) = local_store();
    let refs = [
        digest(DigestDomain::FileContent, b"stdout head"),
        digest(DigestDomain::FileContent, b"stdout tail"),
        digest(DigestDomain::FileContent, b"stderr head"),
        digest(DigestDomain::FileContent, b"stderr tail"),
    ];
    let facts = StdioFacts::new(
        StreamFact::new(
            CaptureRetention::Diagnostic,
            true,
            true,
            20,
            20,
            Some(refs[0]),
            Some(refs[1]),
        ),
        StreamFact::new(
            CaptureRetention::Diagnostic,
            true,
            true,
            20,
            20,
            Some(refs[2]),
            Some(refs[3]),
        ),
    );
    let fragment = StdioFragment::new(
        RecordId::generate(RecordKind::StdioFragment),
        WakingId::generate(),
        &facts,
    );

    assert_eq!(
        decode_body(
            &content,
            fragment.id(),
            StdioFragment::DOMAIN,
            &fragment.to_canonical_bytes(),
        )
        .expect("an incomplete stream fragment is valid"),
        refs
    );
}

#[test]
fn admitted_record_body_identity_and_digest_domain_are_both_checked() {
    let (_root, content) = local_store();
    let instance = graph_instance(GraphInstanceSource::ExternalLocalPath(
        std::path::PathBuf::from("/external/ritual.toml"),
    ));
    let preserved = content
        .preserve(GraphInstanceRecord::DOMAIN, &instance.to_canonical_bytes())
        .expect("preserves the graph instance body");
    let mismatched_id = RecordId::generate(RecordKind::GraphInstance);
    let identity_error = decode_record_references(
        &content,
        RegisteredRecord::new(mismatched_id, preserved.digest()),
    )
    .expect_err("an admitted key cannot disagree with its body identity");
    assert!(matches!(
        identity_error,
        LocalCasReclamationError::BodyIdentityMismatch { admission, body }
            if admission == mismatched_id && body == instance.id()
    ));

    let wrong_domain = digest(DigestDomain::FileContent, b"wrong record body domain");
    let domain_error =
        decode_record_references(&content, RegisteredRecord::new(instance.id(), wrong_domain))
            .expect_err("a record family cannot be admitted under an unrelated digest domain");
    assert!(matches!(
        domain_error,
        LocalCasReclamationError::BodyDomainMismatch {
            record,
            expected: GraphInstanceRecord::DOMAIN,
            actual: DigestDomain::FileContent,
        } if record == instance.id()
    ));
}

#[test]
fn every_record_family_refuses_malformed_bodies_at_its_typed_decoder() {
    let supported = [
        RecordKind::Grimoire,
        RecordKind::RitualRevision,
        RecordKind::TetherResolution,
        RecordKind::Bloodline,
        RecordKind::BloodlineAdvance,
        RecordKind::GrimoireDerivation,
        RecordKind::GraphInstance,
        RecordKind::InvocationValues,
        RecordKind::LoopVisit,
        RecordKind::ExecutionContinuation,
        RecordKind::Activation,
        RecordKind::ResolvedInputSet,
        RecordKind::RuntimeResolution,
        RecordKind::RuntimeResolutionResult,
        RecordKind::Waking,
        RecordKind::WakingResult,
        RecordKind::ActivationResolution,
        RecordKind::TerminalDisposition,
        RecordKind::Capture,
        RecordKind::PublishAttempt,
        RecordKind::BoundaryFailure,
        RecordKind::StdioFragment,
        RecordKind::ReuseDecision,
        RecordKind::AdmissionDecision,
        RecordKind::Exhaustion,
        RecordKind::GroupStop,
        RecordKind::ExpansionInstance,
        RecordKind::MappedOccurrence,
        RecordKind::GatherResolution,
    ];

    for kind in supported {
        let id = RecordId::generate(kind);
        assert!(
            decode_typed_body(id, kind, b"{").is_err(),
            "{kind:?} must reject malformed bytes through its owning decoder"
        );
    }

    for kind in [
        RecordKind::Promotion,
        RecordKind::Interment,
        RecordKind::Resurrection,
    ] {
        let id = RecordId::generate(kind);
        assert!(matches!(
            decode_typed_body(id, kind, b"{}"),
            Err(LocalCasReclamationError::UnsupportedRecordFamily(actual)) if actual == kind
        ));
    }
}

/// An expansion keeps its collection, a Gather keeps the population and the
/// directory it delivers, and an occurrence names no payload.
#[test]
fn mapped_families_keep_the_payloads_they_name() {
    let id = RecordId::generate;
    let owner = id(RecordKind::ExecutionContinuation);
    let key = |consumer: &str, anchor| {
        crate::AdmissionRecordKey::new(
            owner,
            giwri_grammar::Name::new(consumer).unwrap(),
            Vec::new(),
            vec![anchor],
        )
        .unwrap()
    };
    let observed_at = crate::record_encoding::current_timestamp();
    let collection = digest(DigestDomain::CollectionValue, b"[]");
    let instance = crate::ExpansionInstanceRecord::new(
        id(RecordKind::ExpansionInstance),
        crate::ExpansionInstanceParts {
            owner,
            key: key("site", id(RecordKind::Activation)),
            collection,
            provenance: id(RecordKind::ActivationResolution),
            result: crate::ExpansionResult::Resolved(Vec::new()),
            observed_at,
        },
    )
    .unwrap();
    let occurrence = crate::MappedOccurrenceRecord::new(
        id(RecordKind::MappedOccurrence),
        owner,
        instance.id(),
        0,
        "a".to_owned(),
    )
    .unwrap();
    let population = digest(DigestDomain::GatherPopulation, b"population");
    let delivery = digest(DigestDomain::Tree, b"tree");
    let gather = crate::GatherResolutionRecord::new(
        id(RecordKind::GatherResolution),
        crate::GatherResolutionParts {
            owner,
            key: key("gather", instance.id()),
            population,
            delivery,
            outcomes: Vec::new(),
            members: Vec::new(),
            observed_at,
        },
    )
    .unwrap();
    for (id, bytes, kept) in [
        (
            instance.id(),
            instance.to_canonical_bytes(),
            vec![collection],
        ),
        (occurrence.id(), occurrence.to_canonical_bytes(), Vec::new()),
        (
            gather.id(),
            gather.to_canonical_bytes(),
            vec![population, delivery],
        ),
    ] {
        assert_eq!(
            decode_typed_body(id, id.kind(), &bytes).unwrap(),
            (id, kept)
        );
    }
    assert!(decode_mapped(RecordKind::Waking, b"{}").is_err());
}
