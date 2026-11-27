//! Pinned `GraphInstance` branch reconstruction and continuation execution.

use super::{
    ActivationDecider, ActivationId, ActivationResolution, AdmissionCapture, AnySandbox,
    AwakenPayload, BoundaryCapture, BoundarySummon, ContentDigest, ContentStore, Disposition,
    DurabilityObservation, DurableRecordRegistry, EffectiveConfigurationSnapshot, Engine,
    ExecError, ExecErrorKind, ExecutionContinuationId, ExecutionContinuationRecord, Executor,
    ExecutorInstanceId, GiwriError, GraphInstanceRecord, LocalObjectStore, MachineWarning,
    MaterializationCache, Name, OutcomeReport, Path, ProjectAnchor, ProjectConfig, RecordId,
    RecordKind, ResumeReport, RouteSourceFacts, SandboxKind, SlotKind, Unsandboxed,
    ValidatedRitual, Write, capture_config_with_pinned_grant, graph_instance_admission_error,
    is_sound, launches_a_payload, open_content_substrate_anchored, outcome_report, payload,
    resolve_entry_selection, secret_source, select_sandbox, traversal_error_to_giwri,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Resumes one verified leaf continuation using only its `GraphInstance` pins
/// and the branch-scoped records reconstructed from a single registry
/// snapshot. The current project root is reopened and verified, but its live
/// Capture grant never replaces the grant recorded at instance admission.
pub(super) fn run_resume_anchored_impl_with_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    max_in_flight: usize,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_impl_with_observation_and_policy(
        anchored,
        continuation,
        secret,
        events_out,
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
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
    observation: DurabilityObservation,
) -> Result<(AwakenPayload, bool), GiwriError> {
    run_resume_anchored_impl_with_observation_and_policy(
        anchored,
        continuation,
        secret,
        events_out,
        warnings,
        observation,
        1,
    )
}

pub(super) fn run_resume_anchored_impl_with_observation_and_policy(
    anchored: &ProjectAnchor,
    continuation: ExecutionContinuationId,
    secret: &[String],
    events_out: Option<&mut dyn Write>,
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
    .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let parent = continuation_record_id(continuation);
    if branch.graph_instance_record().is_consumer_declared() {
        return super::consumer::resume(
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
        );
    }
    let prepared = prepare_resume(
        content.as_ref(),
        branch,
        &current_config,
        project_root,
        warnings,
    )?;
    if !prepared.has_work {
        return Ok(resume_no_work(&prepared, parent));
    }
    execute_resumed_branch(
        ResumeEnvironment {
            anchored,
            project_root,
            content: content.as_ref(),
            registry: &registry,
            parent,
            secrets: &secrets,
            max_in_flight,
        },
        prepared,
        events_out,
        warnings,
    )
}

pub(super) struct PreparedResume {
    branch: giwri_engine::BranchRecovery,
    loaded: crate::document_loading::Loaded,
    effective: EffectiveConfigurationSnapshot,
    selected: std::collections::BTreeSet<Name>,
    config: ProjectConfig,
    invocation_values: giwri_engine::InvocationValues,
    invocation_record: Option<giwri_engine::InvocationValuesRecord>,
    projection: ResumeProjection,
    pub(super) sandbox_kind: SandboxKind,
    has_work: bool,
}

#[derive(Clone, Copy)]
pub(super) struct ResumeEnvironment<'a> {
    pub(super) anchored: &'a ProjectAnchor,
    pub(super) project_root: &'a Path,
    pub(super) content: &'a ContentStore<LocalObjectStore>,
    pub(super) registry: &'a DurableRecordRegistry,
    pub(super) parent: RecordId,
    pub(super) secrets: &'a giwri_engine::InvocationSecretSource,
    pub(super) max_in_flight: usize,
}

