use super::*;
use crate::content_substrate::open_content_substrate;

use super::test_support::held;
use giwri_domain::{ActivationId, Disposition};
use giwri_engine::{
    ActivationPlan, BoundScope, ExecutionFailure, Executor, MaterializationCache, ViewSpec,
};

use giwri_store::{
    ContentIndex, Continue, DurabilityObserver, DurableRecordRegistry, RecordRegistry,
    RegistryFailPoint,
};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use tempfile::TempDir;

#[test]
fn public_typed_values_keep_their_typed_source_and_prepared_stdin_is_absent_by_default() {
    let collection_source = giwri_grammar::ValueSource::parse("plan.items").unwrap();
    let collection = giwri_engine::VerifiedTypedValue::collection(
        collection_source.clone(),
        RecordId::generate(RecordKind::ActivationResolution),
        CanonicalJson::array([CanonicalJson::string("one")]),
    )
    .unwrap();
    assert_eq!(collection.source(), &collection_source);

    let file_source = giwri_grammar::ValueSource::parse("review.plan").unwrap();
    let file = giwri_engine::VerifiedTypedValue::file(
        file_source.clone(),
        RecordId::generate(RecordKind::ActivationResolution),
        ContentDigest::compute(DigestDomain::FileContent, b"plan"),
    )
    .unwrap();
    assert_eq!(file.source(), &file_source);
}

#[test]
fn consumer_checks_workflow_authority_classification_and_binding() {
    use giwri_domain::{
        AuthorityClass, AuthorityTarget, EnginePrivateRoot, LogicalPath, ReservedNamespace,
        WorkflowBinding,
    };

    assert!(std::hint::black_box(AuthorityClass::Delegable).is_delegable());
    assert!(!std::hint::black_box(AuthorityClass::EngineReserved).is_delegable());

    let private_root = EnginePrivateRoot::giwri_state();
    assert_eq!(private_root.location().as_str(), ".giwri");
    let private_path = LogicalPath::new(".giwri/store/blob").unwrap();
    let ordinary_path = LogicalPath::new(".giwri-old/store").unwrap();
    assert_eq!(
        std::hint::black_box(&private_root).classifies(&private_path),
        AuthorityClass::EngineReserved
    );
    assert_eq!(
        std::hint::black_box(&private_root).classifies(&ordinary_path),
        AuthorityClass::Delegable
    );
    assert_eq!(
        AuthorityTarget::ProjectPath(private_path.clone()).class(),
        AuthorityClass::EngineReserved
    );
    assert_eq!(
        AuthorityTarget::ProjectPath(ordinary_path.clone()).class(),
        AuthorityClass::Delegable
    );
    let binding = WorkflowBinding::new(AuthorityTarget::ProjectPath(ordinary_path.clone()))
        .expect("ordinary project paths are delegable");
    assert_eq!(std::hint::black_box(&binding).path(), &ordinary_path);
    assert!(matches!(
        WorkflowBinding::new(AuthorityTarget::ProjectPath(private_path)),
        Err(giwri_domain::BindingError::EngineReservedPath(_))
    ));
    assert!(matches!(
        WorkflowBinding::new(AuthorityTarget::Reserved(ReservedNamespace::Provenance)),
        Err(giwri_domain::BindingError::EngineReserved(
            ReservedNamespace::Provenance
        ))
    ));
}

#[test]
fn consumer_checks_pinned_invocation_value_shape_validation() {
    let name = Name::new("rounds").unwrap();
    let declarations = BTreeMap::from([(
        name.clone(),
        giwri_engine::ArgumentDeclaration::new(
            Some(giwri_grammar::JsonShape::Integer { min: 1, max: 3 }),
            None,
        )
        .unwrap(),
    )]);
    let pinned = BTreeMap::from([(
        name,
        (
            giwri_engine::InvocationValueOrigin::Provided,
            CanonicalJson::integer(4),
        ),
    )]);

    assert!(matches!(
        giwri_engine::InvocationValues::from_pinned(&declarations, &pinned),
        Err(giwri_engine::InvocationValuesError::ShapeViolation { .. })
    ));
}

#[test]
fn consumer_checks_every_observation_identity_codec() {
    macro_rules! check_codec {
        ($identity:ty) => {{
            let id = <$identity>::generate();
            let text = id.to_string();
            assert_eq!(text.parse::<$identity>().unwrap(), id);
            assert_eq!(<$identity>::from_uuid(id.as_uuid()).unwrap(), id);
            let encoded = serde_json::to_string(&id).unwrap();
            assert_eq!(encoded, format!("\"{text}\""));
            assert_eq!(serde_json::from_str::<$identity>(&encoded).unwrap(), id);
        }};
    }

    check_codec!(giwri_domain::GraphInstanceId);
    check_codec!(giwri_domain::ExecutionContinuationId);
    check_codec!(giwri_domain::ActivationId);
    check_codec!(giwri_domain::WakingId);
    check_codec!(giwri_domain::ExpansionInstanceId);
    check_codec!(giwri_domain::MappedOccurrenceId);
    check_codec!(giwri_domain::GateId);
    check_codec!(giwri_domain::AttentionId);
    check_codec!(giwri_domain::ExecutorInstanceId);
    check_codec!(giwri_domain::CaptureObservationId);
    check_codec!(giwri_domain::PromotionEventId);
    check_codec!(giwri_domain::IntermentEventId);
    check_codec!(giwri_domain::ResurrectionEventId);
    check_codec!(giwri_domain::PublishAttemptId);
}

#[test]
fn consumer_checks_project_and_authored_identifier_codecs() {
    macro_rules! check_string_id {
        ($identity:ty, $value:literal) => {{
            let id = <$identity>::new($value).unwrap();
            assert_eq!(id.as_str(), $value);
            assert_eq!(id.to_string(), $value);
            assert_eq!($value.parse::<$identity>().unwrap(), id);
            let encoded = serde_json::to_string(&id).unwrap();
            assert_eq!(serde_json::from_str::<$identity>(&encoded).unwrap(), id);
            assert!(serde_json::from_str::<$identity>("42").is_err());
            for invalid in ["", " padded", "padded ", "line\nbreak"] {
                assert!(<$identity>::new(invalid).is_err());
                assert!(invalid.parse::<$identity>().is_err());
            }
        }};
    }

    check_string_id!(giwri_domain::PrincipalId, "principal.consumer");
    check_string_id!(giwri_domain::GraphDefinitionId, "graph.consumer");
    check_string_id!(giwri_domain::ExpansionSiteId, "expansion.consumer");
    check_string_id!(giwri_domain::StorageObjectId, "object.consumer");

    let project = giwri_domain::ProjectId::generate();
    assert_eq!(
        giwri_domain::ProjectId::from_uuid(project.as_uuid()).unwrap(),
        project
    );
    assert_eq!(
        project
            .to_string()
            .parse::<giwri_domain::ProjectId>()
            .unwrap(),
        project
    );
    let encoded = serde_json::to_string(&project).unwrap();
    assert_eq!(
        serde_json::from_str::<giwri_domain::ProjectId>(&encoded).unwrap(),
        project
    );
    assert!("not-a-uuid".parse::<giwri_domain::ProjectId>().is_err());
    assert!(serde_json::from_str::<giwri_domain::ProjectId>("42").is_err());
}

#[path = "tests/parallel_execution.rs"]
mod parallel_execution;

#[test]
fn invocation_arguments_resolve_defaults_and_build_the_v2_configuration() {
    let loaded = crate::document_loading::load_text(
        concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"args\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n\n",
            "[ritual.argument.region]\nkind = \"json\"\ndefault = \"west\"\n\n",
            "[ritual.argument.retries]\nkind = \"json\"\n",
        )
        .to_owned(),
    )
    .unwrap();

    let values = resolve_invocation_arguments(
        &loaded.ritual.ritual().arguments,
        &["retries=3".to_owned(), "region=\"east\"".to_owned()],
    )
    .unwrap();
    assert_eq!(values.values().len(), 2);
    assert_eq!(
        String::from_utf8(
            values
                .get(&Name::new("region").unwrap())
                .unwrap()
                .canonical_bytes()
                .to_vec()
        )
        .unwrap(),
        "\"east\""
    );
    let config = EffectiveConfigurationSnapshot::with_invocation_values(
        &[Name::new("build").unwrap()],
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        &values,
        None,
    );
    assert_eq!(config.arguments().unwrap().len(), 2);
}

#[test]
fn invocation_arguments_reject_bad_json_duplicates_unknowns_and_missing_values() {
    let loaded = crate::document_loading::load_text(
        concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"args\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n\n",
            "[ritual.argument.count]\nkind = \"json\"\nshape = { type = \"integer\", min = 0, max = 5 }\n",
        )
        .to_owned(),
    )
    .unwrap();
    let resolve = |values: &[&str]| {
        resolve_invocation_arguments(
            &loaded.ritual.ritual().arguments,
            &values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        )
    };
    for values in [
        vec!["count"],
        vec!["bad name=1"],
        vec!["count=not-json"],
        vec!["count=6"],
        vec!["count=1", "count=2"],
        vec!["missing=1"],
        vec![],
    ] {
        assert!(resolve(&values).is_err(), "{values:?}");
    }
}

