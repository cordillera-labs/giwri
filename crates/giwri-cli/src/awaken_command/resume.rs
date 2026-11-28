//! Pinned `GraphInstance` branch reconstruction and continuation execution.

use super::{
    AnySandbox, AwakenPayload, ContentDigest, ContentStore, DurabilityObservation,
    DurableRecordRegistry, EffectiveConfigurationSnapshot, ExecutionContinuationId,
    ExecutionContinuationRecord, ExecutorInstanceId, GiwriError, GraphInstanceRecord,
    LocalObjectStore, MachineWarning, Name, Path, ProjectAnchor, ProjectConfig, RecordId,
    RecordKind, SandboxKind, Unsandboxed, capture_config_with_pinned_grant,
    graph_instance_admission_error, open_content_substrate_anchored, secret_source,
};
use std::collections::BTreeMap;

/// Resumes one verified leaf continuation using only its `GraphInstance` pins
/// and the branch-scoped records reconstructed from a single registry
/// snapshot. The current project root is reopened and verified, but its live
/// Capture grant never replaces the grant recorded at instance admission.
pub(super) fn run_resume_anchored_impl_with_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    max_in_flight: usize,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_impl_with_observation_and_policy(
        anchored,
        continuation,
        secret,
        warnings,
        DurabilityObservation::unobserved(),
        max_in_flight,
    )
}

#[cfg(test)]
pub(super) fn run_resume_anchored_impl_with_observation(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    warnings: &mut Vec<MachineWarning>,
    observation: DurabilityObservation,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_impl_with_observation_and_policy(
        anchored,
        continuation,
        secret,
        warnings,
        observation,
        1,
    )
}

pub(super) fn run_resume_anchored_impl_with_observation_and_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    warnings: &mut Vec<MachineWarning>,
    observation: DurabilityObservation,
    max_in_flight: usize,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let project_root = anchored.path();
    let current_config = crate::project_resolution::read_anchored_project(anchored)?;
    let secrets = secret_source(secret)?;

    crate::project_resolution::still_anchored(anchored)?;
    let (content, index) = open_content_substrate_anchored(anchored, &observation)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        continuation,
        &giwri_store::Promised::nothing(),
    )
    .map_err(refused_at(project_root))?;
    let parent = continuation_record_id(continuation);
    super::consumer::resume(
        super::consumer::ConsumerResume {
            content: content.as_ref(),
            registry: &registry,
            anchored,
            parent,
            current_config: &current_config,
            secrets: &secrets,
            max_in_flight,
        },
        branch,
        warnings,
    )
}

/// The executor profile the instance pinned, as this build's sandbox kind.
pub(super) fn pinned_sandbox_kind(
    instance: &GraphInstanceRecord,
    project_root: &Path,
) -> Result<SandboxKind, GiwriError> {
    SandboxKind::from_keyword(instance.executor_profile()).ok_or_else(|| {
        graph_instance_admission_error(
            project_root,
            format!(
                "the pinned executor profile '{}' is unsupported by this build",
                instance.executor_profile()
            ),
        )
    })
}

pub(super) fn resume_capture_config(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    current_config: &ProjectConfig,
    project_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<ProjectConfig, GiwriError> {
    let admission_capture = branch.admission_capture_record();
    // Recovery already matched this Capture's identity and tree to the
    // GraphInstance. Its invocation cause is a separate admission condition.
    if !matches!(
        admission_capture.authority().invocation(),
        giwri_domain::InvocationCause::InstanceAdmission { .. }
    ) {
        return Err(graph_instance_admission_error(
            project_root,
            "the GraphInstance does not link to a valid instance-admission Capture".to_owned(),
        ));
    }
    validate_tree_closure(content, admission_capture.tree()).map_err(refused_at(project_root))?;
    let config = capture_config_with_pinned_grant(
        current_config,
        admission_capture.source().include(),
        admission_capture.source().exclude(),
        admission_capture.source().reserved(),
    )
    .map_err(refused_at(project_root))?;
    warnings.extend(crate::capture_warning_report::capture_warnings(&config));
    Ok(config)
}

/// The one refusal every pinned-history failure of a resume becomes, located
/// at the project root: shared, so each failure path reaches the same code.
fn refused_at<E: std::fmt::Display>(project_root: &Path) -> impl Fn(E) -> GiwriError + '_ {
    move |error| graph_instance_admission_error(project_root, error.to_string())
}

