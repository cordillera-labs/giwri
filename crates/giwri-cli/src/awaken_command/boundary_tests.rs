use super::tests::*;
use super::*;
use crate::content_substrate::open_content_substrate;

/// As the sibling module's helper: the fixture root, opened and held.
fn held(root: &Path) -> ProjectAnchor {
    ProjectAnchor::open(root).expect("a fixture project root opens")
}

#[test]
fn public_json_shape_authored_decoder_accepts_and_rejects_values() {
    let authored: toml::Value = toml::from_str("type = 'integer'\nmin = 0\nmax = 4\n").unwrap();
    let shape = giwri_grammar::JsonShape::from_authored(&authored, "shape").unwrap();
    let value = giwri_domain::CanonicalJson::parse(b"3").unwrap();
    assert!(shape.validate(&value).is_ok());

    let invalid: toml::Value = toml::from_str("type = 'integer'\nmin = 5\nmax = 4\n").unwrap();
    assert!(giwri_grammar::JsonShape::from_authored(&invalid, "shape").is_err());

    let authored_object: toml::Value =
        toml::from_str("type = 'object'\n[fields.title]\ntype = 'string'\nmax_bytes = 16\n")
            .unwrap();
    let object_shape = giwri_grammar::JsonShape::from_authored(&authored_object, "shape").unwrap();
    let canonical_shape = object_shape.to_canonical_json();
    assert_eq!(
        giwri_domain::CanonicalJson::parse(&canonical_shape.to_canonical_bytes()).unwrap(),
        canonical_shape
    );
    assert!(object_shape.refines(&object_shape));

    let invalid_object: toml::Value =
        toml::from_str("type = 'object'\n[fields.\"not a name\"]\ntype = 'any'\n").unwrap();
    assert!(giwri_grammar::JsonShape::from_authored(&invalid_object, "shape").is_err());
}

#[test]
fn terminal_vocabulary_public_surface_is_exercised_by_a_consumer() {
    use giwri_engine::{
        AttemptOutcome, ConflictBinding, DispositionDetail, PreLaunchFailure, TerminalEvidence,
    };

    let slot = giwri_grammar::Name::new("result").unwrap();
    let details = [
        DispositionDetail::slot_kind_mismatch(slot.clone()),
        DispositionDetail::slot_adapter_failed(slot.clone()),
        DispositionDetail::capture_unenforceable(),
        DispositionDetail::retry_limit_exhausted(),
        DispositionDetail::ambiguous_retry_unsafe(),
        DispositionDetail::stdio_capture_limit_exceeded(),
    ];
    for detail in details {
        assert!(!detail.to_string().is_empty());
        assert_eq!(detail.disposition(), detail.code().disposition());
        assert!(detail.to_canonical_value().members().is_some());
    }

    let binding = ConflictBinding::new("review.plan", "/in/plan");
    assert_eq!(binding.from(), "review.plan");
    assert_eq!(binding.target(), "/in/plan");
    let conflicted = DispositionDetail::input_conflicted(vec![binding]);
    assert_eq!(
        conflicted.evidence().shape(),
        giwri_engine::EvidenceShape::Bindings
    );
    assert!(conflicted.to_canonical_value().members().is_some());

    for evidence in [
        TerminalEvidence::Absent,
        TerminalEvidence::ExitCode(1),
        TerminalEvidence::Signal(9),
        TerminalEvidence::Slot(slot.clone()),
        TerminalEvidence::Bindings(Vec::new()),
    ] {
        let _ = evidence.shape();
    }

    let launched = AttemptOutcome::Ended(giwri_sandbox::TerminalOutcome::Exited { code: 0 });
    assert!(launched.ran());
    assert_eq!(launched.to_string(), "exited 0");
    assert_eq!(
        giwri_engine::TerminalClassification::resolved().to_string(),
        "resolved"
    );
    let never_launched = AttemptOutcome::NeverLaunched(PreLaunchFailure::CaptureUnenforceable {
        detail: "fixture".to_owned(),
    });
    assert!(never_launched.to_string().contains("never launched"));
    assert!(!never_launched.ran());

    let sandbox_error = giwri_sandbox::SandboxError::Refused("fixture refusal".to_owned());
    let sandbox_failure = PreLaunchFailure::Sandbox(sandbox_error.clone());
    let sandbox_accessor: fn(&PreLaunchFailure) -> Option<&giwri_sandbox::SandboxError> =
        PreLaunchFailure::sandbox;
    assert_eq!(
        std::hint::black_box(sandbox_accessor)(std::hint::black_box(&sandbox_failure)),
        Some(&sandbox_error)
    );
    assert!(sandbox_failure.to_string().contains("fixture refusal"));

    let secret_without_diagnostic = PreLaunchFailure::SecretUnresolved {
        reference: slot.clone(),
        reason: giwri_domain::SecretUnavailable::Unconfigured,
        diagnostic: None,
    };
    assert!(secret_without_diagnostic.sandbox().is_none());
    assert!(
        secret_without_diagnostic
            .to_string()
            .contains("could not be delivered")
    );
    let secret_with_diagnostic = PreLaunchFailure::SecretUnresolved {
        reference: slot,
        reason: giwri_domain::SecretUnavailable::Absent,
        diagnostic: Some("source is unset".to_owned()),
    };
    assert!(
        secret_with_diagnostic
            .to_string()
            .contains("(source is unset)")
    );
}

use giwri_domain::{InvocationCause, RecordKind};
use giwri_engine::{
    CaptureRecord, EdgeObligationRecord, EvaluatedRouteFact, LoopVisitRecord, PublishAttempt,
    RouteDecisionMatch, RouteDecisionRecord, RouteValueSelector, recorded_family,
};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_store::{
    DurabilityObservation, DurabilityPoint, DurableRecordRegistry, RecordRegistry,
    RecordTransaction, RecordingDurability, RegistryFailPoint,
};
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

/// A Capture Summon that observes a subtree and hands it to a command.
const CAPTURES: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"observe\"]\n\n",
    "[ritual.summon.observe]\n",
    "capture = { source = \"incoming/\" }\n",
    "slots.snapshot = { kind = \"tree\" }\n",
    "policy.resolved = [\"report\"]\n\n",
    "[ritual.summon.report]\n",
    "command = [\"sh\", \"-c\", \"cat in/note.txt > out/report.txt\"]\n",
    "input = [{ from = \"observe.snapshot\", target = \"/in/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
);

/// The same shape with a `file` slot, which an engine-side Capture of a
/// subtree cannot truthfully produce.
const CAPTURES_A_FILE: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"observe\"]\n\n",
    "[ritual.summon.observe]\n",
    "capture = { source = \"incoming/\" }\n",
    "slots.snapshot = { kind = \"file\" }\n",
);

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the crash-injection history and downstream value assertions prove Capture restoration is branch-faithful"
)]
fn resume_restores_the_recorded_capture_after_the_live_source_changes() {
    let mut interrupted = None;
    for nth in 1..40 {
        let project = project();
        incoming(&project, b"captured before resume\n");
        let path = write_ritual(project.path(), CAPTURES);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
        if captures.len() != 2 {
            continue;
        }
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(observe) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "observe")
        else {
            continue;
        };
        let Some(report) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "report")
        else {
            continue;
        };
        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report.activation_id())
        .collect();
        let report_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report.activation_id())
        .collect();
        if let ([inputs], []) = (report_inputs.as_slice(), report_wakings.as_slice()) {
            let boundary_capture = captures
                .iter()
                .find(|capture| {
                    matches!(
                        capture.authority().invocation(),
                        InvocationCause::Boundary { activation, .. }
                            if *activation == observe.activation_id()
                    )
                })
                .expect("the Capture Summon owns one boundary observation");
            assert_eq!(
                inputs.inputs()[0].value().content(),
                boundary_capture.tree(),
                "the consumer's input is the immutable boundary observation"
            );
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                giwri_engine::ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted run admitted its root continuation");
            interrupted = Some((
                project,
                giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                report.activation_id(),
                inputs.id(),
                boundary_capture.tree(),
            ));
            break;
        }
    }
    let (project, root, report_activation, input_set, captured_tree) = interrupted
        .expect("a failpoint lands after Capture and consumer input admission, before Waking");

    incoming(&project, b"changed after interruption\n");
    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("resume uses the previously admitted Capture tree");
    assert!(sound, "{resumed:?}");

    let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
    assert_eq!(
        captures.len(),
        2,
        "resume does not Capture live inputs again"
    );
    let report_inputs: Vec<_> = recorded(
        project.path(),
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    )
    .into_iter()
    .filter(|inputs| inputs.activation() == report_activation)
    .collect();
    assert_eq!(report_inputs.len(), 1, "the immutable input set is reused");
    assert_eq!(report_inputs[0].id(), input_set);
    assert_eq!(
        report_inputs[0].inputs()[0].value().content(),
        captured_tree
    );
    let report_waking = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.activation() == report_activation)
    .expect("the downstream consumer is eventually authorized");
    assert_eq!(report_waking.resolved_input_set(), input_set);

    let (content, _) = open_content_substrate(project.path(), &DurabilityObservation::unobserved())
        .expect("the resumed project substrate opens");
    let tree = content
        .load_tree(&captured_tree)
        .expect("the original boundary tree remains available");
    let note = tree
        .entries()
        .iter()
        .find(|entry| entry.name() == "note.txt")
        .expect("the captured tree contains the original note");
    assert_eq!(
        content
            .load(note.child())
            .expect("the captured note remains available"),
        b"captured before resume\n"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one multi-entry traversal fixture checks pinned selection, AND-join origin, and skip behavior together"
)]
fn resume_keeps_the_pinned_multi_entry_selection_and_skips_unactivated_join() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"multi\"\nentries = [\"alpha\", \"beta\", \"unused\"]\n\n",
        "[ritual.summon.alpha]\n",
        "command = [\"sh\", \"-c\", \"echo alpha > dist/value.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.value = { path = \"/dist/value.txt\", kind = \"file\" }\n\n",
        "[ritual.summon.beta]\n",
        "command = [\"sh\", \"-c\", \"echo beta > dist/value.txt && false\"]\n",
        "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
        "slots.value = { path = \"/dist/value.txt\", kind = \"file\" }\n\n",
        "[ritual.summon.unused]\ncommand = [\"true\"]\n\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"alpha.value\", target = \"/alpha\", access = \"read\" },\n",
        "  { from = \"beta.value\", target = \"/beta\", access = \"read\" },\n",
        "]\n",
    );
    let mut interrupted = None;
    for nth in 1..48 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &["alpha".to_owned(), "beta".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(beta) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "beta")
        else {
            continue;
        };
        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let Some(beta_waking) = wakings
            .iter()
            .find(|waking| waking.activation() == beta.activation_id())
        else {
            continue;
        };
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        let alpha_settled = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "alpha")
            .is_some_and(|alpha| {
                results
                    .iter()
                    .any(|result| result.activation() == alpha.activation_id())
            });
        if alpha_settled
            && results
                .iter()
                .all(|result| result.waking() != beta_waking.waking())
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                giwri_engine::ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted run admitted its root continuation");
            interrupted = Some((
                project,
                giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                beta.activation_id(),
                beta_waking.resolved_input_set(),
            ));
            break;
        }
    }
    let (project, root, beta_activation, beta_inputs) =
        interrupted.expect("a failpoint lands after beta's Waking and before its terminal result");

    let mut events = Vec::new();
    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        root,
        &[],
        Some(&mut events),
        &mut Vec::new(),
    )
    .expect("the pinned alpha/beta branch continues");
    assert!(!sound, "beta's retry still fails: {resumed:?}");
    assert_eq!(resumed.entries, ["alpha", "beta"]);
    for name in ["report", "unused"] {
        let visit = resumed
            .visits
            .iter()
            .find(|visit| visit.summon == name)
            .expect("the graph reports every visited or skipped Summon");
        assert_eq!(visit.disposition, "skipped", "{name}: {visit:?}");
        assert!(!visit.attempted, "{name} has no Activation work");
    }

    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    let alpha_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.summon().as_str() == "alpha")
        .collect();
    let beta_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.summon().as_str() == "beta")
        .collect();
    assert_eq!(
        alpha_wakings.len(),
        1,
        "settled alpha is replayed, not rerun"
    );
    assert_eq!(beta_wakings.len(), 2, "beta retries under the child");
    assert!(beta_wakings.iter().all(|waking| {
        waking.activation() == beta_activation && waking.resolved_input_set() == beta_inputs
    }));
    assert!(
        wakings
            .iter()
            .all(|waking| !matches!(waking.summon().as_str(), "report" | "unused")),
        "neither skipped work nor the unselected entry is executed"
    );

    let lines: Vec<serde_json::Value> = String::from_utf8(events)
        .expect("event output is UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each event is valid JSON"))
        .collect();
    for name in ["report", "unused"] {
        assert!(lines.iter().any(|event| {
            event["kind"] == "activation_skipped" && event["detail"]["summon"] == name
        }));
        assert!(!lines.iter().any(|event| {
            event["kind"] == "waking_terminal" && event["detail"]["summon"] == name
        }));
    }
    assert!(
        !lines.iter().any(|event| {
            event["kind"] == "waking_terminal" && event["detail"]["summon"] == "alpha"
        }),
        "replaying alpha's immutable terminal does not invent a new Waking event"
    );
}

#[test]
fn resume_refuses_a_publish_with_an_unrecorded_outcome_before_admitting_a_child() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let mut interrupted = None;
    for nth in 1..40 {
        let project = project();
        let path = write_ritual(project.path(), &publishes("released/"));
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            workspace.path(),
            &mut Vec::new(),
        );
        let Err(error) = result else {
            continue;
        };
        if crate::error_code::code(&error) != "boundary_terminal_unrecorded" {
            continue;
        }

        let root = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            giwri_engine::ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none())
        .expect("the interrupted instance admitted its root continuation");
        interrupted = Some((
            project,
            giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
                .expect("the root identity is typed"),
        ));
        break;
    }
    let (project, root) = interrupted
        .expect("a failpoint lands after Publish mutation but before its terminal record");
    assert!(
        project.path().join("released/out.txt").exists(),
        "the original Publish reached its destination"
    );

    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("an unresolved Publish is never replayed automatically");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains("unresolved Publish Activation"));
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            giwri_engine::ExecutionContinuationRecord::decode,
        )
        .len(),
        1,
        "refusal happens before a child continuation is admitted"
    );
    assert!(
        project.path().join("released/out.txt").exists(),
        "resume does not repeat or roll back the external mutation"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the interrupted-success fixture proves an external Publish is retained in its root lineage and never repeated when its successor resumes"
)]
fn resume_does_not_replay_a_successful_publish_before_its_successor() {
    let workspace = TempDir::new().expect("a temporary invocation workspace");
    let mut interrupted = None;

    // Select the durable crash window by its admitted facts: a successful
    // PublishAttempt and its terminal exist, but the resolved successor
    // has not yet received an Activation. The transaction ordinal depends
    // on earlier root/build admissions and is intentionally not guessed.
    for nth in 1..40 {
        let project = project();
        assert!(!project.path().join("released").exists());
        let path = write_ritual(project.path(), &publishes("released/"));
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let attempt = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            workspace.path(),
            &mut Vec::new(),
        );
        if attempt.is_ok() {
            continue;
        }

        let instances = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        );
        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        if instances.len() != 1
            || continuations.len() != 1
            || continuations[0].parent().is_some()
            || activations
                .iter()
                .any(|activation| activation.summon().as_str() == "announce")
        {
            continue;
        }
        let root = &continuations[0];
        let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
            .expect("the interrupted instance has a typed root continuation");
        let root_record = root.id();
        let instance_id = instances[0].id();
        let Some(build) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
        else {
            continue;
        };
        let Some(release) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "release")
        else {
            continue;
        };
        if root.graph_instance() != instance_id
            || build.continuation() != root_record
            || release.continuation() != root_record
        {
            continue;
        }

        let build_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == build.activation_id())
        .map(|waking| waking.waking())
        .collect();
        let build_results: Vec<_> = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        )
        .into_iter()
        .filter(|result| result.activation() == build.activation_id())
        .collect();
        if build_wakings.len() != 1
            || build_results.len() != 1
            || build_results[0].waking() != build_wakings[0]
            || build_results[0].disposition() != Disposition::Resolved
        {
            continue;
        }

        let attempts: Vec<_> = recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        )
        .into_iter()
        .filter(|attempt| {
            matches!(
                attempt.authority().invocation(),
                InvocationCause::Boundary { activation, .. }
                    if *activation == release.activation_id()
            )
        })
        .collect();
        if attempts.len() != 1 || attempts[0].outcome().keyword() != "created" {
            continue;
        }
        let authority_matches = matches!(
            attempts[0].authority().invocation(),
            InvocationCause::Boundary {
                continuation,
                activation,
            } if *continuation == root_id && *activation == release.activation_id()
        );
        if !authority_matches {
            continue;
        }

        let release_terminals: Vec<_> = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
        )
        .into_iter()
        .filter(|terminal| terminal.activation() == release.activation_id())
        .collect();
        if release_terminals.len() != 1
            || release_terminals[0].disposition() != Disposition::Resolved
            || release_terminals[0].continuation() != Some(root_id)
        {
            continue;
        }

        let release_wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        if release_wakings
            .iter()
            .any(|waking| waking.activation() == release.activation_id())
        {
            continue;
        }
        let destination = project.path().join("released/out.txt");
        if fs::read(&destination).ok().as_deref() != Some(b"hi\n") {
            continue;
        }

        let diagnose_activation = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "diagnose")
            .map(ActivationRecord::activation_id);
        if diagnose_activation.is_some_and(|diagnose| {
            recorded(
                project.path(),
                RecordKind::Waking,
                giwri_engine::Waking::decode,
            )
            .iter()
            .any(|waking| waking.activation() == diagnose)
        }) {
            continue;
        }

        interrupted = Some((
            project,
            root_id,
            root_record,
            instance_id,
            build.activation_id(),
            release.activation_id(),
            build_wakings,
            attempts[0].id(),
            release_terminals[0].id(),
        ));
        break;
    }

    let (
        project,
        root_id,
        root_record,
        instance_id,
        build_activation,
        release_activation,
        build_wakings_before,
        publish_attempt_id,
        release_terminal_id,
    ) = interrupted.expect(
        "a registry interruption leaves a successful Publish pair before announce admission",
    );
    let destination = project.path().join("released/out.txt");
    let bytes_before = fs::read(&destination).expect("the successful Publish is visible");
    assert_eq!(bytes_before, b"hi\n");

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root_id, &[], None, &mut Vec::new())
            .expect("resume follows the recorded Publish outcome without crossing again");
    assert!(sound, "the pending announce resolves: {resumed:?}");
    assert_eq!(disposition_of(&resumed, "build"), "resolved");
    assert_eq!(disposition_of(&resumed, "release"), "resolved");
    assert_eq!(disposition_of(&resumed, "announce"), "resolved");
    assert_eq!(disposition_of(&resumed, "diagnose"), "skipped");
    assert_eq!(
        resumed.resume.as_ref().map(|report| report.no_work),
        Some(false)
    );
    assert!(
        resumed
            .resume
            .as_ref()
            .and_then(|report| report.child.as_ref())
            .is_some()
    );

    assert_eq!(
        fs::read(&destination).expect("published bytes remain"),
        bytes_before
    );
    let attempts_after = recorded(
        project.path(),
        RecordKind::PublishAttempt,
        PublishAttempt::decode,
    );
    assert_eq!(
        attempts_after.len(),
        1,
        "the external Publish is not repeated"
    );
    assert_eq!(attempts_after[0].id(), publish_attempt_id);
    let release_terminals_after: Vec<_> = recorded(
        project.path(),
        RecordKind::TerminalDisposition,
        TerminalDisposition::decode,
    )
    .into_iter()
    .filter(|terminal| terminal.activation() == release_activation)
    .collect();
    assert_eq!(release_terminals_after.len(), 1);
    assert_eq!(release_terminals_after[0].id(), release_terminal_id);

    let activations_after = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    let builds_after: Vec<_> = activations_after
        .iter()
        .filter(|activation| activation.summon().as_str() == "build")
        .collect();
    assert_eq!(builds_after.len(), 1, "build is not re-admitted");
    assert_eq!(builds_after[0].activation_id(), build_activation);
    let announces: Vec<_> = activations_after
        .iter()
        .filter(|activation| activation.summon().as_str() == "announce")
        .collect();
    assert_eq!(announces.len(), 1);
    let diagnoses: std::collections::BTreeSet<_> = activations_after
        .iter()
        .filter(|activation| activation.summon().as_str() == "diagnose")
        .map(ActivationRecord::activation_id)
        .collect();
    let wakings_after = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    let build_wakings_after: Vec<_> = wakings_after
        .iter()
        .filter(|waking| {
            builds_after
                .iter()
                .any(|activation| activation.activation_id() == waking.activation())
        })
        .map(giwri_engine::Waking::waking)
        .collect();
    assert_eq!(build_wakings_after, build_wakings_before);
    assert!(wakings_after.iter().all(|waking| {
        !diagnoses.contains(&waking.activation()) && waking.activation() != release_activation
    }));
    let continuations_after = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let child = continuations_after
        .iter()
        .find(|continuation| continuation.parent() == Some(root_record))
        .expect("the resumed child descends from the selected root");
    assert_eq!(child.graph_instance(), instance_id);
    assert_eq!(announces[0].continuation(), child.id());
    let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid())
        .expect("the child has a typed continuation identity");
    let announce_wakings: Vec<_> = wakings_after
        .iter()
        .filter(|waking| waking.activation() == announces[0].activation_id())
        .collect();
    assert_eq!(announce_wakings.len(), 1);
    assert_eq!(announce_wakings[0].continuation(), child_id);

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the resumed branch substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        child_id,
        &giwri_store::Promised::nothing(),
    )
    .expect("the resumed child branch reconstructs");
    let root_segment = branch
        .segments()
        .iter()
        .find(|segment| segment.continuation() == root_id)
        .expect("the original root remains an ancestor segment");
    assert!(root_segment.record_ids().contains(&publish_attempt_id));
    assert!(root_segment.record_ids().contains(&release_terminal_id));
    let child_segment = branch
        .segments()
        .iter()
        .find(|segment| segment.continuation() == child_id)
        .expect("the admitted child is a reconstructed branch segment");
    assert!(
        child_segment
            .record_ids()
            .contains(&announce_wakings[0].id())
    );
}

/// A build whose artifacts are published to a project destination, with a
/// successor routed from each disposition the crossing can reach.
fn publishes(destination: &str) -> String {
    format!(
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
            "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
            "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n",
            "policy.resolved = [\"release\"]\n\n",
            "[ritual.summon.release]\n",
            "publish = {{ from = \"build.artifacts\", destination = \"{destination}\" }}\n",
            "policy.resolved = [\"announce\"]\n",
            "policy.execution_failed = [\"diagnose\"]\n",
            "policy.publish_ambiguous = [\"diagnose\"]\n\n",
            "[ritual.summon.announce]\ncommand = [\"true\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        ),
        destination = destination
    )
}

fn awaken(project: &Project, text: &str) -> (AwakenPayload, bool) {
    let path = write_ritual(project.path(), text);
    run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
        .expect("the engine infrastructure answers")
}

fn awaken_with_arguments(
    project: &Project,
    text: &str,
    arguments: &[String],
) -> Result<(AwakenPayload, bool), GiwriError> {
    let path = write_ritual(project.path(), text);
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let workspace_root = default_workspace_root();
    let mut choose = super::unlinked_association_answer;
    run_observed_with_local_config(
        &held(project.path()),
        &path,
        &[],
        arguments,
        true,
        &[],
        None,
        DurabilityObservation::unobserved(),
        &workspace_root,
        &mut Vec::new(),
        &search,
        crate::history_association::AssociationRequest::Unlinked,
        &mut choose,
        2,
    )
}

#[test]
fn an_invocation_enum_routes_to_one_declared_branch_from_its_recorded_value() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"invocation-route\"\nentries = [\"choose\"]\n\n",
        "[ritual.argument.channel]\nkind = \"json\"\n",
        "shape = { type = \"enum\", values = [\"left\", \"right\"] }\ndefault = \"left\"\n\n",
        "[ritual.summon.choose]\ncommand = [\"sh\", \"-c\", \"printf '\\\"choice\\\"' > out/choice.json\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.choice = { path = \"/out/choice.json\", kind = \"json\", shape = { type = \"enum\", values = [\"choice\"] } }\n",
        "route = [",
        " { when = { disposition = \"resolved\", source = \"invocation.channel\", eq = \"left\" }, to = [\"left\"] },",
        " { when = { disposition = \"resolved\", source = \"invocation.channel\", eq = \"right\" }, to = [\"right\"] },",
        "]\n\n",
        "[ritual.summon.left]\ncommand = [\"true\"]\n",
        "input = [{ from = \"choose.choice\", target = \"/in/choice.json\", access = \"read\" }]\n\n",
        "[ritual.summon.right]\ncommand = [\"true\"]\n",
        "input = [{ from = \"choose.choice\", target = \"/in/choice.json\", access = \"read\" }]\n",
    );
    let project = project();
    let (payload, sound) =
        awaken_with_arguments(&project, RITUAL, &["channel=\"right\"".to_owned()])
            .expect("the invocation value routes successfully");

    assert!(sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "left"), "skipped");
    assert_eq!(disposition_of(&payload, "right"), "resolved");
    let decisions: Vec<_> = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    )
    .into_iter()
    .filter(|decision| decision.route_site().as_str() == "choose")
    .collect();
    let [decision] = decisions.as_slice() else {
        panic!("one source Activation has one durable route decision: {decisions:?}");
    };
    assert!(matches!(
        decision.matching(),
        RouteDecisionMatch::Rules(matching) if matching.len() == 1
    ));
    assert_eq!(
        decision.requested_targets(),
        &[giwri_grammar::Name::new("right").unwrap()]
    );
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        EvaluatedRouteFact::Value(RouteValueSelector::Invocation { argument, .. })
            if argument.as_str() == "channel"
    )));
}