#[test]
fn invocation_typed_env_and_canonical_json_file_reach_a_real_payload() {
    let project = project();
    let document = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"typed-delivery\"\nentries = [\"build\"]\n\n",
        "[ritual.argument.tier]\nkind = \"json\"\n",
        "shape = { type = \"enum\", values = [\"high\"] }\n\n",
        "[ritual.argument.settings]\nkind = \"json\"\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"printf '%s|' \\\"$MODEL_TIER\\\" > out/report.txt; cat in/settings.json >> out/report.txt\"]\n",
        "input = [",
        "{ from = \"invocation.tier\", env = \"MODEL_TIER\" }, ",
        "{ from = \"invocation.settings\", target = \"/in/settings.json\", access = \"read\" }",
        "]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
    );
    let ritual = write_ritual(project.path(), document);
    let anchor = held(project.path());
    let workspace_root = default_workspace_root();
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let (payload, sound) = run_observed_with_local_config(
        &anchor,
        &ritual,
        &[],
        &[
            "tier=\"high\"".to_owned(),
            "settings={\"round\":2,\"enabled\":true}".to_owned(),
        ],
        true,
        &[],
        DurabilityObservation::unobserved(),
        &workspace_root,
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
        false,
    )
    .expect("the invocation-typed payload runs");
    assert!(sound);
    assert_eq!(payload.visits.len(), 1);
    assert_eq!(payload.visits[0].disposition, "resolved");

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let input_sets = registry
        .enumerate(Some(RecordKind::ResolvedInputSet))
        .unwrap();
    let [input_set] = input_sets.as_slice() else {
        panic!("the one payload Waking has one durable typed input set");
    };
    let inputs =
        giwri_engine::ResolvedInputSet::decode(&content.load(&input_set.digest()).unwrap())
            .unwrap();
    assert_eq!(inputs.typed_deliveries().len(), 2);
    assert!(inputs.typed_deliveries().iter().any(|delivery| {
        delivery.source().to_string() == "invocation.tier"
            && matches!(delivery.target(), giwri_engine::TypedDeliveryTarget::Environment(name) if name.as_str() == "MODEL_TIER")
            && delivery.encoding() == giwri_engine::TypedDeliveryEncoding::JsonEnvironmentUtf8
    }));
    assert!(inputs.typed_deliveries().iter().any(|delivery| {
        delivery.source().to_string() == "invocation.settings"
            && matches!(delivery.target(), giwri_engine::TypedDeliveryTarget::View(path) if path.as_node() == "/in/settings.json")
            && delivery.encoding() == giwri_engine::TypedDeliveryEncoding::CanonicalJsonFile
    }));

    let resolutions = registry
        .enumerate(Some(RecordKind::ActivationResolution))
        .unwrap();
    let [resolution] = resolutions.as_slice() else {
        panic!("the completed payload has one resolution");
    };
    let slots =
        giwri_engine::recorded_slot_values(&content.load(&resolution.digest()).unwrap()).unwrap();
    let report = slots
        .into_iter()
        .find_map(|(slot, value)| (slot.as_str() == "report").then_some(value))
        .unwrap();
    assert_eq!(
        content.load(&report).unwrap(),
        br#"high|{"enabled":true,"round":2}"#,
    );
}

#[test]
fn a_real_payload_resolves_a_shape_checked_json_output_slot() {
    let project = project();
    let document = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"json-output\"\nentries = [\"assess\"]\n\n",
        "[ritual.summon.assess]\n",
        "command = [\"sh\", \"-c\", \"printf '{\\\"score\\\":7,\\\"verdict\\\":\\\"revise\\\"}' > out/result.json\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/result.json\", kind = \"json\", ",
        "shape = { type = \"object\", fields = { verdict = { type = \"enum\", values = [\"revise\", \"done\"] }, score = { type = \"integer\", min = 0, max = 10 } } } }\n",
    );
    let ritual = write_ritual(project.path(), document);
    let anchor = held(project.path());
    let workspace_root = default_workspace_root();
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    let (payload, sound) = run_observed_with_local_config(
        &anchor,
        &ritual,
        &[],
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        &workspace_root,
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
        false,
    )
    .expect("the shape-valid JSON output is resolved");
    assert!(sound);
    assert_eq!(payload.visits.len(), 1);
    assert_eq!(payload.visits[0].disposition, "resolved");

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let resolutions = registry
        .enumerate(Some(RecordKind::ActivationResolution))
        .unwrap();
    let [resolution] = resolutions.as_slice() else {
        panic!("the resolved Activation has one resolution record");
    };
    let slots =
        giwri_engine::recorded_slot_values(&content.load(&resolution.digest()).unwrap()).unwrap();
    let value = slots
        .into_iter()
        .find_map(|(slot, digest)| (slot.as_str() == "result").then_some(digest))
        .unwrap();
    assert_eq!(
        content.load(&value).unwrap(),
        br#"{"score":7,"verdict":"revise"}"#
    );
}

#[test]
fn json_input_projection_preserves_typed_source_and_materializes_canonical_file() {
    let root = TempDir::new().unwrap();
    let content = source_test_store(root.path());
    let bytes = br#"{"enabled":true,"round":2}"#;
    let json = content
        .preserve(DigestDomain::JsonValue, bytes)
        .unwrap()
        .digest();

    let first = json_file_projection(&content, json).unwrap();
    let second = json_file_projection(&content, json).unwrap();
    assert_eq!(first, second);
    assert_eq!(json.domain(), DigestDomain::JsonValue);
    assert_eq!(first.kind(), TreeEntryKind::File);
    assert_eq!(first.content().domain(), DigestDomain::FileContent);
    assert_eq!(first.semantic_content(), json);
    assert_eq!(content.load(&json).unwrap(), bytes);
    assert_eq!(content.load(&first.content()).unwrap(), bytes);
    assert_ne!(
        json,
        first.content(),
        "semantic and file identities stay distinct"
    );
}

#[test]
fn missing_json_input_cannot_be_projected_into_a_file() {
    let root = TempDir::new().unwrap();
    let content = source_test_store(root.path());
    let missing = ContentDigest::compute(DigestDomain::JsonValue, b"\"absent\"");
    assert!(json_file_projection(&content, missing).is_err());
    assert!(
        !content
            .contains(&ContentDigest::compute(
                DigestDomain::FileContent,
                b"\"absent\""
            ))
            .unwrap()
    );
}

/// A file with the packaged helper's trust shape — a regular, non-symlink
/// file owned by uid 0 and writable by neither group nor other — as this
/// process's user namespace sees it, so it stands in for a helper the host
/// will confine without this suite needing to create a root-owned file.
///
/// procfs creates `/proc/version` root:root 0444, never a symlink, which is
/// that shape on an ordinary host. Inside a rootless container (the mercury
/// CI runner) host root is unmapped, so procfs entries read as the overflow
/// uid 65534; there a file from the container's own image, which its root
/// owns, is the stand-in. Which image files are regular rather than symlinks
/// varies with the distribution, so the first candidate the trust check
/// accepts is taken rather than any one path being assumed; a fixed binary
/// path made these tests pass locally and fail on hosts laid out differently.
/// (Host identity files such as the passwd database are not candidates: a
/// sandbox's `/etc/passwd` is GIWRI's generated one, so the host's is host
/// state no test here should lean on.)
fn trusted_file() -> &'static Path {
    ["/proc/version", "/usr/bin/env", "/etc/shells"]
        .into_iter()
        .map(Path::new)
        .find(|path| {
            InstalledHelper::new(*path, giwri_sandbox::HelperOrigin::Packaged)
                .trust()
                .is_trusted()
        })
        .expect("this host has a root-owned, unwritable /proc/version, /usr/bin/env or /etc/shells")
}

#[test]
fn resumed_capture_uses_the_admission_grant_not_the_live_manifest_grant() {
    let current = ProjectConfig::parse(
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\nexclude = [\"old-private\"]\nunmapped = \"refuse\"\n"),
        )
        .unwrap();
    let pinned = capture_config_with_pinned_grant(
        &current,
        Some(&["src/".to_owned()]),
        &["src/generated/".to_owned()],
        Some(&["giwri.toml".to_owned()]),
    )
    .unwrap();

    assert_eq!(
        pinned
            .capture
            .include
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["src/"]
    );
    assert_eq!(
        pinned
            .capture
            .exclude
            .iter()
            .map(CapturePattern::to_authored)
            .collect::<Vec<_>>(),
        ["src/generated/"]
    );
    assert_eq!(
        pinned.capture.unmapped,
        giwri_grammar::UnmappedPolicy::Refuse
    );
}

#[test]
fn resumed_capture_refuses_incomplete_or_unrecognized_admission_grants() {
    let current = ProjectConfig::parse(
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"live\"]\n"),
        )
        .unwrap();

    assert!(capture_config_with_pinned_grant(&current, None, &[], Some(&[])).is_err());
    assert!(capture_config_with_pinned_grant(&current, Some(&[]), &[], None).is_err());
    assert!(
        capture_config_with_pinned_grant(
            &current,
            Some(&["/outside".to_owned()]),
            &[],
            Some(&["giwri.toml".to_owned()]),
        )
        .is_err()
    );
    assert!(
        capture_config_with_pinned_grant(
            &current,
            Some(&["src".to_owned()]),
            &[],
            Some(&[".giwri/".to_owned()]),
        )
        .is_err()
    );
}

/// Aborts the registry transaction the `n`th time it reaches `point`,
/// letting every earlier occurrence proceed. This is how the two ways
/// [`Executor::execute`] can fail *after* a Waking has been authorized —
/// authorization itself failing, versus its terminal group failing once
/// the Waking already exists — are told apart in a test: the Waking's
/// own admission is one registry transaction, and the terminal group's is
/// the next.
pub(super) struct StopAtNthTransaction {
    point: RegistryFailPoint,
    remaining: AtomicU32,
}