/// Verifies that the admission tree and every value beneath it is
/// available, before a child continuation is admitted to read it.
fn validate_tree_closure(
    content: &ContentStore<LocalObjectStore>,
    root: ContentDigest,
) -> Result<(), String> {
    let mut pending = vec![root];
    let mut seen = std::collections::HashSet::new();
    while let Some(digest) = pending.pop() {
        if !seen.insert(digest) {
            continue;
        }
        // One refusal for either shape: what matters is the digest that is gone.
        let children = if digest.domain() == giwri_domain::DigestDomain::Tree {
            content.load_tree(&digest).map(|tree| {
                tree.entries()
                    .iter()
                    .map(|entry| *entry.child())
                    .collect::<Vec<_>>()
            })
        } else {
            content.load(&digest).map(|_| Vec::new())
        }
        .map_err(|error| format!("required immutable value {digest} is unavailable: {error}"))?;
        pending.extend(children);
    }
    Ok(())
}

pub(super) fn load_pinned_invocation_facts(
    content: &ContentStore<LocalObjectStore>,
    record: Option<&giwri_engine::InvocationValuesRecord>,
    effective: &EffectiveConfigurationSnapshot,
    arguments_declared: &BTreeMap<Name, giwri_grammar::ArgumentDefinition>,
    project_root: &Path,
) -> Result<
    (
        giwri_engine::InvocationValues,
        Option<giwri_engine::InvocationValuesRecord>,
    ),
    GiwriError,
> {
    let Some(arguments) = effective.arguments() else {
        return Ok((
            giwri_engine::InvocationValues::from_pinned(&BTreeMap::new(), &BTreeMap::new())
                .expect("an empty legacy invocation set is valid"),
            None,
        ));
    };
    let Some(record) = record else {
        if !arguments.is_empty() {
            return Err(graph_instance_admission_error(
                project_root,
                "the selected GraphInstance has no validated root InvocationValues fact".to_owned(),
            ));
        }
        // Pre-typed-input histories can carry the V2 empty-argument
        // configuration shape without an InvocationValues observation.  They
        // cannot possibly deliver an invocation value, so retain readability.
        return Ok((
            giwri_engine::InvocationValues::from_pinned(&BTreeMap::new(), &BTreeMap::new())
                .expect("an empty legacy invocation set is valid"),
            None,
        ));
    };
    if !record.matches_configuration(effective) {
        return Err(graph_instance_admission_error(
            project_root,
            "the InvocationValues fact does not match the pinned effective configuration"
                .to_owned(),
        ));
    }

    let mut declarations = BTreeMap::new();
    for (name, definition) in arguments_declared {
        declarations.insert(
            name.clone(),
            giwri_engine::ArgumentDeclaration::new(
                definition.shape.clone(),
                definition.default.clone(),
            )
            .expect("the pinned ValidatedRitual has shape-compatible argument defaults"),
        );
    }
    // EffectiveConfigurationSnapshot constructors and its decoder enforce
    // strict ordering and unique argument names, so this map cannot replace a
    // prior value for a valid pinned snapshot.
    let pinned = arguments
        .iter()
        .map(|argument| {
            Ok((
                argument.name().clone(),
                (
                    argument.origin(),
                    load_pinned_argument_value(
                        content,
                        argument.name(),
                        argument.value(),
                        project_root,
                    )?,
                ),
            ))
        })
        .collect::<Result<BTreeMap<_, _>, GiwriError>>()?;
    let values = invocation_values_from_pinned(&declarations, &pinned, project_root)?;
    Ok((values, Some(record.clone())))
}

fn load_pinned_argument_value(
    content: &ContentStore<LocalObjectStore>,
    name: &Name,
    digest: ContentDigest,
    project_root: &Path,
) -> Result<giwri_domain::CanonicalJson, GiwriError> {
    let bytes = content.load(&digest).map_err(refused_at(project_root))?;
    decode_pinned_argument_bytes(name, digest, &bytes, project_root)
}

fn decode_pinned_argument_bytes(
    name: &Name,
    digest: ContentDigest,
    bytes: &[u8],
    project_root: &Path,
) -> Result<giwri_domain::CanonicalJson, GiwriError> {
    let value = giwri_domain::CanonicalJson::parse(bytes).map_err(|error| {
        graph_instance_admission_error(
            project_root,
            format!("pinned invocation value '{name}' is not canonical JSON: {error}"),
        )
    })?;
    if value.to_canonical_bytes() != bytes
        || giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::JsonValue, bytes)
            != digest
    {
        return Err(graph_instance_admission_error(
            project_root,
            format!("pinned invocation value '{name}' does not match its digest"),
        ));
    }
    Ok(value)
}

