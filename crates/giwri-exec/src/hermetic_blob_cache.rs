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
//! complete: transfers write `<name>.partial.<pid>` and rename, and rename on
//! one filesystem is atomic. So a reader that finds `<name>` never has to
//! wonder whether it is looking at a prefix of the content, which is the
//! property the spike measured across `SIGKILL` (§6.2, "a killed acquisition
//! never produces a false cache entry").
//!
//! A materialized root filesystem is published the same way, by renaming a
//! fully written directory into place. Materialization is never *resumed* —
//! the spike measured it at 58–141 ms and proved a partial tree is discarded
//! and rebuilt byte-identically — so a partial directory is residue, never a
//! starting point.
//!
//! # Trusted only after re-hashing
//!
//! [`BlobCache::held`] re-hashes what it finds before answering `true`, and
//! removes an entry whose bytes disagree with its own name. The spike provoked
//! exactly this by appending seven bytes to a cached blob (§6.2): the entry
//! must be caught and refetched, never used. A cache that trusted its own file
//! names would be a way for corruption to become a realization.
//!
//! # Reclamation is opportunistic, and deliberately so
//!
//! [`BlobCache::open`] sweeps `.partial.` residue and ignores every failure to
//! do so. Residue is inert — nothing reads it, because nothing is named by it
//! — and a provider that refused to start because it could not tidy up would
//! be trading a real capability for a cosmetic one. Reclaiming *complete*
//! entries no realization references any more is retention's question, not
//! this module's; `DEFERRED.md` records it.

use giwri_definition::OciDigest;
use sha2::{Digest as _, Sha256};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(test)]
use std::os::unix::fs::PermissionsExt as _;

/// Where verified blobs live beneath the cache root.
const BLOBS: &str = "blobs";

/// Where materialized root filesystems live beneath the cache root.
const ROOTS: &str = "roots";

/// The infix marking an entry as the residue of a transfer that had not
/// finished. It carries the writing process's id so two executors sharing a
/// cache root never collide on one temporary name.
const PARTIAL: &str = ".partial.";

/// The engine-private provider cache: verified blobs, and the root filesystems
/// materialized from them.
#[derive(Debug, Clone)]
pub(crate) struct BlobCache {
    root: PathBuf,
}

impl BlobCache {
    /// The cache beneath `root`, with any residue of an interrupted transfer
    /// swept away.
    ///
    /// Infallible: the sweep is opportunistic (see this module's own
    /// documentation), and the directories themselves are created by the first
    /// write that needs them, where a failure can become a refusal a caller
    /// can read.
    pub(crate) fn open(root: PathBuf) -> Self {
        let cache = Self { root };
        cache.sweep();
        cache
    }

    /// Removes every `.partial.` entry under both directories, ignoring every
    /// failure — including a cache root that does not exist yet, which is the
    /// ordinary first-run case.
    fn sweep(&self) {
        for directory in [self.root.join(BLOBS), self.root.join(ROOTS)] {
            let Ok(entries) = fs::read_dir(&directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !file_name_of(&path).contains(PARTIAL) {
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
        self.root.join(BLOBS).join(flattened(digest))
    }

    /// Where the root filesystem materialized for the manifest `digest` names
    /// lives, held or not.
    pub(crate) fn root_filesystem(&self, digest: &OciDigest) -> PathBuf {
        self.root.join(ROOTS).join(flattened(digest))
    }

    /// Whether this cache holds the blob `digest` names, *and* its bytes still
    /// hash to it.
    ///
    /// An entry that disagrees with its own name is removed before answering
    /// `false`, so the next acquisition is a clean write rather than a rename
    /// over corruption.
    pub(crate) fn held(&self, digest: &OciDigest) -> Option<PathBuf> {
        let path = self.blob(digest);
        let Ok(bytes) = fs::read(&path) else {
            return None;
        };
        if sha256_of(&bytes) == digest.as_str() {
            return Some(path);
        }
        drop(fs::remove_file(&path));
        None
    }

    /// Writes `bytes` as the blob `digest` names, and answers where it landed.
    ///
    /// The bytes are hashed before anything is published: this cache is the
    /// last point at which content and name can be made to agree, and a caller
    /// that handed over the wrong bytes learns so here rather than at
    /// materialization.
    ///
    /// # Errors
    ///
    /// Returns [`io::ErrorKind::InvalidData`] when `bytes` do not hash to
    /// `digest`, and the operating system's own refusal when the entry cannot
    /// be written or published.
    pub(crate) fn store(&self, digest: &OciDigest, bytes: &[u8]) -> io::Result<PathBuf> {
        if sha256_of(bytes) != digest.as_str() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("content does not hash to {digest}"),
            ));
        }
        let published = self.blob(digest);
        let partial = partial_beside(&published);
        fs::create_dir_all(self.root.join(BLOBS))?;
        fs::write(&partial, bytes)?;
        fs::rename(&partial, &published)?;
        Ok(published)
    }

