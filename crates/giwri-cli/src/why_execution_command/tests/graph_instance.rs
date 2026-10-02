use super::super::graph_instance::{
    WhyContinuationSegment, WhyGraphInstance, WhyGraphInstanceActivation, WhyGraphInstanceBranch,
    WhyGraphInstanceContinuation, WhyGraphInstanceSource, WhyPinnedContent, digest_spelling,
};
use super::*;
use giwri_domain::InvocationCause;
use giwri_history::HistoryIdentity;

#[test]
fn graph_instance_question_answers_with_pinned_origins_in_both_modes() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let graph_instance = reopen(root.path()).graph_instances[0].id().to_string();

    let graph_human = run(
        false,
        root.path(),
        RecordedQuestion::GraphInstance,
        &graph_instance,
    )
    .unwrap();
    assert!(graph_human.contains(&format!("graph instance {graph_instance}")));
    assert!(graph_human.contains("entry root: selected (automatic_sole_entry)"));
    assert!(graph_human.contains("<- build (summon) satisfied the AND-join"));

    let graph_machine = run(
        true,
        root.path(),
        RecordedQuestion::GraphInstance,
        &graph_instance,
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&graph_machine).unwrap();
    assert_eq!(value["payload"]["graph_instance"], graph_instance);
    assert_eq!(
        value["payload"]["project"],
        "01920000-0000-7000-8000-000000000001"
    );
    assert_eq!(value["payload"]["source"]["kind"], "project_relative");
    assert_eq!(value["payload"]["source"]["matches_loaded_text"], true);
    assert_eq!(value["payload"]["definition_text"]["content"], LINEAR);
    assert_eq!(
        value["payload"]["continuations"].as_array().unwrap().len(),
        1
    );
    assert_eq!(value["payload"]["branches"].as_array().unwrap().len(), 1);
    let configuration: serde_json::Value = serde_json::from_str(
        value["payload"]["effective_configuration"]["content"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(configuration["selection_source"], "automatic_sole_entry");
    let activations = value["payload"]["activations"].as_array().unwrap();
    let root = activations
        .iter()
        .find(|row| row["summon"] == "build")
        .unwrap();
    assert_eq!(root["provenance"]["origin"], "entry");
    assert_eq!(root["provenance"]["selected"], true);
    let consumer = activations
        .iter()
        .find(|row| row["summon"] == "report")
        .unwrap();
    assert_eq!(consumer["provenance"]["origin"], "incoming_edges");
    assert_eq!(
        consumer["provenance"]["incoming_edges"][0]["producer"],
        "build"
    );
    assert_eq!(
        consumer["provenance"]["incoming_edges"][0]["activated"],
        true
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the graph-instance branch fixture verifies sibling provenance is never flattened into one continuation"
)]
fn graph_instance_query_keeps_sibling_continuations_as_separate_branches() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));

    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let root_records = giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .unwrap();
    assert_eq!(
        root_records.len(),
        1,
        "the fresh run has one root continuation"
    );
    let parent = root_records
        .first()
        .expect("the fresh run admitted its root continuation");
    let parent_id = parent.id();
    let graph_instance = parent.graph_instance();
    let recovery = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        ExecutionContinuationId::from_uuid(parent_id.as_uuid()).unwrap(),
        &Promised::nothing(),
    )
    .unwrap();
    let inherited_cut = recovery.segments()[0].record_ids().to_vec();
    drop(recovery);

    for _ in 0..2 {
        let child = ExecutionContinuationRecord::child(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph_instance,
            parent_id,
            inherited_cut.clone(),
        )
        .unwrap();
        let body = child.to_canonical_bytes();
        let preserved = content
            .preserve(ExecutionContinuationRecord::DOMAIN, &body)
            .unwrap();
        let mut transaction = registry.begin().unwrap();
        transaction.admit(child.id(), preserved).unwrap();
        transaction.finalize().unwrap();
    }
    drop(registry);
    drop(content);

    let graph_instance = graph_instance.to_string();
    let rendered = run(
        true,
        root.path(),
        RecordedQuestion::GraphInstance,
        &graph_instance,
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
    let continuations = value["payload"]["continuations"].as_array().unwrap();
    assert_eq!(continuations.len(), 3);
    assert_eq!(
        continuations
            .iter()
            .filter(|continuation| continuation["parent"] == parent_id.to_string())
            .count(),
        2
    );
    let branches = value["payload"]["branches"].as_array().unwrap();
    assert_eq!(branches.len(), 2);
    assert!(branches.iter().all(|branch| {
        branch["lineage"].as_array().unwrap().len() == 2
            && branch["segments"].as_array().unwrap()[1]["records"]
                .as_array()
                .unwrap()
                .is_empty()
    }));
    for branch in branches {
        let root = &branch["segments"].as_array().unwrap()[0];
        let records = root["records"].as_array().unwrap();
        let activations = root["activations"].as_array().unwrap();
        let wakings = root["wakings"].as_array().unwrap();
        assert!(
            !activations.is_empty(),
            "root-owned Activations are visible: {root}"
        );
        assert!(!wakings.is_empty(), "root-owned Wakings are visible");
        for owned in activations.iter().chain(wakings) {
            assert_eq!(
                records.iter().filter(|record| *record == owned).count(),
                1,
                "each segment lists its direct Activation/Waking exactly once"
            );
        }
        let child = &branch["segments"].as_array().unwrap()[1];
        assert!(child["activations"].as_array().unwrap().is_empty());
        assert!(child["wakings"].as_array().unwrap().is_empty());
    }
    assert!(
        value["payload"]["activations"]
            .as_array()
            .unwrap()
            .is_empty(),
        "forked branch state is reported only under explicit leaves"
    );
}

