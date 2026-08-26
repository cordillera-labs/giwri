//! The store's filesystem layout and its only four file operations.
//!
//! Everything durable the store keeps lives beneath the engine-private root as
//! ordinary files, addressed by store-relative paths that double as the
//! location of any rejection they produce. Confining the operating system to
//! this module keeps the record layer free of `io::Error` and keeps every
//! failure a located store error rather than a panic.
//!
//! Writes are never made in place. A record is written to a file in the
//! store's own `pending` directory and renamed onto its destination, so a
//! reader either sees the previous bytes or the new bytes and never a
//! half-written record. The pending directory is deliberately outside every
//! directory the store enumerates, so a temporary file can never be mistaken
//! for a record.
//!
//! Individual writes landing atomically is not on its own enough to make a
//! read-check-write sequence atomic, so every mutation the store performs is
//! serialized by one operating-system advisory lock on `lore/mutation.lock`,
//! taken through [`StoreFiles::lock_mutations`].

use crate::lore_error::{LoreError, LoreErrorKind};
use crate::record_json::Result;
use std::fs;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The engine-reserved project subtree. Workflows can never bind it.
pub const ENGINE_STATE_DIRECTORY: &str = ".giwri";

pub(crate) const LORE_DIRECTORY: &str = "lore";
pub(crate) const REVISIONS_DIRECTORY: &str = "lore/revisions";
pub(crate) const RITUALS_DIRECTORY: &str = "lore/rituals";
pub(crate) const SNAPSHOTS_DIRECTORY: &str = "lore/snapshots";
const PENDING_DIRECTORY: &str = "lore/pending";

/// The one file every mutating store operation locks. It sits directly in
/// `lore/`, outside every directory the store enumerates, so it can never be
/// mistaken for a record.
pub(crate) const MUTATION_LOCK: &str = "lore/mutation.lock";

/// Distinguishes the pending files of one process's concurrent writes.
static NEXT_PENDING: AtomicU64 = AtomicU64::new(0);

/// The store's files, addressed by store-relative path.
#[derive(Debug)]
pub(crate) struct StoreFiles {
    giwri_root: PathBuf,
}

impl StoreFiles {
    pub(crate) fn new(giwri_root: impl Into<PathBuf>) -> Self {
        Self {
            giwri_root: giwri_root.into(),
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.giwri_root.join(relative)
    }

    /// Whether a lore store has been created here yet.
    pub(crate) fn is_initialized(&self) -> bool {
        self.path(LORE_DIRECTORY).is_dir()
    }

    /// Creates every directory the layout defines.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnwritableStore`] when a directory cannot be
    /// created.
    pub(crate) fn create_directories(&self) -> Result<()> {
        for relative in [
            REVISIONS_DIRECTORY,
            RITUALS_DIRECTORY,
            SNAPSHOTS_DIRECTORY,
            PENDING_DIRECTORY,
        ] {
            fs::create_dir_all(self.path(relative))
                .map_err(|error| unwritable(relative, &error))?;
        }
        Ok(())
    }

    /// Takes the store-wide mutation lock, waiting for whatever process holds
    /// it, and returns the guard whose drop releases it.
    ///
    /// The lock is an operating-system advisory lock on an open file
    /// description, so it is released when the guard is dropped *and* when the
    /// process holding it dies: a crashed author never leaves a lock behind
    /// for a later one to time out on or clean up.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnwritableStore`] when the lock file cannot be
    /// opened or locked.
    pub(crate) fn lock_mutations(&self) -> Result<MutationLock> {
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(MUTATION_LOCK))
            .and_then(|file| file.lock().map(|()| file))
            .map(MutationLock)
            .map_err(|error| unwritable(MUTATION_LOCK, &error))
    }

    /// The bytes stored at `relative`, or `None` when nothing is stored there.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnreadableStore`] when the path exists but
    /// cannot be read.
    pub(crate) fn read(&self, relative: &str) -> Result<Option<Vec<u8>>> {
        match fs::read(self.path(relative)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(LoreError::new(
                relative.to_owned(),
                LoreErrorKind::UnreadableStore(error.to_string()),
            )),
        }
    }

    /// The bytes of an entry the store has just listed.
    ///
    /// Unlike [`Self::read`], absence is not an ordinary answer here: the
    /// directory named this entry, so a path that cannot be read is a store
    /// failure rather than a report that nothing is stored.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnreadableStore`] when the entry cannot be
    /// read.
    pub(crate) fn read_listed(&self, relative: &str) -> Result<Vec<u8>> {
        fs::read(self.path(relative)).map_err(|error| {
            LoreError::new(
                relative.to_owned(),
                LoreErrorKind::UnreadableStore(error.to_string()),
            )
        })
    }

