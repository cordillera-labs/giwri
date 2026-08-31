//! `giwri publish <tree-digest> --to <path>`: safe, create-only Publish of an
//! already-preserved immutable tree to an external mutable filesystem.
//!
//! Wired to [`giwri_exec::publish_safe`] against the same shared engine
//! substrate `giwri ritual` and `giwri capture` use. The attempt outcome is
//! reported truthfully: `created`, `refused_collision`, or `partial`, and the
//! exit code is nonzero on refusal or partial completion.

use crate::exec_error::{ExecError, ExecErrorKind};
use crate::provenance::invocation_authority;
use giwri_core::ContentDigest;
use giwri_exec::{MaterializationCache, PublishAttemptOutcome, PublishFailure, publish_safe};
use giwri_store::{ContentStore, DurabilityObservation, DurableRecordRegistry, LocalObjectStore};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

use crate::cli_error::GiwriError;

/// The `--json` payload of a `publish` invocation, whichever outcome it
/// reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishPayload {
    pub outcome: String,
    pub created: Vec<String>,
    pub collisions: Vec<String>,
    pub refusal: Option<String>,
}

fn payload(outcome: &PublishAttemptOutcome) -> PublishPayload {
    PublishPayload {
        outcome: outcome.keyword().to_owned(),
        created: outcome
            .created()
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
        collisions: outcome
            .collisions()
            .iter()
            .map(ToString::to_string)
            .collect(),
        refusal: outcome.refusal().map(ToString::to_string),
    }
}

fn summary_line(payload: &PublishPayload) -> String {
    match payload.outcome.as_str() {
        "created" => format!("published: created {} path(s)", payload.created.len()),
        "refused_collision" => format!(
            "refused: {} collision(s):\n{}",
            payload.collisions.len(),
            indented(&payload.collisions)
        ),
        _ => format!(
            "partial after {} path(s): {}",
            payload.created.len(),
            payload.refusal.as_deref().unwrap_or("")
        ),
    }
}