#[test]
fn stopping_on_the_first_or_last_admitted_visit_is_success_not_exhaustion() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"bounded-stop\"\nentries = [\"iterate\"]\n\n",
        "[ritual.argument.rounds]\nkind = \"json\"\n",
        "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 1\n\n",
        "[ritual.summon.iterate]\ncommand = [\"true\"]\nafter = [\"fold\"]\n",
        "max_visits = { from = \"invocation.rounds\" }\n",
        "policy.resolved = [\"fold\"]\n\n",
        "[ritual.summon.fold]\n",
        "command = [\"sh\", \"-c\", \"if [ \\\"$ROUND\\\" -lt \\\"$MAX\\\" ]; then printf true > out/repeat.json; else printf false > out/repeat.json; fi\"]\n",
        "input = [{ from = \"visit.number\", env = \"ROUND\" }, { from = \"visit.max_visits\", env = \"MAX\" }]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.repeat = { path = \"/out/repeat.json\", kind = \"json\", shape = { type = \"boolean\" } }\n",
        "route = [",
        " { when = { output = \"repeat\", eq = true }, to = [\"iterate\"] },",
        " { when = { output = \"repeat\", eq = false }, to = [\"finish\"] },",
        "]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"fold\"]\nroute = [{ when = \"otherwise\", to = [] }]\n",
    );

    for (rounds, expected_visits) in [(1, 1), (2, 2)] {
        let project = project();
        let (payload, sound) =
            awaken_with_arguments(&project, RITUAL, &[format!("rounds={rounds}")])
                .expect("the bounded invocation executes");
        assert!(
            sound,
            "stopping within the budget succeeds: {payload:?}; occurrences: {:?}",
            recorded(
                project.path(),
                RecordKind::TerminalOccurrence,
                TerminalOccurrenceRecord::decode,
            )
        );
        let outcome = payload
            .outcome
            .as_ref()
            .expect("terminal accounting exists");
        assert_eq!(outcome.successes, 1);
        assert_eq!(outcome.failures, 0);
        assert_eq!(outcome.exhausted, 0);
        assert_eq!(outcome.success_fraction.as_deref(), Some("1/1"));
        assert_eq!(
            recorded(
                project.path(),
                RecordKind::LoopVisit,
                giwri_engine::LoopVisitRecord::decode,
            )
            .len(),
            expected_visits
        );
        assert!(
            recorded(
                project.path(),
                RecordKind::TerminalOccurrence,
                TerminalOccurrenceRecord::decode,
            )
            .iter()
            .all(|occurrence| occurrence.category() != TerminalOccurrenceCategory::Exhausted)
        );
    }
}

#[test]
fn an_otherwise_route_is_admitted_atomically_and_claimed_by_its_successor() {
    const ROUTED: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"routed\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [\"finish\"] }]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, ROUTED);
    assert!(sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "finish"), "resolved");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "build")
        .expect("the authored route source records one RouteDecision");
    assert_eq!(decision.route_site().as_str(), "build");
    assert_eq!(decision.admitted_targets(), &[Name::new("finish").unwrap()]);

    let obligations = recorded(
        project.path(),
        RecordKind::EdgeObligation,
        EdgeObligationRecord::decode,
    );
    let [obligation] = obligations.as_slice() else {
        panic!("the RouteDecision and its successor obligation are admitted together")
    };
    assert_eq!(
        obligation.origin(),
        giwri_engine::EdgeObligationOrigin::RouteDecision {
            decision: decision.id(),
        }
    );
    let finish = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "finish")
    .expect("the routed target is visited");
    assert_eq!(finish.obligations(), &[obligation.id()]);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this end-to-end contract test verifies the durable records and outcome projection together"
)]
fn bounded_cycle_admits_visits_and_records_exhaustion_without_a_back_edge_obligation() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"bounded\"\nentries = [\"iterate\"]\n\n",
        "[ritual.argument.rounds]\nkind = \"json\"\n",
        "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n\n",
        "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
        "max_visits = { from = \"invocation.rounds\" }\n",
        "policy.resolved = [\"finish\", \"iterate\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, RITUAL);
    assert!(
        !sound,
        "visit-budget exhaustion is a terminal failure: {payload:?}"
    );
    assert_eq!(payload.outcome.as_ref().unwrap().successes, 2);
    assert_eq!(payload.outcome.as_ref().unwrap().failures, 1);
    assert_eq!(payload.outcome.as_ref().unwrap().cycles.len(), 1);
    assert_eq!(payload.outcome.as_ref().unwrap().cycles[0].current_visit, 2);
    assert_eq!(payload.outcome.as_ref().unwrap().cycles[0].budget, 2);
    assert_eq!(
        payload
            .outcome
            .as_ref()
            .unwrap()
            .success_fraction
            .as_deref(),
        Some("2/3")
    );
    assert!(render_summary(&payload).contains("iterate visit 2/2"));

    let visits = recorded(
        project.path(),
        RecordKind::LoopVisit,
        LoopVisitRecord::decode,
    );
    assert_eq!(visits.len(), 2);
    assert!(visits.iter().all(|visit| visit.observed_at().utc_ms() > 0));

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(
        activations
            .iter()
            .filter(|activation| activation.summon().as_str() == "iterate")
            .count(),
        2,
        "the cycle entry executes exactly at its admitted visit budget"
    );
    assert_eq!(
        activations
            .iter()
            .filter(|activation| activation.summon().as_str() == "finish")
            .count(),
        2,
        "independent exit work is admitted once from each visit"
    );
    let decisions: Vec<_> = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    )
    .into_iter()
    .filter(|decision| decision.route_site().as_str() == "iterate")
    .collect();
    assert_eq!(decisions.len(), 2);
    assert!(matches!(
        decisions[0].matching(),
        RouteDecisionMatch::PolicyDisposition {
            disposition: Disposition::Resolved,
            targets,
        } if targets.iter().any(|target| target.as_str() == "iterate")
    ));
    let decision_key = decisions[0].causal_key();
    assert_eq!(decision_key.continuation(), decisions[0].continuation());
    assert_eq!(
        decision_key.source_activation(),
        decisions[0].source_activation()
    );
    assert_eq!(decision_key.route_site(), decisions[0].route_site());
    assert_eq!(decision_key.visit(), decisions[0].visit());
    assert_eq!(
        decisions[0].content_references().next(),
        None,
        "route facts are typed references, not copied CAS roots"
    );
    assert!(decisions[0].observed_at().utc_ms() > 0);
    let terminal = recorded(
        project.path(),
        RecordKind::TerminalOccurrence,
        TerminalOccurrenceRecord::decode,
    );
    let exhausted: Vec<_> = terminal
        .iter()
        .filter(|occurrence| occurrence.category() == TerminalOccurrenceCategory::Exhausted)
        .collect();
    assert_eq!(exhausted.len(), 1);
    assert!(matches!(
        exhausted[0].path(),
        TerminalOccurrencePath::RequestedEdge { decision, target }
            if *decision == decisions[1].id() && target.as_str() == "iterate"
    ));
    let obligations = recorded(
        project.path(),
        RecordKind::EdgeObligation,
        EdgeObligationRecord::decode,
    );
    assert_eq!(
        obligations
            .iter()
            .filter(|obligation| obligation.target().as_str() == "iterate")
            .count(),
        1,
        "only the first visit's back edge is admitted"
    );
    assert!(
        decisions[1]
            .requested_targets()
            .iter()
            .any(|target| target.as_str() == "iterate")
    );
    assert!(
        !decisions[1]
            .admitted_targets()
            .iter()
            .any(|target| target.as_str() == "iterate")
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this end-to-end assertion follows fork, branch, join, route reset, and recovery as one provenance scenario"
)]
fn fork_cohort_survives_single_edge_branches_into_the_derived_join() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"cohort\"\nentries = [\"fork\"]\n\n",
        "[ritual.summon.fork]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
        "[ritual.summon.left]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
        "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
        "[ritual.summon.join]\ncommand = [\"true\"]\nafter = [\"left\", \"right\"]\n",
        "route = [{ when = \"otherwise\", to = [\"finish\"] }]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"join\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, RITUAL);
    assert!(sound, "{payload:?}");
    assert_eq!(payload.outcome.as_ref().unwrap().successes, 1);
    assert_eq!(payload.outcome.as_ref().unwrap().failures, 0);
    assert_eq!(
        payload
            .outcome
            .as_ref()
            .unwrap()
            .success_fraction
            .as_deref(),
        Some("1/1")
    );

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let fork = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "fork")
        .expect("the fork has a durable route decision");
    let left = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "left")
        .expect("the left branch has a durable route decision");
    let right = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "right")
        .expect("the right branch has a durable route decision");
    assert_eq!(left.cohort(), Some(fork.id()));
    assert_eq!(right.cohort(), Some(fork.id()));
    let finish = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "join")
        .expect("the joined activation has a durable route decision");
    assert_eq!(
        finish.cohort(),
        None,
        "the completed join closes its fork cohort"
    );

    let obligations = recorded(
        project.path(),
        RecordKind::EdgeObligation,
        EdgeObligationRecord::decode,
    );
    let join_edges: Vec<_> = obligations
        .iter()
        .filter(|obligation| obligation.target().as_str() == "join")
        .collect();
    assert_eq!(join_edges.len(), 2);
    assert!(
        join_edges
            .iter()
            .all(|obligation| obligation.cohort() == Some(fork.id()))
    );
    let join_activation = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "join")
    .expect("the AND-join activates after both branches settle");
    assert_eq!(join_activation.obligations().len(), 2);
    let join_decisions = recorded(
        project.path(),
        RecordKind::JoinDecision,
        giwri_engine::JoinDecisionRecord::decode,
    );
    assert_eq!(join_decisions.len(), 1);
    assert_eq!(
        join_decisions[0].cohort(),
        fork.id(),
        "the join is paired to the route decision that opened its cohort"
    );
    assert!(matches!(
        join_decisions[0].outcome(),
        giwri_engine::JoinDecisionOutcome::Eligible { activation }
            if *activation == join_activation.activation_id()
    ));
    assert_eq!(join_decisions[0].required_branches().len(), 2);
    assert!(join_decisions[0].required_branches().iter().all(|branch| {
        matches!(
            branch.evidence(),
            giwri_engine::JoinBranchEvidence::Satisfied { .. }
        ) && branch.join_obligation().is_some()
    }));
    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the execution has a root continuation");
    let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root has a typed continuation identity");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the branch substrate opens for recovery");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let recovered = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        root_id,
        &giwri_store::Promised::nothing(),
    )
    .expect("the join decision and its Activation reconstruct together");
    assert_eq!(recovered.join_decisions().len(), 1);
}

#[test]
fn failed_fork_branch_records_a_skipped_join_and_closes_the_live_sibling() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"cohort\"\nentries = [\"fork\"]\n\n",
        "[ritual.summon.fork]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
        "[ritual.summon.left]\ncommand = [\"false\"]\nafter = [\"fork\"]\n\n",
        "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
        "[ritual.summon.join]\ncommand = [\"true\"]\nafter = [\"left\", \"right\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, RITUAL);
    assert!(
        !sound,
        "the failed branch makes the ritual unsuccessful: {payload:?}"
    );

    let decisions = recorded(
        project.path(),
        RecordKind::JoinDecision,
        giwri_engine::JoinDecisionRecord::decode,
    );
    assert_eq!(decisions.len(), 1);
    let decision = &decisions[0];
    let giwri_engine::JoinDecisionOutcome::Skipped { blocked_paths } = decision.outcome() else {
        panic!("the join must durably record its skipped disposition");
    };
    assert_eq!(blocked_paths.len(), 1);
    assert_eq!(decision.required_branches().len(), 2);
    assert_eq!(
        decision
            .required_branches()
            .iter()
            .filter(|branch| matches!(
                branch.evidence(),
                giwri_engine::JoinBranchEvidence::Closed { .. }
            ))
            .count(),
        1
    );

    let occurrences = recorded(
        project.path(),
        RecordKind::TerminalOccurrence,
        TerminalOccurrenceRecord::decode,
    );
    let blocked: Vec<_> = occurrences
        .iter()
        .filter(|occurrence| occurrence.category() == TerminalOccurrenceCategory::Blocked)
        .collect();
    assert_eq!(blocked.len(), 1);
    assert!(matches!(
        blocked[0].cause(),
        TerminalOccurrenceCause::BlockedJoin { decision: id, .. } if id == decision.id()
    ));

    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the skipped join belongs to the root continuation");
    let root = giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root continuation has a typed identity");
    run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect("recovery validates the skipped join and its exact blocked occurrence");
}

const JOIN_REPLAY_RITUAL: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"join-replay\"\nentries = [\"fork\"]\n\n",
    "[ritual.summon.fork]\ncommand = [\"true\"]\n",
    "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
    "[ritual.summon.left]\ncommand = [\"true\"]\nafter = [\"fork\"]\n",
    "policy.resolved = [\"join\"]\n\n",
    "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n",
    "policy.resolved = [\"join\"]\n\n",
    "[ritual.summon.join]\ncommand = [\"true\"]\nafter = [\"left\", \"right\"]\n",
);

fn run_join_fixture_with_interruption(
    project: &Project,
    point: RegistryFailPoint,
    nth: u32,
) -> Result<(AwakenPayload, bool), GiwriError> {
    let path = write_ritual(project.path(), JOIN_REPLAY_RITUAL);
    let observer = Arc::new(StopAtNthTransaction::new(point, nth));
    run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
}

fn resume_join_fixture_and_assert_single_admission(project: &Project) {
    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the interrupted run admitted its root continuation");
    let continuation = giwri_domain::ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root has a typed continuation identity");
    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        continuation,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("resume reconstructs and finishes the admitted join");
    assert!(sound, "{resumed:?}");

    let joins = recorded(
        project.path(),
        RecordKind::JoinDecision,
        giwri_engine::JoinDecisionRecord::decode,
    );
    let [join] = joins.as_slice() else {
        panic!("one join decision is admitted and replayed, not duplicated: {joins:?}");
    };
    assert!(matches!(
        join.outcome(),
        giwri_engine::JoinDecisionOutcome::Eligible { .. }
    ));
    let join_activations: Vec<_> = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .filter(|activation| activation.summon().as_str() == "join")
    .collect();
    assert_eq!(join_activations.len(), 1, "join admission is idempotent");
    let waking_count = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .iter()
    .filter(|waking| waking.activation() == join_activations[0].activation_id())
    .count();
    assert_eq!(waking_count, 1, "the joined work runs once after replay");
}

#[test]
fn interruption_before_join_finalization_replays_the_join_once() {
    let mut interrupted = None;
    for nth in 1..100 {
        let project = project();
        if run_join_fixture_with_interruption(
            &project,
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        )
        .is_ok()
        {
            continue;
        }

        let joins = recorded(
            project.path(),
            RecordKind::JoinDecision,
            giwri_engine::JoinDecisionRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        if !joins.is_empty() || activations.iter().any(|a| a.summon().as_str() == "join") {
            continue;
        }
        let branch_decisions = recorded(
            project.path(),
            RecordKind::RouteDecision,
            RouteDecisionRecord::decode,
        );
        if !["left", "right"].into_iter().all(|branch| {
            branch_decisions
                .iter()
                .any(|decision| decision.route_site().as_str() == branch)
        }) {
            continue;
        }
        let join_obligations = recorded(
            project.path(),
            RecordKind::EdgeObligation,
            EdgeObligationRecord::decode,
        )
        .into_iter()
        .filter(|obligation| obligation.target().as_str() == "join")
        .count();
        if join_obligations == 2 {
            interrupted = Some(project);
            break;
        }
    }
    let project = interrupted.expect("the failpoint reaches the atomic join admission");
    resume_join_fixture_and_assert_single_admission(&project);
}

#[test]
fn interruption_after_join_finalization_reuses_its_admission_once() {
    let mut interrupted = None;
    for nth in 1..100 {
        let project = project();
        if run_join_fixture_with_interruption(
            &project,
            RegistryFailPoint::AfterFinalizationBarrier,
            nth,
        )
        .is_ok()
        {
            continue;
        }

        let joins = recorded(
            project.path(),
            RecordKind::JoinDecision,
            giwri_engine::JoinDecisionRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(join_activation) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "join")
        else {
            continue;
        };
        let wake_started = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .iter()
        .any(|waking| waking.activation() == join_activation.activation_id());
        if joins.len() == 1 && !wake_started {
            interrupted = Some(project);
            break;
        }
    }
    let project = interrupted.expect("the failpoint reaches the finalized join transaction");
    resume_join_fixture_and_assert_single_admission(&project);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the interrupted provenance, resumed outcome, and exact visit budget are one end-to-end assertion"
)]
fn resume_preserves_bounded_cycle_visit_lineage_and_budget() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"resume-bounded\"\nentries = [\"iterate\"]\n\n",
        "[ritual.argument.rounds]\nkind = \"json\"\n",
        "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n\n",
        "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
        "max_visits = { from = \"invocation.rounds\" }\n",
        "policy.resolved = [\"finish\", \"iterate\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..150 {
        let project = project();
        let path = write_ritual(project.path(), RITUAL);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeTransaction,
            nth,
        ));
        let search = crate::local_config::LocalConfigSearch::of_this_process();
        let mut choose = unlinked_association_answer;
        let result = run_observed_with_local_config(
            &held(project.path()),
            &path,
            &[],
            &["rounds=2".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
            &search,
            crate::history_association::AssociationRequest::Unlinked,
            &mut choose,
            2,
        );
        if result.is_ok() {
            continue;
        }
        let visits = recorded(
            project.path(),
            RecordKind::LoopVisit,
            giwri_engine::LoopVisitRecord::decode,
        );
        let decisions = recorded(
            project.path(),
            RecordKind::RouteDecision,
            RouteDecisionRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        if visits.len() == 2
            && decisions.iter().any(|decision| {
                decision.route_site().as_str() == "iterate"
                    && decision
                        .admitted_targets()
                        .iter()
                        .any(|target| target.as_str() == "iterate")
            })
            && !activations
                .iter()
                .any(|activation| activation.summon().as_str() == "finish")
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("interrupted run admitted its root continuation");
            interrupted = Some((project, root));
            break;
        }
    }

    let (project, root) = interrupted.expect("find interruption after recurrent admission");
    let invocation_records = recorded(
        project.path(),
        RecordKind::InvocationValues,
        giwri_engine::InvocationValuesRecord::decode,
    );
    assert_eq!(
        invocation_records.len(),
        1,
        "root admission includes InvocationValues"
    );
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");
    let (resumed, sound) = super::run_resume_anchored_with_policy(
        &held(project.path()),
        continuation,
        &[],
        AwakeningExecutionPolicy::new(3).unwrap(),
        None,
        &mut Vec::new(),
    )
    .expect("resume continues the bounded cycle");
    assert!(
        !sound,
        "visit-budget exhaustion remains a terminal failure: {resumed:?}"
    );
    assert_eq!(disposition_of(&resumed, "iterate"), "resolved");

    let visits = recorded(
        project.path(),
        RecordKind::LoopVisit,
        giwri_engine::LoopVisitRecord::decode,
    );
    assert_eq!(
        visits.len(),
        2,
        "resume does not reset or duplicate the budget"
    );
    let continuations = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    assert_eq!(continuations.len(), 2);
    assert_eq!(
        continuations
            .iter()
            .find(|continuation| continuation.parent().is_none())
            .and_then(ExecutionContinuationRecord::max_in_flight),
        Some(2),
        "the original root keeps the worker cap that governed it"
    );
    assert_eq!(
        continuations
            .iter()
            .find(|continuation| continuation.parent().is_some())
            .and_then(ExecutionContinuationRecord::max_in_flight),
        Some(3),
        "a resumed child records its separately selected worker cap"
    );
    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(
        activations
            .iter()
            .filter(|activation| activation.summon().as_str() == "iterate")
            .count(),
        2,
        "the recurrent Summon executes once per original visit"
    );
}

#[test]
fn empty_route_is_durably_projected_as_a_successful_terminal_leaf() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"closed-route\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [] }]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, RITUAL);
    assert!(sound, "{payload:?}");
    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let [decision] = decisions.as_slice() else {
        panic!("the route closes under one durable decision")
    };
    assert!(decision.requested_targets().is_empty());
    let occurrences = recorded(
        project.path(),
        RecordKind::TerminalOccurrence,
        TerminalOccurrenceRecord::decode,
    );
    let [occurrence] = occurrences.as_slice() else {
        panic!("the empty route records one terminal path")
    };
    assert_eq!(occurrence.category(), TerminalOccurrenceCategory::Success);
    assert_eq!(
        occurrence.cause(),
        TerminalOccurrenceCause::ClosedRoute {
            decision: decision.id(),
        }
    );
}

#[test]
fn a_capture_route_uses_its_capture_record_as_the_resolved_fate() {
    const ROUTED_CAPTURE: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"capture-route\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"tree\" }\n",
        "route = [{ when = \"otherwise\", to = [\"finish\"] }]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"observe\"]\n",
    );
    let project = project();
    incoming(&project, b"captured for routing\n");
    let (payload, sound) = awaken(&project, ROUTED_CAPTURE);
    assert!(sound, "{payload:?}");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "observe")
        .expect("the boundary Capture route records one decision");
    let capture = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .find(|capture| {
            matches!(
                capture.authority().invocation(),
                InvocationCause::Boundary { activation, .. }
                    if *activation == decision.source_activation()
            )
        })
        .expect("the route source's CaptureRecord is retained");
    assert_eq!(decision.terminal_fate(), capture.id());
    assert_eq!(decision.admitted_targets(), &[Name::new("finish").unwrap()]);
}

#[test]
fn an_output_predicate_routes_from_the_exact_successful_resolution() {
    const ROUTED: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"output-route\"\nentries = [\"decide\"]\n\n",
        "[ritual.summon.decide]\n",
        "command = [\"sh\", \"-c\", \"printf '{\\\"choice\\\":\\\"go\\\"}' > out/result.json\"]\n",
        "binding = [{ kind = \"create\", path = \"/out\" }]\n",
        "slots.result = { path = \"/out/result.json\", kind = \"json\", shape = { type = \"object\", fields = { choice = { type = \"enum\", values = [\"go\", \"stop\"] } } } }\n",
        "route = [\n",
        "  { when = { output = \"result.choice\", eq = \"go\" }, to = [\"go\"] },\n",
        "  { when = { output = \"result.choice\", eq = \"go\" }, to = [\"audit\"] },\n",
        "  { when = { disposition = \"resolved\", source = \"decide.result.choice\", eq = \"go\" }, to = [\"verify\"] },\n",
        "  { when = \"otherwise\", to = [\"stop\"] },\n",
        "]\n\n",
        "[ritual.summon.go]\ncommand = [\"true\"]\n",
        "input = [{ from = \"decide.result\", target = \"/in/result.json\", access = \"read\" }]\n\n",
        "[ritual.summon.stop]\ncommand = [\"true\"]\nafter = [\"decide\"]\n",
        "\n[ritual.summon.audit]\ncommand = [\"true\"]\n",
        "input = [{ from = \"decide.result\", target = \"/in/result.json\", access = \"read\" }]\n",
        "\n[ritual.summon.verify]\ncommand = [\"true\"]\n",
        "input = [{ from = \"decide.result\", target = \"/in/result.json\", access = \"read\" }]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, ROUTED);
    assert!(sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "go"), "resolved");
    assert_eq!(disposition_of(&payload, "audit"), "resolved");
    assert_eq!(disposition_of(&payload, "verify"), "resolved");
    assert_eq!(disposition_of(&payload, "stop"), "skipped");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "decide")
        .expect("the output predicate records a decision");
    assert_eq!(
        decision.admitted_targets(),
        &[
            Name::new("audit").unwrap(),
            Name::new("go").unwrap(),
            Name::new("verify").unwrap(),
        ]
    );
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        giwri_engine::EvaluatedRouteFact::Value(
            giwri_engine::RouteValueSelector::Resolution { slot, .. }
        ) if slot.as_str() == "result"
    )));
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        giwri_engine::EvaluatedRouteFact::Value(
            giwri_engine::RouteValueSelector::Resolution { slot, fields, .. }
        ) if slot.as_str() == "result" && fields == &[Name::new("choice").unwrap()]
    )));
    let obligations = recorded(
        project.path(),
        RecordKind::EdgeObligation,
        EdgeObligationRecord::decode,
    );
    assert_eq!(obligations.len(), 3);
    assert!(
        obligations
            .iter()
            .all(|obligation| obligation.cohort() == Some(decision.id()))
    );
}

#[test]
fn successful_route_output_refuses_missing_or_malformed_json_slot_content() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let graph = crate::document_loading::load_text(
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"json-output\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
            "slots.result = { path = \"/out/result.json\", kind = \"json\" }\n",
        )
        .to_owned(),
    )
    .expect("the JSON-output Ritual is valid");
    let build = Name::new("build").unwrap();
    let result = Name::new("result").unwrap();
    let resolution = |value| {
        ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            giwri_domain::ActivationId::generate(),
            giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
            vec![giwri_engine::SlotCandidate::new(
                result.clone(),
                SlotKind::Json,
                value,
            )],
        )
    };

    let missing = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::JsonValue,
        b"missing JSON content",
    );
    let error = super::successful_route_output_for_resolution(
        &content,
        &graph.graph,
        &build,
        &resolution(missing),
    )
    .expect_err("a missing successful output cannot be read for routing");
    assert!(error.to_string().contains("no preserved value"), "{error}");

    let malformed = content
        .preserve(giwri_domain::DigestDomain::JsonValue, b"not JSON")
        .expect("malformed bytes still have a valid content identity");
    let error = super::successful_route_output_for_resolution(
        &content,
        &graph.graph,
        &build,
        &resolution(malformed.digest()),
    )
    .expect_err("a typed JSON output must contain canonical JSON");
    assert!(
        error.to_string().contains("not one JSON document"),
        "{error}"
    );
}

#[test]
fn an_attempt_predicate_routes_using_the_governing_waking_result() {
    const ROUTED: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"attempt-route\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "route = [{ when = { disposition = \"execution_failed\", attempt = { kind = \"exited\", exit_code = 1 } }, to = [\"diagnose\"] }]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, ROUTED);
    assert!(
        sound,
        "the selected diagnostic branch resolves the terminal path"
    );
    assert_eq!(disposition_of(&payload, "build"), "execution_failed");
    assert_eq!(disposition_of(&payload, "diagnose"), "resolved");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "build")
        .expect("the attempt predicate records a decision");
    assert!(decision.waking_result().is_some());
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        giwri_engine::EvaluatedRouteFact::Attempt { waking_result }
            if Some(*waking_result) == decision.waking_result()
    )));
}

#[test]
fn a_detail_predicate_records_its_typed_evidence_selector() {
    const ROUTED: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"detail-route\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"false\"]\n",
        "route = [\n",
        "  { when = { disposition = \"execution_failed\", detail = { code = \"nonzero_exit\", exit_code = 1 } }, to = [\"diagnose\"] },\n",
        "  { when = { disposition = \"execution_failed\", detail = { code = \"nonzero_exit\" } }, to = [\"notify\"] },\n",
        "]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
        "\n[ritual.summon.notify]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
    );
    let project = project();
    let (payload, sound) = awaken(&project, ROUTED);
    assert!(sound, "the diagnostic route resolves: {payload:?}");
    assert_eq!(disposition_of(&payload, "build"), "execution_failed");
    assert_eq!(disposition_of(&payload, "diagnose"), "resolved");
    assert_eq!(disposition_of(&payload, "notify"), "resolved");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "build")
        .expect("the detail predicate records a decision");
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        giwri_engine::EvaluatedRouteFact::TerminalDetail {
            member: Some(giwri_engine::RouteDetailEvidenceMember::ExitCode),
            ..
        }
    )));
    assert!(decision.evaluated_facts().iter().any(|fact| matches!(
        fact,
        giwri_engine::EvaluatedRouteFact::TerminalDetail { member: None, .. }
    )));
    assert!(decision.waking_result().is_some());
}