pub(super) fn prepare_resume(
    content: &ContentStore<LocalObjectStore>,
    branch: giwri_engine::BranchRecovery,
    current_config: &ProjectConfig,
    project_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<PreparedResume, GiwriError> {
    // Recovery places a group stop in its lineage, but scheduling does not
    // honour one yet. Resuming would relaunch members the stop cancelled.
    if let Some(stop) = branch.group_stops().first() {
        return Err(graph_instance_admission_error(
            project_root,
            format!(
                "the branch carries group stop {}, which this build cannot resume past",
                stop.id()
            ),
        ));
    }
    let instance = branch.graph_instance_record();
    let config = resume_capture_config(content, &branch, current_config, project_root, warnings)?;
    let loaded = load_pinned_ritual(content, instance, project_root)?;
    let (effective, selected) =
        load_pinned_selection(content, instance, &loaded.graph, project_root)?;
    let (projection, has_work) =
        project_resumable_branch(&branch, content, &loaded.graph, &selected, project_root)?;
    let (invocation_values, invocation_record) =
        load_pinned_invocation(content, &branch, &effective, &loaded.graph, project_root)?;
    let sandbox_kind = pinned_sandbox_kind(instance, project_root)?;
    Ok(PreparedResume {
        branch,
        loaded,
        effective,
        selected,
        config,
        invocation_values,
        invocation_record,
        projection,
        sandbox_kind,
        has_work,
    })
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
    validate_content_ref(content, admission_capture.tree())
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    let config = capture_config_with_pinned_grant(
        current_config,
        admission_capture.source().include(),
        admission_capture.source().exclude(),
        admission_capture.source().reserved(),
    )
    .map_err(|error| graph_instance_admission_error(project_root, error))?;
    warnings.extend(crate::capture_warning_report::capture_warnings(&config));
    Ok(config)
}

pub(super) fn load_pinned_ritual(
    content: &ContentStore<LocalObjectStore>,
    instance: &GraphInstanceRecord,
    project_root: &Path,
) -> Result<crate::document_loading::Loaded, GiwriError> {
    let source_bytes = content
        .load(&instance.definition_text())
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let source_text = String::from_utf8(source_bytes).map_err(|error| {
        graph_instance_admission_error(
            project_root,
            format!("the pinned DefinitionText is not UTF-8: {error}"),
        )
    })?;
    let loaded = crate::document_loading::load_text(source_text)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    if loaded.identity.definition_text() != instance.definition_text()
        || Some(loaded.identity.normalized_definition()) != instance.normalized_ritual()
        || loaded.identity.normalized_fault_overlay() != instance.normalized_fault_overlay()
        || loaded.identity.normalized_run_metadata() != instance.normalized_run_metadata()
        || Some(giwri_ritual::elaborated_graph_digest(&loaded.graph)) != instance.elaborated_graph()
    {
        return Err(graph_instance_admission_error(
            project_root,
            "the pinned DefinitionText does not reproduce the GraphInstance's recorded identity"
                .to_owned(),
        ));
    }
    Ok(loaded)
}

pub(super) fn load_pinned_selection(
    content: &ContentStore<LocalObjectStore>,
    instance: &GraphInstanceRecord,
    graph: &ValidatedRitual,
    project_root: &Path,
) -> Result<
    (
        EffectiveConfigurationSnapshot,
        std::collections::BTreeSet<Name>,
    ),
    GiwriError,
> {
    let effective_bytes = content
        .load(&instance.effective_configuration())
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let effective = EffectiveConfigurationSnapshot::decode(&effective_bytes)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    if let Some(arguments) = effective.arguments() {
        for argument in arguments {
            validate_content_ref(content, argument.value())
                .map_err(|error| graph_instance_admission_error(project_root, error))?;
        }
    }
    // `ContentStore::load` verifies the requested digest against these bytes,
    // and `decode` recomputes the canonical EffectiveConfiguration digest.
    // Equality is therefore established by those two boundaries, not by a
    // separately reachable mismatch branch.
    let mut selected = std::collections::BTreeSet::new();
    if effective.selection_source() == giwri_engine::EntrySelectionSource::Explicit {
        selected.extend(effective.entries().iter().cloned());
    }
    let resolved_entries = resolve_entry_selection(graph, &selected).map_err(|error| {
        let detail = match error {
            giwri_engine::EntrySelectionError::UndeclaredEntry(name) => {
                format!("pinned entry '{name}' is not declared by the pinned Ritual")
            }
            giwri_engine::EntrySelectionError::NoEntrySelected(entries) => format!(
                "pinned automatic selection requires one entry; the Ritual declares {}",
                entries
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        graph_instance_admission_error(project_root, detail)
    })?;
    let effective_names: std::collections::BTreeSet<Name> =
        effective.entries().iter().cloned().collect();
    if resolved_entries != effective_names {
        return Err(graph_instance_admission_error(
            project_root,
            "the pinned entry selection does not reproduce the selected entries".to_owned(),
        ));
    }
    Ok((effective, selected))
}

/// Reconstruct the exact root invocation value set from the immutable
/// configuration and its admitted `InvocationValues` fact.  Current defaults
/// are deliberately not consulted on resume.
fn load_pinned_invocation(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    effective: &EffectiveConfigurationSnapshot,
    graph: &ValidatedRitual,
    project_root: &Path,
) -> Result<
    (
        giwri_engine::InvocationValues,
        Option<giwri_engine::InvocationValuesRecord>,
    ),
    GiwriError,
> {
    load_pinned_invocation_facts(
        content,
        branch.invocation_values_record(),
        effective,
        &graph.ritual().arguments,
        project_root,
    )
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
    let bytes = content
        .load(&digest)
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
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

pub(super) fn project_resumable_branch(
    branch: &giwri_engine::BranchRecovery,
    content: &ContentStore<LocalObjectStore>,
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
    project_root: &Path,
) -> Result<(ResumeProjection, bool), GiwriError> {
    if let Some(blocked) = branch.frontier().blocked().next() {
        return Err(graph_instance_admission_error(
            project_root,
            format!("{}; no child continuation was admitted", blocked.state()),
        ));
    }
    if let Some(publish) = unresolved_publish_activations(branch, |summon| {
        graph.ritual().summons.get(summon).is_some_and(|summon| {
            summon
                .boundary()
                .is_some_and(|boundary| matches!(boundary, BoundarySummon::Publish(_)))
        })
    })
    .next()
    {
        return Err(graph_instance_admission_error(
            project_root,
            format!(
                "unresolved Publish Activation {} may have changed the project before its outcome was recorded; explicit reconciliation is required and no child continuation was admitted",
                publish.activation()
            ),
        ));
    }
    let prior = prior_branch_activations(content, branch, graph)
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    let has_work = preflight_resume(
        graph,
        selected,
        &prior.activations,
        &prior.scoped_activations,
        &prior.loop_visits,
        &prior.next_loop_visits,
        &prior.last_reported_dispositions,
        &prior.route_targets,
        true,
    )
    .map_err(|error| graph_instance_admission_error(project_root, error))?;
    if !has_work {
        // Policy replay found no eligible undecided Activation. No settled
        // output is needed to report a terminal branch, and Collection-valued
        // results remain valid history even though this slice cannot route
        // collection inputs into new work.
        return Ok((ResumeProjection::default(), false));
    }
    let mut projection = project_branch_state(content, branch, graph, prior.activations)
        .map_err(|error| graph_instance_admission_error(project_root, error))?;
    projection.scoped_activations = prior.scoped_activations;
    projection.prior_activations.extend(
        projection
            .scoped_activations
            .values()
            .map(giwri_engine::ResumedActivation::activation),
    );
    projection.loop_visits = prior.loop_visits;
    projection.next_loop_visits = prior.next_loop_visits;
    Ok((projection, has_work))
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

pub(super) fn resume_no_work(prepared: &PreparedResume, parent: RecordId) -> (AwakenPayload, bool) {
    let result = AwakenPayload {
        entries: prepared
            .effective
            .entries()
            .iter()
            .map(ToString::to_string)
            .collect(),
        sandbox: prepared.sandbox_kind.keyword().to_owned(),
        visits: Vec::new(),
        outcome: Some(outcome_report(&prepared.branch)),
        resume: Some(ResumeReport {
            parent: parent.to_string(),
            child: None,
            no_work: true,
        }),
    };
    (result, true)
}

pub(super) fn execute_resumed_branch(
    environment: ResumeEnvironment<'_>,
    prepared: PreparedResume,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let mut create_workspace = create_resume_workspace;
    let mut select_linux = select_sandbox;
    execute_resumed_branch_with(
        environment,
        prepared,
        events_out,
        warnings,
        &mut create_workspace,
        &mut select_linux,
    )
}

type ResumeWorkspaceCreator<'a> =
    dyn FnMut(ExecutorInstanceId, &Path) -> Result<tempfile::TempDir, GiwriError> + 'a;
type ResumeSandboxSelector<'a> =
    dyn FnMut(bool, &Path, &mut Vec<MachineWarning>) -> Result<AnySandbox, GiwriError> + 'a;

#[expect(
    clippy::too_many_lines,
    reason = "the resumed execution must establish its sandbox, admit the child before traversal, and report that child as one ordered lifecycle"
)]
pub(super) fn execute_resumed_branch_with(
    environment: ResumeEnvironment<'_>,
    prepared: PreparedResume,
    events_out: Option<&mut dyn Write>,
    warnings: &mut Vec<MachineWarning>,
    create_workspace: &mut ResumeWorkspaceCreator<'_>,
    select_linux: &mut ResumeSandboxSelector<'_>,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let ResumeEnvironment {
        anchored,
        project_root,
        content,
        registry,
        parent,
        secrets,
        max_in_flight,
    } = environment;
    let PreparedResume {
        branch,
        loaded,
        effective,
        selected,
        config,
        invocation_values,
        invocation_record,
        projection,
        sandbox_kind,
        has_work: _,
    } = prepared;
    let prior_route_targets = prior_route_targets(&branch);
    let recovered_route_sources =
        prior_route_sources(content, &branch, &projection, &prior_route_targets)
            .map_err(resume_route_error)?;
    let route_obligations = route_obligation_lineage(
        branch.route_decisions(),
        branch.edge_obligations(),
        branch.activation_records(),
    )
    .map_err(resume_route_error)?;
    let launches_payload = launches_a_payload(&loaded.graph, &selected);
    let executor_instance = ExecutorInstanceId::generate();
    let invocation = create_workspace(executor_instance, project_root)?;
    let workspace = invocation.path().to_path_buf();
    let sandbox = resumed_sandbox(
        sandbox_kind,
        launches_payload,
        &workspace,
        warnings,
        select_linux,
    )?;
    let cache = MaterializationCache::under_anchored(anchored);
    crate::project_resolution::still_anchored(anchored)?;
    let executor = Executor::new(
        content,
        registry,
        &sandbox,
        &cache,
        workspace.join("attempts"),
        executor_instance,
    )
    .resolving_secrets(secrets);

    let (child, child_id) = admit_child_continuation(
        content,
        registry,
        &branch,
        parent,
        max_in_flight,
        project_root,
    )?;

    let admission_capture = branch.admission_capture_record();
    let admission = AdmissionCapture {
        observation: admission_capture.id(),
        tree: admission_capture.tree(),
        warnings: Vec::new(),
    };
    let (completion_sender, completion_receiver) = std::sync::mpsc::channel();
    let mut engine = Engine {
        graph: &loaded.graph,
        executor: std::sync::Arc::new(executor),
        continuation: child_id,
        continuation_record: &child,
        invocation_values: &invocation_values,
        invocation_record: invocation_record.as_ref(),
        graph_instance: branch.graph_instance(),
        graph_instance_record: branch.graph_instance_record(),
        prior_activations: projection.prior_activations,
        prior_inputs: projection.prior_inputs,
        retry_coordinates: projection.retry_coordinates,
        resolutions: projection.resolutions,
        activation_resolutions: projection.activation_resolutions,
        activation_by_summon_scope: branch
            .activation_records()
            .iter()
            .map(|activation| {
                (
                    (
                        activation.summon().clone(),
                        activation
                            .loop_visit()
                            .map(|visit| *visit.as_uuid().as_bytes()),
                    ),
                    activation.activation_id(),
                )
            })
            .collect(),
        scoped_prior_activations: projection.scoped_activations,
        recorded_loop_visits: projection.loop_visits,
        prior_next_loop_visits: projection.next_loop_visits,
        activation_records: branch
            .activation_records()
            .iter()
            .cloned()
            .map(|activation| (activation.activation_id(), activation))
            .collect(),
        activation_visits: branch
            .activation_records()
            .iter()
            .filter_map(|activation| {
                activation.loop_visit().and_then(|visit_id| {
                    branch
                        .loop_visits()
                        .iter()
                        .find(|visit| visit.id() == visit_id)
                        .map(|visit| (activation.activation_id(), visit.clone()))
                })
            })
            .collect(),
        activation_fork_roots: HashMap::new(),
        route_sources: recovered_route_sources,
        route_decisions_by_activation: branch
            .route_decisions()
            .iter()
            .cloned()
            .map(|decision| (decision.source_activation(), decision))
            .collect(),
        obligations_by_source_and_target: route_obligations.by_source_and_target,
        obligation_cohorts: route_obligations.cohorts,
        obligation_fork_roots: route_obligations.fork_roots,
        prior_route_targets,
        captures: projection.captures,
        content,
        registry,
        project_root,
        anchor: anchored,
        config: &config,
        cache: &cache,
        executor_instance,
        admission,
        events: events_out,
        max_in_flight,
        completion_sender,
        completion_receiver,
        pending_workers: 0,
        diagnostics: BTreeMap::new(),
        boundaries: BTreeMap::new(),
    };
    let traversal = if loaded.graph.cycle().is_some() {
        giwri_engine::traverse_bounded_routed_resuming(
            &loaded.graph,
            &selected,
            &projection.prior,
            &mut engine,
        )
    } else {
        giwri_engine::traverse_routed_resuming(
            &loaded.graph,
            &selected,
            &projection.prior,
            &mut engine,
        )
    }
    .map_err(traversal_error_to_giwri)?;
    let result = payload(
        &effective
            .entries()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        sandbox_kind,
        &traversal,
        &engine.diagnostics,
        &engine.boundaries,
    );
    finish_resumed_execution(
        result,
        project_root,
        parent,
        child_id,
        giwri_engine::reconstruct_branch(
            content,
            registry,
            child_id,
            &giwri_store::Promised::nothing(),
        ),
        invocation,
    )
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
        .map_err(|error| graph_instance_admission_error(project_root, error.to_string()))?;
    let child_id = ExecutionContinuationId::from_uuid(child_id.as_uuid())
        .expect("a continuation RecordId contains a UUIDv7 identity");
    Ok((child, child_id))
}

fn resume_route_error(detail: String) -> ExecError {
    ExecError::new("resume.route", ExecErrorKind::ExecutionProvenance(detail))
}

fn map_resume_branch_reconstruction(
    project_root: &Path,
    result: Result<giwri_engine::BranchRecovery, giwri_engine::RecoveryFailure>,
) -> Result<giwri_engine::BranchRecovery, GiwriError> {
    result.map_err(|error| graph_instance_admission_error(project_root, error.to_string()))
}

fn resumed_outcome_report(
    project_root: &Path,
    result: Result<giwri_engine::BranchRecovery, giwri_engine::RecoveryFailure>,
) -> Result<OutcomeReport, GiwriError> {
    let recovered = map_resume_branch_reconstruction(project_root, result)?;
    Ok(outcome_report(&recovered))
}

fn attach_resumed_outcome_report(
    payload: &mut AwakenPayload,
    project_root: &Path,
    result: Result<giwri_engine::BranchRecovery, giwri_engine::RecoveryFailure>,
) -> Result<(), GiwriError> {
    payload.outcome = Some(resumed_outcome_report(project_root, result)?);
    Ok(())
}

fn finish_resumed_execution(
    mut result: AwakenPayload,
    project_root: &Path,
    parent: RecordId,
    child_id: ExecutionContinuationId,
    reconstruction: Result<giwri_engine::BranchRecovery, giwri_engine::RecoveryFailure>,
    invocation: tempfile::TempDir,
) -> Result<(AwakenPayload, bool), GiwriError> {
    attach_resumed_outcome_report(&mut result, project_root, reconstruction)?;
    result.resume = Some(ResumeReport {
        parent: parent.to_string(),
        child: Some(continuation_record_id(child_id).to_string()),
        no_work: false,
    });
    let sound = is_sound(&result);
    drop(invocation);
    Ok((result, sound))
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

/// The engine state needed to replay one selected branch without rediscovering
/// settled values or the exact inputs of a retry.
#[derive(Default)]
pub(super) struct ResumeProjection {
    pub(super) prior: BTreeMap<Name, giwri_engine::ResumedActivation>,
    pub(super) prior_activations: std::collections::BTreeSet<ActivationId>,
    pub(super) prior_inputs: BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
    pub(super) retry_coordinates: BTreeMap<ActivationId, giwri_engine::AttemptCoordinates>,
    pub(super) resolutions: BTreeMap<Name, ActivationResolution>,
    pub(super) activation_resolutions: BTreeMap<ActivationId, ActivationResolution>,
    pub(super) scoped_activations: BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    pub(super) loop_visits: Vec<giwri_engine::LoopVisitRecord>,
    pub(super) next_loop_visits: BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    pub(super) captures: BTreeMap<Name, BoundaryCapture>,
}

/// Loads a selected-lineage record by its already-verified registry admission.
/// It never consults the mutable registry again.
pub(super) fn branch_record_body(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    id: RecordId,
) -> Result<Vec<u8>, String> {
    let admitted = branch
        .selected_records()
        .iter()
        .find(|record| record.id() == id)
        .ok_or_else(|| format!("selected branch is missing required record {id}"))?;
    content
        .load(&admitted.digest())
        .map_err(|error| format!("cannot load selected record {id}: {error}"))
}

/// Rehydrates the scheduler and Engine inputs from the immutable branch
/// projection returned by recovery.
pub(super) fn project_branch_state(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    graph: &ValidatedRitual,
    prior: BTreeMap<Name, giwri_engine::ResumedActivation>,
) -> Result<ResumeProjection, String> {
    let facts = BranchResumeFacts::read(content, branch)?;
    let projection_context = ResumeProjectionContext {
        content,
        branch,
        graph,
        facts: &facts,
    };
    let prior_activations = prior
        .values()
        .map(giwri_engine::ResumedActivation::activation)
        .collect();
    let mut projection = ResumeProjection {
        prior,
        prior_activations,
        ..ResumeProjection::default()
    };
    for activation in branch.activation_records() {
        let summon_name = activation.summon();
        // `prior_branch_activations` has just validated each recorded Summon
        // against this same pinned graph before projection is built.
        let summon = &graph.ritual().summons[summon_name];
        let state = branch.frontier().of(activation.activation_id());
        restore_frontier_state(
            &projection_context,
            activation.activation_id(),
            summon_name,
            summon,
            state,
            &mut projection,
        )?;
    }
    Ok(projection)
}

/// Scheduler facts needed to replay routing without loading resolved slot
/// values. `last_reported_dispositions` lets an unresolved retry route against
/// its latest known attempt result; an attempt with no reported result must
/// not guess which successors its policy authorized.
pub(super) struct PriorBranchActivations {
    activations: BTreeMap<Name, giwri_engine::ResumedActivation>,
    scoped_activations: BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    loop_visits: Vec<giwri_engine::LoopVisitRecord>,
    next_loop_visits: BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    last_reported_dispositions: BTreeMap<ActivationId, Disposition>,
    route_targets: BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
}

fn prior_route_targets(
    branch: &giwri_engine::BranchRecovery,
) -> BTreeMap<(Name, ActivationId), BTreeSet<Name>> {
    let mut targets = BTreeMap::new();
    for decision in branch.route_decisions() {
        let key = (decision.route_site().clone(), decision.source_activation());
        targets.insert(key, decision.admitted_targets().iter().cloned().collect());
    }
    targets
}

#[derive(Debug)]
struct RouteObligationLineage {
    by_source_and_target: BTreeMap<(ActivationId, Name), RecordId>,
    cohorts: HashMap<RecordId, Option<RecordId>>,
    fork_roots: HashMap<RecordId, Option<RecordId>>,
}

/// Rebuilds fork-root identity from the exact obligations claimed by each
/// Activation. Initial-entry obligations start outside any fork; a multi-target
/// decision creates one root per branch; later decisions carry that root
/// through single paths, while a join of distinct roots ends the old cohort.
fn route_obligation_lineage(
    decisions: &[giwri_engine::RouteDecisionRecord],
    obligations: &[giwri_engine::EdgeObligationRecord],
    activations: &[giwri_engine::ActivationRecord],
) -> Result<RouteObligationLineage, String> {
    let decisions_by_id: HashMap<_, _> = decisions
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();
    let activations_by_id: HashMap<_, _> = activations
        .iter()
        .map(|activation| (activation.activation_id(), activation))
        .collect();
    let mut by_source_and_target = BTreeMap::new();
    let mut cohorts = HashMap::new();
    let mut fork_roots = HashMap::new();
    let mut unresolved = Vec::new();

    for obligation in obligations {
        cohorts.insert(obligation.id(), obligation.cohort());
        match obligation.origin() {
            giwri_engine::EdgeObligationOrigin::InitialEntry { .. } => {
                fork_roots.insert(obligation.id(), None);
            }
            giwri_engine::EdgeObligationOrigin::RouteDecision { decision } => {
                // BranchRecovery verifies these immutable cross-record links
                // before a BranchRecovery can reach this projection.
                let source = decisions_by_id
                    .get(&decision)
                    .expect("BranchRecovery validates the RouteDecision reference");
                by_source_and_target.insert(
                    (source.source_activation(), obligation.target().clone()),
                    obligation.id(),
                );
                if source.admitted_targets().len() > 1 {
                    fork_roots.insert(obligation.id(), Some(obligation.id()));
                } else {
                    unresolved.push((decision, obligation));
                }
            }
        }
    }

    let mut prior_len = usize::MAX;
    while !unresolved.is_empty() && unresolved.len() < prior_len {
        prior_len = unresolved.len();
        unresolved.retain(|(decision, obligation)| {
            let source = decisions_by_id
                .get(decision)
                .expect("BranchRecovery validates the RouteDecision reference");
            let activation = activations_by_id
                .get(&source.source_activation())
                .expect("BranchRecovery validates every RouteDecision source Activation");
            let roots: Option<Vec<_>> = activation
                .obligations()
                .iter()
                .map(|id| fork_roots.get(id).copied())
                .collect();
            let Some(roots) = roots else {
                return true;
            };
            let root = roots
                .first()
                .copied()
                .filter(|first| roots.iter().all(|candidate| candidate == first))
                .flatten();
            fork_roots.insert(obligation.id(), root);
            false
        });
    }
    if let Some((_, obligation)) = unresolved.first() {
        return Err(format!(
            "route obligation {} has no reconstructable fork-path identity",
            obligation.id()
        ));
    }

    Ok(RouteObligationLineage {
        by_source_and_target,
        cohorts,
        fork_roots,
    })
}

/// Reconstructs settled source facts whose atomic `RouteDecision` admission was
/// interrupted before finalization. Those facts remain authoritative in the
/// Activation's terminal records; only the decision and its obligations are
/// absent, so replay must evaluate the pinned facts again rather than refuse or
/// infer a target set from authoring order.
fn prior_route_sources(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    projection: &ResumeProjection,
    recorded_targets: &BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
) -> Result<BTreeMap<ActivationId, RouteSourceFacts>, String> {
    let terminal_dispositions = prior_terminal_dispositions(content, branch)?;
    let waking_results = prior_waking_results(content, branch)?;

    collect_prior_route_sources(
        branch.activation_records(),
        recorded_targets,
        |activation| {
            prior_route_source(
                branch,
                projection,
                &terminal_dispositions,
                &waking_results,
                activation,
            )
        },
    )
}

fn collect_prior_route_sources(
    activations: &[giwri_engine::ActivationRecord],
    recorded_targets: &BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
    mut project: impl FnMut(&giwri_engine::ActivationRecord) -> Result<Option<RouteSourceFacts>, String>,
) -> Result<BTreeMap<ActivationId, RouteSourceFacts>, String> {
    let mut sources = BTreeMap::new();
    for activation in activations {
        let activation_id = activation.activation_id();
        let key = (activation.summon().clone(), activation_id);
        if recorded_targets.contains_key(&key) {
            continue;
        }

        let Some(source) = project(activation)? else {
            continue;
        };
        sources.insert(activation_id, source);
    }
    Ok(sources)
}

fn validate_activation_summon(
    graph: &ValidatedRitual,
    activation: &giwri_engine::ActivationRecord,
) -> Result<(), String> {
    if graph.ritual().summons.contains_key(activation.summon()) {
        Ok(())
    } else {
        Err(format!(
            "Activation {} names unknown Summon '{}'",
            activation.activation_id(),
            activation.summon()
        ))
    }
}

fn insert_scoped_prior_activation(
    activations: &mut BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    summon: &Name,
    visit: RecordId,
    resumed: giwri_engine::ResumedActivation,
) -> Result<(), String> {
    let key = (summon.clone(), *visit.as_uuid().as_bytes());
    if activations.insert(key, resumed).is_some() {
        Err(format!(
            "the selected branch has multiple Activations for Summon '{summon}' in LoopVisit {visit}"
        ))
    } else {
        Ok(())
    }
}

fn prior_terminal_dispositions(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, giwri_engine::TerminalDisposition>, String> {
    let mut dispositions = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::TerminalDisposition)
    {
        let bytes = branch_record_body(content, branch, registered.id())?;
        insert_prior_terminal_disposition(&mut dispositions, registered.id(), &bytes)?;
    }
    Ok(dispositions)
}

fn insert_prior_terminal_disposition(
    dispositions: &mut BTreeMap<ActivationId, giwri_engine::TerminalDisposition>,
    registered_id: RecordId,
    bytes: &[u8],
) -> Result<(), String> {
    let disposition = giwri_engine::TerminalDisposition::decode(bytes)
        .map_err(|error| format!("terminal disposition {registered_id} is invalid: {error}"))?;
    if dispositions
        .insert(disposition.activation(), disposition)
        .is_some()
    {
        return Err(format!(
            "the selected branch has competing terminal dispositions for Activation {registered_id}"
        ));
    }
    Ok(())
}

fn prior_waking_results(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, (u32, giwri_engine::WakingResultRoutingFacts)>, String> {
    let wakings = read_branch_wakings(content, branch)?;
    let waking_ordinals = wakings
        .into_iter()
        .map(|(id, waking)| (id, waking.coordinates().ordinal()))
        .collect();
    let mut results = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::WakingResult)
    {
        let bytes = branch_record_body(content, branch, registered.id())?;
        insert_prior_waking_result(&mut results, &waking_ordinals, registered.id(), &bytes)?;
    }
    Ok(results)
}

fn insert_prior_waking_result(
    results: &mut BTreeMap<ActivationId, (u32, giwri_engine::WakingResultRoutingFacts)>,
    waking_ordinals: &BTreeMap<giwri_domain::WakingId, u32>,
    registered_id: RecordId,
    bytes: &[u8],
) -> Result<(), String> {
    let result = giwri_engine::WakingResultRoutingFacts::decode(bytes)
        .map_err(|error| format!("WakingResult {registered_id} is invalid: {error}"))?;
    let ordinal = waking_ordinals
        .get(&result.waking())
        .copied()
        .ok_or_else(|| format!("WakingResult {} has no selected Waking", result.id()))?;
    match results.entry(result.activation()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert((ordinal, result));
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let (prior_ordinal, _) = entry.get();
            if ordinal == *prior_ordinal {
                return Err(format!(
                    "Activation {} has competing WakingResults at attempt {ordinal}",
                    result.activation()
                ));
            }
            if ordinal > *prior_ordinal {
                entry.insert((ordinal, result));
            }
        }
    }
    Ok(())
}

fn prior_route_source(
    branch: &giwri_engine::BranchRecovery,
    projection: &ResumeProjection,
    terminal_dispositions: &BTreeMap<ActivationId, giwri_engine::TerminalDisposition>,
    waking_results: &BTreeMap<ActivationId, (u32, giwri_engine::WakingResultRoutingFacts)>,
    activation: &giwri_engine::ActivationRecord,
) -> Result<Option<RouteSourceFacts>, String> {
    prior_route_source_for_frontier(
        branch.frontier().of(activation.activation_id()),
        projection,
        terminal_dispositions,
        waking_results,
        activation,
    )
}

fn prior_route_source_for_frontier(
    frontier: &giwri_engine::FrontierState,
    projection: &ResumeProjection,
    terminal_dispositions: &BTreeMap<ActivationId, giwri_engine::TerminalDisposition>,
    waking_results: &BTreeMap<ActivationId, (u32, giwri_engine::WakingResultRoutingFacts)>,
    activation: &giwri_engine::ActivationRecord,
) -> Result<Option<RouteSourceFacts>, String> {
    use giwri_engine::{ActivationFate, Basis, FrontierState};
    let activation_id = activation.activation_id();
    let source = match frontier {
        FrontierState::Resolved { .. } | FrontierState::SubstitutionResolved { .. } => {
            let resolution = projection
                .activation_resolutions
                .get(&activation_id)
                .cloned()
                .ok_or_else(|| {
                    format!("resolved Activation {activation_id} has no restored resolution")
                })?;
            let waking_result = match resolution.basis() {
                Basis::Waking(waking) => waking_results
                    .get(&activation_id)
                    .map(|(_, result)| result)
                    .filter(|result| result.waking() == waking)
                    .cloned(),
                Basis::Substitution(_) => None,
            };
            RouteSourceFacts {
                fate: ActivationFate::Resolved(resolution),
                disposition: Disposition::Resolved,
                classification: Some(giwri_engine::TerminalClassification::resolved()),
                waking_result,
                input_conflict: None,
            }
        }
        FrontierState::InputConflicted { conflict } => {
            let disposition = terminal_dispositions
                .get(&activation_id)
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "input-conflicted Activation {activation_id} has no terminal disposition"
                    )
                })?;
            RouteSourceFacts {
                fate: ActivationFate::Terminal(disposition),
                disposition: Disposition::InputConflicted,
                classification: Some(giwri_engine::TerminalClassification::detailed(
                    giwri_engine::DispositionDetail::input_conflicted(Vec::new()),
                )),
                waking_result: None,
                input_conflict: Some(*conflict),
            }
        }
        FrontierState::TerminalWithoutValue { disposition } => {
            let terminal = terminal_dispositions
                .get(&activation_id)
                .cloned()
                .ok_or_else(|| {
                    format!("terminal Activation {activation_id} has no TerminalDisposition")
                })?;
            let waking_result = waking_results
                .get(&activation_id)
                .map(|(_, result)| result.clone());
            let classification = waking_result
                .as_ref()
                .map(|result| result.classification().clone())
                .or_else(|| match disposition {
                    Disposition::Skipped => Some(giwri_engine::TerminalClassification::detailed(
                        giwri_engine::DispositionDetail::upstream_not_activated(),
                    )),
                    _ => None,
                });
            RouteSourceFacts {
                fate: ActivationFate::Terminal(terminal),
                disposition: *disposition,
                classification,
                waking_result,
                input_conflict: None,
            }
        }
        FrontierState::BoundaryResolved { observation } => {
            let capture = projection
                .captures
                .get(activation.summon())
                .filter(|capture| capture.observation == *observation)
                .ok_or_else(|| {
                    format!("Capture Activation {activation_id} has no restored observation")
                })?;
            RouteSourceFacts {
                fate: ActivationFate::Capture {
                    activation: activation_id,
                    record: Box::new(capture.record.clone()),
                },
                disposition: Disposition::Resolved,
                classification: Some(giwri_engine::TerminalClassification::resolved()),
                waking_result: None,
                input_conflict: None,
            }
        }
        FrontierState::NoAttemptAuthorized
        | FrontierState::Ambiguous(_)
        | FrontierState::AttemptObserved { .. } => return Ok(None),
    };
    Ok(Some(source))
}

