use super::test_support::held;
use super::tests::*;
use super::*;
use crate::content_substrate::open_content_substrate;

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
    use giwri_engine::{AttemptOutcome, DispositionDetail, PreLaunchFailure, TerminalEvidence};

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
        assert_ne!(detail.to_string(), "");
        assert_eq!(detail.disposition(), detail.code().disposition());
        assert!(detail.to_canonical_value().members().is_some());
    }

    for evidence in [
        TerminalEvidence::Absent,
        TerminalEvidence::ExitCode(1),
        TerminalEvidence::Signal(9),
        TerminalEvidence::Slot(slot.clone()),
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
use giwri_engine::{ActivationRecord, BoundaryFailure, CaptureRecord, PublishAttempt};
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use giwri_store::{
    DurabilityObservation, DurableRecordRegistry, RecordRegistry, RegistryFailPoint,
};
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

/// A Capture Summon that observes a subtree and hands it to a command.
const CAPTURES: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"observe\"]\n\n",
    "[ritual.summon.observe]\n",
    "capture = { source = \"incoming/\" }\n",
    "slots.snapshot = { kind = \"tree\" }\n",
    "\n",
    "[ritual.summon.report]\nafter = [\"observe\"]\n",
    "command = [\"sh\", \"-c\", \"cat in/note.txt > out/report.txt\"]\n",
    "input = [{ from = \"observe.snapshot\", target = \"/in/\", access = \"read\" }]\n",
    "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
    "slots.report = { path = \"/out/report.txt\", kind = \"file\" }\n",
);

/// The same shape with a `file` slot, which an engine-side Capture of a
/// subtree cannot truthfully produce.
const CAPTURES_A_FILE: &str = concat!(
    giwri_grammar::schema_line!(),
    "\n",
    "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
    "name = \"ci\"\nentries = [\"observe\"]\n\n",
    "[ritual.summon.observe]\n",
    "capture = { source = \"incoming/\" }\n",
    "slots.snapshot = { kind = \"file\" }\n",
);

