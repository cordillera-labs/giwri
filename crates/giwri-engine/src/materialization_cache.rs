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
//! # What a hit must be
//!
//! An entry is used only if it is a regular file, reached through held
//! directory descriptors that never follow a symbolic link at any component
//! beneath the engine-private root, and its bytes verify against the digest
//! that names it, checked with [`ContentDigest::verifies`]. The object checked
//! is the object read or copied: the file that was verified is the one handed
//! on, and nothing is checked through one name and reopened through another.
//!
//! Anything else at an entry is a miss. That covers an absent entry, wrong or
//! truncated bytes, a symbolic link, a directory, and a symbolic link standing
//! in for the entry's own directory. A miss loads the value from the logical
//! CAS, which verifies it, and installs it by renaming the bad node to a name
//! only the repairing caller holds, removing it there, and renaming a new file
//! into the freed name. Nothing is written through a link, and nothing outside
//! the cache is read, written or deleted. If the CAS
//! cannot produce the value, the caller receives
//! [`CacheErrorKind::UnavailableContent`] and no bytes. An operating-system
//! refusal, such as an unreadable directory, is an error rather than a miss.
//!
//! Concurrent callers need no lock. A miss is repaired by whichever caller
//! reaches it, and a caller that finds a value another caller installed first
//! verifies that value rather than trusting the install.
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
//! [`CopyMechanism::Cloning`] is therefore `std::io::copy` from the verified
//! descriptor to the destination. On Linux `std` issues a copy between two
//! files as `copy_file_range(2)`: on a filesystem implementing that call as a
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
use giwri_threshold::anchored_walk::{AnchoredDirectory, Directory, NodeState};
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, Read as _, Seek as _};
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
/// The file inside an entry's directory that holds the expanded bytes.
const VALUE: &str = "value";

/// The mode an expanded cache entry carries. Acceleration state is never
/// rewritten in place: a bad entry is removed by its own name and a new file is
/// renamed into the freed name, and a new value gets a new identity and
/// therefore a new entry.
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
    /// `std::io::copy` from the verified descriptor. On Linux this issues
    /// `copy_file_range(2)`, which a reflink-capable filesystem satisfies by
    /// remapping extents copy-on-write and every other filesystem satisfies by
    /// copying bytes in the kernel.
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

/// An entry whose bytes verified against the digest that named it.
///
/// The file is the object that was read, positioned wherever the read left it,
/// so a copy from it rewinds first. The bytes are kept because a read of the
/// bytes is the one the verification was made on.
struct Verified {
    file: File,
    bytes: Vec<u8>,
}

