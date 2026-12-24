//! Disposable acceleration state: immutable values expanded once into
//! ordinary files, then placed into execution views as real copies.
//!
//! The cache is deliberately not authoritative. It holds nothing that history
//! references, nothing a `ContentDigest` depends on, and nothing that cannot be
//! rebuilt from the logical CAS on demand; deleting the whole directory costs
//! only the work of expanding those values again. That is the whole reason it
//! is allowed to exist at all — `docs/storage-and-execution-view-semantics.md`
//! §4 permits a local expansion tier precisely because it carries no evidence.
//!
//! It lives beneath [`EnginePrivateRoot`] rather than beneath a second literal
//! spelling of the engine directory, so the reserved location keeps exactly one
//! definition.
//!
//! # Why files are copied into views rather than linked
//!
//! §4 forbids any symlink, hardlink, writable mount, or other mutable alias
//! from a process-visible path into engine-authoritative storage. A hardlink
//! from a view into a cache entry would be exactly such an alias — one inode,
//! reachable and (given a chmod) writable from inside the sandbox — so the
//! cache never links. It transfers bytes, and the only question left is which
//! mechanism the kernel uses to do it.
//!
//! # The clone fast path, honestly described
//!
//! §5 asks for "a native copy-on-write clone/reflink when available; otherwise
//! an ordinary copy", and insists that correctness must not depend on which one
//! happened. The workspace forbids `unsafe`, and `ioctl(FICLONE)` has no safe
//! binding in `std`, so GIWRI cannot issue the clone ioctl itself.
//! [`CopyMechanism::Cloning`] is therefore `std::fs::copy`, which on Linux
//! issues `copy_file_range(2)`: on a filesystem implementing that call as a
//! range remap (btrfs, XFS with reflinks enabled) the kernel shares extents
//! copy-on-write, and everywhere else the same call degrades to an in-kernel
//! byte copy. [`CopyMechanism::Copying`] is the portable streaming fallback,
//! which is also the knob a test uses to prove the two produce indistinguishable
//! views.
//!
//! Both mechanisms finish by setting the destination's mode explicitly, so the
//! placed file's observable state never depends on which one ran.

use crate::capture::ProjectAnchor;
use giwri_domain::{ContentDigest, EnginePrivateRoot};
use giwri_store::{ContentStore, PhysicalObjectStore, StoreError, physical_identity};
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The cache's directory beneath the engine-private root.
///
/// `materialized` rather than `cache`: `.giwri/cache/` holds the project's
/// reusable cache bindings, one directory per authored cache name, and an
/// author naming a cache `expanded` must not land in this one.
const CACHE_DIRECTORY: &str = "materialized";
/// Where expanded values live, named by their physical identity.
const EXPANDED_DIRECTORY: &str = "expanded";
/// Where a value is written before it is renamed into place.
const INCOMING_DIRECTORY: &str = "incoming";

/// The mode an expanded cache entry carries. Acceleration state is never
/// rewritten in place; a new value gets a new identity and therefore a new
/// entry.
const EXPANDED_MODE: u32 = 0o444;
/// The mode a freshly placed view file carries before the assembly's own
/// permission pass decides what authority the covering scope grants.
const PLACED_MODE: u32 = 0o644;

/// Distinguishes concurrent stagings within one process.
static NEXT_INCOMING: AtomicU64 = AtomicU64::new(0);

/// How bytes travel from an expanded cache entry into an execution view.
///
/// This is a physical mechanism and never a semantic one:
/// `docs/storage-and-execution-view-semantics.md` §14 forbids the choice from
/// entering the execution envelope, and §5 requires observable view contents to
/// be identical whichever one ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMechanism {
    /// `std::fs::copy`. On Linux this issues `copy_file_range(2)`, which a
    /// reflink-capable filesystem satisfies by remapping extents copy-on-write
    /// and every other filesystem satisfies by copying bytes in the kernel.
    Cloning,
    /// A portable streaming read/write copy. Always available, and the
    /// mechanism that remains when the fast path is unsupported, cross-device,
    /// or deliberately disabled.
    Copying,
}

/// What was wrong at one cache location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheErrorKind {
    /// The logical CAS could not produce the value the cache was asked to
    /// expand. This is the storage-retrieval failure §4 classifies as an
    /// infrastructure/staging failure, never as a declared input that happened
    /// to be missing.
    UnavailableContent(StoreError),
    /// The operating system refused a read of the cache.
    UnreadableCache(String),
    /// The operating system refused a write, rename, or directory creation.
    UnwritableCache(String),
}