#[test]
fn graph_instance_query_refuses_a_persisted_child_with_a_missing_frontier_member() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));

    let content = Arc::new(ContentStore::new(
        LocalObjectStore::create(root.path()).unwrap(),
    ));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let roots = giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .unwrap();
    assert_eq!(
        roots.len(),
        1,
        "the completed run has one root continuation"
    );
    let parent = &roots[0];
    let absent = RecordId::generate(RecordKind::Waking);
    let child = ExecutionContinuationRecord::child(
        RecordId::generate(RecordKind::ExecutionContinuation),
        parent.graph_instance(),
        parent.id(),
        vec![absent],
    )
    .unwrap();
    let preserved = content
        .preserve(
            ExecutionContinuationRecord::DOMAIN,
            &child.to_canonical_bytes(),
        )
        .unwrap();
    let mut transaction = registry.begin().unwrap();
    transaction.admit(child.id(), preserved).unwrap();
    transaction.finalize().unwrap();
    let before = registry.enumerate(None).unwrap();
    drop(registry);
    drop(content);

    let error = run(
        true,
        root.path(),
        RecordedQuestion::GraphInstance,
        &parent.graph_instance().to_string(),
    )
    .expect_err("the missing cut member must prevent a branch explanation");
    assert_eq!(
        crate::error_code::code(&error),
        "unreadable_recorded_history"
    );
    assert!(error.to_string().contains(&absent.to_string()), "{error}");

    let content = Arc::new(ContentStore::new(
        LocalObjectStore::create(root.path()).unwrap(),
    ));
    let registry = DurableRecordRegistry::create(root.path(), content).unwrap();
    assert_eq!(registry.enumerate(None).unwrap(), before);
}

/// The historical query reads exact retained source bytes and the typed
/// locator from CAS/registry state, even after the working file disappears.
#[test]
fn graph_instance_query_uses_the_pinned_source_after_the_ritual_is_removed() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let anchor = held(root.path());
    let recorded = Recorded::read("test", &anchor).unwrap();
    let graph_instance = recorded.graph_instances[0].id().to_string();
    fs::remove_file(&ritual).unwrap();

    let explained = explain_graph_instance(&recorded, &graph_instance).unwrap();
    assert_eq!(explained.definition_text.content, LINEAR);
    assert_eq!(explained.source.kind, "project_relative");
    assert_eq!(explained.source.path, "r.toml");
    assert!(render_graph_instance(&explained).contains("admission Capture source bytes match"));

    let answer = run(
        true,
        root.path(),
        RecordedQuestion::GraphInstance,
        &graph_instance,
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(value["payload"]["definition_text"]["content"], LINEAR);
    assert_eq!(value["payload"]["source"]["path"], "r.toml");
    assert_eq!(value["payload"]["source"]["matches_loaded_text"], true);
    assert!(value["payload"]["project"].is_string());
}