pub(super) fn prior_branch_activations(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    graph: &ValidatedRitual,
) -> Result<PriorBranchActivations, String> {
    use giwri_engine::FrontierState;

    let wakings = read_branch_wakings(content, branch)?;
    let mut latest_results: BTreeMap<ActivationId, (u32, Disposition)> = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::WakingResult)
    {
        let bytes = branch_record_body(content, branch, registered.id())?;
        // `reconstruct_branch` already decoded this exact digest and rejected
        // any WakingResult whose referenced Waking was not selected. The
        // second read above still handles post-recovery loss or corruption;
        // once its digest verifies, these semantic checks cannot newly fail.
        let result = giwri_engine::WakingResultFacts::validated(&bytes)
            .expect("the selected branch's WakingResult was validated during recovery");
        let waking = wakings
            .get(&result.waking())
            .expect("recovery established the selected WakingResult's Waking");
        let ordinal = waking.coordinates().ordinal();
        match latest_results.entry(result.activation()) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((ordinal, result.disposition()));
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let (latest_ordinal, _) = *entry.get();
                if ordinal == latest_ordinal {
                    return Err(format!(
                        "Activation {} has multiple selected WakingResults at attempt {ordinal}",
                        result.activation()
                    ));
                }
                if ordinal > latest_ordinal {
                    entry.insert((ordinal, result.disposition()));
                }
            }
        }
    }

    let mut prior_activations = BTreeMap::new();
    let mut scoped_activations = BTreeMap::new();
    let mut last_reported_dispositions = BTreeMap::new();
    for record in branch.activation_records() {
        let activation = record.activation_id();
        let summon = record.summon();
        validate_activation_summon(graph, record)?;
        let state = branch.frontier().of(activation);
        let disposition = match state {
            FrontierState::InputConflicted { .. } => Some(Disposition::InputConflicted),
            FrontierState::Resolved { .. }
            | FrontierState::SubstitutionResolved { .. }
            | FrontierState::BoundaryResolved { .. } => Some(Disposition::Resolved),
            FrontierState::TerminalWithoutValue { disposition } => Some(*disposition),
            FrontierState::NoAttemptAuthorized
            | FrontierState::Ambiguous(_)
            | FrontierState::AttemptObserved { .. } => None,
        };
        let last_reported = match state {
            FrontierState::AttemptObserved { disposition, .. } => Some(*disposition),
            FrontierState::Ambiguous(_) => latest_results
                .get(&activation)
                .map(|(_, disposition)| *disposition),
            _ => None,
        };
        if let Some(disposition) = last_reported {
            last_reported_dispositions.insert(activation, disposition);
        }
        let resumed =
            giwri_engine::ResumedActivation::new(activation, record.origin().clone(), disposition);
        if let Some(visit) = record.loop_visit() {
            insert_scoped_prior_activation(&mut scoped_activations, summon, visit, resumed)?;
        } else if prior_activations.insert(summon.clone(), resumed).is_some() {
            return Err(format!(
                "the selected branch has multiple Activations for Summon '{summon}' outside a LoopVisit"
            ));
        }
    }
    let route_decisions: HashMap<_, _> = branch
        .route_decisions()
        .iter()
        .map(|decision| (decision.id(), decision))
        .collect();
    let mut next_loop_visits = BTreeMap::new();
    for visit in branch.loop_visits() {
        if let Some(previous) = visit.previous()
            && let Some(decision) = route_decisions.get(&previous.back_edge_decision())
            && let Some(prior) = branch
                .activation_records()
                .iter()
                .find(|activation| activation.activation_id() == decision.source_activation())
        {
            next_loop_visits.insert(prior.activation_id(), visit.clone());
        }
    }
    Ok(PriorBranchActivations {
        activations: prior_activations,
        scoped_activations,
        loop_visits: branch.loop_visits().to_vec(),
        next_loop_visits,
        last_reported_dispositions,
        route_targets: prior_route_targets(branch),
    })
}

