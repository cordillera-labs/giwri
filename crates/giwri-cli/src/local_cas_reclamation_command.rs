//! `giwri reclaim objects plan|apply`: reclaim local CAS residue unreachable
//! from admitted record history.
//!
//! Planning never creates project state. Applying recomputes reachability while
//! holding the durable registry's exclusive metadata handle, and keeps that
//! handle and its shared index open until removal is complete.

use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::EnginePrivateRoot;
use giwri_engine::{
    LocalCasReclamationCandidate, LocalCasReclamationError, LocalCasReclamationPlan, ProjectAnchor,
    apply_local_cas_reclamation, plan_local_cas_reclamation,
};
use giwri_store::{
    ContentIndex, ContentStore, DurabilityObservation, DurableContentIndex, DurableRecordRegistry,
    LocalObjectStore, MemoryObjectStore, MemoryRecordRegistry, REGISTRY_HELD_ELSEWHERE,
    RecordRegistry,
};
use serde::Serialize;
use std::path::Path;
use std::sync::Arc;

/// Which form of local-object reclamation the invocation asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Form {
    /// Compute a complete read-only reachability plan.
    Plan,
    /// Recompute reachability and remove unreachable local objects.
    Apply,
}

/// One object the current history snapshot does not reach.
#[derive(Debug, Serialize)]
struct CandidatePayload {
    digest: String,
    payload_bytes: u64,
}

/// Machine and human report for the two forms. Optional fields make the
/// operation-specific measures explicit: a plan reports candidates, while an
/// apply reports objects actually removed. Byte values always mean stored
/// payload lengths, never allocated filesystem space or I/O.
#[derive(Debug, Serialize)]
struct Payload {
    form: Form,
    record_count: usize,
    object_count: usize,
    reachable_count: Option<usize>,
    candidates: Vec<CandidatePayload>,
    candidate_payload_bytes: Option<u64>,
    removed_count: Option<usize>,
    removed_payload_bytes: Option<u64>,
}

/// Runs against a project already held by the caller.
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    form: Form,
) -> Result<String, GiwriError> {
    let root = anchored.descriptor_path();
    let engine_state = root.join(EnginePrivateRoot::giwri_state().location().as_str());
    if !engine_state_present(anchored.path(), std::fs::symlink_metadata(&engine_state))? {
        return Ok(render(json, Payload::empty(form)));
    }
    let objects =
        LocalObjectStore::open_existing(&root).map_err(|error| storage(anchored.path(), &error))?;
    let Some(objects) = objects else {
        // A missing object layout is empty only when no admitted history needs
        // it. Read the existing registry, if any, without creating the index or
        // object store; retained history with missing CAS state must fail closed.
        let payload = empty_or_missing_payload(anchored.path(), &root, form)?;
        return Ok(render(json, payload));
    };

    let payload = match form {
        Form::Plan => plan_existing(anchored.path(), &root, objects)?,
        Form::Apply => apply_existing(anchored.path(), &root, objects)?,
    };

    Ok(crate::execute::render_success(
        json,
        Vec::new(),
        payload,
        render_summary,
    ))
}

/// Interprets the non-creating `.giwri` lookup and maps errors at the same
/// project boundary as other local-store failures. Taking the lookup result
/// keeps the filesystem decision independently testable without relying on
/// host permissions to produce a non-`NotFound` error.
fn engine_state_present(
    project_root: &Path,
    metadata: std::io::Result<std::fs::Metadata>,
) -> Result<bool, GiwriError> {
    match metadata {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(storage_io(project_root, &error)),
    }
}

fn empty_or_missing_payload(
    located: &Path,
    root: &Path,
    form: Form,
) -> Result<Payload, GiwriError> {
    let Some(index) =
        DurableContentIndex::open_existing(root).map_err(|error| storage(located, &error))?
    else {
        return Ok(Payload::empty(form));
    };
    let index = Arc::new(index);
    let observation = DurabilityObservation::unobserved();
    // Enumeration does not ask the provider for record bodies. This inert
    // in-memory content adapter satisfies the registry's body-checking seam
    // without creating or pretending to open the absent local object layout.
    let bodies = Arc::new(ContentStore::new(MemoryObjectStore::new()));
    let registry =
        DurableRecordRegistry::observed_by_with_content_index(bodies, observation, index.as_ref());
    empty_payload_for_admissions(located, form, registry.enumerate(None))
}