/// What one look at an entry found.
enum Lookup {
    Verified(Verified),
    /// Nothing stands at the entry's name.
    Absent,
    /// Something stands there that is not the value: it has to be replaced.
    Bad,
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
        Ok(self.expanded(store, digest)?.bytes)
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
        let mut verified = self.expanded(store, digest)?;
        self.transfer(&mut verified.file, destination)
            .cache_write(destination)?;
        fs::set_permissions(destination, fs::Permissions::from_mode(PLACED_MODE))
            .cache_write(destination)
    }

    /// The verified bytes of `digest`'s entry, expanding them into the cache
    /// first when the entry is absent or is not a good value.
    ///
    /// The loop has no bound because each pass either returns a verified entry
    /// or repairs one, and only a writer that keeps replacing the entry with bad
    /// bytes between the repair and the next look can keep it from returning.
    /// That writer is a same-user party inside the engine's private state, which
    /// the storage model already places outside what the cache defends.
    fn expanded<P: PhysicalObjectStore>(
        &self,
        store: &ContentStore<P>,
        digest: &ContentDigest,
    ) -> Result<Verified, CacheError> {
        loop {
            match self.lookup(digest)? {
                Lookup::Verified(verified) => return Ok(verified),
                Lookup::Absent => self.install(store, digest, false)?,
                Lookup::Bad => self.install(store, digest, true)?,
            }
        }
    }

    /// Reads `digest`'s entry through held descriptors and admits it only if
    /// its bytes verify.
    ///
    /// An entry that is not a regular file or whose bytes do not verify is bad,
    /// which is a miss like an absent one. An operating-system refusal is an
    /// error.
    fn lookup(&self, digest: &ContentDigest) -> Result<Lookup, CacheError> {
        let entry = self.entry_path(digest);
        let Some(anchored) = anchored_entry(&self.project_root, digest).cache_read(&entry)? else {
            return Ok(Lookup::Absent);
        };
        let value = entry.join(VALUE);
        let directory = anchored.proven().cache_read(&entry)?;
        let name = OsStr::new(VALUE);
        let Some(mut file) = directory.open_regular(name).cache_read(&value)? else {
            return Ok(match directory.observe(name).cache_read(&value)? {
                NodeState::Absent => Lookup::Absent,
                _ => Lookup::Bad,
            });
        };
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).cache_read(&value)?;
        if !digest.verifies(&bytes) {
            return Ok(Lookup::Bad);
        }
        Ok(Lookup::Verified(Verified { file, bytes }))
    }

    /// Expands `digest` from the CAS and installs it as the entry, first moving
    /// aside the bad node the lookup found there, if it found one.
    ///
    /// Where the entry was absent, a value another caller has installed since is
    /// left alone: two callers filling one cold entry keep the first's work.
    ///
    /// `load` verifies the bytes against the identity that named them, so
    /// nothing unverified ever reaches the cache — and therefore nothing
    /// unverified ever reaches a view. Nothing here is written through a link:
    /// every step names its object relative to a held directory.
    fn install<P: PhysicalObjectStore>(
        &self,
        store: &ContentStore<P>,
        digest: &ContentDigest,
        replace: bool,
    ) -> Result<(), CacheError> {
        let bytes = store
            .load(digest)
            .map_err(|error| CacheError::unavailable(digest.to_string(), error))?;

        let entry = self.entry_path(digest);
        let value = entry.join(VALUE);
        // The entry's name is one component, but its physical identity spans
        // `<domain>/<shard>/<remainder>`. The directory holding that name is
        // created beneath the project root, which refuses a link at every
        // component, so the only name ever unlinked is the last one, relative to
        // a held directory.
        let relative = relative_entry(digest);
        let holder = relative.parent().unwrap_or(Path::new(""));
        let leaf = relative.file_name().unwrap_or(OsStr::new(""));
        let holding =
            AnchoredDirectory::create_beneath(&self.project_root, holder).cache_write(&value)?;
        let anchored = match AnchoredDirectory::create_beneath(&self.project_root, &relative) {
            Ok(anchored) => anchored,
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => {
                // A link or a file stands at the entry's name. Only a non-directory
                // is unlinked: a directory there now belongs to another caller.
                unlink_non_directory(&holding, leaf).cache_write(&value)?;
                AnchoredDirectory::create_beneath(&self.project_root, &relative)
                    .cache_write(&value)?
            }
            Err(error) => return Err(error).cache_write(&value),
        };
        let directory = anchored.proven().cache_write(&value)?;
        let serial = NEXT_INCOMING.fetch_add(1, Ordering::Relaxed);
        if replace {
            let retired = format!("retired-{}-{serial}", std::process::id());
            clear_entry(&anchored, OsStr::new(VALUE), OsStr::new(&retired)).cache_write(&value)?;
        }

        let stage = format!("incoming-{}-{serial}", std::process::id());
        // The name is unique within this process, so a file already holding it
        // was left by an earlier process that had the same id, and is stale.
        unless_absent(directory.remove(OsStr::new(&stage), false)).cache_write(&value)?;
        directory
            .create_file(OsStr::new(&stage), &bytes, EXPANDED_MODE)
            .map_err(|created| io::Error::other(created.to_string()))
            .cache_write(&value)?;
        publish_staged(directory, OsStr::new(&stage)).cache_write(&value)
    }

    /// Moves bytes from a verified entry to a view path by the configured
    /// mechanism. Neither branch may leave the destination sharing an inode
    /// with the cache.
    fn transfer(&self, from: &mut File, to: &Path) -> io::Result<()> {
        from.rewind()?;
        let mut writer = File::create(to)?;
        match self.mechanism {
            CopyMechanism::Cloning => io::copy(from, &mut writer).map(|_| ()),
            CopyMechanism::Copying => io::copy(&mut BufReader::new(from), &mut writer).map(|_| ()),
        }
    }

    /// The entry's own directory, beneath the cache's own directory, as the
    /// cache spells it for a location in an error message.
    fn entry_path(&self, digest: &ContentDigest) -> PathBuf {
        self.cache_root
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(digest).as_str())
    }
}

