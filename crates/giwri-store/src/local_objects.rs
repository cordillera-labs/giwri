//! A physical object adapter over an ordinary filesystem.
//!
//! Objects live beneath the engine-private root, in a shallow tree the storage
//! identity names:
//!
//! ```text
//! .giwri/store/objects/<identity as a path>
//! .giwri/store/incoming/<pid>-<counter>
//! ```
//!
//! The engine-private location comes from [`EnginePrivateRoot`] rather than a
//! second literal spelling of it, because the reserved subtree is a semantic
//! decision that belongs to one place.
//!
//! An object is never written where it will live. The bytes go to a file in
//! `incoming`, are forced to durable media there, and only then acquire their
//! name. Installing the name is [`fs::hard_link`], not a rename: a rename
//! replaces whatever it lands on, and this adapter claims never to replace an
//! installed object. Linking is the filesystem's own create-if-absent — it
//! either creates the name or fails because the name is taken, indivisibly and
//! without a window in which two racing writers can both believe they won.
//! After the link lands, the containing directory — and every ancestor this
//! insertion may have newly created, up to the objects root — is forced to
//! durable media, and only then does the insertion acknowledge. Everything
//! above the objects root is synchronized once when the store is opened,
//! including the project root's own entry for the engine-private root.
//!
//! A writer that finds the name already taken stages nothing: its bytes are
//! compared with the installed ones, and a second copy would be written, forced
//! to durable media and thrown away. It still crosses the barrier. It has
//! nothing of its own to install, but it also has no evidence that the writer
//! which did install the name ever finished: that writer may have been
//! interrupted between its link and its barrier, leaving a directory entry
//! nobody has made durable. Acknowledging convergence on the strength of
//! somebody else's unfinished insertion would promise durability that no writer
//! established. Independent writers converging on one identity is GIWRI's
//! ordinary decentralized case, so the barrier belongs on both paths. Only the
//! directory entry is ever in doubt — every writer forces its staged bytes to
//! durable media before installing any name, so the object's content is already
//! durable whichever writer put it there.
//!
//! The boundaries one insertion crosses are therefore:
//!
//! ```text
//! installing writer   before-write, mid-write, before-install,
//!                     after-install, before-barrier, after-barrier
//!
//! converging writer   before-barrier, after-barrier
//! ```
//!
//! A writer can also lose the name to another one while its own bytes are
//! staged. It crosses the installing writer's boundaries except after-install,
//! because it did not perform the logical install, and converges like any other.
//!
//! A writer that is interrupted may leave a file in `incoming` that no identity
//! names. That is valid residue, not damage: nothing points at it, nothing
//! reads it, and administrative reclamation may delete it whenever it likes.
//! What may never exist is a half-written object under a real identity, and the
//! sequence above makes that state unreachable.
//!
//! Identities reach the filesystem only through [`safe_segment`]. A storage
//! identity is otherwise free-form text, and free-form text that becomes a path
//! is how a store gets talked into writing outside itself.