fn empty_payload_for_admissions(
    located: &Path,
    form: Form,
    admissions: Result<Vec<giwri_store::RegisteredRecord>, giwri_store::StoreError>,
) -> Result<Payload, GiwriError> {
    let admissions = admissions.map_err(|error| storage(located, &error))?;
    if !admissions.is_empty() {
        return Err(refusal_detail(
            located,
            &format!(
                "the local object layout is absent but {} admitted record(s) remain",
                admissions.len()
            ),
        ));
    }
    Ok(Payload::empty(form))
}

impl Payload {
    fn empty(form: Form) -> Self {
        match form {
            Form::Plan => Self {
                form: Form::Plan,
                record_count: 0,
                object_count: 0,
                reachable_count: Some(0),
                candidates: Vec::new(),
                candidate_payload_bytes: Some(0),
                removed_count: None,
                removed_payload_bytes: None,
            },
            Form::Apply => Self {
                form: Form::Apply,
                record_count: 0,
                object_count: 0,
                reachable_count: None,
                candidates: Vec::new(),
                candidate_payload_bytes: None,
                removed_count: Some(0),
                removed_payload_bytes: Some(0),
            },
        }
    }
}

fn plan_existing(
    located: &Path,
    root: &Path,
    objects: LocalObjectStore,
) -> Result<Payload, GiwriError> {
    let observation = DurabilityObservation::unobserved();
    if let Some(index) =
        DurableContentIndex::open_existing(root).map_err(|error| storage(located, &error))?
    {
        let index = Arc::new(index);
        let content = Arc::new(
            ContentStore::observed_by(objects, observation.clone())
                .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
        );
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            content.clone(),
            observation,
            index.as_ref(),
        );
        let plan = plan_local_cas_reclamation(&content, &registry)
            .map_err(|error| refusal(located, &error))?;
        Ok(plan_payload(&plan))
    } else {
        // No metadata database means no durable admissions. This read-only
        // path deliberately uses memory rather than creating that database.
        let content = ContentStore::observed_by(objects, observation);
        let registry = MemoryRecordRegistry::new();
        let plan = plan_local_cas_reclamation(&content, &registry)
            .map_err(|error| refusal(located, &error))?;
        Ok(plan_payload(&plan))
    }
}

fn plan_payload(plan: &LocalCasReclamationPlan) -> Payload {
    Payload {
        form: Form::Plan,
        record_count: plan.record_count(),
        object_count: plan.object_count(),
        reachable_count: Some(plan.reachable_count()),
        candidates: candidates_payload(plan.candidates()),
        candidate_payload_bytes: Some(plan.candidate_payload_bytes()),
        removed_count: None,
        removed_payload_bytes: None,
    }
}

fn apply_existing(
    located: &Path,
    root: &Path,
    objects: LocalObjectStore,
) -> Result<Payload, GiwriError> {
    let observation = DurabilityObservation::unobserved();
    let index =
        match DurableContentIndex::open_existing(root).map_err(|error| storage(located, &error))? {
            Some(index) => index,
            None => DurableContentIndex::create(root).map_err(|error| storage(located, &error))?,
        };
    let index = Arc::new(index);
    let content = Arc::new(
        ContentStore::observed_by(objects, observation.clone())
            .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
    );
    let mut registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );

    // `registry`, `index`, and the attached content store all stay alive until
    // the collector has discarded index entries and removed the objects.
    let report = apply_local_cas_reclamation(&content, &mut registry, index.as_ref())
        .map_err(|error| refusal(located, &error))?;
    Ok(Payload {
        form: Form::Apply,
        record_count: report.record_count(),
        object_count: report.object_count(),
        reachable_count: None,
        candidates: Vec::new(),
        candidate_payload_bytes: None,
        removed_count: Some(report.removed_count()),
        removed_payload_bytes: Some(report.removed_payload_bytes()),
    })
}

fn candidates_payload(candidates: &[LocalCasReclamationCandidate]) -> Vec<CandidatePayload> {
    candidates
        .iter()
        .map(|candidate| CandidatePayload {
            digest: candidate.digest().to_string(),
            payload_bytes: candidate.payload_bytes(),
        })
        .collect()
}

