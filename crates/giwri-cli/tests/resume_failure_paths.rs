//! Failures that are meaningful only at the CLI/storage boundary: the system
//! temporary root is unavailable during a real `resume`, and a real `why`
//! process refuses a registry whose authoritative admissions cannot decode.

use assert_cmd::Command;
use giwri_domain::{
    AuthorityContext, CaptureObservationId, ClockQuality, ExecutionContinuationId, InvocationCause,
    ObservationTimestamp, PrincipalCandidates, RecordId, RecordKind, TreeRecord,
};
use giwri_engine::{
    CaptureRecord, EffectiveConfigurationSnapshot, EntrySelectionSource,
    ExecutionContinuationRecord, GraphInstanceRecord, GraphInstanceSource, InvocationValues,
    InvocationValuesRecord, SourceRootEvidence, admit_execution_root_with_invocation,
};
use giwri_grammar::{Name, ProjectConfig, ReservedPaths};
use giwri_ritual::{DocumentIdentity, ValidatedConsumerRitual};
use giwri_store::{
    ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry, RecordTransaction,
};
use redb::{Database, TableDefinition};
use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

const MANIFEST: &str = concat!(
    giwri_grammar::schema_line!(),
    "[project]\n",
    "id = \"01920000-0000-7000-8000-000000000001\"\n",
    "name = \"resume-failure-paths\"\n",
    "[capture]\n",
    "include = [\"ritual.toml\"]\n",
);

const RITUAL: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\n",
    "name = \"resume-failure-paths\"\n",
    "entries = [\"work\"]\n",
    "default-runtime = \"local\"\n",
    "runtime.local.capabilities = []\n\n",
    "[ritual.summon.work]\n",
    "command = [\"true\"]\n",
);

/// An admitted but untouched root: its selected `work` entry is resumable, so
/// `resume` reaches workspace creation before it attempts to admit a child.
fn pending_root() -> (TempDir, ExecutionContinuationId) {
    let project = TempDir::new().expect("the project root is created");
    let project_root = project.path();
    let ritual_path = project_root.join("ritual.toml");
    fs::write(project_root.join("giwri.toml"), MANIFEST).expect("the manifest is written");
    fs::write(&ritual_path, RITUAL).expect("the Ritual is written");

    let config = ProjectConfig::parse(MANIFEST).expect("the manifest parses");
    let (identity, document) = DocumentIdentity::compute(RITUAL).expect("the Ritual parses");
    ValidatedConsumerRitual::validate(document.into_plain().unwrap())
        .expect("the Ritual validates");
    let name = Name::new("work").expect("the selected entry is a valid name");
    let values = InvocationValues::from_pinned(&BTreeMap::new(), &BTreeMap::new())
        .expect("a Ritual with no arguments has an empty invocation");
    let effective = EffectiveConfigurationSnapshot::with_invocation_values(
        &[name],
        EntrySelectionSource::AutomaticSoleEntry,
        &values,
        None,
    );

    let objects = LocalObjectStore::create(project_root).expect("the object store opens");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project_root, content.clone())
        .expect("the record registry opens");
    let tree = TreeRecord::new(Vec::new()).expect("the empty captured tree is valid");
    let tree = content
        .preserve_tree(&tree, &[])
        .expect("the admission tree is preserved")
        .digest();

    let capture = CaptureRecord::new(
        CaptureObservationId::generate(),
        tree,
        SourceRootEvidence::new(project_root, &config, &ReservedPaths::from(&config)),
        None,
        AuthorityContext::new(
            ObservationTimestamp::observe(ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::InstanceAdmission {
                interface: giwri_domain::Interface::Cli,
            },
            config.project.id,
        ),
    );
    let capture_bytes = capture
        .to_canonical_bytes()
        .expect("the Capture authority envelope is representable");
    let capture_body = content
        .preserve(CaptureRecord::DOMAIN, &capture_bytes)
        .expect("the Capture body is preserved");
    let mut transaction = registry.begin().expect("the Capture transaction begins");
    transaction
        .admit(capture.id(), capture_body)
        .expect("the admission Capture is staged");
    transaction
        .finalize()
        .expect("the admission Capture is recorded");

    let instance_id = RecordId::generate(RecordKind::GraphInstance);
    let instance = GraphInstanceRecord::new(
        instance_id,
        identity.definition_text(),
        identity.normalized_definition(),
        identity.normalized_fault_overlay(),
        identity.normalized_run_metadata(),
        effective.digest(),
        capture.id(),
        tree,
        GraphInstanceSource::ExternalLocalPath(ritual_path),
        ObservationTimestamp::observe(ClockQuality::Unknown),
        "unsandboxed",
        env!("CARGO_PKG_VERSION"),
        None,
    )
    .expect("the pinned GraphInstance is valid");
    let continuation_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let continuation = ExecutionContinuationRecord::root(continuation_id, instance.id())
        .expect("the root continuation is valid");
    let invocation = InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &instance,
        &continuation,
        &effective,
    )
    .expect("the invocation fact names the pinned configuration");
    admit_execution_root_with_invocation(
        content.as_ref(),
        &registry,
        &instance,
        &continuation,
        RITUAL.as_bytes(),
        &effective,
        &values,
        &invocation,
        &std::collections::BTreeMap::new(),
    )
    .expect("the GraphInstance and root continuation are admitted atomically");

    drop(registry);
    drop(content);
    (
        project,
        ExecutionContinuationId::from_uuid(continuation_id.as_uuid())
            .expect("the continuation id is typed"),
    )
}