#[test]
fn resume_of_a_settled_leaf_reports_no_work_without_admitting_a_child() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let anchor = held(project.path());
    let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
        .expect("the original GraphInstance completes");
    assert!(sound, "{original:?}");

    let roots = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let [root] = roots.as_slice() else {
        panic!("one original root continuation is admitted");
    };
    let continuation = ExecutionContinuationId::from_uuid(root.id().as_uuid()).unwrap();
    let graph_instances_before = recorded(
        project.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    )
    .len();
    let captures_before =
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();

    let (resumed, sound) = run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
        .expect("a settled leaf reports no work");

    assert!(sound);
    assert_eq!(
        resumed.resume,
        Some(ResumeReport {
            parent: continuation_record_id(continuation).to_string(),
            child: None,
            no_work: true,
        })
    );
    assert!(summary_line(&resumed).starts_with(&format!(
        "resume: no work remains in continuation {}; ritual succeeded: 1 successes out of 1",
        continuation_record_id(continuation)
    )));
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        1,
        "no-work does not admit a child"
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        )
        .len(),
        graph_instances_before,
        "resume never replaces the GraphInstance"
    );
    assert_eq!(
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode,).len(),
        captures_before,
        "resume never performs another admission Capture"
    );
}

#[test]
fn resume_of_a_settled_collection_output_reports_no_work() {
    let project = project();
    let path = write_ritual(
        project.path(),
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"collection-output\"\nentries = [\"list\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"true\"]\n",
            "slots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n",
        ),
    );
    let anchor = held(project.path());
    let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
        .expect("the collection-producing GraphInstance completes");
    assert!(sound, "{original:?}");

    let roots = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let [root] = roots.as_slice() else {
        panic!("one original root continuation is admitted");
    };
    let continuation = ExecutionContinuationId::from_uuid(root.id().as_uuid()).unwrap();

    let (resumed, sound) = run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
        .expect("a settled collection output needs no reconstruction to report no work");

    assert!(sound, "{resumed:?}");
    assert_eq!(
        resumed.resume,
        Some(ResumeReport {
            parent: continuation_record_id(continuation).to_string(),
            child: None,
            no_work: true,
        })
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        1,
        "no-work does not admit a child continuation"
    );
}

fn interrupted_collection_with_pending_report() -> (
    Project,
    ExecutionContinuationId,
    ActivationId,
    ActivationId,
    RecordId,
) {
    let ritual = LINEAR
            .replace("entries = [\"build\"]", "entries = [\"build\", \"list\"]")
            .replace(
                "[ritual.summon.report]\n",
                concat!(
                    "[ritual.summon.list]\ncommand = [\"true\"]\n",
                    "slots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n\n",
                    "[ritual.summon.report]\n",
                ),
            );
    let mut interrupted = None;
    for nth in 1..64 {
        let project = project();
        let path = write_ritual(project.path(), &ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &["build".to_owned(), "list".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(list) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "list")
        else {
            continue;
        };
        let Some(report) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "report")
        else {
            continue;
        };
        let list_resolved = recorded(
            project.path(),
            RecordKind::ActivationResolution,
            giwri_engine::ActivationResolutionFacts::decode,
        )
        .iter()
        .any(|resolution| resolution.activation() == list.activation_id());
        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report.activation_id())
        .collect();
        let report_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report.activation_id())
        .collect();
        if list_resolved && report_inputs.len() == 1 && report_wakings.is_empty() {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted run admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                list.activation_id(),
                report.activation_id(),
                report_inputs[0].id(),
            ));
            break;
        }
    }
    interrupted.expect("a failpoint lands after list resolves while report is still pending")
}

#[test]
fn resume_preserves_an_unrelated_collection_output_while_finishing_pending_work() {
    let (project, root, list_activation, report_activation, prior_input_set) =
        interrupted_collection_with_pending_report();

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("an unrelated Collection output does not block pending work");
    assert!(sound, "{resumed:?}");
    assert_eq!(disposition_of(&resumed, "report"), "resolved");

    let list_wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == list_activation)
    .count();
    assert_eq!(list_wakings, 1, "the settled list is not replayed");
    let report_wakings: Vec<_> = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == report_activation)
    .collect();
    assert_eq!(report_wakings.len(), 1);
    assert_eq!(
        report_wakings[0].resolved_input_set(),
        prior_input_set,
        "resume preserves the input set admitted before interruption"
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        2,
        "resume admits one child continuation"
    );
}

fn recorded_slot_value(
    project: &Path,
    continuation: ExecutionContinuationId,
    activation: ActivationId,
    slot: &str,
) -> ContentDigest {
    let (content, index) = open_content_substrate(project, &DurabilityObservation::unobserved())
        .expect("the interrupted project's content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        continuation,
        &giwri_store::Promised::nothing(),
    )
    .expect("the authentic interrupted branch reconstructs");
    let resolution = branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ActivationResolution)
        .find_map(|record| {
            let bytes = content.load(&record.digest()).ok()?;
            let resolution = giwri_engine::ActivationResolutionFacts::decode(&bytes).ok()?;
            (resolution.activation() == activation).then_some(resolution)
        })
        .expect("the selected Activation has a recorded resolution");
    giwri_engine::recorded_slot_values(
        &branch_record_body(content.as_ref(), &branch, resolution.id())
            .expect("the selected resolution body is available"),
    )
    .expect("the resolution contains typed slot values")
    .into_iter()
    .find_map(|(name, digest)| (name.as_str() == slot).then_some(digest))
    .expect("the selected resolution contains the requested slot")
}

#[test]
fn resume_refuses_a_missing_settled_collection_value_before_admitting_a_child() {
    let (project, root, list_activation, _, _) = interrupted_collection_with_pending_report();
    let collection = recorded_slot_value(project.path(), root, list_activation, "items");
    assert_eq!(
        collection.domain(),
        giwri_domain::DigestDomain::CollectionValue
    );
    let object = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store/objects")
        .join(giwri_store::physical_identity(&collection).as_str());
    assert!(object.starts_with(project.path()));
    assert!(
        object.is_file(),
        "the pinned CollectionValue exists before damage"
    );

    let counts_before = resume_pinned_record_counts(project.path());
    fs::remove_file(&object).expect("only the settled list CollectionValue is removed");
    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume cannot restore a missing settled CollectionValue");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error.to_string().contains("required collection value"),
        "{error}"
    );
    assert!(
        error.to_string().contains(&collection.to_string()),
        "{error}"
    );
    assert!(error.to_string().contains("unavailable"), "{error}");
    assert_eq!(
        resume_pinned_record_counts(project.path()),
        counts_before,
        "the refusal admits no child, Capture, GraphInstance, or new Waking"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the failpoint sweep locates one crash window and verifies the resumed producer/successor identities"
)]
fn resume_finds_a_policy_successor_absent_at_the_selected_cut() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"resume-successor\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "policy.resolved = [\"finish\"]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..80 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeTransaction,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(build) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
        else {
            continue;
        };
        if activations
            .iter()
            .any(|activation| activation.summon().as_str() == "finish")
        {
            continue;
        }
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        let build_is_terminal = results.iter().any(|result| {
            result.activation() == build.activation_id()
                && result.disposition() == Disposition::Resolved
        });
        if !build_is_terminal {
            continue;
        }
        let Some(root) = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none()) else {
            continue;
        };
        interrupted = Some((project, build.activation_id(), root));
        break;
    }
    let (project, build_activation, root) = interrupted
        .expect("a registry interruption lands after build resolves but before finish is admitted");
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");

    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        continuation,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("resume discovers the policy-routed successor");

    assert!(sound, "{resumed:?}");
    assert_eq!(
        resumed.resume.as_ref().map(|resume| resume.no_work),
        Some(false),
        "an eligible successor is work even before its Activation admission"
    );
    assert_eq!(disposition_of(&resumed, "build"), "resolved");
    assert_eq!(disposition_of(&resumed, "finish"), "resolved");

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(
        activations
            .iter()
            .filter(|activation| activation.activation_id() == build_activation)
            .count(),
        1,
        "the settled producer retains its original Activation"
    );
    let finish = activations
        .iter()
        .find(|activation| activation.summon().as_str() == "finish")
        .expect("the resumed successor has one Activation");
    let child = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent() == Some(root.id()))
    .expect("the authorized work is recorded under one child continuation");
    assert_eq!(finish.continuation(), child.id());

    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(
        wakings
            .iter()
            .filter(|waking| waking.activation() == build_activation)
            .count(),
        1,
        "resume never reruns the settled producer"
    );
    assert_eq!(
        wakings
            .iter()
            .filter(|waking| waking.activation() == finish.activation_id())
            .count(),
        1,
        "resume executes the missing successor exactly once"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the interruption, replay, and immutable decision-identity checks are one end-to-end recovery scenario"
)]
fn resume_reuses_the_recorded_route_decision_and_obligation() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"resume-routed\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [\"finish\", \"notify\"] }]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
        "[ritual.summon.notify]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..100 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeTransaction,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }
        let decisions = recorded(
            project.path(),
            RecordKind::RouteDecision,
            RouteDecisionRecord::decode,
        );
        let Some(decision) = decisions
            .iter()
            .find(|decision| decision.route_site().as_str() == "build")
        else {
            continue;
        };
        if recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        )
        .iter()
        .any(|activation| matches!(activation.summon().as_str(), "finish" | "notify"))
        {
            continue;
        }
        let obligations: Vec<_> = recorded(
            project.path(),
            RecordKind::EdgeObligation,
            EdgeObligationRecord::decode,
        )
        .into_iter()
        .filter(|obligation| {
            matches!(
                obligation.origin(),
                giwri_engine::EdgeObligationOrigin::RouteDecision { decision: owner }
                    if owner == decision.id()
            )
        })
        .collect();
        if obligations.len() != 2
            || obligations
                .iter()
                .map(|obligation| obligation.target().as_str())
                .collect::<BTreeSet<_>>()
                != BTreeSet::from(["finish", "notify"])
        {
            continue;
        }
        let Some(root) = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none()) else {
            continue;
        };
        interrupted = Some((project, decision.id(), obligations, root));
        break;
    }
    let (project, decision_id, obligations, root) = interrupted
        .expect("the interruption falls after atomic route admission and before successor visit");
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");
    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        continuation,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("resume follows the immutable route decision");
    assert!(sound, "{resumed:?}");
    assert_eq!(disposition_of(&resumed, "finish"), "resolved");
    assert_eq!(disposition_of(&resumed, "notify"), "resolved");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let build_decisions: Vec<_> = decisions
        .iter()
        .filter(|decision| decision.route_site().as_str() == "build")
        .collect();
    assert_eq!(
        build_decisions.len(),
        1,
        "resume must not reevaluate the route"
    );
    assert_eq!(build_decisions[0].id(), decision_id);
    let successors: BTreeMap<_, _> = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .filter(|activation| matches!(activation.summon().as_str(), "finish" | "notify"))
    .map(|activation| (activation.summon().clone(), activation))
    .collect();
    assert_eq!(successors.len(), 2);
    let child = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent() == Some(root.id()))
    .expect("the authorized work is recorded under one child continuation");
    for (target, activation) in successors {
        let obligation = obligations
            .iter()
            .find(|obligation| obligation.target() == &target)
            .expect("the route transaction admitted this selected target");
        assert_eq!(activation.obligations(), &[obligation.id()]);
        assert_eq!(activation.continuation(), child.id());
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this fault-injection test verifies the complete before-finalization recovery contract"
)]
fn interruption_before_route_finalization_replays_from_the_pinned_source_once() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"resume-route-before-finalize\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"true\"]\n",
        "route = [{ when = \"otherwise\", to = [\"finish\", \"notify\"] }]\n\n",
        "[ritual.summon.finish]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
        "[ritual.summon.notify]\ncommand = [\"true\"]\nafter = [\"build\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..100 {
        let project = project();
        let path = write_ritual(project.path(), RITUAL);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        if run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .is_ok()
        {
            continue;
        }

        let decisions = recorded(
            project.path(),
            RecordKind::RouteDecision,
            RouteDecisionRecord::decode,
        );
        if !decisions.is_empty() {
            continue;
        }
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(build) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
        else {
            continue;
        };
        let resolved = recorded(
            project.path(),
            RecordKind::ActivationResolution,
            giwri_engine::ActivationResolutionFacts::decode,
        )
        .iter()
        .any(|resolution| resolution.activation() == build.activation_id());
        if !resolved {
            continue;
        }
        let route_obligations = recorded(
            project.path(),
            RecordKind::EdgeObligation,
            EdgeObligationRecord::decode,
        )
        .iter()
        .any(|obligation| {
            matches!(
                obligation.origin(),
                giwri_engine::EdgeObligationOrigin::RouteDecision { .. }
            )
        });
        if route_obligations {
            continue;
        }
        let Some(root) = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .into_iter()
        .find(|continuation| continuation.parent().is_none()) else {
            continue;
        };
        interrupted = Some((project, root));
        break;
    }
    let (project, root) = interrupted
        .expect("the interruption falls before the route decision transaction finalizes");
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");
    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        continuation,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("resume reevaluates the pinned terminal source and admits its route");
    assert!(sound, "{resumed:?}");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let source_decisions = decisions
        .iter()
        .filter(|decision| decision.route_site().as_str() == "build")
        .collect::<Vec<_>>();
    let [decision] = source_decisions.as_slice() else {
        panic!("one route decision was admitted for the replayed source: {decisions:?}");
    };
    assert_eq!(
        decision
            .requested_targets()
            .iter()
            .map(Name::as_str)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from(["finish", "notify"])
    );
    for target in ["finish", "notify"] {
        assert_eq!(disposition_of(&resumed, target), "resolved");
    }
    let build = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the original resolved source Activation remains authoritative");
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode
        )
        .iter()
        .filter(|waking| waking.activation() == build.activation_id())
        .count(),
        1,
        "route replay does not rerun its settled source"
    );
}

#[test]
fn resume_does_not_treat_project_attribution_as_authorization() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let anchor = held(project.path());
    let (original, sound) = run_anchored(&anchor, &path, &[], true, &[], None, &mut Vec::new())
        .expect("the original GraphInstance completes");
    assert!(sound, "{original:?}");

    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the completed instance admitted its root continuation");
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root id");
    let captures_before =
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();
    let continuations_before = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .len();

    let manifest = project.path().join(PROJECT_MANIFEST);
    let original_manifest = fs::read_to_string(&manifest).expect("the project manifest reads");
    let changed_manifest = original_manifest.replace(
        "01920000-0000-7000-8000-000000000001",
        "01920000-0000-7000-8000-000000000002",
    );
    assert_ne!(
        changed_manifest, original_manifest,
        "the fixture id is present"
    );
    fs::write(&manifest, changed_manifest).expect("the changed project identity is written");

    let (resumed, sound) = run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
        .expect("project attribution does not authorize or deny resumption");
    assert!(sound, "{resumed:?}");
    assert_eq!(
        resumed.resume.as_ref().map(|report| report.no_work),
        Some(true)
    );
    assert_eq!(
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
        captures_before,
        "the no-work resume does not admit another Capture"
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        continuations_before,
        "the no-work resume does not admit a child continuation"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one crash-window scenario must show baseline boundary counting, injected interruption, resumed retry identity, and durable postconditions together"
)]
fn resume_replays_a_settled_producer_and_retries_its_consumer() {
    let text = LINEAR.replace(
        "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt\"]",
        "command = [\"sh\", \"-c\", \"cat in/out.txt > out/report.txt && false\"]",
    );

    // Observe a complete equivalent run to locate the ordinary attempt's
    // terminal transaction. The second fixture interrupts that exact
    // transaction, after Waking admission but before WakingResult.
    let baseline = project();
    let baseline_path = write_ritual(baseline.path(), &text);
    let recorder = Arc::new(RecordingDurability::watching());
    let (baseline_payload, baseline_sound) = run_observed(
        &held(baseline.path()),
        &baseline_path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(recorder.clone()),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .expect("the baseline attempt's durable result is observed");
    assert!(!baseline_sound, "the command is a recorded failure");
    let transactions = recorder
        .points()
        .iter()
        .filter(|point| **point == DurabilityPoint::Registry(RegistryFailPoint::BeforeTransaction))
        .count();
    assert!(
        transactions > 0,
        "the baseline crossed registry transactions"
    );

    let project = project();
    let path = write_ritual(project.path(), &text);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeTransaction,
        u32::try_from(transactions - 1)
            .expect("the attempt terminal transaction precedes the final policy decision"),
    ));
    let interrupted = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &default_workspace_root(),
        &mut Vec::new(),
    )
    .expect_err("the terminal group is interrupted after its Waking");
    assert!(
        interrupted.to_string().contains("durability observer"),
        "the failure is the injected durability interruption: {interrupted}"
    );

    let roots = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let [root] = roots.as_slice() else {
        panic!("the interrupted run retains one root continuation");
    };
    let continuation =
        ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("typed root identity");
    let prior = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(prior.len(), 2, "producer and consumer both reached Waking");
    let producer_waking = prior
        .iter()
        .find(|waking| waking.summon().as_str() == "build")
        .expect("the producer Waking is retained");
    let prior_waking = prior
        .iter()
        .find(|waking| waking.summon().as_str() == "report")
        .expect("the interrupted consumer Waking is retained");
    let results = recorded(
        project.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    );
    assert!(
        results
            .iter()
            .any(|result| result.waking() == producer_waking.waking()),
        "the producer has a durable result"
    );
    assert!(
        results
            .iter()
            .all(|result| result.waking() != prior_waking.waking()),
        "the interrupted consumer has no terminal result"
    );
    let activation = prior_waking.activation();
    let input_set = prior_waking.resolved_input_set();

    let anchor = held(project.path());
    let (resumed, sound) = run_resume_anchored(&anchor, continuation, &[], None, &mut Vec::new())
        .expect("the safe ambiguous attempt is retried in a child");
    assert!(!sound, "the retried command still exits unsuccessfully");
    let resume = resumed
        .resume
        .as_ref()
        .expect("the report identifies resume");
    assert!(!resume.no_work);
    let child = resume.child.as_ref().expect("pending work admits a child");
    assert!(
        summary_line(&resumed).starts_with(&format!("resumed {} as {child}; ", resume.parent)),
        "the human summary identifies the selected parent and admitted child"
    );

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(
        activations.len(),
        2,
        "resume does not rewrite either origin"
    );
    assert_eq!(wakings.len(), 3, "settled producer is not awakened twice");
    assert_eq!(
        wakings
            .iter()
            .filter(|waking| waking.summon().as_str() == "build")
            .count(),
        1
    );
    let consumer_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.summon().as_str() == "report")
        .collect();
    assert_eq!(consumer_wakings.len(), 2);
    assert!(
        consumer_wakings
            .iter()
            .all(|waking| waking.activation() == activation)
    );
    assert!(
        consumer_wakings
            .iter()
            .all(|waking| waking.resolved_input_set() == input_set)
    );
    let retry = wakings
        .iter()
        .find(|waking| {
            waking.summon().as_str() == "report"
                && waking.continuation().to_string()
                    == child
                        .strip_prefix("execution_continuation:")
                        .expect("the report emits a typed continuation record id")
        })
        .expect("the new Waking belongs to the admitted child");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        2
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode
        )
        .len(),
        1
    );
    assert_eq!(
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
        1
    );

    // Keep the baseline's semantic result visible in this test rather than
    // letting it look like a helper-only fixture.
    assert_eq!(
        disposition_of(&baseline_payload, "report"),
        "execution_failed"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the crash fixture verifies terminal producer replay and interrupted successor retry in one selected lineage"
)]
fn resume_does_not_replay_a_terminal_failure_while_its_interrupted_diagnosis_resumes() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"diagnosis\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"sh\", \"-c\", \"exit 7\"]\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..40 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(build) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
        else {
            continue;
        };
        let Some(diagnose) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "diagnose")
        else {
            continue;
        };
        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let build_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.activation() == build.activation_id())
            .collect();
        let diagnose_wakings: Vec<_> = wakings
            .iter()
            .filter(|waking| waking.activation() == diagnose.activation_id())
            .collect();
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        let build_failed = results.iter().any(|result| {
            result.activation() == build.activation_id()
                && result.disposition() == Disposition::ExecutionFailed
        });
        let diagnosis_is_interrupted = matches!(diagnose_wakings.as_slice(), [waking]
                if results.iter().all(|result| result.waking() != waking.waking()));
        if build_wakings.len() == 1 && build_failed && diagnosis_is_interrupted {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                build.activation_id(),
                diagnose.activation_id(),
                diagnose_wakings[0].waking(),
            ));
            break;
        }
    }
    let (project, root, build_activation, diagnose_activation, prior_diagnosis_waking) =
        interrupted.expect(
            "a failpoint lands after the failed build is terminal and diagnosis Waking is admitted",
        );

    let (resumed, _) = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect("resume continues the interrupted diagnosis");
    assert_eq!(disposition_of(&resumed, "build"), "execution_failed");
    assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(activations.len(), 2, "resume creates no replacement origin");
    assert!(
        activations
            .iter()
            .any(|a| a.activation_id() == build_activation)
    );
    assert!(
        activations
            .iter()
            .any(|a| a.activation_id() == diagnose_activation)
    );

    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    let build_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.activation() == build_activation)
        .collect();
    assert_eq!(
        build_wakings.len(),
        1,
        "the terminal failure is not replayed"
    );
    let diagnosis_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.activation() == diagnose_activation)
        .collect();
    assert_eq!(diagnosis_wakings.len(), 2, "only diagnosis is retried");
    let retry = diagnosis_wakings
        .iter()
        .find(|waking| waking.waking() != prior_diagnosis_waking)
        .expect("resume records the diagnosis retry");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(
        retry.coordinates().previous(),
        Some(prior_diagnosis_waking),
        "the retry names the interrupted diagnosis attempt"
    );
    let results = recorded(
        project.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    );
    assert_eq!(
        results
            .iter()
            .filter(|result| result.activation() == build_activation)
            .count(),
        1,
        "resume preserves one terminal failure fact for build"
    );
    assert!(results.iter().any(|result| {
        result.activation() == build_activation
            && result.disposition() == Disposition::ExecutionFailed
    }));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the input-conflict recovery fixture ties four Wakings, two diagnoses, and one immutable terminal fate together"
)]
fn resume_keeps_an_input_conflict_terminal_and_resumes_only_its_diagnosis() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"conflict\"\nentries = [\"a\", \"b\"]\n\n",
        "[ritual.summon.a]\n",
        "command = [\"sh\", \"-c\", \"echo a > out/value.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/value.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.b]\n",
        "command = [\"sh\", \"-c\", \"echo b > out/value.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.result = { path = \"/out/value.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"consume\"]\n\n",
        "[ritual.summon.consume]\ncommand = [\"true\"]\n",
        "input = [\n",
        "  { from = \"a.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "  { from = \"b.result\", target = \"/shared.txt\", access = \"read\" },\n",
        "]\npolicy.input_conflicted = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
    );
    let mut interrupted = None;
    for nth in 1..64 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &["a".to_owned(), "b".to_owned()],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(consume) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "consume")
        else {
            continue;
        };
        let Some(diagnose) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "diagnose")
        else {
            continue;
        };
        let conflicts: Vec<_> = recorded(
            project.path(),
            RecordKind::InputConflict,
            giwri_engine::InputConflictFacts::decode,
        )
        .into_iter()
        .filter(|conflict| conflict.activation() == consume.activation_id())
        .collect();
        let terminals: Vec<_> = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            giwri_engine::TerminalDisposition::decode,
        )
        .into_iter()
        .filter(|terminal| {
            terminal.activation() == consume.activation_id()
                && terminal.disposition() == Disposition::InputConflicted
        })
        .collect();
        let diagnose_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == diagnose.activation_id())
        .collect();
        let diagnose_results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        if conflicts.len() == 1
            && terminals.len() == 1
            && matches!(diagnose_wakings.as_slice(), [waking]
                    if diagnose_results.iter().all(|result| result.waking() != waking.waking()))
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                consume.activation_id(),
                diagnose.activation_id(),
                diagnose_wakings[0].waking(),
            ));
            break;
        }
    }
    let (project, root, consume_activation, diagnose_activation, prior_diagnosis_waking) =
            interrupted.expect(
                "a failpoint lands after the input conflict is terminal and diagnosis Waking is admitted",
            );

    let (resumed, _) = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect("resume retains the conflict and continues diagnosis");
    assert_eq!(disposition_of(&resumed, "consume"), "input_conflicted");
    assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(
        activations.len(),
        4,
        "resume creates no replacement origins"
    );
    assert_eq!(
        activations
            .iter()
            .filter(|activation| activation.summon().as_str() == "consume")
            .count(),
        1,
        "the conflicted Activation is not re-created"
    );
    assert!(
        activations
            .iter()
            .any(|activation| activation.activation_id() == consume_activation)
    );
    assert!(
        activations
            .iter()
            .any(|activation| activation.activation_id() == diagnose_activation)
    );

    let conflicts: Vec<_> = recorded(
        project.path(),
        RecordKind::InputConflict,
        giwri_engine::InputConflictFacts::decode,
    )
    .into_iter()
    .filter(|conflict| conflict.activation() == consume_activation)
    .collect();
    assert_eq!(
        conflicts.len(),
        1,
        "the recorded conflict remains authoritative"
    );
    let terminals: Vec<_> = recorded(
        project.path(),
        RecordKind::TerminalDisposition,
        giwri_engine::TerminalDisposition::decode,
    )
    .into_iter()
    .filter(|terminal| terminal.activation() == consume_activation)
    .collect();
    assert_eq!(terminals.len(), 1);
    assert_eq!(terminals[0].disposition(), Disposition::InputConflicted);

    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(wakings.len(), 4, "only diagnosis gains one retry Waking");
    assert!(
        wakings
            .iter()
            .all(|waking| waking.activation() != consume_activation)
    );
    assert_eq!(
        wakings
            .iter()
            .filter(|waking| waking.activation() == diagnose_activation)
            .count(),
        2
    );
    let retry = wakings
        .iter()
        .find(|waking| {
            waking.activation() == diagnose_activation && waking.waking() != prior_diagnosis_waking
        })
        .expect("resume records the diagnosis retry");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(retry.coordinates().previous(), Some(prior_diagnosis_waking));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the safe ambiguous retry test checks the original and resumed Waking coordinates and durable identities"
)]
fn resume_retries_a_safe_private_waking_with_its_recorded_coordinates() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"private\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
        "ambiguous_retry = \"safe\"\n",
    );
    let mut interrupted = None;
    for nth in 1..24 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let [only] = activations.as_slice() else {
            continue;
        };
        let wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == only.activation_id())
        .collect();
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        if let [waking] = wakings.as_slice()
            && results
                .iter()
                .all(|result| result.waking() != waking.waking())
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                only.activation_id(),
                waking.waking(),
            ));
            break;
        }
    }
    let (project, root, activation, prior_waking) =
        interrupted.expect("a failpoint lands after the private Waking and before its result");

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("the explicitly safe private attempt is retried");
    assert!(sound, "the private command resolves on retry: {resumed:?}");
    assert_eq!(disposition_of(&resumed, "only"), "resolved");

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    assert_eq!(activations.len(), 1, "the retry keeps its Activation");
    assert_eq!(activations[0].activation_id(), activation);
    let wakings: Vec<_> = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == activation)
    .collect();
    assert_eq!(wakings.len(), 2);
    let original = wakings
        .iter()
        .find(|waking| waking.waking() == prior_waking)
        .expect("the ambiguous private attempt remains recorded");
    assert_eq!(original.coordinates().ordinal(), 0);
    assert_eq!(original.coordinates().previous(), None);
    let retry = wakings
        .iter()
        .find(|waking| waking.waking() != prior_waking)
        .expect("resume adds one safe retry");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(retry.coordinates().previous(), Some(prior_waking));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the ambiguous parent, sibling cuts, and aggregate-versus-leaf report form one durable projection assertion"
)]
fn graph_instance_report_counts_a_shared_ambiguous_waking_once_across_sibling_cuts() {
    const RITUAL: &str = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ambiguous-report\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"true\"]\n",
        "ambiguous_retry = \"safe\"\n",
    );
    let mut interrupted = None;
    for nth in 1..24 {
        let project = project();
        let path = write_ritual(project.path(), RITUAL);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        if let [waking] = wakings.as_slice()
            && results
                .iter()
                .all(|result| result.waking() != waking.waking())
        {
            interrupted = Some(project);
            break;
        }
    }
    let project = interrupted.expect("the durability failpoint leaves one ambiguous Waking");

    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the ambiguous run admitted one root continuation");
    let root_id = root.id();
    let graph_instance = root.graph_instance();
    let root_typed = ExecutionContinuationId::from_uuid(root_id.as_uuid())
        .expect("the root continuation has a typed identity");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the interrupted project substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        root_typed,
        &giwri_store::Promised::nothing(),
    )
    .expect("the ambiguous parent branch reconstructs");
    let inherited_cut = branch.segments()[0].record_ids().to_vec();
    drop(branch);

    for _ in 0..2 {
        let child = ExecutionContinuationRecord::child(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph_instance,
            root_id,
            inherited_cut.clone(),
        )
        .expect("a sibling continuation pins the shared parent cut");
        let preserved = content
            .preserve(
                ExecutionContinuationRecord::DOMAIN,
                &child.to_canonical_bytes(),
            )
            .expect("the sibling continuation body is preserved");
        let mut transaction = registry.begin().expect("the registry begins a transaction");
        transaction
            .admit(child.id(), preserved)
            .expect("the sibling continuation is admitted");
        transaction
            .finalize()
            .expect("the sibling cut is finalized");
    }
    drop(registry);
    drop(content);
    drop(index);

    let report = crate::why_execution_command::run_report_anchored(
        true,
        &held(project.path()),
        &graph_instance.to_string(),
    )
    .expect("the GraphInstance report reads both sibling cuts");
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["payload"]["branches"].as_array().unwrap().len(), 2);
    assert_eq!(report["payload"]["outcome"]["ambiguous"], 1);
    assert!(
        report["payload"]["branches"]
            .as_array()
            .unwrap()
            .iter()
            .all(|branch| branch["outcome"]["ambiguous"] == 1)
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the unsafe ambiguity test verifies refusal occurs before child admission and preserves the unresolved Waking"
)]
fn resume_refuses_an_unsafe_ambiguous_waking_before_admitting_a_child() {
    let text = LINEAR.replace(
        "[ritual.summon.report]\n",
        "[ritual.summon.report]\nambiguous_retry = \"unsafe\"\n",
    );
    let mut interrupted = None;
    for nth in 1..48 {
        let project = project();
        let path = write_ritual(project.path(), &text);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(report) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "report")
        else {
            continue;
        };
        let wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report.activation_id())
        .collect();
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        if let [waking] = wakings.as_slice()
            && results
                .iter()
                .all(|result| result.waking() != waking.waking())
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root id is typed"),
                report.activation_id(),
            ));
            break;
        }
    }
    let (project, root, report_activation) = interrupted
        .expect("a failpoint lands after the unsafe report Waking and before its result");
    let continuations_before = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .len();
    let report_wakings_before = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == report_activation)
    .count();
    let captures_before =
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len();

    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("unsafe ambiguity requires reconciliation, not automatic replay");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("no child continuation was admitted")
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        continuations_before
    );
    assert_eq!(
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
        captures_before
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report_activation)
        .count(),
        report_wakings_before,
        "the refused resume does not create a second Waking"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the projection fixture proves a child-owned substitution rehydrates the source value without replay"
)]
fn resume_projection_rehydrates_a_child_owned_substitution_frontier() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) = run_anchored(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("the unsandboxed fixture run resolves both Summons");
    assert!(sound, "{payload:?}");

    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the fixture has one root continuation");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the fixture content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        ExecutionContinuationId::from_uuid(root.id().as_uuid())
            .expect("a root continuation has a typed id"),
        &giwri_store::Promised::nothing(),
    )
    .expect("the fixture branch reconstructs");
    let loaded =
        crate::document_loading::load_text(LINEAR.to_owned()).expect("the test Ritual validates");
    let graph = loaded.graph;
    let build = branch
        .activation_records()
        .iter()
        .find(|activation| activation.summon().as_str() == "build")
        .expect("the selected branch contains build");
    let (source_facts, source_bytes) = branch
        .selected_records()
        .iter()
        .filter(|record| record.kind() == RecordKind::ActivationResolution)
        .find_map(|record| {
            let bytes = content.load(&record.digest()).ok()?;
            let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes).ok()?;
            (facts.activation() == build.activation_id()).then_some((facts, bytes))
        })
        .expect("build has one selected ActivationResolution");
    let source_values = giwri_engine::recorded_slot_values(&source_bytes)
        .expect("the source resolution carries canonical slot values");
    let summon_name = build.summon().clone();
    let summon = graph
        .ritual()
        .summons
        .get(&summon_name)
        .expect("the pinned graph contains build");
    let slots = source_values
        .into_iter()
        .map(|(slot, value)| {
            giwri_engine::SlotCandidate::new(slot.clone(), summon.slots[&slot].kind, value)
        })
        .collect();
    let resolution = giwri_engine::ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        build.activation_id(),
        source_facts.id(),
        slots,
    )
    .in_continuation(branch.continuation());
    let resolution_bytes = resolution.to_canonical_bytes();
    let resolution_facts = giwri_engine::ActivationResolutionFacts::decode(&resolution_bytes)
        .expect("the substitution fact round-trips");
    let mut resolutions = BTreeMap::new();
    resolutions.insert(build.activation_id(), (resolution_facts, resolution_bytes));
    let facts = BranchResumeFacts {
        wakings: BTreeMap::new(),
        resolutions,
        input_sets: BTreeMap::new(),
    };
    let projection_context = ResumeProjectionContext {
        content: content.as_ref(),
        branch: &branch,
        graph: &graph,
        facts: &facts,
    };
    let mut projection = ResumeProjection::default();
    restore_frontier_state(
        &projection_context,
        build.activation_id(),
        &summon_name,
        summon,
        &giwri_engine::FrontierState::SubstitutionResolved {
            source: source_facts.id(),
        },
        &mut projection,
    )
    .expect("resume dispatches the selected substitution frontier to its immutable values");
    let restored = projection
        .resolutions
        .get(&summon_name)
        .expect("the substituted build resolution is projected");
    assert_eq!(
        restored.basis(),
        giwri_engine::Basis::Substitution(source_facts.id())
    );
    assert_eq!(restored.slots(), resolution.slots());
}

