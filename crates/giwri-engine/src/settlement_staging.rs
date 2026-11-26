//! Where a launched fail-fast member's candidate output waits for its
//! settlement claim (plan §4.8, revision 8.7).
//!
//! A running member's output must never reach the CAS or any consumer
//! unless its settlement claim wins against a concurrent group stop. So the
//! executor preserves everything the terminal path would have preserved —
//! slot values, stdio fragments, harvested evidence, and the bodies of the
//! `WakingResult` and fate it would have admitted — into a private object
//! store of its own, beneath the engine-private root and outside the logical
//! CAS:
//!
//! ```text
//! .giwri/staging/<waking uuid>/.giwri/store/objects/...
//! ```
//!
//! The store is the ordinary [`LocalObjectStore`], so staging is durable by
//! the one insertion sequence every object in GIWRI crosses (bytes forced,
//! then the name, then the directory entries), not by a second
//! implementation of it. Its directories are synchronized when it is
//! created.
//!
//! Unclaimed staging is not authoritative: nothing names it. A settlement
//! claim names it (its [`crate::SettlementBinding`]), and publication then
//! copies exactly the bound objects into the CAS. Staging is discarded once
//! its claim has lost, or once its publication has been admitted.

use giwri_domain::{ContentDigest, EnginePrivateRoot, WakingId};
use giwri_store::{
    ContentStore, LocalObjectStore, StoreError, StoreErrorKind, StoreResult,
    digest_from_physical_identity, synchronize_directory,
};
use std::path::{Path, PathBuf};

/// The staging directory, beneath the engine-private root.
pub const STAGING_DIRECTORY: &str = "staging";

/// One Waking's private, durable staging.
#[derive(Debug)]
pub struct SettlementStaging {
    directory: PathBuf,
    content: ContentStore<LocalObjectStore>,
}

impl SettlementStaging {
    /// The engine-private root of `project_root`, which staging lives
    /// beneath.
    #[must_use]
    pub fn engine_root_of(project_root: &Path) -> PathBuf {
        project_root.join(EnginePrivateRoot::giwri_state().location().as_str())
    }

    /// Where `waking`'s staging lives beneath `engine_root`.
    #[must_use]
    pub fn directory_for(engine_root: &Path, waking: WakingId) -> PathBuf {
        engine_root
            .join(STAGING_DIRECTORY)
            .join(waking.as_uuid().to_string())
    }

    /// Creates `waking`'s staging beneath `engine_root`, durably, or opens
    /// what an earlier attempt at the same creation left.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that kept the layout from being created
    /// or its directories from being synchronized.
    ///
    /// # Panics
    ///
    /// Never: a staging directory is two components beneath `engine_root`.
    pub fn create(engine_root: &Path, waking: WakingId) -> StoreResult<Self> {
        let directory = Self::directory_for(engine_root, waking);
        let parent = directory
            .parent()
            .expect("a staging directory has the staging root as its parent");
        std::fs::create_dir_all(&directory).map_err(|error| {
            StoreError::new(
                directory.display().to_string(),
                StoreErrorKind::UnwritableObjectStore(error.to_string()),
            )
        })?;
        let objects = LocalObjectStore::create(&directory)?;
        synchronize_directory(parent, &parent.display().to_string())?;
        let engine_root = parent
            .parent()
            .expect("the staging root lives beneath the engine-private root");
        synchronize_directory(engine_root, &engine_root.display().to_string())?;
        Ok(Self {
            directory,
            content: ContentStore::new(objects),
        })
    }

    /// Opens `waking`'s staging, or `None` when there is none.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that kept an existing layout from being
    /// read.
    pub fn open(engine_root: &Path, waking: WakingId) -> StoreResult<Option<Self>> {
        let directory = Self::directory_for(engine_root, waking);
        Ok(
            LocalObjectStore::open_existing(&directory)?.map(|objects| Self {
                directory,
                content: ContentStore::new(objects),
            }),
        )
    }

    /// The staging's own content store.
    #[must_use]
    pub const fn content(&self) -> &ContentStore<LocalObjectStore> {
        &self.content
    }

    /// Every object staged, in canonical order.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that kept the inventory from being read,
    /// or [`StoreErrorKind::UnexpectedStoreEntry`] for an entry no staged
    /// object could have left.
    pub fn objects(&self) -> StoreResult<Vec<ContentDigest>> {
        let mut digests = self
            .content
            .physical_objects()
            .stored_identities()?
            .iter()
            .map(digest_from_physical_identity)
            .collect::<StoreResult<Vec<_>>>()?;
        digests.sort_by_key(ToString::to_string);
        Ok(digests)
    }

