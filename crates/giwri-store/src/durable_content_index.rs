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
use crate::store_error::{LocatedRegistry, StoreError, StoreErrorKind, StoreResult};
use giwri_core::EnginePrivateRoot;
use redb::{Database, ReadableDatabase as _, ReadableTable as _, TableDefinition};
use std::path::Path;
use std::sync::Arc;

const REGISTRY_DIRECTORY: &str = "store";
const REGISTRY_FILE: &str = "registry.giwri";
const INDEX_LOCATION: &str = "store/registry.giwri:giwri.content-by-id";
const CONTENT_BY_ID: TableDefinition<'_, &str, &str> = TableDefinition::new("giwri.content-by-id");

/// Durable rebuildable content lookup metadata.
pub struct DurableContentIndex {
    database: Arc<Database>,
}

impl DurableContentIndex {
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
        std::fs::create_dir_all(&directory).registry_write(INDEX_LOCATION)?;
        let database =
            Database::create(directory.join(REGISTRY_FILE)).registry_write(INDEX_LOCATION)?;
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
        let transaction = self.database.begin_write().registry_write(INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(INDEX_LOCATION)?;
            table.insert(key, value).registry_write(INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(INDEX_LOCATION)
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
        let transaction = self.database.begin_write().registry_write(INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(INDEX_LOCATION)?;
            if let Some(existing) = table.get(key.as_str()).registry_read(INDEX_LOCATION)? {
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
                .registry_write(INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(INDEX_LOCATION)
    }

    fn lookup(&self, key: &str) -> StoreResult<Option<ContentDescriptor>> {
        let transaction = self.database.begin_read().registry_read(INDEX_LOCATION)?;
        let table = match transaction.open_table(CONTENT_BY_ID) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
            Err(error) => {
                return Err(StoreError::new(
                    INDEX_LOCATION,
                    StoreErrorKind::UnreadableRecordRegistry(error.to_string()),
                ));
            }
        };
        match table.get(key).registry_read(INDEX_LOCATION)? {
            Some(value) => ContentDescriptor::decode(key, value.value()).map(Some),
            None => Ok(None),
        }
    }

    fn enumerate(&self) -> StoreResult<Vec<ContentDescriptor>> {
        let transaction = self.database.begin_read().registry_read(INDEX_LOCATION)?;
        let table = match transaction.open_table(CONTENT_BY_ID) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(Vec::new()),
            Err(error) => {
                return Err(StoreError::new(
                    INDEX_LOCATION,
                    StoreErrorKind::UnreadableRecordRegistry(error.to_string()),
                ));
            }
        };
        let mut descriptors = Vec::new();
        for entry in table.iter().registry_read(INDEX_LOCATION)? {
            let (key, value) = entry.registry_read(INDEX_LOCATION)?;
            descriptors.push(ContentDescriptor::decode(key.value(), value.value())?);
        }
        Ok(descriptors)
    }

    fn discard(&self, key: &str) -> StoreResult<()> {
        let transaction = self.database.begin_write().registry_write(INDEX_LOCATION)?;
        {
            let mut table = transaction
                .open_table(CONTENT_BY_ID)
                .registry_write(INDEX_LOCATION)?;
            table.remove(key).registry_write(INDEX_LOCATION)?;
        }
        transaction.commit().registry_write(INDEX_LOCATION)
    }

    fn clear(&self) -> StoreResult<()> {
        let transaction = self.database.begin_write().registry_write(INDEX_LOCATION)?;
        transaction
            .delete_table(CONTENT_BY_ID)
            .registry_write(INDEX_LOCATION)?;
        transaction.commit().registry_write(INDEX_LOCATION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContentKind;
    use giwri_core::{ContentDigest, DigestDomain};
    use tempfile::TempDir;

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
        let enumerate = index.enumerate().unwrap_err();
        assert!(
            matches!(
                enumerate.kind(),
                StoreErrorKind::UnreadableRecordRegistry(_)
            ),
            "{enumerate}"
        );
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
