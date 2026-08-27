//! `giwri ritual …`: registration, status, and revision creation against the
//! definition-revision store.
//!
//! Every subcommand here but `verify` takes exactly one plain positional
//! Ritual document path (no `--file` alternative), and all of them read the
//! global `--project` flag as the project root the store is rooted under,
//! defaulting to the current directory. The command spelling is deliberately
//! transitional; the semantic distinction between content correspondence and
//! provenance is not.

use crate::cli::RitualCommand;
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::error_code;
use crate::execute::render_success;
use giwri_core::{DefinitionRevisionId, LogicalPath};
use giwri_definition::{DocumentIdentity, Name, ValidatedRitual};
use giwri_lore::{
    DefinitionRevisionRecord, DivergedDomain, Divergence, IdenticalContentPolicy, ImportOutcome,
    ImportPlan, LoreError, LoreErrorKind, LoreStore, ProvenanceNote, RitualRegistration,
    RitualStatus, StoreAudit,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The four content identities a revision record carries, rendered as their
/// canonical `domain:algorithm:hex` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevisionIdentityPayload {
    pub definition_text: String,
    pub normalized_definition: String,
    pub normalized_fault_overlay: Option<String>,
    pub normalized_run_metadata: Option<String>,
}

fn revision_identity_payload(record: &DefinitionRevisionRecord) -> RevisionIdentityPayload {
    RevisionIdentityPayload {
        definition_text: record.definition_text.to_string(),
        normalized_definition: record.normalized_definition.to_string(),
        normalized_fault_overlay: record
            .normalized_fault_overlay
            .map(|digest| digest.to_string()),
        normalized_run_metadata: record
            .normalized_run_metadata
            .map(|digest| digest.to_string()),
    }
}

/// The `--json` payload of a successful `ritual track`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualTrackPayload {
    pub lineage: String,
    pub name: String,
    pub tracked_path: String,
    pub root_revision: String,
    pub identity: RevisionIdentityPayload,
}

fn track_payload(registration: &RitualRegistration) -> RitualTrackPayload {
    RitualTrackPayload {
        lineage: registration.ritual.lineage.to_string(),
        name: registration.ritual.name.as_str().to_owned(),
        tracked_path: registration.ritual.tracked_path.as_str().to_owned(),
        root_revision: registration.root_revision.revision.to_string(),
        identity: revision_identity_payload(&registration.root_revision),
    }
}

fn track_summary_line(registration: &RitualRegistration) -> String {
    format!(
        "tracked: {} ({}) at {}",
        registration.ritual.name, registration.ritual.lineage, registration.root_revision.revision
    )
}

/// Two-level semantic divergence of one tracked working definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DivergencePayload {
    pub level: String,
    pub diverged_domains: Vec<String>,
}

fn divergence_payload(divergence: &Divergence) -> DivergencePayload {
    match divergence {
        Divergence::Clean => DivergencePayload {
            level: "clean".to_owned(),
            diverged_domains: Vec::new(),
        },
        Divergence::TextuallyDiverged => DivergencePayload {
            level: "textually_diverged".to_owned(),
            diverged_domains: Vec::new(),
        },
        Divergence::SemanticallyDiverged(domains) => DivergencePayload {
            level: "semantically_diverged".to_owned(),
            diverged_domains: domains
                .iter()
                .map(|domain| domain.as_str().to_owned())
                .collect(),
        },
    }
}

/// The `--json` payload of a successful `ritual status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualStatusPayload {
    pub tracked: bool,
    pub name: Option<String>,
    pub lineage: Option<String>,
    pub head_revision: Option<String>,
    pub divergence: Option<DivergencePayload>,
    /// Revision observations carrying exactly the same authored bytes.
    /// Equality is correspondence only and does not claim provenance.
    pub content_matches: Vec<String>,
    pub definition_text: Option<String>,
}

