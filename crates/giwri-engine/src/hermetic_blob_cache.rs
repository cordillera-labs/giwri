//! The provider cache GIWRI owns, beneath an engine-private root.
//!
//! `agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md` §9 lists three things
//! the composed OCI tooling does not do, and two of them are this module: the
//! tooling verifies bytes as it transfers them, but it does not own where they
//! land, it does not re-verify what it finds already on disk, and it never
//! reclaims the residue of a killed transfer. Those are GIWRI's, so they are
//! here rather than assumed.
//!
//! # Everything is named by the digest of its own content
//!
//! A blob file appears under its digest's name only once its bytes are
//! complete: transfers write to a temporary name and link it into place, and
//! both link and rename on one filesystem are atomic. So a reader that finds
//! `<name>` never has to wonder whether it is looking at a prefix of the
//! content, which is the property the spike measured across `SIGKILL` (§6.2,
//! "a killed acquisition never produces a false cache entry").
//!
//! A materialized root filesystem is published the same way, by renaming a
//! fully written directory into place. Materialization is never *resumed* —
//! the spike measured it at 58–141 ms and proved a partial tree is discarded
//! and rebuilt byte-identically — so a partial directory is residue, never a
//! starting point.
//!
//! # Every in-flight write has a name of its own
//!
//! A temporary name is `<name>.partial.<pid>.<sequence>`: the writing
//! process's id, and a counter that process never repeats. Two concurrent
//! operations inside one GIWRI process — two named Runtimes pointing at one
//! OCI source, or independent ready Wakings realizing one manifest at once —
//! therefore never share a temporary path, and neither can delete or rename
//! the other's live work. Nothing here ever removes a temporary it did not
//! create.
//!
//! # Publication is create-if-absent, and converges
//!
//! Two writers may finish the same content at the same moment. The first to
//! link or rename into the final name wins; the other finds the name taken,
//! confirms the winner is complete, and discards its own identical copy. The
//! content cannot differ — it is named by the digest of what produced it — so
//! the loser has lost nothing. That is the convergence the spike measured,
//! expressed as behaviour and tested under a barrier rather than assumed.
//!
//! # Trusted only after re-hashing
//!
//! [`BlobCache::held`] re-hashes what it finds before answering `true`, and
//! removes an entry whose bytes disagree with its own name. Convergence obeys
//! the same law: a writer that finds its name taken re-hashes the winner
//! before agreeing it lost, and a published tree is reused only when the name
//! is a directory here rather than a link to one elsewhere. A name is
//! evidence of nothing until what wears it has been read. The spike provoked
//! exactly this by appending seven bytes to a cached blob (§6.2): the entry
//! must be caught and refetched, never used. A cache that trusted its own file
//! names would be a way for corruption to become a realization.
//!
//! # Reclamation is opportunistic, and never touches live work
//!
//! [`BlobCache::open`] sweeps `.partial.` residue whose writing process is no
//! longer alive, and ignores every failure to do so. A cache root is shareable
//! between GIWRI processes, so residue whose process still exists is somebody's
//! transfer in progress and is left alone; a reused process id can at worst
//! delay reclamation of one dead transfer's residue, which is inert — nothing
//! reads it, because nothing is named by it. A provider that refused to start
//! because it could not tidy up would be trading a real capability for a
//! cosmetic one. Reclaiming *complete* entries no realization references any
//! more is retention's question, not this module's; `DEFERRED.md` records it.