fn invocation_values_from_pinned(
    declarations: &BTreeMap<Name, giwri_engine::ArgumentDeclaration>,
    pinned: &BTreeMap<
        Name,
        (
            giwri_engine::InvocationValueOrigin,
            giwri_domain::CanonicalJson,
        ),
    >,
    project_root: &Path,
) -> Result<giwri_engine::InvocationValues, GiwriError> {
    match giwri_engine::InvocationValues::from_pinned(declarations, pinned) {
        Ok(values) => Ok(values),
        Err(error) => Err(graph_instance_admission_error(
            project_root,
            error.to_string(),
        )),
    }
}

/// Every unresolved Activation of a Summon `is_publish` names: a Publish
/// that may have changed the project before its outcome was recorded.
pub(super) fn unresolved_publish_activations<'b>(
    branch: &'b giwri_engine::BranchRecovery,
    is_publish: impl Fn(&Name) -> bool + 'b,
) -> impl Iterator<Item = &'b giwri_engine::ActivationFrontier> {
    branch.frontier().unresolved().filter(move |frontier| {
        branch
            .activation_records()
            .iter()
            .find(|record| record.activation_id() == frontier.activation())
            .is_some_and(|record| is_publish(record.summon()))
    })
}

/// Admit the child continuation that resumes `branch` from its direct
/// segment, before anything it does is recorded.
pub(super) fn admit_child_continuation(
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
    branch: &giwri_engine::BranchRecovery,
    parent: RecordId,
    max_in_flight: usize,
    project_root: &Path,
) -> Result<(ExecutionContinuationRecord, ExecutionContinuationId), GiwriError> {
    let child_id = RecordId::generate(RecordKind::ExecutionContinuation);
    let child = ExecutionContinuationRecord::child(
        child_id,
        branch.graph_instance(),
        parent,
        branch
            .segments()
            .last()
            .map_or_else(Vec::new, |segment| segment.record_ids().to_vec()),
    )
    .expect("validated branch identities and its sorted direct segment form a valid child cut")
    .with_max_in_flight(
        u8::try_from(max_in_flight).expect("the public execution policy validates its worker cap"),
    )
    .expect("the public execution policy validates its worker cap");
    giwri_engine::admit_execution_continuation(content, registry, &child)
        .map_err(refused_at(project_root))?;
    let child_id = ExecutionContinuationId::from_uuid(child_id.as_uuid())
        .expect("a continuation RecordId contains a UUIDv7 identity");
    Ok((child, child_id))
}

pub(super) fn create_resume_workspace(
    executor_instance: ExecutorInstanceId,
    project_root: &Path,
) -> Result<tempfile::TempDir, GiwriError> {
    map_resume_workspace(
        tempfile::Builder::new()
            .prefix(&format!("giwri-resume-{executor_instance}-"))
            .tempdir(),
        project_root,
    )
}

pub(super) fn map_resume_workspace(
    result: std::io::Result<tempfile::TempDir>,
    project_root: &Path,
) -> Result<tempfile::TempDir, GiwriError> {
    match result {
        Ok(workspace) => Ok(workspace),
        Err(error) => Err(graph_instance_admission_error(
            project_root,
            format!("cannot create workspace: {error}"),
        )),
    }
}

pub(super) fn resumed_sandbox(
    sandbox_kind: SandboxKind,
    launches_payload: bool,
    workspace: &Path,
    warnings: &mut Vec<MachineWarning>,
    select_linux: impl FnOnce(bool, &Path, &mut Vec<MachineWarning>) -> Result<AnySandbox, GiwriError>,
) -> Result<AnySandbox, GiwriError> {
    match (sandbox_kind, launches_payload) {
        (SandboxKind::LinuxNamespaces, true) => select_linux(false, workspace, warnings),
        (SandboxKind::Unsandboxed, _) | (SandboxKind::LinuxNamespaces, false) => {
            Ok(AnySandbox::None(Unsandboxed::new()))
        }
    }
}