use crate::durability::{
    DurabilityObservation, FailPoint, synchronize_directory, synchronize_file,
};
use crate::object_store::{
    ObjectStat, ObjectStoreCapabilities, ObjectStoreProperty, PhysicalObjectStore, PutOutcome,
};
use crate::store_error::{LocatedIo, StoreError, StoreErrorKind, StoreResult};
use giwri_domain::{EnginePrivateRoot, StorageObjectId};
use std::fs::{self, DirEntry, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Where installed objects live, relative to the engine-private root.
const OBJECTS_DIRECTORY: &str = "store/objects";

/// Where bytes wait while they are being made durable. It sits outside every
/// directory the adapter enumerates, so a staged file can never be mistaken for
/// an object.
const INCOMING_DIRECTORY: &str = "store/incoming";

/// Distinguishes the staged files of one process's concurrent insertions.
static NEXT_INCOMING: AtomicU64 = AtomicU64::new(0);

/// What a filesystem adapter can honestly promise.
///
/// Durability is claimed because the insertion sequence forces both the bytes
/// and the directory entry to durable media before it acknowledges. Integrity
/// verification is not claimed: the filesystem hands back whatever it holds,
/// and checking that against the content identity is the logical store's job.
const LOCAL_CAPABILITIES: ObjectStoreCapabilities = ObjectStoreCapabilities::claiming(&[
    ObjectStoreProperty::AtomicCreateIfAbsent,
    ObjectStoreProperty::NoOverwrite,
    ObjectStoreProperty::ReadAfterWrite,
    ObjectStoreProperty::DurableAfterAck,
    ObjectStoreProperty::ConcurrentWriterSafe,
    ObjectStoreProperty::SupportsRemove,
]);

/// Immutable objects stored as files beneath a project's engine-private root.
#[derive(Debug)]
pub struct LocalObjectStore {
    root: PathBuf,
    observation: DurabilityObservation,
}

impl LocalObjectStore {
    /// Opens the object layout beneath `project_root`, creating it when it is
    /// not there yet.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::UnwritableObjectStore`] when the layout cannot
    /// be created.
    pub fn create(project_root: &Path) -> StoreResult<Self> {
        Self::observed_by(project_root, DurabilityObservation::unobserved())
    }

    /// Opens an existing object layout without creating or synchronizing it.
    ///
    /// Returns `Ok(None)` when no object root exists, so a caller can report an
    /// empty inventory without making engine state appear. A present but
    /// malformed object root is an error, not an empty store.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::UnreadableObjectStore`] when the path cannot
    /// be inspected, or [`StoreErrorKind::UnexpectedStoreEntry`] when the
    /// object root is not a directory.
    pub fn open_existing(project_root: &Path) -> StoreResult<Option<Self>> {
        let root = project_root.join(EnginePrivateRoot::giwri_state().location().as_str());
        if !existing_directory(&root, OBJECTS_DIRECTORY, false)? {
            return Ok(None);
        }
        let store = root.join("store");
        if !existing_directory(&store, "store", true)? {
            return Ok(None);
        }
        let objects = root.join(OBJECTS_DIRECTORY);
        if !existing_directory(&objects, OBJECTS_DIRECTORY, true)? {
            return Ok(None);
        }
        Ok(Some(Self {
            root,
            observation: DurabilityObservation::unobserved(),
        }))
    }

    /// Opens the object layout beneath `project_root` with `observation`
    /// watching every durability boundary of every insertion.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::UnwritableObjectStore`] when the layout cannot
    /// be created.
    pub fn observed_by(
        project_root: &Path,
        observation: DurabilityObservation,
    ) -> StoreResult<Self> {
        let root = project_root.join(EnginePrivateRoot::giwri_state().location().as_str());
        let store = Self { root, observation };
        for relative in [OBJECTS_DIRECTORY, INCOMING_DIRECTORY] {
            fs::create_dir_all(store.path(relative)).writing(relative)?;
        }
        // The layout chain this open may have created is forced to durable
        // media once, here, so per-insertion barriers only ever need to cover
        // what the insertion itself creates. The project root is synchronized
        // too, because the engine-private root's own entry lives there.
        for relative in [OBJECTS_DIRECTORY, INCOMING_DIRECTORY, "store", ""] {
            synchronize_directory(&store.path(relative), layout_location(relative))?;
        }
        synchronize_directory(project_root, "..")?;
        Ok(store)
    }

    /// Every identity the store holds, in identity order.
    ///
    /// This is the complete enumeration reclamation and exhaustive verification
    /// need. Completeness is the invariant: an entry the directory stream
    /// refuses to yield, a name the layout does not define, or anything that is
    /// neither a directory to descend nor an object to name, all stop the walk.
    /// A walk that quietly skipped what it could not read would report a
    /// namespace it never actually saw.
    ///
    /// # Errors
    ///
    /// Returns [`StoreErrorKind::UnreadableObjectStore`] when a directory or
    /// entry cannot be read, or [`StoreErrorKind::UnexpectedStoreEntry`] when
    /// the layout holds something it does not define.
    pub fn stored_identities(&self) -> StoreResult<Vec<StorageObjectId>> {
        let mut found = Vec::new();
        collect_identities(
            &self.path(OBJECTS_DIRECTORY),
            OBJECTS_DIRECTORY,
            "",
            &mut found,
        )?;
        found.sort();
        Ok(found)
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    /// Where `id`'s object lives, and the directory that holds it, both
    /// relative to the engine-private root.
    fn placement(id: &StorageObjectId) -> StoreResult<(String, String)> {
        let value = id.as_str();
        if !value.split('/').all(safe_segment) {
            return Err(StoreError::new(value, StoreErrorKind::UnsafeObjectIdentity));
        }
        let directory = match value.rsplit_once('/') {
            Some((parent, _)) => format!("{OBJECTS_DIRECTORY}/{parent}"),
            None => OBJECTS_DIRECTORY.to_owned(),
        };
        Ok((format!("{OBJECTS_DIRECTORY}/{value}"), directory))
    }

    /// Forces the name at `location`, inside `directory`, to durable media.
    ///
    /// A converging writer crosses the barrier too. The writer that installed
    /// this name may have been interrupted between its link and its barrier, so
    /// the directory entry it created is not known to be durable, and
    /// acknowledging on the strength of somebody else's unfinished insertion
    /// would promise durability nobody established. Only the directory entry is
    /// at issue: every writer forces its staged bytes to durable media before
    /// installing any name, so the object's content is already durable
    /// whichever writer put it there.
    fn cross_barrier(&self, directory: &str, location: &str) -> StoreResult<()> {
        self.observation
            .pass(FailPoint::BeforeDurabilityBarrier, location)?;
        // The barrier covers every directory an insertion may have newly
        // created, not only the one holding the object. One `create_dir_all`
        // may have created the shard and its domain together, and a synced
        // child entry inside an unsynced new directory does not survive power
        // loss any better than an unsynced entry would.
        for ancestor in barrier_chain(directory) {
            synchronize_directory(&self.path(ancestor), ancestor)?;
        }
        self.observation
            .pass(FailPoint::AfterDurabilityBarrier, location)
    }

    /// The store-relative path of a fresh staging file.
    fn incoming_location() -> String {
        format!(
            "{INCOMING_DIRECTORY}/{}-{}",
            std::process::id(),
            NEXT_INCOMING.fetch_add(1, Ordering::Relaxed)
        )
    }
}

/// Walks one directory of the object layout, descending into directories and
/// naming the objects it finds.
///
/// Anything else stops the walk: a name no storage identity can hold, an entry
/// that is neither an object nor a directory, or an entry the directory stream
/// refuses to yield. An enumeration that skipped those would be reporting a
/// namespace it never saw.
fn collect_identities(
    directory: &Path,
    location: &str,
    prefix: &str,
    into: &mut Vec<StorageObjectId>,
) -> StoreResult<()> {
    for entry in fs::read_dir(directory).reading(location)? {
        let entry = require_entry(entry, location)?;
        let raw = entry.file_name();
        let Some(name) = raw.to_str() else {
            return Err(unexpected(location, &raw.to_string_lossy()));
        };
        let within = format!("{location}/{name}");
        let named = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let kind = entry.file_type().reading(&within)?;
        if kind.is_dir() {
            collect_identities(&entry.path(), &within, &named, into)?;
        } else if kind.is_file() {
            match StorageObjectId::new(named) {
                Ok(identity) => into.push(identity),
                Err(_) => return Err(unexpected(&within, name)),
            }
        } else {
            return Err(unexpected(&within, name));
        }
    }
    Ok(())
}

impl PhysicalObjectStore for LocalObjectStore {
    fn put_if_absent(&self, id: &StorageObjectId, bytes: &[u8]) -> StoreResult<PutOutcome> {
        let (location, directory) = Self::placement(id)?;
        let destination = self.path(&location);
        // An installed object needs no staging: its writer forced the bytes to
        // durable media before it gave them this name. Anything but a readable
        // object takes the path below, which reports what is wrong with it.
        if let Ok(installed) = fs::read(&destination) {
            let outcome = converge(&installed, bytes, &location)?;
            self.cross_barrier(&directory, &location)?;
            return Ok(outcome);
        }
        self.observation
            .pass(FailPoint::BeforePhysicalWrite, &location)?;

        let staging = Self::incoming_location();
        let staged = self.path(&staging);
        let file = stage(&staged, bytes).writing(&staging)?;
        self.observation
            .pass(FailPoint::MidPhysicalWrite, &location)?;
        synchronize_file(&file, &staging)?;
        drop(file);
        self.observation
            .pass(FailPoint::BeforeLogicalInstall, &location)?;

        fs::create_dir_all(self.path(&directory)).writing(&directory)?;
        let converged = match fs::hard_link(&staged, &destination) {
            Ok(()) => None,
            // Another writer installed the name while these bytes were staged.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Some(
                fs::read(&destination)
                    .reading(&location)
                    .and_then(|installed| converge(&installed, bytes, &location)),
            ),
            Err(error) => Some(io::Result::<PutOutcome>::Err(error).writing(&location)),
        };
        fs::remove_file(&staged).writing(&staging)?;

        let outcome = if let Some(converged) = converged {
            converged?
        } else {
            self.observation
                .pass(FailPoint::AfterLogicalInstall, &location)?;
            PutOutcome::Stored
        };
        self.cross_barrier(&directory, &location)?;
        Ok(outcome)
    }

    fn get(&self, id: &StorageObjectId) -> StoreResult<Option<Vec<u8>>> {
        let (location, _) = Self::placement(id)?;
        match fs::read(self.path(&location)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => io::Result::<Option<Vec<u8>>>::Err(error).reading(&location),
        }
    }

    fn contains(&self, id: &StorageObjectId) -> StoreResult<bool> {
        Ok(self.stat(id)?.is_some())
    }

    fn stat(&self, id: &StorageObjectId) -> StoreResult<Option<ObjectStat>> {
        let (location, _) = Self::placement(id)?;
        match fs::metadata(self.path(&location)) {
            Ok(metadata) => Ok(Some(ObjectStat::of_size(metadata.len()))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => io::Result::<Option<ObjectStat>>::Err(error).reading(&location),
        }
    }

    fn remove(&self, id: &StorageObjectId) -> StoreResult<bool> {
        let (location, _) = Self::placement(id)?;
        match fs::remove_file(self.path(&location)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => io::Result::<bool>::Err(error).writing(&location),
        }
    }

    fn capabilities(&self) -> ObjectStoreCapabilities {
        LOCAL_CAPABILITIES
    }
}

/// Whether one segment of a storage identity may become one path component.
///
/// The accepted alphabet is deliberately narrower than any filesystem's:
/// lowercase letters, digits, and three joiners. Uppercase is refused so that
/// two identities can never collide on a case-insensitive filesystem, and the
/// two traversal names are refused outright.
fn safe_segment(segment: &str) -> bool {
    segment != "."
        && segment != ".."
        && !segment.is_empty()
        && segment.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
        })
}