use crate::engine_private_location::EnginePrivateLocation;
use giwri_grammar::OciDigest;
use sha2::{Digest as _, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
use std::os::unix::fs::PermissionsExt as _;

/// Where verified blobs live beneath the cache root.
pub(crate) const BLOBS: &str = "blobs";

/// Where materialized root filesystems live beneath the cache root.
pub(crate) const ROOTS: &str = "roots";

/// The infix marking an entry as the residue of a transfer that had not
/// finished. What follows it is `<pid>.<sequence>`: the writing process, and
/// a number that process never reuses.
const PARTIAL: &str = ".partial.";

/// The per-process counter that makes every temporary name unique.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The engine-private provider cache: verified blobs, and the root filesystems
/// materialized from them.
#[derive(Debug, Clone)]
pub(crate) struct BlobCache {
    root: EnginePrivateLocation,
}

impl BlobCache {
    /// The cache beneath `root`, with the residue of dead transfers swept
    /// away.
    ///
    /// Infallible: the sweep is opportunistic (see this module's own
    /// documentation), and the directories themselves are created by the first
    /// write that needs them, where a failure can become a refusal a caller
    /// can read.
    ///
    /// The sweep is destructive, though, and every other destructive act
    /// beneath this cache happens under the shared reclamation hold. It used to
    /// be the exception, and being opportunistic did not excuse it: a
    /// reclamation moving entries aside under its exclusive hold is exactly
    /// what a sweep deciding a name is dead residue should not be running
    /// beside. So the hold is taken here too, and where it cannot be taken the
    /// sweep simply does not happen — which is what "opportunistic" is supposed
    /// to mean, and costs nothing beyond leaving residue for the next open.
    pub(crate) fn open(root: EnginePrivateLocation) -> Self {
        let cache = Self { root };
        // Asked of a cache that is already there, and only of one. Taking the
        // hold creates the lock entry, and creating the lock entry creates the
        // directories around it — which is exactly what this constructor is
        // documented not to do, and what the first write is for. A cache that
        // does not exist has no residue to sweep and no writer to be raced by,
        // so there is nothing on this path that wanted the hold anyway.
        if cache.root.open().is_ok()
            && let Ok(held) = cache.held_against_reclamation()
        {
            cache.sweep();
            drop(held);
        }
        cache
    }

    /// The pathname of `name` beneath this cache, for reading.
    ///
    /// Never for handing on as a projection source: this joins the cache's
    /// root as it was spelled, and an anchored project spells it as a
    /// `/proc/self/fd/<n>` name that only this process can resolve. See
    /// [`Self::exported_root`].
    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// Brings `name` into existence beneath this cache, through held
    /// descriptors rather than through a pathname.
    ///
    /// `create_dir_all` over the joined pathname was the earlier shape, and it
    /// resolved every component the ordinary way: a symbolic link standing at
    /// `.giwri` — or at any component of the engine-composed remainder below it
    /// — redirected the whole cache, and this provider then wrote verified blob
    /// content and materialized root filesystems into a directory somebody else
    /// chose. Anchoring the creation refuses the link instead. See
    /// [`EnginePrivateLocation`].
    ///
    /// The answer is discarded because the caller wants the *pathname* — the
    /// content is written and the roots are renamed by ordinary filesystem
    /// calls, and that is deliberate: what this closes is the redirection of
    /// the engine-private tree itself, not the ordinary races inside a
    /// directory the engine did put there.
    fn anchor(&self, name: &str) -> io::Result<()> {
        self.root.join(name).create().map(drop)
    }

    /// The shared hold every write beneath this cache takes, so that no write
    /// of this engine's overlaps a reclamation moving an entry aside and
    /// deleting it. See [`crate::runtime_cache_reclamation::RECLAMATION_LOCK`].
    fn held_against_reclamation(&self) -> io::Result<posix::fcntl::Flock<fs::File>> {
        crate::runtime_cache_reclamation::hold_for_provider_write(&self.root)
    }

    /// Removes every `.partial.` entry under both directories whose writing
    /// process no longer exists, ignoring every failure — including a cache
    /// root that does not exist yet, which is the ordinary first-run case.
    fn sweep(&self) {
        for directory in [self.at(BLOBS), self.at(ROOTS)] {
            let Ok(entries) = fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_dead_residue(&file_name_of(&path)) {
                    continue;
                }
                if path.is_dir() {
                    drop(fs::remove_dir_all(&path));
                } else {
                    drop(fs::remove_file(&path));
                }
            }
        }
    }

    /// Where the blob `digest` names lives, held or not.
    ///
    /// The name is the digest with its algorithm separator flattened, so the
    /// entry is a single path component. [`OciDigest`] already guarantees
    /// `sha256:` and 64 lowercase hex digits, so no value reaching here can
    /// name a path outside this directory.
    fn blob(&self, digest: &OciDigest) -> PathBuf {
        self.at(BLOBS).join(flattened(digest))
    }

    /// Where the root filesystem materialized for the manifest `digest` names
    /// lives, held or not.
    pub(crate) fn root_filesystem(&self, digest: &OciDigest) -> PathBuf {
        self.at(ROOTS).join(flattened(digest))
    }

    /// The root filesystem materialized for `digest`, named for a program
    /// that is not this one — the sandbox helper that projects it.
    ///
    /// [`Self::root_filesystem`] is this process's own name for the tree, and
    /// beneath an anchored project it runs through the anchor's
    /// `/proc/self/fd/<n>`, which the separately executed helper resolves
    /// against its own descriptor table. So the tree is reached here through
    /// the engine-composed remainder one no-follow component at a time, and
    /// what is handed out is the kernel's own current name for the directory
    /// that walk arrived at, confirmed to still resolve to it
    /// ([`giwri_threshold::anchored_walk::Directory::exported_path`]). A link
    /// at any component of the remainder is refused rather than projected.
    ///
    /// # Errors
    ///
    /// Returns the walk's refusal, and the refusal of a directory that is no
    /// longer reachable by the name the kernel gives it.
    pub(crate) fn exported_root(&self, digest: &OciDigest) -> io::Result<PathBuf> {
        self.root
            .join(ROOTS)
            .join(flattened(digest))
            .open()?
            .exported_path()
    }

    /// Whether this cache holds the blob `digest` names, *and* its bytes still
    /// hash to it.
    ///
    /// An entry that disagrees with its own name is removed before answering
    /// `false`, so the next acquisition is a clean write rather than a link
    /// beside corruption.
    ///
    /// # Why the removal is decided twice
    ///
    /// The first read is unheld on purpose: the overwhelmingly common answer is
    /// "the bytes are there and they are right", and taking a lock to say so
    /// would put every cache hit behind the reclamation hold for nothing.
    ///
    /// The removal is another matter. [`Self::store`] publishes under the
    /// shared hold, and a caller that read corrupt bytes, waited, and then
    /// deleted "the corrupt entry" would be deleting whatever is standing there
    /// *now* — including a valid blob a locked writer published in between,
    /// which this cache then reports as absent and the realization that needed
    /// it re-fetches or fails over. The decision would be about bytes nobody
    /// holds any more.
    ///
    /// So the hold is taken and the question is asked again beneath it, and
    /// only an entry that is still wrong under the hold is removed. Where the
    /// hold cannot be taken nothing is deleted at all: answering `None` is
    /// already correct — these bytes are not the blob — and a cache miss costs
    /// a re-fetch, while a wrong deletion costs somebody else's correct entry.
    pub(crate) fn held(&self, digest: &OciDigest) -> Option<PathBuf> {
        let path = self.blob(digest);
        let Ok(bytes) = fs::read(&path) else {
            return None;
        };
        if sha256_of(&bytes) == digest.as_str() {
            return Some(path);
        }
        if let Ok(held) = self.held_against_reclamation() {
            if fs::read(&path).is_ok_and(|bytes| sha256_of(&bytes) != digest.as_str()) {
                drop(fs::remove_file(&path));
            }
            drop(held);
        }
        None
    }

    /// Writes `bytes` as the blob `digest` names, and answers where it landed.
    ///
    /// The bytes are hashed before anything is published: this cache is the
    /// last point at which content and name can be made to agree, and a caller
    /// that handed over the wrong bytes learns so here rather than at
    /// materialization.
    ///
    /// Publication is create-if-absent: the complete temporary is linked to
    /// the final name, and a writer that finds the name already taken reads
    /// what took it before agreeing it was beaten. A taken name is only a
    /// winner when it holds a regular file whose complete bytes hash to
    /// `digest`; anything else standing there — a directory, a link, bytes
    /// that disagree — is a fault, because this answers a path a realization
    /// will read without re-hashing it.
    ///
    /// # Errors
    ///
    /// Returns [`io::ErrorKind::InvalidData`] when `bytes` do not hash to
    /// `digest`, and when the name is held by something that is not the blob
    /// it promises; and the operating system's own refusal when the entry
    /// cannot be written or published.
    pub(crate) fn store(&self, digest: &OciDigest, bytes: &[u8]) -> io::Result<PathBuf> {
        let _held = self.held_against_reclamation()?;
        if sha256_of(bytes) != digest.as_str() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("content does not hash to {digest}"),
            ));
        }
        let published = self.blob(digest);
        let partial = partial_beside(&published);
        self.anchor(BLOBS)?;
        fs::write(&partial, bytes)?;
        let linked = fs::hard_link(&partial, &published);
        drop(fs::remove_file(&partial));
        if let Err(refused) = linked {
            already_published(&published, digest, refused)?;
        }
        Ok(published)
    }

    /// A fresh directory to materialize a root filesystem into, which
    /// [`Self::publish`] renames into place once it is complete.
    ///
    /// Every call answers a name no other call — in this process or any
    /// other sharing the root — is writing to, so nothing is removed first.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory cannot be
    /// created.
    pub(crate) fn staging(&self, digest: &OciDigest) -> io::Result<PathBuf> {
        let _held = self.held_against_reclamation()?;
        // Anchored like every other creation beneath the engine-composed
        // remainder — `create_dir_all` over the joined pathname would resolve
        // `.giwri` and everything below it the ordinary way, and this is the
        // directory a whole root filesystem is about to be materialized into.
        let partial = partial_beside(&self.root_filesystem(digest));
        self.root
            .join(ROOTS)
            .join(file_name_of(&partial))
            .create()?;
        Ok(partial)
    }

    /// Publishes the fully materialized `staging` directory as the root
    /// filesystem for `digest`, and answers where it landed.
    ///
    /// The rename is the create-if-absent step: renaming a directory onto a
    /// name that already holds a non-empty directory fails, and that failure
    /// is how a second writer learns it lost. It then confirms the winner is
    /// there and discards its own copy rather than failing — the content is
    /// identical by construction, because it is named by the digest of the
    /// manifest that produced it.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory cannot be
    /// published and nobody else published it either.
    pub(crate) fn publish(&self, staging: &Path, digest: &OciDigest) -> io::Result<PathBuf> {
        let _held = self.held_against_reclamation()?;
        let published = self.root_filesystem(digest);
        self.anchor(ROOTS)?;
        match fs::rename(staging, &published) {
            Ok(()) => Ok(published),
            Err(_) if self.materialized(digest) => {
                drop(fs::remove_dir_all(staging));
                Ok(published)
            }
            Err(refused) => Err(refused),
        }
    }

    /// Whether the root filesystem for `digest` is still here and still looks
    /// like one.
    ///
    /// This is the whole of the local-reuse question the provider answers, and
    /// it is deliberately cheap: a published directory is complete by
    /// construction, because it was renamed into place only once it was.
    /// Re-walking every extracted file to answer it would cost more than
    /// materializing the tree again.
    ///
    /// It must be a directory *itself*, not a link leading to one. The answer
    /// is both the provider's reuse decision and the losing publisher's
    /// winner check, and the path it blesses becomes the userspace a Waking
    /// runs against.
    pub(crate) fn materialized(&self, digest: &OciDigest) -> bool {
        let path = self.root_filesystem(digest);
        is_directory_itself(&path)
            && fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_some())
    }
}