    /// A directory to materialize a root filesystem into, which
    /// [`Self::publish`] renames into place once it is complete.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory cannot be
    /// created.
    pub(crate) fn staging(&self, digest: &OciDigest) -> io::Result<PathBuf> {
        let partial = partial_beside(&self.root_filesystem(digest));
        // A previous process's residue under this exact name would otherwise
        // merge into what is written next, so it is removed rather than
        // reused. `.partial.<pid>` makes a collision rare; it does not make it
        // impossible, because process ids are reused.
        drop(fs::remove_dir_all(&partial));
        fs::create_dir_all(&partial)?;
        Ok(partial)
    }

    /// Publishes the fully materialized `staging` directory as the root
    /// filesystem for `digest`, and answers where it landed.
    ///
    /// A second executor that published the same digest first wins: the
    /// content is identical by construction — it is named by the digest of the
    /// manifest that produced it — so this discards its own copy rather than
    /// failing. That is the convergence property the spike measured, expressed
    /// as behaviour rather than assumed.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory cannot be
    /// published.
    pub(crate) fn publish(&self, staging: &Path, digest: &OciDigest) -> io::Result<PathBuf> {
        let published = self.root_filesystem(digest);
        if self.materialized(digest) {
            drop(fs::remove_dir_all(staging));
            return Ok(published);
        }
        fs::create_dir_all(self.root.join(ROOTS))?;
        fs::rename(staging, &published)?;
        Ok(published)
    }

    /// Whether the root filesystem for `digest` is still here and still looks
    /// like one.
    ///
    /// This is the whole of the local-reuse question the provider answers, and
    /// it is deliberately cheap: a published directory is complete by
    /// construction, because it was renamed into place only once it was.
    /// Re-walking every extracted file to answer it would cost more than
    /// materializing the tree again.
    pub(crate) fn materialized(&self, digest: &OciDigest) -> bool {
        let path = self.root_filesystem(digest);
        path.is_dir() && fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_some())
    }
}

/// The digest as one path component: `sha256:0f…` becomes `sha256-0f…`.
fn flattened(digest: &OciDigest) -> String {
    digest.as_str().replace(':', "-")
}