/// The cache's directory, relative to the project root it sits beneath.
fn relative_cache() -> PathBuf {
    Path::new(EnginePrivateRoot::giwri_state().location().as_str()).join(CACHE_DIRECTORY)
}

/// The directory holding every entry, relative to the project root.
fn relative_expanded() -> PathBuf {
    relative_cache().join(EXPANDED_DIRECTORY)
}

/// The entry's own directory, relative to the project root.
fn relative_entry(digest: &ContentDigest) -> PathBuf {
    relative_expanded().join(physical_identity(digest).as_str())
}

/// The entry's own directory reached from `project_root` one held component at
/// a time, every component no-follow.
///
/// `None` when a component above the entry is absent or is not a directory:
/// the entry is then not there, and a miss. A link standing in for one of the
/// directories above the entry is therefore a miss here, and the install that
/// follows refuses it as an unwritable cache: only the entry's own directory is
/// ever replaced. An operating-system refusal of any descent is an error.
fn anchored_entry(
    project_root: &Path,
    digest: &ContentDigest,
) -> io::Result<Option<AnchoredDirectory>> {
    let mut anchored = AnchoredDirectory::open(project_root)?;
    for name in &relative_entry(digest) {
        match anchored.descend(name) {
            Ok(child) => anchored = child,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Some(anchored))
}

/// Unlinks what stands at `name` inside `holder` when it is not a directory.
///
/// `holder` is the directory that holds the entry, and `name` is the entry's
/// own single component, so the unlink is one component deep and never follows
/// a link above it. A link or a file at the entry's name is a bad entry and is
/// removed by its own name, which never follows a link. A directory found there
/// is not removed, even if it appeared after the caller saw the link: it was
/// made by another caller repairing the same entry, and the caller uses it.
fn unlink_non_directory(holder: &AnchoredDirectory, name: &OsStr) -> io::Result<()> {
    match holder.proven()?.remove(name, false) {
        Err(error) if error.kind() == io::ErrorKind::IsADirectory => Ok(()),
        other => unless_absent(other),
    }
}

/// Removes whatever stands at `name` inside `held`, so a new node can take the
/// name.
///
/// The node is first renamed to `retired`, a name only this caller reaches, and
/// the kind is read and the removal made there. Two callers repairing the same
/// entry therefore never remove the same object: whichever one renames a node
/// away owns its removal, and the other finds the name already free. Absence
/// is already what is wanted.
fn clear_entry(held: &AnchoredDirectory, name: &OsStr, retired: &OsStr) -> io::Result<()> {
    // The retired name is unique to this process, so a node already holding it
    // was left by a process that had the same id, and is stale.
    unless_absent(held.remove_tree(retired))?;
    let directory = held.proven()?;
    match directory.rename_within(name, retired) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    match directory.observe(retired)? {
        NodeState::Directory => held.remove_tree(retired),
        _ => directory.remove(retired, false),
    }
}

/// Installs the staged file at the entry's value name, never over a node that
/// already stands there.
///
/// When another caller installed first, the staged file is discarded. The
/// caller then looks at whatever is installed and verifies it, so a value
/// installed by someone else is never trusted on the strength of this rename.
fn publish_staged(directory: &Directory, stage: &OsStr) -> io::Result<()> {
    match directory.rename_within(stage, OsStr::new(VALUE)) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            unless_absent(directory.remove(stage, false))
        }
        other => other,
    }
}

