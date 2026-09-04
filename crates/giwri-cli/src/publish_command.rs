//! `giwri publish <content-ref> --to <path>`: safe, create-only Publish of an
//! already-preserved immutable file or tree to an external mutable filesystem.
//!
//! Operator references may be the concise 64-hex form or a canonical digest.
//! Resolution verifies immutable storage and repairs the rebuildable content
//! index before the authoritative `PublishAttempt` registry is opened.

use crate::cli_error::GiwriError;
use crate::content_substrate::open_content_substrate;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::provenance::invocation_authority;
use giwri_core::ContentRef;
use giwri_exec::{
    MaterializationCache, PublishAttemptOutcome, PublishFailure, publish_safe, publish_safe_file,
};
use giwri_store::{ContentKind, DurabilityObservation, DurableRecordRegistry, resolve_content_ref};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The `--json` payload of a `publish` invocation, whichever outcome it reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishPayload {
    pub outcome: String,
    pub created: Vec<String>,
    pub collisions: Vec<String>,
    pub refusal: Option<String>,
}

fn attempt_payload(outcome: &PublishAttemptOutcome) -> PublishPayload {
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

fn publish_failure(location: &str, error: PublishFailure) -> GiwriError {
    let kind = match error {
        PublishFailure::Source(error) => ExecErrorKind::PublishSource(error.to_string()),
        PublishFailure::SourceKind { .. } => {
            ExecErrorKind::UnpublishableContentKind(error.to_string())
        }
        PublishFailure::Destination(error) => ExecErrorKind::PublishDestination(error.to_string()),
        PublishFailure::Encoding(error) => ExecErrorKind::PublishEncoding(error.to_string()),
        PublishFailure::Storage(error) => ExecErrorKind::PublishStorage(error.to_string()),
        // Reported under its own code, because it is the one refusal whose
        // destination is not the way the operator left it: the attempt applied
        // and only the record of it did not, and safe Publish never undoes what
        // it created.
        PublishFailure::Unrecorded { .. } => ExecErrorKind::PublishUnrecorded(error.to_string()),
    };
    GiwriError::from(ExecError::new(location.to_owned(), kind))
}

/// The two shapes safe Publish applies, decided once at dispatch so no later
/// arm has to claim impossibility.
enum Publishable {
    Tree,
    File,
}

/// Whether an attempt reached the one outcome that publishes: a completed
/// `Created`. Matched on the enum while it is still in scope, so a variant
/// rename or restructure breaks this check at compile time instead of
/// letting a stringly comparison drift from the keyword rendering.
fn is_sound(outcome: &PublishAttemptOutcome) -> bool {
    matches!(outcome, PublishAttemptOutcome::Created { .. })
}

/// Runs `giwri publish <content-ref> --to <destination>` and returns the rendered
/// report plus whether it reflects a successful (`created`) completion.
///
/// # Errors
///
/// Returns [`GiwriError`] when `content_ref` is malformed, cannot be resolved to
/// verified immutable content, names a kind other than file/tree, or the Publish
/// attempt fails before reaching any outcome.
pub fn run(
    json: bool,
    project_root: &Path,
    content_ref: &str,
    destination: &Path,
) -> Result<(String, bool), GiwriError> {
    let reference: ContentRef = content_ref
        .parse()
        .map_err(|error: giwri_core::DigestError| {
            GiwriError::from(ExecError::new(
                "<content-ref>",
                ExecErrorKind::MalformedContentRef(error.to_string()),
            ))
        })?;

    let observation = DurabilityObservation::unobserved();
    let (content, index) = open_content_substrate(project_root, &observation)?;

    let descriptor =
        resolve_content_ref(content.as_ref(), index.as_ref(), reference).map_err(|error| {
            GiwriError::from(ExecError::new(
                content_ref,
                ExecErrorKind::PublishSource(error.to_string()),
            ))
        })?;

    // Dispatch is decided before the authoritative registry opens: the two
    // publishable shapes are the only values that survive the decision, and a
    // kind that is neither is refused here, truthfully named, with the
    // destination untouched.
    let publishable = match descriptor.kind() {
        ContentKind::Tree => Publishable::Tree,
        ContentKind::File => Publishable::File,
        kind @ (ContentKind::Record | ContentKind::Other) => {
            return Err(GiwriError::from(ExecError::new(
                content_ref,
                ExecErrorKind::UnpublishableContentKind(format!(
                    "'{content_ref}' resolved to {kind} content"
                )),
            )));
        }
    };

    let registry = DurableRecordRegistry::observed_by_with_content_index(
        content.clone(),
        observation,
        index.as_ref(),
    );

    let (rendered_payload, sound) = match publishable {
        Publishable::Tree => {
            let cache = MaterializationCache::under(project_root);
            let outcome = publish_safe(
                &descriptor.digest(),
                destination,
                invocation_authority(),
                content.as_ref(),
                &cache,
                &registry,
            )
            .map_err(|error| publish_failure(&destination.display().to_string(), error))?;
            (
                attempt_payload(outcome.outcome()),
                is_sound(outcome.outcome()),
            )
        }
        Publishable::File => {
            let outcome = publish_safe_file(
                descriptor.digest(),
                destination,
                invocation_authority(),
                content.as_ref(),
                &registry,
            )
            .map_err(|error| publish_failure(&destination.display().to_string(), error))?;
            (
                attempt_payload(outcome.outcome()),
                is_sound(outcome.outcome()),
            )
        }
    };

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
    use giwri_core::{ContentDigest, DigestDomain};
    use giwri_definition::ProjectConfig;
    use giwri_exec::capture;
    use giwri_store::{ContentStore, LocalObjectStore, render_content_id};
    use std::fs;
    use std::sync::Arc;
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
            ProjectConfig::parse("giwri_schema = \"0.3.0\"\n[project]\nname = \"p\"\n").unwrap();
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

    fn preserved_file(project_root: &Path, bytes: &[u8]) -> ContentDigest {
        let content = ContentStore::new(LocalObjectStore::create(project_root).unwrap());
        content
            .preserve(DigestDomain::FileContent, bytes)
            .unwrap()
            .digest()
    }

    #[test]
    fn every_tree_publish_failure_kind_maps_to_a_stable_exec_error_kind() {
        let source = PublishFailure::Source(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = publish_failure("dest", source);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishSource(_))
        ));

        let encoding = PublishFailure::Encoding(
            giwri_definition::AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX),
        );
        let error = publish_failure("dest", encoding);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishEncoding(_))
        ));

        let storage = PublishFailure::Storage(giwri_store::StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        let error = publish_failure("dest", storage);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner) if matches!(inner.kind(), ExecErrorKind::PublishStorage(_))
        ));

        let wrong_kind = PublishFailure::SourceKind {
            source: ContentDigest::compute(DigestDomain::Tree, b"a tree"),
            needed: DigestDomain::FileContent,
        };
        let error = publish_failure("dest", wrong_kind);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner)
                if matches!(inner.kind(), ExecErrorKind::UnpublishableContentKind(_))
        ));

        // The one refusal whose destination is not the way the operator left
        // it: the attempt applied and only the record of it did not, and safe
        // Publish never undoes what it created. It gets its own code so an
        // operator does not read it as "nothing happened" and go looking for an
        // untouched destination.
        let unrecorded = PublishFailure::Unrecorded {
            outcome: giwri_exec::PublishAttemptOutcome::Created {
                created: vec![std::path::PathBuf::from("dest/README.md")],
            },
            reason: Box::new(PublishFailure::Storage(giwri_store::StoreError::new(
                "somewhere",
                giwri_store::StoreErrorKind::MissingContent,
            ))),
        };
        let error = publish_failure("dest", unrecorded);
        assert!(matches!(
            error,
            GiwriError::Exec(ref inner)
                if matches!(inner.kind(), ExecErrorKind::PublishUnrecorded(_))
        ));
        assert!(
            error.to_string().contains("could not be recorded"),
            "{error}"
        );
    }

    #[test]
    fn tree_publish_accepts_bare_content_id_and_keeps_existing_behavior() {
        let source = TempDir::new().unwrap();
        fs::write(source.path().join("giwri.toml"), "").unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let tree = captured_tree(source.path());
        let bare = render_content_id(tree.bytes());

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (rendered, sound) = run(false, source.path(), &bare, &target).unwrap();
        assert!(rendered.starts_with("published: created"), "{rendered}");
        assert!(sound);
        assert_eq!(fs::read(target.join("file.txt")).unwrap(), b"hello\n");
    }

    #[test]
    fn publishing_over_an_occupied_tree_destination_reports_a_human_refusal_summary() {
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
    fn a_tree_destination_the_engine_cannot_write_beneath_is_partial() {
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
    fn a_tree_destination_whose_parent_cannot_be_inspected_reports_failure() {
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
    fn an_unwritable_project_root_reports_storage_error() {
        use std::os::unix::fs::PermissionsExt as _;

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

    #[test]
    fn an_unwritable_registry_reports_its_own_storage_error() {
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
    fn file_publish_accepts_bare_content_id_and_creates_exactly_one_file() {
        let project = TempDir::new().unwrap();
        let digest = preserved_file(project.path(), b"round evidence\n");
        let bare = render_content_id(digest.bytes());
        let destination = project.path().join("round.json");
        let (rendered, sound) = run(true, project.path(), &bare, &destination).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["payload"]["outcome"], "created");
        assert_eq!(value["payload"]["created"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read(&destination).unwrap(), b"round evidence\n");
        assert!(sound);
    }

    /// The concise spelling round-trips across surfaces: the bare id the
    /// `capture` summary prints is exactly what `publish` accepts back.
    #[test]
    fn the_bare_id_capture_prints_is_accepted_back_by_publish() {
        let source = TempDir::new().unwrap();
        fs::write(
            source.path().join("giwri.toml"),
            "giwri_schema = \"0.3.0\"\n\n[project]\nname = \"p\"\n",
        )
        .unwrap();
        fs::write(source.path().join("file.txt"), "hello\n").unwrap();
        let rendered = crate::capture_command::run(false, source.path(), &mut Vec::new()).unwrap();
        let bare = rendered
            .strip_prefix("captured: ")
            .expect("the capture summary leads with the bare id")
            .split(' ')
            .next()
            .unwrap()
            .to_owned();
        assert_eq!(bare.len(), 64, "{rendered}");

        let destination = TempDir::new().unwrap();
        let target = destination.path().join("out");
        let (report, sound) = run(false, source.path(), &bare, &target).unwrap();
        assert!(sound, "{report}");
        assert_eq!(fs::read(target.join("file.txt")).unwrap(), b"hello\n");
    }

    #[test]
    fn file_publish_accepts_canonical_digest() {
        let project = TempDir::new().unwrap();
        let digest = preserved_file(project.path(), b"canonical\n");
        let destination = project.path().join("canonical.txt");
        let (_, sound) = run(true, project.path(), &digest.to_string(), &destination).unwrap();
        assert!(sound);
        assert_eq!(fs::read(&destination).unwrap(), b"canonical\n");
    }

    #[test]
    fn file_publish_refuses_an_occupied_destination_without_overwrite() {
        let project = TempDir::new().unwrap();
        let digest = preserved_file(project.path(), b"new\n");
        let destination = project.path().join("round.json");
        fs::write(&destination, b"old\n").unwrap();
        let (rendered, sound) =
            run(true, project.path(), &digest.to_string(), &destination).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(value["payload"]["outcome"], "refused_collision");
        assert_eq!(fs::read(&destination).unwrap(), b"old\n");
        assert!(!sound);
    }

    #[test]
    fn non_publishable_kind_refuses_before_destination_mutation() {
        let project = TempDir::new().unwrap();
        let content = ContentStore::new(LocalObjectStore::create(project.path()).unwrap());
        let digest = content
            .preserve(DigestDomain::CollectionValue, b"collection")
            .unwrap()
            .digest();
        let destination = project.path().join("must-not-exist");
        let error = run(true, project.path(), &digest.to_string(), &destination).unwrap_err();
        assert!(!destination.exists());
        assert_eq!(
            crate::error_code::code(&error),
            "unpublishable_content_kind"
        );
    }

    /// The object store is the second substrate component to open: the
    /// shared metadata file's content-index role creates fine beneath a
    /// writable `store`, and then the object store's own layout is refused
    /// because a file squats where its directories belong.
    #[test]
    fn an_object_store_the_engine_cannot_create_reports_its_own_storage_error() {
        let project = TempDir::new().unwrap();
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

        let destination = project.path().join("must-not-exist");
        let error = run(true, project.path(), &"0".repeat(64), &destination).unwrap_err();

        assert!(!destination.exists());
        assert_eq!(
            crate::error_code::code(&error),
            "unwritable_engine_substrate"
        );
    }

    /// A destination beneath a file parent fails the file Publish before any
    /// mutation, and the CLI locates that failure at the destination.
    #[test]
    fn a_file_destination_beneath_a_file_parent_is_a_located_destination_error() {
        let project = TempDir::new().unwrap();
        let digest = preserved_file(project.path(), b"blocked\n");
        let blocker = project.path().join("blocker");
        fs::write(&blocker, b"a file where the parent must be\n").unwrap();

        let beneath = blocker.join("out");
        let error = run(true, project.path(), &digest.to_string(), &beneath).unwrap_err();

        assert_eq!(
            fs::read(&blocker).unwrap(),
            b"a file where the parent must be\n"
        );
        assert_eq!(
            crate::error_code::code(&error),
            "publish_destination_failed"
        );
    }

    /// A well-formed reference that resolves to nothing is a source failure
    /// located at the reference, and the destination stays untouched.
    #[test]
    fn an_unresolvable_content_ref_is_a_located_source_error() {
        let project = TempDir::new().unwrap();
        let destination = project.path().join("must-not-exist");
        let error = run(true, project.path(), &"0".repeat(64), &destination).unwrap_err();
        assert!(!destination.exists());
        assert_eq!(crate::error_code::code(&error), "publish_source_failed");
    }

    #[test]
    fn malformed_content_ref_is_located() {
        let project = TempDir::new().unwrap();
        let error = run(true, project.path(), "not-a-digest", project.path()).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "malformed_content_ref");
    }
}