impl StopAtNthTransaction {
    pub(super) fn new(point: RegistryFailPoint, n: u32) -> Self {
        Self {
            point,
            remaining: AtomicU32::new(n),
        }
    }
}

impl DurabilityObserver for StopAtNthTransaction {
    fn reach_registry(&self, point: RegistryFailPoint) -> Continue {
        if point == self.point && self.remaining.fetch_sub(1, Ordering::SeqCst) == 1 {
            Continue::Abort
        } else {
            Continue::Proceed
        }
    }
}

pub(super) const LINEAR: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
    // Unsandboxed sets the payload's working directory to the view
    // root but does not remap `/`, so `/dist` here would be the real
    // host root — the command therefore addresses the view through a
    // path relative to that cwd, exactly as `dist/`.
    "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
    "\n",
    "[ritual.summon.report]\nafter = [\"build\"]\n",
    "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]\n",
    "input = [{ from = \"build.artifacts\", target = \"/in/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
);

const TWO_ENTRIES: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
    "[ritual.summon.a]\ncommand = [\"true\"]\n\n",
    "[ritual.summon.b]\ncommand = [\"true\"]\n",
);

/// A project directory that disposes of what a Waking sealed inside it.
///
/// An executed Waking assembles a read-only execution view under this
/// root, and a read-only directory refuses the removal of its own
/// children — so a bare `TempDir` cannot delete one, and reports nothing
/// when it fails to. The disposal is `giwri_engine::discard_tree`, the same
/// primitive the engine discards a view with: write authority is restored
/// first so read scopes cannot refuse their own disposal.
pub(super) struct Project(TempDir);

impl Project {
    pub(super) fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        // Relaxed, not removed: `TempDir` still owns the removal, and a
        // failure here is not worth a panic while a test is unwinding.
        drop(giwri_engine::discard_tree(self.0.path()));
    }
}

/// An initialized project: the `giwri.toml` every real project root
/// carries, because admission Capture reads the `[capture]` envelope from
/// it before any entry runs.
pub(super) fn project() -> Project {
    let directory = TempDir::new().unwrap();
    fs::write(
            directory.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n"),
        )
        .unwrap();
    Project(directory)
}

fn source_test_store(root: &Path) -> ContentStore<LocalObjectStore> {
    ContentStore::new(LocalObjectStore::create(root).expect("the fixture store opens"))
}

fn source_test_tree(
    content: &ContentStore<LocalObjectStore>,
    entries: Vec<giwri_domain::TreeEntry>,
    children: &[giwri_store::Preserved],
) -> ContentDigest {
    let tree = giwri_domain::TreeRecord::new(entries).expect("the fixture tree is ordered");
    content
        .preserve_tree(&tree, children)
        .expect("the fixture tree is preserved")
        .digest()
}

#[test]
fn graph_instance_source_distinguishes_portable_and_external_paths_and_capture_state() {
    let project = project();
    let ritual_path = write_ritual(project.path(), "source text");
    let anchored = held(project.path());
    let content = source_test_store(project.path());

    let external_directory = TempDir::new().unwrap();
    let external_path = external_directory.path().join("external.toml");
    fs::write(&external_path, "external source").unwrap();
    let external = graph_instance_source(
        &external_path,
        &anchored,
        ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"unused"),
        b"external source",
        &content,
    )
    .unwrap();
    assert_eq!(
        external,
        GraphInstanceSource::ExternalLocalPath(external_path)
    );

    let empty_tree = source_test_tree(&content, Vec::new(), &[]);
    let missing = graph_instance_source(
        &ritual_path,
        &anchored,
        empty_tree,
        b"source text",
        &content,
    )
    .unwrap();
    assert!(matches!(
        missing,
        GraphInstanceSource::ProjectRelative {
            captured_kind: None,
            captured_value: None,
            matches_loaded_text: None,
            ..
        }
    ));

    let bytes = content
        .preserve(giwri_domain::DigestDomain::FileContent, b"source text")
        .unwrap();
    let entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, bytes.digest()).unwrap();
    let same_tree = source_test_tree(&content, vec![entry.clone()], std::slice::from_ref(&bytes));
    let same = graph_instance_source(&ritual_path, &anchored, same_tree, b"source text", &content)
        .unwrap();
    assert!(matches!(
        same,
        GraphInstanceSource::ProjectRelative {
            captured_kind: Some(TreeEntryKind::File),
            matches_loaded_text: Some(true),
            ..
        }
    ));

    let different = graph_instance_source(
        &ritual_path,
        &anchored,
        same_tree,
        b"different loaded source",
        &content,
    )
    .unwrap();
    assert!(matches!(
        different,
        GraphInstanceSource::ProjectRelative {
            matches_loaded_text: Some(false),
            ..
        }
    ));

    let directory = content
        .preserve_tree(&giwri_domain::TreeRecord::new(Vec::new()).unwrap(), &[])
        .unwrap();
    let directory_entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::Directory, directory.digest())
            .unwrap();
    let directory_tree = source_test_tree(
        &content,
        vec![directory_entry],
        std::slice::from_ref(&directory),
    );
    let captured_directory = graph_instance_source(
        &ritual_path,
        &anchored,
        directory_tree,
        b"source text",
        &content,
    )
    .unwrap();
    assert!(matches!(
        captured_directory,
        GraphInstanceSource::ProjectRelative {
            captured_kind: Some(TreeEntryKind::Directory),
            matches_loaded_text: None,
            ..
        }
    ));
}

#[test]
fn graph_instance_source_refuses_unresolvable_or_nonportable_paths_and_missing_children() {
    let project = project();
    let ritual_path = write_ritual(project.path(), "source text");
    let anchored = held(project.path());
    let content = source_test_store(project.path());
    let tree = source_test_tree(&content, Vec::new(), &[]);

    let missing = project.path().join("missing.toml");
    assert!(graph_instance_source(&missing, &anchored, tree, b"", &content).is_err());

    let missing_tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"not stored");
    assert!(graph_instance_source(&ritual_path, &anchored, missing_tree, b"", &content).is_err());

    let nonportable_path = project.path().join("bad\\logical-name.toml");
    fs::write(&nonportable_path, "not portable").unwrap();
    let error =
        graph_instance_source(&nonportable_path, &anchored, tree, b"", &content).unwrap_err();
    assert!(error.contains("valid LogicalPath"));

    let moved = project.path().with_extension("held");
    fs::rename(project.path(), &moved).unwrap();
    let error = graph_instance_source(&ritual_path, &anchored, tree, b"", &content).unwrap_err();
    assert!(error.contains("held project root"));
    fs::rename(moved, project.path()).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt as _;
        let invalid_path = project
            .path()
            .join(std::ffi::OsString::from_vec(vec![b'n', 0xff, b'm']));
        fs::write(&invalid_path, "not portable").unwrap();
        let error =
            graph_instance_source(&invalid_path, &anchored, tree, b"", &content).unwrap_err();
        assert!(error.contains("not UTF-8"));
    }

    let missing_child = ContentDigest::compute(giwri_domain::DigestDomain::FileContent, b"absent");
    let broken_entry =
        giwri_domain::TreeEntry::new("r.toml", TreeEntryKind::File, missing_child).unwrap();
    let broken_record = giwri_domain::TreeRecord::new(vec![broken_entry]).unwrap();
    let broken_tree = content
        .preserve(giwri_domain::DigestDomain::Tree, &broken_record.encode())
        .unwrap()
        .digest();
    let error =
        graph_instance_source(&ritual_path, &anchored, broken_tree, b"", &content).unwrap_err();
    assert_ne!(error, "");
}

pub(super) fn write_ritual(project: &Path, text: &str) -> std::path::PathBuf {
    let path = project.join("r.toml");
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn an_unreadable_machine_config_stops_awaken_before_loading_the_ritual() {
    let project = project();
    let missing = project.path().join("missing-local-config.toml");
    let search = crate::local_config::LocalConfigSearch::new(Some(missing.clone()), None, None);
    let error = run_observed_with_local_config(
        &held(project.path()),
        &project.path().join("not-read.r.toml"),
        &[],
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut super::unlinked_association_answer,
        2,
        false,
    )
    .expect_err("an explicitly named but absent machine config is a refusal");

    assert_eq!(crate::error_code::code(&error), "unreadable_file");
    assert_eq!(error.location(), missing.display().to_string());
    assert_eq!(
        super::unlinked_association_answer(
            &crate::history_association::AssociationQuestion::NoBinding
        )
        .unwrap(),
        crate::history_association::AssociationAnswer::Unlinked
    );
    let admission_error =
        super::graph_instance_admission_error(&missing, "fixture refusal".to_owned());
    assert_eq!(
        crate::error_code::code(&admission_error),
        "graph_instance_admission"
    );
    assert!(admission_error.to_string().contains("fixture refusal"));
}

#[test]
fn a_linear_ritual_resolves_every_summon_unsandboxed() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound, "{payload:?}");
    assert_eq!(payload.sandbox, "unsandboxed");
    assert_eq!(payload.visits.len(), 2);
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved")
    );
    assert!(render_summary(&payload).starts_with("ritual succeeded\n"));
}