fn status_payload(status: &RitualStatus) -> RitualStatusPayload {
    match status {
        RitualStatus::Tracked {
            ritual,
            head: _,
            divergence,
        } => RitualStatusPayload {
            tracked: true,
            name: Some(ritual.name.as_str().to_owned()),
            lineage: Some(ritual.lineage.to_string()),
            head_revision: Some(ritual.head.to_string()),
            divergence: Some(divergence_payload(divergence)),
            content_matches: Vec::new(),
            definition_text: None,
        },
        RitualStatus::Untracked {
            content_matches,
            definition_text,
        } => RitualStatusPayload {
            tracked: false,
            name: None,
            lineage: None,
            head_revision: None,
            divergence: None,
            content_matches: content_matches
                .iter()
                .map(|record| record.revision.to_string())
                .collect(),
            definition_text: Some(definition_text.to_string()),
        },
    }
}

fn render_match_ids(matches: &[DefinitionRevisionRecord]) -> String {
    matches
        .iter()
        .map(|record| record.revision.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn status_summary_line(status: &RitualStatus) -> String {
    match status {
        RitualStatus::Tracked {
            ritual,
            head: _,
            divergence,
        } => {
            let base = format!("tracked: {} ({})", ritual.name, ritual.lineage);
            match divergence {
                Divergence::Clean => format!("{base} -- clean"),
                Divergence::TextuallyDiverged => {
                    format!("{base} -- textually diverged, semantically identical")
                }
                Divergence::SemanticallyDiverged(domains) => {
                    let names = domains
                        .iter()
                        .map(|domain| domain.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    if domains.contains(&DivergedDomain::Ritual) {
                        format!("{base} -- unregistered workflow changes: {names}")
                    } else {
                        format!("{base} -- registered identity changed: {names}")
                    }
                }
            }
        }
        RitualStatus::Untracked {
            content_matches, ..
        } if content_matches.is_empty() => {
            "untracked -- no exact-content correspondence".to_owned()
        }
        RitualStatus::Untracked {
            content_matches, ..
        } => format!(
            "untracked -- exact content matches {} recorded revision(s): {}",
            content_matches.len(),
            render_match_ids(content_matches)
        ),
    }
}

/// The `--json` payload of a successful `ritual record`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualRecordPayload {
    pub revision: String,
    pub lineage: String,
    pub parents: Vec<String>,
    pub identity: RevisionIdentityPayload,
}

fn record_payload(record: &DefinitionRevisionRecord) -> RitualRecordPayload {
    RitualRecordPayload {
        revision: record.revision.to_string(),
        lineage: record.lineage.to_string(),
        parents: record.parents.iter().map(ToString::to_string).collect(),
        identity: revision_identity_payload(record),
    }
}

fn record_summary_line(record: &DefinitionRevisionRecord) -> String {
    format!(
        "recorded: {} ({} parent(s))",
        record.revision,
        record.parents.len()
    )
}

/// The `--json` payload of a successful `ritual snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualSnapshotPayload {
    pub revision: String,
    pub lineage: String,
    pub binding: String,
    pub identity: RevisionIdentityPayload,
    pub note: Option<String>,
}

fn snapshot_payload(record: &DefinitionRevisionRecord) -> RitualSnapshotPayload {
    RitualSnapshotPayload {
        revision: record.revision.to_string(),
        lineage: record.lineage.to_string(),
        binding: "unbound".to_owned(),
        identity: revision_identity_payload(record),
        note: record
            .provenance_note
            .as_ref()
            .map(|note| note.as_str().to_owned()),
    }
}

fn snapshot_summary_line(record: &DefinitionRevisionRecord) -> String {
    match &record.provenance_note {
        Some(note) => format!("snapshot: {} (unbound) -- {note}", record.revision),
        None => format!("snapshot: {} (unbound)", record.revision),
    }
}

/// The `--json` payload of a successful `ritual import`, discriminated by
/// what the import did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum RitualImportPayload {
    /// Exact authored bytes already occur in these revision observations.
    /// This reports content correspondence, not origin.
    ContentMatched { revisions: Vec<String> },
    /// The definition was established as the root of a new local lineage.
    NewRoot {
        lineage: String,
        name: String,
        tracked_path: String,
        revision: String,
        identity: RevisionIdentityPayload,
    },
    /// A provenance-incomplete revision was preserved.
    Apocryphal {
        revision: String,
        identity: RevisionIdentityPayload,
    },
}