pub(super) struct BranchResumeFacts {
    pub(super) wakings: BTreeMap<giwri_domain::WakingId, giwri_engine::Waking>,
    pub(super) resolutions:
        BTreeMap<ActivationId, (giwri_engine::ActivationResolutionFacts, Vec<u8>)>,
    pub(super) input_sets: BTreeMap<ActivationId, Vec<giwri_engine::ResolvedInputSet>>,
}

impl BranchResumeFacts {
    fn read(
        content: &ContentStore<LocalObjectStore>,
        branch: &giwri_engine::BranchRecovery,
    ) -> Result<Self, String> {
        Ok(Self {
            wakings: read_branch_wakings(content, branch)?,
            resolutions: read_branch_resolutions(content, branch)?,
            input_sets: read_branch_input_sets(content, branch)?,
        })
    }
}

pub(super) fn read_branch_wakings(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<giwri_domain::WakingId, giwri_engine::Waking>, String> {
    let mut wakings = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::Waking)
    {
        let bytes = content
            .load(&registered.digest())
            .map_err(|error| format!("cannot load Waking {}: {error}", registered.id()))?;
        let waking = giwri_engine::Waking::decode(&bytes)
            .expect("the selected branch's Waking was validated during recovery");
        // Recovery's ownership index already rejects duplicate Waking IDs
        // across the full registry snapshot before projecting this branch.
        let _ = wakings.insert(waking.waking(), waking);
    }
    Ok(wakings)
}

pub(super) fn read_branch_resolutions(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, (giwri_engine::ActivationResolutionFacts, Vec<u8>)>, String> {
    let mut resolutions = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ActivationResolution)
    {
        let bytes = content.load(&registered.digest()).map_err(|error| {
            format!(
                "cannot load ActivationResolution {}: {error}",
                registered.id()
            )
        })?;
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes)
            .expect("the selected branch's ActivationResolution was validated during recovery");
        let activation = facts.activation();
        if resolutions.insert(activation, (facts, bytes)).is_some() {
            return Err(format!(
                "Activation {activation} has multiple selected resolutions"
            ));
        }
    }
    Ok(resolutions)
}

pub(super) fn read_branch_input_sets(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
) -> Result<BTreeMap<ActivationId, Vec<giwri_engine::ResolvedInputSet>>, String> {
    let mut input_sets = BTreeMap::new();
    for registered in branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ResolvedInputSet)
    {
        let bytes = content.load(&registered.digest()).map_err(|error| {
            format!("cannot load ResolvedInputSet {}: {error}", registered.id())
        })?;
        let input_set = giwri_engine::ResolvedInputSet::decode(&bytes)
            .expect("the selected branch's ResolvedInputSet was validated during recovery");
        input_sets
            .entry(input_set.activation())
            .or_insert_with(Vec::new)
            .push(input_set);
    }
    Ok(input_sets)
}

pub(super) struct ResumeProjectionContext<'a> {
    pub(super) content: &'a ContentStore<LocalObjectStore>,
    pub(super) branch: &'a giwri_engine::BranchRecovery,
    pub(super) graph: &'a ValidatedRitual,
    pub(super) facts: &'a BranchResumeFacts,
}

pub(super) fn restore_frontier_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    state: &giwri_engine::FrontierState,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    use giwri_engine::FrontierState;

    match state {
        FrontierState::Resolved { basis } => restore_resolution_state(
            context,
            activation,
            summon_name,
            summon,
            giwri_engine::Basis::Waking(*basis),
            projection,
        ),
        FrontierState::SubstitutionResolved { source } => restore_resolution_state(
            context,
            activation,
            summon_name,
            summon,
            giwri_engine::Basis::Substitution(*source),
            projection,
        ),
        FrontierState::BoundaryResolved { observation } => restore_boundary_capture(
            context,
            activation,
            summon_name,
            summon,
            *observation,
            projection,
        ),
        FrontierState::AttemptObserved { waking, .. } => {
            restore_retry_state(context, activation, summon_name, *waking, None, projection)
        }
        FrontierState::Ambiguous(decision) => {
            // `project_resumable_branch` refuses blocked frontiers before
            // projection, so only a fenced ambiguous attempt reaches here.
            let coordinates = decision
                .fencing()
                .expect("only a replay-authorized ambiguous frontier is projected");
            restore_retry_state(
                context,
                activation,
                summon_name,
                decision.ambiguous().waking(),
                Some(coordinates),
                projection,
            )
        }
        FrontierState::NoAttemptAuthorized => {
            if let Some(input_sets) = context.facts.input_sets.get(&activation) {
                restore_pre_waking_inputs(
                    context.content,
                    context.branch,
                    activation,
                    input_sets,
                    &mut projection.prior_inputs,
                )?;
            }
            Ok(())
        }
        FrontierState::InputConflicted { .. } | FrontierState::TerminalWithoutValue { .. } => {
            Ok(())
        }
    }
}

pub(super) fn restore_resolution_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    expected_basis: giwri_engine::Basis,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    if summon.boundary().is_some() {
        return Err(format!(
            "boundary Activation {activation} has an ordinary Waking or substitution resolution"
        ));
    }
    let (facts, bytes) =
        context.facts.resolutions.get(&activation).ok_or_else(|| {
            format!("resolved Activation {activation} has no selected resolution")
        })?;
    if facts.basis() != expected_basis {
        return Err(format!(
            "ActivationResolution {} does not match the frontier basis {expected_basis:?}",
            facts.id()
        ));
    }
    let resolution =
        restore_activation_resolution(context.content, context.graph, summon_name, facts, bytes)?;
    projection
        .resolutions
        .insert(summon_name.clone(), resolution.clone());
    projection
        .activation_resolutions
        .insert(activation, resolution);
    Ok(())
}

pub(super) fn restore_boundary_capture(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon_name: &Name,
    summon: &giwri_grammar::Summon,
    observation: RecordId,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    if !summon
        .boundary()
        .is_some_and(|boundary| matches!(boundary, BoundarySummon::Capture(_)))
    {
        return Err(format!(
            "non-Capture Activation {activation} has a boundary-Capture frontier"
        ));
    }
    let bytes = branch_record_body(context.content, context.branch, observation)?;
    let capture = giwri_engine::CaptureRecord::decode(&bytes)
        .expect("the selected branch's Capture was validated during recovery");
    if !matches!(
        capture.authority().invocation(),
        giwri_domain::InvocationCause::Boundary {
            activation: caused,
            ..
        } if *caused == activation
    ) {
        return Err(format!(
            "Capture {observation} does not belong to boundary Activation {activation}"
        ));
    }
    validate_content_ref(context.content, capture.tree())?;
    projection.captures.insert(
        summon_name.clone(),
        BoundaryCapture {
            observation,
            record: capture.clone(),
            tree: capture.tree(),
        },
    );
    Ok(())
}

pub(super) fn restore_retry_state(
    context: &ResumeProjectionContext<'_>,
    activation: ActivationId,
    summon: &Name,
    waking: giwri_domain::WakingId,
    coordinates: Option<giwri_engine::AttemptCoordinates>,
    projection: &mut ResumeProjection,
) -> Result<(), String> {
    let attempt =
        context.facts.wakings.get(&waking).ok_or_else(|| {
            format!("unresolved Activation {activation} is missing Waking {waking}")
        })?;
    if attempt.activation() != activation || attempt.summon() != summon {
        return Err(format!(
            "Waking {waking} does not match Activation {activation}"
        ));
    }
    let coordinates = if let Some(coordinates) = coordinates {
        coordinates
    } else {
        let next = attempt
            .coordinates()
            .ordinal()
            .checked_add(1)
            .ok_or_else(|| format!("retry ordinal exhausted for Activation {activation}"))?;
        giwri_engine::AttemptCoordinates::after(next, waking)
    };
    projection.retry_coordinates.insert(activation, coordinates);
    restore_attempt_inputs(
        context.content,
        context.branch,
        attempt,
        &mut projection.prior_inputs,
    )
}

/// A Runtime/provider refusal can happen after the immutable input set is
/// admitted but before the first Waking. Reuse the deepest selected-lineage
/// set for that Activation rather than routing and preserving another copy.
pub(super) fn restore_pre_waking_inputs(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    activation: ActivationId,
    candidates: &[giwri_engine::ResolvedInputSet],
    prior_inputs: &mut BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
) -> Result<(), String> {
    let root = branch.root_continuation_record().id();
    let mut ranked = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let owner = candidate.continuation().map_or(root, |continuation| {
            RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
                .expect("an ExecutionContinuationId is a typed record identity")
        });
        let depth = branch
            .segments()
            .iter()
            .position(|segment| {
                RecordId::new(
                    RecordKind::ExecutionContinuation,
                    segment.continuation().as_uuid(),
                )
                .expect("an ExecutionContinuationId is a typed record identity")
                    == owner
            })
            .ok_or_else(|| {
                format!(
                    "ResolvedInputSet {} is owned outside the selected continuation lineage",
                    candidate.id()
                )
            })?;
        ranked.push((depth, candidate));
    }
    let deepest = ranked
        .iter()
        .map(|(depth, _)| *depth)
        .max()
        .expect("the caller supplies at least one input set");
    let latest: Vec<_> = ranked
        .into_iter()
        .filter_map(|(depth, candidate)| (depth == deepest).then_some(candidate))
        .collect();
    let [selected] = latest.as_slice() else {
        return Err(format!(
            "Activation {activation} has multiple selected ResolvedInputSets at its latest continuation"
        ));
    };
    if candidates.iter().any(|candidate| {
        candidate.inputs() != selected.inputs() || candidate.stdin() != selected.stdin()
    }) {
        return Err(format!(
            "Activation {activation} has contradictory pre-Waking ResolvedInputSets"
        ));
    }
    for input in selected.inputs() {
        validate_resolved_value(content, input.value())?;
    }
    if let Some(stdin) = selected.stdin() {
        validate_resolved_value(content, stdin.value())?;
    }
    if prior_inputs
        .insert(activation, (*selected).clone())
        .is_some()
    {
        return Err(format!(
            "Activation {activation} has more than one restored input set"
        ));
    }
    Ok(())
}