#[test]
fn graph_instance_query_retains_and_reports_an_external_local_path() {
    let (root, _) = project(LINEAR);
    let external = tempfile::tempdir().unwrap();
    let ritual = external.path().join("external.r.toml");
    fs::write(&ritual, LINEAR).unwrap();
    assert!(awaken(root.path(), &ritual, &[]));

    let anchor = held(root.path());
    let recorded = Recorded::read("test", &anchor).unwrap();
    let instance = recorded.graph_instances[0].id().to_string();
    let explained = explain_graph_instance(&recorded, &instance).unwrap();
    assert_eq!(explained.definition_text.content, LINEAR);
    assert_eq!(explained.source.kind, "external_local_path");
    assert_eq!(explained.source.path, ritual.display().to_string());
    let rendered = render_graph_instance(&explained);
    assert!(rendered.contains("from external_local_path"));
    assert!(rendered.contains(&ritual.display().to_string()));
    assert!(!rendered.contains("admission Capture source bytes"));
}

#[cfg(unix)]
#[test]
fn external_local_path_output_uses_the_lossless_recorded_path_spelling() {
    use std::os::unix::ffi::OsStringExt;

    let non_utf8 =
        std::path::PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/r\xff.toml".to_vec()));
    assert_eq!(
        giwri_engine::source_path_spelling(&non_utf8),
        "/tmp/r%FF.toml"
    );
    assert_eq!(
        giwri_engine::source_path_spelling(std::path::Path::new("/tmp/literal%FF.toml")),
        "/tmp/literal%25FF.toml",
        "a literal percent escape remains distinct from an encoded raw path byte"
    );
}

#[test]
fn graph_instance_query_refuses_a_missing_typed_definition_association() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let mut recorded = reopen(root.path());
    let existing = recorded.graph_instances[0].clone();
    let absent_revision = RecordId::generate(RecordKind::RitualRevision);
    recorded.graph_instances[0] = GraphInstanceRecord::new(
        existing.id(),
        existing.definition_text(),
        existing.normalized_ritual(),
        existing.normalized_fault_overlay(),
        existing.normalized_run_metadata(),
        existing.elaborated_graph(),
        existing.effective_configuration(),
        existing.admission_capture(),
        existing.admission_tree(),
        existing.source().clone(),
        existing.started_at(),
        existing.executor_profile(),
        existing.giwri_version(),
        Some(absent_revision),
    )
    .unwrap();

    let error = explain_graph_instance(&recorded, &existing.id().to_string()).unwrap_err();
    assert_eq!(
        crate::error_code::code(&error),
        "unreadable_recorded_history"
    );
    assert!(error.to_string().contains("no admitted RitualRevision"));
}

#[test]
fn graph_instance_query_refuses_incoherent_roots_captures_and_pinned_bytes() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let graph_instance = reopen(root.path()).graph_instances[0].id().to_string();

    let mut recorded = reopen(root.path());
    recorded.continuations.clear();
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("exactly one admitted root continuation")
    );

    let mut recorded = reopen(root.path());
    let root_continuation = recorded.continuations[0].clone();
    recorded.continuations.push(root_continuation);
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("exactly one admitted root continuation")
    );

    let mut recorded = reopen(root.path());
    recorded.captures.clear();
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(error.to_string().contains("no admission Capture"));

    let mut recorded = reopen(root.path());
    let old = recorded.graph_instances[0].clone();
    recorded.graph_instances[0] = rebuild_graph_instance(
        &old,
        old.definition_text(),
        old.effective_configuration(),
        giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::Tree, b"other tree"),
        old.ritual_revision(),
    );
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("does not agree with its pinned tree and cause")
    );

    let mut recorded = reopen(root.path());
    let old = recorded.graph_instances[0].clone();
    let absent_definition = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::DefinitionText,
        b"not in CAS",
    );
    recorded.graph_instances[0] = rebuild_graph_instance(
        &old,
        absent_definition,
        old.effective_configuration(),
        old.admission_tree(),
        old.ritual_revision(),
    );
    assert!(explain_graph_instance(&recorded, &graph_instance).is_err());

    let mut recorded = reopen(root.path());
    let old = recorded.graph_instances[0].clone();
    let content = ContentStore::new(
        LocalObjectStore::create(root.path()).expect("the project store can be reopened"),
    );
    let invalid_definition = content
        .preserve(giwri_domain::DigestDomain::DefinitionText, &[0xff])
        .unwrap()
        .digest();
    recorded.content = Arc::new(content);
    recorded.graph_instances[0] = rebuild_graph_instance(
        &old,
        invalid_definition,
        old.effective_configuration(),
        old.admission_tree(),
        old.ritual_revision(),
    );
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(error.to_string().contains("invalid utf-8"), "{error}");

    let mut recorded = reopen(root.path());
    let old = recorded.graph_instances[0].clone();
    let content = ContentStore::new(
        LocalObjectStore::create(root.path()).expect("the project store can be reopened"),
    );
    let invalid_configuration = content
        .preserve(giwri_domain::DigestDomain::EffectiveConfiguration, &[0xff])
        .unwrap()
        .digest();
    recorded.content = Arc::new(content);
    recorded.graph_instances[0] = rebuild_graph_instance(
        &old,
        old.definition_text(),
        invalid_configuration,
        old.admission_tree(),
        old.ritual_revision(),
    );
    let error = explain_graph_instance(&recorded, &graph_instance).unwrap_err();
    assert!(error.to_string().contains("invalid utf-8"), "{error}");
}

