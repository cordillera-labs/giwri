//! 0.6 Ritual revision recording and history association: `ritual track`
//! and `ritual record` accept a consumer-declared Ritual, `invoke` links a
//! run to the revision whose normalized definition it matches, the link
//! survives a resume, and every reader shows the revision the run recorded.

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::super::unlinked_association_answer;
use super::explain_tests::{graph_instance, records, reported};
use super::overlay_tests::{UNFINISHED, agrees};
use super::resume_tests::{awaken_choosing, interrupted_with};
use super::tests::resume;
use crate::history_association::{AssociationAnswer, AssociationQuestion, AssociationRequest};
use crate::why_execution_command::RecordedQuestion;
use giwri_domain::{RecordId, RecordKind};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

const ONE: &str = concat!(
    giwri_grammar::schema_line!(),
    "[ritual]\nname = \"one\"\nentries = [\"a\"]\ndefault-runtime = \"local\"\n[ritual.runtime.local]\n[ritual.summon.a]\ncommand = [\"true\"]\n"
);

/// `giwri --json --project <root> ritual <args>`, in process.
fn ritual(root: &Path, args: &[&str]) -> (ExitCode, Value) {
    let mut command_line = vec![
        "giwri",
        "--json",
        "--project",
        root.to_str().unwrap(),
        "ritual",
    ];
    command_line.extend(args);
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = crate::execute(&command_line, &mut stdout, &mut stderr);
    (code, serde_json::from_slice(&stdout).unwrap())
}

/// Tracks `text` as the project's `r.toml` and declares the binding the
/// track reports, as an author pastes it. Returns the Root revision.
fn track(root: &Path, text: &str) -> RecordId {
    let path = write_ritual(root, text);
    let (code, tracked) = ritual(root, &["track", path.to_str().unwrap(), "--name", "r"]);
    assert_eq!(code, ExitCode::SUCCESS, "{tracked:#}");
    let payload = &tracked["payload"];
    assert_eq!(
        payload["identity"]["normalization_schema"],
        giwri_grammar::SCHEMA_VERSION
    );
    let manifest = root.join(giwri_grammar::vocabulary::documents::PROJECT_MANIFEST);
    let declared = std::fs::read_to_string(&manifest).unwrap();
    let stanza = payload["binding"]["toml"].as_str().unwrap();
    std::fs::write(&manifest, format!("{declared}\n{stanza}\n")).unwrap();
    payload["root_revision"].as_str().unwrap().parse().unwrap()
}