fn import_payload(outcome: &ImportOutcome) -> RitualImportPayload {
    match outcome {
        ImportOutcome::ContentMatched(matches) => RitualImportPayload::ContentMatched {
            revisions: matches
                .iter()
                .map(|record| record.revision.to_string())
                .collect(),
        },
        ImportOutcome::RootEstablished(registration) => RitualImportPayload::NewRoot {
            lineage: registration.ritual.lineage.to_string(),
            name: registration.ritual.name.as_str().to_owned(),
            tracked_path: registration.ritual.tracked_path.as_str().to_owned(),
            revision: registration.root_revision.revision.to_string(),
            identity: revision_identity_payload(&registration.root_revision),
        },
        ImportOutcome::ApocryphalPreserved(record) => RitualImportPayload::Apocryphal {
            revision: record.revision.to_string(),
            identity: revision_identity_payload(record),
        },
    }
}

fn import_summary_line(outcome: &ImportOutcome) -> String {
    match outcome {
        ImportOutcome::ContentMatched(matches) => format!(
            "exact content matches {} recorded revision(s): {}",
            matches.len(),
            render_match_ids(matches)
        ),
        ImportOutcome::RootEstablished(registration) => format!(
            "new root: {} ({}) at {}",
            registration.ritual.name,
            registration.ritual.lineage,
            registration.root_revision.revision
        ),
        ImportOutcome::ApocryphalPreserved(record) => format!("apocryphal: {}", record.revision),
    }
}

/// One thing `ritual verify` found wrong, carrying the same stable machine
/// code the equivalent command failure would have carried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreProblemPayload {
    pub code: String,
    pub location: String,
    pub message: String,
}

/// The `--json` payload of `ritual verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualVerifyPayload {
    pub sound: bool,
    pub revisions: usize,
    pub rituals: usize,
    pub snapshots: usize,
    pub problems: Vec<StoreProblemPayload>,
}

fn verify_payload(audit: &StoreAudit) -> RitualVerifyPayload {
    RitualVerifyPayload {
        sound: audit.is_clean(),
        revisions: audit.revisions,
        rituals: audit.rituals,
        snapshots: audit.snapshots,
        problems: audit
            .problems
            .iter()
            .map(|problem| {
                let error = GiwriError::from(problem.clone());
                StoreProblemPayload {
                    code: error_code::code(&error).to_owned(),
                    location: problem.location().to_owned(),
                    message: problem.kind().to_string(),
                }
            })
            .collect(),
    }
}

fn verify_summary_line(payload: &RitualVerifyPayload) -> String {
    let counted = format!(
        "audited: {} revision(s), {} tracked Ritual(s), {} preserved definition(s)",
        payload.revisions, payload.rituals, payload.snapshots
    );
    if payload.problems.is_empty() {
        return format!("{counted} -- sound");
    }
    let mut rendered = format!("{counted} -- {} problem(s)", payload.problems.len());
    for problem in &payload.problems {
        let _ = write!(
            rendered,
            "\n  {}: {}: {}",
            problem.code, problem.location, problem.message
        );
    }
    rendered
}

fn absolute(path: &Path) -> PathBuf {
    lexically_normalized(&std::path::absolute(path).expect("the current directory is available"))
}

fn lexically_normalized(path: &Path) -> PathBuf {
    let mut kept: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        if component == Component::ParentDir {
            if matches!(kept.last(), Some(Component::Normal(_))) {
                kept.pop();
            }
        } else {
            kept.push(component);
        }
    }
    kept.iter().collect()
}

fn canonicalize_for_containment(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| absolute(path))
}

fn tracked_path_of(project_root: &Path, path: &Path) -> Result<LogicalPath, GiwriError> {
    let root = canonicalize_for_containment(project_root);
    let file = canonicalize_for_containment(path);
    let relative = file.strip_prefix(&root).map_err(|_| {
        GiwriError::from(CliError::new(
            path.display().to_string(),
            CliErrorKind::PathOutsideProject,
        ))
    })?;
    let relative_str = relative
        .to_str()
        .expect("argv is already valid UTF-8, and resolving it does not corrupt that");
    let normalized = relative_str.replace(std::path::MAIN_SEPARATOR, "/");
    LogicalPath::new(normalized).map_err(|source| {
        GiwriError::from(CliError::new(
            path.display().to_string(),
            CliErrorKind::MalformedTrackedPath(source),
        ))
    })
}