/// Reads a refused link as convergence when the name was already taken *and*
/// what took it is the blob the name promises, and as a refusal otherwise.
///
/// A taken name is not by itself a winner. `link` refuses an existing name
/// whatever stands there — a directory, a symlink, a file of somebody else's
/// bytes, the truncated remains of a crash under an older layout — and
/// [`BlobCache::store`] answers this path to a caller that will read it
/// without hashing it again. So the winner is read back and re-hashed here,
/// which is the same law [`BlobCache::held`] applies to a cache hit.
///
/// What is refused is left exactly where it is. Removing it and retrying
/// would race a concurrent writer whose freshly linked, entirely valid object
/// is briefly indistinguishable from stale state; a refusal a caller can read
/// and refetch behind costs one transfer, and destroys nothing.
fn already_published(published: &Path, digest: &OciDigest, refused: io::Error) -> io::Result<()> {
    if refused.kind() != io::ErrorKind::AlreadyExists {
        return Err(refused);
    }
    if holds_blob(published, digest) {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} is already held by something that does not hash to {digest}",
            published.display()
        ),
    ))
}

/// Whether `path` is itself a regular file whose complete bytes hash to
/// `digest`.
///
/// The metadata is read without following links: a symlink wearing a blob's
/// name is not that blob, however good the bytes at the other end are, because
/// what the name points at can be changed under a reader that trusted it.
fn holds_blob(path: &Path, digest: &OciDigest) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| entry.is_file())
        && fs::read(path).is_ok_and(|bytes| sha256_of(&bytes) == digest.as_str())
}