fn interrupted_linear_before_report_waking_with(
    ritual: &str,
) -> (
    Project,
    ExecutionContinuationId,
    ActivationId,
    RecordId,
    ContentDigest,
) {
    for nth in 1..32 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(report) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "report")
        else {
            continue;
        };
        let report_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == report.activation_id())
        .collect();
        let report_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == report.activation_id())
        .collect();
        let producer_has_result = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        )
        .iter()
        .any(|result| {
            result.activation()
                == activations
                    .iter()
                    .find(|activation| activation.summon().as_str() == "build")
                    .expect("the producer Activation is present")
                    .activation_id()
        });
        if let ([inputs], []) = (report_inputs.as_slice(), report_wakings.as_slice())
            && producer_has_result
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted run admitted its root continuation");
            assert_eq!(inputs.inputs().len(), 1);
            return (
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                report.activation_id(),
                inputs.id(),
                inputs.inputs()[0].value().content(),
            );
        }
    }
    panic!("a failpoint lands after consumer inputs and before its first Waking");
}

fn interrupted_linear_before_report_waking() -> (
    Project,
    ExecutionContinuationId,
    ActivationId,
    RecordId,
    ContentDigest,
) {
    interrupted_linear_before_report_waking_with(LINEAR)
}

#[test]
fn resume_child_admission_failure_does_not_expose_a_child_continuation() {
    let (project, root, _, _, _) = interrupted_linear_before_report_waking();
    let before = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    assert_eq!(before.len(), 1, "the interrupted run has only its root");

    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeTransaction,
        1,
    ));
    let error = run_resume_anchored_impl_with_observation(
        &held(project.path()),
        root,
        &[],
        None,
        &mut Vec::new(),
        DurabilityObservation::by(observer),
    )
    .expect_err("the child continuation admission is interrupted");

    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error.to_string().contains("durability"),
        "the refusal retains the registry failure: {error}"
    );
    let after = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    assert_eq!(after, before, "the failed transaction admits no child");
}

#[expect(
    clippy::too_many_lines,
    reason = "the authentic AttemptObserved fixture exercises the real executor and pins its durable result"
)]
fn interrupted_attempt_observed_root() -> (
    Project,
    ExecutionContinuationId,
    ActivationId,
    giwri_domain::WakingId,
    RecordId,
) {
    let mut root_only = None;
    for nth in 1..40 {
        let project = project();
        let marker = project.path().join("attempt-observed.marker");
        let diagnose_marker = project.path().join("diagnose-ran.marker");
        let recover_marker = project.path().join("recover-ran.marker");
        let ritual = format!(
            concat!(
                "giwri_schema = \"0.5.1\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\n",
                "default-runtime = \"local\"\nname = \"attempt-observed\"\n",
                "entries = [\"build\"]\n\n",
                "[ritual.summon.build]\n",
                "command = [\"sh\", \"-c\", ",
                "\"if [ -e '{marker}' ]; then echo retried > out/report.txt; ",
                "else touch '{marker}'; exit 7; fi\"]\n",
                "binding = [{{ kind = \"create\", path = \"/out/\" }}]\n",
                "slots.report = {{ path = \"/out/report.txt\", kind = \"file\" }}\n",
                "policy.execution_failed = [\"diagnose\"]\n",
                "policy.resolved = [\"recover\"]\n\n",
                "[ritual.summon.diagnose]\n",
                "command = [\"sh\", \"-c\", \"touch '{diagnose_marker}'\"]\n\n",
                "[ritual.summon.recover]\n",
                "command = [\"sh\", \"-c\", \"touch '{recover_marker}'\"]\n",
            ),
            marker = marker.display(),
            diagnose_marker = diagnose_marker.display(),
            recover_marker = recover_marker.display(),
        );
        let path = write_ritual(project.path(), &ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let instances = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        );
        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        if let ([instance], [root], []) = (
            instances.as_slice(),
            continuations.as_slice(),
            activations.as_slice(),
        ) && root.parent().is_none()
            && root.graph_instance() == instance.id()
        {
            root_only = Some((project, ritual, root.id(), instance.clone()));
            break;
        }
    }
    let (project, _ritual, root_record, instance) =
        root_only.expect("a registry failpoint leaves the pinned root before its first Activation");
    let marker = project.path().join("attempt-observed.marker");
    let continuation = ExecutionContinuationId::from_uuid(root_record.as_uuid())
        .expect("the root identity is a typed ExecutionContinuation");

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the interrupted project substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let loaded = load_pinned_ritual(&content, &instance, project.path())
        .expect("the pinned Ritual loads from the root GraphInstance");
    let (_, selected) = load_pinned_selection(&content, &instance, &loaded.graph, project.path())
        .expect("the pinned entry selection loads");
    let mut probe = super::tests::ScheduledOrigins::default();
    traverse(&loaded.graph, &selected, &mut probe)
        .expect("the pinned graph supplies its actual scheduler context");
    let activation_context = probe
        .contexts
        .into_values()
        .find(|context| context.summon().as_str() == "build")
        .expect("the selected root entry has an Activation context");
    let activation = activation_context.activation();
    record_activation(
        &content,
        &registry,
        &ActivationRecord::new(&activation_context, continuation),
    )
    .expect("the scheduler-derived Activation is admitted under the root");

    let inputs = match resolve_inputs(&content, activation, &[], None)
        .expect("an input-free Summon resolves coherently")
    {
        Resolution::Coherent(inputs) => inputs,
        Resolution::Conflicted(_) => unreachable!("there are no inputs to conflict"),
    }
    .in_continuation(continuation);
    record_resolved_inputs(&content, &registry, &inputs)
        .expect("the empty immutable input set is admitted before the Waking");

    let summon_name = activation_context.summon().clone();
    let summon = loaded.graph.ritual().summons[&summon_name].clone();
    let runtime = giwri_ritual::effective_runtime(&loaded.graph, &summon_name)
        .expect("the selected Summon resolves its pinned Runtime");
    let view = ViewSpec::new(
        summon
            .bindings
            .iter()
            .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone())),
    );
    let plan = ActivationPlan::of_summon(
        activation,
        continuation,
        summon_name,
        &summon,
        runtime.definition(),
        loaded.graph.ritual().diagnostic_capture,
        inputs.id(),
        view,
    )
    .authorizing(giwri_engine::AttemptAuthority::AnotherPermitted);
    let sandbox = AnySandbox::None(Unsandboxed::new());
    let cache = MaterializationCache::under(project.path());
    let attempt_workspace = TempDir::new().expect("the direct Executor workspace opens");
    let executor = Executor::new(
        &content,
        &registry,
        &sandbox,
        &cache,
        attempt_workspace.path().join("attempts"),
        ExecutorInstanceId::generate(),
    );
    let observed = executor
        .execute(&plan, runtime)
        .expect("the first real execution reports its terminal outcome")
        .expect_attempted();
    assert_eq!(observed.disposition(), Disposition::ExecutionFailed);
    assert!(observed.left_activation_unresolved());
    assert!(observed.fate().is_none());
    let prior_waking = observed.waking().waking();
    let input_set = observed.waking().resolved_input_set();
    assert_eq!(input_set, inputs.id());
    drop(executor);
    drop(registry);
    drop(content);
    drop(index);
    assert!(
        recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        )
        .iter()
        .any(|result| result.waking() == prior_waking
            && result.activation() == activation
            && result.disposition() == Disposition::ExecutionFailed)
    );
    assert!(
        !recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
        )
        .iter()
        .any(|fate| fate.activation() == activation),
        "AnotherPermitted records the attempt result without settling the Activation"
    );
    assert!(
        marker.exists(),
        "the first attempted execution created the retry marker"
    );

    (project, continuation, activation, prior_waking, input_set)
}

#[test]
fn resume_retries_an_attempt_observed_by_another_permitted_executor() {
    let (project, continuation, activation, prior_waking, input_set) =
        interrupted_attempt_observed_root();
    let diagnose_marker = project.path().join("diagnose-ran.marker");
    let recover_marker = project.path().join("recover-ran.marker");

    let (resumed, sound) = run_resume_anchored(
        &held(project.path()),
        continuation,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect("resume retries the valid AttemptObserved Activation");
    assert!(
        sound,
        "the one-shot retry and its success route resolve: {resumed:?}"
    );
    assert_eq!(disposition_of(&resumed, "build"), "resolved");
    assert_eq!(disposition_of(&resumed, "recover"), "resolved");
    assert_eq!(disposition_of(&resumed, "diagnose"), "skipped");
    assert!(
        recover_marker.exists(),
        "the retry's resolved outcome routes recover"
    );
    assert!(
        !diagnose_marker.exists(),
        "the earlier failure route is not executed"
    );

    let build_wakings: Vec<_> = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == activation)
    .collect();
    assert_eq!(build_wakings.len(), 2);
    assert!(
        build_wakings
            .iter()
            .all(|waking| waking.resolved_input_set() == input_set)
    );
    let retry = build_wakings
        .iter()
        .find(|waking| waking.waking() != prior_waking)
        .expect("resume authorizes one new Waking for the original Activation");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(retry.coordinates().previous(), Some(prior_waking));

    let diagnoses: Vec<_> = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .filter(|record| record.summon().as_str() == "diagnose")
    .collect();
    assert_eq!(diagnoses.len(), 1, "the untaken route is a skipped visit");
    assert!(
        !recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode
        )
        .iter()
        .any(|waking| waking.activation() == diagnoses[0].activation_id())
    );
}

#[test]
fn resume_reuses_inputs_admitted_before_the_consumer_waking() {
    let (project, root, report_activation, input_set, _) =
        interrupted_linear_before_report_waking();

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("resume reuses the already durable input set");
    assert!(sound, "{resumed:?}");

    let report_inputs: Vec<_> = recorded(
        project.path(),
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    )
    .into_iter()
    .filter(|inputs| inputs.activation() == report_activation)
    .collect();
    assert_eq!(
        report_inputs.len(),
        1,
        "resume does not resolve inputs again"
    );
    assert_eq!(report_inputs[0].id(), input_set);
    let report_waking = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.activation() == report_activation)
    .expect("the consumer is eventually authorized");
    assert_eq!(report_waking.resolved_input_set(), input_set);
}

#[test]
fn resume_refuses_to_reselect_a_parent_after_admitting_its_child() {
    let (project, root, report_activation, input_set, _) =
        interrupted_linear_before_report_waking();

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("resume finishes the pending consumer in a child");
    assert!(sound, "{resumed:?}");
    let resume = resumed
        .resume
        .as_ref()
        .expect("the handler reports the selected continuation");
    assert!(!resume.no_work, "the report consumer was pending");
    let child_id = resume
        .child
        .as_deref()
        .expect("pending work admits exactly one child");
    let root_record_id = continuation_record_id(root);
    assert_eq!(resume.parent, root_record_id.to_string());

    let continuations = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    assert_eq!(continuations.len(), 2);
    let root_record = continuations
        .iter()
        .find(|record| record.id() == root_record_id)
        .expect("the original root remains admitted");
    let child = continuations
        .iter()
        .find(|record| record.id().to_string() == child_id)
        .expect("the report names the admitted child");
    assert_eq!(child.parent(), Some(root_record.id()));
    assert_eq!(child.graph_instance(), root_record.graph_instance());

    let report_inputs: Vec<_> = recorded(
        project.path(),
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    )
    .into_iter()
    .filter(|inputs| inputs.activation() == report_activation)
    .collect();
    assert_eq!(report_inputs.len(), 1);
    assert_eq!(report_inputs[0].id(), input_set);
    let report_waking = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.activation() == report_activation)
    .expect("the pending consumer ran in the child");
    assert!(
        recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        )
        .iter()
        .any(|result| result.waking() == report_waking.waking())
    );

    let admissions_before = resume_registry_snapshot(project.path());
    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("a parent with an admitted child is no longer a selectable leaf");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains("is not a leaf"), "{error}");
    assert!(error.to_string().contains("select one"), "{error}");
    assert_eq!(
        resume_registry_snapshot(project.path()),
        admissions_before,
        "non-leaf refusal leaves every record-family admission unchanged"
    );
}

#[test]
fn resume_refuses_a_missing_input_value_before_admitting_a_child() {
    let (project, root, report_activation, input_set, input_tree) =
        interrupted_linear_before_report_waking();
    let object = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store/objects")
        .join(giwri_store::physical_identity(&input_tree).as_str());
    assert!(object.starts_with(project.path()));
    fs::remove_file(&object).expect("only the producer's referenced tree object is removed");

    let continuations_before = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let wakings_before = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(continuations_before.len(), 1);
    assert_eq!(wakings_before.len(), 1, "only the producer has a Waking");

    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("missing immutable input content prevents safe resume");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains("required tree"), "{error}");
    assert!(error.to_string().contains("unavailable"));

    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        continuations_before.len(),
        "the refusal happens before child continuation admission"
    );
    let wakings_after = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(
        wakings_after.len(),
        wakings_before.len(),
        "resume never authorizes the pending consumer after input verification fails"
    );
    assert!(
        wakings_after
            .iter()
            .all(|waking| waking.activation() != report_activation),
        "the pending consumer still has no Waking"
    );
    assert_eq!(
        input_set,
        recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .find(|inputs| inputs.activation() == report_activation)
        .expect("the original input set remains inspectable")
        .id()
    );
}

#[test]
fn resume_refuses_a_missing_tree_leaf_before_admitting_a_child() {
    let (project, root, report_activation, _, input_tree) =
        interrupted_linear_before_report_waking();
    let content = ContentStore::new(
        LocalObjectStore::create(project.path())
            .expect("the interrupted project's object store opens"),
    );
    let tree = content
        .load_tree(&input_tree)
        .expect("the producer's recorded tree remains present");
    let [entry] = tree.entries() else {
        panic!("the producer fixture yields one file in its tree");
    };
    assert_eq!(entry.kind(), TreeEntryKind::File);
    let missing = *entry.child();
    assert_eq!(missing.domain(), giwri_domain::DigestDomain::FileContent);

    let object = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store/objects")
        .join(giwri_store::physical_identity(&missing).as_str());
    assert!(object.starts_with(project.path()));
    fs::remove_file(&object).expect("only the referenced Tree leaf is removed");
    assert!(content.load_tree(&input_tree).is_ok());
    assert!(content.load(&missing).is_err());

    let continuations_before = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let wakings_before = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(continuations_before.len(), 1);
    assert_eq!(wakings_before.len(), 1, "only the producer has a Waking");

    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("missing immutable leaf content prevents safe resume");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error.to_string().contains("required immutable value"),
        "{error}"
    );
    assert!(error.to_string().contains("unavailable"));
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        continuations_before.len(),
        "the refusal happens before child continuation admission"
    );
    let wakings_after = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(
        wakings_after.len(),
        wakings_before.len(),
        "resume does not replay the producer or authorize the pending consumer"
    );
    assert!(
        wakings_after
            .iter()
            .all(|waking| waking.activation() != report_activation),
        "the pending consumer still has no Waking"
    );
}

#[test]
fn resume_content_validation_rejects_an_unsupported_digest_domain() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let unsupported = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::DefinitionText,
        b"not an immutable execution value",
    );

    let error = super::resume::validate_content_ref(&content, unsupported)
        .expect_err("resume only materializes file, collection, and tree values");

    assert!(error.contains("unsupported digest domain"), "{error}");
    assert!(error.contains("definition-text"), "{error}");
}

#[test]
fn resume_content_validation_reads_json_projections_once_and_reports_missing_values() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let missing_file = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::FileContent,
        b"not preserved",
    );
    let missing_json = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::JsonValue,
        br#"{"answer":42}"#,
    );
    let present_file = content
        .preserve(giwri_domain::DigestDomain::FileContent, br#"{"answer":42}"#)
        .expect("the projected JSON bytes are preserved")
        .digest();

    let missing_file_projection =
        giwri_engine::ImmutableValue::json_file(missing_file, missing_json)
            .expect("the semantic and projected identities have their declared domains");
    let missing_file_error =
        super::resume::validate_resolved_value(&content, missing_file_projection).unwrap_err();
    assert!(
        missing_file_error.contains("no preserved value"),
        "a missing projected file is reported before its JSON source: {missing_file_error}"
    );

    let missing_json_projection =
        giwri_engine::ImmutableValue::json_file(present_file, missing_json)
            .expect("the semantic and projected identities have their declared domains");
    let missing_json_error =
        super::resume::validate_resolved_value(&content, missing_json_projection).unwrap_err();
    assert!(
        missing_json_error.contains("no preserved value"),
        "a missing semantic source is reported: {missing_json_error}"
    );
    assert!(
        super::resume::validate_content_ref(&content, missing_json)
            .unwrap_err()
            .contains("required JSON value"),
        "a direct JSON reference gets the JSON-specific diagnostic"
    );
}

#[test]
fn resume_content_validation_enforces_the_nested_tree_depth_limit() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let mut child = content
        .preserve_tree(&giwri_domain::TreeRecord::new([]).unwrap(), &[])
        .expect("the leaf tree is preserved");

    for _ in 0..=giwri_domain::TreeRecord::RESOLVE_DEPTH_LIMIT {
        let parent = giwri_domain::TreeRecord::new([giwri_domain::TreeEntry::new(
            "nested",
            giwri_domain::TreeEntryKind::Directory,
            child.digest(),
        )
        .expect("the nested directory entry is well formed")])
        .expect("the single-entry tree is canonical");
        child = content
            .preserve_tree(&parent, std::slice::from_ref(&child))
            .expect("the nested tree is preserved");
    }

    let error = super::resume::validate_content_ref(&content, child.digest())
        .expect_err("a tree deeper than the supported limit is refused");

    assert!(
        error.contains("exceeds the supported verification depth"),
        "{error}"
    );
}

#[test]
fn resume_validates_a_shared_file_digest_once_across_distinct_tree_paths() {
    let ritual = LINEAR
        .replace(
            "echo hi > dist/out.txt",
            "echo hi > dist/out.txt && cp dist/out.txt dist/copy.txt",
        )
        .replace(
            "cat in/out.txt > out/report.txt",
            "cmp in/out.txt in/copy.txt && cat in/out.txt > out/report.txt",
        );
    let (project, root, report_activation, input_set, input_tree) =
        interrupted_linear_before_report_waking_with(&ritual);
    let content = ContentStore::new(
        LocalObjectStore::create(project.path())
            .expect("the interrupted project's object store opens"),
    );
    let tree = content
        .load_tree(&input_tree)
        .expect("the producer's recorded output tree remains present");
    let [left, right] = tree.entries() else {
        panic!("the producer's output tree has two distinct file paths");
    };
    assert_ne!(left.name(), right.name());
    assert_eq!(left.kind(), TreeEntryKind::File);
    assert_eq!(right.kind(), TreeEntryKind::File);
    assert_eq!(left.child(), right.child());
    assert_eq!(
        content
            .load(left.child())
            .expect("the shared file value is available"),
        b"hi\n"
    );

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("resume walks the duplicate tree content only once");
    assert!(sound, "{resumed:?}");
    assert_eq!(disposition_of(&resumed, "report"), "resolved");

    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    let build_activation = activations
        .iter()
        .find(|activation| activation.summon().as_str() == "build")
        .expect("the settled producer Activation remains recorded")
        .activation_id();
    let wakings = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    );
    assert_eq!(
        wakings
            .iter()
            .filter(|waking| waking.activation() == build_activation)
            .count(),
        1,
        "the settled producer is not replayed"
    );
    let report_wakings: Vec<_> = wakings
        .iter()
        .filter(|waking| waking.activation() == report_activation)
        .collect();
    assert_eq!(report_wakings.len(), 1, "the consumer runs once");
    assert_eq!(report_wakings[0].resolved_input_set(), input_set);
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        2,
        "resume admits one child continuation"
    );
}