fn read_text(path: &Path) -> Result<String, GiwriError> {
    fs::read_to_string(path)
        .map_err(|source| {
            CliError::new(
                path.display().to_string(),
                CliErrorKind::UnreadableFile(source.to_string()),
            )
        })
        .map_err(GiwriError::from)
}

fn read_and_validate(path: &Path) -> Result<String, GiwriError> {
    let text = read_text(path)?;
    let (_, document) = DocumentIdentity::compute(&text)?;
    ValidatedRitual::validate(document.ritual)?;
    Ok(text)
}

fn parse_name(location: &str, value: &str) -> Result<Name, GiwriError> {
    Name::new(value)
        .map_err(|source| CliError::new(location, CliErrorKind::InvalidRitualName(source)))
        .map_err(GiwriError::from)
}

fn parse_note(value: Option<&str>) -> Result<Option<ProvenanceNote>, GiwriError> {
    value
        .map(|text| {
            ProvenanceNote::new(text)
                .map_err(|source| {
                    CliError::new("--note", CliErrorKind::InvalidProvenanceNote(source))
                })
                .map_err(GiwriError::from)
        })
        .transpose()
}

fn parse_revision_id(value: &str) -> Result<DefinitionRevisionId, GiwriError> {
    value
        .parse()
        .map_err(|source| CliError::new("--expect-head", CliErrorKind::MalformedRevisionId(source)))
        .map_err(GiwriError::from)
}

fn current_head(
    store: &LoreStore,
    tracked_path: &LogicalPath,
) -> Result<DefinitionRevisionId, GiwriError> {
    let ritual = store.registered_ritual(tracked_path)?.ok_or_else(|| {
        GiwriError::from(LoreError::new(
            tracked_path.as_str().to_owned(),
            LoreErrorKind::RitualNotTracked(tracked_path.as_str().to_owned()),
        ))
    })?;
    Ok(ritual.head)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RitualReport {
    pub rendered: String,
    pub sound: bool,
}

impl RitualReport {
    fn sound(rendered: String) -> Self {
        Self {
            rendered,
            sound: true,
        }
    }
}

fn require_project_root(project_root: &Path) -> Result<(), GiwriError> {
    if project_root.is_dir() {
        Ok(())
    } else {
        Err(GiwriError::from(CliError::new(
            project_root.display().to_string(),
            CliErrorKind::ProjectRootMissing,
        )))
    }
}

/// Runs one `ritual` action and returns its already-rendered report.
///
/// # Errors
///
/// Returns a located CLI or store error when the requested operation cannot
/// be completed.
pub fn run(
    json: bool,
    project: Option<&Path>,
    action: &RitualCommand,
) -> Result<RitualReport, GiwriError> {
    let root = project.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    require_project_root(&root)?;
    match action {
        RitualCommand::Track { path, name } => run_track(json, &root, path, name),
        RitualCommand::Status { path } => run_status(json, &root, path),
        RitualCommand::Record {
            path,
            expect_head,
            allow_identical,
        } => run_record(json, &root, path, expect_head.as_deref(), *allow_identical),
        RitualCommand::Snapshot { path, note } => run_snapshot(json, &root, path, note.as_deref()),
        RitualCommand::Import {
            path,
            new_root,
            name,
            note,
        } => run_import(
            json,
            &root,
            path,
            *new_root,
            name.as_deref(),
            note.as_deref(),
        ),
        RitualCommand::Verify => run_verify(json, &root),
    }
}

fn run_track(
    json: bool,
    project_root: &Path,
    path: &Path,
    name: &str,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let name = parse_name("--name", name)?;
    let text = read_and_validate(path)?;
    let store = LoreStore::initialize_project(project_root)?;
    let registration = store.track(&tracked_path, &name, &text)?;
    let payload = track_payload(&registration);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| track_summary_line(&registration),
    )))
}

fn run_status(json: bool, project_root: &Path, path: &Path) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let text = read_text(path)?;
    let store = LoreStore::open_project(project_root)?;
    let status = store.status(&tracked_path, &text)?;
    let payload = status_payload(&status);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| status_summary_line(&status),
    )))
}