impl fmt::Display for CacheErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnavailableContent(error) => {
                write!(f, "the immutable value could not be retrieved: {error}")
            }
            Self::UnreadableCache(message) => {
                write!(f, "could not read the materialization cache: {message}")
            }
            Self::UnwritableCache(message) => {
                write!(f, "could not write the materialization cache: {message}")
            }
        }
    }
}

/// A rejection of a materialization, located at the content identity or cache
/// path that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheError {
    location: String,
    kind: CacheErrorKind,
}

impl CacheError {
    /// A rejection caused by the logical CAS being unable to produce `digest`.
    #[must_use]
    pub fn unavailable(location: impl Into<String>, error: StoreError) -> Self {
        Self {
            location: location.into(),
            kind: CacheErrorKind::UnavailableContent(error),
        }
    }

    /// The content identity or cache path that failed.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    #[must_use]
    pub const fn kind(&self) -> &CacheErrorKind {
        &self.kind
    }
}

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind)
    }
}

impl std::error::Error for CacheError {}

/// The one translation from an operating-system failure to a located cache
/// rejection, so the wording of a cache failure is decided once rather than at
/// each place the cache touches a filesystem — the same discipline
/// `giwri-store` applies to its own physical adapters.
trait LocatedCache<T> {
    /// Locates a failed read at `location`.
    fn cache_read(self, location: &Path) -> Result<T, CacheError>;

    /// Locates a failed write, rename, or directory creation at `location`.
    fn cache_write(self, location: &Path) -> Result<T, CacheError>;
}

impl<T> LocatedCache<T> for io::Result<T> {
    fn cache_read(self, location: &Path) -> Result<T, CacheError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(CacheError {
                location: location.display().to_string(),
                kind: CacheErrorKind::UnreadableCache(error.to_string()),
            }),
        }
    }

    fn cache_write(self, location: &Path) -> Result<T, CacheError> {
        match self {
            Ok(value) => Ok(value),
            Err(error) => Err(CacheError {
                location: location.display().to_string(),
                kind: CacheErrorKind::UnwritableCache(error.to_string()),
            }),
        }
    }
}

/// Expanded immutable values, held beneath the engine-private root.
#[derive(Debug, Clone)]
pub struct MaterializationCache {
    project_root: PathBuf,
    engine_root: PathBuf,
    cache_root: PathBuf,
    mechanism: CopyMechanism,
}

impl MaterializationCache {
    /// A cache beneath `project_root`'s engine-private root, using the clone
    /// fast path.
    #[must_use]
    pub fn under(project_root: &Path) -> Self {
        Self::with_mechanism(project_root, CopyMechanism::Cloning)
    }

    /// A cache beneath the engine-private root of the project this invocation
    /// is *holding*, rather than of the pathname it was spelled with.
    ///
    /// The cache derives locations from a root and then creates, reads and
    /// removes beneath them, all after the caller has already established which
    /// project it is operating on. Deriving them from the operator's spelling
    /// would let a component renamed in the interval put an assembled view, or
    /// a removal, beneath a directory that had stopped being this project.
    /// Deriving them from the anchor's descriptor pathname cannot: there is no
    /// directory entry in it to rename. See [`ProjectAnchor::descriptor_path`].
    #[must_use]
    pub fn under_anchored(anchored: &ProjectAnchor) -> Self {
        Self::under(&anchored.descriptor_path())
    }

    /// A cache beneath `project_root`'s engine-private root that transfers
    /// bytes with `mechanism`.
    ///
    /// The explicit mechanism exists so the fallback path can be exercised on a
    /// filesystem that would otherwise always take the fast one. It changes
    /// nothing a Waking can observe.
    #[must_use]
    pub fn with_mechanism(project_root: &Path, mechanism: CopyMechanism) -> Self {
        let engine_root = project_root.join(EnginePrivateRoot::giwri_state().location().as_str());
        let cache_root = engine_root.join(CACHE_DIRECTORY);
        Self {
            project_root: project_root.to_path_buf(),
            engine_root,
            cache_root,
            mechanism,
        }
    }

    /// The project root this cache's engine-private root belongs to, spelled
    /// as the cache was given it — the anchor's descriptor path for a held
    /// project.
    #[must_use]
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// The engine-private root this cache sits beneath.
    ///
    /// Assembly reads it from here to prove no assembled view aliases into
    /// engine-authoritative storage.
    #[must_use]
    pub fn engine_root(&self) -> &Path {
        &self.engine_root
    }