fn resume_pinned_record_counts(project: &Path) -> (usize, usize, usize, usize) {
    (
        recorded(
            project,
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        )
        .len(),
        recorded(
            project,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .len(),
        recorded(project, RecordKind::Capture, CaptureRecord::decode).len(),
        recorded(project, RecordKind::Waking, giwri_engine::Waking::decode).len(),
    )
}

fn resume_registry_snapshot(project: &Path) -> Vec<giwri_store::RegisteredRecord> {
    let (content, index) = open_content_substrate(project, &DurabilityObservation::unobserved())
        .expect("the content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content,
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let mut admissions = registry
        .enumerate(None)
        .expect("the full admission snapshot reads");
    admissions.sort_by_key(|admission| admission.id().to_string());
    admissions
}

/// Schedule the interleaving between recovery's verified CAS read and resume's
/// second read of that same immutable admission with a gated remover thread.
/// Only this isolated fixture's selected object is removed.
fn assert_resume_refuses_a_post_recovery_missing_body(
    project: &Project,
    root: ExecutionContinuationId,
    target: RecordId,
    expected: &str,
) {
    let before = resume_registry_snapshot(project.path());
    let anchor = held(project.path());
    let config = crate::project_resolution::read_anchored_project(&anchor)
        .expect("the authentic project config reads");
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project.path(), &observation)
        .expect("the authentic content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        root,
        &giwri_store::Promised::nothing(),
    )
    .expect("recovery verifies the complete selected branch before damage");
    let admission = branch
        .selected_records()
        .iter()
        .find(|admission| admission.id() == target)
        .expect("the target body belongs to the recovered branch");
    let object = project
        .path()
        .join(
            giwri_domain::EnginePrivateRoot::giwri_state()
                .location()
                .as_str(),
        )
        .join("store/objects")
        .join(giwri_store::physical_identity(&admission.digest()).as_str());
    let gate = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let remover = scope.spawn(|| {
            gate.wait();
            fs::remove_file(&object)
        });
        // Recovery has completed before this release; joining acknowledges
        // that the other actor removed the body before resume rereads it.
        gate.wait();
        remover
            .join()
            .expect("the remover thread completes")
            .expect("the verified object becomes unavailable");
    });

    let Err(error) = super::resume::prepare_resume(
        content.as_ref(),
        branch,
        &config,
        project.path(),
        &mut Vec::new(),
    ) else {
        panic!("resume's second read must refuse the now-missing body");
    };
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains(expected), "{error}");
    drop(registry);
    drop(content);
    drop(index);
    assert_eq!(
        resume_registry_snapshot(project.path()),
        before,
        "refusal must not admit a continuation or other record"
    );
}

#[test]
fn resume_refuses_post_recovery_loss_of_each_reread_record_family() {
    let (attempt, attempt_root, _, prior_waking, _) = interrupted_attempt_observed_root();
    let result = recorded(
        attempt.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    )
    .into_iter()
    .find(|record| record.waking() == prior_waking)
    .expect("the authentic attempt has a WakingResult");
    assert_resume_refuses_a_post_recovery_missing_body(
        &attempt,
        attempt_root,
        result.id(),
        "cannot load selected record",
    );

    let (attempt, attempt_root, _, prior_waking, _) = interrupted_attempt_observed_root();
    let waking = recorded(
        attempt.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|record| record.waking() == prior_waking)
    .expect("the authentic attempt has a Waking");
    assert_resume_refuses_a_post_recovery_missing_body(
        &attempt,
        attempt_root,
        waking.id(),
        "cannot load Waking",
    );

    let (resolved, resolved_root, list_activation, _, _) =
        interrupted_collection_with_pending_report();
    let resolution = recorded(
        resolved.path(),
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .into_iter()
    .find(|record| record.activation() == list_activation)
    .expect("the authentic list has a selected resolution");
    assert_resume_refuses_a_post_recovery_missing_body(
        &resolved,
        resolved_root,
        resolution.id(),
        "cannot load ActivationResolution",
    );

    let (pending, pending_root, _, input_set, _) = interrupted_linear_before_report_waking();
    assert_resume_refuses_a_post_recovery_missing_body(
        &pending,
        pending_root,
        input_set,
        "cannot load ResolvedInputSet",
    );
}

fn copy_fixture_objects(source: &Path, target: &Path) {
    fs::create_dir_all(target).expect("the target object directory is created");
    for entry in fs::read_dir(source).expect("the source object directory reads") {
        let entry = entry.expect("the source object entry reads");
        let destination = target.join(entry.file_name());
        if entry.file_type().expect("the object type reads").is_dir() {
            copy_fixture_objects(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), destination).expect("the authentic object is copied");
        }
    }
}

/// Re-admit one authentic interrupted history in an isolated project while
/// replacing exactly one persisted body under its original record identity.
fn copied_history_with_record_damage(
    source: &Path,
    target: RecordId,
    damage: impl Fn(&mut serde_json::Value),
) -> Project {
    let copied = project();
    fs::copy(source.join("r.toml"), copied.path().join("r.toml"))
        .expect("the pinned ritual source is copied");
    let private_root = giwri_domain::EnginePrivateRoot::giwri_state();
    let private = private_root.location().as_str();
    copy_fixture_objects(
        &source.join(private).join("store/objects"),
        &copied.path().join(private).join("store/objects"),
    );

    let original = resume_registry_snapshot(source);
    let (source_content, _) = open_content_substrate(source, &DurabilityObservation::unobserved())
        .expect("the source substrate opens");
    let (content, index) =
        open_content_substrate(copied.path(), &DurabilityObservation::unobserved())
            .expect("the copied substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let mut transaction = registry.begin().expect("the copied registry begins");
    let mut damaged = false;
    for admission in original {
        let mut body = source_content
            .load(&admission.digest())
            .expect("the authentic admitted body reads");
        if admission.id() == target {
            let mut value: serde_json::Value =
                serde_json::from_slice(&body).expect("the authentic record is JSON");
            damage(&mut value);
            body = serde_json::to_vec(&value).expect("the damaged record remains JSON");
            damaged = true;
        }
        let preserved = content
            .preserve(admission.digest().domain(), &body)
            .expect("the copied body is preserved");
        transaction
            .admit(admission.id(), preserved)
            .expect("the copied admission is staged");
    }
    assert!(damaged, "the selected record was replaced");
    transaction
        .finalize()
        .expect("the copied history is admitted");
    copied
}

/// Re-admit an authentic history and add a second valid record body under a
/// fresh identity while keeping its semantic references unchanged.
fn copied_history_with_duplicate_record(source: &Path, target: RecordId) -> Project {
    copied_history_with_duplicate_record_mode(source, target, |_| {}, false)
}

fn copied_history_with_later_attempt_result(source: &Path, target: RecordId) -> Project {
    copied_history_with_duplicate_record_mode(source, target, |_| {}, true)
}

fn copied_history_with_duplicate_record_edit(
    source: &Path,
    target: RecordId,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Project {
    copied_history_with_duplicate_record_mode(source, target, edit, false)
}

#[expect(
    clippy::too_many_lines,
    reason = "this fixture copies the full registry and optionally adds a linked retry attempt"
)]
fn copied_history_with_duplicate_record_mode(
    source: &Path,
    target: RecordId,
    edit: impl FnOnce(&mut serde_json::Value),
    later_attempt: bool,
) -> Project {
    let copied = project();
    fs::copy(source.join("r.toml"), copied.path().join("r.toml"))
        .expect("the pinned ritual source is copied");
    let private_root = giwri_domain::EnginePrivateRoot::giwri_state();
    let private = private_root.location().as_str();
    copy_fixture_objects(
        &source.join(private).join("store/objects"),
        &copied.path().join(private).join("store/objects"),
    );

    let original = resume_registry_snapshot(source);
    let (source_content, _) = open_content_substrate(source, &DurabilityObservation::unobserved())
        .expect("the source substrate opens");
    let (content, index) =
        open_content_substrate(copied.path(), &DurabilityObservation::unobserved())
            .expect("the copied substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let mut transaction = registry.begin().expect("the copied registry begins");
    let target_admission = original
        .iter()
        .find(|admission| admission.id() == target)
        .expect("the duplicated record belongs to the source history");
    let target_digest = target_admission.digest();
    let mut duplicate_body = source_content
        .load(&target_digest)
        .expect("the duplicated body reads");
    let mut duplicate: serde_json::Value =
        serde_json::from_slice(&duplicate_body).expect("the duplicated record is JSON");
    let duplicate_id = RecordId::generate(target.kind());
    duplicate["id"] = serde_json::Value::String(duplicate_id.to_string());
    let additional_waking = if later_attempt {
        assert_eq!(target.kind(), RecordKind::WakingResult);
        let prior_waking = duplicate["waking"]
            .as_str()
            .expect("the WakingResult names its attempt")
            .to_owned();
        let prior_waking_admission = original
            .iter()
            .find(|admission| {
                admission.kind() == RecordKind::Waking
                    && source_content
                        .load(&admission.digest())
                        .ok()
                        .and_then(|bytes| giwri_engine::Waking::decode(&bytes).ok())
                        .is_some_and(|waking| waking.waking().to_string() == prior_waking)
            })
            .expect("the duplicated result's Waking belongs to the history");
        let mut waking_value: serde_json::Value = serde_json::from_slice(
            &source_content
                .load(&prior_waking_admission.digest())
                .expect("the prior Waking body reads"),
        )
        .expect("the prior Waking is JSON");
        let next_waking = giwri_domain::WakingId::generate();
        let next_waking_id = RecordId::generate(RecordKind::Waking);
        waking_value["id"] = serde_json::Value::String(next_waking_id.to_string());
        waking_value["waking"] = serde_json::Value::String(next_waking.to_string());
        waking_value["attempt_ordinal"] = serde_json::json!(1);
        waking_value["previous_waking"] = serde_json::Value::String(prior_waking);
        duplicate["waking"] = serde_json::Value::String(next_waking.to_string());
        Some((
            next_waking_id,
            serde_json::to_vec(&waking_value).expect("the later Waking remains JSON"),
        ))
    } else {
        None
    };
    edit(&mut duplicate);
    duplicate_body = serde_json::to_vec(&duplicate).expect("the duplicate remains JSON");

    for admission in original {
        let body = source_content
            .load(&admission.digest())
            .expect("the authentic admitted body reads");
        let preserved = content
            .preserve(admission.digest().domain(), &body)
            .expect("the copied body is preserved");
        transaction
            .admit(admission.id(), preserved)
            .expect("the copied admission is staged");
    }
    let duplicate_preserved = content
        .preserve(target_digest.domain(), &duplicate_body)
        .expect("the duplicate body is preserved");
    transaction
        .admit(duplicate_id, duplicate_preserved)
        .expect("the duplicate admission is staged");
    if let Some((waking_id, waking_body)) = additional_waking {
        let preserved = content
            .preserve(giwri_engine::Waking::DOMAIN, &waking_body)
            .expect("the later Waking body is preserved");
        transaction
            .admit(waking_id, preserved)
            .expect("the later Waking admission is staged");
    }
    transaction
        .finalize()
        .expect("the copied history and duplicate are admitted");
    copied
}

fn admit_test_child_continuation(
    project: &Project,
    parent: ExecutionContinuationId,
    child: RecordId,
) -> ExecutionContinuationId {
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the copied substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        parent,
        &giwri_store::Promised::nothing(),
    )
    .expect("the copied parent branch reconstructs");
    let frontier = branch
        .segments()
        .last()
        .map_or_else(Vec::new, |segment| segment.record_ids().to_vec());
    let parent_record = RecordId::new(RecordKind::ExecutionContinuation, parent.as_uuid())
        .expect("the parent identity is a continuation record");
    let child_record = ExecutionContinuationRecord::child(
        child,
        branch.graph_instance_record().id(),
        parent_record,
        frontier,
    )
    .expect("the child cut names the parent's direct segment");
    giwri_engine::admit_execution_continuation(&content, &registry, &child_record)
        .expect("the test child continuation is admitted");
    ExecutionContinuationId::from_uuid(child.as_uuid())
        .expect("the child identity is a typed continuation")
}

