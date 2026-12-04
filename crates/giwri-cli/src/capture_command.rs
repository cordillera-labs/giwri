//! `giwri capture`: a standalone Capture of the mutable project root.
//!
//! No execution identity is involved: this is exactly the operation a person
//! invokes over a manually edited project, wired to [`giwri_engine::capture`]
//! against the same shared engine substrate `giwri ritual` commands use.

use crate::capture_warning_report::{capture_warnings, host_warnings};
use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate_anchored;
use crate::local_config::{LocalConfig, LocalConfigSearch, resolve_unmapped_policy};
use crate::provenance::invocation_authority;
use giwri_domain::{ContentDigest, ContentRef};
use giwri_engine::{ProjectAnchor, capture_at};
use giwri_protocol::MachineWarning;
use giwri_store::{DurabilityObservation, DurableRecordRegistry};
use serde::{Deserialize, Serialize};

/// The `--json` payload of a successful `capture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturePayload {
    pub tree: String,
    pub observation: String,
    pub warnings: usize,
}

fn payload(outcome: &giwri_engine::CaptureOutcome) -> CapturePayload {
    CapturePayload {
        tree: outcome.tree().to_string(),
        observation: outcome.record().observation().to_string(),
        // Both families, because both reach the envelope's `warnings` array
        // and a count that named one of them would disagree with the array
        // beside it.
        warnings: outcome.warnings().len() + outcome.host_warnings().len(),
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
/// own located refusal, through the one spelling of each every project-anchored
/// command shares: a check whose two ends refused differently would be two
/// answers to one question, and two commands that refused differently for the
/// same reason would be two contracts.
use crate::project_resolution::{
    capture_failure as failure, read_anchored_project, still_anchored,
};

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
///
/// # The pathname form, and why it is a test seam
///
/// The command surface no longer calls this. A project is resolved *and held*
/// once, at dispatch, and the anchor is what every stage receives — so a second
/// entry point taking a pathname would be a second resolution of the name the
/// anchor exists to settle. What it is still good for is a test that starts
/// from a fixture directory rather than from a parsed command line: it opens
/// the anchor the same way dispatch does and delegates, so the behaviour under
/// test is the behaviour that ships.
#[cfg(test)]
pub fn run(
    json: bool,
    project_root: &std::path::Path,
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
    run_anchored(
        json,
        &crate::project_resolution::anchor_project(project_root)?,
        warnings,
    )
}

/// The Capture itself, against a root the caller already holds.
///
/// This is what the command dispatch calls. The anchor comes from the project
/// resolution rather than from here, so the marker that authorized the
/// invocation, the configuration that bounds it, the substrate it writes to and
/// the bytes it walks are one directory established once — not four
/// resolutions of one name.
///
/// # Errors
///
/// As [`run`].
pub(crate) fn run_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    warnings: &mut Vec<MachineWarning>,
) -> Result<String, GiwriError> {
    let project_root = anchored.path();
    let config = read_anchored_project(anchored)?;
    warnings.extend(capture_warnings(&config));

    // Read once, here, and combined with the project scope in the one place
    // that combination lives. Nothing below the CLI knows this file exists:
    // the engine receives the resolved value and nothing else.
    let local = LocalConfig::read(&LocalConfigSearch::of_this_process())?;
    let (unmapped, provenance) = resolve_unmapped_policy(&config, &local);

    // The substrate is opened *through* the anchor rather than beside it. The
    // pathname confirmation stays as well, because it answers a question the
    // descriptor does not: whether the name this Capture is about to record as
    // its root still means the directory it observed.
    still_anchored(anchored)?;
    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate_anchored(anchored, &observation)?;
    still_anchored(anchored)?;
    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );

    let outcome = capture_at(
        anchored,
        &config,
        unmapped,
        invocation_authority(config.project.id),
        content.as_ref(),
        &registry,
    )
    .map_err(|error| failure(project_root, error, &provenance))?;
    warnings.extend(host_warnings(outcome.host_warnings()));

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
    use giwri_engine::CaptureFailure;
    use giwri_store::LocalObjectStore;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn project() -> TempDir {
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("giwri.toml"),
            concat!(giwri_grammar::schema_line!(), "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"blocked.txt\", \"src.txt\"]\n"),
        )
        .unwrap();
        fs::write(directory.path().join("src.txt"), "hello\n").unwrap();
        directory
    }

    /// **The copy law.** Two byte-for-byte copies of one project directory are
    /// one project, and observations recorded from either attribute to it.
    ///
    /// Intent is not observable at copy time — `cp -r`, a clone, a restored
    /// backup and a deliberate fork are indistinguishable to the filesystem —
    /// so preserving is the default, because an undeclared fork reads as one
    /// project with a confusing history where a silently reminted identity
    /// fragments analysis irreversibly and announces nothing.
    ///
    /// What is asserted here is the *attribution on the recorded observation*,
    /// not that the two files hold the same text: that the copies read alike is
    /// a property of the copy, and proves nothing about GIWRI.
    #[test]
    fn observations_recorded_from_two_copies_of_one_project_attribute_to_one_project() {
        let held = project();
        let copy = TempDir::new().unwrap();
        for entry in fs::read_dir(held.path()).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
        }

        let attributed = |root: &Path| {
            let anchored = ProjectAnchor::open(root).unwrap();
            let config = read_anchored_project(&anchored).unwrap();
            let observation = DurabilityObservation::unobserved();
            let (content, index) =
                open_content_substrate_anchored(&anchored, &observation).unwrap();
            let registry = DurableRecordRegistry::observed_by_with_content_index(
                content.clone(),
                observation,
                index.as_ref(),
            );
            let outcome = capture_at(
                &anchored,
                &config,
                giwri_grammar::UnmappedPolicy::Warn,
                invocation_authority(config.project.id),
                content.as_ref(),
                &registry,
            )
            .unwrap();
            (
                outcome.record().authority().project(),
                outcome.record().observation(),
            )
        };

        let (here, here_observation) = attributed(held.path());
        let (there, there_observation) = attributed(copy.path());

        assert_eq!(
            here, there,
            "a copy is the same project, so its observations attribute to it"
        );
        assert_ne!(
            here_observation, there_observation,
            "two observations are still two independently created facts"
        );
    }

    /// *(guard)* Every one of the ways a Capture can fail maps to its own
    /// stable machine code, located at the project root — the refinement
    /// refusal an explicit Capture selection can reach included, so the mapping
    /// is total for the boundary-execution caller as well as for
    /// `giwri capture`.
    ///
    /// The five keep their codes through the widening to
    /// [`AdmissionCaptureFailure`], because the widened function delegates all
    /// five unchanged to the helper `still_anchored` also calls.
    #[test]
    fn every_capture_failure_kind_maps_to_a_stable_exec_error_kind() {
        let warned = crate::local_config::PolicyProvenance {
            project: giwri_grammar::UnmappedPolicy::Warn,
            local: giwri_grammar::UnmappedPolicy::Warn,
            source: None,
        };
        let refinement =
            CaptureFailure::Refinement(giwri_grammar::RefinementError::SourceOutsideGrant {
                source: giwri_grammar::CapturePattern::new("elsewhere").unwrap(),
            });
        assert_eq!(
            crate::error_code::code(&failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::Capture(refinement),
                &warned,
            )),
            "capture_refinement_refused"
        );

        let observation = CaptureFailure::Observation(giwri_engine::CaptureError::Unreadable {
            path: PathBuf::from("/nonexistent"),
            source: std::io::Error::other("denied"),
        });
        assert_eq!(
            crate::error_code::code(&failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::Capture(observation),
                &warned,
            )),
            "capture_observation_failed"
        );

        let encoding = CaptureFailure::Encoding(
            giwri_domain::AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX),
        );
        assert_eq!(
            crate::error_code::code(&failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::Capture(encoding),
                &warned,
            )),
            "capture_encoding_failed"
        );

        let storage = CaptureFailure::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        assert_eq!(
            crate::error_code::code(&failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::Capture(storage),
                &warned,
            )),
            "capture_storage_failed"
        );

        let displaced = CaptureFailure::Displaced {
            root: PathBuf::from("/root"),
        };
        assert_eq!(
            crate::error_code::code(&failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::Capture(displaced),
                &warned,
            )),
            "capture_displaced_root"
        );
    }

    /// The policy refusal is its own located code, and its message says which
    /// scope demanded it, names the nodes, and confirms no source content was
    /// written to the object store.
    #[test]
    fn the_unmapped_refusal_names_the_roots_the_scopes_and_what_was_not_written() {
        use giwri_grammar::UnmappedPolicy::{Refuse, Warn};
        let refused = |project, local, source: Option<&str>| {
            failure(
                Path::new("/root"),
                giwri_engine::AdmissionCaptureFailure::UnmappedRefused {
                    roots: vec!["target".to_owned(), "vendor".to_owned()],
                },
                &crate::local_config::PolicyProvenance {
                    project,
                    local,
                    source: source.map(PathBuf::from),
                },
            )
        };
        let by_project = refused(Refuse, Warn, None);
        assert_eq!(
            crate::error_code::code(&by_project),
            "capture_unmapped_refused"
        );
        assert_eq!(by_project.location(), "/root");
        let message = by_project.to_string();
        for expected in [
            "target",
            "vendor",
            "giwri.toml",
            "written to the object store",
        ] {
            assert!(
                message.contains(expected),
                "{expected} is absent: {message}"
            );
        }
        assert!(
            !message.contains("machine-local"),
            "the scope that did not demand it is not named: {message}"
        );

        let by_local = refused(
            Warn,
            Refuse,
            Some("/home/someone/.config/giwri/config.toml"),
        )
        .to_string();
        assert!(
            by_local.contains("/home/someone/.config/giwri/config.toml"),
            "an operator who meets a refusal is told which file to edit: {by_local}"
        );
        assert!(!by_local.contains("giwri.toml states"), "{by_local}");

        let by_both = refused(Refuse, Refuse, Some("/etc/nothing.toml")).to_string();
        assert!(by_both.contains("giwri.toml"), "{by_both}");
        assert!(by_both.contains("/etc/nothing.toml"), "{by_both}");

        // A local `refuse` with no file behind it cannot be reached through the
        // reader, and the refusal still states the scope rather than panicking.
        assert!(
            refused(Warn, Refuse, None)
                .to_string()
                .contains("machine-local")
        );
    }

    /// The `--json` payload's warning count is the length of the envelope's own
    /// `warnings` array, with both families present.
    #[test]
    fn the_payload_warning_count_is_the_envelope_array_it_sits_beside() {
        let project = TempDir::new().unwrap();
        fs::write(
            project.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src.txt\"]\nexclude = [\"docs/api\", \"docs\"]\n"
            ),
        )
        .unwrap();
        fs::write(project.path().join("src.txt"), "hello\n").unwrap();
        fs::write(project.path().join("notes.md"), "notes\n").unwrap();

        let mut warnings = Vec::new();
        let rendered = run(true, project.path(), &mut warnings).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        let array = value["warnings"].as_array().unwrap();
        assert_eq!(
            array
                .iter()
                .map(|warning| warning["code"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["exclude_covered_by_exclude", "capture_unmapped"],
            "one warning from each family"
        );
        assert_eq!(
            usize::try_from(value["payload"]["warnings"].as_u64().unwrap()).unwrap(),
            array.len(),
            "the count sums both families, which is what the array holds"
        );
        assert_eq!(
            array[1]["location"].as_str().unwrap(),
            "notes.md",
            "the host warning is located at the node, which is what to name in the grant"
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
        let anchored = giwri_engine::ProjectAnchor::open(held.path()).unwrap();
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
                giwri_grammar::schema_line!(),
                "\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
                "[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n",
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
        assert_eq!(warnings[0].code, "exclude_covered_by_exclude");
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
    /// `giwri_engine::capture` itself refuses rather than silently omitting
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
                giwri_domain::EnginePrivateRoot::giwri_state()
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
                giwri_domain::EnginePrivateRoot::giwri_state()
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