pub(super) fn restore_attempt_inputs(
    content: &ContentStore<LocalObjectStore>,
    branch: &giwri_engine::BranchRecovery,
    waking: &giwri_engine::Waking,
    prior_inputs: &mut BTreeMap<ActivationId, giwri_engine::ResolvedInputSet>,
) -> Result<(), String> {
    let bytes = branch_record_body(content, branch, waking.resolved_input_set())?;
    let inputs = giwri_engine::ResolvedInputSet::decode(&bytes)
        .expect("the selected branch's ResolvedInputSet was validated during recovery");
    if inputs.activation() != waking.activation() {
        return Err(format!(
            "Waking {} disagrees with its resolved-input set {}",
            waking.waking(),
            waking.resolved_input_set()
        ));
    }
    for input in inputs.inputs() {
        validate_resolved_value(content, input.value())?;
    }
    if let Some(stdin) = inputs.stdin() {
        validate_resolved_value(content, stdin.value())?;
    }
    if prior_inputs.insert(waking.activation(), inputs).is_some() {
        return Err(format!(
            "unresolved Activation {} has multiple selected input sets",
            waking.activation()
        ));
    }
    Ok(())
}

pub(super) fn restore_activation_resolution(
    content: &ContentStore<LocalObjectStore>,
    graph: &ValidatedRitual,
    summon_name: &Name,
    facts: &giwri_engine::ActivationResolutionFacts,
    bytes: &[u8],
) -> Result<ActivationResolution, String> {
    let summon = graph
        .ritual()
        .summons
        .get(summon_name)
        .ok_or_else(|| format!("unknown resolved Summon '{summon_name}'"))?;
    let values = giwri_engine::recorded_slot_values(bytes)
        .map_err(|error| format!("cannot decode resolution values {}: {error}", facts.id()))?;
    let mut slots = Vec::with_capacity(values.len());
    for (name, value) in values {
        let declared = summon.slots.get(&name).ok_or_else(|| {
            format!(
                "ActivationResolution {} names undeclared slot '{name}'",
                facts.id()
            )
        })?;
        let expected = match declared.kind {
            SlotKind::File => giwri_domain::DigestDomain::FileContent,
            SlotKind::Tree => giwri_domain::DigestDomain::Tree,
            // Collection inputs are deliberately outside this resume slice,
            // but an unrelated settled collection output is still valid
            // branch state. Preserve and verify it just like other values;
            // preflight conservatively refuses when pending work exists in a
            // selected graph that structurally reaches a Collection input.
            SlotKind::Collection => giwri_domain::DigestDomain::CollectionValue,
            SlotKind::Json => giwri_domain::DigestDomain::JsonValue,
        };
        if value.domain() != expected {
            return Err(format!(
                "ActivationResolution {} gives slot '{name}' a {} value, expected {expected}",
                facts.id(),
                value.domain()
            ));
        }
        validate_content_ref(content, value)?;
        slots.push(giwri_engine::SlotCandidate::new(name, declared.kind, value));
    }
    if slots.len() != summon.slots.len() {
        return Err(format!(
            "ActivationResolution {} has {} values for Summon '{summon_name}''s {} declared slots",
            facts.id(),
            slots.len(),
            summon.slots.len()
        ));
    }
    let resolution =
        ActivationResolution::new(facts.id(), facts.activation(), facts.basis(), slots);
    Ok(match facts.continuation() {
        Some(continuation) => resolution.in_continuation(continuation),
        None => resolution,
    })
}

/// Verifies both identities in a recorded semantic-to-file projection, and
/// refuses a history that pairs unrelated JSON and file bytes.
pub(super) fn validate_resolved_value(
    content: &ContentStore<LocalObjectStore>,
    value: giwri_engine::ImmutableValue,
) -> Result<(), String> {
    let semantic = value.semantic_content();
    if semantic == value.content() {
        return validate_content_ref(content, value.content());
    }

    // The JSON-file pair has scalar FileContent and JsonValue members. Loading
    // them once both verifies their digest domains and supplies the bytes to
    // compare; separately walking and then reloading them only widened the
    // race window between validation and comparison.
    let projected = content
        .load(&value.content())
        .map_err(|error| error.to_string())?;
    let original = content.load(&semantic).map_err(|error| error.to_string())?;
    if projected != original {
        return Err(format!(
            "recorded JSON value {semantic} does not match its file projection {}",
            value.content()
        ));
    }
    Ok(())
}

/// Verifies a file/tree value and recursively checks every child a materializer
/// could need before a child continuation is admitted.
pub(super) fn validate_content_ref(
    content: &ContentStore<LocalObjectStore>,
    root: ContentDigest,
) -> Result<(), String> {
    let mut pending = vec![(root, 0_usize)];
    let mut seen = std::collections::HashSet::new();
    while let Some((digest, depth)) = pending.pop() {
        if !seen.insert(digest) {
            continue;
        }
        match digest.domain() {
            giwri_domain::DigestDomain::FileContent => {
                content.load(&digest).map_err(|error| {
                    format!("required immutable value {digest} is unavailable: {error}")
                })?;
            }
            giwri_domain::DigestDomain::CollectionValue => {
                content.load(&digest).map_err(|error| {
                    format!("required collection value {digest} is unavailable: {error}")
                })?;
            }
            giwri_domain::DigestDomain::JsonValue => {
                content.load(&digest).map_err(|error| {
                    format!("required JSON value {digest} is unavailable: {error}")
                })?;
            }
            giwri_domain::DigestDomain::Tree => {
                let tree = content
                    .load_tree(&digest)
                    .map_err(|error| format!("required tree {digest} is unavailable: {error}"))?;
                for entry in tree.entries() {
                    let child_depth = if entry.kind() == giwri_domain::TreeEntryKind::Directory {
                        let child_depth = depth.saturating_add(1);
                        if child_depth > giwri_domain::TreeRecord::RESOLVE_DEPTH_LIMIT {
                            return Err(format!(
                                "required tree {root} exceeds the supported verification depth"
                            ));
                        }
                        child_depth
                    } else {
                        depth
                    };
                    pending.push((*entry.child(), child_depth));
                }
            }
            other => {
                return Err(format!(
                    "required value {digest} has unsupported digest domain {other}"
                ));
            }
        }
    }
    Ok(())
}

/// A no-effect decider used to replay recorded origins/fates and discover
/// policy-authorized work before a child continuation is admitted. Missing
/// ineligible visits call `skip` rather than `decide`; they are not execution
/// work and do not prevent a no-work answer. When an eligible unresolved
/// Activation has no prior reported outcome, its placeholder disposition is
/// never used to route successors.
pub(super) struct ResumePreflight<'a> {
    has_work: bool,
    graph: &'a ValidatedRitual,
    prior: &'a BTreeMap<Name, giwri_engine::ResumedActivation>,
    scoped_prior: &'a BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    loop_visits: &'a [giwri_engine::LoopVisitRecord],
    next_loop_visits: &'a BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    last_reported_dispositions: BTreeMap<ActivationId, Disposition>,
    prior_route_targets: &'a BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
    routing_after_decision: Option<(Name, ActivationId, Option<Disposition>)>,
}

fn recorded_visit_selection(
    next_visits: &BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    activation: ActivationId,
    targets: BTreeSet<Name>,
) -> giwri_engine::RouteTargetSelection {
    match next_visits.get(&activation) {
        Some(next) => giwri_engine::RouteTargetSelection::with_next_visit(targets, next.clone()),
        None => giwri_engine::RouteTargetSelection::without_next_visit(targets),
    }
}

impl ActivationDecider for ResumePreflight<'_> {
    type Error = String;

    fn supports_bounded_cycles(&self) -> bool {
        true
    }

    fn supports_bounded_cycle_resume(&self) -> bool {
        true
    }

    fn first_loop_visit(
        &mut self,
        entry: &Name,
    ) -> Result<Option<giwri_engine::LoopVisitRecord>, Self::Error> {
        Ok(self
            .loop_visits
            .iter()
            .find(|visit| visit.cycle_entry() == entry && visit.ordinal() == 1)
            .cloned())
    }

    fn resumed_activation_in_visit(
        &mut self,
        summon: &Name,
        visit: &giwri_engine::LoopVisitRecord,
    ) -> Option<giwri_engine::ResumedActivation> {
        self.scoped_prior
            .get(&(summon.clone(), *visit.id().as_uuid().as_bytes()))
            .cloned()
    }

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        if self.last_reported_dispositions.contains_key(&activation) {
            refuse_unresolved_route_rewrites(self.graph, self.prior, summon, activation)?;
        }
        self.has_work = true;
        self.routing_after_decision = Some((
            summon.clone(),
            activation,
            self.last_reported_dispositions.get(&activation).copied(),
        ));
        Ok(Disposition::ExecutionFailed)
    }

    fn replay(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<(), Self::Error> {
        // A settled source with no durable route decision is the recoverable
        // crash window between source settlement and route finalization. It
        // must be replayed from its pinned facts in the child continuation;
        // this preflight only signals that work remains and does not choose
        // any targets itself.
        if !self
            .prior_route_targets
            .contains_key(&(summon.clone(), activation))
        {
            self.has_work = true;
        }
        Ok(())
    }

    fn disposition_for_routing(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
    ) -> Option<Disposition> {
        match self.routing_after_decision.take() {
            Some((pending_summon, pending_activation, recorded))
                if pending_summon == *summon && pending_activation == activation =>
            {
                recorded
            }
            Some(_) => None,
            None => Some(disposition),
        }
    }

    fn route_targets(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<Option<BTreeSet<Name>>, Self::Error> {
        match self
            .prior_route_targets
            .get(&(summon.clone(), activation))
            .cloned()
        {
            Some(targets) => Ok(Some(targets)),
            // The preflight decider cannot evaluate a missing route: it has no
            // authority to invent targets. The settled source still makes
            // this real work, though, and the execution decider will rebuild
            // its typed facts and atomically admit the decision after the
            // child continuation exists. An empty placeholder keeps this
            // projection from pretending any edge is already authorized.
            None => Ok(Some(BTreeSet::new())),
        }
    }

    fn route_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
        _visit: &giwri_engine::LoopVisitRecord,
    ) -> Result<Option<giwri_engine::RouteTargetSelection>, Self::Error> {
        let targets = self
            .prior_route_targets
            .get(&(summon.clone(), activation))
            .cloned()
            .unwrap_or_default();
        Ok(Some(recorded_visit_selection(
            self.next_loop_visits,
            activation,
            targets,
        )))
    }

    fn policy_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        _disposition: Disposition,
        targets: BTreeSet<Name>,
        _visit: &giwri_engine::LoopVisitRecord,
    ) -> Result<Option<giwri_engine::RouteTargetSelection>, Self::Error> {
        let targets = self
            .prior_route_targets
            .get(&(summon.clone(), activation))
            .cloned()
            .unwrap_or(targets);
        Ok(Some(recorded_visit_selection(
            self.next_loop_visits,
            activation,
            targets,
        )))
    }

    fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "preflight consumes the explicit projection of branch facts without hiding ownership in mutable state"
)]
pub(super) fn preflight_resume(
    graph: &ValidatedRitual,
    selected: &std::collections::BTreeSet<Name>,
    prior: &BTreeMap<Name, giwri_engine::ResumedActivation>,
    scoped_prior: &BTreeMap<(Name, [u8; 16]), giwri_engine::ResumedActivation>,
    loop_visits: &[giwri_engine::LoopVisitRecord],
    next_loop_visits: &BTreeMap<ActivationId, giwri_engine::LoopVisitRecord>,
    last_reported_dispositions: &BTreeMap<ActivationId, Disposition>,
    prior_route_targets: &BTreeMap<(Name, ActivationId), BTreeSet<Name>>,
    check_shapes: bool,
) -> Result<bool, String> {
    let mut preflight = ResumePreflight {
        has_work: false,
        graph,
        prior,
        scoped_prior,
        loop_visits,
        next_loop_visits,
        last_reported_dispositions: last_reported_dispositions.clone(),
        prior_route_targets,
        routing_after_decision: None,
    };
    let cycle_not_started = graph.cycle().is_some() && loop_visits.is_empty();
    if cycle_not_started {
        preflight.has_work = true;
    } else if graph.cycle().is_some() {
        giwri_engine::traverse_bounded_routed_resuming(graph, selected, prior, &mut preflight)
            .map_err(|error| error.to_string())?;
    } else {
        giwri_engine::traverse_routed_resuming(graph, selected, prior, &mut preflight)
            .map_err(|error| error.to_string())?;
    }
    if check_shapes && preflight.has_work {
        let reached = giwri_engine::reachable_from(graph, selected);
        for name in reached {
            let summon = graph
                .ritual()
                .summons
                .get(name)
                .expect("reachability returns only declared Summons");
            if summon.inputs.iter().any(|input| input.source.is_evidence()) {
                return Err(format!(
                    "selected graph reaches unsupported evidence-from inputs at Summon '{name}'; no child continuation was admitted"
                ));
            }
            for input in &summon.inputs {
                let source = input.source.slot_ref();
                let collection = graph
                    .ritual()
                    .summons
                    .get(&source.producer)
                    .and_then(|producer| producer.slots.get(&source.slot))
                    .is_some_and(|slot| slot.kind == SlotKind::Collection);
                if collection {
                    return Err(format!(
                        "selected graph reaches unsupported collection input {}.{} at Summon '{name}'; no child continuation was admitted",
                        source.producer, source.slot
                    ));
                }
            }
        }
    }
    Ok(preflight.has_work)
}