#[test]
fn resume_refuses_duplicate_selected_waking_results_at_one_attempt() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let build = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the settled producer Activation is recorded")
    .activation_id();
    let result = recorded(
        source.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    )
    .into_iter()
    .find(|result| result.activation() == build)
    .expect("the settled producer has a WakingResult");
    let copied = copied_history_with_duplicate_record(source.path(), result.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses ambiguous same-attempt terminal facts");
    assert!(
        error
            .to_string()
            .contains("multiple selected WakingResults at attempt"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_orders_multiple_selected_waking_results_by_attempt_ordinal() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let build = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the settled producer Activation is recorded")
    .activation_id();
    let result = recorded(
        source.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    )
    .into_iter()
    .find(|result| result.activation() == build)
    .expect("the settled producer has a WakingResult");
    let copied = copied_history_with_later_attempt_result(source.path(), result.id());

    let (resumed, sound) =
        run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
            .expect("resume retains the highest ordinal among known attempts");
    assert!(sound, "the pending consumer completes: {resumed:?}");
    assert!(
        resumed
            .resume
            .as_ref()
            .is_some_and(|report| !report.no_work)
    );
}

#[test]
fn resume_refuses_a_waking_linked_to_another_activations_input_set() {
    let (source, root, report_activation, _, _) = interrupted_linear_before_report_waking();
    let build_waking = recorded(
        source.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.summon().as_str() == "build")
    .expect("the settled producer has a Waking");
    let copied =
        copied_history_with_duplicate_record_edit(source.path(), build_waking.id(), |record| {
            record["waking"] =
                serde_json::Value::String(giwri_domain::WakingId::generate().to_string());
            record["activation"] = serde_json::Value::String(report_activation.to_string());
            record["summon"] = serde_json::Value::String("report".to_owned());
        });
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses an attempt whose immutable input set belongs elsewhere");
    assert!(
        error
            .to_string()
            .contains("disagrees with its resolved-input set"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_duplicate_selected_activations_for_one_summon() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let activation = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the producer Activation is recorded");
    let copied = copied_history_with_duplicate_record(source.path(), activation.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses two Activations for one Summon");
    assert!(
        error
            .to_string()
            .contains("multiple Activations for Summon 'build'"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_duplicate_selected_resolutions_for_one_activation() {
    let (source, root, list_activation, _, _) = interrupted_collection_with_pending_report();
    let resolution = recorded(
        source.path(),
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .into_iter()
    .find(|resolution| resolution.activation() == list_activation)
    .expect("the settled collection Activation has a resolution");
    let copied = copied_history_with_duplicate_record(source.path(), resolution.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses duplicate selected resolution facts");
    assert!(
        error
            .to_string()
            .contains("has multiple selected resolutions"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_contradictory_pre_waking_input_sets_for_one_activation() {
    let (source, root, report_activation, input_set, _) = interrupted_linear_before_report_waking();
    let child_record = RecordId::generate(RecordKind::ExecutionContinuation);
    let child_id = ExecutionContinuationId::from_uuid(child_record.as_uuid())
        .expect("the child identity is a typed continuation");
    let copied = copied_history_with_duplicate_record_edit(source.path(), input_set, |record| {
        record["inputs"] = serde_json::json!([]);
        record["continuation"] = serde_json::Value::String(child_id.to_string());
    });
    let child_id = admit_test_child_continuation(&copied, root, child_record);
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), child_id, &[], None, &mut Vec::new())
        .expect_err("resume refuses contradictory input snapshots before retry");
    assert!(
        error.to_string().contains(&format!(
            "Activation {report_activation} has contradictory pre-Waking"
        )),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn a_side_branch_process_overlaps_the_next_recurrent_activation() {
    let project = project();
    let review2_started = project.path().join("review2-started");
    let report1_started = project.path().join("report1-started");
    let overlap = project.path().join("side-branch-overlapped-review2");
    let review_script = format!(
        "if test \"$ROUND\" = 2; then touch '{}'; for attempt in $(seq 1 300); do if test -e '{}'; then exit 0; fi; sleep 0.01; done; exit 1; fi\nexit 0",
        review2_started.display(),
        overlap.display(),
    );
    let report_script = format!(
        "if test \"$ROUND\" = 1; then touch '{}'; for attempt in $(seq 1 300); do if test -e '{}'; then touch '{}'; exit 0; fi; sleep 0.01; done; exit 1; fi\nexit 0",
        report1_started.display(),
        review2_started.display(),
        overlap.display(),
    );
    let command = |script: &str| {
        format!(
            "command = [\"sh\", \"-c\", {}]\n",
            toml::Value::String(script.to_owned())
        )
    };
    let ritual = format!(
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"side-overlap\"\nentries = [\"review\"]\n\n",
            "[ritual.argument.rounds]\nkind = \"json\"\n",
            "shape = {{ type = \"integer\", min = 1, max = 2 }}\ndefault = 2\n\n",
            "[ritual.summon.review]\n{}",
            "input = [{{ from = \"visit.number\", env = \"ROUND\" }}]\n",
            "max_visits = {{ from = \"invocation.rounds\" }}\npolicy.resolved = [\"check\"]\n\n",
            "[ritual.summon.check]\ncommand = [\"true\"]\n",
            "input = [{{ from = \"visit.number\", env = \"ROUND\" }}]\n",
            "policy.resolved = [\"review\", \"report\"]\n\n",
            "[ritual.summon.report]\n{}",
            "input = [{{ from = \"visit.number\", env = \"ROUND\" }}]\n",
        ),
        command(&review_script),
        command(&report_script),
    );
    let (payload, _) = awaken(&project, &ritual);

    assert!(
        overlap.is_file(),
        "the first-visit report and second-visit review ran concurrently: {payload:?}"
    );
    assert!(
        payload.outcome.is_some(),
        "the run reports an outcome: {payload:?}"
    );
}

#[test]
fn resumed_execution_maps_workspace_failure_before_child_admission() {
    let (project, root, _, _, _) = interrupted_linear_before_report_waking();
    let before = resume_pinned_record_counts(project.path());
    let anchored = held(project.path());
    let config = crate::project_resolution::read_anchored_project(&anchored)
        .expect("the current project configuration reads");
    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(project.path(), &observation).expect("the substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root,
        &giwri_store::Promised::nothing(),
    )
    .expect("the interrupted branch reconstructs");
    let mut warnings = Vec::new();
    let prepared =
        super::resume::prepare_resume(&content, branch, &config, project.path(), &mut warnings)
            .expect("pending work prepares");
    let secrets = super::secret_source(&[]).expect("there are no requested secrets");
    let environment = super::resume::ResumeEnvironment {
        anchored: &anchored,
        project_root: project.path(),
        content: &content,
        registry: &registry,
        parent: super::resume::continuation_record_id(root),
        secrets: &secrets,
        max_in_flight: 1,
    };
    let mut create_workspace = |_: giwri_domain::ExecutorInstanceId,
                                project_root: &std::path::Path| {
        super::resume::map_resume_workspace(
            Err(std::io::Error::other(
                "injected temporary-directory refusal",
            )),
            project_root,
        )
    };
    let mut select_linux = super::select_sandbox;
    let error = super::resume::execute_resumed_branch_with(
        environment,
        prepared,
        None,
        &mut warnings,
        &mut create_workspace,
        &mut select_linux,
    )
    .expect_err("a workspace refusal stops before creating a child continuation");
    assert!(
        error.to_string().contains("cannot create workspace"),
        "{error}"
    );
    drop(registry);
    drop(content);
    drop(index);
    drop(anchored);
    assert_eq!(resume_pinned_record_counts(project.path()), before);
}

#[test]
fn resumed_execution_maps_sandbox_failure_before_child_admission() {
    let (project, root, _, _, _) = interrupted_linear_before_report_waking();
    let before = resume_pinned_record_counts(project.path());
    let anchored = held(project.path());
    let config = crate::project_resolution::read_anchored_project(&anchored)
        .expect("the current project configuration reads");
    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(project.path(), &observation).expect("the substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root,
        &giwri_store::Promised::nothing(),
    )
    .expect("the interrupted branch reconstructs");
    let mut warnings = Vec::new();
    let mut prepared =
        super::resume::prepare_resume(&content, branch, &config, project.path(), &mut warnings)
            .expect("pending work prepares");
    prepared.sandbox_kind = giwri_sandbox::SandboxKind::LinuxNamespaces;
    let secrets = super::secret_source(&[]).expect("there are no requested secrets");
    let environment = super::resume::ResumeEnvironment {
        anchored: &anchored,
        project_root: project.path(),
        content: &content,
        registry: &registry,
        parent: super::resume::continuation_record_id(root),
        secrets: &secrets,
        max_in_flight: 1,
    };
    let mut create_workspace = |_: giwri_domain::ExecutorInstanceId,
                                project_root: &std::path::Path| {
        super::resume::map_resume_workspace(TempDir::new(), project_root)
    };
    let mut select_linux =
        |unsandboxed: bool, _: &std::path::Path, _: &mut Vec<giwri_protocol::MachineWarning>| {
            assert!(!unsandboxed, "resume requires the pinned Linux sandbox");
            Err(super::graph_instance_admission_error(
                project.path(),
                "injected sandbox selection refusal".to_owned(),
            ))
        };
    let error = super::resume::execute_resumed_branch_with(
        environment,
        prepared,
        None,
        &mut warnings,
        &mut create_workspace,
        &mut select_linux,
    )
    .expect_err("a sandbox refusal stops before creating a child continuation");
    assert!(
        error
            .to_string()
            .contains("injected sandbox selection refusal"),
        "{error}"
    );
    drop(registry);
    drop(content);
    drop(index);
    drop(anchored);
    assert_eq!(resume_pinned_record_counts(project.path()), before);
}

#[test]
fn resume_refuses_malformed_or_undeclared_slots_in_a_persisted_resolution() {
    let (source, root, resolved_activation, _, _) = interrupted_collection_with_pending_report();
    let resolution = recorded(
        source.path(),
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .into_iter()
    .find(|facts| facts.activation() == resolved_activation)
    .expect("the settled list has an admitted resolution");
    for malformed in [true, false] {
        let copied = copied_history_with_record_damage(source.path(), resolution.id(), |record| {
            let slots = record["slot"]
                .as_object_mut()
                .expect("the authentic resolution has a slot object");
            let (_, value) = slots
                .iter()
                .next()
                .expect("the authentic list resolution has a slot");
            let value = value.clone();
            slots.clear();
            if malformed {
                slots.insert("items".to_owned(), serde_json::json!("not-a-digest"));
            } else {
                slots.insert("undeclared".to_owned(), value);
            }
        });
        let before = resume_registry_snapshot(copied.path());
        let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
            .expect_err("resume refuses the damaged selected resolution");
        let expected = if malformed {
            "cannot decode resolution values"
        } else {
            "names undeclared slot"
        };
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(resume_registry_snapshot(copied.path()), before);
    }
}

#[test]
fn resume_refuses_a_persisted_admission_capture_without_its_pinned_grant() {
    let source = project();
    let path = write_ritual(source.path(), LINEAR);
    assert!(
        run(source.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    let root = recorded(
        source.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the authentic run has a root");
    let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root identity is typed");
    let instance = recorded(
        source.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    )
    .into_iter()
    .find(|instance| instance.id() == root.graph_instance())
    .expect("the root names its admitted GraphInstance");

    for (member, expected) in [
        ("include", "predates recorded include authority"),
        ("reserved", "predates recorded reserved paths"),
    ] {
        let copied = copied_history_with_record_damage(
            source.path(),
            instance.admission_capture(),
            |record| {
                record["source"]
                    .as_object_mut()
                    .expect("the authentic Capture source is an object")
                    .remove(member);
            },
        );
        let before = resume_registry_snapshot(copied.path());
        let error = run_resume_anchored(&held(copied.path()), root_id, &[], None, &mut Vec::new())
            .expect_err("resume refuses to infer a missing Capture grant");
        assert!(error.to_string().contains(expected), "{error}");
        assert_eq!(resume_registry_snapshot(copied.path()), before);
    }
}

#[test]
fn resume_refuses_an_activation_that_contradicts_its_claimed_edge() {
    let (source, root, report_activation, _, _) = interrupted_linear_before_report_waking();
    let activation = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|record| record.activation_id() == report_activation)
    .expect("the pending report has an admitted Activation");
    let copied = copied_history_with_record_damage(source.path(), activation.id(), |record| {
        record["summon"] = serde_json::json!("undeclared");
    });
    let before = resume_registry_snapshot(copied.path());
    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses an Activation that contradicts its claimed edge");
    assert!(
        error
            .to_string()
            .contains("does not match claimed EdgeObligation"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_pending_work_that_reaches_a_collection_input() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"collection-input\"\nentries = [\"list\"]\n\n",
        "[ritual.summon.list]\ncommand = [\"true\"]\n",
        "slots.items = { stream = \"stdout\", limit = \"1MiB\", kind = \"collection\" }\n",
        "policy.resolved = [\"report\"]\n\n",
        "[ritual.summon.report]\ncommand = [\"true\"]\n",
        "input = [{ from = \"list.items\", target = \"/in/\", access = \"read\" }]\n",
    );
    for nth in 1..32 {
        let project = project();
        let path = write_ritual(project.path(), ritual);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        if run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        )
        .is_ok()
        {
            continue;
        }
        let roots = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let [root] = roots.as_slice() else {
            continue;
        };
        if !recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        )
        .is_empty()
        {
            continue;
        }
        let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
            .expect("the authentic root has a typed identity");
        let before = resume_registry_snapshot(project.path());
        let error = run_resume_anchored(&held(project.path()), root_id, &[], None, &mut Vec::new())
            .expect_err("resume preflight refuses an unsupported collection input");
        assert!(
            error
                .to_string()
                .contains("unsupported collection input list.items"),
            "{error}"
        );
        assert_eq!(resume_registry_snapshot(project.path()), before);
        return;
    }
    panic!("a failpoint must leave the authentic root before its first Activation");
}

#[test]
fn resume_refuses_a_persisted_retry_ordinal_that_cannot_advance() {
    let (source, root, _, waking, _) = interrupted_attempt_observed_root();
    let waking_record = recorded(
        source.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|record| record.waking() == waking)
    .expect("the attempted Waking is durably admitted");
    let copied = copied_history_with_record_damage(source.path(), waking_record.id(), |record| {
        record["attempt_ordinal"] = serde_json::json!(u32::MAX);
        // A nonzero persisted ordinal requires a predecessor in Waking's
        // canonical shape. This deliberately corrupt storage is not asserted
        // to be an authentic execution sequence.
        record["previous_waking"] = serde_json::json!(waking.to_string());
    });
    let before = resume_registry_snapshot(copied.path());
    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses to wrap a persisted retry ordinal");
    assert!(
        error.to_string().contains("retry ordinal exhausted"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

/// Admit a canonical but semantically inconsistent pair through the durable
/// store, so resume meets the damaged history at its ordinary read boundary.
fn admit_corrupt_graph_root(
    project: &Path,
    original: &GraphInstanceRecord,
    capture: &CaptureRecord,
    configuration: ContentDigest,
    definition: ContentDigest,
    executor_profile: &str,
) -> ExecutionContinuationId {
    let instance = GraphInstanceRecord::new(
        giwri_domain::RecordId::generate(RecordKind::GraphInstance),
        definition,
        original.normalized_ritual(),
        original.normalized_fault_overlay(),
        original.normalized_run_metadata(),
        original.elaborated_graph(),
        configuration,
        capture.id(),
        capture.tree(),
        original.source().clone(),
        original.started_at(),
        executor_profile,
        original.giwri_version(),
        original.ritual_revision(),
    )
    .expect("the damaged association remains a canonical GraphInstance");
    let root = ExecutionContinuationRecord::root(
        giwri_domain::RecordId::generate(RecordKind::ExecutionContinuation),
        instance.id(),
    )
    .expect("the new root is well formed");
    let (content, index) = open_content_substrate(project, &DurabilityObservation::unobserved())
        .expect("the content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let invocation = content
        .load(&configuration)
        .ok()
        .and_then(|bytes| EffectiveConfigurationSnapshot::decode(&bytes).ok())
        .filter(|effective| effective.arguments().is_some())
        .map(|effective| {
            giwri_engine::InvocationValuesRecord::new(
                giwri_domain::RecordId::generate(RecordKind::InvocationValues),
                &instance,
                &root,
                &effective,
            )
            .expect("typed fixture configuration gets a matching invocation fact")
        });
    let graph_body = content
        .preserve(GraphInstanceRecord::DOMAIN, &instance.to_canonical_bytes())
        .expect("the GraphInstance body is preserved");
    let root_body = content
        .preserve(
            ExecutionContinuationRecord::DOMAIN,
            &root.to_canonical_bytes(),
        )
        .expect("the root body is preserved");
    let mut transaction = registry.begin().expect("the registry begins");
    transaction
        .admit(instance.id(), graph_body)
        .expect("GraphInstance admitted");
    transaction
        .admit(root.id(), root_body)
        .expect("root admitted");
    if let Some(invocation) = invocation {
        let invocation_body = content
            .preserve(
                giwri_engine::InvocationValuesRecord::DOMAIN,
                &invocation.to_canonical_bytes(),
            )
            .expect("the InvocationValues body is preserved");
        transaction
            .admit(invocation.id(), invocation_body)
            .expect("InvocationValues admitted");
    }
    transaction
        .finalize()
        .expect("the pair becomes authoritative");
    ExecutionContinuationId::from_uuid(root.id().as_uuid()).expect("the root ID is typed")
}

#[test]
fn resume_refuses_a_persisted_graph_instance_linked_to_a_direct_capture() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    assert!(
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    crate::capture_command::run(false, project.path(), &mut Vec::new())
        .expect("a standalone Capture is admitted");
    let original = recorded(
        project.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    )
    .pop()
    .expect("the completed run has a GraphInstance");
    let direct = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .find(|capture| {
            matches!(
                capture.authority().invocation(),
                InvocationCause::Direct { .. }
            )
        })
        .expect("the standalone Capture has a direct cause");
    let corrupt_root = admit_corrupt_graph_root(
        project.path(),
        &original,
        &direct,
        original.effective_configuration(),
        original.definition_text(),
        original.executor_profile(),
    );
    let before = resume_registry_snapshot(project.path());
    let error = run_resume_anchored(
        &held(project.path()),
        corrupt_root,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect_err("a direct Capture cannot authorize instance admission");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("valid instance-admission Capture"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(project.path()), before);
}

#[test]
fn resume_refuses_definition_text_that_does_not_match_the_pinned_graph_identity() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    assert!(
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    let original = recorded(
        project.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    )
    .pop()
    .expect("the completed run has a GraphInstance");
    let admission = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .find(|capture| capture.id() == original.admission_capture())
        .expect("the original admission Capture is recorded");
    let alternate_text = LINEAR.replace("echo hi", "echo changed");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the content substrate opens");
    let alternate_definition = content
        .preserve(
            giwri_domain::DigestDomain::DefinitionText,
            alternate_text.as_bytes(),
        )
        .expect("the alternate definition is preserved");
    drop(content);
    drop(index);
    let root = admit_corrupt_graph_root(
        project.path(),
        &original,
        &admission,
        original.effective_configuration(),
        alternate_definition.digest(),
        original.executor_profile(),
    );

    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("the pinned text cannot be substituted for a different graph identity");

    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("does not reproduce the GraphInstance's recorded identity"),
        "{error}"
    );
}

#[test]
fn pinned_automatic_entry_selection_refuses_ambiguous_or_inconsistent_history() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let digest = |domain| giwri_domain::ContentDigest::compute(domain, b"selection fixture");
    let graph_with_two_entries = crate::document_loading::load_text(
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\n",
            "default-runtime = \"local\"\nname = \"selection\"\n",
            "entries = [\"first\", \"second\"]\n\n",
            "[ritual.summon.first]\ncommand = [\"true\"]\n\n",
            "[ritual.summon.second]\ncommand = [\"true\"]\n",
        )
        .to_owned(),
    )
    .expect("the multi-entry Ritual is valid");
    let single_entry_graph = crate::document_loading::load_text(LINEAR.to_owned())
        .expect("the single-entry Ritual is valid");

    for (entries, graph, expected) in [
        (
            Vec::new(),
            &graph_with_two_entries.graph,
            "pinned automatic selection requires one entry",
        ),
        (
            vec![Name::new("not_the_automatic_entry").unwrap()],
            &single_entry_graph.graph,
            "does not reproduce the selected entries",
        ),
    ] {
        let configuration = EffectiveConfigurationSnapshot::new(
            &entries,
            giwri_engine::EntrySelectionSource::AutomaticSoleEntry,
        );
        content
            .preserve(
                giwri_domain::DigestDomain::EffectiveConfiguration,
                configuration.canonical_bytes(),
            )
            .expect("the pinned configuration is preserved");
        let instance = GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            digest(giwri_domain::DigestDomain::DefinitionText),
            digest(giwri_domain::DigestDomain::NormalizedDefinition),
            None,
            None,
            digest(giwri_domain::DigestDomain::ElaboratedGraph),
            configuration.digest(),
            RecordId::generate(RecordKind::Capture),
            digest(giwri_domain::DigestDomain::Tree),
            GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from(
                "/fixture/ritual.toml",
            )),
            giwri_domain::ObservationTimestamp::new(1, giwri_domain::ClockQuality::Unknown),
            "fixture-executor",
            "0.1.0",
            None,
        )
        .expect("the synthetic root pins typed identities");

        let error =
            super::resume::load_pinned_selection(&content, &instance, graph, project.path())
                .expect_err("the stored automatic selection cannot be replayed against this graph");

        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn resume_pinned_selection_refuses_unavailable_or_malformed_configuration_values() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let graph = crate::document_loading::load_text(LINEAR.to_owned())
        .expect("the single-entry Ritual is valid")
        .graph;
    let digest = |domain| giwri_domain::ContentDigest::compute(domain, b"pinned selection fixture");
    let instance = |effective_configuration| {
        GraphInstanceRecord::new(
            RecordId::generate(RecordKind::GraphInstance),
            digest(giwri_domain::DigestDomain::DefinitionText),
            digest(giwri_domain::DigestDomain::NormalizedDefinition),
            None,
            None,
            digest(giwri_domain::DigestDomain::ElaboratedGraph),
            effective_configuration,
            RecordId::generate(RecordKind::Capture),
            digest(giwri_domain::DigestDomain::Tree),
            GraphInstanceSource::ExternalLocalPath(std::path::PathBuf::from(
                "/fixture/ritual.toml",
            )),
            giwri_domain::ObservationTimestamp::new(1, giwri_domain::ClockQuality::Unknown),
            "fixture-executor",
            "0.1.0",
            None,
        )
        .expect("the synthetic instance pins valid typed identities")
    };

    let missing_configuration = digest(giwri_domain::DigestDomain::EffectiveConfiguration);
    let error = super::resume::load_pinned_selection(
        &content,
        &instance(missing_configuration),
        &graph,
        project.path(),
    )
    .expect_err("the selected GraphInstance's pinned configuration must be present");
    assert!(error.to_string().contains("no preserved value"), "{error}");

    let malformed_configuration = content
        .preserve(
            giwri_domain::DigestDomain::EffectiveConfiguration,
            b"not an effective configuration",
        )
        .expect("the malformed fixture bytes are preserved under their digest");
    let error = super::resume::load_pinned_selection(
        &content,
        &instance(malformed_configuration.digest()),
        &graph,
        project.path(),
    )
    .expect_err("a digest-valid but malformed selection is refused");
    assert!(error.to_string().contains("not canonical JSON"), "{error}");

    let argument = Name::new("tier").expect("the invocation name is valid");
    let declarations = BTreeMap::from([(
        argument.clone(),
        giwri_engine::ArgumentDeclaration::new(None, None)
            .expect("the argument declaration is valid"),
    )]);
    let pinned = BTreeMap::from([(
        argument,
        (
            giwri_engine::InvocationValueOrigin::Provided,
            CanonicalJson::string("high"),
        ),
    )]);
    let values = giwri_engine::InvocationValues::from_pinned(&declarations, &pinned)
        .expect("the invocation value is valid");
    let configuration = EffectiveConfigurationSnapshot::with_invocation_values(
        &[Name::new("build").unwrap()],
        giwri_engine::EntrySelectionSource::Explicit,
        &values,
    );
    let configuration = content
        .preserve(
            giwri_domain::DigestDomain::EffectiveConfiguration,
            configuration.canonical_bytes(),
        )
        .expect("the configuration is preserved but its JSON value is not");
    let error = super::resume::load_pinned_selection(
        &content,
        &instance(configuration.digest()),
        &graph,
        project.path(),
    )
    .expect_err("resume validates invocation value content before selecting entries");
    assert!(error.to_string().contains("required JSON value"), "{error}");
}

#[test]
fn resume_resolution_restore_validates_slot_names_domains_and_legacy_ownership() {
    let project = project();
    let content = giwri_store::ContentStore::new(
        giwri_store::LocalObjectStore::create(project.path()).expect("the fixture store opens"),
    );
    let graph = crate::document_loading::load_text(LINEAR.to_owned())
        .expect("the single-entry Ritual is valid")
        .graph;
    let build = Name::new("build").expect("the Summon name is valid");
    let artifacts = Name::new("artifacts").expect("the slot name is valid");

    let unknown_resolution = ActivationResolution::new(
        RecordId::generate(RecordKind::ActivationResolution),
        ActivationId::generate(),
        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
        Vec::new(),
    );
    let unknown_bytes = unknown_resolution.to_canonical_bytes();
    let unknown_facts = giwri_engine::ActivationResolutionFacts::decode(&unknown_bytes)
        .expect("the empty resolution fact is canonical");
    let unknown = Name::new("missing").expect("the unknown Summon name is valid");
    let unknown_error = super::resume::restore_activation_resolution(
        &content,
        &graph,
        &unknown,
        unknown_facts,
        &unknown_bytes,
    )
    .expect_err("a resolution cannot be projected onto an unknown Summon");
    assert!(
        unknown_error.contains("unknown resolved Summon"),
        "{unknown_error}"
    );
    let file_value = giwri_domain::ContentDigest::compute(
        giwri_domain::DigestDomain::FileContent,
        b"wrong value family",
    );

    let cases = [
        (
            vec![giwri_engine::SlotCandidate::new(
                Name::new("undeclared").unwrap(),
                SlotKind::File,
                file_value,
            )],
            "names undeclared slot",
        ),
        (
            vec![giwri_engine::SlotCandidate::new(
                artifacts.clone(),
                SlotKind::File,
                file_value,
            )],
            "expected tree",
        ),
        (Vec::new(), "has 0 values"),
    ];
    for (slots, expected) in cases {
        let record = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            ActivationId::generate(),
            giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
            slots,
        );
        let bytes = record.to_canonical_bytes();
        let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes)
            .expect("the mismatched resolution remains canonically encoded");

        let error =
            super::resume::restore_activation_resolution(&content, &graph, &build, facts, &bytes)
                .expect_err("a resolution inconsistent with the pinned slot contract is refused");

        assert!(error.contains(expected), "{error}");
    }

    let tree = content
        .preserve_tree(&giwri_domain::TreeRecord::new([]).unwrap(), &[])
        .expect("the legacy result tree is preserved");
    let legacy = ActivationResolution::new(
        RecordId::generate(RecordKind::ActivationResolution),
        ActivationId::generate(),
        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
        vec![giwri_engine::SlotCandidate::new(
            artifacts.clone(),
            SlotKind::Tree,
            tree.digest(),
        )],
    );
    let bytes = legacy.to_canonical_bytes();
    let facts = giwri_engine::ActivationResolutionFacts::decode(&bytes)
        .expect("the legacy resolution facts decode");
    let restored =
        super::resume::restore_activation_resolution(&content, &graph, &build, facts, &bytes)
            .expect("legacy resolution ownership is preserved as absent");

    assert_eq!(restored.continuation(), None);
    assert_eq!(restored.value(&artifacts), Some(tree.digest()));
}

#[test]
fn resume_projection_rehydrates_a_pending_linear_branch_from_its_records() {
    let (project, root, report_activation, input_set, _) =
        interrupted_linear_before_report_waking();
    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(project.path(), &observation).expect("the content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root,
        &giwri_store::Promised::nothing(),
    )
    .expect("the interrupted branch reconstructs");
    let graph = crate::document_loading::load_text(LINEAR.to_owned())
        .expect("the pinned Ritual is valid")
        .graph;
    let (_, selected) = super::resume::load_pinned_selection(
        &content,
        branch.graph_instance_record(),
        &graph,
        project.path(),
    )
    .expect("the pinned automatic entry selection rehydrates");

    let (projection, has_work) = super::resume::project_resumable_branch(
        &branch,
        &content,
        &graph,
        &selected,
        project.path(),
    )
    .expect("the selected branch's scheduler and execution facts rehydrate");

    assert!(has_work, "the report consumer is still pending");
    assert!(
        projection
            .resolutions
            .contains_key(&Name::new("build").unwrap())
    );
    assert_eq!(
        projection.prior_inputs[&report_activation].id(),
        input_set,
        "the consumer's pre-Waking input set is restored from its selected lineage"
    );
}

#[test]
fn an_interrupted_branch_report_keeps_its_unresolved_consumer_open() {
    let (project, root, _, _, _) = interrupted_linear_before_report_waking();
    let observation = DurabilityObservation::unobserved();
    let (content, index) =
        open_content_substrate(project.path(), &observation).expect("the substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root,
        &giwri_store::Promised::nothing(),
    )
    .expect("the interrupted branch reconstructs");

    let report = super::report::outcome_report(&branch);

    assert_eq!(report.frontier, super::report::OutcomeFrontier::Open);
    assert!(
        report.pending > 0,
        "the unresolved report consumer remains live"
    );
    assert!(report.success_fraction.is_none());
    let aggregate = super::report::OutcomeReport::from_branches(std::slice::from_ref(&branch));
    assert_eq!(aggregate.frontier, report.frontier);
    assert_eq!(aggregate.pending, report.pending);
    let unresolved: Vec<_> = branch
        .frontier()
        .unresolved()
        .map(giwri_engine::ActivationFrontier::activation)
        .collect();
    assert_eq!(branch.frontier().resume().activations(), unresolved);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the fail-closed projection cases share one costly recovered-branch fixture"
)]
fn resume_projection_helpers_refuse_facts_outside_the_selected_branch() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    assert!(
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the completed run has a root continuation");
    let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root identity is typed");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root_id,
        &giwri_store::Promised::nothing(),
    )
    .expect("the completed GraphInstance branch reconstructs");
    let graph = crate::document_loading::load_text(LINEAR.to_owned())
        .expect("the pinned Ritual is valid")
        .graph;
    let facts = super::resume::BranchResumeFacts {
        wakings: std::collections::BTreeMap::new(),
        resolutions: std::collections::BTreeMap::new(),
        input_sets: std::collections::BTreeMap::new(),
    };
    let projection_context = super::resume::ResumeProjectionContext {
        content: &content,
        branch: &branch,
        graph: &graph,
        facts: &facts,
    };
    let summon = Name::new("build").expect("the Summon name is valid");
    let activation = ActivationId::generate();
    let missing_record = RecordId::generate(RecordKind::Activation);

    let mut no_input_projection = super::resume::ResumeProjection::default();
    super::resume::restore_frontier_state(
        &projection_context,
        activation,
        &summon,
        &graph.ritual().summons[&summon],
        &giwri_engine::FrontierState::NoAttemptAuthorized,
        &mut no_input_projection,
    )
    .expect("an Activation without prior input evidence needs no restoration");
    assert!(no_input_projection.prior_inputs.is_empty());

    let body_error = super::resume::branch_record_body(&content, &branch, missing_record)
        .expect_err("a requested identity must belong to the selected branch");
    assert!(
        body_error.contains("missing required record"),
        "{body_error}"
    );

    let retry_error = super::resume::restore_retry_state(
        &projection_context,
        activation,
        &summon,
        giwri_domain::WakingId::generate(),
        None,
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("an unresolved Activation cannot borrow a missing Waking");
    assert!(retry_error.contains("is missing Waking"), "{retry_error}");

    let summon_definition = &graph.ritual().summons[&summon];
    let resolution_error = super::resume::restore_resolution_state(
        &projection_context,
        activation,
        &summon,
        summon_definition,
        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("a resolved state must carry its selected resolution");
    assert!(
        resolution_error.contains("has no selected resolution"),
        "{resolution_error}"
    );

    let capture_error = super::resume::restore_boundary_capture(
        &projection_context,
        activation,
        &summon,
        summon_definition,
        RecordId::generate(RecordKind::Capture),
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("an ordinary Summon cannot claim a boundary Capture frontier");
    assert!(
        capture_error.contains("non-Capture Activation"),
        "{capture_error}"
    );

    let input_set = branch
        .selected_records()
        .iter()
        .find(|record| record.kind() == RecordKind::ResolvedInputSet)
        .expect("the completed Waking names a recorded input set");
    let input_bytes = super::resume::branch_record_body(&content, &branch, input_set.id())
        .expect("the selected input-set body is available");
    let decoded_inputs = giwri_engine::ResolvedInputSet::decode(&input_bytes)
        .expect("the selected input set decodes");
    let foreign = decoded_inputs
        .clone()
        .in_continuation(ExecutionContinuationId::generate());
    let input_error = super::resume::restore_pre_waking_inputs(
        &content,
        &branch,
        decoded_inputs.activation(),
        &[foreign],
        &mut std::collections::BTreeMap::new(),
    )
    .expect_err("input evidence owned outside this branch cannot be restored");
    assert!(
        input_error.contains("outside the selected continuation lineage"),
        "{input_error}"
    );

    let repeated_latest = super::resume::restore_pre_waking_inputs(
        &content,
        &branch,
        decoded_inputs.activation(),
        &[decoded_inputs.clone(), decoded_inputs.clone()],
        &mut std::collections::BTreeMap::new(),
    )
    .expect_err("two input sets at one latest continuation cannot be selected arbitrarily");
    assert!(
        repeated_latest.contains("multiple selected ResolvedInputSets"),
        "{repeated_latest}"
    );

    let mut projected_inputs = std::collections::BTreeMap::new();
    super::resume::restore_pre_waking_inputs(
        &content,
        &branch,
        decoded_inputs.activation(),
        std::slice::from_ref(&decoded_inputs),
        &mut projected_inputs,
    )
    .expect("the selected input set projects once");
    let repeated_projection = super::resume::restore_pre_waking_inputs(
        &content,
        &branch,
        decoded_inputs.activation(),
        std::slice::from_ref(&decoded_inputs),
        &mut projected_inputs,
    )
    .expect_err("one Activation cannot be restored twice into the scheduler inputs");
    assert!(
        repeated_projection.contains("more than one restored input set"),
        "{repeated_projection}"
    );

    let waking_record = branch
        .selected_records()
        .iter()
        .find(|record| record.kind() == RecordKind::Waking)
        .expect("the completed branch has a Waking");
    let waking_bytes = super::resume::branch_record_body(&content, &branch, waking_record.id())
        .expect("the selected Waking body is available");
    let waking = giwri_engine::Waking::decode(&waking_bytes).expect("the selected Waking decodes");
    let retry_facts = super::resume::BranchResumeFacts {
        wakings: std::collections::BTreeMap::from([(waking.waking(), waking.clone())]),
        resolutions: std::collections::BTreeMap::new(),
        input_sets: std::collections::BTreeMap::new(),
    };
    let retry_context = super::resume::ResumeProjectionContext {
        content: &content,
        branch: &branch,
        graph: &graph,
        facts: &retry_facts,
    };
    let mismatched_retry = super::resume::restore_retry_state(
        &retry_context,
        ActivationId::generate(),
        &summon,
        waking.waking(),
        None,
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("a Waking cannot be restored for a different Activation");
    assert!(
        mismatched_retry.contains("does not match Activation"),
        "{mismatched_retry}"
    );

    let resolution_record = branch
        .selected_records()
        .iter()
        .find(|record| record.kind() == RecordKind::ActivationResolution)
        .expect("the completed branch has a selected resolution");
    let resolution_bytes =
        super::resume::branch_record_body(&content, &branch, resolution_record.id())
            .expect("the selected resolution body is available");
    let resolution_facts = giwri_engine::ActivationResolutionFacts::decode(&resolution_bytes)
        .expect("the selected resolution facts decode");
    let basis_facts = super::resume::BranchResumeFacts {
        wakings: std::collections::BTreeMap::new(),
        resolutions: std::collections::BTreeMap::from([(
            resolution_facts.activation(),
            (resolution_facts, resolution_bytes),
        )]),
        input_sets: std::collections::BTreeMap::new(),
    };
    let basis_context = super::resume::ResumeProjectionContext {
        content: &content,
        branch: &branch,
        graph: &graph,
        facts: &basis_facts,
    };
    let build = Name::new("build").expect("the producer name is valid");
    let basis_error = super::resume::restore_resolution_state(
        &basis_context,
        basis_facts
            .resolutions
            .keys()
            .next()
            .copied()
            .expect("the fixture has a selected resolution"),
        &build,
        &graph.ritual().summons[&build],
        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("the frontier and selected resolution must have the same basis");
    assert!(
        basis_error.contains("does not match the frontier basis"),
        "{basis_error}"
    );

    let mut attempt_inputs = std::collections::BTreeMap::new();
    super::resume::restore_attempt_inputs(&content, &branch, &waking, &mut attempt_inputs)
        .expect("the Waking's immutable inputs restore");
    let repeated_attempt_inputs =
        super::resume::restore_attempt_inputs(&content, &branch, &waking, &mut attempt_inputs)
            .expect_err("one unresolved Activation cannot restore two input sets");
    assert!(
        repeated_attempt_inputs.contains("multiple selected input sets"),
        "{repeated_attempt_inputs}"
    );
}

#[test]
fn resume_boundary_projection_checks_the_capture_activation_link() {
    let project = project();
    incoming(&project, b"boundary source\n");
    let path = write_ritual(project.path(), CAPTURES);
    assert!(
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    let capture = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .find(|capture| {
            matches!(
                capture.authority().invocation(),
                InvocationCause::Boundary { .. }
            )
        })
        .expect("the Capture Summon made one boundary observation");
    let root = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    )
    .into_iter()
    .find(|continuation| continuation.parent().is_none())
    .expect("the run admitted a root continuation");
    let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
        .expect("the root identity is typed");
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        &content,
        &registry,
        root_id,
        &giwri_store::Promised::nothing(),
    )
    .expect("the boundary branch reconstructs");
    let graph = crate::document_loading::load_text(CAPTURES.to_owned())
        .expect("the Capture Ritual is valid")
        .graph;
    let facts = super::resume::BranchResumeFacts {
        wakings: std::collections::BTreeMap::new(),
        resolutions: std::collections::BTreeMap::new(),
        input_sets: std::collections::BTreeMap::new(),
    };
    let boundary_context = super::resume::ResumeProjectionContext {
        content: &content,
        branch: &branch,
        graph: &graph,
        facts: &facts,
    };
    let observe = Name::new("observe").expect("the Capture Summon name is valid");
    let wrong_activation = ActivationId::generate();

    let capture_error = super::resume::restore_boundary_capture(
        &boundary_context,
        wrong_activation,
        &observe,
        &graph.ritual().summons[&observe],
        capture.id(),
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("a boundary observation cannot resolve a different Activation");
    assert!(
        capture_error.contains("does not belong to boundary Activation"),
        "{capture_error}"
    );

    let resolution_error = super::resume::restore_resolution_state(
        &boundary_context,
        wrong_activation,
        &observe,
        &graph.ritual().summons[&observe],
        giwri_engine::Basis::Waking(giwri_domain::WakingId::generate()),
        &mut super::resume::ResumeProjection::default(),
    )
    .expect_err("a boundary Capture cannot be restored as an ordinary resolution");
    assert!(
        resolution_error.contains("has an ordinary Waking or substitution resolution"),
        "{resolution_error}"
    );
}

#[test]
fn resume_refuses_a_persisted_configuration_with_an_undeclared_entry() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    assert!(
        run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .unwrap()
            .1
    );
    let original = recorded(
        project.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    )
    .pop()
    .expect("the completed run has a GraphInstance");
    let admission = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .find(|capture| capture.id() == original.admission_capture())
        .expect("the original admission Capture is recorded");
    let configuration = EffectiveConfigurationSnapshot::new(
        &[Name::new("not_declared").expect("a valid entry name")],
        giwri_engine::EntrySelectionSource::Explicit,
    );
    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the content substrate opens");
    content
        .preserve(
            giwri_domain::DigestDomain::EffectiveConfiguration,
            configuration.canonical_bytes(),
        )
        .expect("the mismatched configuration is valid preserved content");
    drop(content);
    drop(index);
    let corrupt_root = admit_corrupt_graph_root(
        project.path(),
        &original,
        &admission,
        configuration.digest(),
        original.definition_text(),
        original.executor_profile(),
    );
    let before = resume_registry_snapshot(project.path());
    let error = run_resume_anchored(
        &held(project.path()),
        corrupt_root,
        &[],
        None,
        &mut Vec::new(),
    )
    .expect_err("the pinned selection must agree with the pinned Ritual");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(
        error
            .to_string()
            .contains("not declared by the pinned Ritual"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(project.path()), before);
}

fn assert_resume_pin_refused_before_admission(
    project: &Project,
    root: ExecutionContinuationId,
    expected: &str,
) {
    let before = resume_registry_snapshot(project.path());
    let error = run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
        .expect_err("malformed pinned authority is refused before a child is admitted");
    assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
    assert!(error.to_string().contains(expected), "{error}");
    assert_eq!(resume_registry_snapshot(project.path()), before);
}

#[test]
fn resume_refuses_unsupported_or_malformed_persisted_pins_before_admission() {
    enum Damage {
        ExecutorProfile,
        DefinitionText,
        DefinitionSyntax,
        ConfigurationEntry,
    }
    for damage in [
        Damage::ExecutorProfile,
        Damage::DefinitionText,
        Damage::DefinitionSyntax,
        Damage::ConfigurationEntry,
    ] {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        assert!(
            run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
                .unwrap()
                .1
        );
        let original = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        )
        .pop()
        .expect("the completed run has a GraphInstance");
        let admission = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
            .into_iter()
            .find(|capture| capture.id() == original.admission_capture())
            .expect("the original admission Capture is recorded");
        let (content, index) =
            open_content_substrate(project.path(), &DurabilityObservation::unobserved())
                .expect("the content substrate opens");
        let (definition, configuration, profile, expected) = match damage {
            Damage::ExecutorProfile => (
                original.definition_text(),
                original.effective_configuration(),
                "unknown-executor-profile",
                "unsupported by this build",
            ),
            Damage::DefinitionText => (
                content
                    .preserve(giwri_domain::DigestDomain::DefinitionText, &[0xff])
                    .expect("the invalid UTF-8 source is preserved")
                    .digest(),
                original.effective_configuration(),
                original.executor_profile(),
                "pinned DefinitionText is not UTF-8",
            ),
            Damage::DefinitionSyntax => (
                content
                    .preserve(
                        giwri_domain::DigestDomain::DefinitionText,
                        b"not a valid Ritual document",
                    )
                    .expect("the invalid Ritual source is preserved")
                    .digest(),
                original.effective_configuration(),
                original.executor_profile(),
                "invalid",
            ),
            Damage::ConfigurationEntry => {
                let valid = EffectiveConfigurationSnapshot::new(
                    &[Name::new("build").expect("the existing entry is valid")],
                    giwri_engine::EntrySelectionSource::Explicit,
                );
                let source = String::from_utf8(valid.canonical_bytes().to_vec()).unwrap();
                let malformed = source.replace("\"build\"", "\"bad name\"");
                assert_ne!(malformed, source);
                assert!(EffectiveConfigurationSnapshot::decode(malformed.as_bytes()).is_err());
                (
                    original.definition_text(),
                    content
                        .preserve(
                            giwri_domain::DigestDomain::EffectiveConfiguration,
                            malformed.as_bytes(),
                        )
                        .expect("the malformed persisted body is preserved")
                        .digest(),
                    original.executor_profile(),
                    "an array of names",
                )
            }
        };
        drop(content);
        drop(index);
        let root = admit_corrupt_graph_root(
            project.path(),
            &original,
            &admission,
            configuration,
            definition,
            profile,
        );
        assert_resume_pin_refused_before_admission(&project, root, expected);
    }
}

#[test]
fn resume_refuses_missing_pinned_graph_instance_dependencies() {
    for missing_pin in [
        "admission_capture_tree",
        "definition_text",
        "effective_configuration",
    ] {
        let project = project();
        let path = write_ritual(project.path(), LINEAR);
        let (payload, sound) = run(project.path(), &path, &[], true, &[], None, &mut Vec::new())
            .expect("the initial GraphInstance completes before store damage");
        assert!(sound, "{payload:?}");
        assert_eq!(payload.visits.len(), 2);
        assert!(
            payload
                .visits
                .iter()
                .all(|visit| visit.disposition == "resolved"),
            "{payload:?}"
        );

        let instances = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        );
        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
        let wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        assert_eq!(instances.len(), 1);
        assert_eq!(continuations.len(), 1);
        assert_eq!(wakings.len(), 2);
        let instance = &instances[0];
        let root = continuations
            .iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the completed run has its authentic root continuation");
        assert_eq!(root.graph_instance(), instance.id());
        let capture = captures
            .iter()
            .find(|capture| capture.id() == instance.admission_capture())
            .expect("the GraphInstance's admission Capture is recorded");
        assert_eq!(capture.tree(), instance.admission_tree());

        let missing = match missing_pin {
            "admission_capture_tree" => capture.tree(),
            "definition_text" => instance.definition_text(),
            "effective_configuration" => instance.effective_configuration(),
            _ => unreachable!("the test matrix lists only known pinned dependencies"),
        };
        let object = project
            .path()
            .join(
                giwri_domain::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store/objects")
            .join(giwri_store::physical_identity(&missing).as_str());
        assert!(object.starts_with(project.path()));
        assert!(
            object.is_file(),
            "the selected pinned object exists before damage"
        );

        let counts_before = resume_pinned_record_counts(project.path());
        fs::remove_file(&object).expect("only the selected pinned CAS object is removed");
        assert!(path.is_file(), "the live Ritual source remains available");
        assert!(project.path().join(PROJECT_MANIFEST).is_file());

        let error = run_resume_anchored(
            &held(project.path()),
            ExecutionContinuationId::from_uuid(root.id().as_uuid())
                .expect("the root continuation identity is typed"),
            &[],
            None,
            &mut Vec::new(),
        )
        .expect_err("resume refuses a missing immutable GraphInstance dependency");
        assert_eq!(crate::error_code::code(&error), "graph_instance_admission");
        assert!(
            error.to_string().contains(&missing.to_string()),
            "{missing_pin} refusal identifies missing digest {missing}: {error}"
        );

        let counts_after = resume_pinned_record_counts(project.path());
        assert_eq!(
            counts_after, counts_before,
            "{missing_pin} refusal neither falls back nor admits a child or execution"
        );
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the interruption sweep verifies restored stdin identity, bytes, and resumed consumer execution together"
)]
fn resume_reuses_stdin_admitted_before_the_consumer_waking() {
    let mut interrupted = None;
    for nth in 1..64 {
        let project = project();
        let path = write_ritual(project.path(), STDIN_RITUAL);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(producer) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "produce")
        else {
            continue;
        };
        let Some(consumer) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "consume")
        else {
            continue;
        };
        let consumer_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == consumer.activation_id())
        .collect();
        let consumer_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == consumer.activation_id())
        .collect();
        let producer_has_result = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        )
        .iter()
        .any(|result| result.activation() == producer.activation_id());
        if let ([inputs], []) = (consumer_inputs.as_slice(), consumer_wakings.as_slice())
            && inputs.stdin().is_some()
            && producer_has_result
        {
            let stdin_value = inputs
                .stdin()
                .expect("the admitted consumer input set carries stdin")
                .value()
                .content();
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root id is typed"),
                consumer.activation_id(),
                inputs.id(),
                stdin_value,
            ));
            break;
        }
    }
    let (project, root, consumer_activation, input_set, stdin_value) = interrupted
        .expect("a failpoint lands after consumer stdin admission and before its Waking");

    let (content, _) = open_content_substrate(project.path(), &DurabilityObservation::unobserved())
        .expect("the fixture content substrate opens");
    assert_eq!(
        content
            .load(&stdin_value)
            .expect("the admitted stdin value remains durable"),
        b"the declared value"
    );
    drop(content);

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("resume reuses the already durable stdin value");
    assert!(sound, "{resumed:?}");

    let consumer_inputs: Vec<_> = recorded(
        project.path(),
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    )
    .into_iter()
    .filter(|inputs| inputs.activation() == consumer_activation)
    .collect();
    assert_eq!(
        consumer_inputs.len(),
        1,
        "resume does not resolve stdin again"
    );
    assert_eq!(consumer_inputs[0].id(), input_set);
    assert_eq!(
        consumer_inputs[0]
            .stdin()
            .expect("the same stdin selection remains recorded")
            .value()
            .content(),
        stdin_value
    );
    let consumer_waking = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.activation() == consumer_activation)
    .expect("the resumed consumer is eventually authorized");
    assert_eq!(consumer_waking.resolved_input_set(), input_set);

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the resumed content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let resolution = giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .expect("the recorded resolutions read")
    .into_iter()
    .find(|resolution| resolution.activation() == consumer_activation)
    .expect("the resumed consumer resolves");
    let admission = registry
        .lookup(resolution.id())
        .expect("the resolution identity lookup answers")
        .expect("the resolution is admitted");
    let resolution_bytes = content
        .load(&admission.digest())
        .expect("the resolution body remains durable");
    let echoed = giwri_engine::recorded_slot_values(&resolution_bytes)
        .expect("the resolution values decode")
        .into_iter()
        .find_map(|(name, digest)| (name.as_str() == "echoed").then_some(digest))
        .expect("the consumer captures its standard output");
    assert_eq!(
        content
            .load(&echoed)
            .expect("the echoed value remains durable"),
        b"the declared value",
        "the resumed payload received the exact recorded stdin bytes"
    );
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the retried stdin fixture verifies both attempt coordinates and byte-identical recorded input"
)]
fn resume_retries_a_stdin_waking_with_the_same_recorded_input_set_and_bytes() {
    let mut interrupted = None;
    for nth in 1..64 {
        let project = project();
        let path = write_ritual(project.path(), STDIN_RITUAL);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let result = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            &default_workspace_root(),
            &mut Vec::new(),
        );
        if result.is_ok() {
            continue;
        }

        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        let Some(producer) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "produce")
        else {
            continue;
        };
        let Some(consumer) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "consume")
        else {
            continue;
        };
        let consumer_inputs: Vec<_> = recorded(
            project.path(),
            RecordKind::ResolvedInputSet,
            giwri_engine::ResolvedInputSet::decode,
        )
        .into_iter()
        .filter(|inputs| inputs.activation() == consumer.activation_id())
        .collect();
        let consumer_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == consumer.activation_id())
        .collect();
        let results = recorded(
            project.path(),
            RecordKind::WakingResult,
            giwri_engine::WakingResultFacts::decode,
        );
        let producer_has_result = results
            .iter()
            .any(|result| result.activation() == producer.activation_id());
        if let ([inputs], [waking]) = (consumer_inputs.as_slice(), consumer_wakings.as_slice())
            && let Some(stdin) = inputs.stdin()
            && waking.resolved_input_set() == inputs.id()
            && producer_has_result
            && results
                .iter()
                .all(|result| result.waking() != waking.waking())
        {
            let root = recorded(
                project.path(),
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the interrupted instance admitted its root continuation");
            interrupted = Some((
                project,
                ExecutionContinuationId::from_uuid(root.id().as_uuid())
                    .expect("the root identity is typed"),
                consumer.activation_id(),
                inputs.id(),
                stdin.value().content(),
                waking.waking(),
            ));
            break;
        }
    }
    let (project, root, consumer_activation, input_set, stdin_value, prior_waking) =
        interrupted.expect("a failpoint lands after the consumer Waking but before its result");

    let (content, _) = open_content_substrate(project.path(), &DurabilityObservation::unobserved())
        .expect("the interrupted content substrate opens");
    assert_eq!(
        content
            .load(&stdin_value)
            .expect("the recorded stdin value remains durable"),
        b"the declared value"
    );
    drop(content);

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root, &[], None, &mut Vec::new())
            .expect("the private safe Waking is retried from its recorded input set");
    assert!(sound, "the retried consumer resolves: {resumed:?}");
    assert_eq!(disposition_of(&resumed, "consume"), "resolved");

    let consumer_inputs: Vec<_> = recorded(
        project.path(),
        RecordKind::ResolvedInputSet,
        giwri_engine::ResolvedInputSet::decode,
    )
    .into_iter()
    .filter(|inputs| inputs.activation() == consumer_activation)
    .collect();
    assert_eq!(consumer_inputs.len(), 1, "resume does not re-resolve stdin");
    let resolved_stdin = consumer_inputs[0]
        .stdin()
        .expect("the same stdin selection remains recorded");
    assert_eq!(consumer_inputs[0].id(), input_set);
    assert_eq!(resolved_stdin.value().content(), stdin_value);

    let consumer_wakings: Vec<_> = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == consumer_activation)
    .collect();
    assert_eq!(consumer_wakings.len(), 2);
    assert!(
        consumer_wakings
            .iter()
            .all(|waking| waking.resolved_input_set() == input_set)
    );
    let retry = consumer_wakings
        .iter()
        .find(|waking| waking.waking() != prior_waking)
        .expect("resume records the consumer retry");
    assert_eq!(retry.coordinates().ordinal(), 1);
    assert_eq!(retry.coordinates().previous(), Some(prior_waking));

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the resumed content substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let resolution = giwri_engine::recorded_family(
        content.as_ref(),
        &registry,
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .expect("the recorded resolutions read")
    .into_iter()
    .find(|resolution| resolution.activation() == consumer_activation)
    .expect("the resumed consumer resolves");
    let admission = registry
        .lookup(resolution.id())
        .expect("the resolution identity lookup answers")
        .expect("the resolution is admitted");
    let resolution_bytes = content
        .load(&admission.digest())
        .expect("the resolution body remains durable");
    let echoed = giwri_engine::recorded_slot_values(&resolution_bytes)
        .expect("the resolution values decode")
        .into_iter()
        .find_map(|(name, digest)| (name.as_str() == "echoed").then_some(digest))
        .expect("the consumer captures its standard output");
    assert_eq!(
        content
            .load(&echoed)
            .expect("the retried output remains durable"),
        b"the declared value",
        "the retried consumer received the exact bytes named by its retained input set"
    );
}

fn disposition_of<'a>(payload: &'a AwakenPayload, summon: &str) -> &'a str {
    payload
        .visits
        .iter()
        .find(|visit| visit.summon == summon)
        .map_or("<never visited>", |visit| visit.disposition.as_str())
}

