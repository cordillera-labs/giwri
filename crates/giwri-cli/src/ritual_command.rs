//! `giwri ritual …`: registration, status, and revision creation against the
//! definition-revision store.
//!
//! Every subcommand here takes exactly one plain positional Ritual document
//! path (no `--file` alternative) and reads the global `--project` flag as
//! the project root the store is rooted under, defaulting to the current
//! directory — a different meaning from the same flag on
//! `validate`/`inspect`/`why`, which is documented on [`crate::cli::Cli`].
//! The document's tracked identity is its path made relative to that root;
//! a document outside the root has nothing to be tracked as.
//!
//! `track` and `import` create the store on first use
//! ([`LoreStore::initialize_project`] adopts a store that is already there);
//! `status`, `commit`, and `snapshot` require one to already exist and
//! surface [`giwri_lore::LoreErrorKind::StoreNotInitialized`] as an ordinary
//! typed failure otherwise.

use crate::cli::RitualCommand;
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::execute::render_success;
use giwri_core::{DefinitionRevisionId, LogicalPath};
use giwri_definition::{DocumentIdentity, Name, ValidatedRitual};
use giwri_lore::{
    DefinitionRevisionRecord, Divergence, IdenticalContentPolicy, ImportOutcome, ImportPlan,
    LoreError, LoreErrorKind, LoreStore, ProvenanceNote, RitualRegistration, RitualStatus,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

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

/// How the working definition at one tracked path compares to its
/// registered head, or whether the store recognizes it by exact content at
/// all.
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
    pub recovered_origin: Option<String>,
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
            recovered_origin: None,
            definition_text: None,
        },
        RitualStatus::Untracked {
            recovered_origin,
            definition_text,
        } => RitualStatusPayload {
            tracked: false,
            name: None,
            lineage: None,
            head_revision: None,
            divergence: None,
            recovered_origin: recovered_origin
                .as_ref()
                .map(|record| record.revision.to_string()),
            definition_text: Some(definition_text.to_string()),
        },
    }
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
                    format!("{base} -- unregistered workflow changes: {names}")
                }
            }
        }
        RitualStatus::Untracked {
            recovered_origin, ..
        } => match recovered_origin {
            Some(record) => format!("untracked -- recovered origin {}", record.revision),
            None => "untracked -- apocryphal (unknown origin)".to_owned(),
        },
    }
}

/// The `--json` payload of a successful `ritual commit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RitualCommitPayload {
    pub revision: String,
    pub lineage: String,
    pub parents: Vec<String>,
    pub identity: RevisionIdentityPayload,
}

fn commit_payload(record: &DefinitionRevisionRecord) -> RitualCommitPayload {
    RitualCommitPayload {
        revision: record.revision.to_string(),
        lineage: record.lineage.to_string(),
        parents: record.parents.iter().map(ToString::to_string).collect(),
        identity: revision_identity_payload(record),
    }
}