/// Whether `path` is itself a directory, rather than something that merely
/// leads to one.
///
/// A published tree becomes a Waking's userspace, so following a link here
/// would let an arbitrary host directory wear a manifest's name and be
/// realized as its root filesystem. The rename that publishes a tree protects
/// the moment of publication; this protects every reading after it.
fn is_directory_itself(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|entry| entry.is_dir())
}

/// The digest as one path component: `sha256:0f…` becomes `sha256-0f…`.
fn flattened(digest: &OciDigest) -> String {
    flattened_name(digest.as_str())
}

/// The same flattening, over a digest this module did not construct.
///
/// A reclamation sweep compares a recorded realization identity against a
/// directory name here, and it must flatten the identity rather than
/// un-flatten the name: the flattening is not injective in the direction that
/// would matter, and inventing an inverse would let a crafted name be read as
/// a digest. This is the one spelling of the forward direction.
pub(crate) fn flattened_name(digest: &str) -> String {
    digest.replace(':', "-")
}

/// A temporary name beside `published` that no other write anywhere is using.
fn partial_beside(published: &Path) -> PathBuf {
    let mut name = file_name_of(published);
    name.push_str(PARTIAL);
    name.push_str(&std::process::id().to_string());
    name.push('.');
    name.push_str(&SEQUENCE.fetch_add(1, Ordering::Relaxed).to_string());
    published.with_file_name(name)
}

/// Whether `name` names an unfinished transfer at all, finished or abandoned.
///
/// The reclamation sweep asks this before [`is_dead_residue`], because a
/// `.partial.` entry is provider hygiene either way and is never an entry this
/// engine's operator-invoked reclamation removes.
pub(crate) fn is_partial(name: &str) -> bool {
    name.contains(PARTIAL)
}

/// Whether `name` is `.partial.` residue whose writing process is gone.
///
/// Residue that names a live process is a transfer in progress in another
/// GIWRI process sharing this root, and is not residue at all yet. Residue
/// whose name cannot say which process wrote it predates this naming and is
/// nobody's.
pub(crate) fn is_dead_residue(name: &str) -> bool {
    let Some((_, suffix)) = name.split_once(PARTIAL) else {
        return false;
    };
    let owner = suffix.split('.').next().unwrap_or_default();
    match owner.parse::<u32>() {
        Ok(pid) => !process_exists(pid),
        Err(_) => true,
    }
}

/// Whether a process with `pid` currently exists on this host.
fn process_exists(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).is_dir()
}