#[test]
fn optional_digest_spelling_preserves_present_and_absent_values() {
    let present = ContentDigest::compute(
        giwri_domain::DigestDomain::NormalizedFaultOverlay,
        b"fault overlay",
    );
    assert_eq!(digest_spelling(Some(present)), Some(present.to_string()));
    assert_eq!(digest_spelling(None), None);
}

#[test]
fn graph_instance_query_refuses_missing_configuration_bytes() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let mut recorded = reopen(root.path());
    let old = recorded.graph_instances[0].clone();
    let absent_configuration = ContentDigest::compute(
        giwri_domain::DigestDomain::EffectiveConfiguration,
        b"not preserved",
    );
    recorded.graph_instances[0] = rebuild_graph_instance(
        &old,
        old.definition_text(),
        absent_configuration,
        old.admission_tree(),
        old.ritual_revision(),
    );
    let cas_root = TempDir::new().unwrap();
    let retained_definition = ContentStore::new(LocalObjectStore::create(cas_root.path()).unwrap());
    retained_definition
        .preserve(
            giwri_domain::DigestDomain::DefinitionText,
            LINEAR.as_bytes(),
        )
        .unwrap();
    recorded.content = Arc::new(retained_definition);

    let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
    assert!(error.to_string().contains("no preserved value is stored"));
}

#[test]
fn graph_instance_query_requires_an_instance_admission_capture_cause() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    crate::capture_command::run(false, root.path(), &mut Vec::new()).unwrap();

    let mut recorded = reopen(root.path());
    let standalone = recorded
        .captures
        .iter()
        .find(|capture| {
            matches!(
                capture.authority().invocation(),
                InvocationCause::Direct { .. }
            )
        })
        .unwrap()
        .clone();
    let old = recorded.graph_instances[0].clone();
    recorded.graph_instances[0] = GraphInstanceRecord::new(
        old.id(),
        old.definition_text(),
        old.normalized_ritual(),
        old.normalized_fault_overlay(),
        old.normalized_run_metadata(),
        old.elaborated_graph(),
        old.effective_configuration(),
        standalone.id(),
        standalone.tree(),
        old.source().clone(),
        old.started_at(),
        old.executor_profile(),
        old.giwri_version(),
        old.ritual_revision(),
    )
    .unwrap();

    let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("does not agree with its pinned tree and cause")
    );
}