/// Treats an entry that has already vanished as removed.
///
/// Another caller repairing the same entry may remove the node first, and the
/// cache has then reached the state it was trying to reach.
fn unless_absent(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_domain::DigestDomain;
    use giwri_store::AssumedDurable;
    use giwri_store::MemoryObjectStore;
    use std::os::unix::fs::MetadataExt as _;
    use std::os::unix::fs::symlink;
    use std::sync::Barrier;

    fn store() -> ContentStore<AssumedDurable<MemoryObjectStore>> {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    /// The directory of the entry for `digest`, as the cache lays it out.
    fn entry_directory(cache: &MaterializationCache, digest: &ContentDigest) -> PathBuf {
        cache
            .root()
            .join(EXPANDED_DIRECTORY)
            .join(physical_identity(digest).as_str())
    }

    /// The value file of the entry for `digest`.
    fn entry_value(cache: &MaterializationCache, digest: &ContentDigest) -> PathBuf {
        entry_directory(cache, digest).join(VALUE)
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
        let entry = entry_value(&cache, &preserved.digest());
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
        let entry = entry_value(&cache, &preserved.digest());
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

        // Expand once, then make the entry itself unreadable: the lookup cannot
        // open it, and that refusal is an error rather than a miss.
        cache.content(&store, &preserved.digest()).unwrap();
        let entry = entry_value(&cache, &preserved.digest());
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
    fn an_unreadable_directory_above_the_entry_is_an_error_not_a_miss() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"undescendable")
            .unwrap();

        cache.content(&store, &preserved.digest()).unwrap();
        let expanded_root = cache.root().join(EXPANDED_DIRECTORY);
        fs::set_permissions(&expanded_root, fs::Permissions::from_mode(0o000)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the directory holding the entry cannot be opened");
        assert!(matches!(error.kind(), CacheErrorKind::UnreadableCache(_)));
        assert!(
            error
                .location()
                .starts_with(&expanded_root.display().to_string())
        );

        fs::set_permissions(&expanded_root, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_refused_removal_of_a_bad_entry_is_located_at_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"unremovable")
            .unwrap();

        // A symbolic link stands at the entry's name inside a directory that
        // refuses changes. The link is a miss, and it cannot be removed, so the
        // rejection is located at the entry.
        let directory = entry_directory(&cache, &preserved.digest());
        fs::create_dir_all(&directory).unwrap();
        let entry = entry_value(&cache, &preserved.digest());
        symlink(project.path().join("elsewhere"), &entry).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the bad entry cannot be removed");
        assert_eq!(error.location(), entry.display().to_string());
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));

        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_refused_entry_directory_is_located_at_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"no room for a directory")
            .unwrap();

        // The shard exists and refuses new entries, and the entry's own
        // directory is not there yet.
        let directory = entry_directory(&cache, &preserved.digest());
        let shard = directory.parent().unwrap();
        fs::create_dir_all(shard).unwrap();
        fs::set_permissions(shard, fs::Permissions::from_mode(0o555)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the shard refuses the entry's directory");
        fs::set_permissions(shard, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert_eq!(
            error.location(),
            entry_value(&cache, &preserved.digest())
                .display()
                .to_string()
        );
    }

    /// The entry was absent when this caller looked, and another caller has
    /// filled it since: that value stays, and nothing is left staged.
    #[test]
    fn filling_an_absent_entry_keeps_a_value_installed_meanwhile() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let digest = store
            .preserve(DigestDomain::FileContent, b"filled twice")
            .unwrap()
            .digest();
        cache.content(&store, &digest).unwrap();
        let first = fs::metadata(entry_value(&cache, &digest)).unwrap().ino();

        cache.install(&store, &digest, false).unwrap();

        assert_eq!(
            fs::metadata(entry_value(&cache, &digest)).unwrap().ino(),
            first,
            "the first caller's value is the entry"
        );
        assert_eq!(
            fs::read_dir(entry_directory(&cache, &digest))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn a_refused_staging_write_is_located_at_the_entry() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"unstageable")
            .unwrap();

        // The entry's own directory exists and refuses new entries.
        let directory = entry_directory(&cache, &preserved.digest());
        fs::create_dir_all(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o555)).unwrap();

        let error = cache
            .content(&store, &preserved.digest())
            .expect_err("the entry's directory refuses writes");
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert!(
            error
                .location()
                .starts_with(&directory.display().to_string())
        );

        fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).unwrap();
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
    fn a_symbolic_link_at_the_entry_is_a_miss_replaced_without_touching_its_target() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"the value")
            .unwrap();
        cache.content(&store, &preserved.digest()).unwrap();

        let target = outside.path().join("target");
        fs::write(&target, b"outside").unwrap();
        let entry = entry_value(&cache, &preserved.digest());
        fs::remove_file(&entry).unwrap();
        symlink(&target, &entry).unwrap();

        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"the value"
        );
        assert_eq!(
            fs::read(&target).unwrap(),
            b"outside",
            "the target is untouched"
        );
        let replaced = fs::symlink_metadata(&entry).unwrap();
        assert!(replaced.file_type().is_file(), "the link is gone");
        assert_eq!(fs::read(&entry).unwrap(), b"the value");
    }

    #[test]
    fn a_symbolic_link_in_place_of_the_entry_directory_is_replaced_without_writing_through_it() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"the directory value")
            .unwrap();
        cache.content(&store, &preserved.digest()).unwrap();

        let outside_directory = outside.path().join("directory");
        fs::create_dir(&outside_directory).unwrap();
        fs::write(outside_directory.join("keep"), b"keep").unwrap();
        let directory = entry_directory(&cache, &preserved.digest());
        fs::remove_dir_all(&directory).unwrap();
        symlink(&outside_directory, &directory).unwrap();

        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"the directory value"
        );
        assert_eq!(
            fs::read(outside_directory.join("keep")).unwrap(),
            b"keep",
            "nothing was written or removed through the link"
        );
        assert_eq!(fs::read_dir(&outside_directory).unwrap().count(), 1);
        assert!(
            fs::symlink_metadata(&directory)
                .unwrap()
                .file_type()
                .is_dir(),
            "the link was replaced by the entry's own directory"
        );
    }

    /// The physical identity spans `<domain>/<shard>/<remainder>`, so a link can
    /// stand above the entry's own name, at the domain or at the shard. A link
    /// there is refused as an unwritable cache, and the file the link leads to,
    /// which has the same remainder name, is neither removed nor replaced.
    fn a_link_above_the_entry_is_refused_and_never_followed(link_index: usize) {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let digest = store
            .preserve(DigestDomain::FileContent, b"above the entry")
            .unwrap()
            .digest();
        let identity = physical_identity(&digest);
        let components: Vec<&str> = identity.as_str().split('/').collect();
        let leaf = components[components.len() - 1];

        // Where the link leads: the path the entry would have if the link were
        // a real directory, with the entry's own name as the file there.
        let target = outside.path().join("target");
        let mut victim_directory = target.clone();
        for name in &components[link_index + 1..components.len() - 1] {
            victim_directory.push(name);
        }
        fs::create_dir_all(&victim_directory).unwrap();
        let victim = victim_directory.join(leaf);
        fs::write(&victim, b"outside").unwrap();

        let link_parent = components[..link_index]
            .iter()
            .fold(cache.root().join(EXPANDED_DIRECTORY), |path, name| {
                path.join(name)
            });
        fs::create_dir_all(&link_parent).unwrap();
        symlink(&target, link_parent.join(components[link_index])).unwrap();

        let error = cache
            .content(&store, &digest)
            .expect_err("a link above the entry is refused");
        assert!(matches!(error.kind(), CacheErrorKind::UnwritableCache(_)));
        assert_eq!(
            fs::read(&victim).unwrap(),
            b"outside",
            "nothing beyond the link was removed or replaced"
        );
    }

    #[test]
    fn a_link_at_the_entry_domain_is_refused_and_never_followed() {
        a_link_above_the_entry_is_refused_and_never_followed(0);
    }

    #[test]
    fn a_link_at_the_entry_shard_is_refused_and_never_followed() {
        a_link_above_the_entry_is_refused_and_never_followed(1);
    }

    #[test]
    fn a_directory_at_the_entry_is_a_miss_and_is_replaced() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"replaced directory")
            .unwrap();
        cache.content(&store, &preserved.digest()).unwrap();

        let entry = entry_value(&cache, &preserved.digest());
        fs::remove_file(&entry).unwrap();
        fs::create_dir(&entry).unwrap();
        fs::write(entry.join("occupant"), b"in the way").unwrap();

        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"replaced directory"
        );
        assert!(fs::symlink_metadata(&entry).unwrap().file_type().is_file());
    }

    #[test]
    fn wrong_or_truncated_bytes_are_a_miss_and_are_repaired_for_both_mechanisms() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let store = store();
        let correct: &[u8] = b"correct bytes";
        let preserved = store.preserve(DigestDomain::FileContent, correct).unwrap();
        let digest = preserved.digest();
        let damaged: [&[u8]; 3] = [b"correct bytez", b"correct", b""];

        for mechanism in [CopyMechanism::Cloning, CopyMechanism::Copying] {
            let cache = MaterializationCache::with_mechanism(project.path(), mechanism);
            cache.content(&store, &digest).unwrap();
            let entry = entry_value(&cache, &digest);

            for (round, bad) in damaged.iter().enumerate() {
                fs::remove_file(&entry).unwrap();
                fs::write(&entry, bad).unwrap();

                let destination = view.path().join(format!("{mechanism:?}-{round}"));
                cache.place_file(&store, &digest, &destination).unwrap();
                assert_eq!(fs::read(&destination).unwrap(), correct);
                assert_eq!(fs::read(&entry).unwrap(), correct, "the entry was repaired");
                assert_eq!(
                    fs::metadata(&entry).unwrap().permissions().mode() & 0o777,
                    EXPANDED_MODE,
                );
                let placed = fs::symlink_metadata(&destination).unwrap();
                assert_eq!(placed.nlink(), 1);
                assert_ne!(placed.ino(), fs::metadata(&entry).unwrap().ino());
            }
        }
    }

    #[test]
    fn a_reader_of_a_good_entry_is_not_disturbed_by_its_repair() {
        let project = tempfile::tempdir().unwrap();
        let store = store();
        let cache = MaterializationCache::under(project.path());
        let preserved = store
            .preserve(DigestDomain::FileContent, b"held by a reader")
            .unwrap();
        cache.content(&store, &preserved.digest()).unwrap();

        let entry = entry_value(&cache, &preserved.digest());
        let reader = fs::File::open(&entry).unwrap();
        fs::remove_file(&entry).unwrap();
        fs::write(&entry, b"damaged").unwrap();

        assert_eq!(
            cache.content(&store, &preserved.digest()).unwrap(),
            b"held by a reader"
        );
        let mut held = Vec::new();
        io::Read::read_to_end(&mut &reader, &mut held).unwrap();
        assert_eq!(
            held, b"held by a reader",
            "the open descriptor still reads its object"
        );
    }

    #[test]
    fn many_threads_repairing_one_bad_entry_all_succeed_with_the_right_bytes() {
        const THREADS: usize = 16;
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let expected: &[u8] = b"repaired by every thread at once";
        let cache = MaterializationCache::under(project.path());
        let seeded = store();
        let digest = seeded
            .preserve(DigestDomain::FileContent, expected)
            .unwrap()
            .digest();
        cache.content(&seeded, &digest).unwrap();
        let entry = entry_value(&cache, &digest);
        fs::remove_file(&entry).unwrap();
        fs::write(&entry, b"damaged before the race").unwrap();

        let barrier = Barrier::new(THREADS);
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let (cache, barrier, view) = (&cache, &barrier, view.path());
                scope.spawn(move || {
                    // Each thread has its own store, because the content store
                    // is not shared across threads; the value is the same
                    // identity in each, so every thread loads the same bytes.
                    let own = store();
                    let digest = own
                        .preserve(DigestDomain::FileContent, expected)
                        .unwrap()
                        .digest();
                    barrier.wait();
                    assert_eq!(cache.content(&own, &digest).unwrap(), expected);
                    let destination = view.join(format!("thread-{thread}"));
                    cache.place_file(&own, &digest, &destination).unwrap();
                    assert_eq!(fs::read(&destination).unwrap(), expected);
                });
            }
        });

        assert_eq!(
            fs::read(&entry).unwrap(),
            expected,
            "the entry is the right value"
        );
        assert_eq!(cache.content(&seeded, &digest).unwrap(), expected);
    }

    /// Sixteen threads find one directory standing at a value's name and repair
    /// it together. Each must get the right bytes, and the directory must end up
    /// replaced by the value rather than left behind or removed under another
    /// thread's feet.
    #[test]
    fn many_threads_repairing_a_directory_at_the_entry_all_succeed() {
        const THREADS: usize = 16;
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let expected: &[u8] = b"replaces a directory at the entry";
        let cache = MaterializationCache::under(project.path());
        let seeded = store();
        let digest = seeded
            .preserve(DigestDomain::FileContent, expected)
            .unwrap()
            .digest();
        cache.content(&seeded, &digest).unwrap();
        let entry = entry_value(&cache, &digest);
        fs::remove_file(&entry).unwrap();
        fs::create_dir(&entry).unwrap();
        fs::write(entry.join("occupant"), b"in the way").unwrap();

        let barrier = Barrier::new(THREADS);
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                let (cache, barrier, view) = (&cache, &barrier, view.path());
                scope.spawn(move || {
                    let own = store();
                    let digest = own
                        .preserve(DigestDomain::FileContent, expected)
                        .unwrap()
                        .digest();
                    barrier.wait();
                    assert_eq!(cache.content(&own, &digest).unwrap(), expected);
                    let destination = view.join(format!("thread-{thread}"));
                    cache.place_file(&own, &digest, &destination).unwrap();
                    assert_eq!(fs::read(&destination).unwrap(), expected);
                });
            }
        });

        assert!(
            fs::symlink_metadata(&entry).unwrap().file_type().is_file(),
            "the directory was replaced by the value"
        );
        assert_eq!(fs::read(&entry).unwrap(), expected);
        assert_eq!(cache.content(&seeded, &digest).unwrap(), expected);
    }

    #[test]
    fn a_held_project_root_is_reached_through_its_descriptor_path_and_repaired() {
        let project = tempfile::tempdir().unwrap();
        let view = tempfile::tempdir().unwrap();
        let anchored = ProjectAnchor::open(project.path()).unwrap();
        let store = store();
        let cache = MaterializationCache::under_anchored(&anchored);
        let preserved = store
            .preserve(DigestDomain::FileContent, b"through the anchor")
            .unwrap();
        let digest = preserved.digest();

        assert_eq!(
            cache.content(&store, &digest).unwrap(),
            b"through the anchor"
        );
        let entry = entry_value(&cache, &digest);
        fs::remove_file(&entry).unwrap();
        fs::write(&entry, b"damaged").unwrap();
        cache
            .place_file(&store, &digest, &view.path().join("placed"))
            .unwrap();
        assert_eq!(
            fs::read(view.path().join("placed")).unwrap(),
            b"through the anchor"
        );
        assert_eq!(fs::read(&entry).unwrap(), b"through the anchor");
    }

    #[test]
    fn publishing_over_a_value_another_caller_installed_discards_the_staged_file() {
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join(VALUE), b"installed first").unwrap();
        fs::write(workspace.path().join("staged"), b"ours").unwrap();
        let directory = Directory::open(workspace.path()).unwrap();

        publish_staged(&directory, OsStr::new("staged")).unwrap();

        assert_eq!(
            fs::read(workspace.path().join(VALUE)).unwrap(),
            b"installed first"
        );
        assert!(!workspace.path().join("staged").exists());
    }

    #[test]
    fn only_absence_is_tolerated_when_removing_a_bad_entry() {
        assert!(unless_absent(Err(io::ErrorKind::NotFound.into())).is_ok());
        assert!(unless_absent(Err(io::ErrorKind::PermissionDenied.into())).is_err());
        assert!(unless_absent(Ok(())).is_ok());
    }

    #[test]
    fn unlinking_a_bad_link_leaves_a_directory_that_another_caller_made() {
        let workspace = tempfile::tempdir().unwrap();
        let expanded = AnchoredDirectory::open(workspace.path()).unwrap();
        symlink(
            workspace.path().join("elsewhere"),
            workspace.path().join("entry"),
        )
        .unwrap();
        unlink_non_directory(&expanded, OsStr::new("entry")).unwrap();
        assert!(
            !workspace.path().join("entry").exists(),
            "the bad link is gone"
        );

        fs::create_dir(workspace.path().join("entry")).unwrap();
        unlink_non_directory(&expanded, OsStr::new("entry")).unwrap();
        assert!(
            workspace.path().join("entry").is_dir(),
            "a directory made meanwhile is used, not removed"
        );
        unlink_non_directory(&expanded, OsStr::new("absent")).unwrap();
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