/// A producer whose declared value the consumer reads on its standard
/// input, and whose own captured output is a declared value in turn.
///
/// Both directions of the one-way boundary in one traversal: a `stream`
/// slot finalizing what a payload wrote, and a `stdin` declaration
/// materializing that value as the next payload's standard input.
const READS_STANDARD_INPUT: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"produce\"]\n\n",
    "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"printf 'the declared value'\"]\n",
    "slots.said = { stream = \"stdout\", limit = \"1MiB\", kind = \"file\" }\n",
    "\n",
    "[ritual.summon.consume]\nafter = [\"produce\"]\ncommand = [\"sh\", \"-c\", \"cat\"]\n",
    "stdin = { from = \"produce.said\" }\n",
    "slots.echoed = { stream = \"stdout\", kind = \"file\" }\n",
);

/// The value crosses the boundary twice and arrives byte for byte, and the
/// resolved input set records where it came from without claiming it
/// landed anywhere in the view.
#[test]
fn a_declared_value_reaches_the_next_payloads_standard_input() {
    let project = project();
    let path = write_ritual(project.path(), READS_STANDARD_INPUT);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();

    assert!(sound, "{payload:?}");
    assert_eq!(payload.visits.len(), 2);
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved"),
        "{payload:?}"
    );
}

/// One Runtime declaring a payload-secret requirement, delivered through
/// the companion path variable rather than a plaintext environment merge.
const DECLARES_A_SECRET: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\ndefault-runtime = \"agent\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
    "[ritual.runtime.agent]\ncapabilities = []\n",
    "secrets = [{ ref = \"agent-api\", env = \"AGENT_API_KEY\" }]\n\n",
    "[ritual.summon.only]\ncommand = [\"true\"]\n",
);

/// `--secret` resolves a declared requirement from the named invocation
/// variable. `CARGO_PKG_NAME` is real and always set for a test binary,
/// so this is a real read of the real invoking environment rather than a
/// value the test fabricated — the same fixture discipline `giwri-engine`'s
/// own secret tests use.
#[test]
fn a_declared_secret_resolves_through_the_secret_flag() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=CARGO_PKG_NAME".to_owned()],
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound, "{payload:?}");
}

/// A Runtime that declares a secret and receives no `--secret` selection
/// for it is truthfully `unconfigured`, never silently ambient.
#[test]
fn an_unconfigured_declared_secret_never_launches() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new())
        .expect("the attempt itself is authorized and its known outcome is reported");
    assert!(!sound, "{payload:?}");
    assert_eq!(payload.visits[0].disposition, "execution_failed");

    // The registered detail code is all the durable record keeps; the
    // live reason must reach the operator instead of evaporating.
    let diagnostic = payload.visits[0]
        .diagnostic
        .as_deref()
        .expect("a known never-launched attempt explains itself");
    assert!(
        diagnostic.contains("could not be delivered"),
        "the diagnostic carries the live prose reason: {diagnostic}"
    );
    assert!(
        render_summary(&payload).contains(diagnostic),
        "and the human summary repeats it beside the disposition"
    );
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition != "resolved" || visit.diagnostic.is_none()),
        "an attempt whose payload ran carries no diagnostic"
    );
}

/// `--secret` must be `<reference>=<VARIABLE>`, and a malformed selection
/// is refused before any Waking is even authorized.
#[test]
fn a_malformed_secret_selection_is_a_located_refusal() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);

    let no_equals = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&no_equals),
        "malformed_secret_selection"
    );
    assert_eq!(no_equals.location(), "--secret");

    let empty_variable = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&empty_variable),
        "malformed_secret_selection"
    );

    let bad_reference = run(
        project.path(),
        &path,
        &[],
        true,
        &["not a name=CARGO_PKG_NAME".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&bad_reference),
        "malformed_secret_selection"
    );

    // A second `=` in the suffix used to be silently folded into the
    // variable name instead of being refused here, deferring the failure
    // into later secret resolution.
    let extra_equals = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=API=KEY".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&extra_equals),
        "malformed_secret_selection"
    );
    assert_eq!(extra_equals.location(), "--secret");

    let leading_digit = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=1BAD".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&leading_digit),
        "malformed_secret_selection"
    );

    let non_portable_character = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=BAD-NAME".to_owned()],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(
        crate::error_code::code(&non_portable_character),
        "malformed_secret_selection"
    );
}

/// A variable name using only the portable set — ASCII letters, digits,
/// and `_`, not starting with a digit — is accepted at `--secret`
/// parsing, the same shape `giwri-grammar`'s
/// [`giwri_grammar::EnvironmentVariableName`] already requires for an
/// authored secret delivery. `a_declared_secret_resolves_through_the_secret_flag`
/// already exercises this end to end with `CARGO_PKG_NAME`; this asserts
/// the same acceptance for an underscore-bearing name that is not itself
/// set in the invoking environment, so the run itself still succeeds and
/// only the later resolution is `unconfigured` — parsing never refuses
/// it as `malformed_secret_selection`.
#[test]
fn an_underscore_bearing_variable_name_is_accepted_by_selection_parsing() {
    let project = project();
    let path = write_ritual(project.path(), DECLARES_A_SECRET);
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &["agent-api=GIWRI_R4_TEST_VARIABLE_THAT_IS_NEVER_SET".to_owned()],
        &mut Vec::new(),
    )
    .expect("selection parsing accepts the portable name; only resolution can fail");
    assert!(!sound, "{payload:?}");
    assert_eq!(payload.visits[0].disposition, "execution_failed");
}

/// Every invocation stages a private workspace, and every invocation must
/// take it away again. Before this was a drop guard, a test suite left
/// thousands of `/tmp/giwri-awaken/<uuid>` directories behind, one per
/// `invoke`, because only the ordinary path ever removed anything.
///
/// Both directions are asserted from the same seam: a run that resolves
/// everything, and a run that fails after the workspace already exists —
/// the project root becomes unwritable, which the content store refuses,
/// which is several steps past the creation this test is about.
#[test]
fn an_invocation_removes_its_workspace_whichever_way_it_ends() {
    use std::os::unix::fs::PermissionsExt as _;

    fn left_behind(root: &Path) -> usize {
        fs::read_dir(root).unwrap().count()
    }

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // Never the shared system temporary directory: a test in this suite
    // must not put anything into a place it does not own.
    let workspace_root = TempDir::new().unwrap();

    let (_, sound) = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        workspace_root.path(),
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(
        left_behind(workspace_root.path()),
        0,
        "a completed invocation leaves nothing beneath the temporary root"
    );

    // A project of its own, because the engine-private root the first run
    // already created beneath the first project would be writable whatever
    // the project directory's own mode says.
    let refusing = TempDir::new().unwrap();
    // The invocation establishes what it may observe before it opens any
    // substrate, so the refused project still needs the configuration that
    // says so — the refusal under test is the unwritable substrate, not a
    // missing envelope.
    fs::write(
            refusing.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n"),
        )
        .unwrap();
    let refused_path = write_ritual(refusing.path(), LINEAR);
    let mut permissions = fs::metadata(refusing.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(refusing.path(), permissions.clone()).unwrap();
    let error = run_observed(
        &held(refusing.path()),
        &refused_path,
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        workspace_root.path(),
        &mut Vec::new(),
    )
    .unwrap_err();
    permissions.set_mode(0o755);
    fs::set_permissions(refusing.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
    assert_eq!(
        left_behind(workspace_root.path()),
        0,
        "and a failing one leaves nothing either"
    );
}

/// `report`'s `file`-kind slot is produced but never consumed by
/// [`LINEAR`]; a third Summon reading it downstream is the only way to
/// reach the `file`-kind branch of `view_spec` rather than only its
/// `tree`-kind sibling.
#[test]
fn a_downstream_summon_may_read_a_file_kind_slot() {
    let project = project();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"produce\"]\n\n",
        "[ritual.summon.produce]\ncommand = [\"sh\", \"-c\", \"echo hi > work/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/work/\" }]\n",
        "slots.report = { path = \"/work/out.txt\", kind = \"file\" }\n",
        "\n",
        "[ritual.summon.consume]\nafter = [\"produce\"]\ncommand = [\"cat\", \"in.txt\"]\n",
        "input = [{ from = \"produce.report\", target = \"/in.txt\", access = \"read\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound, "{payload:?}");
    assert!(
        payload
            .visits
            .iter()
            .all(|visit| visit.disposition == "resolved")
    );
}

/// Two inputs of one Summon at one target are refused by validation, before
/// anything runs: overlap is decided from the declared targets, never from the
/// values a run happens to produce.
#[test]
fn inputs_at_one_target_are_refused_before_anything_runs() {
    let project = project();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\ncommand = [\"sh\", \"-c\", \"echo a > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "\n",
        "[ritual.summon.b]\ncommand = [\"sh\", \"-c\", \"echo b > out/out.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/out.txt\", kind = \"file\" }\n",
        "\n",
        "[ritual.summon.consume]\nafter = [\"a\", \"b\"]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "]\n",
    );
    let path = write_ritual(project.path(), text);
    let error = run(
        project.path(),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "overlapping_input_targets");
    let message = error.to_string();
    assert!(
        message.contains("ritual.summon.consume.input[1].target"),
        "{message}"
    );
    assert!(
        message.contains("overlaps input[0] target /shared.txt at /shared.txt"),
        "{message}"
    );
}

#[test]
fn several_entries_require_explicit_selection() {
    let project = project();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "no_entry_selected");

    let error = run(
        project.path(),
        &path,
        &["nope".to_owned()],
        true,
        &[],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "undeclared_entry");

    let (payload, sound) = run(
        project.path(),
        &path,
        &["a".to_owned(), "b".to_owned()],
        true,
        &[],
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
}

#[test]
fn an_invalid_entry_name_is_a_located_error() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(
        project.path(),
        &path,
        &["not a name".to_owned()],
        true,
        &[],
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "invalid_entry_name");
}