/// A resumed retry can produce a different disposition from the one that
/// originally admitted its successors. Existing Activation origins are
/// immutable, so do not start that retry when it could change the policy bit
/// recorded by an already-admitted direct successor. If no successor
/// Activation exists yet (the producer-result / successor-admission crash
/// window), the real traversal can safely route the retry's actual result.
pub(super) fn refuse_unresolved_route_rewrites(
    graph: &ValidatedRitual,
    prior: &BTreeMap<Name, giwri_engine::ResumedActivation>,
    producer: &Name,
    activation_id: ActivationId,
) -> Result<(), String> {
    let Some(activation) = prior.get(producer) else {
        return Ok(());
    };
    if activation.activation() != activation_id || activation.disposition().is_some() {
        return Ok(());
    }
    let Some(policy) = graph.policy(producer) else {
        return Ok(());
    };
    for edge in graph
        .edges()
        .iter()
        .filter(|edge| &edge.producer == producer)
    {
        let Some(successor) = prior.get(&edge.consumer) else {
            continue;
        };
        let Some(origin) = (match successor.origin() {
            giwri_engine::ActivationOrigin::IncomingEdges(origins) => {
                origins.iter().find(|origin| origin.producer() == producer)
            }
            giwri_engine::ActivationOrigin::Entry { .. }
            | giwri_engine::ActivationOrigin::Admission(_) => None,
        }) else {
            return Err(format!(
                "selected branch has no recorded origin for edge '{producer}' -> '{}'; no child continuation was admitted",
                edge.consumer
            ));
        };
        if origin.source_activation() != Some(activation.activation()) {
            return Err(format!(
                "selected branch has a conflicting source Activation for edge '{producer}' -> '{}'; no child continuation was admitted",
                edge.consumer
            ));
        }
        let recorded = origin.activated();
        // `decide` is reached only for eligible work, never scheduler skips;
        // and a prior WakingResult means the same Activation already has its
        // exact inputs, so it cannot become input-conflicted on this retry.
        // Executor attempts can resolve, fail execution, or fail their output
        // contract. Synthetic recovery fates and Publish ambiguity are not
        // results a retried Waking can produce.
        let can_change = [
            Disposition::Resolved,
            Disposition::ExecutionFailed,
            Disposition::ContractFailed,
        ]
        .into_iter()
        .any(|disposition| policy.successors(disposition).contains(&edge.consumer) != recorded);
        if can_change {
            return Err(format!(
                "cannot resume unresolved Activation '{producer}' because a later result could change whether already-admitted successor '{}' is authorized; explicit reconciliation is required and no child continuation was admitted",
                edge.consumer
            ));
        }
    }
    Ok(())
}

