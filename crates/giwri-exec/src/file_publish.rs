//! Safe create-only Publish for one immutable file-content value.
//!
//! Tree Publish keeps its established planner in [`crate::publish`]. A bare
//! file has no tree intent metadata and therefore has one portable publication
//! shape: exactly one ordinary file at mode `0644`. This module records the
//! same `publish-attempt` body family as tree Publish; `source` was already a
//! generic [`ContentDigest`], so no record-schema fork is required.

use crate::record_encoding::{body, member};
use giwri_core::{
    AuthorityContext, ContentDigest, DigestDomain, PublishAttemptId, RecordId, RecordKind,
};
use giwri_definition::{AuthorityEnvelopeError, CanonicalJson, authority_envelope};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

const PUBLISHED_FILE_MODE: u32 = 0o644;

/// Definite outcome of one file Publish attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilePublishAttemptOutcome {
    /// The destination file was created with exactly the source bytes.
    Created { created: PathBuf },
    /// The destination was already occupied, so nothing was changed.
    RefusedCollision { collision: PathBuf },
    /// Exclusive creation succeeded but a later write/sync/mode operation was
    /// refused. Safe Publish never deletes the file it created to hide this.
    Partial { created: PathBuf, refusal: String },
}

impl FilePublishAttemptOutcome {
    /// Stable record keyword shared with tree Publish.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Created { .. } => "created",
            Self::RefusedCollision { .. } => "refused_collision",
            Self::Partial { .. } => "partial",
        }
    }

    /// Path created by the attempt, when one exists.
    #[must_use]
    pub fn created(&self) -> &[PathBuf] {
        match self {
            Self::Created { created } | Self::Partial { created, .. } => {
                std::slice::from_ref(created)
            }
            Self::RefusedCollision { .. } => &[],
        }
    }

    /// Occupied destination path on a clean refusal.
    #[must_use]
    pub fn collisions(&self) -> &[PathBuf] {
        match self {
            Self::RefusedCollision { collision } => std::slice::from_ref(collision),
            Self::Created { .. } | Self::Partial { .. } => &[],
        }
    }

    /// Refusal text after creation, if the attempt became partial.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Partial { refusal, .. } => Some(refusal),
            Self::Created { .. } | Self::RefusedCollision { .. } => None,
        }
    }

    fn canonical(&self) -> CanonicalJson {
        match self {
            Self::Created { created } => CanonicalJson::object_of_distinct_members(vec![
                member(
                    "created",
                    CanonicalJson::array([CanonicalJson::string(created.to_string_lossy())]),
                ),
                member("kind", CanonicalJson::string(self.keyword())),
            ]),
            Self::RefusedCollision { collision } => {
                CanonicalJson::object_of_distinct_members(vec![
                    member(
                        "collisions",
                        CanonicalJson::array([CanonicalJson::object_of_distinct_members(vec![
                            member("found", CanonicalJson::string("file")),
                            member("needed", CanonicalJson::string("file")),
                            member("path", CanonicalJson::string(collision.to_string_lossy())),
                        ])]),
                    ),
                    member("kind", CanonicalJson::string(self.keyword())),
                ])
            }
            Self::Partial { created, refusal } => CanonicalJson::object_of_distinct_members(vec![
                member(
                    "created",
                    CanonicalJson::array([CanonicalJson::string(created.to_string_lossy())]),
                ),
                member("kind", CanonicalJson::string(self.keyword())),
                member(
                    "refusal",
                    CanonicalJson::object_of_distinct_members(vec![
                        member("message", CanonicalJson::string(refusal)),
                        member("path", CanonicalJson::string(created.to_string_lossy())),
                    ]),
                ),
            ]),
        }
    }
}

/// One recorded file-Publish completion.
#[derive(Debug)]
pub struct FilePublishOutcome {
    source: ContentDigest,
    outcome: FilePublishAttemptOutcome,
    finalized: Finalized,
}

impl FilePublishOutcome {
    #[must_use]
    pub const fn source(&self) -> ContentDigest {
        self.source
    }

    #[must_use]
    pub const fn outcome(&self) -> &FilePublishAttemptOutcome {
        &self.outcome
    }

    #[must_use]
    pub const fn finalized(&self) -> &Finalized {
        &self.finalized
    }
}

/// Failure before a definite external-effect outcome can be recorded.
#[derive(Debug)]
pub enum FilePublishFailure {
    Source(StoreError),
    Destination { path: PathBuf, message: String },
    Encoding(AuthorityEnvelopeError),
    Storage(StoreError),
}