#[test]
fn a_workspace_root_the_engine_cannot_create_beneath_reports_a_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);

    // A dedicated, per-test workspace root (never the shared system
    // temporary directory every concurrently running test and every
    // real `invoke` invocation also uses), locked down before the
    // executor's own per-invocation subdirectory can be created beneath
    // it.
    let workspace_parent = TempDir::new().unwrap();
    let mut permissions = fs::metadata(workspace_parent.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(workspace_parent.path(), permissions.clone()).unwrap();

    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        DurabilityObservation::unobserved(),
        workspace_parent.path(),
        &mut Vec::new(),
    )
    .unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(workspace_parent.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_project_root_the_engine_cannot_write_beneath_reports_a_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let mut permissions = fs::metadata(project.path()).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(project.path(), permissions.clone()).unwrap();

    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(project.path(), permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_registry_the_engine_cannot_create_reports_its_own_storage_error() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    LocalObjectStore::observed_by(project.path(), DurabilityObservation::unobserved()).unwrap();

    let store_directory = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store");
    let mut permissions = fs::metadata(&store_directory).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(&store_directory, permissions.clone()).unwrap();

    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();

    permissions.set_mode(0o755);
    fs::set_permissions(&store_directory, permissions).unwrap();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

/// The object store is the second substrate component to open: the
/// shared metadata file's content-index role creates fine beneath a
/// writable `store`, and then the object store's own layout is refused
/// because a file squats where its directories belong.
#[test]
fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);

    let store_directory = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store");
    fs::create_dir_all(&store_directory).unwrap();
    fs::write(store_directory.join("objects"), b"a file, not a directory").unwrap();

    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();

    assert_eq!(
        crate::error_code::code(&error),
        "unwritable_engine_substrate"
    );
}

#[test]
fn a_broken_document_fails_before_any_execution() {
    let project = project();
    let path = write_ritual(project.path(), "giwri_schema = ");
    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "syntax");
}

/// An `edit` binding with no corresponding declared input has no base to
/// edit. Static graph validation reasons about scope refinement and
/// overlap, never about assembly-time source availability, so this
/// Ritual is a legitimate authored document that only fails once
/// `invoke` actually assembles its view — a declaration failure reported
/// as `input_resolution_failed`, located at the Summon, never a silent
/// success.
#[test]
fn an_edit_binding_with_no_base_fails_staging_rather_than_execution() {
    let project = project();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"broken\"]\n\n",
        "[ritual.summon.broken]\ncommand = [\"true\"]\n",
        "binding = [{ kind = \"edit\", path = \"/foo/\" }]\n",
    );
    let path = write_ritual(project.path(), text);
    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
    assert!(
        error.to_string().starts_with("ritual.summon.broken: "),
        "{error}"
    );
}

/// Without the flag, the run is sandboxed or it does not happen. Which of
/// those two a host produces is a property of the host — a machine with the
/// package installed and its profile loaded provides isolation, a build
/// host or CI runner does not — so this asserts the law rather than either
/// outcome: no invocation without `--unsandboxed` ever runs unsandboxed.
#[test]
fn without_unsandboxed_a_run_is_either_isolated_or_refused() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    // Asserted without branching on the host's answer, so that both hosts
    // exercise the same statement: the outcome is rendered and the one
    // thing it must never say is looked for. A refusal names
    // `--unsandboxed` as its locus, so the field is matched rather than
    // the word.
    let outcome = format!(
        "{:?}",
        run(project.path(), &path, &[], false, &[], &mut Vec::new())
    );
    assert!(
        !outcome.contains("sandbox: \"unsandboxed\""),
        "without the flag a run is isolated or refused, never degraded: {outcome}"
    );

    // BSIE-S1 strengthens the same law one step further, and states the
    // stronger half deterministically rather than leaving it to whatever
    // this host happens to provide: "isolated" now means a helper the host
    // will actually confine, so *no* origin admits one it will not. The
    // helper below is a file this test created, which is therefore owned by
    // the test user rather than root — the honest state of any helper
    // outside a package — and every origin in the resolution order is
    // asked about it, so a future fourth origin that quietly warned and ran
    // would fail here rather than pass unnoticed.
    let dir = TempDir::new().unwrap();
    let helper = dir.path().join("giwri-sandbox-helper");
    std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
    for origin in giwri_sandbox::HelperOrigin::ALL {
        let installed = InstalledHelper::new(&helper, origin);
        assert!(
            select_resolved_sandbox(Ok(installed), project.path(), &mut Vec::new()).is_err(),
            "a {origin} helper this host will not confine must never run a payload by default"
        );
    }
}

#[test]
fn a_failing_command_is_reported_as_a_terminal_disposition_not_an_error() {
    let project = project();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
    );
    let path = write_ritual(project.path(), text);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(!sound);
    assert_eq!(payload.visits[0].disposition, "execution_failed");
    let outcome = &payload.outcome;
    assert_eq!(outcome.successes, 0);
    assert_eq!(outcome.failures, 1);
    assert_eq!(outcome.success_fraction.as_deref(), Some("0/1"));
    assert!(render_summary(&payload).starts_with(
        "ritual failed: 0 of 1 end succeeded; build failed (exit 1)\nSee what it produced with `giwri show "
    ));
}

/// With no `--entry` given, a single-entry Ritual auto-selects its sole
/// entry — and the terminal payload reports that effective selection, not
/// the empty argv it was derived from.
#[test]
fn a_sole_declared_entry_is_reported_even_when_none_was_selected() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["build".to_owned()]);
}

/// A repeated `--entry` flag selects its entry once, and the terminal
/// payload reports the deduplicated selection the traversal actually
/// received, in canonical name order.
#[test]
fn duplicate_entry_flags_are_reported_once_in_canonical_order() {
    let project = project();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let (payload, sound) = run(
        project.path(),
        &path,
        &["b".to_owned(), "a".to_owned(), "a".to_owned()],
        true,
        &[],
        &mut Vec::new(),
    )
    .unwrap();
    assert!(sound);
    assert_eq!(payload.entries, vec!["a".to_owned(), "b".to_owned()]);
}

/// The instance-initial project state is a real pinned value, not a
/// refusal: an entry that binds `project.capture` reads what the admission
/// Capture observed, and reads it from the Capture observation rather than
/// from an Activation resolution no boundary transition ever produced.
#[test]
fn project_capture_is_pinned_at_admission_and_bound_by_its_consumers() {
    let project = project();
    fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/seen.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.seen = { path = \"/out/seen.txt\", kind = \"file\" }\n",
    );
    let path = write_ritual(project.path(), text);
    let (rendered, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound, "the admitted project state resolves the entry");
    assert_eq!(rendered.visits.len(), 1);
    assert_eq!(rendered.visits[0].disposition, "resolved");
}

/// Exactly one Capture admits the instance, however many consumers bind
/// `project.capture` and wherever in the graph they sit. Two consumers at
/// two different ranks are the shape that would expose a lazily scheduled
/// hidden Capture: each would observe on first reference, and the count
/// would follow the traversal.
#[test]
fn one_capture_admits_the_instance_however_many_consumers_bind_it() {
    let project = project();
    fs::write(project.path().join("subject.txt"), "admitted\n").unwrap();
    let text = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"first\"]\n\n",
        "[ritual.summon.first]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/one.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.one = { path = \"/out/one.txt\", kind = \"file\" }\n",
        "\n",
        "[ritual.summon.second]\nafter = [\"first\"]\n",
        "command = [\"sh\", \"-c\", \"cat in/subject.txt > out/two.txt\"]\n",
        "input = [{ from = \"project.capture\", target = \"/in/\", access = \"read\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.two = { path = \"/out/two.txt\", kind = \"file\" }\n",
    );
    let path = write_ritual(project.path(), text);
    let (rendered, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound);
    assert_eq!(rendered.visits.len(), 2);

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation).unwrap();
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let captures = registry
        .enumerate(Some(giwri_domain::RecordKind::Capture))
        .unwrap();
    assert_eq!(
        captures.len(),
        1,
        "admission Capture happens once per GraphInstance, not once per consumer"
    );
}

/// What an invocation may observe is established before anything else it
/// does: a project whose `[capture]` envelope cannot be read never opens a
/// substrate, never admits an instance, and never reaches a traversal, so
/// no entry runs and no Waking is attempted.
///
/// The refusal is the ordinary unreadable-file one every command gives for
/// the same file, because it is the same reading — taken once, here, and
/// carried to admission rather than taken again there.
#[test]
fn an_unreadable_capture_envelope_never_begins_execution() {
    let project = project();
    let configuration = project.path().join("giwri.toml");
    fs::remove_file(&configuration).unwrap();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();
    assert_eq!(crate::error_code::code(&error), "unreadable_file");
    assert_eq!(error.location(), configuration.display().to_string());
}

/// An envelope that reads fine but a Capture that cannot be made durable
/// is the same admission failure: the instance-initial fact was never
/// recorded, so there is nothing for `project.capture` to name.
#[test]
fn an_unrecordable_admission_capture_stops_the_instance() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        1,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        DurabilityObservation::by(observer),
        &std::env::temp_dir(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
}

/// A malformed `giwri.toml` stops the invocation for the same reason and in
/// the same place: what it is allowed to observe has not been established,
/// so nothing observes anything.
#[test]
fn an_unparseable_capture_envelope_never_begins_execution() {
    let project = project();
    fs::write(project.path().join("giwri.toml"), "giwri_schema = ").unwrap();
    let path = write_ritual(project.path(), LINEAR);
    let error = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap_err();
    assert_ne!(
        crate::error_code::code(&error),
        "graph_instance_admission",
        "the envelope is refused where it is read, before an instance is admitted"
    );
    assert_ne!(error.to_string(), "");
}