pub(super) fn continuation_record_id(continuation: ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("a continuation identity is a valid typed record id")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A Ritual whose one argument bounds a loop.
    fn bounded_graph() -> giwri_ritual::ValidatedConsumerRitual {
        let document = giwri_grammar::ConsumerRitualDocument::parse(concat!(
            "giwri_schema = \"0.6.0\"\n",
            "[ritual]\nname = \"bounded-resume-tests\"\n",
            "entries = [\"iterate\"]\ndefault-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "[ritual.argument.rounds]\nkind = \"json\"\n",
            "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n",
            "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
            "input = [{ from = \"invocation.rounds\", target = \"/rounds.json\", access = \"read\" }]\n",
        ))
        .expect("the bounded resume test Ritual parses");
        giwri_ritual::ValidatedConsumerRitual::validate(document.ritual)
            .expect("the bounded resume test Ritual is valid")
    }

    #[test]
    fn pinned_invocation_loading_preserves_legacy_and_empty_argument_histories() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = bounded_graph();
        let entries = graph.ritual().entries.clone();

        let legacy = EffectiveConfigurationSnapshot::new(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        );
        let (legacy_values, legacy_record) = load_pinned_invocation_facts(
            &content,
            None,
            &legacy,
            &graph.ritual().arguments,
            root.path(),
        )
        .expect("legacy V1 histories have no typed argument record");
        assert_eq!(legacy_values.values().len(), 0);
        assert!(legacy_record.is_none());

        let empty_values =
            giwri_engine::InvocationValues::from_pinned(&BTreeMap::new(), &BTreeMap::new())
                .expect("an empty typed argument set is valid");
        let empty_v2 = EffectiveConfigurationSnapshot::with_invocation_values(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
            &empty_values,
        );
        let (v2_values, v2_record) = load_pinned_invocation_facts(
            &content,
            None,
            &empty_v2,
            &graph.ritual().arguments,
            root.path(),
        )
        .expect("pre-typed histories with no arguments remain readable");
        assert_eq!(v2_values.values().len(), 0);
        assert!(v2_record.is_none());
    }

    #[test]
    fn pinned_nonempty_invocation_history_requires_its_root_fact() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = bounded_graph();
        let entries = graph.ritual().entries.clone();
        let declarations = graph
            .ritual()
            .arguments
            .iter()
            .map(|(name, definition)| {
                (
                    name.clone(),
                    giwri_engine::ArgumentDeclaration::new(
                        definition.shape.clone(),
                        definition.default.clone(),
                    )
                    .expect("the validated definition has compatible defaults"),
                )
            })
            .collect();
        let values = giwri_engine::InvocationValues::resolve(&declarations, &BTreeMap::new())
            .expect("the bounded fixture has a default invocation value");
        let effective = EffectiveConfigurationSnapshot::with_invocation_values(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
            &values,
        );

        let error = load_pinned_invocation_facts(
            &content,
            None,
            &effective,
            &graph.ritual().arguments,
            root.path(),
        )
        .expect_err("nonempty pinned V2 arguments require their admitted root fact");

        assert!(
            error
                .to_string()
                .contains("no validated root InvocationValues fact")
        );
    }

    #[test]
    fn pinned_invocation_fact_must_match_the_effective_argument_values() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = bounded_graph();
        let entries = graph.ritual().entries.clone();
        let declarations = graph
            .ritual()
            .arguments
            .iter()
            .map(|(name, definition)| {
                (
                    name.clone(),
                    giwri_engine::ArgumentDeclaration::new(
                        definition.shape.clone(),
                        definition.default.clone(),
                    )
                    .expect("the validated definition has compatible defaults"),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let effective_values =
            giwri_engine::InvocationValues::resolve(&declarations, &BTreeMap::new()).unwrap();
        let effective = EffectiveConfigurationSnapshot::with_invocation_values(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
            &effective_values,
        );
        let recorded_values = giwri_engine::InvocationValues::from_pinned(
            &declarations,
            &BTreeMap::from([(
                Name::new("rounds").unwrap(),
                (
                    giwri_engine::InvocationValueOrigin::Provided,
                    giwri_domain::CanonicalJson::integer(1),
                ),
            )]),
        )
        .unwrap();
        let recorded_configuration = EffectiveConfigurationSnapshot::with_invocation_values(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
            &recorded_values,
        );
        let tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"admission tree");
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(giwri_domain::DigestDomain::DefinitionText, b"definition"),
            ContentDigest::compute(
                giwri_domain::DigestDomain::NormalizedDefinition,
                b"normalized",
            ),
            None,
            None,
            recorded_configuration.digest(),
            RecordId::generate(RecordKind::Capture),
            tree,
            giwri_engine::GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from(
                "/fixture/ritual.toml",
            )),
            giwri_domain::ObservationTimestamp::observe(giwri_domain::ClockQuality::Unknown),
            "test",
            "0.1.0",
            None,
        )
        .unwrap();
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let record = giwri_engine::InvocationValuesRecord::new(
            RecordId::generate(RecordKind::InvocationValues),
            &instance,
            &continuation,
            &recorded_configuration,
        )
        .unwrap();

        let error = load_pinned_invocation_facts(
            &content,
            Some(&record),
            &effective,
            &graph.ritual().arguments,
            root.path(),
        )
        .expect_err("the root fact cannot contradict its effective configuration");

        assert!(
            error
                .to_string()
                .contains("does not match the pinned effective configuration")
        );
    }

    #[test]
    fn pinned_invocation_facts_propagate_missing_content_as_admission_error() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = bounded_graph();
        let entries = graph.ritual().entries.clone();
        let declarations = graph
            .ritual()
            .arguments
            .iter()
            .map(|(name, definition)| {
                (
                    name.clone(),
                    giwri_engine::ArgumentDeclaration::new(
                        definition.shape.clone(),
                        definition.default.clone(),
                    )
                    .expect("the bounded graph's argument declaration is valid"),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let values = giwri_engine::InvocationValues::resolve(&declarations, &BTreeMap::new())
            .expect("the bounded graph has a valid default argument");
        let effective = EffectiveConfigurationSnapshot::with_invocation_values(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
            &values,
        );
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(giwri_domain::DigestDomain::DefinitionText, b"definition"),
            ContentDigest::compute(
                giwri_domain::DigestDomain::NormalizedDefinition,
                b"normalized",
            ),
            None,
            None,
            effective.digest(),
            RecordId::generate(RecordKind::Capture),
            ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"admission tree"),
            giwri_engine::GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from(
                "/fixture/ritual.toml",
            )),
            giwri_domain::ObservationTimestamp::observe(giwri_domain::ClockQuality::Unknown),
            "test",
            "0.1.0",
            None,
        )
        .unwrap();
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .unwrap();
        let record = giwri_engine::InvocationValuesRecord::new(
            RecordId::generate(RecordKind::InvocationValues),
            &instance,
            &continuation,
            &effective,
        )
        .unwrap();

        let error = load_pinned_invocation_facts(
            &content,
            Some(&record),
            &effective,
            &graph.ritual().arguments,
            root.path(),
        )
        .expect_err("a matching InvocationValues pin still requires its immutable bytes");

        assert!(error.to_string().contains(root.path().to_str().unwrap()));
    }

    #[test]
    fn pinned_invocation_value_loading_reports_missing_and_malformed_content() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let project_root = Path::new("/fixture/project");
        let name = Name::new("rounds").unwrap();
        let missing = ContentDigest::compute(giwri_domain::DigestDomain::JsonValue, b"2");
        let missing_error = load_pinned_argument_value(&content, &name, missing, project_root)
            .expect_err("missing pinned content is a located admission error");
        assert!(missing_error.to_string().contains("fixture/project"));

        let malformed = content
            .preserve(giwri_domain::DigestDomain::JsonValue, b"not json")
            .unwrap()
            .digest();
        let malformed_error = load_pinned_argument_value(&content, &name, malformed, project_root)
            .expect_err("non-JSON pinned content cannot become an invocation value");
        assert!(malformed_error.to_string().contains("not canonical JSON"));

        let valid_bytes = giwri_domain::CanonicalJson::integer(2).to_canonical_bytes();
        let wrong_digest = ContentDigest::compute(
            giwri_domain::DigestDomain::JsonValue,
            b"different canonical value",
        );
        let mismatch =
            decode_pinned_argument_bytes(&name, wrong_digest, &valid_bytes, project_root)
                .expect_err("canonical bytes must still match their pinned digest");
        assert!(mismatch.to_string().contains("does not match its digest"));
    }

    #[test]
    fn pinned_invocation_value_shape_failure_is_a_located_admission_error() {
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
                giwri_domain::CanonicalJson::integer(4),
            ),
        )]);

        let error =
            invocation_values_from_pinned(&declarations, &pinned, Path::new("/fixture/project"))
                .expect_err("a pinned value outside its authored shape is refused");
        assert!(error.to_string().contains("shape"));
    }

    #[test]
    fn workspace_creation_refusal_is_mapped_to_the_project_boundary() {
        let error = map_resume_workspace(
            Err(std::io::Error::other("injected workspace refusal")),
            Path::new("/fixture/project"),
        )
        .expect_err("workspace creation failure is a located admission refusal");

        assert!(error.to_string().contains("cannot create workspace"));
        assert!(error.to_string().contains("injected workspace refusal"));
    }

    #[test]
    fn a_payload_resume_selects_its_pinned_linux_sandbox() {
        let selected = Cell::new(false);
        let sandbox = resumed_sandbox(
            SandboxKind::LinuxNamespaces,
            true,
            Path::new("/tmp/resume-workspace"),
            &mut Vec::new(),
            |unsandboxed, _, _| {
                assert!(!unsandboxed, "resume follows the pinned sandbox profile");
                selected.set(true);
                Ok(AnySandbox::None(Unsandboxed::new()))
            },
        )
        .expect("the selected sandbox implementation answers");

        assert!(selected.get());
        assert!(matches!(sandbox, AnySandbox::None(_)));
    }
}