    /// Places `bytes` at `relative` in one step, through the pending
    /// directory.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnwritableStore`] when the pending file cannot
    /// be written or cannot be renamed onto its destination.
    pub(crate) fn write(&self, relative: &str, bytes: &[u8]) -> Result<()> {
        let pending = self.path(PENDING_DIRECTORY).join(format!(
            "{}-{}.pending",
            std::process::id(),
            NEXT_PENDING.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&pending, bytes).map_err(|error| unwritable(relative, &error))?;
        fs::rename(&pending, self.path(relative)).map_err(|error| unwritable(relative, &error))
    }

    /// The names of the entries of one store directory, in sorted order.
    ///
    /// The order is the store's own: revision file names are `UUIDv7`
    /// renderings, so sorting them puts the earliest observation first, which
    /// is the origin an exact-content lookup should recover.
    ///
    /// # Errors
    ///
    /// Returns [`LoreErrorKind::UnreadableStore`] when the directory cannot be
    /// read.
    pub(crate) fn entry_names(&self, relative_directory: &str) -> Result<Vec<String>> {
        let entries = fs::read_dir(self.path(relative_directory)).map_err(|error| {
            LoreError::new(
                relative_directory.to_owned(),
                LoreErrorKind::UnreadableStore(error.to_string()),
            )
        })?;
        // Every entry the directory stream yields must succeed: a
        // filesystem-level failure that prevents reading an entry's name
        // means the enumeration cannot claim completeness, and an
        // incomplete enumeration must fail rather than silently drop the
        // entry.
        let mut names: Vec<String> = Vec::new();
        for entry in entries {
            let entry = require_entry(entry, relative_directory)?;
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    }
}

/// A held store-wide mutation lock. Dropping it releases the lock.
#[derive(Debug)]
pub(crate) struct MutationLock(File);

impl Drop for MutationLock {
    fn drop(&mut self) {
        // An advisory lock is released by closing the file description in any
        // case, so an explicit release that the operating system refuses has
        // nothing left to report and nothing left to do.
        let _ = self.0.unlock();
    }
}

/// Converts a fallible directory entry into a store result, translating
/// the operating-system error into a located [`LoreErrorKind::UnreadableStore`].
fn require_entry(
    entry: io::Result<fs::DirEntry>,
    relative_directory: &str,
) -> Result<fs::DirEntry> {
    entry.map_err(|error| {
        LoreError::new(
            relative_directory.to_owned(),
            LoreErrorKind::UnreadableStore(error.to_string()),
        )
    })
}

fn unwritable(relative: &str, error: &io::Error) -> LoreError {
    LoreError::new(
        relative.to_owned(),
        LoreErrorKind::UnwritableStore(error.to_string()),
    )
}

/// The store-relative path of one file within a store directory.
pub(crate) fn joined(directory: &str, name: &str) -> String {
    format!("{directory}/{name}")
}

/// The engine-private root of a project.
pub(crate) fn giwri_root_of(project_root: &Path) -> PathBuf {
    project_root.join(ENGINE_STATE_DIRECTORY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Compares a rejection's kind without depending on a payload the
    /// operating system chose, so the assertion still names the exact kind it
    /// expects.
    #[track_caller]
    fn assert_kind(error: &LoreError, expected: &LoreErrorKind) {
        assert_eq!(
            std::mem::discriminant(error.kind()),
            std::mem::discriminant(expected)
        );
    }

    fn store() -> (TempDir, StoreFiles) {
        let root = TempDir::new().expect("a temporary directory");
        let files = StoreFiles::new(giwri_root_of(root.path()));
        files.create_directories().expect("creates the layout");
        (root, files)
    }

    #[test]
    fn an_uninitialized_root_reports_itself_as_uninitialized() {
        let root = TempDir::new().expect("a temporary directory");
        let files = StoreFiles::new(giwri_root_of(root.path()));

        assert!(!files.is_initialized());
        files.create_directories().expect("creates the layout");
        assert!(files.is_initialized());
    }

    #[test]
    fn creating_the_layout_twice_is_harmless() {
        let (_root, files) = store();

        files.create_directories().expect("is idempotent");
    }

    #[test]
    fn written_bytes_read_back_and_absent_paths_read_as_nothing() {
        let (_root, files) = store();
        let relative = joined(REVISIONS_DIRECTORY, "one.json");

        assert_eq!(files.read(&relative).expect("reads"), None);
        files.write(&relative, b"first").expect("writes");
        assert_eq!(
            files.read(&relative).expect("reads"),
            Some(b"first".to_vec())
        );

        files.write(&relative, b"second").expect("replaces");
        assert_eq!(
            files.read(&relative).expect("reads"),
            Some(b"second".to_vec())
        );
    }

    #[test]
    fn a_path_that_cannot_be_read_is_a_located_store_error() {
        let (root, files) = store();
        let relative = joined(REVISIONS_DIRECTORY, "one.json");
        fs::create_dir(giwri_root_of(root.path()).join(&relative)).expect("a directory in the way");

        let error = files
            .read(&relative)
            .expect_err("a directory is not a record");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn a_pending_file_that_cannot_be_written_is_a_located_store_error() {
        let root = TempDir::new().expect("a temporary directory");
        let files = StoreFiles::new(giwri_root_of(root.path()));
        files.create_directories().expect("creates the layout");
        let pending = giwri_root_of(root.path()).join(PENDING_DIRECTORY);
        fs::remove_dir(&pending).expect("removes the pending directory");
        fs::write(&pending, b"not a directory").expect("puts a file in its place");

        let relative = joined(REVISIONS_DIRECTORY, "one.json");
        let error = files.write(&relative, b"bytes").expect_err("cannot stage");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
    }

    #[test]
    fn a_rename_that_cannot_land_is_a_located_store_error() {
        let (root, files) = store();
        let relative = joined(REVISIONS_DIRECTORY, "one.json");
        fs::create_dir(giwri_root_of(root.path()).join(&relative)).expect("a directory in the way");

        let error = files
            .write(&relative, b"bytes")
            .expect_err("cannot rename onto a directory");
        assert_eq!(error.location(), relative);
        assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
    }

    #[test]
    fn directories_that_cannot_be_created_are_located_store_errors() {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(giwri_root_of(root.path()), b"not a directory").expect("a file in the way");
        let files = StoreFiles::new(giwri_root_of(root.path()));

        let error = files
            .create_directories()
            .expect_err("cannot create beneath a file");
        assert_eq!(error.location(), REVISIONS_DIRECTORY);
        assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
    }

    #[test]
    fn entries_arrive_sorted_and_a_missing_directory_is_reported() {
        let (root, files) = store();
        for name in ["c.json", "a.json", "b.json"] {
            files
                .write(&joined(REVISIONS_DIRECTORY, name), b"{}")
                .expect("writes");
        }

        assert_eq!(
            files.entry_names(REVISIONS_DIRECTORY).expect("lists"),
            vec![
                "a.json".to_owned(),
                "b.json".to_owned(),
                "c.json".to_owned()
            ]
        );

        fs::remove_dir_all(giwri_root_of(root.path()).join(RITUALS_DIRECTORY))
            .expect("removes the directory");
        let error = files
            .entry_names(RITUALS_DIRECTORY)
            .expect_err("there is no directory to list");
        assert_eq!(error.location(), RITUALS_DIRECTORY);
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn the_mutation_lock_is_taken_on_a_file_the_layout_reserves_for_it() {
        let (root, files) = store();
        let lock = giwri_root_of(root.path()).join(MUTATION_LOCK);

        assert!(
            !lock.exists(),
            "the lock file appears when a mutation first needs it, not before"
        );
        {
            let held = files.lock_mutations().expect("takes the lock");
            assert!(lock.is_file());
            assert!(format!("{held:?}").contains("MutationLock"));
        }
        files
            .lock_mutations()
            .expect("dropping the guard releases the lock for the next mutation");

        files
            .write(&joined(REVISIONS_DIRECTORY, "one.json"), b"{}")
            .expect("writes a record beside it");
        assert_eq!(
            files.entry_names(REVISIONS_DIRECTORY).expect("lists"),
            vec!["one.json".to_owned()],
            "the lock sits outside every directory the store enumerates"
        );
    }

    #[test]
    fn a_lock_that_cannot_be_taken_is_a_located_store_error() {
        let (root, files) = store();
        fs::create_dir(giwri_root_of(root.path()).join(MUTATION_LOCK))
            .expect("a directory in the way");

        let error = files
            .lock_mutations()
            .expect_err("a directory cannot be opened as a lock file");
        assert_eq!(error.location(), MUTATION_LOCK);
        assert_kind(&error, &LoreErrorKind::UnwritableStore(String::new()));
    }

    #[test]
    fn a_failing_directory_entry_is_a_located_store_error() {
        let error = require_entry(
            Err(io::Error::other("simulated readdir failure")),
            REVISIONS_DIRECTORY,
        )
        .expect_err("the failing entry must propagate");
        assert_eq!(error.location(), REVISIONS_DIRECTORY);
        assert_kind(&error, &LoreErrorKind::UnreadableStore(String::new()));
    }

    #[test]
    fn the_engine_private_root_is_the_reserved_subtree() {
        let root = TempDir::new().expect("a temporary directory");

        assert_eq!(
            giwri_root_of(root.path()),
            root.path().join(ENGINE_STATE_DIRECTORY)
        );
        assert_eq!(
            joined("lore/revisions", "one.json"),
            "lore/revisions/one.json"
        );
    }
}