/// Writes `bytes` into a fresh staging file and hands back the open handle so
/// the caller can force them to durable media.
fn stage(path: &Path, bytes: &[u8]) -> io::Result<File> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    Ok(file)
}

/// The directories whose entries one insertion may have newly created, deepest
/// first: the object's shard, then each ancestor up to and including the
/// objects root. The chain stops there because everything above it was created
/// and synchronized when the store was opened.
fn barrier_chain(directory: &str) -> Vec<&str> {
    let mut chain = vec![directory];
    let mut current = directory;
    while current != OBJECTS_DIRECTORY {
        let Some((parent, _)) = current.rsplit_once('/') else {
            break;
        };
        chain.push(parent);
        current = parent;
    }
    chain
}

/// Names a layout directory in a barrier failure, where the engine-private
/// root itself has no relative name of its own.
const fn layout_location(relative: &str) -> &str {
    if relative.is_empty() { "." } else { relative }
}

/// Decides what an already-taken identity means: convergence when the installed
/// object is byte-identical, and an integrity failure otherwise.
fn converge(installed: &[u8], bytes: &[u8], location: &str) -> StoreResult<PutOutcome> {
    if installed == bytes {
        Ok(PutOutcome::AlreadyPresent)
    } else {
        Err(StoreError::new(
            location,
            StoreErrorKind::ObjectIdentityConflict,
        ))
    }
}