fn run_record(
    json: bool,
    project_root: &Path,
    path: &Path,
    expect_head: Option<&str>,
    allow_identical: bool,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let text = read_and_validate(path)?;
    let store = LoreStore::open_project(project_root)?;
    let expected_head = match expect_head {
        Some(raw) => parse_revision_id(raw)?,
        None => current_head(&store, &tracked_path)?,
    };
    let policy = if allow_identical {
        IdenticalContentPolicy::Record
    } else {
        IdenticalContentPolicy::Refuse
    };
    let record = store.record_revision(&tracked_path, &text, expected_head, policy)?;
    let payload = record_payload(&record);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| record_summary_line(&record),
    )))
}

fn run_snapshot(
    json: bool,
    project_root: &Path,
    path: &Path,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let tracked_path = tracked_path_of(project_root, path)?;
    let text = read_text(path)?;
    let store = LoreStore::open_project(project_root)?;
    let note = parse_note(note)?;
    let record = store.snapshot_unbound(&tracked_path, &text, note.as_ref())?;
    let payload = snapshot_payload(&record);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| snapshot_summary_line(&record),
    )))
}

fn run_import(
    json: bool,
    project_root: &Path,
    path: &Path,
    new_root: bool,
    name: Option<&str>,
    note: Option<&str>,
) -> Result<RitualReport, GiwriError> {
    let text = read_text(path)?;
    let store = LoreStore::initialize_project(project_root)?;
    let note = parse_note(note)?;
    let plan = if new_root {
        let tracked_path = tracked_path_of(project_root, path)?;
        let name = parse_name(
            "--name",
            name.expect("clap requires --name whenever --new-root is given"),
        )?;
        ImportPlan::EstablishNewRoot { tracked_path, name }
    } else {
        ImportPlan::PreserveApocryphal
    };
    let outcome = store.import(&text, &plan, note.as_ref())?;
    let payload = import_payload(&outcome);
    Ok(RitualReport::sound(render_success(
        json,
        Vec::new(),
        payload,
        |_| import_summary_line(&outcome),
    )))
}