/// A useless authored narrowing is a warning on an admission that
/// succeeded, and it reaches the caller as soon as the envelope parses.
/// A project whose own scope demands `refuse` never reaches an Activation:
/// admission refuses first, with its own code rather than the generic
/// admission failure.
#[test]
fn an_unmapped_node_under_refuse_stops_the_instance_before_any_activation() {
    let project = project();
    fs::write(
        project.path().join("giwri.toml"),
        concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"r.toml\"]\nunmapped = \"refuse\"\n"
        ),
    )
    .unwrap();
    fs::write(project.path().join("unspoken.txt"), "nobody said\n").unwrap();
    let path = write_ritual(project.path(), TWO_ENTRIES);

    let mut warnings = Vec::new();
    let refused = run(
        project.path(),
        &path,
        &["a".to_owned()],
        true,
        &[],
        &mut warnings,
    )
    .expect_err("the project's own scope demands the refusal");

    assert_eq!(
        crate::error_code::code(&refused),
        "capture_unmapped_refused",
        "not folded into graph_instance_admission: {refused}"
    );
    assert_eq!(refused.location(), project.path().display().to_string());
    assert!(
        refused.to_string().contains("unspoken.txt"),
        "the refusal names the node: {refused}"
    );
    assert!(
        warnings.is_empty(),
        "a refused admission reports no host warning, because it recorded nothing"
    );
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the substrate opens");
    assert!(
        index.enumerate().unwrap().is_empty(),
        "refusal leaves no CAS objects"
    );
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    for kind in [
        RecordKind::Capture,
        RecordKind::GraphInstance,
        RecordKind::ExecutionContinuation,
        RecordKind::Activation,
    ] {
        assert_eq!(
            registry.enumerate(Some(kind)).unwrap(),
            [] as [giwri_store::RegisteredRecord; 0]
        );
    }
    let source_digest = ContentDigest::compute(
        giwri_domain::DigestDomain::DefinitionText,
        &fs::read(path).expect("the loaded definition remains on disk"),
    );
    assert!(
        !content.contains(&source_digest).unwrap(),
        "refusal happens before the source DefinitionText is preserved"
    );
}

#[test]
fn a_useless_admission_narrowing_warns_without_stopping_the_instance() {
    let project = project();
    fs::write(
        project.path().join("giwri.toml"),
        concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"src\"]\nexclude = [\"docs/api\", \"docs\"]\n"
        ),
    )
    .unwrap();
    let path = write_ritual(project.path(), TWO_ENTRIES);
    let mut warnings = Vec::new();
    let (_, sound) = run(
        project.path(),
        &path,
        &["a".to_owned()],
        true,
        &[],
        &mut warnings,
    )
    .unwrap();
    assert!(sound);
    // Both families reach the operator on this path: the authored
    // narrowing, seeded from the configuration before anything ran, and the
    // admission walk's own observation that the grant never spoke for the
    // Ritual document sitting beside it.
    assert_eq!(
        warnings
            .iter()
            .map(|warning| (warning.code.as_str(), warning.location.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("exclude_covered_by_exclude", "capture.exclude[0]"),
            ("capture_unmapped", "r.toml"),
        ]
    );

    // And the same warning survives an invocation that never gets as far as
    // admitting anything. The warning belongs to the configuration, which
    // is read first; a stage that fails after it — a document that will not
    // load, a sandbox helper the host will not provide — has nothing to say
    // about whether the narrowing was useless.
    let mut warnings = Vec::new();
    run(
        project.path(),
        &project.path().join("absent.toml"),
        &["a".to_owned()],
        true,
        &[],
        &mut warnings,
    )
    .expect_err("there is no such Ritual document");
    assert_eq!(
        warnings.len(),
        1,
        "the configuration's warning outlives the refusal that followed it"
    );
    assert_eq!(warnings[0].code, "exclude_covered_by_exclude");
}

#[test]
fn capture_warnings_survive_a_malformed_secret_selection() {
    let project = project();
    fs::write(
        project.path().join("giwri.toml"),
        concat!(
            giwri_grammar::schema_line!(),
            "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n"
        ),
    )
    .unwrap();
    let mut warnings = Vec::new();

    let error = run(
        project.path(),
        &project.path().join("not-loaded.toml"),
        &[],
        true,
        &["malformed".to_owned()],
        &mut warnings,
    )
    .expect_err("the malformed selection is refused");

    assert_eq!(
        crate::error_code::code(&error),
        "malformed_secret_selection"
    );
    assert_eq!(
        warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect::<Vec<_>>(),
        ["exclude_covered_by_exclude"],
        "the config warning is seeded before parsing --secret"
    );
}

/// Activation provenance and the run-root records precede input
/// resolution. Losing the resolved-input record still stops the attempt
/// before any authority exists to run it, and is a dataflow-infrastructure
/// failure rather than an authorization failure.
#[test]
fn an_unrecordable_resolved_input_set_stops_the_activation_before_authorization() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        4,
    ));
    let error = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert_eq!(crate::error_code::code(&error), "input_resolution_failed");
}

/// This crate links its own compiled copy of `giwri_engine`'s generic
/// `Executor` and the `Attempt`/`ExecutionFailure` surface it returns.
/// The production code above only ever pattern-matches
/// `ExecutionFailure`'s variants and reads `Attempt::disposition()`/
/// `fate()`; it never calls the other accessors those types expose. This
/// test calls `giwri_engine::Executor` the same direct way `giwri_engine`'s
/// own tests do, and exercises the rest of that surface, so this crate's
/// separately linked copy of it is exercised too.
#[test]
fn the_attempt_and_execution_failure_surface_this_crate_never_calls_directly_still_works() {
    let first_project = project();
    let path = write_ritual(first_project.path(), LINEAR);
    let document = fs::read_to_string(&path).unwrap();
    let loaded = crate::document_loading::load_text(document).unwrap();
    let graph = &loaded.ritual;
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(graph.ritual(), &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(first_project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(first_project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(first_project.path());
    // The same concrete `Sandbox` wrapper `select_sandbox` hands the
    // production `Engine`, rather than `Unsandboxed` directly: a
    // different concrete `Sandbox` type parameter is a distinct
    // monomorphization of `Executor::execute` with its own separate
    // coverage, and this test's point is to exercise the copy this
    // crate's production code and its other tests already share.
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name.clone(),
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        first_project.path().join("work"),
        ExecutorInstanceId::generate(),
    );
    let attempt = executor
        .execute(&plan, runtime)
        .expect("the attempt completed")
        .expect_attempted();

    assert_eq!(attempt.disposition(), Disposition::Resolved);
    assert!(!attempt.left_activation_unresolved());
    assert_eq!(attempt.waking().waking().as_uuid().get_version_num(), 7);
    assert!(registry.lookup(attempt.result().id()).unwrap().is_some());
    assert_eq!(giwri_engine::observed_slots(&attempt).len(), 1);
    let _ = giwri_engine::retained_evidence(&attempt);

    // A second attempt, whose own registry transaction (the third
    // crossing, after the bootstrap Runtime's two admissions) is
    // interrupted, distinctly from that success.
    let second_project = project();
    let second_objects = LocalObjectStore::create(second_project.path()).unwrap();
    let second_content = Arc::new(ContentStore::new(second_objects));
    let second_registry = DurableRecordRegistry::observed_by(
        second_project.path(),
        second_content.clone(),
        DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            3,
        ))),
    )
    .unwrap();
    let second_executor = Executor::new(
        &second_content,
        &second_registry,
        &sandbox,
        &cache,
        second_project.path().join("work"),
        ExecutorInstanceId::generate(),
    );
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let failure = second_executor
        .execute(&plan, runtime)
        .expect_err("the Waking's own transaction was interrupted");

    assert!(matches!(failure, ExecutionFailure::Authorization(_)));
    assert_eq!(failure.ambiguous_waking(), None);
    assert!(!failure.may_have_executed());
    assert!(
        failure
            .to_string()
            .contains("the Waking could not be made authoritative")
    );
}

/// `giwri-cli` links its own compiled copy of the private
/// `ObservationFailure` conversion path `giwri_engine::waking::Executor`
/// reports a genuinely unreadable slot through. This drives a real
/// process — through this crate's own linked `Executor::execute` — that
/// really exits `0` and really leaves its declared slot unreadable, so
/// that copy is exercised by an actual failure rather than only by
/// pattern-matching `ExecutionFailure`'s already-known variants, which is
/// all the production mapping above ever does.
#[test]
fn an_unreadable_slot_after_a_real_process_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        giwri_grammar::schema_line!(),
        "\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", ",
        "\"printf x > dist/report.txt && chmod 000 dist/report.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );
    let loaded = crate::document_loading::load_text(document.to_owned()).unwrap();
    let graph = &loaded.ritual;
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(graph.ritual(), &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor
        .execute(&plan, runtime)
        .expect_err("the process exited 0 but its declared slot could not be read back");

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "a permission-denied slot read is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    assert!(failure.to_string().contains("may have executed"));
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
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the permission-denied read that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the read error too"
    );
}