/// Every record of one family this project recorded, read back through the
/// decoder that sits beside its encoder.
fn recorded<T>(
    project: &Path,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, giwri_engine::RecordDecodeError>,
) -> Vec<T> {
    let (content, index) = open_content_substrate(project, &DurabilityObservation::unobserved())
        .expect("the substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    recorded_family(content.as_ref(), &registry, kind, decode).expect("the family reads")
}

#[test]
fn a_successful_awaken_admits_one_pinned_graph_root_and_activation_chain() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let (payload, sound) = awaken(&project, LINEAR);
    assert!(sound, "{payload:?}");

    let instances = recorded(
        project.path(),
        RecordKind::GraphInstance,
        GraphInstanceRecord::decode,
    );
    let continuations = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let activations = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    let captures = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);

    assert_eq!(instances.len(), 1);
    assert_eq!(continuations.len(), 1);
    assert_eq!(activations.len(), payload.visits.len());
    let instance = &instances[0];
    let continuation = &continuations[0];
    assert_eq!(continuation.graph_instance(), instance.id());
    assert_eq!(continuation.parent(), None);
    assert_eq!(continuation.frontier(), None);
    assert_eq!(instance.admission_capture(), captures[0].id());
    assert_eq!(instance.admission_tree(), captures[0].tree());
    assert!(matches!(
        captures[0].authority().invocation(),
        giwri_domain::InvocationCause::InstanceAdmission { .. }
    ));
    assert!(matches!(
        instance.source(),
        GraphInstanceSource::ProjectRelative {
            path,
            captured_kind: Some(TreeEntryKind::File),
            captured_value: Some(_),
            matches_loaded_text: Some(true),
        } if path.as_str() == "r.toml"
    ));
    assert!(
        activations
            .iter()
            .all(|activation| activation.continuation() == continuation.id())
    );
    let mut activation_ids: Vec<_> = activations.iter().map(ActivationRecord::id).collect();
    activation_ids.sort_by_key(ToString::to_string);
    activation_ids.dedup();
    assert_eq!(activation_ids.len(), activations.len());

    let (content, _index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the substrate opens");
    assert_eq!(
        content.load(&instance.definition_text()).unwrap(),
        fs::read(path).unwrap()
    );
    let configuration = content.load(&instance.effective_configuration()).unwrap();
    assert!(
        !String::from_utf8(configuration)
            .unwrap()
            .contains(project.path().to_str().unwrap())
    );
}

#[test]
fn interrupted_run_root_admission_exposes_neither_root_record() {
    let project = project();
    let path = write_ritual(project.path(), LINEAR);
    let observer = Arc::new(StopAtNthTransaction::new(
        RegistryFailPoint::BeforeFinalizationBarrier,
        2,
    ));
    let result = run_observed(
        &held(project.path()),
        &path,
        &[],
        true,
        &[],
        None,
        DurabilityObservation::by(observer),
        &std::env::temp_dir(),
        &mut Vec::new(),
    );
    assert!(result.is_err(), "the second transaction is root admission");
    assert_eq!(
        recorded::<GraphInstanceRecord>(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        ),
        [] as [giwri_engine::GraphInstanceRecord; 0]
    );
    assert_eq!(
        recorded::<ExecutionContinuationRecord>(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        ),
        [] as [giwri_engine::ExecutionContinuationRecord; 0]
    );
    assert_eq!(
        recorded::<ActivationRecord>(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        ),
        [] as [giwri_engine::ActivationRecord; 0]
    );
    assert_eq!(
        recorded::<CaptureRecord>(project.path(), RecordKind::Capture, CaptureRecord::decode).len(),
        1,
        "the already-finalized admission Capture is independent of atomic root admission"
    );
}

/// The Activation a boundary-caused record names, and the continuation it
/// ran under.
fn caused_by(authority: &giwri_domain::AuthorityContext) -> Option<(String, String)> {
    match authority.invocation() {
        InvocationCause::Boundary {
            continuation,
            activation,
        } => Some((continuation.to_string(), activation.to_string())),
        InvocationCause::Direct { .. }
        | InvocationCause::InstanceAdmission { .. }
        | InvocationCause::Workflow { .. } => None,
    }
}

fn incoming(project: &Project, bytes: &[u8]) {
    let directory = project.path().join("incoming");
    if !directory.exists() {
        fs::create_dir(&directory).expect("the fixture directory");
    }
    fs::write(directory.join("note.txt"), bytes).expect("the fixture is written");
}

/// §4: a Capture Summon performs a fresh observation for every Activation,
/// because observing current mutable state is the operation's purpose. Two
/// Activations over a mutated project are two distinct observations of two
/// distinct trees; over an unmutated one they are two distinct observations
/// that converge on one content identity.
#[test]
fn each_capture_activation_observes_the_project_as_it_stands_now() {
    let project = project();
    incoming(&project, b"first\n");
    let (first, sound) = awaken(&project, CAPTURES);
    assert!(sound, "{first:?}");
    assert_eq!(disposition_of(&first, "observe"), "resolved");
    assert_eq!(disposition_of(&first, "report"), "resolved");

    incoming(&project, b"second\n");
    let (second, sound) = awaken(&project, CAPTURES);
    assert!(sound, "{second:?}");

    let boundary: Vec<CaptureRecord> =
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
            .into_iter()
            .filter(|record| caused_by(record.authority()).is_some())
            .collect();
    assert_eq!(boundary.len(), 2, "one fresh observation per Activation");
    assert_ne!(
        boundary[0].tree(),
        boundary[1].tree(),
        "the mutated project was observed as it stood, twice"
    );
    assert_ne!(
        boundary[0].observation(),
        boundary[1].observation(),
        "and each observation is its own historical fact"
    );

    // Unchanged bytes converge on one content identity while staying two
    // observations: an observation is not its content.
    let (third, _) = awaken(&project, CAPTURES);
    assert_eq!(disposition_of(&third, "observe"), "resolved");
    let converged: Vec<CaptureRecord> =
        recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
            .into_iter()
            .filter(|record| caused_by(record.authority()).is_some())
            .collect();
    assert_eq!(converged.len(), 3);
    assert_eq!(converged[1].tree(), converged[2].tree());
    assert_ne!(converged[1].observation(), converged[2].observation());
}

/// §8: the observation records the boundary Activation as its immediate
/// cause and the executor that physically performed it — never a Waking,
/// which no boundary Activation has.
#[test]
fn a_boundary_capture_records_its_activation_and_executor() {
    let project = project();
    incoming(&project, b"note\n");
    let (payload, sound) = awaken(&project, CAPTURES);
    assert!(sound, "{payload:?}");

    let records = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode);
    let admission: Vec<&CaptureRecord> = records
        .iter()
        .filter(|record| caused_by(record.authority()).is_none())
        .collect();
    assert_eq!(
        admission.len(),
        1,
        "one admission Capture is linked to the run root"
    );
    assert!(matches!(
        admission[0].authority().invocation(),
        giwri_domain::InvocationCause::InstanceAdmission {
            interface: giwri_domain::Interface::Cli
        }
    ));
    assert!(admission[0].authority().executor().is_some());

    let boundary: Vec<&CaptureRecord> = records
        .iter()
        .filter(|record| caused_by(record.authority()).is_some())
        .collect();
    assert_eq!(boundary.len(), 1);
    let (continuation, activation) = caused_by(boundary[0].authority()).expect("a boundary cause");
    assert!(!continuation.is_empty() && !activation.is_empty());
    assert!(
        boundary[0].authority().executor().is_some(),
        "the executor that performed the crossing is recorded"
    );

    // No Waking exists for a boundary Activation, and none was created.
    assert!(
        !render_summary(&payload).contains("not resolved"),
        "{payload:?}"
    );
}

/// §3: a selection may only ever refine the project grant. A widening
/// `source` is refused at the located seam before the filesystem is
/// touched at all, and the Activation terminalizes `execution_failed`.
#[test]
fn a_widening_capture_selection_is_refused_before_anything_is_observed() {
    let project = project();
    fs::write(
            project.path().join(PROJECT_MANIFEST),
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"allowed/\"]\n",
        )
        .expect("the fixture configuration is written");
    fs::create_dir(project.path().join("allowed")).expect("the fixture directory");
    fs::write(project.path().join("allowed/kept.txt"), b"kept\n").expect("written");
    // The widening source is never even read, so it need not exist.

    let (payload, sound) = awaken(
        &project,
        &CAPTURES.replace("source = \"incoming/\"", "source = \"elsewhere/\""),
    );
    assert!(!sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
    assert_eq!(
        disposition_of(&payload, "report"),
        "skipped",
        "a Capture that did not resolve routes no value to its successor"
    );
    assert!(
        !project.path().join("elsewhere").exists(),
        "the refused selection touched no filesystem"
    );

    let boundary = recorded(project.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .filter(|record| caused_by(record.authority()).is_some())
        .count();
    assert_eq!(boundary, 0, "a refused Capture recorded no observation");
}

/// §4: the Summon produces one slot "matching the captured source kind".
/// An engine-side Capture observes a subtree and produces a tree, so a
/// `file` slot names a value the crossing cannot truthfully produce.
#[test]
fn a_capture_slot_that_does_not_match_the_observed_kind_fails_the_activation() {
    let project = project();
    incoming(&project, b"note\n");
    let (payload, sound) = awaken(&project, CAPTURES_A_FILE);
    assert!(!sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
    let visit = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "observe")
        .expect("the Activation was visited");
    assert!(
        visit
            .diagnostic
            .as_ref()
            .is_some_and(|reason| reason.contains("does not match the declared 'file' slot")),
        "{visit:?}"
    );
}

#[test]
fn a_boundary_failure_can_follow_a_fallback_without_waking_evidence() {
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"boundary-failure-route\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"file\" }\n",
        "route = [{ when = \"otherwise\", to = [\"recover\"] }]\n\n",
        "[ritual.summon.recover]\ncommand = [\"true\"]\nafter = [\"observe\"]\n",
    );
    let project = project();
    incoming(&project, b"a tree Capture cannot satisfy a file slot\n");
    let (payload, sound) = awaken(&project, ritual);
    assert!(
        sound,
        "the recovery Summon closes the failed source path successfully: {payload:?}"
    );
    assert_eq!(
        payload
            .outcome
            .as_ref()
            .unwrap()
            .success_fraction
            .as_deref(),
        Some("1/1")
    );
    assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
    assert_eq!(disposition_of(&payload, "recover"), "resolved");

    let decisions = recorded(
        project.path(),
        RecordKind::RouteDecision,
        RouteDecisionRecord::decode,
    );
    let decision = decisions
        .iter()
        .find(|decision| decision.route_site().as_str() == "observe")
        .expect("the Capture's terminal disposition routes without a WakingResult");
    assert_eq!(
        decision.terminal_fate().kind(),
        RecordKind::TerminalDisposition
    );
    assert!(decision.waking_result().is_none());
    assert!(matches!(
        decision.matching(),
        giwri_engine::RouteDecisionMatch::Fallback(_)
    ));
}

/// A sandbox is arranged for the payloads this invocation can reach, and
/// for no others.
///
/// Helper resolution can probe the host and can fail, so an invocation that
/// launches nothing must never be made to depend on it. Boundary crossings
/// launch nothing, and an entry the invocation did not select is not this
/// invocation's concern however ordinary its command is.
#[test]
fn a_sandbox_is_arranged_only_for_the_payloads_this_invocation_can_reach() {
    let forked = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"observe\", \"build\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"tree\" }\n\n",
        "[ritual.summon.build]\ncommand = [\"make\"]\n",
        "slots.out = { path = \"/dist\", kind = \"tree\" }\n\n",
        "[ritual.summon.package]\ncommand = [\"pack\"]\n",
        "input = [{ from = \"build.out\", target = \"/dist\", access = \"read\" }]\n",
    );
    let ritual = giwri_grammar::RitualDocument::parse(forked)
        .expect("the fixture parses")
        .ritual;
    let graph = giwri_ritual::ValidatedRitual::validate(ritual).expect("it validates");
    let entry = |value: &str| {
        std::collections::BTreeSet::from([Name::new(value).expect("a canonical name")])
    };

    assert!(
        !launches_a_payload(&graph, &entry("observe")),
        "a boundary-only selection launches nothing, whatever the other branch declares"
    );
    assert!(
        launches_a_payload(&graph, &entry("build")),
        "and the branch that does declare commands still arranges one"
    );
    assert!(
        !launches_a_payload(&graph, &std::collections::BTreeSet::new()),
        "an invocation this Ritual will refuse for want of a selection reaches nothing"
    );
}

/// A `source` naming a symbolic link is refused by kind rather than
/// resolved through, while a `source` naming a regular file is the
/// single-entry tree that file selects.
///
/// The authored surface accepts every spelling — a `CapturePattern` is a
/// path scope, and refinement is lexical — so what a source names is only
/// decided where the filesystem is actually consulted. §4 of the boundary
/// semantics has a Capture Summon produce a tree or a file matching the
/// source kind, so a directory and a regular file are both sources with a
/// value, and a link has none: honouring an alias would let path spelling,
/// rather than the project grant, decide which content leaves the project.
#[test]
fn a_capture_source_is_read_by_kind_and_never_through_an_alias() {
    // A symbolic link at the source, aimed at a perfectly ordinary
    // directory: it is refused for being a link, not for where it points.
    let link = project();
    fs::create_dir(link.path().join("real")).expect("the fixture directory");
    fs::write(link.path().join("real/note.txt"), b"note\n").expect("written");
    std::os::unix::fs::symlink("real", link.path().join("incoming")).expect("the fixture link");
    let (payload, sound) = awaken(&link, CAPTURES);
    assert!(!sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "observe"), "execution_failed");
    let visit = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "observe")
        .expect("the Activation was visited");
    assert!(
        visit.diagnostic.as_ref().is_some_and(|reason| reason
            .contains("is a symlink and an explicit Capture source names a directory")),
        "{visit:?}"
    );
    let boundary = recorded(link.path(), RecordKind::Capture, CaptureRecord::decode)
        .into_iter()
        .filter(|record| caused_by(record.authority()).is_some())
        .count();
    assert_eq!(boundary, 0, "an alias observed nothing");

    // A regular file at the source is observed as the one-entry tree it
    // selects, so the crossing resolves rather than refusing.
    let file = project();
    fs::write(file.path().join("incoming"), b"not a directory\n").expect("the fixture file");
    let (payload, _) = awaken(&file, CAPTURES);
    assert_eq!(
        disposition_of(&payload, "observe"),
        "resolved",
        "{payload:?}"
    );
}

/// A Publish routed from a producer that never produced anything is a
/// recorded boundary failure, not a crash.
///
/// The graph is entirely valid: `publish.from` names a declared file-or-tree
/// slot of a declared Summon, which is the whole of what static validation
/// can prove about it. What it cannot prove is that the producer *resolved*,
/// and a routing policy is free to activate a successor for any disposition
/// its producer reached — so `policy.execution_failed = ["release"]` is an
/// ordinary authored choice that hands the Publish a slot with no value
/// behind it. Both producer kinds reach it: a command that exits non-zero,
/// and a Capture that refuses its source.
const FAILED_PRODUCER_NO_VALUE_PUBLISH: &str = concat!(
    "giwri_schema = \"0.5.1\"\n\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"build\"]\n\n",
    "[ritual.summon.build]\n",
    "command = [\"sh\", \"-c\", \"exit 3\"]\n",
    "binding = [{ kind = \"create\", path = \"/dist/\" }]\n",
    "slots.artifacts = { path = \"/dist/\", kind = \"tree\" }\n",
    "policy.execution_failed = [\"release\"]\n\n",
    "[ritual.summon.release]\n",
    "publish = { from = \"build.artifacts\", destination = \"released/\" }\n",
    "policy.execution_failed = [\"diagnose\"]\n\n",
    "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
);

