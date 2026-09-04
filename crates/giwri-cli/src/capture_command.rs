//! `giwri capture`: a standalone Capture of the mutable project root.
//!
//! No execution identity is involved: this is exactly the operation a person
//! invokes over a manually edited project, wired to [`giwri_exec::capture`]
//! against the same shared engine substrate `giwri ritual` commands use.

use crate::capture_warning_report::capture_warnings;
use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::content_substrate::open_content_substrate;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::provenance::invocation_authority;
use giwri_core::{ContentDigest, ContentRef};
use giwri_definition::ProjectConfig;
use giwri_exec::{CaptureFailure, ProjectAnchor, capture_at};
use giwri_protocol::MachineWarning;
use giwri_store::{DurabilityObservation, DurableRecordRegistry};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The `--json` payload of a successful `capture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturePayload {
    pub tree: String,
    pub observation: String,
    pub warnings: usize,
}

fn payload(outcome: &giwri_exec::CaptureOutcome) -> CapturePayload {
    CapturePayload {
        tree: outcome.tree().to_string(),
        observation: outcome.record().observation().to_string(),
        warnings: outcome.warnings().len(),
    }
}

/// The operator's one-line summary. The tree renders as its bare content id
/// — the concise spelling every operator surface prints and accepts back —
/// while the machine payload keeps the canonical self-describing digest.
fn summary_line(tree: ContentDigest, payload: &CapturePayload) -> String {
    format!(
        "captured: {} (observation {})",
        ContentRef::from(tree),
        payload.observation
    )
}

/// States that the anchored root's pathname still names it, as this command's
/// own located refusal.
///
/// One spelling for both sides of the substrate opening, because a check whose
/// two ends refused differently would be two answers to one question.
fn still_anchored(anchored: &ProjectAnchor) -> Result<(), GiwriError> {
    anchored
        .confirm()
        .map_err(|error| failure(anchored.path(), error))
}

fn failure(root: &Path, error: CaptureFailure) -> GiwriError {
    let location = root.display().to_string();
    let kind = match error {
        CaptureFailure::Refinement(error) => ExecErrorKind::CaptureRefinement(error.to_string()),
        CaptureFailure::Observation(error) => ExecErrorKind::CaptureObservation(error.to_string()),
        CaptureFailure::Encoding(error) => ExecErrorKind::CaptureEncoding(error.to_string()),
        CaptureFailure::Storage(error) => ExecErrorKind::CaptureStorage(error.to_string()),
        CaptureFailure::Displaced { .. } => ExecErrorKind::CaptureDisplacedRoot(error.to_string()),
    };
    GiwriError::from(ExecError::new(location, kind))
}

/// Runs `giwri capture` against `project_root` and returns the rendered
/// report.
///
/// `warnings` is appended to, never replaced: this command parses the very
/// `giwri.toml` whose Capture boundary can carry a useless narrowing, so
/// those warnings land there as soon as the configuration parses — before
/// the Capture itself runs — and stay visible to the caller whether or not
/// this call goes on to return `Err`. The `--json` success envelope this
/// function renders carries them itself.
///
/// # Errors
///
/// Returns [`GiwriError`] when `giwri.toml` cannot be read or parsed, or when
/// the Capture itself fails.
pub fn run(
    json: bool,
    project_root: &Path,
    warnings: &mut Vec<MachineWarning>,
) -> Result<String, GiwriError> {
    // The root is opened once, first, and everything below is bound to that one
    // descriptor. A Capture has three stages that would otherwise each resolve
    // the same pathname for themselves — reading the configuration that says
    // what may be observed, opening the substrate the observation is written
    // to, and walking the bytes — and a component of the path renamed or
    // replaced between any two of them makes them describe different
    // directories. That is not an abstract hazard: it is a Capture whose
    // recorded boundary and provenance belong to one project and whose content
    // belongs to another, written into a third project's store.
    let anchored = ProjectAnchor::open(project_root).map_err(|source| {
        GiwriError::from(CliError::new(
            project_root.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        ))
    })?;

    let config_path = project_root.join("giwri.toml");
    let bytes = anchored.read("giwri.toml").map_err(|source| {
        GiwriError::from(CliError::new(
            config_path.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        ))
    })?;
    let text = String::from_utf8(bytes).map_err(|source| {
        GiwriError::from(CliError::new(
            config_path.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        ))
    })?;
    let config = ProjectConfig::parse(&text)?;
    warnings.extend(capture_warnings(&config));

    // The substrate opens its own files under a pathname, so the anchor is
    // stated on both sides of it, exactly as it is around the Git question
    // inside the Capture itself.
    still_anchored(&anchored)?;
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project_root, &observation)?;
    still_anchored(&anchored)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );

    let outcome = capture_at(
        &anchored,
        &config,
        invocation_authority(),
        content.as_ref(),
        &registry,
    )
    .map_err(|error| failure(project_root, error))?;

    let rendered_payload = payload(&outcome);
    Ok(crate::execute::render_success(
        json,
        warnings.clone(),
        rendered_payload.clone(),
        |_| summary_line(outcome.tree(), &rendered_payload),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_store::LocalObjectStore;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn project() -> TempDir {
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("giwri.toml"),
            "giwri_schema = \"0.3.0\"\n\n[project]\nname = \"p\"\n",
        )
        .unwrap();
        fs::write(directory.path().join("src.txt"), "hello\n").unwrap();
        directory
    }

    /// Every one of the ways a Capture can fail maps to its own stable machine
    /// code, located at the project root — the refinement refusal an explicit
    /// Capture selection can reach included, so the mapping is total for the
    /// boundary-execution caller as well as for `giwri capture`.
    #[test]
    fn every_capture_failure_kind_maps_to_a_stable_exec_error_kind() {
        let refinement =
            CaptureFailure::Refinement(giwri_definition::RefinementError::SourceOutsideGrant {
                source: giwri_definition::CapturePattern::new("elsewhere").unwrap(),
            });
        assert_eq!(
            crate::error_code::code(&failure(Path::new("/root"), refinement)),
            "capture_refinement_refused"
        );

        let observation = CaptureFailure::Observation(giwri_exec::CaptureError::Unreadable {
            path: PathBuf::from("/nonexistent"),
            source: std::io::Error::other("denied"),
        });
        assert_eq!(
            crate::error_code::code(&failure(Path::new("/root"), observation)),
            "capture_observation_failed"
        );

        let encoding = CaptureFailure::Encoding(
            giwri_definition::AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX),
        );
        assert_eq!(
            crate::error_code::code(&failure(Path::new("/root"), encoding)),
            "capture_encoding_failed"
        );

        let storage = CaptureFailure::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        assert_eq!(
            crate::error_code::code(&failure(Path::new("/root"), storage)),
            "capture_storage_failed"
        );

        let displaced = CaptureFailure::Displaced {
            root: PathBuf::from("/root"),
        };
        assert_eq!(
            crate::error_code::code(&failure(Path::new("/root"), displaced)),
            "capture_displaced_root"
        );
    }

    /// A root the pathname stops naming is this command's own located refusal,
    /// stated identically on either side of the substrate opening.
    ///
    /// It is the seam the anchor exists to close: the substrate opens its own
    /// files under a pathname, so between the configuration this command read
    /// through the held root and the bytes the walk will read through it, that
    /// pathname can come to name somewhere else entirely.
    #[test]
    fn a_root_that_stops_naming_itself_is_refused_where_the_pathname_is_used() {
        let held = project();
        let anchored = giwri_exec::ProjectAnchor::open(held.path()).unwrap();
        assert!(still_anchored(&anchored).is_ok());

        let elsewhere = project();
        fs::remove_dir_all(held.path()).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), held.path()).unwrap();

        let refused = still_anchored(&anchored).expect_err("the name moved");
        assert_eq!(crate::error_code::code(&refused), "capture_displaced_root");
        assert_eq!(refused.location(), held.path().display().to_string());

        fs::remove_file(held.path()).unwrap();
    }

    /// Every stage that establishes the anchored root reports its own refusal.
    ///
    /// The root is opened before anything else, and the project's own statement
    /// of what may be observed is read through it — so a root that is not there
    /// and an envelope that is not text are both refusals of this operation
    /// rather than of something further in.
    #[test]
    fn a_root_that_cannot_be_anchored_or_read_through_is_refused_where_it_is_established() {
        let project = project();

        let absent = run(false, &project.path().join("no-such-root"), &mut Vec::new())
            .expect_err("there is no such project root");
        assert_eq!(crate::error_code::code(&absent), "unreadable_file");
        assert_eq!(
            absent.location(),
            project.path().join("no-such-root").display().to_string(),
            "the refusal names the root, which is what could not be anchored"
        );

        fs::write(project.path().join("giwri.toml"), b"name = \"\xff\"\n").unwrap();
        let unreadable = run(false, project.path(), &mut Vec::new())
            .expect_err("an envelope that is not text states nothing");
        assert_eq!(crate::error_code::code(&unreadable), "unreadable_file");
        assert_eq!(
            unreadable.location(),
            project.path().join("giwri.toml").display().to_string()
        );
    }

    #[test]
    fn a_project_root_the_engine_cannot_write_beneath_reports_a_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let mut permissions = fs::metadata(project.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(project.path(), permissions.clone()).unwrap();

        let error = run(true, project.path(), &mut Vec::new()).unwrap_err();

        // Restore write permission so the fixture can be cleaned up.
        permissions.set_mode(0o755);
        fs::set_permissions(project.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn a_capture_reports_a_human_summary_with_a_bare_content_id() {
        let project = project();
        let rendered = run(false, project.path(), &mut Vec::new()).unwrap();
        assert!(rendered.starts_with("captured: "), "{rendered}");
        let bare = rendered
            .strip_prefix("captured: ")
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert_eq!(bare.len(), 64, "{rendered}");
        assert!(
            bare.parse::<ContentRef>().is_ok(),
            "the printed bare id reads back as a content reference: {rendered}"
        );
    }

    #[test]
    fn a_capture_reports_a_machine_envelope() {
        let project = project();
        let rendered = run(true, project.path(), &mut Vec::new()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["protocol_version"], 1);
        assert!(
            value["payload"]["tree"]
                .as_str()
                .unwrap()
                .starts_with("tree:")
        );
        assert_eq!(value["payload"]["warnings"], 0);
    }

    /// The narrowing warnings are appended the moment the configuration
    /// parses, before the Capture itself runs, so a caller still sees them
    /// when the Capture goes on to fail — the warning discipline this crate
    /// shares puts them in the error envelope too.
    #[test]
    fn a_narrowing_warning_is_collected_even_when_the_capture_itself_fails() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        fs::write(
            project.path().join("giwri.toml"),
            concat!(
                "giwri_schema = \"0.3.0\"\n\n[project]\nname = \"p\"\n",
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/\"]\n",
            ),
        )
        .unwrap();
        let mut permissions = fs::metadata(project.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(project.path(), permissions.clone()).unwrap();

        let mut warnings = Vec::new();
        let error = run(true, project.path(), &mut warnings).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(project.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, "exclude_refines_no_include");
    }

    #[test]
    fn a_missing_project_configuration_is_a_located_error() {
        let directory = TempDir::new().unwrap();
        let error = run(true, directory.path(), &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "unreadable_file");
    }

    #[test]
    fn a_malformed_project_configuration_is_a_located_error() {
        let directory = TempDir::new().unwrap();
        fs::write(directory.path().join("giwri.toml"), "giwri_schema = ").unwrap();
        let error = run(true, directory.path(), &mut Vec::new()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "syntax");
    }

    /// An unreadable entry beneath the project root is a genuine Capture
    /// observation failure, not a shape this command's own composition can
    /// provoke: `giwri.toml` reads fine, the substrate opens fine, and
    /// `giwri_exec::capture` itself refuses rather than silently omitting
    /// what it could not read.
    #[test]
    fn an_unreadable_project_entry_is_a_located_capture_observation_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let blocked = project.path().join("blocked.txt");
        fs::write(&blocked, "secret").unwrap();
        let mut permissions = fs::metadata(&blocked).unwrap().permissions();
        permissions.set_mode(0o000);
        fs::set_permissions(&blocked, permissions.clone()).unwrap();

        let error = run(true, project.path(), &mut Vec::new()).unwrap_err();

        permissions.set_mode(0o644);
        fs::set_permissions(&blocked, permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "capture_observation_failed"
        );
    }

    /// The object store is the second substrate component to open: the
    /// shared metadata file's content-index role creates fine beneath a
    /// writable `store`, and then the object store's own layout is refused
    /// because a file squats where its directories belong.
    #[test]
    fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
        let project = project();
        let store_directory = project
            .path()
            .join(
                giwri_core::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        fs::create_dir_all(&store_directory).unwrap();
        fs::write(store_directory.join("objects"), b"a file, not a directory").unwrap();

        let error = run(true, project.path(), &mut Vec::new()).unwrap_err();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn two_captures_of_the_same_state_agree_on_the_tree() {
        let project = project();
        let first = run(true, project.path(), &mut Vec::new()).unwrap();
        let second = run(true, project.path(), &mut Vec::new()).unwrap();
        let first: serde_json::Value = serde_json::from_str(&first).unwrap();
        let second: serde_json::Value = serde_json::from_str(&second).unwrap();
        assert_eq!(first["payload"]["tree"], second["payload"]["tree"]);
        assert_ne!(
            first["payload"]["observation"], second["payload"]["observation"],
            "each Capture is its own independently created observation"
        );
    }

    /// The object store and the shared metadata file are two separate
    /// substrate components with their own located storage-failure paths:
    /// the object store's directories already exist (so opening it
    /// succeeds), but the metadata file the content-index role opens first
    /// does not yet, and the engine-private root is locked down before it
    /// can be created.
    #[test]
    fn a_registry_the_engine_cannot_create_reports_its_own_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let project = project();
        let observation = DurabilityObservation::unobserved();
        LocalObjectStore::observed_by(project.path(), observation).unwrap();

        // The object store's own initialization already created
        // `.giwri/store` (it shares that parent with the metadata file,
        // which lives at `store/registry.giwri`), so locking down the
        // engine-private root itself would prove nothing new; the metadata
        // file's own directory has to be the one locked down.
        let store_directory = project
            .path()
            .join(
                giwri_core::EnginePrivateRoot::giwri_state()
                    .location()
                    .as_str(),
            )
            .join("store");
        let mut permissions = fs::metadata(&store_directory).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(&store_directory, permissions.clone()).unwrap();

        let error = run(true, project.path(), &mut Vec::new()).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(&store_directory, permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }
}