/// The final component of `path`, as an owned string. A path this module built
/// always has one; a directory entry always has one.
fn file_name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The `sha256:`-prefixed digest of `bytes`, spelled exactly as an OCI
/// descriptor spells it.
pub(crate) fn sha256_of(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    use std::thread;

    fn digest_of(bytes: &[u8]) -> OciDigest {
        OciDigest::parse(&sha256_of(bytes)).expect("a sha256 digest is a well-formed OciDigest")
    }

    fn cache() -> (tempfile::TempDir, BlobCache) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let cache = BlobCache::open(EnginePrivateLocation::named(directory.path().join("oci")));
        (directory, cache)
    }

    /// Every `.partial.` entry under `directory`, by name.
    // justification: a best-effort listing for a test assertion — a directory
    // that cannot be read yields no residue names, which is the intended empty
    // observation rather than a failure to propagate.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    fn residue_in(directory: &Path) -> Vec<String> {
        fs::read_dir(directory)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| file_name_of(&entry.path()))
                    .filter(|name| name.contains(PARTIAL))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Opening a cache root that does not exist yet is the ordinary first run,
    /// and sweeping it is not an error.
    #[test]
    fn a_cache_root_that_does_not_exist_yet_opens_and_holds_nothing() {
        let (_directory, cache) = cache();
        assert_eq!(cache.held(&digest_of(b"absent")), None);
        assert!(!cache.materialized(&digest_of(b"absent")));
    }

    /// A stored blob is published under its own digest, and found again.
    #[test]
    fn a_stored_blob_is_published_under_its_digest_and_found_again() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");

        let stored = cache
            .store(&digest, b"layer bytes")
            .expect("a writable cache");
        assert_eq!(
            file_name_of(&stored),
            format!("sha256-{}", &digest.as_str()["sha256:".len()..]),
            "the entry is one path component, named by its own content"
        );
        assert_eq!(cache.held(&digest), Some(stored.clone()));
        assert_eq!(fs::read(&stored).unwrap(), b"layer bytes");
        assert!(
            residue_in(&cache.at(BLOBS)).is_empty(),
            "publishing leaves no temporary behind"
        );
    }

    /// Storing the same blob twice converges on the first copy: the second
    /// writer finds the name taken, discards its temporary, and answers the
    /// same path.
    #[test]
    fn a_second_store_of_one_blob_converges_and_leaves_no_residue() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");

        let first = cache
            .store(&digest, b"layer bytes")
            .expect("a writable cache");
        let second = cache
            .store(&digest, b"layer bytes")
            .expect("converges rather than failing");
        assert_eq!(first, second);
        assert_eq!(residue_in(&cache.at(BLOBS)), [] as [std::string::String; 0]);
        assert_eq!(cache.held(&digest), Some(first));
    }

    /// Content that does not hash to the name it was offered under is refused
    /// before anything is published.
    #[test]
    fn content_that_disagrees_with_its_name_is_never_published() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"the real bytes");

        let refused = cache
            .store(&digest, b"different bytes")
            .expect_err("a blob is named by its own content");
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        assert!(refused.to_string().contains(digest.as_str()));
        assert_eq!(cache.held(&digest), None);
    }

    /// The spike appended seven bytes to a cached blob and required the next
    /// run to catch it. A cache that trusted its own file names would let
    /// corruption become a realization.
    #[test]
    fn a_corrupted_entry_is_caught_removed_and_refetchable() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        let stored = cache
            .store(&digest, b"layer bytes")
            .expect("a writable cache");

        fs::write(&stored, b"layer bytes tampered").expect("the entry is writable");
        assert_eq!(
            cache.held(&digest),
            None,
            "an entry is trusted only after being re-hashed"
        );
        assert!(
            !stored.exists(),
            "the entry that disagreed with its own name is removed, not left to be found again"
        );

        assert!(cache.store(&digest, b"layer bytes").is_ok());
        assert_eq!(cache.held(&digest), Some(stored));
    }

    /// A corrupt entry the reclamation hold cannot cover is answered for but
    /// never deleted.
    ///
    /// The deletion is the act that can go wrong: what it removes is whatever
    /// stands at the name when it runs, and only the hold makes that the same
    /// thing the corruption was read from. Without it the honest answer is
    /// still `None` — these bytes are not the blob — and the entry is left for
    /// whoever can take the hold.
    #[test]
    fn a_corrupt_entry_is_left_standing_when_the_hold_cannot_be_taken() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        let stored = cache
            .store(&digest, b"layer bytes")
            .expect("a writable cache");
        fs::write(&stored, b"layer bytes tampered").expect("the entry is writable");
        let lock = cache
            .root
            .path()
            .join(crate::runtime_cache_reclamation::RECLAMATION_LOCK);
        fs::remove_file(&lock).expect("the lock entry an earlier store created");
        fs::create_dir(&lock).expect("something that is not a lock file stands at the lock name");

        assert_eq!(
            cache.held(&digest),
            None,
            "the entry is still not the blob it promises"
        );
        assert!(
            stored.exists(),
            "but nothing was deleted on a decision the hold could not cover"
        );
    }

    /// A name already holding the very bytes being stored is the ordinary
    /// convergence: the winner is read back, re-hashed, and accepted.
    #[test]
    fn a_name_already_holding_the_same_bytes_converges() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        fs::create_dir_all(cache.at(BLOBS)).expect("a writable cache");
        fs::write(cache.blob(&digest), b"layer bytes").expect("a winner published first");

        let stored = cache
            .store(&digest, b"layer bytes")
            .expect("converges rather than failing");
        assert_eq!(stored, cache.blob(&digest));
        assert_eq!(cache.held(&digest), Some(stored));
        assert_eq!(residue_in(&cache.at(BLOBS)), [] as [std::string::String; 0]);
    }

    /// A name already taken by bytes that are not the ones it names is not a
    /// winner to converge on: acquisition refuses rather than answering a path
    /// whose content disagrees with its own name. The foreign entry is left
    /// where it is — removing it could destroy a concurrent writer's object.
    #[test]
    fn a_name_already_holding_foreign_bytes_is_never_read_as_convergence() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        fs::create_dir_all(cache.at(BLOBS)).expect("a writable cache");
        fs::write(cache.blob(&digest), b"somebody else's bytes").expect("writable");

        let refused = cache
            .store(&digest, b"layer bytes")
            .expect_err("a path whose bytes disagree with its name is never handed back");
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        assert!(refused.to_string().contains(digest.as_str()));
        assert_eq!(
            fs::read(cache.blob(&digest)).unwrap(),
            b"somebody else's bytes",
            "a refusal removes nothing: the entry could be another writer's live object"
        );
        assert_eq!(residue_in(&cache.at(BLOBS)), [] as [std::string::String; 0]);

        // Nor is an entry that cannot be read at all: unread bytes are never
        // bytes that agree with their name.
        fs::set_permissions(cache.blob(&digest), fs::Permissions::from_mode(0o000))
            .expect("the entry is ours");
        assert_eq!(
            cache
                .store(&digest, b"layer bytes")
                .expect_err("what cannot be re-hashed is never converged on")
                .kind(),
            io::ErrorKind::InvalidData
        );
        fs::set_permissions(cache.blob(&digest), fs::Permissions::from_mode(0o644))
            .expect("restored");
    }

    /// Nor is a directory standing where a blob's name belongs: a blob is a
    /// file, and anything else at that name is a fault, not a winner.
    #[test]
    fn a_directory_standing_at_a_blob_name_is_never_read_as_convergence() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        fs::create_dir_all(cache.blob(&digest)).expect("a directory where a blob would be");

        let refused = cache
            .store(&digest, b"layer bytes")
            .expect_err("only a regular file can be the blob its name promises");
        assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
        assert!(cache.blob(&digest).is_dir(), "a refusal removes nothing");
        assert_eq!(residue_in(&cache.at(BLOBS)), [] as [std::string::String; 0]);
    }

    /// A symlink wearing a published tree's name is not that tree. Following
    /// it would make an arbitrary host directory the userspace a realization
    /// runs against, so neither the reuse question nor the losing publisher's
    /// winner check may follow it.
    #[test]
    fn a_symlink_wearing_a_root_filesystem_name_is_not_materialized() {
        let (directory, cache) = cache();
        let digest = digest_of(b"a manifest");
        let elsewhere = directory.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("a directory somewhere else");
        fs::write(elsewhere.join("bin"), b"host userspace").expect("writable");
        fs::create_dir_all(cache.at(ROOTS)).expect("a writable cache");
        std::os::unix::fs::symlink(&elsewhere, cache.root_filesystem(&digest))
            .expect("the cache is ours");

        assert!(
            !cache.materialized(&digest),
            "a link to a directory is not a directory published here"
        );

        let staging = cache.staging(&digest).expect("a writable cache");
        fs::write(staging.join("bin"), b"userspace").expect("writable");
        drop(
            cache
                .publish(&staging, &digest)
                .expect_err("a symlink is never the winner a loser converges on"),
        );
        assert!(
            staging.join("bin").exists(),
            "a refused publication discards nothing"
        );
        assert_eq!(
            fs::read(elsewhere.join("bin")).unwrap(),
            b"host userspace",
            "and disturbs nothing outside the cache"
        );
    }

    /// An entry that cannot be read at all is not held, and this answers
    /// rather than propagating: the caller's next move is the same either way.
    #[test]
    fn an_unreadable_entry_is_simply_not_held() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        let path = cache.blob(&digest);
        fs::create_dir_all(&path).expect("a directory where a blob would be");

        assert_eq!(cache.held(&digest), None);
    }

    /// A cache root that cannot be written explains itself as the operating
    /// system's own refusal rather than as a silent miss — for a blob, for a
    /// staging directory, and for a publication nobody else completed.
    #[test]
    fn an_unwritable_cache_refuses_to_store_stage_or_publish() {
        let (directory, _) = cache();
        let root = directory.path().join("readonly");
        fs::create_dir_all(root.join(ROOTS)).expect("a directory");
        let elsewhere = directory.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("a staging tree somewhere writable");
        fs::write(elsewhere.join("bin"), b"userspace").expect("writable");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).expect("the root is ours");
        fs::set_permissions(root.join(ROOTS), fs::Permissions::from_mode(0o555))
            .expect("the roots directory is ours");
        let cache = BlobCache::open(EnginePrivateLocation::named(root.clone()));

        let digest = digest_of(b"layer bytes");
        assert!(cache.store(&digest, b"layer bytes").is_err());
        assert!(cache.staging(&digest).is_err());
        assert!(
            cache.publish(&elsewhere, &digest).is_err(),
            "a rename that fails with nothing published is a refusal, not convergence"
        );
        assert!(elsewhere.is_dir(), "a refused publication discards nothing");

        fs::set_permissions(root.join(ROOTS), fs::Permissions::from_mode(0o755)).expect("restored");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// Materialization is published by renaming a complete directory into
    /// place, so a published root filesystem is complete by construction.
    #[test]
    fn a_root_filesystem_is_published_by_rename_and_then_available() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");
        assert!(!cache.materialized(&digest));

        let staging = cache.staging(&digest).expect("a writable cache");
        assert!(
            file_name_of(&staging).contains(PARTIAL),
            "an incomplete tree is never named by the digest it will become"
        );
        fs::write(staging.join("bin"), b"userspace").expect("a writable staging tree");

        let published = cache.publish(&staging, &digest).expect("a writable cache");
        assert_eq!(published, cache.root_filesystem(&digest));
        assert!(cache.materialized(&digest));
        assert!(!staging.exists());
        assert_eq!(fs::read(published.join("bin")).unwrap(), b"userspace");
    }

    /// An empty directory is not a materialized root filesystem: no image
    /// realizes to nothing, so an empty tree is residue rather than content.
    #[test]
    fn an_empty_directory_is_not_a_materialized_root_filesystem() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");
        fs::create_dir_all(cache.root_filesystem(&digest)).expect("a writable cache");

        assert!(!cache.materialized(&digest));
    }

    /// Two materializations of the same manifest converge: the second's rename
    /// fails against the published tree, it confirms the winner is complete,
    /// and discards its own copy rather than failing.
    #[test]
    fn a_second_materialization_of_one_manifest_converges_rather_than_failing() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");

        let first = cache.staging(&digest).expect("a writable cache");
        fs::write(first.join("bin"), b"userspace").expect("writable");
        let published = cache.publish(&first, &digest).expect("a writable cache");

        let second = cache.staging(&digest).expect("a writable cache");
        assert_ne!(
            first, second,
            "every staging directory has a name of its own"
        );
        fs::write(second.join("bin"), b"userspace").expect("writable");
        assert_eq!(
            cache.publish(&second, &digest).expect("converges"),
            published
        );
        assert!(
            !second.exists(),
            "the losing copy is discarded, not left as residue"
        );
        assert!(cache.materialized(&digest));
        assert_eq!(residue_in(&cache.at(ROOTS)), [] as [std::string::String; 0]);
    }

    /// Concurrent realizations of one manifest inside one process — the
    /// situation two named Runtimes over one OCI source, or independent ready
    /// Wakings, produce — all stage under distinct names, all publish
    /// successfully, all answer the same path, and leave one tree and no
    /// residue. The barrier makes them contend for the final name at once.
    #[test]
    fn concurrent_materializations_of_one_manifest_in_one_process_converge() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a contended manifest");
        let writers = 8;
        let barrier = Arc::new(Barrier::new(writers));

        let published: Vec<PathBuf> = (0..writers)
            .map(|_| {
                let cache = cache.clone();
                let digest = digest.clone();
                let barrier = barrier.clone();
                thread::spawn(move || {
                    let staging = cache.staging(&digest).expect("a writable cache");
                    fs::write(staging.join("bin"), b"userspace").expect("writable");
                    barrier.wait();
                    let published = cache.publish(&staging, &digest).expect("converges");
                    assert!(!staging.exists(), "no writer leaves its copy behind");
                    published
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|writer| writer.join().expect("no writer panicked"))
            .collect();

        assert!(
            published
                .iter()
                .all(|path| *path == cache.root_filesystem(&digest))
        );
        assert!(cache.materialized(&digest));
        assert_eq!(fs::read(published[0].join("bin")).unwrap(), b"userspace");
        assert_eq!(residue_in(&cache.at(ROOTS)), [] as [std::string::String; 0]);
        assert_eq!(
            fs::read_dir(cache.at(ROOTS)).unwrap().count(),
            1,
            "exactly one tree is published"
        );
    }

    /// Concurrent acquisitions of one blob likewise contend under a barrier,
    /// each through its own temporary, and converge on one published entry
    /// whose bytes still hash to its name.
    #[test]
    fn concurrent_acquisitions_of_one_blob_in_one_process_converge() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a contended layer");
        let writers = 8;
        let barrier = Arc::new(Barrier::new(writers));

        let stored: Vec<PathBuf> = (0..writers)
            .map(|_| {
                let cache = cache.clone();
                let digest = digest.clone();
                let barrier = barrier.clone();
                thread::spawn(move || {
                    barrier.wait();
                    cache
                        .store(&digest, b"a contended layer")
                        .expect("converges rather than failing")
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|writer| writer.join().expect("no writer panicked"))
            .collect();

        assert!(stored.iter().all(|path| *path == cache.blob(&digest)));
        assert_eq!(cache.held(&digest), Some(cache.blob(&digest)));
        assert_eq!(residue_in(&cache.at(BLOBS)), [] as [std::string::String; 0]);
        assert_eq!(fs::read_dir(cache.at(BLOBS)).unwrap().count(), 1);
    }

    /// Two staging requests for one digest never share a name, so neither
    /// can disturb the other's tree — the defect a `<pid>`-only temporary
    /// name had inside one process.
    #[test]
    fn staging_never_hands_out_one_name_twice() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");

        let first = cache.staging(&digest).expect("a writable cache");
        fs::write(first.join("live"), b"still being written").expect("writable");

        let second = cache.staging(&digest).expect("a writable cache");
        assert_ne!(first, second);
        assert!(
            first.join("live").exists(),
            "a second staging request never touches the first's live tree"
        );
        assert!(fs::read_dir(&second).unwrap().next().is_none());
    }

    /// The spike found the tooling never reclaims a killed transfer's residue
    /// (§6.2). GIWRI does, at provider startup — for residue whose writing
    /// process is gone — and never fails for having been unable to.
    #[test]
    fn opening_a_cache_sweeps_the_residue_of_dead_transfers_only() {
        let (directory, cache) = cache();
        let digest = digest_of(b"layer bytes");
        let kept_blob = cache
            .store(&digest, b"layer bytes")
            .expect("a writable cache");
        let kept_root = {
            let staging = cache.staging(&digest).expect("a writable cache");
            fs::write(staging.join("bin"), b"userspace").expect("writable");
            cache.publish(&staging, &digest).expect("a writable cache")
        };
        // This process's own in-flight staging tree: live, and left alone.
        let live = cache.staging(&digest).expect("a writable cache");
        fs::write(live.join("bin"), b"being written").expect("writable");

        // The shapes the spike observed — a partial blob file and a partial
        // tree — from a process id that no longer exists, plus residue too
        // old to say whose it was.
        let dead = (2..u32::MAX)
            .rev()
            .find(|pid| !process_exists(*pid))
            .expect("some process id is free");
        let stray_blob = cache.at(BLOBS).join(format!("sha256-0f.partial.{dead}.0"));
        let stray_root = cache.at(ROOTS).join(format!("sha256-0f.partial.{dead}.1"));
        let unowned = cache.at(BLOBS).join("sha256-0f.partial.unknown");
        fs::write(&stray_blob, b"2604410 of 3846391 bytes").expect("writable");
        fs::create_dir_all(stray_root.join("nested")).expect("writable");
        fs::write(&unowned, b"residue of an older layout").expect("writable");

        let reopened = BlobCache::open(EnginePrivateLocation::named(directory.path().join("oci")));

        assert!(
            !stray_blob.exists(),
            "a dead transfer's file residue is reclaimed"
        );
        assert!(!stray_root.exists(), "and so is its tree residue");
        assert!(!unowned.exists(), "and residue nobody can claim");
        assert!(
            live.join("bin").exists(),
            "a live process's in-flight tree is not residue and is never swept"
        );
        assert_eq!(
            reopened.held(&digest),
            Some(kept_blob),
            "a complete entry is content, not residue"
        );
        assert!(kept_root.is_dir(), "and so is a published root filesystem");
    }

    /// Cache creation is anchored, so a symbolic link standing at a component
    /// of the engine-composed remainder is refused rather than followed.
    ///
    /// `create_dir_all` over the joined pathname was the earlier shape: it
    /// resolved `.giwri` the ordinary way, and this provider then wrote
    /// verified blob content into whatever directory the link chose.
    #[test]
    fn a_symlinked_component_beneath_the_engine_root_refuses_the_cache_creation() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let victim = directory.path().join("victim");
        fs::create_dir(&victim).expect("the victim directory");
        let engine_state = directory.path().join(".giwri");
        std::os::unix::fs::symlink(&victim, &engine_state).expect("a writable workspace");

        let cache = BlobCache::open(EnginePrivateLocation::beneath(
            directory.path(),
            ".giwri/runtime/oci",
        ));
        let digest = digest_of(b"a layer");
        assert!(
            cache.store(&digest, b"a layer").is_err(),
            "a link is not the engine's own storage"
        );
        assert!(cache.staging(&digest).is_err());
        assert!(
            !victim.join("runtime").exists(),
            "nothing was created inside the link's target"
        );
    }

    /// Sweeping is opportunistic: a cache root it cannot read is not a reason
    /// to refuse to start.
    #[test]
    fn a_cache_that_cannot_be_swept_still_opens() {
        let (directory, _) = cache();
        let root = directory.path().join("unsweepable");
        fs::create_dir_all(root.join(BLOBS)).expect("a directory");
        fs::write(root.join(BLOBS).join("stray.partial.1.0"), b"residue").expect("writable");
        fs::set_permissions(root.join(BLOBS), fs::Permissions::from_mode(0o000))
            .expect("the directory is ours");

        let cache = BlobCache::open(EnginePrivateLocation::named(root.clone()));
        assert_eq!(cache.held(&digest_of(b"anything")), None);

        fs::set_permissions(root.join(BLOBS), fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// The small shapes this module states about names, stated directly.
    #[test]
    fn a_digest_is_one_path_component_and_a_partial_names_its_writer() {
        let digest = digest_of(b"content");
        assert_eq!(
            flattened(&digest),
            digest.as_str().replace(':', "-"),
            "the algorithm separator is flattened so the entry is one component"
        );
        assert!(!flattened(&digest).contains(['/', ':']));

        let published = Path::new("/cache/blobs/sha256-0f");
        let partial = partial_beside(published);
        assert_eq!(partial.parent(), published.parent());
        let name = file_name_of(&partial);
        assert!(name.starts_with(&format!("sha256-0f.partial.{}.", std::process::id())));
        assert_ne!(
            partial,
            partial_beside(published),
            "no name is handed out twice"
        );

        assert!(
            !is_dead_residue("sha256-0f"),
            "a published name is never residue"
        );
        assert!(
            !is_dead_residue(&name),
            "this process's own temporary is a live transfer"
        );
        assert!(is_dead_residue("sha256-0f.partial.garbage"));
        assert!(process_exists(std::process::id()));

        let refused = already_published(
            Path::new("/cache/blobs/sha256-0f"),
            &digest,
            io::Error::from(io::ErrorKind::PermissionDenied),
        )
        .expect_err("a refusal that is not a taken name is the refusal it is");
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);

        assert_eq!(file_name_of(Path::new("/")), String::new());
        assert_eq!(
            sha256_of(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "the empty digest, spelled as an OCI descriptor spells it"
        );
    }
}