fn storage(project_root: &Path, error: &giwri_store::StoreError) -> GiwriError {
    let message = error.to_string();
    if message.contains(REGISTRY_HELD_ELSEWHERE) {
        GiwriError::from(ExecError::new(
            "the project record registry",
            ExecErrorKind::RegistryBusy(message),
        ))
    } else {
        GiwriError::from(ExecError::new(
            project_root.display().to_string(),
            ExecErrorKind::Storage(message),
        ))
    }
}

fn refusal(project_root: &Path, error: &LocalCasReclamationError) -> GiwriError {
    refusal_detail(project_root, &error.to_string())
}

fn refusal_detail(project_root: &Path, detail: &str) -> GiwriError {
    GiwriError::from(ExecError::new(
        project_root.display().to_string(),
        ExecErrorKind::ReclaimObjectsRefused(detail.to_owned()),
    ))
}

fn storage_io(project_root: &Path, error: &std::io::Error) -> GiwriError {
    GiwriError::from(ExecError::new(
        project_root.display().to_string(),
        ExecErrorKind::Storage(error.to_string()),
    ))
}

fn render(json: bool, payload: Payload) -> String {
    crate::execute::render_success(json, Vec::new(), payload, render_summary)
}

fn render_summary(payload: &Payload) -> String {
    match payload.form {
        Form::Plan => format!(
            "{} admitted records; {} local objects; {} reachable; {} unreachable candidates ({} payload bytes)",
            payload.record_count,
            payload.object_count,
            payload.reachable_count.unwrap_or_default(),
            payload.candidates.len(),
            payload.candidate_payload_bytes.unwrap_or_default(),
        ),
        Form::Apply => format!(
            "{} admitted records; {} local objects examined; removed {} objects ({} payload bytes)",
            payload.record_count,
            payload.object_count,
            payload.removed_count.unwrap_or_default(),
            payload.removed_payload_bytes.unwrap_or_default(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_code::code;
    use giwri_domain::{DigestDomain, RecordId, RecordKind};
    use giwri_store::{
        ContentDescriptor, DurableContentIndex, PreservedContent, RecordTransaction, StoreError,
        StoreErrorKind,
    };
    use std::fs;

    fn project() -> (tempfile::TempDir, ProjectAnchor) {
        let root = tempfile::tempdir().expect("creates a project fixture");
        fs::write(root.path().join("giwri.toml"), "").expect("initializes the project");
        let anchored = crate::project_resolution::anchor_project(root.path())
            .expect("anchors the initialized project");
        (root, anchored)
    }

    fn persist_malformed_admission(root: &Path, kind: RecordKind, domain: DigestDomain) {
        use giwri_store::DurableRecordRegistry;

        let index = Arc::new(DurableContentIndex::create(root).expect("creates the record index"));
        let content = Arc::new(
            ContentStore::new(LocalObjectStore::create(root).expect("creates the local CAS"))
                .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>),
        );
        let body = content
            .preserve(domain, b"not a canonical typed record body")
            .expect("stores the malformed fixture bytes");
        let registry = DurableRecordRegistry::observed_by_with_content_index(
            Arc::clone(&content) as Arc<dyn PreservedContent>,
            DurabilityObservation::unobserved(),
            index.as_ref(),
        );
        let mut transaction = registry.begin().expect("starts an admission transaction");
        transaction
            .admit(RecordId::generate(kind), body)
            .expect("admits the matching identity and body domain");
        transaction.finalize().expect("publishes the admission");
    }

    fn preserve_indexed_file(root: &Path, bytes: &[u8]) -> giwri_domain::ContentDigest {
        let index = Arc::new(DurableContentIndex::create(root).expect("creates the index"));
        let content = ContentStore::new(
            LocalObjectStore::create(root).expect("creates the local object store"),
        )
        .with_index(Arc::clone(&index) as Arc<dyn ContentIndex>);
        let digest = content
            .preserve(DigestDomain::FileContent, bytes)
            .expect("preserves an indexed file")
            .digest();
        drop(content);
        drop(index);
        digest
    }

    #[test]
    fn human_plan_and_apply_summaries_use_payload_bytes_with_an_existing_index() {
        let (root, anchored) = project();
        let digest = preserve_indexed_file(root.path(), b"orphan");
        let index_path = root.path().join(".giwri/store/registry.giwri");
        assert!(index_path.is_file(), "the fixture starts with its index DB");

        let planned = run_anchored(false, &anchored, Form::Plan).expect("plans the local store");
        assert_eq!(
            planned,
            "0 admitted records; 1 local objects; 0 reachable; 1 unreachable candidates (6 payload bytes)"
        );
        let index = DurableContentIndex::open_existing(root.path())
            .expect("reopens the existing metadata DB")
            .expect("the index DB remains present");
        assert!(
            index
                .lookup(&ContentDescriptor::whole(digest).key())
                .expect("reads the candidate's index descriptor")
                .is_some()
        );
        drop(index);

        let applied = run_anchored(false, &anchored, Form::Apply).expect("applies the fresh plan");
        assert_eq!(
            applied,
            "0 admitted records; 1 local objects examined; removed 1 objects (6 payload bytes)"
        );
        let index = DurableContentIndex::open_existing(root.path())
            .expect("reopens the existing metadata DB")
            .expect("the index DB remains present");
        assert!(
            index
                .lookup(&ContentDescriptor::whole(digest).key())
                .expect("reads the discarded descriptor")
                .is_none()
        );
        drop(index);
        let objects = LocalObjectStore::open_existing(root.path())
            .expect("opens the existing object layout")
            .expect("the object layout remains present");
        assert_eq!(
            objects
                .stored_identities()
                .expect("enumerates remaining content"),
            [] as [giwri_domain::StorageObjectId; 0]
        );
    }

    #[test]
    fn empty_apply_summary_is_zero_and_does_not_create_engine_state() {
        let (root, anchored) = project();

        let summary = run_anchored(false, &anchored, Form::Apply)
            .expect("an absent local CAS has an empty apply result");

        assert_eq!(
            summary,
            "0 admitted records; 0 local objects examined; removed 0 objects (0 payload bytes)"
        );
        assert!(!root.path().join(".giwri").exists());
    }

    #[test]
    fn missing_object_layout_without_a_registry_is_empty_and_noncreating() {
        let (root, anchored) = project();
        fs::create_dir(root.path().join(".giwri")).expect("creates only the engine root");

        for (form, expected) in [
            (
                Form::Plan,
                "0 admitted records; 0 local objects; 0 reachable; 0 unreachable candidates (0 payload bytes)",
            ),
            (
                Form::Apply,
                "0 admitted records; 0 local objects examined; removed 0 objects (0 payload bytes)",
            ),
        ] {
            let summary = run_anchored(false, &anchored, form)
                .expect("no objects and no registered history are ordinary");
            assert_eq!(summary, expected);
        }

        assert!(!root.path().join(".giwri/store/registry.giwri").exists());
        assert!(!root.path().join(".giwri/store/objects").exists());
    }

    #[test]
    fn missing_object_layout_with_an_empty_existing_registry_is_still_empty() {
        let (root, anchored) = project();
        drop(DurableContentIndex::create(root.path()).expect("creates only the registry index"));
        assert!(!root.path().join(".giwri/store/objects").exists());

        for (form, expected) in [
            (
                Form::Plan,
                "0 admitted records; 0 local objects; 0 reachable; 0 unreachable candidates (0 payload bytes)",
            ),
            (
                Form::Apply,
                "0 admitted records; 0 local objects examined; removed 0 objects (0 payload bytes)",
            ),
        ] {
            assert_eq!(
                run_anchored(false, &anchored, form).expect("empty history is ordinary"),
                expected
            );
        }
        assert!(!root.path().join(".giwri/store/objects").exists());
    }

    #[test]
    fn storage_refusal_and_non_not_found_state_errors_keep_stable_codes() {
        let (root, _) = project();
        let ordinary = StoreError::new(
            "store/objects",
            StoreErrorKind::UnreadableObjectStore("injected storage failure".to_owned()),
        );
        let mapped = storage(root.path(), &ordinary);
        assert_eq!(code(&mapped), "unwritable_engine_substrate");
        assert!(mapped.to_string().contains("injected storage failure"));

        let busy = StoreError::new(
            "store/registry.giwri",
            StoreErrorKind::UnwritableRecordRegistry(REGISTRY_HELD_ELSEWHERE.to_owned()),
        );
        let mapped = storage(root.path(), &busy);
        assert_eq!(code(&mapped), "reclaim_registry_busy");
        assert!(mapped.to_string().contains(REGISTRY_HELD_ELSEWHERE));

        let refused = refusal(
            root.path(),
            &LocalCasReclamationError::UnsupportedRecordFamily(giwri_domain::RecordKind::Interment),
        );
        assert_eq!(code(&refused), "reclaim_objects_refused");
        assert!(refused.to_string().contains("interment"));

        let missing = refusal_detail(root.path(), "admitted history still needs its missing CAS");
        assert_eq!(code(&missing), "reclaim_objects_refused");
        assert!(
            missing
                .to_string()
                .contains("admitted history still needs its missing CAS")
        );

        let permission = std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "injected state lookup failure",
        );
        let mapped = engine_state_present(root.path(), Err(permission))
            .expect_err("non-NotFound lookup failures are surfaced");
        assert_eq!(code(&mapped), "unwritable_engine_substrate");
        assert!(mapped.to_string().contains("injected state lookup failure"));
        assert!(
            !engine_state_present(
                root.path(),
                Err(std::io::Error::from(std::io::ErrorKind::NotFound))
            )
            .expect("a missing engine root is ordinary")
        );
        assert!(
            engine_state_present(root.path(), fs::metadata(root.path()))
                .expect("a found engine root is present")
        );
    }

    #[test]
    fn malformed_object_layout_refusal_is_mapped_at_the_command_boundary() {
        let (root, anchored) = project();
        fs::create_dir(root.path().join(".giwri")).expect("creates the engine root");
        fs::write(root.path().join(".giwri/store"), b"not a directory")
            .expect("makes the object layout malformed");

        let error = run_anchored(false, &anchored, Form::Plan)
            .expect_err("a malformed local object layout is not an empty store");

        assert_eq!(code(&error), "unwritable_engine_substrate");
        assert!(error.to_string().contains("store"));
    }

    #[test]
    fn plan_refuses_malformed_admitted_bodies_with_and_without_an_existing_index() {
        let (indexed_root, indexed_anchor) = project();
        persist_malformed_admission(
            indexed_root.path(),
            RecordKind::GraphInstance,
            DigestDomain::GraphInstance,
        );
        let indexed_error = run_anchored(false, &indexed_anchor, Form::Plan)
            .expect_err("an existing registry's malformed body blocks planning");
        assert_eq!(code(&indexed_error), "reclaim_objects_refused");

        let (unindexed_root, unindexed_anchor) = project();
        let objects = LocalObjectStore::create(unindexed_root.path())
            .expect("creates an object layout without registry metadata");
        drop(objects);
        fs::write(
            unindexed_root
                .path()
                .join(".giwri/store/objects/not-a-physical-identity"),
            b"invalid inventory entry",
        )
        .expect("adds an invalid object identity");
        let unindexed_error = run_anchored(false, &unindexed_anchor, Form::Plan)
            .expect_err("an invalid object inventory blocks planning");
        assert_eq!(code(&unindexed_error), "reclaim_objects_refused");
    }

    #[test]
    fn apply_maps_metadata_open_creation_and_planner_refusals() {
        let (open_root, open_anchor) = project();
        drop(LocalObjectStore::create(open_root.path()).expect("creates the object layout"));
        fs::create_dir(open_root.path().join(".giwri/store/registry.giwri"))
            .expect("makes the metadata file path a directory");
        let open_error = run_anchored(false, &open_anchor, Form::Apply)
            .expect_err("a malformed existing metadata path blocks apply");
        assert_eq!(code(&open_error), "unwritable_engine_substrate");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let (create_root, create_anchor) = project();
            drop(LocalObjectStore::create(create_root.path()).expect("creates the object layout"));
            fs::set_permissions(
                create_root.path().join(".giwri/store"),
                fs::Permissions::from_mode(0o500),
            )
            .expect("prevents creating the missing metadata file");
            let create_result = run_anchored(false, &create_anchor, Form::Apply);
            fs::set_permissions(
                create_root.path().join(".giwri/store"),
                fs::Permissions::from_mode(0o700),
            )
            .expect("restores cleanup permissions");
            let create_error = create_result.expect_err("apply reports a failed metadata creation");
            assert_eq!(code(&create_error), "unwritable_engine_substrate");
        }

        let (refusal_root, refusal_anchor) = project();
        persist_malformed_admission(
            refusal_root.path(),
            RecordKind::GraphInstance,
            DigestDomain::GraphInstance,
        );
        let refusal_error = run_anchored(false, &refusal_anchor, Form::Apply)
            .expect_err("apply refuses malformed admitted history before removal");
        assert_eq!(code(&refusal_error), "reclaim_objects_refused");
    }

    #[test]
    fn missing_object_layout_maps_metadata_open_and_enumeration_errors() {
        let (open_root, open_anchor) = project();
        fs::create_dir_all(open_root.path().join(".giwri/store/registry.giwri"))
            .expect("creates only a malformed registry path");
        let open_error = run_anchored(false, &open_anchor, Form::Plan)
            .expect_err("a malformed existing metadata path blocks empty-state inference");
        assert_eq!(code(&open_error), "unwritable_engine_substrate");

        let (enumeration_root, _) = project();
        let injected = StoreError::new(
            "store/registry.giwri",
            StoreErrorKind::UnwritableRecordRegistry("injected enumeration failure".to_owned()),
        );
        let enumeration_error =
            empty_payload_for_admissions(enumeration_root.path(), Form::Plan, Err(injected))
                .expect_err("an incomplete admission snapshot is not reported as empty");
        assert_eq!(code(&enumeration_error), "unwritable_engine_substrate");
        assert!(
            enumeration_error
                .to_string()
                .contains("injected enumeration failure")
        );
    }

    #[test]
    fn malformed_admissions_fail_closed_for_every_supported_record_decoder() {
        use giwri_domain::{DigestDomain, RecordId, RecordKind};
        use giwri_engine::plan_local_cas_reclamation;
        use giwri_store::{MemoryRecordRegistry, RecordTransaction};

        let root = tempfile::tempdir().expect("creates a local CAS fixture");
        let content = ContentStore::new(
            LocalObjectStore::create(root.path()).expect("creates the local object store"),
        );
        let decoders = [
            (RecordKind::Grimoire, DigestDomain::HistoryGrimoire),
            (
                RecordKind::RitualRevision,
                DigestDomain::HistoryRitualRevision,
            ),
            (
                RecordKind::TetherResolution,
                DigestDomain::HistoryTetherResolution,
            ),
            (RecordKind::Bloodline, DigestDomain::HistoryBloodline),
            (
                RecordKind::BloodlineAdvance,
                DigestDomain::HistoryBloodlineAdvance,
            ),
            (
                RecordKind::GrimoireDerivation,
                DigestDomain::HistoryGrimoireDerivation,
            ),
            (RecordKind::GraphInstance, DigestDomain::GraphInstance),
            (
                RecordKind::ExecutionContinuation,
                DigestDomain::ExecutionContinuation,
            ),
            (RecordKind::Activation, DigestDomain::Activation),
            (RecordKind::ResolvedInputSet, DigestDomain::ResolvedInputSet),
            (RecordKind::InputConflict, DigestDomain::InputConflict),
            (
                RecordKind::RuntimeResolution,
                DigestDomain::RuntimeResolution,
            ),
            (
                RecordKind::RuntimeResolutionResult,
                DigestDomain::RuntimeResolutionResult,
            ),
            (RecordKind::Waking, DigestDomain::Waking),
            (RecordKind::WakingResult, DigestDomain::WakingResult),
            (
                RecordKind::ActivationResolution,
                DigestDomain::ActivationResolution,
            ),
            (
                RecordKind::TerminalDisposition,
                DigestDomain::TerminalDisposition,
            ),
            (RecordKind::Capture, DigestDomain::Capture),
            (RecordKind::PublishAttempt, DigestDomain::PublishAttempt),
            (RecordKind::BoundaryFailure, DigestDomain::BoundaryFailure),
            (RecordKind::StdioFragment, DigestDomain::StdioFragment),
            (RecordKind::ReuseDecision, DigestDomain::ReuseDecision),
        ];

        for (kind, domain) in decoders {
            let id = RecordId::generate(kind);
            let body = content
                .preserve(domain, b"not a canonical typed record body")
                .expect("stores the malformed fixture bytes");
            let registry = MemoryRecordRegistry::new();
            let mut transaction = registry.begin().expect("starts an admission transaction");
            transaction
                .admit(id, body)
                .expect("admits the matching identity and body domain");
            transaction.finalize().expect("publishes the admission");

            let error = plan_local_cas_reclamation(&content, &registry)
                .expect_err("malformed admitted history must refuse reclamation");
            assert!(
                matches!(error, LocalCasReclamationError::MalformedRecordBody { kind: actual, .. } if actual == kind),
                "the {kind} decoder should reject its malformed admitted body, got {error}"
            );
        }
    }
}