fn commit_summary_line(record: &DefinitionRevisionRecord) -> String {
    format!(
        "committed: {} ({} parent(s))",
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
    /// Exact content identity recovered a revision the store already held.
    Recovered { revision: String, lineage: String },
    /// The definition was established as the root of a new local lineage.
    NewRoot {
        lineage: String,
        name: String,
        tracked_path: String,
        revision: String,
        identity: RevisionIdentityPayload,
    },
    /// The exact revision was preserved and marked apocryphal.
    Apocryphal {
        revision: String,
        identity: RevisionIdentityPayload,
    },
}

fn import_payload(outcome: &ImportOutcome) -> RitualImportPayload {
    match outcome {
        ImportOutcome::OriginRecovered(record) => RitualImportPayload::Recovered {
            revision: record.revision.to_string(),
            lineage: record.lineage.to_string(),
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
        ImportOutcome::OriginRecovered(record) => {
            format!("recovered origin: {}", record.revision)
        }
        ImportOutcome::RootEstablished(registration) => format!(
            "new root: {} ({}) at {}",
            registration.ritual.name,
            registration.ritual.lineage,
            registration.root_revision.revision
        ),
        ImportOutcome::ApocryphalPreserved(record) => format!("apocryphal: {}", record.revision),
    }
}

/// An absolute form of `path`, resolved lexically against the current
/// directory when relative.
///
/// The current directory is always available to a running process in every
/// environment this binary runs in, so a failure here is not a rejection any
/// caller can act on; it is asserted rather than propagated as a typed
/// error, the same way [`render_success`] asserts that a machine envelope
/// always serializes.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).expect("the current directory is available")
}

/// The project-root-relative [`LogicalPath`] a document at `path` is tracked
/// under, given the store's `project_root`.
fn tracked_path_of(project_root: &Path, path: &Path) -> Result<LogicalPath, GiwriError> {
    let root = absolute(project_root);
    let file = absolute(path);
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

/// Reads and fully validates a Ritual root document: parse, content
/// identity, and graph validation. `track` and `commit` register a new
/// authoring event, so an invalid graph must never become one.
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

/// The head revision `commit` builds against when no `--expect-head` was
/// given: the head registered right now, read fresh at the start of this
/// command.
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

/// Runs one `ritual` action and returns its already-rendered report: the
/// pretty `MachineEnvelope`/`MachineErrorEnvelope` JSON under `--json`, or a
/// one-line human summary otherwise.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the failure: an unreadable or invalid
/// document, an argument that cannot be resolved, or any store rejection.
///
/// # Panics
///
/// Never in practice: `--new-root` without `--name` is rejected by clap
/// before this function is ever called (see [`RitualCommand::Import`]'s
/// `requires = "name"`), and resolving the current directory against the
/// process's own arguments cannot fail in any environment this binary runs
/// in.
pub fn run(
    json: bool,
    project: Option<&Path>,
    action: &RitualCommand,
) -> Result<String, GiwriError> {
    let project_root = project.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    match action {
        RitualCommand::Track { path, name } => {
            let tracked_path = tracked_path_of(&project_root, path)?;
            let name = parse_name("--name", name)?;
            let text = read_and_validate(path)?;
            let store = LoreStore::initialize_project(&project_root)?;
            let registration = store.track(&tracked_path, &name, &text)?;
            let payload = track_payload(&registration);
            Ok(render_success(json, Vec::new(), payload, |_| {
                track_summary_line(&registration)
            }))
        }
        RitualCommand::Status { path } => {
            let tracked_path = tracked_path_of(&project_root, path)?;
            let text = read_text(path)?;
            let store = LoreStore::open_project(&project_root)?;
            let status = store.status(&tracked_path, &text)?;
            let payload = status_payload(&status);
            Ok(render_success(json, Vec::new(), payload, |_| {
                status_summary_line(&status)
            }))
        }
        RitualCommand::Commit {
            path,
            expect_head,
            allow_identical,
        } => {
            let tracked_path = tracked_path_of(&project_root, path)?;
            let text = read_and_validate(path)?;
            let store = LoreStore::open_project(&project_root)?;
            let expected_head = match expect_head {
                Some(raw) => parse_revision_id(raw)?,
                None => current_head(&store, &tracked_path)?,
            };
            let policy = if *allow_identical {
                IdenticalContentPolicy::Record
            } else {
                IdenticalContentPolicy::Refuse
            };
            let record = store.commit(&tracked_path, &text, expected_head, policy)?;
            let payload = commit_payload(&record);
            Ok(render_success(json, Vec::new(), payload, |_| {
                commit_summary_line(&record)
            }))
        }
        RitualCommand::Snapshot { path, note } => {
            let tracked_path = tracked_path_of(&project_root, path)?;
            let text = read_text(path)?;
            let store = LoreStore::open_project(&project_root)?;
            let note = parse_note(note.as_deref())?;
            let record = store.snapshot_unbound(&tracked_path, &text, note.as_ref())?;
            let payload = snapshot_payload(&record);
            Ok(render_success(json, Vec::new(), payload, |_| {
                snapshot_summary_line(&record)
            }))
        }
        RitualCommand::Import {
            path,
            new_root,
            name,
            note,
        } => {
            let text = read_text(path)?;
            let store = LoreStore::initialize_project(&project_root)?;
            let note = parse_note(note.as_deref())?;
            let plan = if *new_root {
                let tracked_path = tracked_path_of(&project_root, path)?;
                let name = parse_name(
                    "--name",
                    name.as_deref()
                        .expect("clap requires --name whenever --new-root is given"),
                )?;
                ImportPlan::EstablishNewRoot { tracked_path, name }
            } else {
                ImportPlan::PreserveApocryphal
            };
            let outcome = store.import(&text, &plan, note.as_ref())?;
            let payload = import_payload(&outcome);
            Ok(render_success(json, Vec::new(), payload, |_| {
                import_summary_line(&outcome)
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::execute::execute;
    use giwri_lore::DivergedDomain;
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
        let mut out = Vec::new();
        let mut err = Vec::new();
        let _ = execute(args, &mut out, &mut err);
        (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    /// Writes `text` at `project`-relative `relative`, creating its parent
    /// directory. Every path this test module writes has one (even a bare
    /// file name has the project root itself), so this does not need to
    /// handle a path with no parent at all.
    fn write(project: &Path, relative: &str, text: &str) -> PathBuf {
        let full = project.join(relative);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        full
    }

    /// Restores the process's current directory when dropped, so a test that
    /// exercises the default (no `--project`) project root can change it
    /// temporarily without leaving other tests to run from wherever it left
    /// off.
    struct RestoreCurrentDir(PathBuf);

    impl RestoreCurrentDir {
        fn set(to: &Path) -> Self {
            let previous = std::env::current_dir().unwrap();
            std::env::set_current_dir(to).unwrap();
            Self(previous)
        }
    }

    impl Drop for RestoreCurrentDir {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }

    #[test]
    fn with_no_project_flag_the_store_is_rooted_at_the_current_directory() {
        let project = TempDir::new().unwrap();
        let _cwd = RestoreCurrentDir::set(project.path());
        fs::write("ci.toml", BASE).unwrap();

        let (track_out, track_err) =
            run_args(&["giwri", "ritual", "track", "ci.toml", "--name", "ci"]);
        assert!(track_err.is_empty(), "stderr was {track_err:?}");
        assert!(track_out.starts_with("tracked: ci ("));
        assert!(project.path().join(".giwri").is_dir());

        let (status_out, _) = run_args(&["giwri", "ritual", "status", "ci.toml"]);
        assert!(status_out.contains("clean"), "status was {status_out:?}");
    }

    #[test]
    fn optional_domain_digests_round_trip_through_the_identity_payload() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", giwri_definition::WORKED_EXAMPLE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert!(value["payload"]["identity"]["normalized_fault_overlay"].is_string());
        assert!(value["payload"]["identity"]["normalized_run_metadata"].is_string());
    }

    #[test]
    fn the_full_track_edit_status_commit_lifecycle_reports_correctly() {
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

        let (status_out, _) = run_args(&["giwri", "--project", root, "ritual", "status", path]);
        assert!(status_out.contains("clean"), "status was {status_out:?}");

        fs::write(&file, EDITED).unwrap();
        let (edited_status, _) = run_args(&["giwri", "--project", root, "ritual", "status", path]);
        assert!(
            edited_status.contains("unregistered workflow changes: ritual"),
            "status was {edited_status:?}"
        );

        let (commit_out, commit_err) =
            run_args(&["giwri", "--project", root, "ritual", "commit", path]);
        assert!(commit_err.is_empty(), "stderr was {commit_err:?}");
        assert!(commit_out.starts_with("committed: "));

        let (clean_status, _) = run_args(&["giwri", "--project", root, "ritual", "status", path]);
        assert!(
            clean_status.contains("clean"),
            "status was {clean_status:?}"
        );
    }

    #[test]
    fn a_comment_only_edit_reports_textual_divergence() {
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

        let commented = format!("# the pipeline everything else waits on\n{BASE}");
        fs::write(&file, commented).unwrap();

        let (status_out, _) = run_args(&["giwri", "--project", root, "ritual", "status", path]);
        assert!(
            status_out.contains("textually diverged, semantically identical"),
            "status was {status_out:?}"
        );

        let json_status = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            path,
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_status).unwrap();
        assert_eq!(
            value["payload"]["divergence"]["level"],
            "textually_diverged"
        );
    }

    #[test]
    fn a_stale_expect_head_fails_with_expected_head_mismatch_and_exit_1() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();
        let track_json = run_args(&[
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
        let track_value: serde_json::Value = serde_json::from_str(&track_json).unwrap();
        let stale_head = track_value["payload"]["root_revision"].as_str().unwrap();

        fs::write(&file, EDITED).unwrap();
        run_args(&["giwri", "--project", root, "ritual", "commit", path]);

        fs::write(&file, BASE).unwrap();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = execute(
            &[
                "giwri",
                "--project",
                root,
                "ritual",
                "commit",
                path,
                "--expect-head",
                stale_head,
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(
            format!("{status:?}"),
            format!("{:?}", std::process::ExitCode::from(1))
        );
        assert!(
            String::from_utf8(err).unwrap().contains("re-read the head"),
            "stderr should name the mismatch"
        );

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "commit",
            path,
            "--expect-head",
            stale_head,
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "expected_head_mismatch");
    }

    #[test]
    fn snapshot_preserves_a_raw_edit_as_an_unbound_revision() {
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
        fs::write(&file, EDITED).unwrap();

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "snapshot",
            path,
            "--note",
            "raw edit, unreconciled",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["payload"]["binding"], "unbound");
        assert_eq!(value["payload"]["note"], "raw edit, unreconciled");

        let (human_out, _) = run_args(&["giwri", "--project", root, "ritual", "snapshot", path]);
        assert!(human_out.contains("(unbound)"));

        let (noted_human_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "snapshot",
            path,
            "--note",
            "raw edit, unreconciled",
        ]);
        assert!(
            noted_human_out.contains("(unbound) -- raw edit, unreconciled"),
            "human line was {noted_human_out:?}"
        );

        let (status_out, _) = run_args(&["giwri", "--project", root, "ritual", "status", path]);
        assert!(
            status_out.contains("unregistered workflow changes"),
            "the head did not move: {status_out:?}"
        );
    }

    #[test]
    fn a_provenance_note_that_cannot_be_preserved_is_a_typed_cli_error() {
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

        let json_out = run_args(&[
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
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "invalid_provenance_note");
    }

    #[test]
    fn committing_an_untracked_path_with_no_expect_head_is_ritual_not_tracked() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        LoreStore::initialize_project(project.path()).unwrap();
        let file = write(project.path(), "ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "commit",
            file.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "ritual_not_tracked");
    }

    #[test]
    fn import_recovers_a_known_origin_before_it_falls_back_to_a_new_root() {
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

        let copy = write(project.path(), "copied/ci.toml", BASE);
        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            copy.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["payload"]["outcome"], "recovered");

        let (human_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "import",
            copy.to_str().unwrap(),
        ]);
        assert!(human_out.starts_with("recovered origin: "));
    }

    #[test]
    fn import_without_a_known_origin_is_preserved_as_apocryphal() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let unknown = write(project.path(), "unknown.toml", EDITED);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            unknown.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["payload"]["outcome"], "apocryphal");

        // The preserved apocryphal revision's exact content is now a known
        // fact, so a later `status` of the same bytes recovers it rather
        // than reporting a fresh unknown -- exact content identity, not
        // provenance, is what `status` can answer.
        let (status_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "status",
            unknown.to_str().unwrap(),
        ]);
        assert!(
            status_out.starts_with("untracked -- recovered origin"),
            "status was {status_out:?}"
        );

        let never_seen = write(project.path(), "never-seen.toml", BASE);
        let (fresh_status, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "status",
            never_seen.to_str().unwrap(),
        ]);
        assert!(
            fresh_status.starts_with("untracked -- apocryphal"),
            "status was {fresh_status:?}"
        );

        let (human_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "import",
            never_seen.to_str().unwrap(),
        ]);
        assert!(
            human_out.starts_with("apocryphal: "),
            "human line was {human_out:?}"
        );
    }

    #[test]
    fn import_with_new_root_registers_a_fresh_lineage() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let brought_in = write(project.path(), "imported/ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            brought_in.to_str().unwrap(),
            "--new-root",
            "--name",
            "imported-ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["payload"]["outcome"], "new_root");
        assert_eq!(value["payload"]["name"], "imported-ci");

        let (status_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "status",
            brought_in.to_str().unwrap(),
        ]);
        assert!(status_out.starts_with("tracked: imported-ci"));

        let brought_in_2 = write(project.path(), "imported/ci2.toml", EDITED);
        let (human_out, _) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "import",
            brought_in_2.to_str().unwrap(),
            "--new-root",
            "--name",
            "imported-ci-2",
        ]);
        assert!(
            human_out.starts_with("new root: imported-ci-2 ("),
            "human line was {human_out:?}"
        );
    }

    #[test]
    fn a_new_root_name_that_is_not_a_valid_ritual_name_is_a_typed_cli_error() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            file.to_str().unwrap(),
            "--new-root",
            "--name",
            "not a valid name",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "invalid_ritual_name");
    }

    #[test]
    fn a_store_not_initialized_is_a_typed_cli_failure() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();

        for args in [
            vec![
                "giwri",
                "--json",
                "--project",
                root,
                "ritual",
                "status",
                path,
            ],
            vec![
                "giwri",
                "--json",
                "--project",
                root,
                "ritual",
                "commit",
                path,
            ],
            vec![
                "giwri",
                "--json",
                "--project",
                root,
                "ritual",
                "snapshot",
                path,
            ],
        ] {
            let (stdout, _) = run_args(&args);
            let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
            assert_eq!(value["error"]["code"], "store_not_initialized");
        }
    }

    #[test]
    fn a_path_outside_the_project_root_is_rejected() {
        let project = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(outside.path(), "ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "path_outside_project");
    }

    #[test]
    fn tracking_the_project_root_itself_has_no_project_relative_path() {
        let project = TempDir::new().unwrap();
        fs::write(project.path().join("giwri.toml"), BASE).unwrap();
        let root = project.path().to_str().unwrap();

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            root,
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "malformed_tracked_path");
    }

    #[test]
    fn an_invalid_graph_is_not_registrable() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", INVALID_GRAPH);

        for args in [
            vec![
                "giwri",
                "ritual",
                "track",
                file.to_str().unwrap(),
                "--name",
                "ci",
            ],
            vec!["giwri", "ritual", "commit", file.to_str().unwrap()],
        ] {
            let mut full = vec!["giwri", "--project", root];
            full.extend(args.into_iter().skip(1));
            let (stdout, stderr) = run_args(&full);
            assert!(stdout.is_empty());
            assert!(!stderr.is_empty());
        }
    }

    #[test]
    fn snapshot_does_not_require_a_valid_graph() {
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
        fs::write(&file, INVALID_GRAPH).unwrap();

        let (stdout, stderr) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "snapshot",
            file.to_str().unwrap(),
        ]);
        assert!(stderr.is_empty(), "stderr was {stderr:?}");
        assert!(stdout.contains("(unbound)"));
    }

    #[test]
    fn tracking_a_second_document_at_the_same_path_is_refused() {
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

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "ci-again",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "ritual_already_tracked");
    }

    #[test]
    fn an_identical_commit_must_be_deliberate() {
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

        let refused = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "commit",
            path,
        ])
        .0;
        let refused_value: serde_json::Value = serde_json::from_str(&refused).unwrap();
        assert_eq!(refused_value["error"]["code"], "identical_content");

        let (allowed_out, allowed_err) = run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "commit",
            path,
            "--allow-identical",
        ]);
        assert!(allowed_err.is_empty());
        assert!(allowed_out.starts_with("committed: "));
    }

    #[test]
    fn an_unreadable_document_is_a_located_cli_error() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let missing = project.path().join("missing.toml");

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            missing.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "unreadable_file");
    }

    #[test]
    fn a_malformed_expect_head_is_a_typed_cli_error() {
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

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "commit",
            path,
            "--expect-head",
            "not-a-revision",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "malformed_revision_id");
    }

    #[test]
    fn revision_identity_payloads_round_trip_through_json() {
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
        let round_tripped: RitualTrackPayload =
            serde_json::from_str(&serde_json::to_string(&track).unwrap()).unwrap();
        assert_eq!(round_tripped, track);

        let commit = commit_payload(&record);
        let round_tripped: RitualCommitPayload =
            serde_json::from_str(&serde_json::to_string(&commit).unwrap()).unwrap();
        assert_eq!(round_tripped, commit);

        let snapshot = snapshot_payload(&record);
        let round_tripped: RitualSnapshotPayload =
            serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(round_tripped, snapshot);

        let status = status_payload(&RitualStatus::Tracked {
            ritual: ritual.clone(),
            head: Box::new(record.clone()),
            divergence: Divergence::SemanticallyDiverged(vec![
                DivergedDomain::Ritual,
                DivergedDomain::FaultOverlay,
                DivergedDomain::RunMetadata,
            ]),
        });
        let round_tripped: RitualStatusPayload =
            serde_json::from_str(&serde_json::to_string(&status).unwrap()).unwrap();
        assert_eq!(round_tripped, status);

        let untracked = status_payload(&RitualStatus::Untracked {
            recovered_origin: Some(Box::new(record.clone())),
            definition_text: record.definition_text,
        });
        let round_tripped: RitualStatusPayload =
            serde_json::from_str(&serde_json::to_string(&untracked).unwrap()).unwrap();
        assert_eq!(round_tripped, untracked);

        let recovered = import_payload(&ImportOutcome::OriginRecovered(Box::new(record.clone())));
        let round_tripped: RitualImportPayload =
            serde_json::from_str(&serde_json::to_string(&recovered).unwrap()).unwrap();
        assert_eq!(round_tripped, recovered);

        let new_root = import_payload(&ImportOutcome::RootEstablished(Box::new(
            RitualRegistration {
                ritual,
                root_revision: record.clone(),
            },
        )));
        let round_tripped: RitualImportPayload =
            serde_json::from_str(&serde_json::to_string(&new_root).unwrap()).unwrap();
        assert_eq!(round_tripped, new_root);

        let apocryphal = import_payload(&ImportOutcome::ApocryphalPreserved(Box::new(record)));
        let round_tripped: RitualImportPayload =
            serde_json::from_str(&serde_json::to_string(&apocryphal).unwrap()).unwrap();
        assert_eq!(round_tripped, apocryphal);
    }

    #[test]
    fn read_and_validate_propagates_an_unreadable_or_unparseable_document() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let missing = project.path().join("missing.toml");
        let garbled = write(project.path(), "garbled.toml", "not a document");

        let unreadable = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            missing.to_str().unwrap(),
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&unreadable).unwrap();
        assert_eq!(value["error"]["code"], "unreadable_file");

        let unparseable = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            garbled.to_str().unwrap(),
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&unparseable).unwrap();
        assert_eq!(
            value["error"]["code"], "syntax",
            "an unparseable document fails DocumentIdentity::compute directly, not the store"
        );
    }

    #[test]
    fn a_path_outside_the_project_root_is_rejected_for_status_commit_and_snapshot() {
        let project = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(outside.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();

        for subcommand in ["status", "commit", "snapshot"] {
            let json_out = run_args(&[
                "giwri",
                "--json",
                "--project",
                root,
                "ritual",
                subcommand,
                path,
            ])
            .0;
            let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
            assert_eq!(
                value["error"]["code"], "path_outside_project",
                "subcommand was {subcommand}"
            );
        }

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            path,
            "--new-root",
            "--name",
            "ci",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "path_outside_project");
    }

    #[test]
    fn an_unreadable_document_is_rejected_for_snapshot_and_import_too() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let missing = project.path().join("missing.toml");

        for subcommand in ["snapshot", "import"] {
            let json_out = run_args(&[
                "giwri",
                "--json",
                "--project",
                root,
                "ritual",
                subcommand,
                missing.to_str().unwrap(),
            ])
            .0;
            let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
            assert_eq!(
                value["error"]["code"], "unreadable_file",
                "subcommand was {subcommand}"
            );
        }
    }

    #[test]
    fn a_store_that_cannot_be_created_is_a_typed_failure_for_track_and_import() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        fs::write(
            project.path().join(giwri_lore::ENGINE_STATE_DIRECTORY),
            b"in the way",
        )
        .unwrap();
        let file = write(project.path(), "ci.toml", BASE);
        let path = file.to_str().unwrap();

        let track_out = run_args(&[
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
        let value: serde_json::Value = serde_json::from_str(&track_out).unwrap();
        assert_eq!(value["error"]["code"], "unwritable_store");

        let import_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            path,
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&import_out).unwrap();
        assert_eq!(value["error"]["code"], "unwritable_store");
    }

    #[test]
    fn status_reports_an_uncommittable_working_document_as_a_typed_error() {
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
        // Overwrite the tracked file with text the store cannot even compute
        // an identity for -- `status` must fail through the store's own
        // rejection, not a stale success.
        fs::write(&file, "not a document").unwrap();

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "status",
            file.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "uncommittable_document");
    }

    #[test]
    fn tracking_with_an_invalid_name_is_a_typed_cli_error() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "track",
            file.to_str().unwrap(),
            "--name",
            "not a valid name",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "invalid_ritual_name");
    }

    #[test]
    fn importing_with_an_invalid_note_is_a_typed_cli_error() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "ci.toml", BASE);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            file.to_str().unwrap(),
            "--note",
            "",
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "invalid_provenance_note");
    }

    #[test]
    fn snapshotting_an_untracked_path_in_an_already_initialized_store_is_ritual_not_tracked() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        write(project.path(), "tracked.toml", BASE);
        run_args(&[
            "giwri",
            "--project",
            root,
            "ritual",
            "track",
            project.path().join("tracked.toml").to_str().unwrap(),
            "--name",
            "ci",
        ]);
        let untracked = write(project.path(), "untracked.toml", EDITED);

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "snapshot",
            untracked.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "ritual_not_tracked");
    }

    #[test]
    fn importing_uncommittable_text_is_a_typed_cli_error() {
        let project = TempDir::new().unwrap();
        let root = project.path().to_str().unwrap();
        let file = write(project.path(), "not-a-document.toml", "not a document");

        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "import",
            file.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "uncommittable_document");
    }

    #[test]
    fn a_corrupted_registration_file_makes_head_resolution_fail() {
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

        let rituals_dir = project
            .path()
            .join(giwri_lore::ENGINE_STATE_DIRECTORY)
            .join("lore")
            .join("rituals");
        let entry = fs::read_dir(&rituals_dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(&entry, b"not a registration").unwrap();

        let untracked = write(project.path(), "other.toml", EDITED);
        let json_out = run_args(&[
            "giwri",
            "--json",
            "--project",
            root,
            "ritual",
            "commit",
            untracked.to_str().unwrap(),
        ])
        .0;
        let value: serde_json::Value = serde_json::from_str(&json_out).unwrap();
        assert_eq!(value["error"]["code"], "malformed_record_bytes");
    }
}