/// A build whose artifacts are published to a project destination, with a
/// successor admitted on each disposition the crossing can reach.
fn publishes(destination: &str) -> String {
    format!(
        concat!(
            giwri_grammar::schema_line!(),
            "\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt\"]\n",
            "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
            "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n\n",
            "[ritual.summon.release]\n",
            "after = [\"build\"]\n",
            "publish = {{ from = \"build.artifacts\", destination = \"{destination}\" }}\n\n",
            "[ritual.summon.announce]\ncommand = [\"true\"]\nafter = [\"release\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            "when = {{ any = [{{ producer = \"release\", disposition = \"execution_failed\" }}, ",
            "{{ producer = \"release\", disposition = \"publish_ambiguous\" }}] }}\n",
        ),
        destination = destination
    )
}

fn awaken(project: &Project, text: &str) -> (AwakenPayload, bool) {
    let path = write_ritual(project.path(), text);
    run(project.path(), &path, &[], true, &[], &mut Vec::new())
        .expect("the engine infrastructure answers")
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
    giwri_engine::recorded_family(content.as_ref(), &registry, kind, decode)
        .expect("the family reads")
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
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"allowed/\"]\n"),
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
        "<never visited>",
        "a Capture that did not resolve admits no successor that reads it"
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

/// §5: an absent destination is created safely, the attempt is recorded
/// with the boundary Activation as its cause, and the Publish's terminal
/// disposition admits the successors that declare it.
#[test]
fn a_publish_to_an_absent_destination_resolves_and_admits_its_successor() {
    let project = project();
    let (payload, sound) = awaken(&project, &publishes("released/"));
    assert!(sound, "{payload:?}");
    assert_eq!(disposition_of(&payload, "release"), "resolved");
    assert_eq!(disposition_of(&payload, "announce"), "resolved");
    assert_eq!(disposition_of(&payload, "diagnose"), "<never visited>");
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
    assert_eq!(disposition_of(&payload, "announce"), "<never visited>");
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
/// `publish_ambiguous`. Its progress is retained, a Summon that declares the
/// outcome claims it, and no second Publish follows automatically — the
/// graph layer refuses to author one at all.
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

    assert!(sound, "the claimed ambiguity is diagnosed: {payload:?}");
    assert_eq!(disposition_of(&payload, "release"), "publish_ambiguous");
    let outcome = &payload.outcome;
    assert_eq!(
        outcome.frontier,
        crate::awaken_command::OutcomeFrontier::Closed
    );
    assert_eq!((outcome.pending, outcome.ambiguous), (0, 0));
    assert_eq!(outcome.success_fraction.as_deref(), Some("1/1"));
    assert_eq!(
        disposition_of(&payload, "diagnose"),
        "resolved",
        "diagnosis, notification and review are ordinary claimants"
    );
    assert_eq!(disposition_of(&payload, "announce"), "<never visited>");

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
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
        "name = \"ci\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\n",
        "command = [\"sh\", \"-c\", \"echo hi > out/one.txt\"]\n",
        "binding = [{ kind = \"create\", path = \"/out/\" }]\n",
        "slots.only = { path = \"/out/one.txt\", kind = \"file\" }\n",
        "\n",
        "[ritual.summon.release]\nafter = [\"build\"]\n",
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
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"absent\", \"absent.toml\", \"allowed\", \"attempts\", \"elsewhere\", \"incoming\", \"live\", \"moved\", \"note.txt\", \"out\", \"r.toml\", \"real\", \"released\", \"subject.txt\", \"view\", \"work\"]\n"),
        )
        .unwrap();

    let moved = enclosing.path().join("moved");
    let ritual = format!(
        concat!(
            giwri_grammar::schema_line!(),
            "\n",
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"ci\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\n",
            "command = [\"sh\", \"-c\", \"echo hi > dist/out.txt && mv '{from}' '{to}'\"]\n",
            "binding = [{{ kind = \"create\", path = \"/dist/\" }}]\n",
            "slots.artifacts = {{ path = \"/dist/\", kind = \"tree\" }}\n",
            "\n",
            "[ritual.summon.release]\nafter = [\"build\"]\n",
            "publish = {{ from = \"build.artifacts\", destination = \"out/\" }}\n",
            "\n[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
            "when = {{ producer = \"release\", disposition = \"execution_failed\" }}\n",
        ),
        from = root.display(),
        to = moved.display(),
    );
    let path = write_ritual(&root, &ritual);
    let (payload, sound) = run(&root, &path, &[], true, &[], &mut Vec::new())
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
        "the refusal is an ordinary disposition a successor may claim"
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
                DurabilityObservation::by(recorder),
                workspace.path(),
                &mut Vec::new(),
            )
            .ok()?;
            (disposition_of(&payload, "release") == "publish_ambiguous")
                .then_some((project, payload, sound))
        })
        .expect("an interruption reached the Publish attempt record");

    assert!(sound, "the claimed ambiguity is diagnosed: {payload:?}");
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
    // Nothing claims the ambiguity here, so it is a leaf the summary names.
    let unclaimed = publishes("released/inner/").replace(
        ", { producer = \"release\", disposition = \"publish_ambiguous\" }",
        "",
    );
    let (ambiguous, _) = awaken(&unstable, &unclaimed);
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

    assert_eq!(disposition_of(&ambiguous, "release"), "publish_ambiguous");
    let summary = render_summary(&ambiguous);
    assert!(summary.contains("publish_ambiguous"), "{summary}");
    assert!(
        summary.contains(
            "no automatic re-Publish — a Summon may claim it for diagnosis, Capture, notification, or review"
        ),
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

/// The same law for a merge, which may create nothing at all: replacing a
/// file is a mutation, so an attempt that could not be recorded is ambiguous
/// and names the path it replaced.
#[test]
fn a_merge_whose_attempt_cannot_be_recorded_is_ambiguous_and_names_what_it_replaced() {
    let workspace = TempDir::new().expect("a temporary workspace");
    let text = concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "merge-back"
entries = ["edit"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.edit]
command = ["sh", "-c", "set -e; cp -R in/project out/work; chmod -R u+w out/work; echo new > out/work/incoming/edited"]
input = [{ from = "project.capture", target = "/in/project", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }
[ritual.summon.release]
publish = { from = "edit.work", destination = ".", mode = "merge", base = "project.capture" }
"#
    );
    let (project, payload) = (1..40)
        .find_map(|nth| {
            let project = project();
            std::fs::create_dir_all(project.path().join("incoming")).unwrap();
            std::fs::write(project.path().join("incoming/edited"), "old\n").unwrap();
            let path = write_ritual(project.path(), text);
            let recorder = Arc::new(StopAtNthTransaction::new(
                RegistryFailPoint::BeforeFinalizationBarrier,
                nth,
            ));
            let (payload, _) = run_observed(
                &held(project.path()),
                &path,
                &[],
                true,
                &[],
                DurabilityObservation::by(recorder),
                workspace.path(),
                &mut Vec::new(),
            )
            .ok()?;
            (disposition_of(&payload, "release") == "publish_ambiguous")
                .then_some((project, payload))
        })
        .expect("an interruption reached the Publish attempt record");
    let visit = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "release")
        .expect("the Publish was visited");
    assert_eq!(
        visit.created,
        Some(1),
        "the replaced path is what the attempt established"
    );
    assert_eq!(
        std::fs::read_to_string(project.path().join("incoming/edited")).unwrap(),
        "new\n"
    );
}