fn indented(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn failure(location: &str, error: PublishFailure) -> GiwriError {
    let kind = match error {
        PublishFailure::Source(error) => ExecErrorKind::PublishSource(error.to_string()),
        PublishFailure::Destination(error) => ExecErrorKind::PublishDestination(error.to_string()),
        PublishFailure::Encoding(error) => ExecErrorKind::PublishEncoding(error.to_string()),
        PublishFailure::Storage(error) => ExecErrorKind::PublishStorage(error.to_string()),
    };
    GiwriError::from(ExecError::new(location.to_owned(), kind))
}

/// Whether a rendered `publish` report reflects success: `created` alone.
#[must_use]
pub const fn is_sound(outcome: &PublishAttemptOutcome) -> bool {
    matches!(outcome, PublishAttemptOutcome::Created { .. })
}

/// Runs `giwri publish <tree_digest> --to <destination>` and returns the
/// rendered report plus whether it reflects a successful (`created`)
/// completion.
///
/// # Errors
///
/// Returns [`GiwriError`] when `tree_digest` does not parse, or when the
/// Publish attempt itself fails before reaching any outcome.
pub fn run(
    json: bool,
    project_root: &Path,
    tree_digest: &str,
    destination: &Path,
) -> Result<(String, bool), GiwriError> {
    let digest: ContentDigest = tree_digest
        .parse()
        .map_err(|error: giwri_core::DigestError| {
            GiwriError::from(ExecError::new(
                "<tree-digest>",
                ExecErrorKind::MalformedTreeDigest(error.to_string()),
            ))
        })?;

    let observation = DurabilityObservation::unobserved();
    let content = Arc::new(ContentStore::observed_by(
        LocalObjectStore::observed_by(project_root, observation.clone()).map_err(|error| {
            GiwriError::from(ExecError::new(
                project_root.display().to_string(),
                ExecErrorKind::Storage(error.to_string()),
            ))
        })?,
        observation.clone(),
    ));
    let registry = DurableRecordRegistry::observed_by(project_root, content.clone(), observation)
        .map_err(|error| {
        GiwriError::from(ExecError::new(
            project_root.display().to_string(),
            ExecErrorKind::Storage(error.to_string()),
        ))
    })?;
    let cache = MaterializationCache::under(project_root);

    let outcome = publish_safe(
        &digest,
        destination,
        invocation_authority(),
        content.as_ref(),
        &cache,
        &registry,
    )
    .map_err(|error| failure(&destination.display().to_string(), error))?;

    let rendered_payload = payload(outcome.outcome());
    let sound = is_sound(outcome.outcome());
    Ok((
        crate::execute::render_success(json, Vec::new(), rendered_payload.clone(), |_| {
            summary_line(&rendered_payload)
        }),
        sound,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_definition::ProjectConfig;
    use giwri_exec::capture;
    use std::fs;
    use tempfile::TempDir;

    fn captured_tree(project_root: &Path) -> ContentDigest {
        let observation = DurabilityObservation::unobserved();
        let content = Arc::new(ContentStore::observed_by(
            LocalObjectStore::observed_by(project_root, observation.clone()).unwrap(),
            observation.clone(),
        ));
        let registry =
            DurableRecordRegistry::observed_by(project_root, content.clone(), observation).unwrap();
        let config =
            ProjectConfig::parse("giwri_schema = \"0.2.3\"\n[project]\nname = \"p\"\n").unwrap();
        let outcome = capture(
            project_root,
            &config,
            invocation_authority(),
            content.as_ref(),
            &registry,
        )
        .unwrap();
        outcome.tree()
    }

    /// Every one of the four ways [`giwri_exec::publish_safe`] can fail
    /// before reaching an outcome maps to its own stable [`ExecErrorKind`].
    #[test]
    fn every_publish_failure_kind_maps_to_a_stable_exec_error_kind() {
        let source = PublishFailure::Source(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = failure("dest", source);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishSource(_))
        ));

        let encoding = PublishFailure::Encoding(
            giwri_definition::AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX),
        );
        let error = failure("dest", encoding);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishEncoding(_))
        ));

        let storage = PublishFailure::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = failure("dest", storage);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishStorage(_))
        ));
    }

    #[test]
    fn publishing_over_an_occupied_destination_reports_a_human_refusal_summary() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "occupied\n").unwrap();
        let (rendered, sound) =
            run(false, source.path(), &tree.to_string(), destination.path()).unwrap();
        assert!(
            rendered.starts_with("refused: 1 collision(s):"),
            "{rendered}"
        );
        assert!(!sound);
    }

    #[test]
    fn a_destination_the_engine_cannot_write_beneath_is_reported_as_a_partial_attempt() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        let mut permissions = fs::metadata(destination.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(destination.path(), permissions.clone()).unwrap();

        let (rendered, sound) =
            run(false, source.path(), &tree.to_string(), destination.path()).unwrap();

        permissions.set_mode(0o755);
        fs::set_permissions(destination.path(), permissions).unwrap();

        assert!(
            rendered.starts_with("partial after 0 path(s):"),
            "{rendered}"
        );
        assert!(!sound);
    }

    #[test]
    fn a_destination_whose_parent_cannot_be_inspected_reports_a_publish_failure() {
        use std::os::unix::fs::PermissionsExt as _;

        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let blocked = TempDir::new().unwrap();
        let mut permissions = fs::metadata(blocked.path()).unwrap().permissions();
        permissions.set_mode(0o000);
        fs::set_permissions(blocked.path(), permissions.clone()).unwrap();
        let unreachable = blocked.path().join("nested").join("out");

        let error = run(true, source.path(), &tree.to_string(), &unreachable).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(blocked.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "publish_destination_failed"
        );
    }

    #[test]
    fn a_project_root_the_engine_cannot_write_beneath_reports_a_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        // Captured beneath an unrelated, still-writable directory: the
        // digest only needs to *parse*, since `run` fails constructing its
        // own store beneath the (about to be locked down) `source` before it
        // ever tries to resolve the tree against it.
        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("giwri.toml"), "").unwrap();
        fs::write(elsewhere.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(elsewhere.path());

        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        let mut permissions = fs::metadata(source.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(source.path(), permissions.clone()).unwrap();

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let error = run(true, source.path(), &tree.to_string(), &target).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(source.path(), permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    /// As above, but locking down only the registry's own subdirectory
    /// (`store`, shared with the object store's already-created state)
    /// rather than the whole engine-private root, so the object store opens
    /// successfully and the registry's own storage-failure path is the one
    /// exercised.
    #[test]
    fn a_registry_the_engine_cannot_create_reports_its_own_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

        let elsewhere = TempDir::new().unwrap();
        fs::write(elsewhere.path().join("giwri.toml"), "").unwrap();
        fs::write(elsewhere.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(elsewhere.path());

        let source = TempDir::new().unwrap();
        let observation = DurabilityObservation::unobserved();
        LocalObjectStore::observed_by(source.path(), observation).unwrap();

        let store_directory = source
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

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let error = run(true, source.path(), &tree.to_string(), &target).unwrap_err();

        permissions.set_mode(0o755);
        fs::set_permissions(&store_directory, permissions).unwrap();

        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    #[test]
    fn publishing_into_an_empty_destination_creates_every_path() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (rendered, sound) = run(false, source.path(), &tree.to_string(), &target).unwrap();
        assert!(rendered.starts_with("published: created"), "{rendered}");
        assert!(sound);
        assert!(target.join("file.txt").is_file());
    }

    #[test]
    fn publishing_over_an_occupied_destination_refuses_the_collision() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());

        let destination = TempDir::new().unwrap();
        fs::write(destination.path().join("file.txt"), "occupied\n").unwrap();
        let (rendered, sound) =
            run(true, source.path(), &tree.to_string(), destination.path()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["payload"]["outcome"], "refused_collision");
        assert!(!sound);
    }

    #[test]
    fn a_malformed_tree_digest_is_a_located_error() {
        let project = TempDir::new().unwrap();
        let error = run(true, project.path(), "not-a-digest", project.path()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "malformed_tree_digest");
    }
}