fn run_verify(json: bool, project_root: &Path) -> Result<RitualReport, GiwriError> {
    let store = LoreStore::open_project(project_root)?;
    let payload = verify_payload(&store.audit()?);
    let sound = payload.sound;
    Ok(RitualReport {
        rendered: render_success(json, Vec::new(), payload, verify_summary_line),
        sound,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execute::execute;
    use std::fs;
    use tempfile::TempDir;

    const BASE: &str = concat!(
        "giwri_schema = \"0.0.1\"\n\n",
        "[ritual]\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );
    const EDITED: &str = concat!(
        "giwri_schema = \"0.0.1\"\n\n",
        "[ritual]\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\", \"release\"]\n",
    );
    const INVALID_GRAPH: &str = concat!(
        "giwri_schema = \"0.0.1\"\n[ritual]\nname = \"r\"\nentries = [\"a\", \"b\"]\n",
        "[ritual.summon.a]\ncommand = [\"true\"]\n",
        "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
        "[ritual.summon.b]\ncommand = [\"true\"]\n",
        "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n",
    );

    fn run_args(args: &[&str]) -> (String, String) {
        let (stdout, stderr, _) = run_args_with_status(args);
        (stdout, stderr)
    }

    fn run_args_with_status(args: &[&str]) -> (String, String, std::process::ExitCode) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = execute(args, &mut out, &mut err);
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
            status,
        )
    }

    fn write(project: &Path, relative: &str, text: &str) -> PathBuf {
        let full = project.join(relative);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        full
    }

    #[test]
    fn tracked_lifecycle_exercises_clean_textual_semantic_and_record_paths() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();

        let (track_out, track_err) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            path,
            "--name",
            "ci",
        ]);
        assert!(track_err.is_empty());
        assert!(track_out.starts_with("tracked: ci ("));

        let clean = run_args(&["giwri", "--project", root, "ritual", "status", path]).0;
        assert!(clean.contains("clean"));

        fs::write(&file, format!("# comment\n{BASE}")).unwrap();
        let textual = run_args(&["giwri", "--project", root, "ritual", "status", path]).0;
        assert!(textual.contains("textually diverged, semantically identical"));

        fs::write(&file, EDITED).unwrap();
        let semantic = run_args(&["giwri", "--project", root, "ritual", "status", path]).0;
        assert!(semantic.contains("unregistered workflow changes: ritual"));

        let recorded = run_args(&["giwri", "--project", root, "ritual", "record", path]).0;
        assert!(recorded.starts_with("recorded: "));

        let identical_refused = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "record",
            path,
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&identical_refused).unwrap()["error"]["code"],
            "identical_content"
        );
        let allowed = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "record",
            path,
            "--allow-identical",
        ])
        .0;
        assert!(allowed.starts_with("recorded: "));
    }

    #[test]
    fn metadata_divergence_uses_non_workflow_wording_and_json_payload() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            path,
            "--name",
            "ci",
        ]);
        fs::write(&file, format!("{BASE}\n[metadata]\nowner = \"platform\"\n")).unwrap();

        let human = run_args(&["giwri", "--project", root, "ritual", "status", path]).0;
        assert!(human.contains("registered identity changed: run_metadata"));
        let json = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            path,
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["payload"]["divergence"]["level"],
            "semantically_diverged"
        );
    }

    #[test]
    fn untracked_status_reports_content_correspondence_not_origin() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let tracked = write(project.path(), "ci.toml", BASE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            tracked.to_str().unwrap(),
            "--name",
            "ci",
        ]);
        let copy = write(project.path(), "copy.toml", BASE);

        let human = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "status",
            copy.to_str().unwrap(),
        ])
        .0;
        assert!(human.contains("exact content matches 1 recorded revision(s)"));
        assert!(!human.contains("origin"));

        let json = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            copy.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            value["payload"]["content_matches"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        fs::write(&copy, EDITED).unwrap();
        let unknown = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "status",
            copy.to_str().unwrap(),
        ])
        .0;
        assert!(unknown.contains("no exact-content correspondence"));
    }

    #[test]
    fn import_reports_correspondence_and_new_roots_never_infer_provenance() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let tracked = write(project.path(), "ci.toml", BASE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            tracked.to_str().unwrap(),
            "--name",
            "ci",
        ]);
        let copy = write(project.path(), "copy.toml", BASE);

        let json = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            copy.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["payload"]["outcome"], "content_matched");
        assert_eq!(value["payload"]["revisions"].as_array().unwrap().len(), 1);

        let human = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "import",
            copy.to_str().unwrap(),
        ])
        .0;
        assert!(human.starts_with("exact content matches 1 recorded revision(s): "));
        assert!(!human.contains("origin"));

        let second = write(project.path(), "second.toml", BASE);
        let new_root = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            second.to_str().unwrap(),
            "--new-root",
            "--name",
            "second",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&new_root).unwrap();
        assert_eq!(value["payload"]["outcome"], "new_root");
        assert_eq!(value["payload"]["name"], "second");
    }

    #[test]
    fn unknown_import_snapshot_and_notes_cover_apocryphal_paths() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let unknown = write(project.path(), "unknown.toml", EDITED);

        let imported = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "import",
            unknown.to_str().unwrap(),
            "--note",
            "pasted from elsewhere",
        ])
        .0;
        assert!(imported.starts_with("apocryphal: "));

        let tracked = write(project.path(), "tracked.toml", BASE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            tracked.to_str().unwrap(),
            "--name",
            "tracked",
        ]);
        fs::write(&tracked, EDITED).unwrap();
        let noted = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "snapshot",
            tracked.to_str().unwrap(),
            "--note",
            "raw edit",
        ])
        .0;
        assert!(noted.contains("(unbound) -- raw edit"));
        let plain = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "snapshot",
            tracked.to_str().unwrap(),
        ])
        .0;
        assert!(plain.contains("(unbound)"));
    }

    #[test]
    fn verify_reports_sound_and_broken_stores() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci",
        ]);

        let (sound, _, sound_status) =
            run_args_with_status(&["giwri", "--project", root, "ritual", "verify"]);
        assert!(sound.contains("-- sound"));
        assert_eq!(sound_status, std::process::ExitCode::from(0));

        let lore = project
            .path()
            .join(giwri_lore::ENGINE_STATE_DIRECTORY)
            .join("lore");
        let snapshot = fs::read_dir(lore.join("snapshots"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(snapshot, b"corrupt").unwrap();
        let (broken, _, broken_status) =
            run_args_with_status(&["giwri", "--json", "--project", root, "ritual", "verify"]);
        let value: serde_json::Value = serde_json::from_str(&broken).unwrap();
        assert_eq!(value["payload"]["sound"], false);
        assert_eq!(broken_status, std::process::ExitCode::from(1));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn stale_head_invalid_inputs_and_missing_project_are_typed_failures() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();
        let tracked = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            path,
            "--name",
            "ci",
        ])
        .0;
        let tracked_value: serde_json::Value = serde_json::from_str(&tracked).unwrap();
        let stale = tracked_value["payload"]["root_revision"].as_str().unwrap();
        fs::write(&file, EDITED).unwrap();
        run_args(&["giwri", "--project", root, "ritual", "record", path]);
        fs::write(&file, BASE).unwrap();
        let stale_result = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "record",
            path,
            "--expect-head",
            stale,
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&stale_result).unwrap()["error"]["code"],
            "expected_head_mismatch"
        );

        let malformed = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "record",
            path,
            "--expect-head",
            "nope",
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&malformed).unwrap()["error"]["code"],
            "malformed_revision_id"
        );

        let invalid_name = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            path,
            "--new-root",
            "--name",
            "not a name",
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&invalid_name).unwrap()["error"]["code"],
            "invalid_ritual_name"
        );

        let invalid_note = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "snapshot",
            path,
            "--note",
            "",
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&invalid_note).unwrap()["error"]["code"],
            "invalid_provenance_note"
        );

        let absent = project.path().join("absent-project");
        let absent_root = absent.to_str().unwrap();
        let missing_project = run_args(&[
            "giwri",
            "--json",
            "--project",
            absent_root,
            "ritual",
            "verify",
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&missing_project).unwrap()["error"]["code"],
            "project_root_missing"
        );
    }

    #[test]
    fn file_and_graph_failures_and_untracked_record_are_preserved() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let missing = project.path().join("missing.toml");
        let unreadable = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            missing.to_str().unwrap(),
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&unreadable).unwrap()["error"]["code"],
            "unreadable_file"
        );

        let invalid = write(project.path(), "invalid.toml", INVALID_GRAPH);
        let invalid_result = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            invalid.to_str().unwrap(),
            "--name",
            "invalid",
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&invalid_result).unwrap()["error"]["code"],
            "entry_has_incoming_edge"
        );

        let plain = write(project.path(), "plain.toml", BASE);
        LoreStore::initialize_project(project.path()).unwrap();
        let untracked_record = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "record",
            plain.to_str().unwrap(),
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&untracked_record).unwrap()["error"]["code"],
            "ritual_not_tracked"
        );
    }

    #[test]
    fn paths_outside_project_and_parent_components_are_handled() {
        let project = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let outside_file = write(outside.path(), "ci.toml", BASE);
        let rejected = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            outside_file.to_str().unwrap(),
        ])
        .0;
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&rejected).unwrap()["error"]["code"],
            "path_outside_project"
        );

        write(project.path(), "sub/marker.toml", BASE);
        let file = write(project.path(), "ci.toml", BASE);
        let spelled = project.path().join("sub/../ci.toml");
        let tracked = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            spelled.to_str().unwrap(),
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&tracked).unwrap();
        assert_eq!(value["payload"]["tracked_path"], "ci.toml");
        let _ = file;
    }

    #[test]
    fn payload_helpers_round_trip_all_shapes() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", giwri_definition::WORKED_EXAMPLE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci",
        ]);
        let store = LoreStore::open_project(project.path()).unwrap();
        let ritual = store
            .registered_ritual(&LogicalPath::new("ci.toml").unwrap())
            .unwrap()
            .unwrap();
        let record = store.revision(ritual.head).unwrap();

        let track = track_payload(&RitualRegistration {
            ritual: ritual.clone(),
            root_revision: record.clone(),
        });
        assert_eq!(
            serde_json::from_str::<RitualTrackPayload>(&serde_json::to_string(&track).unwrap())
                .unwrap(),
            track
        );
        let record_payload_value = record_payload(&record);
        assert_eq!(
            serde_json::from_str::<RitualRecordPayload>(
                &serde_json::to_string(&record_payload_value).unwrap()
            )
            .unwrap(),
            record_payload_value
        );
        let snapshot = snapshot_payload(&record);
        assert_eq!(
            serde_json::from_str::<RitualSnapshotPayload>(
                &serde_json::to_string(&snapshot).unwrap()
            )
            .unwrap(),
            snapshot
        );
        let tracked_status = status_payload(&RitualStatus::Tracked {
            ritual: ritual.clone(),
            head: Box::new(record.clone()),
            divergence: Divergence::SemanticallyDiverged(vec![DivergedDomain::FaultOverlay]),
        });
        assert_eq!(
            serde_json::from_str::<RitualStatusPayload>(
                &serde_json::to_string(&tracked_status).unwrap()
            )
            .unwrap(),
            tracked_status
        );
        let untracked_status = status_payload(&RitualStatus::Untracked {
            content_matches: vec![record.clone()],
            definition_text: record.definition_text,
        });
        assert_eq!(untracked_status.content_matches.len(), 1);

        for import in [
            import_payload(&ImportOutcome::ContentMatched(vec![record.clone()])),
            import_payload(&ImportOutcome::RootEstablished(Box::new(
                RitualRegistration {
                    ritual,
                    root_revision: record.clone(),
                },
            ))),
            import_payload(&ImportOutcome::ApocryphalPreserved(Box::new(record))),
        ] {
            assert_eq!(
                serde_json::from_str::<RitualImportPayload>(
                    &serde_json::to_string(&import).unwrap()
                )
                .unwrap(),
                import
            );
        }
    }

    #[test]
    fn import_summary_renders_root_established() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", giwri_definition::WORKED_EXAMPLE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci",
        ]);
        let store = LoreStore::open_project(project.path()).unwrap();
        let ritual = store
            .registered_ritual(&LogicalPath::new("ci.toml").unwrap())
            .unwrap()
            .unwrap();
        let record = store.revision(ritual.head).unwrap();
        let outcome = ImportOutcome::RootEstablished(Box::new(RitualRegistration {
            ritual,
            root_revision: record,
        }));
        let line = import_summary_line(&outcome);
        assert!(line.starts_with("new root: "));
    }

    #[test]
    fn verify_summary_renders_problems() {
        let payload = RitualVerifyPayload {
            sound: false,
            revisions: 3,
            rituals: 1,
            snapshots: 2,
            problems: vec![StoreProblemPayload {
                code: "test_code".to_owned(),
                location: "test.toml".to_owned(),
                message: "something wrong".to_owned(),
            }],
        };
        let line = verify_summary_line(&payload);
        assert!(line.contains("1 problem(s)"));
        assert!(line.contains("test_code"));
        assert!(line.contains("test.toml"));
        assert!(line.contains("something wrong"));
    }

    #[test]
    fn tracked_path_rejects_outside_and_malformed_paths() {
        let project = TempDir::new().unwrap();
        let root = project.path();
        let outside = root.join("sub").join("..").join("..").join("escape");
        let error = tracked_path_of(root, &outside).unwrap_err();
        assert_eq!(error_code::code(&error), "path_outside_project");

        let error = tracked_path_of(root, root).unwrap_err();
        assert_eq!(error_code::code(&error), "malformed_tracked_path");
    }

    #[test]
    fn run_without_project_uses_current_directory_as_fallback() {
        let nowhere = TempDir::new().unwrap();
        let _guard = std::env::set_current_dir(nowhere.path());
        let action = RitualCommand::Verify;
        let error = run(false, None, &action).unwrap_err();
        assert_eq!(error_code::code(&error), "store_not_initialized");
    }

    #[test]
    fn report_and_helper_error_branches_are_exercised() {
        let report = RitualReport::sound("ok".to_owned());
        assert!(report.sound);
        assert_eq!(report.rendered, "ok");
        assert_eq!(report.clone(), report);
        assert!(format!("{report:?}").contains("RitualReport"));

        let project = TempDir::new().unwrap();
        let root = project.path();
        let missing_inside = root.join("missing/../ci.toml");
        assert_eq!(
            canonicalize_for_containment(&missing_inside),
            absolute(&missing_inside)
        );
        assert!(parse_note(None).unwrap().is_none());
        assert!(parse_name("name", "ci").is_ok());

        let store = LoreStore::initialize_project(root).unwrap();
        let error = current_head(&store, &LogicalPath::new("none.toml").unwrap()).unwrap_err();
        assert_eq!(error_code::code(&error), "ritual_not_tracked");
    }
}