/// The temporary name a transfer writes before publishing `published`.
fn partial_beside(published: &Path) -> PathBuf {
    let mut name = file_name_of(published);
    name.push_str(PARTIAL);
    name.push_str(&std::process::id().to_string());
    published.with_file_name(name)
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

    fn digest_of(bytes: &[u8]) -> OciDigest {
        OciDigest::parse(&sha256_of(bytes)).expect("a sha256 digest is a well-formed OciDigest")
    }

    fn cache() -> (tempfile::TempDir, BlobCache) {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let cache = BlobCache::open(directory.path().join("oci"));
        (directory, cache)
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
            !stored
                .with_file_name(file_name_of(&stored) + PARTIAL)
                .exists(),
            "publishing leaves no temporary behind"
        );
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
    /// system's own refusal rather than as a silent miss.
    #[test]
    fn an_unwritable_cache_refuses_to_store() {
        let (directory, _) = cache();
        let root = directory.path().join("readonly");
        fs::create_dir_all(&root).expect("a directory");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o555))
            .expect("the directory is ours");
        let cache = BlobCache::open(root.clone());

        let digest = digest_of(b"layer bytes");
        assert!(cache.store(&digest, b"layer bytes").is_err());
        assert!(cache.staging(&digest).is_err());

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

    /// Two executors materializing the same manifest converge: the second
    /// discards its own copy rather than failing, because the content is named
    /// by the manifest that produced it and cannot differ.
    #[test]
    fn a_second_materialization_of_one_manifest_converges_rather_than_failing() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");

        let first = cache.staging(&digest).expect("a writable cache");
        fs::write(first.join("bin"), b"userspace").expect("writable");
        let published = cache.publish(&first, &digest).expect("a writable cache");

        let second = cache.staging(&digest).expect("a writable cache");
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
    }

    /// Residue under a name a new transfer is about to use is removed rather
    /// than merged into: process ids are reused, so `.partial.<pid>` narrows
    /// the collision without eliminating it.
    #[test]
    fn staging_discards_residue_left_under_the_same_temporary_name() {
        let (_directory, cache) = cache();
        let digest = digest_of(b"a manifest");

        let first = cache.staging(&digest).expect("a writable cache");
        fs::write(first.join("stale"), b"from a dead process").expect("writable");

        let second = cache.staging(&digest).expect("a writable cache");
        assert_eq!(first, second, "the same process reaches the same name");
        assert!(
            !second.join("stale").exists(),
            "a new transfer starts from nothing, never from residue"
        );
    }

    /// The spike found the tooling never reclaims a killed transfer's residue
    /// (§6.2). GIWRI does, at provider startup, and never fails for having
    /// been unable to.
    #[test]
    fn opening_a_cache_sweeps_the_residue_of_killed_transfers() {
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

        // Exactly the two shapes the spike observed: a partial blob file, and
        // a partial tree, both from process ids that are no longer ours.
        let stray_blob = cache.root.join(BLOBS).join("sha256-0f.partial.999999");
        let stray_root = cache.root.join(ROOTS).join("sha256-0f.partial.999998");
        fs::write(&stray_blob, b"2604410 of 3846391 bytes").expect("writable");
        fs::create_dir_all(stray_root.join("nested")).expect("writable");

        let reopened = BlobCache::open(directory.path().join("oci"));

        assert!(
            !stray_blob.exists(),
            "a killed transfer's file residue is reclaimed"
        );
        assert!(!stray_root.exists(), "and so is its tree residue");
        assert_eq!(
            reopened.held(&digest),
            Some(kept_blob),
            "a complete entry is content, not residue"
        );
        assert!(kept_root.is_dir(), "and so is a published root filesystem");
    }

    /// Sweeping is opportunistic: a cache root it cannot read is not a reason
    /// to refuse to start.
    #[test]
    fn a_cache_that_cannot_be_swept_still_opens() {
        let (directory, _) = cache();
        let root = directory.path().join("unsweepable");
        fs::create_dir_all(root.join(BLOBS)).expect("a directory");
        fs::write(root.join(BLOBS).join("stray.partial.1"), b"residue").expect("writable");
        fs::set_permissions(root.join(BLOBS), fs::Permissions::from_mode(0o000))
            .expect("the directory is ours");

        let cache = BlobCache::open(root.clone());
        assert_eq!(cache.held(&digest_of(b"anything")), None);

        fs::set_permissions(root.join(BLOBS), fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// The two small shapes this module states about names, stated directly.
    #[test]
    fn a_digest_is_one_path_component_and_a_partial_sits_beside_it() {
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
        assert!(file_name_of(&partial).starts_with("sha256-0f.partial."));

        assert_eq!(file_name_of(Path::new("/")), String::new());
        assert_eq!(
            sha256_of(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "the empty digest, spelled as an OCI descriptor spells it"
        );
    }
}