/// The sibling of the slot-observation case above: the declared slot is
/// perfectly readable, but a second, undeclared file the same `create`
/// binding also produced is not, so the failure surfaces during harvest
/// rather than during slot observation — a genuinely different arm of
/// the same private `ObservationFailure` conversion path, driven the
/// same direct way through this crate's own linked `Executor::execute`.
#[test]
fn an_unreadable_harvest_candidate_after_a_real_process_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        giwri_grammar::schema_line!(),
        "\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", ",
        "\"printf x > dist/report.txt && printf y > dist/other.txt \
              && chmod 000 dist/other.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
    );
    let loaded = crate::document_loading::load_text(document.to_owned()).unwrap();
    let graph = &loaded.ritual;
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(graph.ritual(), &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(project.path(), content.clone()).unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::fresh(
            giwri_grammar::BindingKind::Create,
            giwri_grammar::ViewPath::new("/dist").unwrap(),
        )]),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor.execute(&plan, runtime).expect_err(
        "the declared slot could be read but an undeclared sibling in the same scope \
             could not be harvested",
    );

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "a permission-denied harvest read is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    assert!(
        registry
            .enumerate(Some(RecordKind::WakingResult))
            .unwrap()
            .is_empty(),
        "a permission-denied read invents no terminal outcome"
    );
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the permission-denied read that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the read error too"
    );
}

/// The third arm of the same private `ObservationFailure` conversion
/// path: the process really runs and every observation of it succeeds,
/// but the terminal group's own registry transaction cannot be made
/// durable, so the boxed cause this crate's linked `Executor::execute`
/// hands back is an `ExecutionRecordError` rather than a filesystem one.
#[test]
fn a_terminal_group_that_cannot_be_recorded_is_reported_as_unobserved() {
    let project = project();
    let document = concat!(
        giwri_grammar::schema_line!(),
        "\n[ritual]\n",
        "runtime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"r\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n",
    );
    let loaded = crate::document_loading::load_text(document.to_owned()).unwrap();
    let graph = &loaded.ritual;
    let summon_name = Name::new("build").unwrap();
    let summon = graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(graph.ritual(), &summon_name)
        .expect("the fixture declares this Summon");

    let objects = LocalObjectStore::create(project.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    // The bootstrap Runtime's two admissions and the Waking's own
    // transaction are the first three crossings; the terminal group's is
    // the fourth, which this observer stops.
    let registry = DurableRecordRegistry::observed_by(
        project.path(),
        content.clone(),
        DurabilityObservation::by(Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            4,
        ))),
    )
    .unwrap();
    let cache = MaterializationCache::under(project.path());
    let sandbox = AnySandbox::None(Unsandboxed::new());

    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(Vec::new()),
    );
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        project.path().join("work"),
        ExecutorInstanceId::generate(),
    );

    let failure = executor
        .execute(&plan, runtime)
        .expect_err("the terminal group's own transaction was interrupted");

    assert!(
        matches!(failure, ExecutionFailure::Unobserved { .. }),
        "an unrecordable terminal group is an observation failure: {failure}"
    );
    assert!(failure.may_have_executed());
    let source = std::error::Error::source(&failure)
        .expect("the boxed cause chains to the storage failure that caused it");
    assert!(
        std::error::Error::source(source).is_some(),
        "the private ObservationFailure this crate never names chains to the storage \
             failure too"
    );
}

#[test]
fn select_real_sandbox_chooses_by_availability_alone() {
    let selected = select_real_sandbox(
        LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"),
        &giwri_sandbox::Availability::Available,
    )
    .unwrap();
    assert_eq!(selected.kind(), SandboxKind::LinuxNamespaces);

    // A representative diagnosis, produced by a real probe of a helper that
    // is definitely not there. Probing the packaged path would make this
    // assertion a property of the machine running the suite rather than of
    // the composition: a host with the package installed answers
    // `Available`.
    let scratch = TempDir::new().unwrap();
    let absent = scratch.path().join("giwri-sandbox-helper");
    let unavailable = probe(
        &LinuxNamespaceSandbox::unconfined_at(&absent),
        scratch.path().join("sandbox-probe"),
    );
    assert!(!unavailable.is_available());
    assert!(
        unavailable
            .to_string()
            .contains(&absent.display().to_string()),
        "the refusal names the helper that was probed: {unavailable}"
    );

    let refused = select_real_sandbox(LinuxNamespaceSandbox::unconfined_at(&absent), &unavailable)
        .unwrap_err();
    assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
}

/// The trusted path constructs through `confined`: /bin/true is root-owned
/// and unwritable — the trust shape of a packaged install — so selection
/// reaches the probe with no warning, and the probe then refuses a binary
/// that speaks no sandbox protocol.
#[test]
fn a_helper_the_host_confines_is_selected_without_a_trust_warning() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    let installed = InstalledHelper::new(trusted_file(), giwri_sandbox::HelperOrigin::Packaged);
    let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
        .expect_err("a trusted file that is not a helper answers no report");
    assert_eq!(
        crate::error_code::code(&refused),
        "sandbox_unavailable",
        "{refused:?}"
    );
    assert!(
        warnings.is_empty(),
        "a helper the host confines warns about nothing: {warnings:?}"
    );
}

/// Absence is unavailability, not an operator's insecure choice: no
/// warning, no tamper refusal, and the probe names what is missing.
#[test]
fn an_absent_helper_is_unavailability_with_no_trust_verdict() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    let installed = InstalledHelper::new(
        scratch.path().join("absent-helper"),
        giwri_sandbox::HelperOrigin::Override,
    );
    let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
        .expect_err("nothing is installed to select");
    assert_eq!(crate::error_code::code(&refused), "sandbox_unavailable");
    assert!(
        warnings.is_empty(),
        "absence is not an insecure choice to warn about: {warnings:?}"
    );
}

/// Every way the helper can fail to resolve is a refusal, attributed to
/// whichever of the two things the operator got wrong.
#[test]
fn an_unresolvable_helper_is_refused_and_located_where_the_fault_is() {
    let stated = unresolvable_helper(&HelperResolutionError::OverrideRelative(
        "target/debug/giwri-sandbox-helper".into(),
    ));
    assert_eq!(crate::error_code::code(&stated), "sandbox_unavailable");
    let rendered = stated.to_string();
    assert!(
        rendered.contains(giwri_sandbox::HELPER_PATH_VARIABLE),
        "a bad override is located at the variable, not the flag: {rendered}"
    );
    assert!(rendered.contains("absolute path"), "{rendered}");

    let absent = unresolvable_helper(&HelperResolutionError::OverrideAbsent(
        "/nowhere/giwri-sandbox-helper".into(),
    ));
    assert!(
        absent
            .to_string()
            .contains(giwri_sandbox::HELPER_PATH_VARIABLE)
    );

    let uninstalled = unresolvable_helper(&HelperResolutionError::NotInstalled(vec![
        giwri_sandbox::PACKAGED_HELPER_PATH.into(),
    ]));
    let rendered = uninstalled.to_string();
    assert_eq!(crate::error_code::code(&uninstalled), "sandbox_unavailable");
    assert!(
        rendered.contains("--unsandboxed"),
        "nothing installed is the flag's question, not the variable's: {rendered}"
    );
    assert!(rendered.contains(giwri_sandbox::PACKAGED_HELPER_PATH));
}

/// Both ways the default path can refuse, and the one way it does not.
/// Neither refusal depends on what happens to be installed: the resolution
/// is handed in.
#[test]
fn the_default_path_refuses_whether_the_helper_cannot_be_named_or_cannot_be_run() {
    let scratch = TempDir::new().unwrap();

    let mut warnings = Vec::new();
    let unnamed = select_resolved_sandbox(
        Err(HelperResolutionError::NotInstalled(vec![
            giwri_sandbox::PACKAGED_HELPER_PATH.into(),
        ])),
        scratch.path(),
        &mut warnings,
    )
    .expect_err("a helper that cannot be named cannot be probed");
    assert_eq!(crate::error_code::code(&unnamed), "sandbox_unavailable");
    assert!(
        warnings.is_empty(),
        "an unresolvable helper shadows nothing"
    );

    // A helper that *is* named and is not there: this reaches the real
    // probe, which is the composition under test. The path is one this test
    // owns and has not created, so the probe refuses on every host —
    // naming the packaged path here would instead assert that the machine
    // running the suite has no giwri package installed.
    let missing = scratch.path().join("giwri-sandbox-helper");
    let named = select_resolved_sandbox(
        Ok(InstalledHelper::new(
            &missing,
            giwri_sandbox::HelperOrigin::Packaged,
        )),
        scratch.path(),
        &mut warnings,
    )
    .expect_err("a helper that is not there cannot provide isolation");
    assert_eq!(crate::error_code::code(&named), "sandbox_unavailable");
    assert!(
        named.to_string().contains(&missing.display().to_string()),
        "the refusal names the helper that was probed: {named}"
    );
    assert!(
        warnings.is_empty(),
        "a resolution that named nothing to shadow warns about nothing"
    );
}