pub(super) fn continuation_record_id(continuation: ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("a continuation identity is a valid typed record id")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn activation_for_route_lineage(
        summon: &str,
        continuation: &ExecutionContinuationRecord,
        obligations: &[RecordId],
    ) -> giwri_engine::ActivationRecord {
        let mut body: serde_json::Value =
            serde_json::from_slice(&activation_record().to_canonical_bytes()).unwrap();
        body["id"] = serde_json::json!(RecordId::generate(RecordKind::Activation).to_string());
        body["continuation"] = serde_json::json!(continuation.id().to_string());
        body["summon"] = serde_json::json!(summon);
        body["obligations"] = serde_json::json!(
            obligations
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        );
        giwri_engine::ActivationRecord::decode(&serde_json::to_vec(&body).unwrap()).unwrap()
    }

    fn route_decision_for_lineage(
        continuation: &ExecutionContinuationRecord,
        source: &giwri_engine::ActivationRecord,
        targets: &[Name],
        cohort: Option<RecordId>,
    ) -> giwri_engine::RouteDecisionRecord {
        let disposition = giwri_engine::TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            source.activation_id(),
            Disposition::Resolved,
        );
        let fate = giwri_engine::ActivationFate::Terminal(disposition);
        giwri_engine::RouteDecisionRecord::new_in_continuation(
            RecordId::generate(RecordKind::RouteDecision),
            continuation.id(),
            source,
            &fate,
            None,
            cohort,
            None,
            vec![giwri_engine::EvaluatedRouteFact::Disposition { fate: fate.id() }],
            giwri_engine::RouteDecisionMatch::PolicyDisposition {
                disposition: Disposition::Resolved,
                targets: targets.to_vec(),
            },
            targets.to_vec(),
            targets.to_vec(),
        )
        .unwrap()
    }

    fn obligation_for_lineage(
        continuation: &ExecutionContinuationRecord,
        decision: &giwri_engine::RouteDecisionRecord,
        source: &str,
        target: &str,
        cohort: Option<RecordId>,
    ) -> giwri_engine::EdgeObligationRecord {
        giwri_engine::EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            continuation,
            giwri_engine::EdgeObligationOrigin::RouteDecision {
                decision: decision.id(),
            },
            Some(Name::new(source).unwrap()),
            Name::new(target).unwrap(),
            None,
            cohort,
            Vec::new(),
        )
        .unwrap()
    }

    #[test]
    fn route_obligation_lineage_preserves_fork_roots_and_ends_them_at_a_join() {
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            RecordId::generate(RecordKind::GraphInstance),
        )
        .unwrap();
        let invocation_values = RecordId::generate(RecordKind::InvocationValues);
        let initial = giwri_engine::EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            giwri_engine::EdgeObligationOrigin::InitialEntry { invocation_values },
            None,
            Name::new("entry").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();
        let entry = activation_for_route_lineage("entry", &continuation, &[initial.id()]);
        let fork = route_decision_for_lineage(
            &continuation,
            &entry,
            &[Name::new("left").unwrap(), Name::new("right").unwrap()],
            None,
        );
        let left_path =
            obligation_for_lineage(&continuation, &fork, "entry", "left", Some(fork.id()));
        let right_path =
            obligation_for_lineage(&continuation, &fork, "entry", "right", Some(fork.id()));
        let left = activation_for_route_lineage("left", &continuation, &[left_path.id()]);
        let right = activation_for_route_lineage("right", &continuation, &[right_path.id()]);
        let left_route = route_decision_for_lineage(
            &continuation,
            &left,
            &[Name::new("join").unwrap()],
            Some(fork.id()),
        );
        let right_route = route_decision_for_lineage(
            &continuation,
            &right,
            &[Name::new("join").unwrap()],
            Some(fork.id()),
        );
        let left_join =
            obligation_for_lineage(&continuation, &left_route, "left", "join", Some(fork.id()));
        let right_join = obligation_for_lineage(
            &continuation,
            &right_route,
            "right",
            "join",
            Some(fork.id()),
        );
        let join =
            activation_for_route_lineage("join", &continuation, &[left_join.id(), right_join.id()]);
        let join_route =
            route_decision_for_lineage(&continuation, &join, &[Name::new("after").unwrap()], None);
        let after_join = obligation_for_lineage(&continuation, &join_route, "join", "after", None);
        let decisions = [fork, left_route, right_route, join_route];
        let obligations = [
            initial, left_path, right_path, left_join, right_join, after_join,
        ];
        let activations = [entry, left, right, join];

        let lineage = route_obligation_lineage(&decisions, &obligations, &activations).unwrap();

        assert_eq!(lineage.fork_roots[&obligations[0].id()], None);
        assert_eq!(
            lineage.fork_roots[&obligations[1].id()],
            Some(obligations[1].id())
        );
        assert_eq!(
            lineage.fork_roots[&obligations[2].id()],
            Some(obligations[2].id())
        );
        assert_eq!(
            lineage.fork_roots[&obligations[3].id()],
            Some(obligations[1].id())
        );
        assert_eq!(
            lineage.fork_roots[&obligations[4].id()],
            Some(obligations[2].id())
        );
        assert_eq!(lineage.fork_roots[&obligations[5].id()], None);
        assert_eq!(lineage.cohorts[&obligations[0].id()], None);
    }

    #[test]
    fn route_obligation_lineage_refuses_an_unrooted_cycle_or_missing_parent_edge() {
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            RecordId::generate(RecordKind::GraphInstance),
        )
        .unwrap();
        let source = activation_for_route_lineage(
            "build",
            &continuation,
            &[RecordId::generate(RecordKind::EdgeObligation)],
        );
        let decision = route_decision_for_lineage(
            &continuation,
            &source,
            &[Name::new("report").unwrap()],
            None,
        );
        let obligation = obligation_for_lineage(&continuation, &decision, "build", "report", None);

        let error = route_obligation_lineage(&[decision], &[obligation], &[source])
            .map_err(resume_route_error)
            .expect_err("a parent activation with no matching edge cannot seed lineage");

        assert!(
            error
                .to_string()
                .contains("no reconstructable fork-path identity")
        );
    }

    #[test]
    fn route_source_collection_propagates_projection_failures() {
        let activation = activation_record();
        let result = collect_prior_route_sources(&[activation], &BTreeMap::new(), |_| {
            Err("injected route source failure".to_owned())
        });
        let error = result.err().expect("the projection failure must propagate");

        assert_eq!(error, "injected route source failure");
    }

    #[test]
    fn prior_activation_projection_refuses_an_unknown_summon() {
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            RecordId::generate(RecordKind::GraphInstance),
        )
        .unwrap();
        let activation = activation_for_route_lineage("unknown", &continuation, &[]);

        let error = validate_activation_summon(&graph(), &activation).unwrap_err();

        assert!(error.contains("names unknown Summon 'unknown'"));
    }

    #[test]
    fn prior_activation_projection_refuses_a_duplicate_scoped_activation() {
        let origin = activation_record().origin().clone();
        let summon = Name::new("build").unwrap();
        let visit = RecordId::generate(RecordKind::LoopVisit);
        let mut activations = BTreeMap::new();
        insert_scoped_prior_activation(
            &mut activations,
            &summon,
            visit,
            giwri_engine::ResumedActivation::new(ActivationId::generate(), origin.clone(), None),
        )
        .unwrap();

        let error = insert_scoped_prior_activation(
            &mut activations,
            &summon,
            visit,
            giwri_engine::ResumedActivation::new(ActivationId::generate(), origin, None),
        )
        .unwrap_err();

        assert!(error.contains("multiple Activations for Summon 'build' in LoopVisit"));
    }

    #[test]
    fn resume_branch_reconstruction_errors_are_located_at_the_project() {
        let project_root = Path::new("/fixture/project");
        let payload = AwakenPayload {
            entries: Vec::new(),
            sandbox: "test".to_owned(),
            visits: Vec::new(),
            outcome: None,
            resume: None,
        };
        let error = finish_resumed_execution(
            payload,
            project_root,
            RecordId::generate(RecordKind::ExecutionContinuation),
            ExecutionContinuationId::generate(),
            Err(giwri_engine::RecoveryFailure::InvalidBranch {
                detail: "injected reconstruction failure".to_owned(),
            }),
            tempfile::tempdir().unwrap(),
        )
        .expect_err("reconstruction failure must be an admission error");
        let rendered = error.to_string();
        assert!(rendered.contains("fixture/project"));
        assert!(rendered.contains("injected reconstruction failure"));
    }

    #[test]
    fn pinned_invocation_loading_preserves_legacy_and_empty_argument_histories() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = graph();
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
            ContentDigest::compute(giwri_domain::DigestDomain::ElaboratedGraph, b"graph"),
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
            ContentDigest::compute(giwri_domain::DigestDomain::ElaboratedGraph, b"graph"),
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

    fn activation_record() -> giwri_engine::ActivationRecord {
        let graph = graph();
        let mut scheduled = crate::awaken_command::tests::ScheduledOrigins::default();
        giwri_engine::traverse(&graph, &BTreeSet::new(), &mut scheduled)
            .expect("the resume test graph traverses");
        let context = scheduled
            .contexts
            .get(&Name::new("build").unwrap())
            .expect("the graph entry is visited");
        giwri_engine::ActivationRecord::new(context, ExecutionContinuationId::generate())
    }

    fn terminal_waking_result_record(
        activation: &giwri_engine::ActivationRecord,
    ) -> giwri_engine::WakingResult {
        let waking = giwri_domain::WakingId::generate();
        giwri_engine::WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            waking,
            activation.activation_id(),
            giwri_engine::TerminalClassification::detailed(
                giwri_engine::DispositionDetail::nonzero_exit(1),
            ),
            giwri_engine::AttemptOutcome::Ended(giwri_sandbox::TerminalOutcome::Exited { code: 1 }),
            Vec::new(),
            giwri_engine::StdioFacts::undrained(),
            giwri_engine::EvidenceRetention::Always,
            Vec::new(),
            giwri_engine::CleanupOutcome::Removed,
            giwri_engine::SecretDeliveryProvenance::default(),
            giwri_domain::ObservationTimestamp::observe(giwri_domain::ClockQuality::Unknown),
            giwri_domain::ObservationDuration::from_millis(1),
        )
    }

    fn terminal_waking_result(
        activation: &giwri_engine::ActivationRecord,
    ) -> giwri_engine::WakingResultRoutingFacts {
        let result = terminal_waking_result_record(activation);
        giwri_engine::WakingResultRoutingFacts::decode(&result.to_canonical_bytes())
            .expect("the synthetic WakingResult is internally consistent")
    }

    #[test]
    fn an_unresolved_attempt_has_no_route_source() {
        let activation = activation_record();
        let result = terminal_waking_result_record(&activation);

        assert!(
            super::super::route_source_from_attempt(&result, None).is_none(),
            "an observed attempt without a semantic fate cannot authorize routing"
        );
    }

    fn boundary_capture(activation: &giwri_engine::ActivationRecord) -> BoundaryCapture {
        let config = ProjectConfig::parse(
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"resume-tests\"\n[capture]\ninclude = []\n",
        )
        .expect("the minimal project configuration parses");
        let tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"captured tree");
        let record = giwri_engine::CaptureRecord::new(
            giwri_domain::CaptureObservationId::generate(),
            tree,
            giwri_engine::SourceRootEvidence::new(
                "/fixture/source",
                &config,
                &giwri_grammar::ReservedPaths::from(&config),
            ),
            None,
            giwri_domain::AuthorityContext::new(
                giwri_domain::ObservationTimestamp::observe(giwri_domain::ClockQuality::Unknown),
                giwri_domain::PrincipalUse::new(
                    giwri_domain::PrincipalRef::unknown(),
                    giwri_domain::SelectionSource::Unknown,
                    giwri_domain::Assurance::Asserted,
                ),
                giwri_domain::InvocationCause::Boundary {
                    continuation: ExecutionContinuationId::generate(),
                    activation: activation.activation_id(),
                },
                giwri_domain::ProjectId::generate(),
            ),
        );
        BoundaryCapture {
            observation: record.id(),
            record,
            tree,
        }
    }

    fn loop_visit() -> giwri_engine::LoopVisitRecord {
        let tree = ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"visit tree");
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            ContentDigest::compute(giwri_domain::DigestDomain::DefinitionText, b"definition"),
            ContentDigest::compute(
                giwri_domain::DigestDomain::NormalizedDefinition,
                b"normalized",
            ),
            None,
            None,
            ContentDigest::compute(giwri_domain::DigestDomain::ElaboratedGraph, b"graph"),
            ContentDigest::compute(
                giwri_domain::DigestDomain::EffectiveConfiguration,
                b"configuration",
            ),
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
        .expect("the synthetic GraphInstance has valid record identities");
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            instance.id(),
        )
        .expect("the synthetic continuation belongs to the GraphInstance");
        giwri_engine::LoopVisitRecord::first(
            RecordId::generate(RecordKind::LoopVisit),
            &instance,
            &continuation,
            Name::new("build").unwrap(),
            2,
            Vec::new(),
        )
        .expect("the synthetic first visit is valid")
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
    fn prior_route_source_refuses_frontier_rows_without_their_required_durable_source() {
        use giwri_engine::FrontierState;

        let activation = activation_record();
        let projection = ResumeProjection::default();
        let terminal_dispositions = BTreeMap::new();
        let waking_results = BTreeMap::new();
        let cases = [
            (
                FrontierState::Resolved {
                    basis: giwri_domain::WakingId::generate(),
                },
                "has no restored resolution",
            ),
            (
                FrontierState::InputConflicted {
                    conflict: RecordId::generate(RecordKind::InputConflict),
                },
                "has no terminal disposition",
            ),
            (
                FrontierState::TerminalWithoutValue {
                    disposition: Disposition::ExecutionFailed,
                },
                "has no TerminalDisposition",
            ),
            (
                FrontierState::BoundaryResolved {
                    observation: RecordId::generate(RecordKind::Capture),
                },
                "has no restored observation",
            ),
        ];

        for (frontier, expected) in cases {
            let error = prior_route_source_for_frontier(
                &frontier,
                &projection,
                &terminal_dispositions,
                &waking_results,
                &activation,
            )
            .err()
            .expect("incomplete recovered facts cannot become route sources");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn prior_route_source_projects_terminal_attempt_and_capture_facts() {
        use giwri_engine::FrontierState;

        let activation = activation_record();
        let activation_id = activation.activation_id();
        let terminal = giwri_engine::TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation_id,
            Disposition::ExecutionFailed,
        );
        let result = terminal_waking_result(&activation);
        let waking_results = BTreeMap::from([(activation_id, (1, result.clone()))]);
        let terminal_dispositions = BTreeMap::from([(activation_id, terminal)]);
        let projection = ResumeProjection::default();
        let terminal_source = prior_route_source_for_frontier(
            &FrontierState::TerminalWithoutValue {
                disposition: Disposition::ExecutionFailed,
            },
            &projection,
            &terminal_dispositions,
            &waking_results,
            &activation,
        )
        .expect("terminal facts project")
        .expect("terminal frontier is routable");
        assert_eq!(terminal_source.waking_result, Some(result.clone()));
        assert_eq!(
            terminal_source.classification,
            Some(result.classification().clone())
        );

        let substituted = ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            activation_id,
            RecordId::generate(RecordKind::ActivationResolution),
            Vec::new(),
        );
        let mut substitution_projection = ResumeProjection::default();
        substitution_projection
            .activation_resolutions
            .insert(activation_id, substituted.clone());
        let substitution_source = prior_route_source_for_frontier(
            &FrontierState::SubstitutionResolved {
                source: substituted.basis().source().unwrap(),
            },
            &substitution_projection,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &activation,
        )
        .expect("substitution facts project")
        .expect("the substituted frontier is routable");
        assert_eq!(substitution_source.waking_result, None);

        let conflict = RecordId::generate(RecordKind::InputConflict);
        let conflict_terminal = giwri_engine::TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation_id,
            Disposition::InputConflicted,
        );
        let conflict_source = prior_route_source_for_frontier(
            &FrontierState::InputConflicted { conflict },
            &ResumeProjection::default(),
            &BTreeMap::from([(activation_id, conflict_terminal.clone())]),
            &BTreeMap::new(),
            &activation,
        )
        .expect("input-conflict facts project")
        .expect("the conflict frontier is routable");
        assert_eq!(conflict_source.input_conflict, Some(conflict));
        assert_eq!(
            conflict_source.fate,
            giwri_engine::ActivationFate::Terminal(conflict_terminal)
        );

        let skipped_terminal = giwri_engine::TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            activation_id,
            Disposition::Skipped,
        );
        let skipped_source = prior_route_source_for_frontier(
            &FrontierState::TerminalWithoutValue {
                disposition: Disposition::Skipped,
            },
            &ResumeProjection::default(),
            &BTreeMap::from([(activation_id, skipped_terminal)]),
            &BTreeMap::new(),
            &activation,
        )
        .expect("skip facts project")
        .expect("the skipped frontier is routable");
        assert_eq!(
            skipped_source.classification,
            Some(giwri_engine::TerminalClassification::detailed(
                giwri_engine::DispositionDetail::upstream_not_activated(),
            ))
        );
    }

    #[test]
    fn prior_route_source_checks_boundary_capture_provenance() {
        use giwri_engine::FrontierState;

        let activation = activation_record();
        let activation_id = activation.activation_id();
        let mut projection = ResumeProjection::default();
        let capture = boundary_capture(&activation);
        let observation = capture.observation;
        projection
            .captures
            .insert(activation.summon().clone(), capture);
        let mismatch = prior_route_source_for_frontier(
            &FrontierState::BoundaryResolved {
                observation: RecordId::generate(RecordKind::Capture),
            },
            &projection,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &activation,
        )
        .err()
        .expect("an unrelated Capture cannot resolve this Activation");
        assert!(
            mismatch.contains("has no restored observation"),
            "{mismatch}"
        );

        let capture_source = prior_route_source_for_frontier(
            &FrontierState::BoundaryResolved { observation },
            &projection,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &activation,
        )
        .expect("matching capture facts project")
        .expect("boundary frontier is routable");
        assert!(matches!(
            capture_source.fate,
            giwri_engine::ActivationFate::Capture { activation: id, .. } if id == activation_id
        ));
    }

    #[test]
    fn prior_terminal_disposition_projection_rejects_malformed_and_competing_facts() {
        let activation = ActivationId::generate();
        let mut dispositions = BTreeMap::new();
        let id = RecordId::generate(RecordKind::TerminalDisposition);
        let error = insert_prior_terminal_disposition(&mut dispositions, id, b"not a record")
            .expect_err("malformed selected bodies cannot be projected");
        assert!(error.contains("is invalid"), "{error}");

        let first =
            giwri_engine::TerminalDisposition::new(id, activation, Disposition::ExecutionFailed);
        insert_prior_terminal_disposition(&mut dispositions, id, &first.to_canonical_bytes())
            .expect("a valid selected fact projects");
        let competing_id = RecordId::generate(RecordKind::TerminalDisposition);
        let competing = giwri_engine::TerminalDisposition::new(
            competing_id,
            activation,
            Disposition::ExecutionFailed,
        );
        let error = insert_prior_terminal_disposition(
            &mut dispositions,
            competing_id,
            &competing.to_canonical_bytes(),
        )
        .expect_err("one Activation cannot be routed from competing terminal facts");
        assert!(error.contains("competing terminal dispositions"), "{error}");
    }

    #[test]
    fn prior_waking_result_projection_validates_both_record_and_waking_link() {
        let activation = activation_record();
        let registered_id = RecordId::generate(RecordKind::WakingResult);
        let mut results = BTreeMap::new();
        let error = insert_prior_waking_result(
            &mut results,
            &BTreeMap::new(),
            registered_id,
            b"not a record",
        )
        .expect_err("a malformed selected result cannot be projected");
        assert!(error.contains("is invalid"), "{error}");

        let result = terminal_waking_result_record(&activation);
        let bytes = result.to_canonical_bytes();
        let error = insert_prior_waking_result(&mut results, &BTreeMap::new(), result.id(), &bytes)
            .expect_err("a WakingResult must refer to a Waking in the selected branch");
        assert!(error.contains("has no selected Waking"), "{error}");

        insert_prior_waking_result(
            &mut results,
            &BTreeMap::from([(result.waking(), 1)]),
            result.id(),
            &bytes,
        )
        .expect("a selected WakingResult with its Waking projects");
        assert_eq!(results[&activation.activation_id()].0, 1);

        let error = insert_prior_waking_result(
            &mut results,
            &BTreeMap::from([(result.waking(), 1)]),
            result.id(),
            &bytes,
        )
        .expect_err("one Activation cannot have competing results for the same attempt");
        assert!(
            error.contains("competing WakingResults at attempt 1"),
            "{error}"
        );
    }

    #[test]
    fn preflight_reports_an_origin_mismatch_before_a_child_is_admitted() {
        let graph = graph();
        let build = Name::new("build").unwrap();
        let selected = std::collections::BTreeSet::from([build.clone()]);
        let prior = BTreeMap::from([(
            build,
            giwri_engine::ResumedActivation::new(
                ActivationId::generate(),
                giwri_engine::ActivationOrigin::Entry {
                    selected: false,
                    selection: giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
                },
                Some(Disposition::Resolved),
            ),
        )]);

        let error = preflight_resume(
            &graph,
            &selected,
            &prior,
            &BTreeMap::new(),
            &[],
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        )
        .expect_err("preflight must preserve the immutable selected-entry origin");
        assert!(error.contains("origin"), "{error}");
    }

    #[test]
    fn preflight_maps_a_bounded_replay_error() {
        let graph = bounded_graph();
        let selected = std::collections::BTreeSet::from([Name::new("iterate").unwrap()]);
        let visits = [loop_visit()];
        let error = preflight_resume(
            &graph,
            &selected,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &visits,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        )
        .expect_err("a cycle with no first visit for its declared entry is malformed");
        assert_ne!(error, "");
    }

    #[test]
    fn preflight_reuses_recorded_visit_targets_and_their_next_visit() {
        let graph = graph();
        let visit = loop_visit();
        let build = Name::new("build").unwrap();
        let report = Name::new("report").unwrap();
        let activation = ActivationId::generate();
        let targets = BTreeMap::from([(
            (build.clone(), activation),
            BTreeSet::from([report.clone()]),
        )]);
        let next_visits = BTreeMap::from([(activation, visit.clone())]);
        let prior = BTreeMap::new();
        let scoped_prior = BTreeMap::new();
        let mut preflight = ResumePreflight {
            has_work: false,
            graph: &graph,
            prior: &prior,
            scoped_prior: &scoped_prior,
            loop_visits: std::slice::from_ref(&visit),
            next_loop_visits: &next_visits,
            last_reported_dispositions: BTreeMap::new(),
            prior_route_targets: &targets,
            routing_after_decision: None,
        };

        let selection = preflight
            .route_targets_in_visit(&build, activation, Disposition::Resolved, &visit)
            .expect("recorded visit routing is readable")
            .expect("the prior route decision supplies a target selection");
        assert_eq!(selection.targets(), &BTreeSet::from([report]));
        assert_eq!(selection.next_loop_visit(), Some(&visit));
    }

    #[test]
    fn preflight_route_and_policy_targets_can_end_a_bounded_path() {
        let graph = graph();
        let visit = loop_visit();
        let build = Name::new("build").unwrap();
        let report = Name::new("report").unwrap();
        let activation = ActivationId::generate();
        let targets = BTreeMap::from([(
            (build.clone(), activation),
            BTreeSet::from([report.clone()]),
        )]);
        let prior = BTreeMap::new();
        let scoped_prior = BTreeMap::new();
        let no_next_visits = BTreeMap::new();
        let mut preflight = ResumePreflight {
            has_work: false,
            graph: &graph,
            prior: &prior,
            scoped_prior: &scoped_prior,
            loop_visits: std::slice::from_ref(&visit),
            next_loop_visits: &no_next_visits,
            last_reported_dispositions: BTreeMap::new(),
            prior_route_targets: &targets,
            routing_after_decision: None,
        };

        let route = preflight
            .route_targets_in_visit(&build, activation, Disposition::Resolved, &visit)
            .expect("recorded route targets are readable")
            .expect("the selected route exists");
        assert_eq!(route.targets(), &BTreeSet::from([report.clone()]));
        assert_eq!(route.next_loop_visit(), None);

        let policy = preflight
            .policy_targets_in_visit(
                &build,
                activation,
                Disposition::Resolved,
                BTreeSet::new(),
                &visit,
            )
            .expect("recorded policy targets are readable")
            .expect("the selected policy targets exist");
        assert_eq!(policy.targets(), &BTreeSet::from([report]));
        assert_eq!(policy.next_loop_visit(), None);
    }

    #[test]
    fn preflight_starts_a_bounded_cycle_before_its_first_visit_is_persisted() {
        let graph = bounded_graph();
        let selected = BTreeSet::from([Name::new("iterate").unwrap()]);

        let has_work = preflight_resume(
            &graph,
            &selected,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &[],
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        )
        .expect("an unstarted bounded cycle is ready to resume");

        assert!(has_work);
    }

    #[test]
    fn resume_refuses_a_json_identity_paired_with_different_projected_bytes() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let json = content
            .preserve(giwri_domain::DigestDomain::JsonValue, b"1")
            .unwrap()
            .digest();
        let matching_file = content
            .preserve(giwri_domain::DigestDomain::FileContent, b"1")
            .unwrap()
            .digest();
        let other_file = content
            .preserve(giwri_domain::DigestDomain::FileContent, b"2")
            .unwrap()
            .digest();

        assert!(
            validate_resolved_value(
                &content,
                giwri_engine::ImmutableValue::json_file(matching_file, json).unwrap(),
            )
            .is_ok()
        );
        assert!(
            validate_resolved_value(
                &content,
                giwri_engine::ImmutableValue::json_file(other_file, json).unwrap(),
            )
            .unwrap_err()
            .contains("does not match its file projection")
        );
    }

    #[test]
    fn resume_restores_a_settled_collection_output_with_its_collection_domain() {
        let root = tempfile::TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(root.path()).unwrap());
        let graph = crate::document_loading::load_text(
            concat!(
                "giwri_schema = \"0.5.1\"\n",
                "[ritual]\nname = \"collection-output\"\nentries = [\"build\"]\n",
                "default-runtime = \"local\"\n[ritual.runtime.local]\n",
                "[ritual.summon.build]\ncommand = [\"true\"]\n",
                "slots.results = { path = \"/results.json\", kind = \"collection\" }\n",
                "slots.metadata = { path = \"/metadata.json\", kind = \"json\" }\n",
            )
            .to_owned(),
        )
        .unwrap()
        .graph;
        let name = Name::new("build").unwrap();
        let slot = Name::new("results").unwrap();
        let activation = ActivationId::generate();
        let collection = content
            .preserve(giwri_domain::DigestDomain::CollectionValue, b"[]")
            .unwrap()
            .digest();
        let metadata = content
            .preserve(giwri_domain::DigestDomain::JsonValue, b"2")
            .unwrap()
            .digest();
        let resolution = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            activation,
            giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
            vec![
                giwri_engine::SlotCandidate::new(slot.clone(), SlotKind::Collection, collection),
                giwri_engine::SlotCandidate::new(
                    Name::new("metadata").unwrap(),
                    SlotKind::Json,
                    metadata,
                ),
            ],
        );
        let bytes = resolution.to_canonical_bytes();
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).unwrap();

        let restored = restore_activation_resolution(&content, &graph, &name, &facts, &bytes)
            .expect(
                "a settled Collection output is valid even while Collection inputs are deferred",
            );

        assert_eq!(restored.value(&slot), Some(collection));
        assert_eq!(
            restored.value(&Name::new("metadata").unwrap()),
            Some(metadata)
        );
    }

    const TWO_SUMMONS: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"resume-tests\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "policy.resolved = [\"report\"]\n\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
    );

    fn graph() -> ValidatedRitual {
        crate::document_loading::load_text(TWO_SUMMONS.to_owned())
            .expect("the resume test Ritual is valid")
            .graph
    }

    fn bounded_graph() -> ValidatedRitual {
        crate::document_loading::load_text(
            concat!(
                "giwri_schema = \"0.5.1\"\n",
                "[ritual]\nname = \"bounded-resume-tests\"\n",
                "entries = [\"iterate\"]\ndefault-runtime = \"local\"\n",
                "[ritual.runtime.local]\n",
                "[ritual.argument.rounds]\nkind = \"json\"\n",
                "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n",
                "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
                "max_visits = { from = \"invocation.rounds\" }\n",
                "policy.resolved = [\"finish\", \"iterate\"]\n",
                "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            )
            .to_owned(),
        )
        .expect("the bounded resume test Ritual is valid")
        .graph
    }

    fn incoming_origin(source_activation: ActivationId) -> giwri_engine::ActivationOrigin {
        let activation = RecordId::generate(RecordKind::Activation);
        let continuation = RecordId::generate(RecordKind::ExecutionContinuation);
        let bytes = serde_json::to_vec(&serde_json::json!({
            "continuation": continuation.to_string(),
            "id": activation.to_string(),
            "origin": {
                "edges": [{
                    "activated": true,
                    "producer": "build",
                    "producer_kind": "summon",
                    "source_activation": RecordId::new(
                        RecordKind::Activation,
                        source_activation.as_uuid(),
                    ).expect("the source is an Activation identity").to_string(),
                }],
                "kind": "incoming_edges",
            },
            "schema": 1,
            "summon": "report",
        }))
        .expect("the synthetic Activation is JSON");
        giwri_engine::ActivationRecord::decode(&bytes)
            .expect("the synthetic incoming-edge Activation decodes")
            .origin()
            .clone()
    }

    #[test]
    fn routing_mismatch_discards_the_preflight_placeholder() {
        let graph = graph();
        let pending = Name::new("build").expect("the Summon name is valid");
        let other = Name::new("report").expect("the Summon name is valid");
        let activation = ActivationId::generate();
        let prior = BTreeMap::new();
        let prior_route_targets = BTreeMap::new();
        let mut preflight = ResumePreflight {
            has_work: false,
            graph: &graph,
            prior: &prior,
            scoped_prior: &BTreeMap::new(),
            loop_visits: &[],
            next_loop_visits: &BTreeMap::new(),
            last_reported_dispositions: BTreeMap::new(),
            prior_route_targets: &prior_route_targets,
            routing_after_decision: Some((pending, activation, None)),
        };

        assert_eq!(
            preflight.disposition_for_routing(&other, activation, Disposition::Resolved),
            None,
            "a stale routing callback cannot use the placeholder disposition"
        );
    }

    #[test]
    fn unresolved_route_rewrite_checks_fail_closed_on_inconsistent_inputs() {
        let graph = graph();
        let build = Name::new("build").expect("the producer name is valid");
        let report = Name::new("report").expect("the successor name is valid");
        let activation = ActivationId::generate();
        let entry = giwri_engine::ActivationOrigin::Entry {
            selected: true,
            selection: giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        };

        assert!(
            refuse_unresolved_route_rewrites(&graph, &BTreeMap::new(), &build, activation).is_ok()
        );

        let mismatched = BTreeMap::from([(
            build.clone(),
            giwri_engine::ResumedActivation::new(activation, entry.clone(), None),
        )]);
        assert!(
            refuse_unresolved_route_rewrites(&graph, &mismatched, &build, ActivationId::generate())
                .is_ok()
        );

        let settled = BTreeMap::from([(
            build.clone(),
            giwri_engine::ResumedActivation::new(
                activation,
                entry.clone(),
                Some(Disposition::Resolved),
            ),
        )]);
        assert!(refuse_unresolved_route_rewrites(&graph, &settled, &build, activation).is_ok());

        let no_policy_name = Name::new("absent").expect("the synthetic name is valid");
        let no_policy = BTreeMap::from([(
            no_policy_name.clone(),
            giwri_engine::ResumedActivation::new(activation, entry.clone(), None),
        )]);
        assert!(
            refuse_unresolved_route_rewrites(&graph, &no_policy, &no_policy_name, activation)
                .is_ok()
        );

        let missing_origin = BTreeMap::from([
            (
                build.clone(),
                giwri_engine::ResumedActivation::new(activation, entry.clone(), None),
            ),
            (
                report.clone(),
                giwri_engine::ResumedActivation::new(
                    ActivationId::generate(),
                    giwri_engine::ActivationOrigin::Entry {
                        selected: false,
                        selection: giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
                    },
                    Some(Disposition::Skipped),
                ),
            ),
        ]);
        let error = refuse_unresolved_route_rewrites(&graph, &missing_origin, &build, activation)
            .expect_err("a direct successor must record the producer edge");
        assert!(error.contains("no recorded origin for edge"), "{error}");

        let wrong_source = ActivationId::generate();
        let conflicting_origin = BTreeMap::from([
            (
                build.clone(),
                giwri_engine::ResumedActivation::new(activation, entry, None),
            ),
            (
                report,
                giwri_engine::ResumedActivation::new(
                    ActivationId::generate(),
                    incoming_origin(wrong_source),
                    Some(Disposition::Skipped),
                ),
            ),
        ]);
        let error =
            refuse_unresolved_route_rewrites(&graph, &conflicting_origin, &build, activation)
                .expect_err("a recorded edge cannot name a different producer Activation");
        assert!(error.contains("conflicting source Activation"), "{error}");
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