/// Turns one fallible directory entry into a store result.
///
/// A filesystem-level failure that prevents reading an entry means the
/// enumeration cannot claim completeness, so it must fail rather than silently
/// drop the entry.
fn require_entry(entry: io::Result<DirEntry>, location: &str) -> StoreResult<DirEntry> {
    entry.reading(location)
}

fn unexpected(location: &str, name: &str) -> StoreError {
    StoreError::new(
        location,
        StoreErrorKind::UnexpectedStoreEntry(name.to_owned()),
    )
}

/// Tests one existing store ancestor without following symlinks or creating it.
fn existing_directory(path: &Path, location: &str, unexpected_entry: bool) -> StoreResult<bool> {
    inspect_directory_metadata(fs::symlink_metadata(path), location, unexpected_entry)
}

/// Interprets a path lookup, split out so non-missing filesystem failures can
/// be tested without relying on machine permissions.
fn inspect_directory_metadata(
    metadata: io::Result<fs::Metadata>,
    location: &str,
    unexpected_entry: bool,
) -> StoreResult<bool> {
    match metadata {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(true),
        Ok(_) if unexpected_entry => Err(unexpected(location, location)),
        Ok(_) => Err(StoreError::new(
            location,
            StoreErrorKind::UnreadableObjectStore(
                "engine-private root is not a real directory".to_owned(),
            ),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(StoreError::new(
            location,
            StoreErrorKind::UnreadableObjectStore(error.to_string()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conformance::run_object_store_conformance;
    use crate::content::physical_identity;
    use crate::durability::{Continue, DurabilityObserver, RecordingDurability};
    use crate::store_error::assert_kind;
    use giwri_domain::{ContentDigest, DigestDomain};
    use std::sync::Arc;
    use tempfile::TempDir;

    fn identity(name: &str) -> StorageObjectId {
        StorageObjectId::new(name).expect("a canonical identity")
    }

    fn store() -> (TempDir, LocalObjectStore) {
        let root = TempDir::new().expect("a temporary directory");
        let store = LocalObjectStore::create(root.path()).expect("creates the object layout");
        (root, store)
    }

    fn engine_path(root: &TempDir, relative: &str) -> PathBuf {
        root.path().join(".giwri").join(relative)
    }

    #[test]
    fn opening_an_absent_local_store_does_not_create_engine_state() {
        let root = TempDir::new().expect("a temporary directory");

        assert!(
            LocalObjectStore::open_existing(root.path())
                .expect("an absent store is an ordinary answer")
                .is_none()
        );
        assert!(!root.path().join(".giwri").exists());
    }

    #[test]
    fn opening_a_project_without_a_local_store_directory_reports_absent() {
        let root = TempDir::new().expect("a temporary directory");
        fs::create_dir(root.path().join(".giwri")).expect("creates only the engine root");

        assert!(
            LocalObjectStore::open_existing(root.path())
                .expect("a project without a CAS is ordinary")
                .is_none()
        );
        assert!(!root.path().join(".giwri/store").exists());
    }

    #[test]
    fn opening_a_store_without_an_objects_directory_reports_absent() {
        let root = TempDir::new().expect("a temporary directory");
        fs::create_dir_all(root.path().join(".giwri/store"))
            .expect("creates the store root without an object namespace");

        assert!(
            LocalObjectStore::open_existing(root.path())
                .expect("a store with no object namespace is empty")
                .is_none()
        );
        assert!(!root.path().join(".giwri/store/objects").exists());
    }

    #[test]
    fn opening_a_malformed_store_ancestor_refuses_instead_of_reporting_empty() {
        let root = TempDir::new().expect("a temporary directory");
        fs::create_dir(root.path().join(".giwri")).expect("creates the engine root");
        fs::write(root.path().join(".giwri/store"), b"not a directory")
            .expect("occupies the store location");

        let error = LocalObjectStore::open_existing(root.path())
            .expect_err("a non-directory store ancestor is malformed");

        assert_kind(
            &error,
            &StoreErrorKind::UnexpectedStoreEntry("store".to_owned()),
        );
    }

    #[test]
    fn opening_an_existing_local_store_does_not_change_its_objects() {
        let (root, store) = store();
        let id = identity("file/aa/payload");
        store.put_if_absent(&id, b"payload").expect("stores");
        drop(store);

        let reopened = LocalObjectStore::open_existing(root.path())
            .expect("opens without creating or syncing")
            .expect("the object layout exists");

        assert_eq!(reopened.stored_identities().expect("enumerates"), vec![id]);
        assert_eq!(
            fs::read(engine_path(&root, "store/objects/file/aa/payload")).expect("reads"),
            b"payload"
        );
    }

    #[test]
    fn opening_a_malformed_local_store_refuses_instead_of_reporting_empty() {
        let root = TempDir::new().expect("a temporary directory");
        fs::create_dir_all(engine_path(&root, "store")).expect("creates the parent layout");
        fs::write(engine_path(&root, "store/objects"), b"not a directory")
            .expect("occupies the objects location");

        let error = LocalObjectStore::open_existing(root.path())
            .expect_err("a non-directory object root is malformed");

        assert_kind(
            &error,
            &StoreErrorKind::UnexpectedStoreEntry("store/objects".to_owned()),
        );
    }

    #[test]
    fn an_unsearchable_engine_path_is_an_open_error_not_an_empty_store() {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(root.path().join(".giwri"), b"not a directory")
            .expect("occupies the engine-private path");

        let error = LocalObjectStore::open_existing(root.path())
            .expect_err("the engine-private path does not lead to a store");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(_)
        ));
    }

    #[test]
    fn opening_a_store_reports_non_missing_filesystem_errors() {
        let error = inspect_directory_metadata(
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "fixture refused",
            )),
            "store",
            true,
        )
        .expect_err("an unreadable directory is not absent");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(message) if message == "fixture refused"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn opening_a_local_store_never_follows_a_symlinked_engine_ancestor() {
        let project = TempDir::new().expect("a temporary project");
        let external = TempDir::new().expect("a different temporary directory");
        let objects = LocalObjectStore::create(external.path()).expect("creates an external CAS");
        objects
            .put_if_absent(&identity("file/aa/payload"), b"secret")
            .expect("stores the external payload");
        drop(objects);
        std::os::unix::fs::symlink(
            external.path().join(".giwri"),
            project.path().join(".giwri"),
        )
        .expect("links the engine root to another project");

        let error = LocalObjectStore::open_existing(project.path())
            .expect_err("the local inventory must remain inside its project root");

        assert!(matches!(
            error.kind(),
            StoreErrorKind::UnreadableObjectStore(_)
        ));
    }

    #[test]
    fn the_filesystem_adapter_conforms_to_everything_it_claims() {
        let root = TempDir::new().expect("a temporary directory");
        let report = run_object_store_conformance(&|| {
            LocalObjectStore::create(root.path()).expect("reopens the object layout")
        });

        assert!(
            report.is_clean(),
            "the filesystem adapter must honour its claims: {report}"
        );
        assert_eq!(
            report.skipped().count(),
            0,
            "the filesystem adapter claims every property the suite exercises"
        );
    }

    #[test]
    fn objects_land_beneath_the_engine_private_root_in_the_layout_the_identity_names() {
        let (root, store) = store();
        let digest = ContentDigest::compute(DigestDomain::FileContent, b"a payload");
        let id = physical_identity(&digest);

        assert_eq!(
            store.put_if_absent(&id, b"a payload"),
            Ok(PutOutcome::Stored)
        );

        let expected = engine_path(&root, "store/objects").join(id.as_str());
        assert!(
            expected.is_file(),
            "the object must be at the path its identity names"
        );
        assert_eq!(fs::read(&expected).expect("reads"), b"a payload");
        assert!(
            fs::read_dir(engine_path(&root, "store/incoming"))
                .expect("lists")
                .next()
                .is_none(),
            "a completed insertion leaves nothing staged"
        );
    }

    /// The barrier must reach every directory one insertion can create. The
    /// deepest placement creates the shard and the domain in one
    /// `create_dir_all`, so both sit in the chain along with the objects root
    /// whose entry names the domain; the chain never climbs past the objects
    /// root, because everything above it is synchronized when the store opens.
    #[test]
    fn the_barrier_chain_covers_exactly_what_an_insertion_can_create() {
        assert_eq!(
            barrier_chain("store/objects/file-content/ab"),
            vec![
                "store/objects/file-content/ab",
                "store/objects/file-content",
                "store/objects",
            ]
        );
        assert_eq!(barrier_chain("store/objects"), vec!["store/objects"]);
        assert_eq!(barrier_chain("no-slash"), vec!["no-slash"]);
        assert_eq!(layout_location("store"), "store");
        assert_eq!(layout_location(""), ".");
    }

    #[test]
    fn an_identity_with_one_segment_lands_directly_in_the_object_root() {
        let (root, store) = store();
        let id = identity("solitary");

        assert_eq!(store.put_if_absent(&id, b"alone"), Ok(PutOutcome::Stored));
        assert!(engine_path(&root, "store/objects/solitary").is_file());
        assert_eq!(store.stored_identities().expect("enumerates"), vec![id]);
    }

    #[test]
    fn identities_that_could_escape_the_store_never_reach_the_filesystem() {
        let (root, store) = store();
        let outside = root.path().join("escaped");

        for unsafe_name in [
            "..",
            "tree/../../escaped",
            ".",
            "tree/./aa",
            "Tree/aa/bb",
            "tree/aa bb",
            "tree/aa\u{00e9}",
        ] {
            let id = identity(unsafe_name);
            let rejected = store
                .put_if_absent(&id, b"payload")
                .expect_err("an unsafe identity is refused");
            assert_eq!(rejected.location(), unsafe_name);
            assert_eq!(rejected.kind(), &StoreErrorKind::UnsafeObjectIdentity);

            for outcome in [
                store.get(&id).err(),
                store.contains(&id).err(),
                store.stat(&id).err(),
                store.remove(&id).err(),
            ] {
                assert_eq!(
                    outcome.as_ref().map(StoreError::kind),
                    Some(&StoreErrorKind::UnsafeObjectIdentity),
                    "every operation refuses '{unsafe_name}'"
                );
            }
        }

        assert!(!outside.exists(), "nothing was written outside the store");
        assert_eq!(store.stored_identities().expect("enumerates"), Vec::new());
    }

    #[test]
    fn identical_bytes_converge_and_different_bytes_are_refused() {
        let (_root, store) = store();
        let id = identity("tree/aa/01");

        assert_eq!(store.put_if_absent(&id, b"first"), Ok(PutOutcome::Stored));
        assert_eq!(
            store.put_if_absent(&id, b"first"),
            Ok(PutOutcome::AlreadyPresent)
        );

        let conflict = store
            .put_if_absent(&id, b"second")
            .expect_err("an installed object is never replaced");
        assert_eq!(conflict.location(), "store/objects/tree/aa/01");
        assert_eq!(conflict.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(
            store.get(&id).expect("reads"),
            Some(b"first".to_vec()),
            "the refused write left the installed object untouched"
        );
    }

    #[test]
    fn an_absent_object_is_absent_rather_than_a_failure() {
        let (_root, store) = store();
        let id = identity("tree/aa/01");

        assert_eq!(store.get(&id), Ok(None));
        assert_eq!(store.contains(&id), Ok(false));
        assert_eq!(store.stat(&id), Ok(None));
        assert_eq!(store.remove(&id), Ok(false));
    }

    #[test]
    fn a_stored_object_reports_its_size_and_can_be_removed() {
        let (_root, store) = store();
        let id = identity("tree/aa/01");
        store.put_if_absent(&id, b"nine byte").expect("stores");

        assert_eq!(store.stat(&id), Ok(Some(ObjectStat::of_size(9))));
        assert_eq!(store.contains(&id), Ok(true));
        assert_eq!(store.remove(&id), Ok(true));
        assert_eq!(store.contains(&id), Ok(false));
        assert_eq!(store.remove(&id), Ok(false));
    }

    #[test]
    fn a_path_that_cannot_be_read_is_a_located_rejection() {
        let (root, store) = store();
        let id = identity("tree/aa/01");
        fs::create_dir_all(engine_path(&root, "store/objects/tree/aa/01"))
            .expect("a directory in the object's place");

        let unreadable = store.get(&id).expect_err("a directory is not an object");
        assert_eq!(unreadable.location(), "store/objects/tree/aa/01");
        assert_kind(
            &unreadable,
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );

        let installed = store
            .put_if_absent(&id, b"payload")
            .expect_err("the taken name cannot be compared");
        assert_kind(
            &installed,
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );

        let unremovable = store.remove(&id).expect_err("a directory is not removed");
        assert_kind(
            &unremovable,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
    }

    #[test]
    fn a_layout_component_that_is_not_a_directory_is_a_located_rejection() {
        let (root, store) = store();
        fs::write(engine_path(&root, "store/objects/tree"), b"not a directory")
            .expect("a file where a directory belongs");
        let id = identity("tree/aa/01");

        let stat = store.stat(&id).expect_err("the layout is broken here");
        assert_eq!(stat.location(), "store/objects/tree/aa/01");
        assert_kind(&stat, &StoreErrorKind::UnreadableObjectStore(String::new()));

        let stored = store
            .put_if_absent(&id, b"payload")
            .expect_err("the directory cannot be created");
        assert_eq!(stored.location(), "store/objects/tree/aa");
        assert_kind(
            &stored,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
    }

    #[test]
    fn bytes_that_cannot_be_staged_stop_the_insertion_before_anything_is_named() {
        let (root, store) = store();
        let incoming = engine_path(&root, "store/incoming");
        fs::remove_dir_all(&incoming).expect("removes the staging directory");
        fs::write(&incoming, b"not a directory").expect("puts a file in its place");
        let id = identity("tree/aa/01");

        let unstaged = store
            .put_if_absent(&id, b"payload")
            .expect_err("nothing can be staged");
        assert!(
            unstaged.location().starts_with("store/incoming/"),
            "the rejection names the staging file: {unstaged}"
        );
        assert_kind(
            &unstaged,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
        assert!(!engine_path(&root, "store/objects/tree").exists());
    }

    #[test]
    fn a_name_the_filesystem_will_not_accept_is_a_located_rejection() {
        let (_root, store) = store();
        let id = identity(&format!("tree/aa/{}", "0".repeat(300)));

        let unwritable = store
            .put_if_absent(&id, b"payload")
            .expect_err("the filesystem refuses the name");
        assert_eq!(unwritable.location(), format!("store/objects/{id}"));
        assert_kind(
            &unwritable,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
    }

    #[test]
    fn an_interrupted_insertion_leaves_reclaimable_residue_and_no_object() {
        let root = TempDir::new().expect("a temporary directory");
        let observer = Arc::new(RecordingDurability::aborting_at(
            FailPoint::MidPhysicalWrite,
        ));
        let store = LocalObjectStore::observed_by(
            root.path(),
            crate::durability::DurabilityObservation::by(observer),
        )
        .expect("creates the object layout");
        let id = identity("tree/aa/01");

        let interrupted = store
            .put_if_absent(&id, b"payload")
            .expect_err("the insertion is stopped");
        assert_eq!(
            interrupted.kind(),
            &StoreErrorKind::DurabilityInterrupted(FailPoint::MidPhysicalWrite)
        );
        assert_eq!(store.contains(&id), Ok(false));

        let residue: Vec<PathBuf> = fs::read_dir(engine_path(&root, "store/incoming"))
            .expect("lists")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        assert_eq!(residue.len(), 1, "the staged bytes are still there");
        assert_eq!(
            store.stored_identities().expect("enumerates"),
            Vec::new(),
            "residue is unreferenced: no identity names it"
        );

        let reclaimed = LocalObjectStore::create(root.path()).expect("reopens the layout");
        fs::remove_file(&residue[0]).expect("residue is reclaimable");
        assert_eq!(
            reclaimed.put_if_absent(&id, b"payload"),
            Ok(PutOutcome::Stored),
            "an interrupted insertion does not poison the identity"
        );
    }

    #[test]
    fn a_converging_writer_completes_the_barrier_the_installing_writer_never_reached() {
        let root = TempDir::new().expect("a temporary directory");
        let id = identity("tree/aa/01");

        // The first writer installs the name and is then interrupted before it
        // can make the directory entry durable — exactly what a crash between
        // the link and the barrier leaves behind.
        let installing = Arc::new(RecordingDurability::aborting_at(
            FailPoint::BeforeDurabilityBarrier,
        ));
        let first = LocalObjectStore::observed_by(
            root.path(),
            DurabilityObservation::by(installing.clone()),
        )
        .expect("creates the object layout");
        let stopped = first
            .put_if_absent(&id, b"payload")
            .expect_err("the first writer is stopped at its barrier");
        assert_eq!(
            stopped.kind(),
            &StoreErrorKind::DurabilityInterrupted(FailPoint::BeforeDurabilityBarrier)
        );
        assert_eq!(
            installing.reached(),
            vec![
                FailPoint::BeforePhysicalWrite,
                FailPoint::MidPhysicalWrite,
                FailPoint::BeforeLogicalInstall,
                FailPoint::AfterLogicalInstall,
                FailPoint::BeforeDurabilityBarrier,
            ],
            "the name is installed and no barrier has run for it"
        );

        // A second, independent writer converges on the same identity. It must
        // not acknowledge on the strength of the first writer's unfinished
        // insertion.
        let converging = Arc::new(RecordingDurability::watching());
        let second = LocalObjectStore::observed_by(
            root.path(),
            DurabilityObservation::by(converging.clone()),
        )
        .expect("reopens the object layout");

        assert_eq!(
            second.put_if_absent(&id, b"payload"),
            Ok(PutOutcome::AlreadyPresent)
        );
        assert_eq!(
            converging.reached(),
            vec![
                FailPoint::BeforeDurabilityBarrier,
                FailPoint::AfterDurabilityBarrier,
            ],
            "a converging writer crosses the barrier before it acknowledges, and writes nothing of its own"
        );
        assert_eq!(second.get(&id).expect("reads"), Some(b"payload".to_vec()));
    }

    #[test]
    fn a_converging_writer_that_finds_a_conflict_never_reaches_the_barrier() {
        let root = TempDir::new().expect("a temporary directory");
        let observer = Arc::new(RecordingDurability::watching());
        let store =
            LocalObjectStore::observed_by(root.path(), DurabilityObservation::by(observer.clone()))
                .expect("creates the object layout");
        let id = identity("tree/aa/01");
        store.put_if_absent(&id, b"first").expect("stores");

        let conflict = store
            .put_if_absent(&id, b"second")
            .expect_err("an installed object is never replaced");
        assert_eq!(conflict.kind(), &StoreErrorKind::ObjectIdentityConflict);
        assert_eq!(
            observer.reached().last(),
            Some(&FailPoint::AfterDurabilityBarrier),
            "a refused write has nothing to make durable and nothing to acknowledge"
        );
        assert_eq!(
            observer.reached().len(),
            FailPoint::ALL.len() - 1,
            "only the first write crossed a boundary"
        );
    }

    #[test]
    fn an_installed_object_is_never_staged_again() {
        let (root, store) = store();
        let id = identity("tree/aa/01");
        store.put_if_absent(&id, b"payload").expect("stores");

        // With no staging directory, any attempt to stage the bytes fails.
        fs::remove_dir(engine_path(&root, "store/incoming")).expect("nothing is staged");

        assert_eq!(
            store.put_if_absent(&id, b"payload"),
            Ok(PutOutcome::AlreadyPresent)
        );
        assert_eq!(
            store
                .put_if_absent(&id, b"another")
                .expect_err("an installed object is never replaced")
                .kind(),
            &StoreErrorKind::ObjectIdentityConflict
        );
    }

    /// Installs `bytes` under `id` through another store while the observed
    /// writer has staged its own bytes and not yet linked them.
    struct Rival {
        store: LocalObjectStore,
        id: StorageObjectId,
        bytes: &'static [u8],
    }

    impl DurabilityObserver for Rival {
        fn reach(&self, point: FailPoint) -> Continue {
            if point == FailPoint::BeforeLogicalInstall {
                self.store
                    .put_if_absent(&self.id, self.bytes)
                    .expect("the rival installs first");
            }
            Continue::Proceed
        }
    }

    #[test]
    fn a_writer_that_loses_the_race_after_staging_settles_on_what_was_installed() {
        for (bytes, outcome) in [
            (b"payload".as_slice(), Ok(PutOutcome::AlreadyPresent)),
            (
                b"another".as_slice(),
                Err(StoreErrorKind::ObjectIdentityConflict),
            ),
        ] {
            let root = TempDir::new().expect("a temporary directory");
            let id = identity("tree/aa/01");
            let rival = Rival {
                store: LocalObjectStore::create(root.path()).expect("creates the object layout"),
                id: id.clone(),
                bytes,
            };
            let store = LocalObjectStore::observed_by(
                root.path(),
                DurabilityObservation::by(Arc::new(rival)),
            )
            .expect("opens the same layout");

            assert_eq!(
                store
                    .put_if_absent(&id, b"payload")
                    .map_err(|error| error.kind().clone()),
                outcome
            );
            assert_eq!(store.get(&id).expect("reads"), Some(bytes.to_vec()));
            assert_eq!(
                fs::read_dir(engine_path(&root, "store/incoming"))
                    .expect("lists")
                    .count(),
                0,
                "the losing writer removes what it staged"
            );
        }
    }

    #[test]
    fn enumeration_reports_every_object_in_identity_order() {
        let (_root, store) = store();
        for name in ["tree/cc/03", "file-content/aa/01", "tree/aa/02", "solitary"] {
            store
                .put_if_absent(&identity(name), name.as_bytes())
                .expect("stores");
        }

        assert_eq!(
            store.stored_identities().expect("enumerates"),
            vec![
                identity("file-content/aa/01"),
                identity("solitary"),
                identity("tree/aa/02"),
                identity("tree/cc/03"),
            ]
        );
    }

    #[test]
    fn enumeration_refuses_to_claim_completeness_it_does_not_have() {
        let (root, store) = store();
        store
            .put_if_absent(&identity("tree/aa/01"), b"payload")
            .expect("stores");

        let stray = engine_path(&root, "store/objects/tree/aa").join("trailing ");
        fs::write(&stray, b"not an identity").expect("writes a name no identity can hold");
        let rejected = store
            .stored_identities()
            .expect_err("a name the layout does not define stops the walk");
        assert_eq!(
            rejected.location(),
            "store/objects/tree/aa/trailing ",
            "the rejection names the entry it could not accept"
        );
        assert_eq!(
            rejected.kind(),
            &StoreErrorKind::UnexpectedStoreEntry("trailing ".to_owned())
        );
        fs::remove_file(&stray).expect("removes the stray entry");
        assert_eq!(
            store.stored_identities().expect("enumerates"),
            vec![identity("tree/aa/01")],
            "the walk recovers once the layout holds only what it defines"
        );

        fs::remove_dir_all(engine_path(&root, "store/objects")).expect("removes the namespace");
        let unreadable = store
            .stored_identities()
            .expect_err("a namespace that is not there cannot be walked");
        assert_eq!(unreadable.location(), "store/objects");
        assert_kind(
            &unreadable,
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );
    }

    #[cfg(unix)]
    #[test]
    fn enumeration_refuses_entries_that_are_neither_object_nor_directory() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let (root, store) = store();
        store
            .put_if_absent(&identity("tree/aa/01"), b"payload")
            .expect("stores");
        let shard = engine_path(&root, "store/objects/tree/aa");

        let link = shard.join("02");
        std::os::unix::fs::symlink("01", &link).expect("creates a symbolic link");
        let rejected = store
            .stored_identities()
            .expect_err("a link is neither an object nor a directory");
        assert_eq!(
            rejected.kind(),
            &StoreErrorKind::UnexpectedStoreEntry("02".to_owned())
        );
        fs::remove_file(&link).expect("removes the link");

        let unnameable = shard.join(OsStr::from_bytes(&[0xff, 0xfe]));
        fs::write(&unnameable, b"not text").expect("writes a name that is not text");
        let refused = store
            .stored_identities()
            .expect_err("a name that is not text cannot be an identity");
        assert_kind(
            &refused,
            &StoreErrorKind::UnexpectedStoreEntry(String::new()),
        );
    }

    #[test]
    fn an_entry_the_directory_stream_refuses_stops_the_walk() {
        let refused = require_entry(
            Err(io::Error::other("simulated readdir failure")),
            "store/objects/tree",
        )
        .expect_err("the failing entry must propagate");

        assert_eq!(refused.location(), "store/objects/tree");
        assert_kind(
            &refused,
            &StoreErrorKind::UnreadableObjectStore(String::new()),
        );
    }

    #[test]
    fn the_adapter_claims_what_the_insertion_sequence_earns() {
        let (_root, store) = store();
        let capabilities = store.capabilities();

        for claimed in [
            ObjectStoreProperty::AtomicCreateIfAbsent,
            ObjectStoreProperty::NoOverwrite,
            ObjectStoreProperty::ReadAfterWrite,
            ObjectStoreProperty::DurableAfterAck,
            ObjectStoreProperty::ConcurrentWriterSafe,
            ObjectStoreProperty::SupportsRemove,
        ] {
            assert!(capabilities.claims(claimed), "claims {claimed}");
        }
        assert!(
            !capabilities.claims(ObjectStoreProperty::VerifiesIntegrity),
            "the filesystem returns what it holds; verifying it is the content store's job"
        );
        assert!(!capabilities.claims(ObjectStoreProperty::Streaming));
        assert!(format!("{store:?}").contains("LocalObjectStore"));
    }

    #[test]
    fn a_layout_that_cannot_be_created_is_a_located_rejection() {
        let root = TempDir::new().expect("a temporary directory");
        fs::write(root.path().join(".giwri"), b"not a directory").expect("a file in the way");

        let refused = LocalObjectStore::create(root.path())
            .expect_err("the layout cannot be created beneath a file");
        assert_eq!(refused.location(), "store/objects");
        assert_kind(
            &refused,
            &StoreErrorKind::UnwritableObjectStore(String::new()),
        );
    }
}