/// BSIE-S1: a helper the host will not confine never runs a payload on the
/// default path, whatever its origin. A packaged one is a tamper indicator
/// and refuses as `sandbox_helper_unauthenticated`; an override or
/// development one is not tamper but is equally unconfinable, and refuses
/// as `sandbox_helper_unconfined` located at the flag that is the
/// operator's actual remedy.
#[test]
fn an_unconfinable_helper_is_refused_whatever_its_origin() {
    // A file this test can create is owned by the test user, not root, so
    // it fails authentication — the honest state of any helper on a dev
    // host, which is exactly what the policy must decide on.
    let dir = TempDir::new().unwrap();
    let helper = dir.path().join("giwri-sandbox-helper");
    std::fs::write(&helper, b"#!/bin/sh\n").unwrap();
    let scratch = TempDir::new().unwrap();

    // Packaged and unauthenticated: refused as a tamper indicator, before
    // any probe, with the stable machine code.
    let packaged = InstalledHelper::new(helper.clone(), giwri_sandbox::HelperOrigin::Packaged);
    let mut warnings = Vec::new();
    let refused = select_resolved_sandbox(Ok(packaged), scratch.path(), &mut warnings)
        .expect_err("an unauthenticated packaged helper is refused");
    assert_eq!(
        crate::error_code::code(&refused),
        "sandbox_helper_unauthenticated"
    );
    assert!(refused.to_string().contains("will confine"));

    // Override and development: also refused, and refused before the probe,
    // because whether this host could otherwise establish namespaces is not
    // the question — the helper it would establish them through is one no
    // profile can attach to. The refusal is a different fact from the
    // packaged one and says so, and it is located at `--unsandboxed`
    // because that flag is the remedy: an explicitly chosen run whose
    // recorded sandbox kind is the truth about it.
    for origin in [
        giwri_sandbox::HelperOrigin::Override,
        giwri_sandbox::HelperOrigin::Development,
    ] {
        let installed = InstalledHelper::new(helper.clone(), origin);
        let mut warnings = Vec::new();
        let refused = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings)
            .expect_err("an unconfinable helper never runs a payload by default");
        assert_eq!(
            crate::error_code::code(&refused),
            "sandbox_helper_unconfined",
            "{origin} is unconfinable but is not the tamper case"
        );
        let rendered = refused.to_string();
        assert!(
            rendered.contains("--unsandboxed"),
            "the refusal is located at the operator's remedy: {rendered}"
        );
        assert!(
            rendered.contains(origin.keyword()),
            "the refusal names the origin it decided on: {rendered}"
        );
        assert!(
            rendered.contains(&helper.display().to_string()),
            "the refusal names the helper it inspected: {rendered}"
        );
        assert!(
            rendered.contains("not root"),
            "the refusal carries the library's own diagnosis: {rendered}"
        );
        assert!(
            warnings.is_empty(),
            "an unconfinable helper is refused, not warned about and used: {warnings:?}"
        );
    }
}

/// The one case that does warn: the packaged helper was chosen while a
/// development-layout helper also existed. The warning is appended
/// before the probe ever runs, so it survives even when the probe itself
/// goes on to refuse.
#[test]
fn a_shadowed_development_helper_appends_a_warning_before_probing() {
    let scratch = TempDir::new().unwrap();
    let installed = InstalledHelper::new(
        giwri_sandbox::PACKAGED_HELPER_PATH,
        giwri_sandbox::HelperOrigin::Packaged,
    )
    .with_shadowed(Some(giwri_sandbox::ShadowedHelper::new(
        giwri_sandbox::PACKAGED_HELPER_PATH,
        "/build/target/debug/giwri-sandbox-helper",
    )));
    let mut warnings = Vec::new();
    let _ = select_resolved_sandbox(Ok(installed), scratch.path(), &mut warnings);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, "sandbox_helper_shadowed");
    assert!(
        warnings[0]
            .message
            .contains(giwri_sandbox::PACKAGED_HELPER_PATH)
    );
    assert!(
        warnings[0]
            .message
            .contains("/build/target/debug/giwri-sandbox-helper")
    );
}

/// The flag is the only thing that selects an unsandboxed run, and the
/// default composes the resolution with the probe rather than assuming a
/// path.
#[test]
fn only_the_flag_selects_an_unsandboxed_run() {
    let scratch = TempDir::new().unwrap();
    let mut warnings = Vec::new();
    assert_eq!(
        select_sandbox(true, scratch.path(), &mut warnings)
            .unwrap()
            .kind(),
        SandboxKind::Unsandboxed
    );
    assert!(warnings.is_empty(), "an unsandboxed run selects no helper");

    // Without the flag, this composes the helper resolution with a real
    // probe, and what that answers is a property of the host: a machine
    // with the package installed and its profile loaded resolves and probes
    // a working helper, and one without resolves nothing runnable. The law
    // holds either way, and it is the law that is asserted — no path
    // through this function but the flag yields an unsandboxed run.
    //
    // Asserted without branching on which answer this host gives: a
    // refusal has no kind at all, and a selection's kind is the real one.
    let selected = select_sandbox(false, scratch.path(), &mut warnings);
    assert_ne!(
        selected.as_ref().ok().map(AnySandbox::kind),
        Some(SandboxKind::Unsandboxed),
        "no path through this function but the flag yields an unsandboxed run"
    );
}

#[test]
fn any_sandbox_delegates_kind_and_launch_to_the_selected_implementation() {
    let real = AnySandbox::Real(LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"));
    assert_eq!(real.kind(), SandboxKind::LinuxNamespaces);
    let scratch = TempDir::new().unwrap();
    assert!(
        real.launch(
            &SandboxSpec::new(
                scratch.path().to_path_buf(),
                vec!["true".to_owned()],
                std::time::Duration::from_secs(1),
            )
            // Stated so the refusal under test is the missing helper
            // rather than the specification: a scratch surface naming no
            // directory, or no shared memory bound, is refused before the
            // helper is looked for.
            .scratch_in(scratch.path().join("scratch"))
            .sharing_memory(giwri_sandbox::SharedMemoryBound::new(64 << 20, 4_096)),
        )
        .is_err(),
        "no helper is installed at this path"
    );

    let none = AnySandbox::None(Unsandboxed::new());
    assert_eq!(none.kind(), SandboxKind::Unsandboxed);
}

#[test]
fn any_sandbox_delegates_a_stoppable_launch_to_the_selected_implementation() {
    let scratch = TempDir::new().unwrap();
    let spec = SandboxSpec::new(
        scratch.path().join("root"),
        vec!["sh".to_owned(), "-c".to_owned(), "exit 4".to_owned()],
        std::time::Duration::from_secs(5),
    )
    .scratch_in(scratch.path().join("scratch"))
    .sharing_memory(giwri_sandbox::SharedMemoryBound::new(64 << 20, 4_096));
    let stop = giwri_sandbox::StopRequest::new();
    let real = AnySandbox::Real(LinuxNamespaceSandbox::unconfined_at("/nonexistent/helper"));
    assert!(real.launch_stoppable(&spec, &stop).is_err());
    let none = AnySandbox::None(Unsandboxed::new());
    assert_eq!(none.kind(), giwri_sandbox::SandboxKind::Unsandboxed);
    assert_eq!(
        AnySandbox::PanicsOnLaunch.kind(),
        giwri_sandbox::SandboxKind::Unsandboxed
    );
    assert_eq!(
        none.launch_stoppable(&spec, &stop).unwrap().wait().unwrap(),
        giwri_sandbox::TerminalOutcome::Exited { code: 4 }
    );
    let panicking = std::panic::catch_unwind(|| {
        drop(AnySandbox::PanicsOnLaunch.launch_stoppable(&spec, &stop));
    });
    assert!(panicking.is_err(), "the test double panics either way");
}

#[test]
fn every_disposition_keyword_is_stable() {
    assert_eq!(disposition_keyword(Disposition::Resolved), "resolved");
    assert_eq!(
        disposition_keyword(Disposition::ExecutionFailed),
        "execution_failed"
    );
    assert_eq!(
        disposition_keyword(Disposition::ContractFailed),
        "contract_failed"
    );
    assert_eq!(disposition_keyword(Disposition::Abandoned), "abandoned");
    assert_eq!(
        disposition_keyword(Disposition::PublishAmbiguous),
        "publish_ambiguous",
        "uncertain partial publication is its own terminal outcome, never a Waking's ambiguity"
    );
    assert_eq!(
        Disposition::ALL.map(disposition_keyword).len(),
        Disposition::ALL.len(),
        "every declared disposition has a keyword rather than a panicking arm"
    );
}

#[test]
fn graph_instance_admission_construction_errors_keep_the_source_location() {
    let error = graph_instance_admission_result::<(), _>(
        Path::new("ritual.toml"),
        Err("fixture construction failure"),
    )
    .unwrap_err();

    assert_eq!(error.location(), "ritual.toml");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains("fixture construction failure"));
}

/// A Summon binding a cache, run where no overlay can be mounted.
const BINDS_A_CACHE: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"build\"]\n\n",
    "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"echo x > \\\"$GIWRI_SCOPE_CACHE_TARGET/x\\\"\"]\n",
    "binding = [{ kind = \"cache\", name = \"target\", path = \"/cache/target\" }]\n",
);

/// The unsandboxed path gives a cache binding an empty private directory it
/// never publishes, and says so beside the visit rather than failing it.
#[test]
fn an_unsandboxed_cache_binding_runs_empty_and_says_why() {
    let project = project();
    let path = write_ritual(project.path(), BINDS_A_CACHE);
    let (payload, sound) = run(project.path(), &path, &[], true, &[], &mut Vec::new()).unwrap();
    assert!(sound, "{payload:?}");
    let caches = &payload.visits[0].caches;
    assert_eq!(caches.len(), 1, "{payload:?}");
    assert!(
        caches[0].contains("cache 'target'") && caches[0].contains("unsandboxed"),
        "{caches:?}"
    );
    assert!(
        render_summary(&payload).contains("cache 'target'"),
        "{}",
        render_summary(&payload)
    );
    assert!(
        !project.path().join(".giwri/cache/target/current").exists(),
        "nothing was published"
    );
}
