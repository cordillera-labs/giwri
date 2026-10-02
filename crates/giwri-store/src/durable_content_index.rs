//! Durable rebuildable content lookup metadata in the existing redb file.
//!
//! This adapter owns the `giwri.content-by-id` table and nothing authoritative.
//! It intentionally lives in the same metadata file used by
//! `DurableRecordRegistry`. redb keeps one exclusive handle per open database,
//! so callers that need both roles in one process share one handle — open
//! either role, then derive the other from it — rather than opening the file
//! twice. Sharing the handle shares nothing semantic: the roles own disjoint
//! tables, and nothing authoritative ever reads this one.

use crate::content_index::{ContentDescriptor, ContentIndex};
use crate::durable_registry::{REGISTRY_DIRECTORY, REGISTRY_FILE, written_table};
use crate::store_error::{LocatedRegistry, StoreError, StoreErrorKind, StoreResult};
use giwri_domain::EnginePrivateRoot;
use redb::{Database, ReadableDatabase as _, ReadableTable as _, TableDefinition};
use std::path::Path;
use std::sync::Arc;

/// Where a content-index defect or backend failure is located: the shared
/// metadata file and the index's own table, never the content it mislays.
///
/// Exported so callers that report index defects name the physical layout
/// from the one crate that owns it instead of restating it as a literal that
/// could drift.
pub const CONTENT_INDEX_LOCATION: &str = "store/registry.giwri:giwri.content-by-id";
const CONTENT_BY_ID: TableDefinition<'_, &str, &str> = TableDefinition::new("giwri.content-by-id");

/// Durable rebuildable content lookup metadata.
pub struct DurableContentIndex {
    database: Arc<Database>,
}

impl DurableContentIndex {
    /// Opens the existing shared metadata database without creating its
    /// directory or file.
    ///
    /// This is for read-only maintenance planning: an absent database means
    /// there is no durable record registry to open, and the caller can model
    /// that state as an empty admission snapshot while still inspecting an
    /// existing local object layout.
    ///
    /// # Errors
    ///
    /// Returns a registry-storage failure when the existing path is not a
    /// regular file or cannot be opened.
    pub fn open_existing(project_root: &Path) -> StoreResult<Option<Self>> {
        let directory = project_root
            .join(EnginePrivateRoot::giwri_state().location().as_str())
            .join(REGISTRY_DIRECTORY);
        let path = directory.join(REGISTRY_FILE);
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_file() => {
                let database = crate::durable_registry::opened_registry(
                    Database::open(path),
                    CONTENT_INDEX_LOCATION,
                )?;
                Ok(Some(Self {
                    database: Arc::new(database),
                }))
            }
            Ok(_) => Err(StoreError::new(
                CONTENT_INDEX_LOCATION,
                StoreErrorKind::UnwritableRecordRegistry(
                    "the existing metadata path is not a regular file".to_owned(),
                ),
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(StoreError::new(
                CONTENT_INDEX_LOCATION,
                StoreErrorKind::UnwritableRecordRegistry(error.to_string()),
            )),
        }
    }

    /// Opens the content-index role in the project's existing metadata file.
    ///
    /// # Errors
    ///
    /// Returns a registry-storage failure when the file cannot be created or
    /// opened. redb intentionally locks the file per open database handle, so
    /// a caller that also needs the authoritative registry derives it from
    /// this handle through
    /// [`DurableRecordRegistry::observed_by_with_content_index`](crate::DurableRecordRegistry::observed_by_with_content_index)
    /// rather than opening the file a second time.
    pub fn create(project_root: &Path) -> StoreResult<Self> {
        let directory = project_root
            .join(EnginePrivateRoot::giwri_state().location().as_str())
            .join(REGISTRY_DIRECTORY);
        std::fs::create_dir_all(&directory).registry_write(CONTENT_INDEX_LOCATION)?;
        let database = crate::durable_registry::opened_registry(
            Database::create(directory.join(REGISTRY_FILE)),
            CONTENT_INDEX_LOCATION,
        )?;
        Ok(Self {
            database: Arc::new(database),
        })
    }

    /// The content-index role over an already-open shared metadata database.
    ///
    /// This is how a second semantic role joins a metadata file whose one
    /// exclusive handle another role already holds.
    pub(crate) fn from_shared_database(database: Arc<Database>) -> Self {
        Self { database }
    }

    /// The exclusive metadata handle, for a sibling semantic role to share.
    pub(crate) fn shared_database(&self) -> Arc<Database> {
        Arc::clone(&self.database)
    }

    #[cfg(test)]
    pub(crate) fn corrupt_raw(&self, key: &str, value: &str) -> StoreResult<()> {
        let transaction = self
            .database
            .begin_write()
            .registry_write(CONTENT_INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(CONTENT_INDEX_LOCATION)?;
            table
                .insert(key, value)
                .registry_write(CONTENT_INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(CONTENT_INDEX_LOCATION)
    }
}

impl std::fmt::Debug for DurableContentIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DurableContentIndex")
    }
}

impl ContentIndex for DurableContentIndex {
    fn install(&self, descriptor: &ContentDescriptor) -> StoreResult<()> {
        let key = descriptor.key();
        let encoded = descriptor.encode();
        let transaction = self
            .database
            .begin_write()
            .registry_write(CONTENT_INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(CONTENT_INDEX_LOCATION)?;
            if let Some(existing) = table
                .get(key.as_str())
                .registry_read(CONTENT_INDEX_LOCATION)?
            {
                let existing = ContentDescriptor::decode(&key, existing.value())?;
                if existing.digest() != descriptor.digest() {
                    return Err(StoreError::new(
                        format!("content-index/{key}"),
                        StoreErrorKind::ObjectIdentityConflict,
                    ));
                }
                return Ok(());
            }
            table
                .insert(key.as_str(), encoded.as_str())
                .registry_write(CONTENT_INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(CONTENT_INDEX_LOCATION)
    }

    fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
        let transaction = self
            .database
            .begin_read()
            .registry_read(CONTENT_INDEX_LOCATION)?;
        let Some(table) = written_table(
            transaction.open_table(CONTENT_BY_ID),
            CONTENT_INDEX_LOCATION,
        )?
        else {
            return Ok(None);
        };
        match table.get(key).registry_read(CONTENT_INDEX_LOCATION)? {
            Some(value) => ContentDescriptor::decode(key, value.value()).map(Some),
            None => Ok(None),
        }
    }

    fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
        let transaction = self
            .database
            .begin_read()
            .registry_read(CONTENT_INDEX_LOCATION)?;
        let Some(table) = written_table(
            transaction.open_table(CONTENT_BY_ID),
            CONTENT_INDEX_LOCATION,
        )?
        else {
            return Ok(Vec::new());
        };
        let mut descriptors = Vec::new();
        for entry in table.iter().registry_read(CONTENT_INDEX_LOCATION)? {
            let (key, value) = entry.registry_read(CONTENT_INDEX_LOCATION)?;
            descriptors.push(ContentDescriptor::decode(key.value(), value.value())?);
        }
        Ok(descriptors)
    }