fn record(root: &Path, text: &str) -> RecordId {
    let path = write_ritual(root, text);
    let (code, recorded) = ritual(root, &["record", path.to_str().unwrap()]);
    assert_eq!(code, ExitCode::SUCCESS, "{recorded:#}");
    recorded["payload"]["revision"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// Every recorded instance's identity and revision link.
fn links(root: &Path) -> BTreeSet<(String, Option<String>)> {
    records(
        root,
        RecordKind::GraphInstance,
        giwri_engine::GraphInstanceRecord::decode,
    )
    .into_iter()
    .map(|instance| {
        (
            instance.id().to_string(),
            instance.ritual_revision().map(|id| id.to_string()),
        )
    })
    .collect()
}

/// Runs `text` with `request` and returns the new instance's revision link.
fn linked_run(
    root: &Path,
    text: &str,
    request: AssociationRequest,
    choose: &mut dyn FnMut(&AssociationQuestion) -> Result<AssociationAnswer, String>,
) -> Option<String> {
    let before = links(root);
    awaken_choosing(root, text, request, choose).expect("the run is admitted");
    let after = links(root);
    let [(_, revision)] = after
        .difference(&before)
        .cloned()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap_or_else(|_| panic!("one new GraphInstance"));
    revision
}

fn why_instance(root: &Path) -> Value {
    let answer = crate::why_execution_command::run_anchored(
        true,
        &held(root),
        RecordedQuestion::GraphInstance,
        &graph_instance(root),
    )
    .expect("the instance is explained");
    serde_json::from_str::<Value>(&answer).unwrap()["payload"].clone()
}

/// The whole path: track a 0.6 Ritual, run it linked, interrupt it, and
/// resume it. The `GraphInstance` names the revision, and `report`, `why
/// graph-instance` and the overlay all read it, before and after the
/// resume; the history still verifies.
#[test]
fn a_tracked_0_6_ritual_links_its_run_through_resume_and_every_reader() {
    let project = project();
    let marker = project.path().join("first-ran");
    let text = UNFINISHED
        .replace("__MARKER__", &marker.display().to_string())
        .replace("__POLICY__", "");
    let revision = track(project.path(), &text);
    interrupted_with(
        project.path(),
        &text,
        &marker,
        &[],
        AssociationRequest::Automatic,
        1,
    );
    let [(_, linked)] = links(project.path())
        .into_iter()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert_eq!(
        linked,
        Some(revision.to_string()),
        "the one matching revision is linked automatically"
    );
    for read in ["before", "after"] {
        let overlay = agrees(project.path(), &text);
        assert_eq!(
            overlay["ritual_revision"],
            revision.to_string(),
            "{read} the resume"
        );
        let (report, _) = reported(project.path());
        assert!(
            report["branches"].as_array().is_some(),
            "{read}: {report:#}"
        );
        assert_eq!(
            why_instance(project.path())["ritual_revision"],
            revision.to_string()
        );
        if read == "before" {
            resume(project.path()).expect("the linked branch resumes");
        }
    }
    let (code, verified) = ritual(project.path(), &["verify"]);
    assert_eq!(code, ExitCode::SUCCESS, "{verified:#}");
    assert_eq!(verified["payload"]["sound"], true);
}

/// Automatic association matches only a semantically identical 0.6
/// revision: a comment-only edit still links, a semantic edit asks the
/// no-match question and refuses the old revision by name, and recording
/// the edit makes it link to the new revision.
#[test]
fn association_matches_only_the_revision_a_0_6_document_normalizes_to() {
    let project = project();
    let root = project.path();
    let first = track(root, ONE);
    let mut unexpected = |question: &AssociationQuestion| -> Result<AssociationAnswer, String> {
        Err(format!("unexpectedly asked {question:?}"))
    };
    assert_eq!(
        linked_run(
            root,
            &format!("# a comment\n{ONE}"),
            AssociationRequest::Automatic,
            &mut unexpected
        ),
        Some(first.to_string())
    );
    let edited = ONE.replace("[\"true\"]", "[\"true\", \"again\"]");
    let mut asked = Vec::new();
    assert_eq!(
        linked_run(
            root,
            &edited,
            AssociationRequest::Automatic,
            &mut |question| {
                asked.push(question.clone());
                Ok(AssociationAnswer::Unlinked)
            }
        ),
        None
    );
    assert!(
        matches!(
            asked.as_slice(),
            [AssociationQuestion::NoMatchingRevision { .. }]
        ),
        "{asked:?}"
    );
    let refused = awaken_choosing(
        root,
        &edited,
        AssociationRequest::Revision(first),
        &mut unlinked_association_answer,
    )
    .unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("is not a semantically matching member"),
        "{refused}"
    );
    let second = record(root, &edited);
    assert_ne!(second, first);
    assert_eq!(
        linked_run(
            root,
            &edited,
            AssociationRequest::Automatic,
            &mut unexpected
        ),
        Some(second.to_string())
    );
    assert_eq!(
        linked_run(
            root,
            &edited,
            AssociationRequest::Revision(second),
            &mut unexpected
        ),
        Some(second.to_string())
    );
    let (_, status) = ritual(root, &["status", root.join("r.toml").to_str().unwrap()]);
    assert_eq!(status["payload"]["divergence"]["level"], "clean");
    assert!(
        status["payload"].get("schema_change").is_none(),
        "{status:#}"
    );
}

/// A linked consumer-declared instance's association is checked against
/// the identity of the text it pinned. When that text can no longer be
/// read, the association cannot be checked and the instance is reported as
/// unreadable history, not as unlinked.
#[test]
fn a_linked_instance_whose_pinned_text_is_damaged_cannot_be_explained() {
    let project = project();
    let root = project.path();
    track(root, ONE);
    linked_run(
        root,
        ONE,
        AssociationRequest::Automatic,
        &mut unlinked_association_answer,
    );
    let mut pending = vec![
        root.join(giwri_domain::ENGINE_STATE_DIRECTORY)
            .join("store")
            .join("objects"),
    ];
    let mut damaged = 0;
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if std::fs::read(&path).unwrap() == ONE.as_bytes() {
                std::fs::write(&path, b"not the definition").unwrap();
                damaged += 1;
            }
        }
    }
    assert!(damaged > 0, "the definition text is stored");
    let refused =
        crate::why_execution_command::run_report_anchored(true, &held(root), &graph_instance(root))
            .unwrap_err();
    assert_eq!(
        crate::error_code::code(&refused),
        "unreadable_recorded_history",
        "{refused}"
    );
    assert!(
        refused.to_string().contains("definition-text:b3:"),
        "the association check names the text it could not read: {refused}"
    );
}
