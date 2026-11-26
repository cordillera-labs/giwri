//! Shared CLI engine fixtures used by test modules, not an execution adapter.
use super::*;
use crate::content_substrate::open_content_substrate;
use std::path::PathBuf;
use tempfile::TempDir;

/// The project root, opened and held, for the tests that call the anchored
/// entry points directly.
///
/// Production opens this once at project resolution and threads it; a test
/// that starts from a fixture directory has to do the same thing, and does
/// it here rather than fifteen times.
pub(super) fn held(root: &Path) -> ProjectAnchor {
    ProjectAnchor::open(root).expect("a fixture project root opens")
}

pub(super) fn with_engine<R>(
    ritual_text: &str,
    exercise: impl FnOnce(&mut Engine<'_, '_, AnySandbox>) -> R,
) -> R {
    with_engine_and_sandbox(ritual_text, &AnySandbox::None(Unsandboxed::new()), exercise)
}

pub(super) fn with_engine_and_sandbox<R>(
    ritual_text: &str,
    sandbox: &AnySandbox,
    exercise: impl FnOnce(&mut Engine<'_, '_, AnySandbox>) -> R,
) -> R {
    let project = TempDir::new().unwrap();
    let anchor = held(project.path());
    let config = ProjectConfig::parse(
        r#"
giwri_schema = "0.5.1"
[project]
id = "01920000-0000-7000-8000-000000000001"
name = "engine-fixture"
[capture]
include = []
"#,
    )
    .unwrap();
    let graph = crate::document_loading::load_text(ritual_text.to_owned())
        .unwrap()
        .graph;
    let selected = graph.ritual().entries.clone();
    let invocation_values = resolve_invocation_arguments(&graph.ritual().arguments, &[]).unwrap();
    let effective = EffectiveConfigurationSnapshot::with_invocation_values(
        &selected,
        giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        &invocation_values,
    );

    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(project.path(), &observation).expect("the test store opens");
    let registry =
        DurableRecordRegistry::observed_by_with_content_index(content.clone(), observation, &index);
    let cache = MaterializationCache::under_anchored(&anchor);
    let executor_instance = ExecutorInstanceId::generate();
    let executor = std::sync::Arc::new(Executor::new(
        content.as_ref(),
        &registry,
        sandbox,
        &cache,
        project.path().join(".giwri/engine-fixture"),
        executor_instance,
    ));
    let capture = RecordId::generate(RecordKind::Capture);
    let tree = ContentDigest::compute(DigestDomain::Tree, b"engine fixture tree");
    let graph_instance = GraphInstanceRecord::new(
        RecordId::generate(RecordKind::GraphInstance),
        ContentDigest::compute(DigestDomain::DefinitionText, b"engine fixture definition"),
        ContentDigest::compute(DigestDomain::NormalizedDefinition, b"engine fixture ritual"),
        None,
        None,
        ContentDigest::compute(DigestDomain::ElaboratedGraph, b"engine fixture graph"),
        effective.digest(),
        capture,
        tree,
        giwri_engine::GraphInstanceSource::ExternalLocalPath(PathBuf::from("/fixture/ritual.toml")),
        ObservationTimestamp::observe(ClockQuality::Unknown),
        "test",
        "0.1.0",
        None,
    )
    .unwrap();
    let continuation = ExecutionContinuationId::generate();
    let continuation_record = ExecutionContinuationRecord::root(
        RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid()).unwrap(),
        graph_instance.id(),
    )
    .unwrap();
    let invocation_record = InvocationValuesRecord::new(
        RecordId::generate(RecordKind::InvocationValues),
        &graph_instance,
        &continuation_record,
        &effective,
    )
    .unwrap();
    let admission = AdmissionCapture {
        observation: capture,
        tree,
        warnings: Vec::new(),
    };
    let (completion_sender, completion_receiver) = std::sync::mpsc::channel();
    let mut engine = new_empty_engine! {
        graph: &graph,
        executor: executor,
        continuation: continuation,
        continuation_record: &continuation_record,
        invocation_values: &invocation_values,
        invocation_record: Some(&invocation_record),
        graph_instance: graph_instance.id(),
        graph_instance_record: &graph_instance,
        content: content.as_ref(),
        registry: &registry,
        project_root: project.path(),
        anchor: &anchor,
        config: &config,
        cache: &cache,
        executor_instance: executor_instance,
        admission: admission,
        events: None,
        max_in_flight: 1,
        completion_sender: completion_sender,
        completion_receiver: completion_receiver,
    };
    exercise(&mut engine)
}