#[test]
fn resume_reports_a_system_temporary_directory_failure_through_the_real_cli() {
    let (project, continuation) = pending_root();
    let unavailable_temp_root = project.path().join("not-a-directory");
    fs::write(&unavailable_temp_root, b"not a directory")
        .expect("the invalid temporary root is a regular file");
    let continuation_record =
        RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
            .expect("the continuation identity has the right family");

    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args(["--json", "--project"])
        .arg(project.path())
        .args(["resume", &continuation_record.to_string()])
        .env("TMPDIR", &unavailable_temp_root)
        .output()
        .expect("the real CLI process runs");

    assert!(!output.status.success());
    let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "the CLI writes a JSON error envelope: {error}; status {}; stdout {:?}; stderr {:?}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        )
    });
    assert_eq!(
        envelope["error"]["code"], "graph_instance_admission",
        "{envelope}"
    );
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("cannot create workspace")),
        "the error explains the failed workspace creation: {envelope}"
    );
    assert_eq!(output.stderr, [] as [u8; 0]);

    let objects = LocalObjectStore::create(project.path()).expect("the store remains openable");
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone())
        .expect("the registry remains openable");
    let continuations = giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .expect("continuation history remains readable");
    assert_eq!(continuations.len(), 1, "no child was admitted on failure");
    assert_eq!(
        continuations[0].id(),
        RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid()).unwrap()
    );
}

#[test]
fn why_refuses_to_enumerate_a_malformed_authoritative_registry_through_the_real_cli() {
    const ADMISSIONS: TableDefinition<'static, &str, &str> =
        TableDefinition::new("giwri.admissions");

    let project = TempDir::new().expect("the project root is created");
    fs::write(project.path().join("giwri.toml"), MANIFEST).expect("the manifest is written");
    let registry_path = project
        .path()
        .join(".giwri")
        .join("store")
        .join("registry.giwri");
    fs::create_dir_all(registry_path.parent().expect("the registry has a parent"))
        .expect("the registry directory is created");
    let database = Database::create(&registry_path).expect("the registry database is created");
    let transaction = database
        .begin_write()
        .expect("the malformed row transaction begins");
    {
        let mut admissions = transaction
            .open_table(ADMISSIONS)
            .expect("the admissions table opens");
        admissions
            .insert("not-a-record-id", "not-a-digest")
            .expect("the intentionally malformed admission is written");
    }
    transaction.commit().expect("the malformed row is durable");
    drop(database);

    let query_id = RecordId::generate(RecordKind::Waking).to_string();
    let output = Command::cargo_bin("giwri")
        .expect("the CLI binary builds")
        .args(["--json", "--project"])
        .arg(project.path())
        .args(["why", "waking", &query_id])
        .output()
        .expect("the real CLI process runs");

    assert!(!output.status.success());
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the CLI writes a JSON error envelope");
    assert_eq!(
        envelope["error"]["code"], "unwritable_engine_substrate",
        "{envelope}"
    );
    assert!(
        envelope["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("not-a-record-id")),
        "the refusal identifies the corrupt admission row: {envelope}"
    );
    assert_eq!(output.stderr, [] as [u8; 0]);
}