    fn discard(&self, key: &str) -> StoreResult<()> {
        let transaction = self
            .database
            .begin_write()
            .registry_write(CONTENT_INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(CONTENT_INDEX_LOCATION)?;
            table.remove(key).registry_write(CONTENT_INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(CONTENT_INDEX_LOCATION)
    }

    fn clear(&self) -> StoreResult<()> {
        let transaction = self
            .database
            .begin_write()
            .registry_write(CONTENT_INDEX_LOCATION)?;
        transaction
            .delete_table(CONTENT_BY_ID)
            .registry_write(CONTENT_INDEX_LOCATION)?;
        transaction.commit().registry_write(CONTENT_INDEX_LOCATION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContentKind;
    use giwri_domain::{ContentDigest, DigestDomain};
    use tempfile::TempDir;

    #[test]
    fn the_index_location_names_the_shared_registry_file_and_its_own_table() {
        use redb::TableHandle as _;
        assert_eq!(
            CONTENT_INDEX_LOCATION,
            format!(
                "{REGISTRY_DIRECTORY}/{REGISTRY_FILE}:{}",
                CONTENT_BY_ID.name()
            ),
            "the exported location must restate nothing: it is the shared \
             registry file's own constants plus this role's table"
        );
    }

    #[test]
    fn durable_index_survives_reopen_and_is_idempotent() {
        let project = TempDir::new().unwrap();
        let digest = ContentDigest::compute(DigestDomain::Tree, b"tree");
        let descriptor = ContentDescriptor::whole(digest);
        {
            let index = DurableContentIndex::create(project.path()).unwrap();
            assert!(format!("{index:?}").contains("DurableContentIndex"));
            index.install(&descriptor).unwrap();
            index.install(&descriptor).unwrap();
            assert_eq!(
                index.lookup(&descriptor.key()).unwrap(),
                Some(descriptor.clone())
            );
            assert_eq!(index.lookup(&"0".repeat(64)).unwrap(), None);
        }
        let reopened = DurableContentIndex::create(project.path()).unwrap();
        assert_eq!(reopened.enumerate().unwrap(), vec![descriptor]);
    }

    #[test]
    fn opening_an_absent_index_is_noncreating() {
        let project = TempDir::new().unwrap();
        let path = project
            .path()
            .join(EnginePrivateRoot::giwri_state().location().as_str())
            .join(REGISTRY_DIRECTORY)
            .join(REGISTRY_FILE);

        assert!(
            DurableContentIndex::open_existing(project.path())
                .unwrap()
                .is_none()
        );
        assert!(!path.exists());
        assert!(!project.path().join(".giwri").exists());
    }

    #[test]
    fn opening_an_index_beneath_a_non_directory_reports_the_path_error() {
        let project = TempDir::new().unwrap();
        let not_a_directory = project.path().join("not-a-directory");
        std::fs::write(&not_a_directory, b"file").unwrap();

        let error = DurableContentIndex::open_existing(&not_a_directory)
            .expect_err("the intermediate path component cannot be traversed");

        assert!(
            matches!(error.kind(), StoreErrorKind::UnwritableRecordRegistry(_)),
            "{error}"
        );
    }

    #[test]
    fn opening_an_existing_index_reuses_the_shared_database() {
        let project = TempDir::new().unwrap();
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"retained");
        let descriptor = ContentDescriptor::whole(digest);
        {
            let index = DurableContentIndex::create(project.path()).unwrap();
            index.install(&descriptor).unwrap();
        }

        let reopened = DurableContentIndex::open_existing(project.path())
            .unwrap()
            .expect("the existing metadata file opens");
        assert_eq!(
            reopened.lookup(&descriptor.key()).unwrap(),
            Some(descriptor)
        );
    }

    #[test]
    fn discarding_a_missing_index_entry_is_a_no_op() {
        let project = TempDir::new().unwrap();
        let index = DurableContentIndex::create(project.path()).unwrap();

        index
            .discard("an-absent-key")
            .expect("a missing rebuildable table has nothing to discard");

        assert_eq!(index.enumerate().unwrap(), [] as [ContentDescriptor; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn opening_an_index_symlink_refuses_without_following_it() {
        use std::os::unix::fs::symlink;

        let project = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        let outside_file = outside.path().join("metadata");
        std::fs::write(&outside_file, b"outside").unwrap();
        let directory = project
            .path()
            .join(EnginePrivateRoot::giwri_state().location().as_str())
            .join(REGISTRY_DIRECTORY);
        std::fs::create_dir_all(&directory).unwrap();
        symlink(&outside_file, directory.join(REGISTRY_FILE)).unwrap();

        let error = DurableContentIndex::open_existing(project.path()).unwrap_err();
        assert!(error.to_string().contains("not a regular file"), "{error}");
        assert_eq!(std::fs::read(outside_file).unwrap(), b"outside");
    }

    #[test]
    fn a_durable_hash_collision_is_refused_not_adopted() {
        let project = TempDir::new().unwrap();
        let index = DurableContentIndex::create(project.path()).unwrap();
        let descriptor = ContentDescriptor::whole(ContentDigest::compute(
            DigestDomain::FileContent,
            b"same durable descriptor",
        ));
        index.install(&descriptor).unwrap();

        let conflicting = ContentDescriptor::whole(ContentDigest::from_blake3_bytes(
            DigestDomain::Tree,
            *descriptor.digest().bytes(),
        ));
        let error = index.install(&conflicting).unwrap_err();
        assert_eq!(error.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(
            error.location(),
            format!("content-index/{}", descriptor.key())
        );
        assert_eq!(
            index.lookup(&descriptor.key()).unwrap(),
            Some(descriptor),
            "the first installation stands untouched by the refused conflict"
        );
    }

    #[test]
    fn a_mistyped_metadata_table_is_reported_not_adopted() {
        let project = TempDir::new().unwrap();
        let index = DurableContentIndex::create(project.path()).unwrap();
        let mistyped: TableDefinition<'_, &str, u64> = TableDefinition::new("giwri.content-by-id");
        let transaction = index.database.begin_write().unwrap();
        {
            let mut table = transaction.open_table(mistyped).unwrap();
            table.insert("aa", &1_u64).unwrap();
        }
        transaction.commit().unwrap();

        let lookup = index.lookup("aa").unwrap_err();
        assert!(
            matches!(lookup.kind(), StoreErrorKind::UnreadableRecordRegistry(_)),
            "{lookup}"
        );
        let refused = index.enumerate().unwrap_err();
        assert!(
            matches!(refused.kind(), StoreErrorKind::UnreadableRecordRegistry(_)),
            "{refused}"
        );
        let discarded = index.discard("aa").unwrap_err();
        assert_eq!(discarded.code(), "unwritable_record_registry");
    }

    #[test]
    fn malformed_entry_is_an_index_defect_not_a_content_claim() {
        let project = TempDir::new().unwrap();
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"file");
        let descriptor = ContentDescriptor::whole(digest);
        let index = DurableContentIndex::create(project.path()).unwrap();
        index
            .corrupt_raw(&descriptor.key(), "{\"descriptor_version\":999}")
            .unwrap();
        let error = index.lookup(&descriptor.key()).unwrap_err();
        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnexpectedRegistryEntry(_)
        ));
        assert_eq!(descriptor.kind(), ContentKind::File);
    }
}