    /// Removes the staging, and the directory entry that named it, durably.
    ///
    /// # Errors
    ///
    /// Returns the filesystem failure that kept it from being removed.
    pub fn discard(self) -> StoreResult<()> {
        Self::discard_at(&self.directory)
    }

    /// Removes `waking`'s staging beneath `engine_root`, if any.
    ///
    /// # Errors
    ///
    /// As [`Self::discard`].
    pub fn discard_for(engine_root: &Path, waking: WakingId) -> StoreResult<()> {
        Self::discard_at(&Self::directory_for(engine_root, waking))
    }

    fn discard_at(directory: &Path) -> StoreResult<()> {
        match std::fs::remove_dir_all(directory) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(StoreError::new(
                    directory.display().to_string(),
                    StoreErrorKind::UnwritableObjectStore(error.to_string()),
                ));
            }
            _ => {}
        }
        let parent = directory
            .parent()
            .expect("a staging directory has the staging root as its parent");
        if parent.exists() {
            synchronize_directory(parent, &parent.display().to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DigestDomain;

    #[test]
    fn staging_is_private_durable_enumerable_and_discarded_whole() {
        let directory = tempfile::tempdir().unwrap();
        let project = SettlementStaging::engine_root_of(directory.path());
        let waking = WakingId::generate();
        assert!(SettlementStaging::open(&project, waking).unwrap().is_none());
        let staging = SettlementStaging::create(&project, waking).unwrap();
        let directory = SettlementStaging::directory_for(&project, waking);
        assert!(directory.starts_with(directory_root(&project)));
        let first = staging
            .content()
            .preserve(DigestDomain::FileContent, b"b")
            .unwrap()
            .digest();
        let second = staging
            .content()
            .preserve(DigestDomain::Tree, b"a")
            .unwrap()
            .digest();
        let mut expected = vec![first, second];
        expected.sort_by_key(ToString::to_string);
        assert_eq!(staging.objects().unwrap(), expected);
        assert!(
            LocalObjectStore::open_existing(project.parent().unwrap())
                .unwrap()
                .is_none(),
            "nothing reached the project's CAS"
        );

        let reopened = SettlementStaging::open(&project, waking)
            .unwrap()
            .expect("staging survives its writer");
        assert_eq!(reopened.content().load(&first).unwrap(), b"b");
        let again = SettlementStaging::create(&project, waking).unwrap();
        assert_eq!(again.objects().unwrap(), expected);

        reopened.discard().unwrap();
        assert!(!directory.exists());
        SettlementStaging::discard_for(&project, waking).unwrap();
        SettlementStaging::discard_for(&project.join("never"), waking).unwrap();
    }

    fn directory_root(engine_root: &Path) -> PathBuf {
        engine_root.join(STAGING_DIRECTORY)
    }

    #[test]
    fn staging_that_cannot_be_made_or_read_is_a_storage_failure() {
        use std::os::unix::fs::PermissionsExt as _;
        let scratch = tempfile::tempdir().unwrap();
        let project = scratch.path().join(".giwri");
        let blocked = scratch.path().join("file");
        std::fs::write(&blocked, b"not a directory").unwrap();
        let waking = WakingId::generate();
        assert!(SettlementStaging::create(&blocked, waking).is_err());

        let staging = SettlementStaging::create(&project, waking).unwrap();
        let objects = SettlementStaging::directory_for(&project, waking)
            .join(".giwri")
            .join("store")
            .join("objects");
        std::fs::create_dir_all(objects.join("not-a-domain").join("00")).unwrap();
        std::fs::write(objects.join("not-a-domain").join("00").join("x"), b"x").unwrap();
        assert!(staging.objects().is_err());

        let directory = SettlementStaging::directory_for(&project, waking);
        let parent = directory.parent().unwrap().to_path_buf();
        let locked = SettlementStaging::create(&project, WakingId::generate()).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = locked.discard();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
        let root = running_as_root();
        assert!(
            refused.is_err() || root,
            "a staging that cannot be removed is reported"
        );
    }

    fn running_as_root() -> bool {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata("/proc/self").is_ok_and(|metadata| metadata.uid() == 0)
    }
}