#[test]
fn a_publish_routed_from_a_producer_that_produced_nothing_records_a_boundary_failure() {
    let refusing_capture = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"observe\"]\n\n",
        "[ritual.summon.observe]\n",
        "capture = { source = \"incoming/\" }\n",
        "slots.snapshot = { kind = \"file\" }\n",
        "policy.execution_failed = [\"release\"]\n\n",
        "[ritual.summon.release]\n",
        "publish = { from = \"observe.snapshot\", destination = \"released/\" }\n",
        "policy.execution_failed = [\"diagnose\"]\n\n",
        "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
    );

    for (producer, text) in [
        ("build", FAILED_PRODUCER_NO_VALUE_PUBLISH),
        ("observe", refusing_capture),
    ] {
        let project = project();
        let (payload, sound) = awaken(&project, text);
        assert!(sound, "the selected recovery path resolves: {payload:?}");
        assert_eq!(disposition_of(&payload, producer), "execution_failed");
        assert_eq!(
            disposition_of(&payload, "release"),
            "execution_failed",
            "{payload:?}"
        );

        let visit = payload
            .visits
            .iter()
            .find(|visit| visit.summon == "release")
            .expect("the Publish Activation was visited");
        assert!(
            visit
                .diagnostic
                .as_ref()
                .is_some_and(|reason| reason.contains("has no value to route")),
            "{visit:?}"
        );

        // The refusal is durable, not merely rendered: the crossing recorded
        // its own boundary failure detail beside the terminal disposition.
        let details = recorded(
            project.path(),
            RecordKind::BoundaryFailure,
            giwri_engine::BoundaryFailure::decode,
        );
        assert!(
            details
                .iter()
                .any(|detail| detail.refusal().contains("has no value to route")),
            "{details:?}"
        );
        assert!(
            !project.path().join("released").exists(),
            "a Publish with no value to publish established something"
        );
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "this interruption fixture proves BoundaryFailure ownership survives selected-branch reconstruction and does not replay either completed cause"
)]
fn resume_keeps_a_boundary_failure_in_its_cause_owned_root_segment() {
    let workspace = TempDir::new().expect("a temporary invocation workspace");
    let mut interrupted = None;

    // The pair is one atomic boundary terminal transaction; the next
    // registry admission is the routed `diagnose` Activation. Sweep the
    // transaction ordinal, then select the exact durable state by decoding
    // its record families rather than depending on that incidental count.
    for nth in 1..40 {
        let project = project();
        let path = write_ritual(project.path(), FAILED_PRODUCER_NO_VALUE_PUBLISH);
        let observer = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let attempt = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(observer),
            workspace.path(),
            &mut Vec::new(),
        );
        if attempt.is_ok() {
            continue;
        }

        let instances = recorded(
            project.path(),
            RecordKind::GraphInstance,
            GraphInstanceRecord::decode,
        );
        let continuations = recorded(
            project.path(),
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        );
        let activations = recorded(
            project.path(),
            RecordKind::Activation,
            ActivationRecord::decode,
        );
        if instances.len() != 1
            || continuations.len() != 1
            || continuations[0].parent().is_some()
            || activations.len() != 2
            || activations
                .iter()
                .any(|activation| activation.summon().as_str() == "diagnose")
        {
            continue;
        }
        let root = &continuations[0];
        let root_id = ExecutionContinuationId::from_uuid(root.id().as_uuid())
            .expect("the interrupted instance has a typed root continuation");
        let instance_id = instances[0].id();
        let Some(build) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "build")
        else {
            continue;
        };
        let Some(release) = activations
            .iter()
            .find(|activation| activation.summon().as_str() == "release")
        else {
            continue;
        };
        if root.graph_instance() != instance_id
            || build.continuation() != root.id()
            || release.continuation() != root.id()
        {
            continue;
        }

        let failures = recorded(
            project.path(),
            RecordKind::BoundaryFailure,
            BoundaryFailure::decode,
        );
        let Some(failure) = failures
            .iter()
            .find(|failure| failure.activation() == release.activation_id())
        else {
            continue;
        };
        if failures.len() != 1
            || failure.crossing() != BoundaryCrossing::Publish
            || !failure.refusal().contains("has no value to route")
        {
            continue;
        }
        let authority_matches = matches!(
            failure.authority().invocation(),
            InvocationCause::Boundary {
                continuation,
                activation,
            } if *continuation == root_id && *activation == release.activation_id()
        );
        if !authority_matches {
            continue;
        }

        let terminals = recorded(
            project.path(),
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
        );
        let release_terminals: Vec<_> = terminals
            .iter()
            .filter(|terminal| terminal.activation() == release.activation_id())
            .collect();
        if release_terminals.len() != 1 {
            continue;
        }
        let terminal = release_terminals[0];
        if terminal.disposition() != Disposition::ExecutionFailed
            || terminal.continuation() != Some(root_id)
        {
            continue;
        }

        let build_wakings: Vec<_> = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == build.activation_id())
        .map(|waking| waking.waking())
        .collect();
        if build_wakings.len() != 1 {
            continue;
        }
        let release_wakings = recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        );
        if release_wakings
            .iter()
            .any(|waking| waking.activation() == release.activation_id())
        {
            continue;
        }

        interrupted = Some((
            project,
            root_id,
            root.id(),
            instance_id,
            build.activation_id(),
            release.activation_id(),
            build_wakings,
            failure.id(),
            terminal.id(),
        ));
        break;
    }

    let (
        project,
        root_id,
        root_record,
        instance_id,
        build_activation,
        release_activation,
        build_wakings_before,
        boundary_failure_id,
        release_terminal_id,
    ) = interrupted.expect(
        "a registry interruption leaves the boundary failure pair before diagnose admission",
    );

    let (resumed, sound) =
        run_resume_anchored(&held(project.path()), root_id, &[], None, &mut Vec::new())
            .expect("resume reconstructs the root-owned BoundaryFailure and routes diagnose");
    assert!(
        sound,
        "the resumed diagnostic path resolves the terminal outcome: {resumed:?}"
    );
    assert_eq!(disposition_of(&resumed, "build"), "execution_failed");
    assert_eq!(disposition_of(&resumed, "release"), "execution_failed");
    assert_eq!(disposition_of(&resumed, "diagnose"), "resolved");
    assert_eq!(
        resumed.resume.as_ref().map(|report| report.no_work),
        Some(false),
        "the missing diagnosis is eligible work"
    );
    assert!(
        resumed
            .resume
            .as_ref()
            .and_then(|report| report.child.as_ref())
            .is_some(),
        "continuing the pending route admits a child continuation"
    );

    let build_wakings_after: Vec<_> = recorded(
        project.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .filter(|waking| waking.activation() == build_activation)
    .map(|waking| waking.waking())
    .collect();
    assert_eq!(build_wakings_after, build_wakings_before);

    let failures_after = recorded(
        project.path(),
        RecordKind::BoundaryFailure,
        BoundaryFailure::decode,
    );
    assert_eq!(
        failures_after.len(),
        1,
        "the failed Publish is not crossed again"
    );
    assert_eq!(failures_after[0].id(), boundary_failure_id);
    let release_terminals_after = recorded(
        project.path(),
        RecordKind::TerminalDisposition,
        TerminalDisposition::decode,
    )
    .into_iter()
    .filter(|terminal| terminal.activation() == release_activation)
    .collect::<Vec<_>>();
    assert_eq!(release_terminals_after.len(), 1);
    assert_eq!(release_terminals_after[0].id(), release_terminal_id);

    let activations_after = recorded(
        project.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    );
    let diagnoses: Vec<_> = activations_after
        .iter()
        .filter(|activation| activation.summon().as_str() == "diagnose")
        .collect();
    assert_eq!(diagnoses.len(), 1);
    let continuations_after = recorded(
        project.path(),
        RecordKind::ExecutionContinuation,
        ExecutionContinuationRecord::decode,
    );
    let child = continuations_after
        .iter()
        .find(|continuation| continuation.parent() == Some(root_record))
        .expect("the resume child descends from the selected root");
    assert_eq!(child.graph_instance(), instance_id);
    assert_eq!(diagnoses[0].continuation(), child.id());
    let child_id = ExecutionContinuationId::from_uuid(child.id().as_uuid())
        .expect("the resumed child has a typed continuation identity");
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::Waking,
            giwri_engine::Waking::decode,
        )
        .into_iter()
        .filter(|waking| waking.activation() == diagnoses[0].activation_id())
        .count(),
        1,
        "diagnose executed exactly once in the child"
    );

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the resumed branch substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    let branch = giwri_engine::reconstruct_branch(
        content.as_ref(),
        &registry,
        child_id,
        &giwri_store::Promised::nothing(),
    )
    .expect("the resumed child branch reconstructs");
    let root_segment = branch
        .segments()
        .iter()
        .find(|segment| segment.continuation() == root_id)
        .expect("the original root remains an ancestor segment");
    assert!(root_segment.record_ids().contains(&boundary_failure_id));
    assert!(root_segment.record_ids().contains(&release_terminal_id));
}

/// §5: an absent destination is created safely, the attempt is recorded
/// with the boundary Activation as its cause, and the Publish's terminal
/// disposition routes ordinary control successors.
#[test]
fn a_publish_to_an_absent_destination_resolves_and_routes_its_successor() {
    let project = project();
    let (payload, sound) = awaken(&project, &publishes("released/"));
    assert!(sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "release"), "resolved");
    assert_eq!(disposition_of(&payload, "announce"), "resolved");
    assert_eq!(disposition_of(&payload, "diagnose"), "skipped");
    assert_eq!(
        fs::read(project.path().join("released/out.txt")).expect("published"),
        b"hi\n"
    );

    let attempts = recorded(
        project.path(),
        RecordKind::PublishAttempt,
        PublishAttempt::decode,
    );
    assert_eq!(attempts.len(), 1);
    assert!(caused_by(attempts[0].authority()).is_some());
    assert!(attempts[0].authority().executor().is_some());
    assert_eq!(attempts[0].outcome().keyword(), "created");
}

/// §6: a collision established before any mutation is `execution_failed`
/// with the destination unchanged — never `publish_ambiguous`, which
/// claims uncertainty that does not exist here.
#[test]
fn an_established_collision_fails_the_activation_and_leaves_the_destination_alone() {
    let project = project();
    fs::create_dir(project.path().join("released")).expect("the fixture directory");
    fs::write(project.path().join("released/out.txt"), b"mine\n").expect("written");

    let (payload, sound) = awaken(&project, &publishes("released/"));
    assert!(
        sound,
        "the diagnostic branch resolves the terminal path: {payload:?}"
    );
    assert_eq!(disposition_of(&payload, "release"), "execution_failed");
    assert_eq!(disposition_of(&payload, "diagnose"), "resolved");
    assert_eq!(disposition_of(&payload, "announce"), "skipped");
    assert_eq!(
        fs::read(project.path().join("released/out.txt")).expect("still there"),
        b"mine\n",
        "the destination is exactly as its owner left it"
    );

    let attempts = recorded(
        project.path(),
        RecordKind::PublishAttempt,
        PublishAttempt::decode,
    );
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome().keyword(), "refused_collision");
    assert_eq!(
        attempts[0].outcome().created(),
        &[] as &[std::path::PathBuf]
    );
}

/// §6 and invariants 20–22: an attempt refused after creation had begun is
/// `publish_ambiguous`. Its progress is retained, its successors route, and
/// no second Publish follows automatically — the graph layer refuses to
/// author one at all.
#[test]
fn a_publish_stopped_mid_creation_is_ambiguous_and_keeps_its_progress() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let sealed = project.path().join("released");
    fs::create_dir(&sealed).expect("the fixture directory");
    // The pre-flight finds the destination free beneath a directory it
    // cannot write into, so the very first creation is refused after the
    // attempt has already begun.
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

    let (payload, sound) = awaken(&project, &publishes("released/inner/"));
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

    assert!(!sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "release"), "publish_ambiguous");
    let outcome = payload.outcome.as_ref().expect("reconstructed outcome");
    assert_eq!(
        outcome.frontier,
        crate::awaken_command::OutcomeFrontier::Open
    );
    assert!(outcome.pending > 0);
    assert_eq!(outcome.ambiguous, 1);
    assert_eq!(outcome.success_fraction, None);
    assert_eq!(outcome.provisional_success_fraction.as_deref(), Some("1/2"));
    assert_eq!(
        disposition_of(&payload, "diagnose"),
        "resolved",
        "diagnosis, notification and review are ordinary successors"
    );

    let attempts = recorded(
        project.path(),
        RecordKind::PublishAttempt,
        PublishAttempt::decode,
    );
    assert_eq!(attempts.len(), 1, "and no second Publish was attempted");
    assert_eq!(attempts[0].outcome().keyword(), "partial");
    assert!(attempts[0].outcome().refusal().is_some());
}

/// A Publish that never reached its destination at all — a bare-file
/// source publishes exactly one file and synthesizes no parent — is
/// `execution_failed`: the failure is established with no external
/// mutation whatsoever, which is precisely the line §6 draws.
#[test]
fn a_publish_that_never_reached_its_destination_is_a_plain_failure() {
    let project = project();
    let ritual = concat!(
        "giwri_schema = \"0.5.1\"\n\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"echo hi > out/one.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.only = { path = \"/out/one.txt\", kind = \"file\" }\n",
        "policy.resolved = [\"release\"]\n\n",
        "[ritual.summon.release]\n",
        "publish = { from = \"build.only\", destination = \"absent/one.txt\" }\n",
    );
    let (payload, sound) = awaken(&project, ritual);
    assert!(!sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "release"), "execution_failed");
    let visit = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "release")
        .expect("the Publish was visited");
    assert!(
        visit
            .diagnostic
            .as_ref()
            .is_some_and(|reason| reason.contains("did not reach the destination")),
        "{visit:?}"
    );
    assert_eq!(
        visit.created,
        Some(0),
        "a crossing that reached nothing created nothing"
    );
    assert!(!project.path().join("absent").exists());
}

/// A Publish crossing composes its destination from the project root, so
/// the root it composes from has to still be this project.
///
/// The staging is the invocation's own: an earlier payload renames the
/// project root out from under the run, exactly as a concurrent actor
/// would, and the Publish that follows must refuse rather than create an
/// immutable value inside whatever directory has come to stand at the name.
/// Everything else about the invocation keeps working through the held
/// descriptors — the terminal records of both Summons are still written
/// beneath the project that moved — which is the point: the anchor is what
/// lets the engine keep operating on the project it was given while
/// refusing the one crossing that cannot be done by name.
#[test]
fn a_publish_whose_project_root_stopped_naming_it_is_refused_before_it_crosses() {
    let enclosing = TempDir::new().unwrap();
    let root = enclosing.path().join("live");
    fs::create_dir(&root).unwrap();
    fs::write(
            root.join(PROJECT_MANIFEST),
            "giwri_schema = \"0.5.1\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n",
        )
        .unwrap();

    let moved = enclosing.path().join("moved");
    let ritual = format!(
        concat!(
            "giwri_schema = \"0.5.1\"\n\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt && mv '{from}' '{to}'\"]\n",
            "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
            "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n",
            "policy.resolved = [\"release\"]\n\n",
            "[ritual.summon.release]\n",
            "publish = {{ from = \"build.artifacts\", destination = \"out/\" }}\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        ),
        from = root.display(),
        to = moved.display(),
    );
    let path = write_ritual(&root, &ritual);
    let (payload, sound) = run(&root, &path, &[], true, &[], None, &mut Vec::new())
        .expect("the engine infrastructure answers");

    assert!(
        sound,
        "a refused crossing followed by successful diagnosis resolves its path"
    );
    assert_eq!(disposition_of(&payload, "build"), "resolved");
    assert_eq!(
        disposition_of(&payload, "release"),
        "execution_failed",
        "the crossing refuses rather than publishing by a name that moved: {payload:?}"
    );
    assert_eq!(
        disposition_of(&payload, "diagnose"),
        "resolved",
        "the refusal is an ordinary disposition the graph routes on"
    );
    assert!(
        !moved.join("out").exists(),
        "nothing was published into the directory the root became"
    );
    assert!(
        !enclosing.path().join("live").exists(),
        "the fixture really did move the root out from under the run"
    );
    drop(giwri_engine::discard_tree(&moved));
}

/// §18 and `docs/effect-ambiguity-and-retry-semantics.md`: a Publish that
/// mutated the destination and could not record the attempt is not a
/// failure that changed nothing. The mutation is real and no record of it
/// exists, which is exactly the state `publish_ambiguous` names — so the
/// crossing keeps the paths it established, says why the recording failed,
/// and no later invocation is invited to replay it.
#[test]
fn a_publish_whose_attempt_cannot_be_recorded_is_ambiguous_and_keeps_its_progress() {
    let workspace = TempDir::new().expect("a temporary workspace");

    // Which registry transaction the attempt record occupies depends on
    // how many admissions the Wakings before it performed, so the fail
    // point is swept rather than guessed — each sweep against a project of
    // its own, because a destination mutated by an earlier sweep is no
    // longer the absent destination this specimen is about.
    let (project, payload, sound) = (1..40)
        .find_map(|nth| {
            let project = project();
            let path = write_ritual(project.path(), &publishes("released/"));
            let recorder = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let (payload, sound) = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                None,
                DurabilityObservation::by(recorder),
                workspace.path(),
                &mut Vec::new(),
            )
            .ok()?;
            (disposition_of(&payload, "release") == "publish_ambiguous")
                .then_some((project, payload, sound))
        })
        .expect("an interruption reached the Publish attempt record");

    assert!(!sound, "{payload:?}");
    let visit = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "release")
        .expect("the Publish was visited");
    assert_eq!(
        visit.created,
        Some(2),
        "the paths the destination really did receive are carried out, not discarded"
    );
    assert!(
        visit
            .diagnostic
            .as_ref()
            .is_some_and(|reason| reason.contains("real and unrecorded")),
        "{visit:?}"
    );
    assert!(
        project.path().join("released/out.txt").exists(),
        "the external mutation the record could not describe still happened"
    );
    assert_eq!(
        recorded(
            project.path(),
            RecordKind::PublishAttempt,
            PublishAttempt::decode,
        )
        .len(),
        0,
        "and nothing durable claims the attempt"
    );

    // What `why boundary` then has to work with: the durable failure
    // detail beside the terminal, naming the destination and every path
    // the crossing established before certainty was lost.
    let failures = recorded(
        project.path(),
        RecordKind::BoundaryFailure,
        BoundaryFailure::decode,
    );
    assert_eq!(failures.len(), 1);
    let failure = &failures[0];
    assert_eq!(failure.established().len(), 2, "{failure:?}");
    assert!(
        failure.refusal().contains("real and unrecorded"),
        "{failure:?}"
    );
}

/// The record path failing is not the disposition failing. A boundary
/// Activation whose terminal disposition cannot be made durable is an
/// engine fault, located at the Summon and coded for a machine.
#[test]
fn a_boundary_terminal_that_cannot_be_recorded_fails_the_invocation() {
    let project = project();
    let path = write_ritual(project.path(), &publishes("released/"));
    let workspace = TempDir::new().expect("a temporary workspace");

    // Two Wakings run before the Publish (`build`), each with its own
    // admissions; the terminal group of the boundary Activation is the
    // last registry transaction this run performs.
    let mut reached = None;
    for nth in 1..40 {
        let recorder = Arc::new(StopAtNthTransaction::new(
            RegistryFailPoint::BeforeFinalizationBarrier,
            nth,
        ));
        let attempt = run_observed(
            &held(project.path()),
            &path,
            &[],
            true,
            &[],
            None,
            DurabilityObservation::by(recorder),
            workspace.path(),
            &mut Vec::new(),
        );
        if let Err(error) = attempt
            && crate::error_code::code(&error) == "boundary_terminal_unrecorded"
        {
            reached = Some(error);
            break;
        }
    }
    let error = reached.expect("an interruption reached the boundary terminal group");
    assert!(
        error.to_string().contains("could not be recorded"),
        "{error}"
    );
}

/// The `--events` stream reports a boundary Activation under its own kind,
/// with no Waking id and with the destination progress a consumer needs.
/// Ordinary Waking terminals keep exactly the fields they already had.
#[test]
fn a_boundary_activation_reports_its_own_event_kind() {
    let project = project();
    let path = write_ritual(project.path(), &publishes("released/"));
    let mut buffer = Vec::new();
    let (payload, sound) = run(
        project.path(),
        &path,
        &[],
        true,
        &[],
        Some(&mut buffer),
        &mut Vec::new(),
    )
    .expect("the engine answers");
    assert!(sound, "{payload:?}");

    let lines: Vec<serde_json::Value> = String::from_utf8(buffer)
        .expect("UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one event per line"))
        .collect();
    let release = lines
        .iter()
        .find(|line| line["detail"]["summon"] == "release")
        .expect("the Publish reported");
    assert_eq!(release["kind"], "boundary_terminal");
    assert_eq!(release["detail"]["disposition"], "resolved");
    assert_eq!(release["detail"]["created"], 2);
    assert_eq!(release["detail"]["ambiguous"], false);
    assert!(release["detail"].get("waking").is_none());

    let build = lines
        .iter()
        .find(|line| line["detail"]["summon"] == "build")
        .expect("the command reported");
    assert_eq!(build["kind"], "waking_terminal");
    assert!(build["detail"].get("created").is_none());
    assert!(build["detail"].get("ambiguous").is_none());
}

/// The operator report distinguishes a boundary crossing from ordinary
/// work: it carries the destination paths the crossing created, and an
/// ambiguous Publish's summary says what the disposition actually means
/// for the destination.
#[test]
fn the_report_renders_what_a_boundary_activation_did() {
    use std::os::unix::fs::PermissionsExt as _;

    let project = project();
    let (resolved, _) = awaken(&project, &publishes("released/"));
    let release = resolved
        .visits
        .iter()
        .find(|visit| visit.summon == "release")
        .expect("the Publish was visited");
    assert_eq!(
        release.created,
        Some(2),
        "the crossing reports what it brought into existence"
    );
    let build = resolved
        .visits
        .iter()
        .find(|visit| visit.summon == "build")
        .expect("the command was visited");
    assert_eq!(
        build.created, None,
        "ordinary work creates nothing outside its own private view"
    );
    assert!(render_summary(&resolved).starts_with("ritual succeeded: 1 successes out of 1"));

    let unstable = super::tests::project();
    let sealed = unstable.path().join("released");
    fs::create_dir(&sealed).expect("the fixture directory");
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
    let (ambiguous, _) = awaken(&unstable, &publishes("released/inner/"));
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

    assert_eq!(disposition_of(&ambiguous, "release"), "publish_ambiguous");
    let summary = render_summary(&ambiguous);
    assert!(summary.contains("publish_ambiguous"), "{summary}");
    assert!(summary.contains("no automatic replay"), "{summary}");
    assert!(
        summary.contains("route diagnosis, Capture, notification, or review"),
        "{summary}"
    );
}

/// A boundary Activation mints no `ActivationResolution` — its `basis`
/// names a Waking, and there is none — and creates no Waking of any kind.
#[test]
fn a_boundary_activation_creates_no_waking_and_no_activation_resolution() {
    let project = project();
    incoming(&project, b"note\n");
    let capture_only = CAPTURES
        .replace("policy.resolved = [\"report\"]\n", "")
        .split("[ritual.summon.report]")
        .next()
        .expect("the Capture half")
        .to_owned();
    let (payload, sound) = awaken(&project, &capture_only);
    assert!(sound, "{payload:?}");
    assert_eq!(payload.visits.len(), 1);

    let (content, index) =
        open_content_substrate(project.path(), &DurabilityObservation::unobserved())
            .expect("the substrate opens");
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        DurabilityObservation::unobserved(),
        index.as_ref(),
    );
    for absent in [
        RecordKind::Waking,
        RecordKind::WakingResult,
        RecordKind::ActivationResolution,
    ] {
        assert!(
            registry.enumerate(Some(absent)).expect("reads").is_empty(),
            "a boundary Activation records no {absent}"
        );
    }
    assert!(
        registry
            .enumerate(Some(RecordKind::TerminalDisposition))
            .expect("reads")
            .is_empty(),
        "a resolved boundary Capture's observation is its own resolution fact"
    );
}

/// Every way one attempt can fail to produce an ordinary terminal record,
/// located at the Summon it happened at. None of them is a workflow
/// outcome, and each keeps the executor's own already-located rendering
/// rather than paraphrasing it.
#[test]
fn every_execution_failure_is_located_at_the_summon_it_happened_at() {
    let name = giwri_grammar::Name::new("build").expect("a canonical name");
    // The one refusal this surface cannot construct directly is the
    // staging one, whose error type is the assembler's own; it is reached
    // through the assembler, which is where it is honest anyway.
    let staged = giwri_engine::assemble(
        &giwri_engine::ViewSpec::new([giwri_engine::BoundScope::inheriting(
            giwri_grammar::BindingKind::Read,
            giwri_grammar::ViewPath::new("/app").expect("an absolute view path"),
            giwri_engine::MaterializationSource::File {
                content: giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"nothing preserved this",
                ),
                executable: false,
            },
        )]),
        &giwri_store::ContentStore::new(
            giwri_store::LocalObjectStore::create(
                tempfile::tempdir().expect("a temporary root").path(),
            )
            .expect("an object store"),
        ),
        &giwri_engine::MaterializationCache::under(
            tempfile::tempdir().expect("a temporary root").path(),
        ),
        &tempfile::tempdir()
            .expect("a temporary root")
            .path()
            .join("view"),
    )
    .expect_err("nothing preserved that value");
    let unreadable = giwri_engine::LookupFailure::Storage(giwri_store::StoreError::new(
        "the registry is unreachable",
        giwri_store::StoreErrorKind::UnreadableObjectStore("no such registry".to_owned()),
    ));
    let refused = giwri_engine::SubstitutionError::Group(
        giwri_engine::SubstitutionGroupError::NotASubstitution,
    );
    let cases = [
        (
            ExecutionFailure::Staging(Box::new(staged)),
            "execution_staging_failed",
        ),
        (
            ExecutionFailure::Lookup(Box::new(unreadable)),
            "execution_reuse_lookup_failed",
        ),
        (
            ExecutionFailure::Substitution(Box::new(refused)),
            "execution_substitution_failed",
        ),
        (
            ExecutionFailure::Unobserved {
                waking: giwri_domain::WakingId::generate(),
                cause: "the view could not be walked".into(),
            },
            "execution_unobserved",
        ),
    ];
    for (failure, code) in cases {
        let error = map_execution_failure(&name, &failure);
        assert_eq!(error.location(), "ritual.summon.build");
        assert_eq!(
            crate::error_code::code(&crate::cli_error::GiwriError::Exec(error)),
            code
        );
    }
}