    /// The cache's own directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.cache_root
    }

    #[must_use]
    pub const fn mechanism(&self) -> CopyMechanism {
        self.mechanism
    }

    /// Deletes every expanded value.
    ///
    /// Nothing historical is lost: every entry is reconstructable from the
    /// logical CAS, and an absent cache simply expands again on next use.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory exists and
    /// cannot be removed. Removing an absent cache succeeds.
    pub fn discard(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.cache_root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    /// The bytes `digest` names, expanding them into the cache first.
    ///
    /// # Errors
    ///
    /// Returns [`CacheErrorKind::UnavailableContent`] when the CAS cannot
    /// produce the value, or a cache read/write refusal.
    pub fn content<P: PhysicalObjectStore>(
        &self,
        store: &ContentStore<P>,
        digest: &ContentDigest,
    ) -> Result<Vec<u8>, CacheError> {
        let entry = self.expanded(store, digest)?;
        fs::read(&entry).cache_read(&entry)
    }

    /// Places the file `digest` names at `destination` as a real copy.
    ///
    /// The destination is an ordinary private file with no relationship to the
    /// cache entry beyond having equal bytes: no link, no shared inode, no
    /// alias of any kind back into engine-authoritative storage.
    ///
    /// # Errors
    ///
    /// Returns [`CacheErrorKind::UnavailableContent`] when the CAS cannot
    /// produce the value, or a cache read/write refusal — including one
    /// reported by the transfer itself.
    pub fn place_file<P: PhysicalObjectStore>(
        &self,
        store: &ContentStore<P>,
        digest: &ContentDigest,
        destination: &Path,
    ) -> Result<(), CacheError> {
        let entry = self.expanded(store, digest)?;
        self.transfer(&entry, destination)
            .cache_write(destination)?;
        fs::set_permissions(destination, fs::Permissions::from_mode(PLACED_MODE))
            .cache_write(destination)
    }

    /// The cache path holding `digest`'s expanded bytes, expanding them if the
    /// entry is not already there.
    fn expanded<P: PhysicalObjectStore>(
        &self,
        store: &ContentStore<P>,
        digest: &ContentDigest,
    ) -> Result<PathBuf, CacheError> {
        let directory = self
            .cache_root
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(digest).as_str());
        let entry = directory.join("value");
        if entry.is_file() {
            return Ok(entry);
        }

        // `load` verifies the bytes against the identity that named them, so
        // nothing unverified ever reaches the cache — and therefore nothing
        // unverified ever reaches a view.
        let bytes = store
            .load(digest)
            .map_err(|error| CacheError::unavailable(digest.to_string(), error))?;

        let staging_directory = self.cache_root.join(INCOMING_DIRECTORY);
        fs::create_dir_all(&staging_directory).cache_write(&staging_directory)?;
        fs::create_dir_all(&directory).cache_write(&directory)?;

        let staging = staging_directory.join(format!(
            "{}-{}",
            std::process::id(),
            NEXT_INCOMING.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&staging, &bytes).cache_write(&staging)?;
        fs::set_permissions(&staging, fs::Permissions::from_mode(EXPANDED_MODE))
            .cache_write(&staging)?;
        fs::rename(&staging, &entry).cache_write(&entry)?;
        Ok(entry)
    }

    /// Moves bytes from an expanded entry to a view path by the configured
    /// mechanism. Neither branch may leave the destination sharing an inode
    /// with the cache.
    fn transfer(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self.mechanism {
            CopyMechanism::Cloning => fs::copy(from, to).map(|_| ()),
            CopyMechanism::Copying => {
                let mut reader = fs::File::open(from)?;
                let mut writer = fs::File::create(to)?;
                io::copy(&mut reader, &mut writer).map(|_| ())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DigestDomain;
    use giwri_store::AssumedDurable;
    use giwri_store::MemoryObjectStore;
    use std::os::unix::fs::MetadataExt as _;

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    #[test]
    fn the_cache_lives_beneath_the_one_reserved_engine_location() {
        let project = tempfile::tempdir().unwrap();
        let cache = MaterializationCache::under(project.path());

        assert_eq!(cache.engine_root(), project.path().join(".giwri"));
        assert_eq!(
            cache.root(),
            project.path().join(".giwri").join("materialized"),
            "binding caches own `.giwri/cache/`, so acceleration state lives beside them"
        );
        assert_eq!(cache.mechanism(), CopyMechanism::Cloning);
        assert!(
            cache.root().starts_with(cache.engine_root()),
            "acceleration state stays inside the reserved root"
        );
    }

    #[test]
    fn a_placed_file_is_an_ordinary_private_copy_and_never_a_link() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"payload\n")
            .unwrap();

        let destination = view.path().join("payload.txt");
        cache
            .place_file(&store, &preserved.digest(), &destination)
            .unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"payload\n");
        let placed = fs::symlink_metadata(&destination).unwrap();
        assert!(placed.file_type().is_file(), "never a symlink");
        assert_eq!(placed.nlink(), 1, "never a hardlink into the cache");
        assert_eq!(placed.permissions().mode() & 0o777, PLACED_MODE);

        // The expanded entry exists, is read-only, and is a different inode.
        let entry = cache
            .root()
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(&preserved.digest()).as_str())
            .join("value");
        let expanded = fs::metadata(&entry).unwrap();
        assert_eq!(expanded.permissions().mode() & 0o777, EXPANDED_MODE);
        assert_ne!(expanded.ino(), placed.ino());
    }

    #[test]
    fn both_transfer_mechanisms_place_identical_bytes_and_modes() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let store = store();
        let preserved = store
            .preserve(DigestDomain::FileContent, b"mechanism independence\n")
            .unwrap();

        let mut placed = Vec::new();
        for mechanism in [CopyMechanism::Cloning, CopyMechanism::Copying] {
            let cache = MaterializationCache::with_mechanism(project.path(), mechanism);
            let destination = view.path().join(format!("{mechanism:?}"));
            cache
                .place_file(&store, &preserved.digest(), &destination)
                .unwrap();
            let metadata = fs::symlink_metadata(&destination).unwrap();
            placed.push((
                fs::read(&destination).unwrap(),
                metadata.permissions().mode() & 0o777,
                metadata.nlink(),
            ));
        }

        assert_eq!(placed[0], placed[1]);
        assert_eq!(placed[0].0, b"mechanism independence\n");
        assert_eq!(placed[0].2, 1);
    }

    #[test]
    fn an_expanded_value_is_reused_and_survives_a_second_placement() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"shared")
            .unwrap();

        cache
            .place_file(&store, &preserved.digest(), &view.path().join("first"))
            .unwrap();
        let entry = cache
            .root()
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(&preserved.digest()).as_str())
            .join("value");
        let first_inode = fs::metadata(&entry).unwrap().ino();

        cache
            .place_file(&store, &preserved.digest(), &view.path().join("second"))
            .unwrap();
        assert_eq!(
            fs::metadata(&entry).unwrap().ino(),
            first_inode,
            "the second placement reuses the expanded entry rather than rewriting it"
        );
        assert_eq!(fs::read(view.path().join("second")).unwrap(), b"shared");
    }

    /// The cache is acceleration state. Deleting it must lose nothing: the same
    /// value expands again from the logical CAS and places identically.
    #[test]
    fn discarding_the_cache_loses_nothing_and_is_idempotent() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"reconstructable")
            .unwrap();

        cache
            .place_file(&store, &preserved.digest(), &view.path().join("before"))
            .unwrap();
        assert!(cache.root().is_dir());

        cache.discard().unwrap();
        assert!(!cache.root().exists());
        cache
            .discard()
            .expect("discarding an absent cache succeeds");

        cache
            .place_file(&store, &preserved.digest(), &view.path().join("after"))
            .unwrap();
        assert_eq!(
            fs::read(view.path().join("after")).unwrap(),
            fs::read(view.path().join("before")).unwrap(),
        );
    }

    #[test]
    fn content_reads_through_the_cache() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"link target")
            .unwrap();

        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"link target"
        );
        // Second read comes from the expanded entry.
        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"link target"
        );
    }

    #[test]
    fn an_unretrievable_value_is_an_unavailable_content_rejection() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let never = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");

        let error = cache
            .place_file(&store, &never, &project.path().join("nowhere"))
            .expect_err("nothing was preserved under this identity");
        assert_eq!(error.location(), never.to_string());
        assert!(matches!(
            error.kind(),
            CacheErrorKind::UnavailableContent(_)
        ));
        assert!(
            error
                .to_string()
                .contains("the immutable value could not be retrieved")
        );

        let read_error = cache
            .content(&store, &never)
            .expect_err("the same identity is equally unavailable through content");
        assert_eq!(read_error, error);
    }

    #[test]
    fn a_refused_expansion_is_an_unwritable_cache_rejection() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"blocked")
            .unwrap();

        // A plain file where the cache's own directory must go: every creation
        // beneath it is refused by the operating system.
        fs::create_dir_all(cache.engine_root()).unwrap();
        fs::write(cache.root(), b"not a directory").unwrap();

        let error = cache
            .place_file(&store, &preserved.digest(), &project.path().join("nowhere"))
            .expect_err("the cache directory cannot be created");
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert!(
            error
                .to_string()
                .contains("could not write the materialization cache")
        );
    }

    #[test]
    fn a_refused_transfer_is_located_at_the_destination() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let preserved = store
            .preserve(DigestDomain::FileContent, b"undeliverable")
            .unwrap();
        let absent = project.path().join("no-such-directory").join("file");

        for mechanism in [CopyMechanism::Cloning, CopyMechanism::Copying] {
            let cache = MaterializationCache::with_mechanism(project.path(), mechanism);
            let error = cache
                .place_file(&store, &preserved.digest(), &absent)
                .expect_err("the destination's parent does not exist");
            assert_eq!(error.location(), absent.display().to_string());
            assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        }
    }

    #[test]
    fn a_refused_cache_read_is_located_at_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"unreadable")
            .unwrap();

        // Expand once, then make the entry itself unreadable: it is still a
        // file, so the expansion is skipped and the read is what fails.
        cache.content(&store, &preserved.digest()).unwrap();
        let entry = cache
            .root()
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(&preserved.digest()).as_str())
            .join("value");
        fs::set_permissions(&entry, fs::Permissions::from_mode(0o000)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the expanded entry cannot be read");
        assert_eq!(error.location(), entry.display().to_string());
        assert!(matches!(error.kind(), CacheErrorKind::UnreadableCache(_)));
        assert!(
            error
                .to_string()
                .contains("could not read the materialization cache")
        );

        fs::set_permissions(&entry, fs::Permissions::from_mode(EXPANDED_MODE)).unwrap();
    }

    #[test]
    fn a_refused_rename_is_located_at_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"unrenamable")
            .unwrap();

        // A non-empty directory already occupies the entry's name, so the
        // rename that installs the expanded value is refused.
        let directory = cache
            .root()
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(&preserved.digest()).as_str());
        let entry = directory.join("value");
        fs::create_dir_all(&entry).unwrap();
        fs::write(entry.join("occupant"), b"in the way").unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the entry name is occupied by a non-empty directory");
        assert_eq!(error.location(), entry.display().to_string());
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
    }

    #[test]
    fn a_refused_staging_write_is_located_at_the_staging_path() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"unstageable")
            .unwrap();

        // The staging directory exists but refuses new entries.
        let staging_directory = cache.root().join(INCOMING_DIRECTORY);
        fs::create_dir_all(&staging_directory).unwrap();
        fs::set_permissions(&staging_directory, fs::Permissions::from_mode(0o555)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the staging directory refuses writes");
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert!(
            error
                .location()
                .starts_with(&staging_directory.display().to_string())
        );

        fs::set_permissions(&staging_directory, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_refused_expanded_directory_creation_is_located_at_that_directory() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"undirectorable")
            .unwrap();

        let expanded_root = cache.root().join(EXPANDED_DIRECTORY);
        fs::create_dir_all(&expanded_root).unwrap();
        fs::set_permissions(&expanded_root, fs::Permissions::from_mode(0o555)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the expanded directory cannot be created");
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert!(
            error
                .location()
                .starts_with(&expanded_root.display().to_string())
        );

        fs::set_permissions(&expanded_root, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn cache_error_kinds_render_stable_messages() {
        assert_eq!(
            CacheErrorKind::UnreadableCache("gone".to_owned()).to_string(),
            "could not read the materialization cache: gone"
        );
        assert_eq!(
            CacheErrorKind::UnwritableCache("full".to_owned()).to_string(),
            "could not write the materialization cache: full"
        );
        let error = CacheError::unavailable(
            "file-content:b3:00",
            StoreError::new("somewhere", giwri_store::StoreErrorKind::MissingContent),
        );
        assert_eq!(
            error.to_string(),
            "file-content:b3:00: the immutable value could not be retrieved: somewhere: no preserved value is stored under this content identity"
        );
        assert!(format!("{error:?}").contains("UnavailableContent"));
        assert_eq!(error.clone(), error);
        assert_eq!(
            format!("{:?}", CopyMechanism::Copying),
            "Copying",
            "the mechanism renders a stable name for diagnostics and test fixtures"
        );
    }
}