impl fmt::Display for FilePublishFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) | Self::Storage(error) => error.fmt(f),
            Self::Destination { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Encoding(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for FilePublishFailure {}

/// Publishes one immutable `file-content` value to exactly `destination` in
/// create-only safe mode and records the attempt.
///
/// Parents are not synthesized: unlike a tree, a file source contains no
/// directory structure to publish. The destination's existing parent must be a
/// directory. An occupied destination is a definite refusal, not a failure.
///
/// # Errors
///
/// Returns a source failure if `source` is unavailable or is not file content,
/// a destination failure if the parent cannot be inspected, an encoding
/// failure if the authority envelope is not canonicalizable, or a storage
/// failure if the attempt body cannot be preserved/admitted.
///
/// # Panics
///
/// Cannot panic in practice: a generated `PublishAttemptId` is a version 7
/// UUID by construction, so the record identity it names always forms. The
/// assertion is kept rather than silently coerced because a violation would
/// mean identity generation had changed underneath the effect recorder.
pub fn publish_safe_file<P, R>(
    source: ContentDigest,
    destination: &Path,
    authority: &AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<FilePublishOutcome, FilePublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if source.domain() != DigestDomain::FileContent {
        return Err(FilePublishFailure::Source(StoreError::new(
            source.to_string(),
            giwri_store::StoreErrorKind::MissingContent,
        )));
    }
    let bytes = content.load(&source).map_err(FilePublishFailure::Source)?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty());
    if let Some(parent) = parent {
        let metadata = fs::metadata(parent).map_err(|error| FilePublishFailure::Destination {
            path: parent.to_path_buf(),
            message: error.to_string(),
        })?;
        if !metadata.is_dir() {
            return Err(FilePublishFailure::Destination {
                path: parent.to_path_buf(),
                message: "destination parent is not a directory".to_owned(),
            });
        }
    }

    let pre_state = match fs::symlink_metadata(destination) {
        Ok(_) => "file",
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "absent",
        Err(error) => {
            return Err(FilePublishFailure::Destination {
                path: destination.to_path_buf(),
                message: error.to_string(),
            });
        }
    };

    let outcome = if pre_state == "absent" {
        match create_file(destination, &bytes) {
            Ok(()) => FilePublishAttemptOutcome::Created {
                created: destination.to_path_buf(),
            },
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                FilePublishAttemptOutcome::RefusedCollision {
                    collision: destination.to_path_buf(),
                }
            }
            Err(error) => FilePublishAttemptOutcome::Partial {
                created: destination.to_path_buf(),
                refusal: error.to_string(),
            },
        }
    } else {
        FilePublishAttemptOutcome::RefusedCollision {
            collision: destination.to_path_buf(),
        }
    };

    let attempt = PublishAttemptId::generate();
    let record_id = RecordId::new(RecordKind::PublishAttempt, attempt.as_uuid())
        .expect("a generated PublishAttemptId is a valid version 7 UUID");
    let body = body(vec![
        member(
            "authority",
            authority_envelope(authority).map_err(FilePublishFailure::Encoding)?,
        ),
        member(
            "destination",
            CanonicalJson::object_of_distinct_members(vec![
                member("pre_state", CanonicalJson::string(pre_state)),
                member("root", CanonicalJson::string(destination.to_string_lossy())),
            ]),
        ),
        member("id", CanonicalJson::string(record_id.to_string())),
        member("mode", CanonicalJson::string("safe")),
        member("outcome", outcome.canonical()),
        member("source", CanonicalJson::string(source.to_string())),
    ]);
    let preserved = content
        .preserve(DigestDomain::PublishAttempt, &body)
        .map_err(FilePublishFailure::Storage)?;
    let mut transaction = registry.begin().map_err(FilePublishFailure::Storage)?;
    transaction
        .admit(record_id, preserved)
        .map_err(FilePublishFailure::Storage)?;
    let finalized = transaction
        .finalize()
        .map_err(FilePublishFailure::Storage)?;

    Ok(FilePublishOutcome {
        source,
        outcome,
        finalized,
    })
}

fn create_file(destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(PUBLISHED_FILE_MODE)
        .open(destination)?;
    file.write_all(bytes)?;
    file.set_permissions(fs::Permissions::from_mode(PUBLISHED_FILE_MODE))?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::{
        ClockQuality, Interface, InvocationCause, ObservationTimestamp, PrincipalCandidates,
    };
    use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore};
    use tempfile::TempDir;

    fn authority() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
        )
    }

    #[test]
    fn one_file_is_published_byte_exact_at_mode_0644_and_recorded() {
        let root = TempDir::new().unwrap();
        let content = std::sync::Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let source = content
            .preserve(DigestDomain::FileContent, b"review round\n")
            .unwrap()
            .digest();
        let destination = root.path().join("published.json");

        let published = publish_safe_file(
            source,
            &destination,
            &authority(),
            content.as_ref(),
            &registry,
        )
        .unwrap();

        assert_eq!(published.source(), source);
        assert_eq!(fs::read(&destination).unwrap(), b"review round\n");
        assert_eq!(
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(published.outcome().keyword(), "created");
        assert_eq!(published.finalized().len(), 1);
    }

    #[test]
    fn occupied_destination_refuses_before_mutation() {
        let root = TempDir::new().unwrap();
        let content = std::sync::Arc::new(ContentStore::new(
            LocalObjectStore::create(root.path()).unwrap(),
        ));
        let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let source = content
            .preserve(DigestDomain::FileContent, b"new\n")
            .unwrap()
            .digest();
        let destination = root.path().join("published.txt");
        fs::write(&destination, b"old\n").unwrap();

        let published = publish_safe_file(
            source,
            &destination,
            &authority(),
            content.as_ref(),
            &registry,
        )
        .unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"old\n");
        assert_eq!(published.outcome().keyword(), "refused_collision");
        assert!(published.outcome().created().is_empty());
    }
}