#[test]
fn graph_instance_query_refuses_a_semantically_mismatched_history_association() {
    let (root, ritual) = project(LINEAR);
    let manifest = giwri_grammar::ProjectConfig::parse(
        &fs::read_to_string(root.path().join("giwri.toml")).unwrap(),
    )
    .unwrap();
    let mut lore = giwri_lore::LoreStore::initialize(root.path()).unwrap();
    let registration = lore
        .track(
            &crate::provenance::invocation_authority(manifest.project.id),
            &giwri_grammar::Name::new("ci").unwrap(),
            "r.toml",
            LINEAR,
        )
        .unwrap();
    let grimoire = registration.grimoire.as_record_id();
    let bloodline = registration
        .continuation
        .as_ref()
        .unwrap()
        .bloodline
        .as_record_id();
    drop(lore);
    fs::write(
            root.path().join("giwri.toml"),
            format!(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"{}\"\nname = \"p\"\n[capture]\ninclude = [\"r.toml\"]\n[ritual.ci]\npath = \"r.toml\"\ngrimoire = \"{grimoire}\"\ndefault_bloodline = \"{bloodline}\"\n",
                manifest.project.id
            ),
        )
        .unwrap();
    let anchor = held(root.path());
    let mut unexpected_question = |_: &crate::history_association::AssociationQuestion| {
        Err("a unique semantic match must not prompt".to_owned())
    };
    assert!(
        unexpected_question(&crate::history_association::AssociationQuestion::NoBinding).is_err()
    );
    assert!(
        crate::awaken_command::run_anchored_with_association(
            &anchor,
            &ritual,
            &[],
            true,
            &[],
            crate::history_association::AssociationRequest::Automatic,
            &mut unexpected_question,
            None,
            &mut Vec::new(),
        )
        .unwrap()
        .1
    );
    let mut recorded = Recorded::read("test", &anchor).unwrap();
    let old = recorded.graph_instances[0].clone();
    recorded.graph_instances[0] = GraphInstanceRecord::new(
        old.id(),
        old.definition_text(),
        ContentDigest::compute(
            giwri_domain::DigestDomain::NormalizedDefinition,
            b"mismatch",
        ),
        old.normalized_fault_overlay(),
        old.normalized_run_metadata(),
        old.elaborated_graph(),
        old.effective_configuration(),
        old.admission_capture(),
        old.admission_tree(),
        old.source().clone(),
        old.started_at(),
        old.executor_profile(),
        old.giwri_version(),
        old.ritual_revision(),
    )
    .unwrap();

    let error = explain_graph_instance(&recorded, &old.id().to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("semantic RitualRevision association does not match")
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this renderer contract pins both empty and skipped execution states, including their machine-readable and human-readable forms, in one end-to-end fixture"
)]
fn graph_instance_renderer_explains_empty_and_skipped_execution_states() {
    fn answer(activations: Vec<WhyGraphInstanceActivation>) -> WhyGraphInstance {
        WhyGraphInstance {
            graph_instance: "graph".to_owned(),
            continuation: "continuation".to_owned(),
            started_at_utc_ms: 1_724_700_000_000,
            clock_quality: "synchronized".to_owned(),
            executor_profile: "linux-namespaces".to_owned(),
            giwri_version: "0.1.0".to_owned(),
            project: "project".to_owned(),
            admission_capture: "capture".to_owned(),
            admission_tree: "tree".to_owned(),
            definition_text: WhyPinnedContent {
                identity: "definition".to_owned(),
                content: "source".to_owned(),
            },
            normalized_ritual: "ritual".to_owned(),
            normalized_fault_overlay: None,
            normalized_run_metadata: None,
            elaborated_graph: "graph".to_owned(),
            effective_configuration: WhyPinnedContent {
                identity: "configuration".to_owned(),
                content: "{}".to_owned(),
            },
            source: WhyGraphInstanceSource {
                kind: "external_local_path".to_owned(),
                path: "/outside/ritual.toml".to_owned(),
                captured_kind: None,
                captured_value: None,
                matches_loaded_text: None,
            },
            ritual_revision: None,
            continuations: Vec::new(),
            branches: Vec::new(),
            activations,
        }
    }

    let empty = render_graph_instance(&answer(Vec::new()));
    assert!(empty.contains("no Activation visits were recorded"));
    assert!(empty.contains("external_local_path path '/outside/ritual.toml'"));

    let skipped_entry = WhyGraphInstanceActivation {
        continuation: "continuation".to_owned(),
        activation: "entry-activation".to_owned(),
        summon: "unused".to_owned(),
        state: "no_attempt_authorized".to_owned(),
        provenance: WhyActivationProvenance {
            graph_instance: "graph".to_owned(),
            continuation: "continuation".to_owned(),
            summon: "unused".to_owned(),
            origin: "entry".to_owned(),
            selected: Some(false),
            selection: None,
            incoming_edges: Vec::new(),
        },
    };
    let skipped_join = WhyGraphInstanceActivation {
        continuation: "continuation".to_owned(),
        activation: "join-activation".to_owned(),
        summon: "report".to_owned(),
        state: "no_attempt_authorized".to_owned(),
        provenance: WhyActivationProvenance {
            graph_instance: "graph".to_owned(),
            continuation: "continuation".to_owned(),
            summon: "report".to_owned(),
            origin: "incoming_edges".to_owned(),
            selected: None,
            selection: None,
            incoming_edges: vec![WhyActivationEdge {
                producer: "unused".to_owned(),
                producer_kind: "summon".to_owned(),
                source_activation: None,
                activated: false,
            }],
        },
    };
    let rendered = render_graph_instance(&answer(vec![skipped_entry, skipped_join]));
    assert!(rendered.contains("entry root: not selected (unknown selection rule)"));
    assert!(rendered.contains("did not satisfy the AND-join"));

    let mut siblings = answer(Vec::new());
    siblings.continuations = vec![
        WhyGraphInstanceContinuation {
            continuation: "root".to_owned(),
            parent: None,
            frontier: None,
        },
        WhyGraphInstanceContinuation {
            continuation: "left".to_owned(),
            parent: Some("root".to_owned()),
            frontier: Some(vec!["activation:root".to_owned()]),
        },
        WhyGraphInstanceContinuation {
            continuation: "right".to_owned(),
            parent: Some("root".to_owned()),
            frontier: Some(vec!["activation:root".to_owned()]),
        },
    ];
    siblings.branches = vec![
        WhyGraphInstanceBranch {
            leaf: "left".to_owned(),
            lineage: vec!["root".to_owned(), "left".to_owned()],
            segments: vec![
                WhyContinuationSegment {
                    continuation: "root".to_owned(),
                    records: vec!["activation:root".to_owned()],
                    activations: vec!["activation:root".to_owned()],
                    wakings: Vec::new(),
                },
                WhyContinuationSegment {
                    continuation: "left".to_owned(),
                    records: vec!["waking:left".to_owned()],
                    activations: Vec::new(),
                    wakings: vec!["waking:left".to_owned()],
                },
            ],
            activations: Vec::new(),
        },
        WhyGraphInstanceBranch {
            leaf: "right".to_owned(),
            lineage: vec!["root".to_owned(), "right".to_owned()],
            segments: vec![
                WhyContinuationSegment {
                    continuation: "root".to_owned(),
                    records: vec!["activation:root".to_owned()],
                    activations: vec!["activation:root".to_owned()],
                    wakings: Vec::new(),
                },
                WhyContinuationSegment {
                    continuation: "right".to_owned(),
                    records: vec!["waking:right".to_owned()],
                    activations: Vec::new(),
                    wakings: vec!["waking:right".to_owned()],
                },
            ],
            activations: Vec::new(),
        },
    ];
    let rendered = render_graph_instance(&siblings);
    assert!(rendered.contains("left is a child of root"));
    assert!(rendered.contains("right is a child of root"));
    assert!(rendered.contains("branch leaf left through [root -> left]"));
    assert!(rendered.contains("branch leaf right through [root -> right]"));
    assert!(rendered.contains("Wakings: waking:left"));
    assert!(rendered.contains("Wakings: waking:right"));
    assert!(!rendered.contains("root -> left -> right"));
}

#[test]
fn graph_instance_question_locates_malformed_unknown_and_wrong_family_ids() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let recorded = reopen(root.path());

    let malformed = explain_graph_instance(&recorded, "not-a-record").unwrap_err();
    assert_eq!(malformed.location(), "why.graph-instance");
    assert_eq!(
        crate::error_code::code(&malformed),
        "malformed_graph_instance_id"
    );

    let unknown = RecordId::generate(RecordKind::GraphInstance).to_string();
    let unknown = explain_graph_instance(&recorded, &unknown).unwrap_err();
    assert_eq!(crate::error_code::code(&unknown), "unknown_graph_instance");

    let capture = recorded.captures[0].id().to_string();
    let wrong_family = explain_graph_instance(&recorded, &capture).unwrap_err();
    assert_eq!(
        crate::error_code::code(&wrong_family),
        "record_kind_mismatch"
    );
    assert!(wrong_family.to_string().contains("capture family"));
}
