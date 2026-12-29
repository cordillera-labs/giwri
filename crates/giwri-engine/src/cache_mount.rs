//! Reusable cache mounts: named, persistent directories beneath
//! `.giwri/cache/<name>`, outside the CAS, that a Summon sees as a private
//! copy-on-write view and that are republished as a new generation when the
//! Summon exits normally.
//!
//! # Layout
//!
//! ```text
//! .giwri/cache/<name>/
//!     current             symlink naming the generation new Wakings mount
//!     gen-<uuid>/         an immutable generation, files shared by hardlink
//!     waking-<uuid>/      one Waking's overlay layers: upper/ and work/
//!     swap-<uuid>         a publisher's replacement for `current`, briefly
//!     trash/              what is being deleted
//! ```
//!
//! # Locks
//!
//! Every lock is `flock` on a directory's own inode, never on a lock file, so
//! it moves with the directory into the trash and adds nothing to a
//! generation a payload mounts. A claimed generation is held shared for as
//! long as the claim lives; a Waking directory is held exclusive by its
//! Waking. Prune takes an exclusive lock without waiting and skips whatever it
//! cannot take, so a generation somebody mounts, a generation a publisher is
//! building from, and a live Waking's layers are never deleted. A process
//! that dies releases its locks with its descriptors, so "nobody holds it"
//! means "nobody alive is using it".
//!
//! # Validity is the tool's
//!
//! GIWRI never decides whether a cache's contents are right for a Waking.
//! The consuming tool owns that; GIWRI owns only that a generation is never
//! changed once published, that `current` always names a complete one, and
//! that a Waking which did not end normally publishes nothing.

use crate::exec_records::{UnpublishedCache, UnpublishedReason};
use giwri_domain::{CacheGenerationId, WakingId};
use giwri_grammar::CacheName;
use giwri_threshold::anchored_walk::{Directory, Exchanged, Usage};
use posix::fcntl::{Flock, FlockArg, OFlag};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{
    FileTypeExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::path::{Path, PathBuf};
use std::str::FromStr as _;

/// The directory beneath the engine-private root every cache lives in.
pub(crate) const CACHE_DIRECTORY: &str = "cache";
/// The symlink naming a cache's current generation.
pub(crate) const CURRENT: &str = "current";
/// What every generation directory's name starts with.
pub(crate) const GENERATION_PREFIX: &str = "gen-";
/// What every Waking directory's name starts with.
pub(crate) const WAKING_PREFIX: &str = "waking-";
/// What a publisher's replacement `current` is named before the swap.
const SWAP_PREFIX: &str = "swap-";
/// Where a cache's entries go to be deleted.
pub(crate) const TRASH: &str = "trash";
/// A Waking directory's overlay upper layer.
pub(crate) const UPPER: &str = "upper";
/// A Waking directory's overlay work directory.
pub(crate) const WORK: &str = "work";

/// The two namespaces overlayfs keeps its own control attributes in:
/// `user.` under `userxattr`, which is how GIWRI mounts, and `trusted.`
/// otherwise.
const CONTROL_PREFIXES: [&str; 2] = ["user.overlay.", "trusted.overlay."];

/// The points of a claim and a publish where an interleaving is decided,
/// named so a test can drive one deterministically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CachePoint {
    /// `current` was read.
    CurrentRead,
    /// The generation `current` named was opened and is about to be locked.
    GenerationOpened,
    /// A Waking directory was made and is about to be locked.
    WakingDirectoryMade,
    /// A clear removed `current` and has yet to list the generations.
    CurrentRemoved,
    /// A clear listed the generations and has yet to open them.
    GenerationsListed,
    /// A generation was built and stands at its final name.
    GenerationBuilt,
    /// A swap found no `current` to exchange with, and is about to take
    /// the name.
    CurrentAbsent,
    /// Everything the generation holds is durable.
    FilesystemSynced,
    /// `current` names the new generation.
    Swapped,
    /// The swap itself is durable.
    DirectorySynced,
}

/// What a test installs to run at every [`CachePoint`].
#[cfg(test)]
type CacheHook = Box<dyn FnMut(CachePoint)>;

#[cfg(test)]
thread_local! {
    /// Called at every [`CachePoint`] this thread reaches. The hook is taken
    /// out while it runs, so the store calls it makes see none.
    pub(crate) static CACHE_HOOK: std::cell::RefCell<Option<CacheHook>> =
        const { std::cell::RefCell::new(None) };
}

fn reached(point: CachePoint) {
    #[cfg(test)]
    {
        if let Some(mut hook) = CACHE_HOOK.with(|slot| slot.borrow_mut().take()) {
            hook(point);
            CACHE_HOOK.with(|slot| {
                slot.borrow_mut().get_or_insert(hook);
            });
        }
    }
    #[cfg(not(test))]
    let _ = point;
}

/// What became of one Waking's writes to one cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheOutcome {
    /// They are the cache's new current generation.
    Published {
        /// The generation they became.
        generation: CacheGenerationId,
    },
    /// The Waking did not end normally, and they were thrown away.
    Discarded(String),
    /// They could not be replayed into a generation — an entry no generation
    /// may hold, or a filesystem refusal — and were thrown away.
    Miss(String),
    /// The Waking ran against an empty private cache that is never
    /// published: no overlay could be mounted, or no sandbox was there to
    /// mount one.
    Fallback(String),
}

impl fmt::Display for CacheOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Published { generation } => write!(f, "published generation {generation}"),
            Self::Discarded(detail) => write!(f, "{}: {detail}", UnpublishedReason::Discarded),
            Self::Miss(detail) => write!(f, "{}: {detail}", UnpublishedReason::Miss),
            Self::Fallback(detail) => write!(f, "{}: {detail}", UnpublishedReason::Fallback),
        }
    }
}

/// What one Waking's cache binding came to: which cache, which generation
/// it mounted — none when it ran against an empty fallback — and what
/// became of its writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheReport {
    name: CacheName,
    mounted: Option<CacheGenerationId>,
    outcome: CacheOutcome,
}

impl CacheReport {
    pub(crate) const fn new(
        name: CacheName,
        mounted: Option<CacheGenerationId>,
        outcome: CacheOutcome,
    ) -> Self {
        Self {
            name,
            mounted,
            outcome,
        }
    }

    #[must_use]
    pub const fn name(&self) -> &CacheName {
        &self.name
    }

    /// The generation the Waking mounted.
    #[must_use]
    pub const fn mounted(&self) -> Option<CacheGenerationId> {
        self.mounted
    }

    #[must_use]
    pub const fn outcome(&self) -> &CacheOutcome {
        &self.outcome
    }

    /// What the attempt's `WakingResult` states of this cache: nothing when
    /// it published, which is the ordinary case.
    #[must_use]
    pub fn unpublished(&self) -> Option<UnpublishedCache> {
        let (reason, detail) = match &self.outcome {
            CacheOutcome::Published { .. } => return None,
            CacheOutcome::Discarded(detail) => (UnpublishedReason::Discarded, detail),
            CacheOutcome::Miss(detail) => (UnpublishedReason::Miss, detail),
            CacheOutcome::Fallback(detail) => (UnpublishedReason::Fallback, detail),
        };
        Some(UnpublishedCache::new(
            self.name.clone(),
            reason,
            detail.clone(),
        ))
    }
}

impl fmt::Display for CacheReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cache '{}': {}", self.name, self.outcome)
    }
}

/// What `clear` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClearOutcome {
    /// `current` was removed and every generation nobody holds deleted.
    Cleared,
    /// There was no such cache.
    Absent,
    /// Something stands at the cache's name that is not a cache.
    Malformed(String),
}

/// One cache as `list` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheSummary {
    name: CacheName,
    generations: usize,
    bytes: u64,
    in_use: bool,
}

impl CacheSummary {
    #[must_use]
    pub const fn name(&self) -> &CacheName {
        &self.name
    }

    /// How many generations stand in the cache, current among them.
    #[must_use]
    pub const fn generations(&self) -> usize {
        self.generations
    }

    /// The storage the whole cache allocates, a shared file counted once and
    /// the contents of a directory closed to this process not at all.
    #[must_use]
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Whether a live Waking holds the cache.
    #[must_use]
    pub const fn in_use(&self) -> bool {
        self.in_use
    }
}

/// One entry beneath `.giwri/cache/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheEntry {
    Cache(CacheSummary),
    /// Something that is not a cache: neither a valid one nor a crash.
    Malformed {
        name: String,
        reason: String,
    },
}

/// What `prune` removed, and what it left alone as not a cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PruneReport {
    removed: usize,
    malformed: Vec<String>,
}

impl PruneReport {
    /// Generations and abandoned Waking directories removed.
    #[must_use]
    pub const fn removed(&self) -> usize {
        self.removed
    }

    /// Entries skipped because they are not caches.
    #[must_use]
    pub fn malformed(&self) -> &[String] {
        &self.malformed
    }
}

/// The project's reusable caches, beneath one engine-private root.
#[derive(Debug, Clone)]
pub struct CacheStore {
    root: PathBuf,
}

/// The generation `current` names, as one resolution found it.
enum Resolved {
    /// There is no `current`.
    Absent,
    /// `current` names nothing that stands.
    Missing,
    /// `current` names this generation, now held shared.
    Held(CacheGenerationId, Flock<File>),
}

impl CacheStore {
    /// The caches beneath `engine_root`, the project's `.giwri`.
    #[must_use]
    pub fn beneath(engine_root: &Path) -> Self {
        Self {
            root: engine_root.join(CACHE_DIRECTORY),
        }
    }

    /// Claims `name` for `waking`: holds the generation it mounts and makes
    /// the Waking's private overlay layers.
    ///
    /// A cache with no `current`, or one naming a generation that no longer
    /// stands, gets a new empty generation.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of any step.
    pub fn claim(&self, name: &CacheName, waking: WakingId) -> io::Result<CacheClaim> {
        let cache = self.root.join(name.as_str());
        fs::create_dir_all(cache.join(TRASH))?;
        let (directory, waking_lock) = waking_directory(&cache, waking)?;
        fs::create_dir(directory.join(UPPER))?;
        fs::create_dir(directory.join(WORK))?;
        let (generation, generation_lock) = match resolve(&cache)? {
            Resolved::Held(generation, lock) => (generation, lock),
            Resolved::Absent | Resolved::Missing => {
                let (generation, lock) = build(&cache, &directory, |_| Ok(()))?;
                install(&cache, generation)?;
                (generation, lock)
            }
        };
        // The merged root is the upper root, so it starts as the
        // generation's root: an untouched root republishes unchanged.
        let lower = cache.join(generation_name(generation));
        let mode = fs::metadata(&lower)?.mode() & 0o7777;
        fs::set_permissions(directory.join(UPPER), fs::Permissions::from_mode(mode))?;
        copy_attributes(&lower, &directory.join(UPPER))?;
        Ok(CacheClaim {
            lower: exported(&lower)?,
            trashed: cache.join(TRASH).join(format!("{WAKING_PREFIX}{waking}")),
            upper: exported(&directory.join(UPPER))?,
            work: exported(&directory.join(WORK))?,
            cache,
            name: name.clone(),
            generation,
            directory,
            generation_lock,
            _waking_lock: waking_lock,
        })
    }

    /// Every entry beneath `.giwri/cache/`, in name order. A project with
    /// none lists none, and creates nothing.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal to read the cache root or a
    /// cache in it.
    pub fn list(&self) -> io::Result<Vec<CacheEntry>> {
        let mut entries = Vec::new();
        for name in self.names()? {
            entries.push(match self.inspect(&name)? {
                Err(reason) => CacheEntry::Malformed {
                    name: name.to_string_lossy().into_owned(),
                    reason,
                },
                Ok((cache, path)) => CacheEntry::Cache(summarize(cache, &path)?),
            });
        }
        Ok(entries)
    }

    /// Removes every generation that is neither current nor held, and every
    /// Waking directory no live Waking holds, from `name` or from every cache.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of any step.
    pub fn prune(&self, name: Option<&CacheName>) -> io::Result<PruneReport> {
        let mut report = PruneReport::default();
        for entry in self.names()? {
            if name.is_some_and(|name| OsStr::new(name.as_str()) != entry) {
                continue;
            }
            match self.inspect(&entry)? {
                Err(_) => report.malformed.push(entry.to_string_lossy().into_owned()),
                Ok((_, path)) => report.removed += prune_cache(&path)?,
            }
        }
        Ok(report)
    }

    /// Removes `current` and deletes, through the trash, every generation
    /// of `name` nobody holds, so the next claim starts empty. A generation
    /// a Waking mounts or a publisher is building stays where it is until
    /// prune finds it released.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of any step.
    pub fn clear(&self, name: &CacheName) -> io::Result<ClearOutcome> {
        let cache = self.root.join(name.as_str());
        if unless_absent(fs::symlink_metadata(&cache))?.is_none() {
            return Ok(ClearOutcome::Absent);
        }
        if let Err(reason) = self.inspect(OsStr::new(name.as_str()))? {
            return Ok(ClearOutcome::Malformed(reason));
        }
        let trash = cache.join(TRASH);
        fs::create_dir_all(&trash)?;
        absent_ok(fs::remove_file(cache.join(CURRENT)))?;
        reached(CachePoint::CurrentRemoved);
        // A held generation stays where it is and prune removes it once it is
        // released. A publisher that swaps after the removal installs a live
        // generation, which is only a newer write: `current` is read again
        // under each generation's exclusive lock, as prune reads it, and the
        // generation it names is kept.
        let generations: Vec<OsString> = entry_names(&cache)?
            .into_iter()
            .filter(|entry| starts_with(entry, GENERATION_PREFIX))
            .collect();
        reached(CachePoint::GenerationsListed);
        for entry in generations {
            // Gone to a concurrent prune is nothing to clear; any other
            // refusal to open it is the clear's own failure.
            let Some(file) = unless_absent(open_directory(&cache.join(&entry)))? else {
                continue;
            };
            let Some(_held) = lock(file, FlockArg::LockExclusiveNonblock)? else {
                continue;
            };
            if read_current(&cache)?.as_deref() != Some(entry.as_os_str()) {
                fs::rename(cache.join(&entry), trash.join(&entry))?;
            }
        }
        sweep_trash(&trash)?;
        Ok(ClearOutcome::Cleared)
    }

    /// The names beneath the cache root, sorted; none when there is no root.
    fn names(&self) -> io::Result<Vec<OsString>> {
        Ok(unless_absent(entry_names(&self.root))?.unwrap_or_default())
    }

    /// The cache at `name`, or why what stands there is not one.
    fn inspect(&self, name: &OsStr) -> io::Result<Result<(CacheName, PathBuf), String>> {
        let Some(cache) = name.to_str().and_then(|name| CacheName::new(name).ok()) else {
            return Ok(Err("not a cache name".to_owned()));
        };
        let path = self.root.join(name);
        if !fs::symlink_metadata(&path)?.is_dir() {
            return Ok(Err("not a directory".to_owned()));
        }
        for entry in entry_names(&path)? {
            let known = entry == CURRENT
                || entry == TRASH
                || [GENERATION_PREFIX, WAKING_PREFIX, SWAP_PREFIX]
                    .iter()
                    .any(|prefix| identified(&entry, prefix));
            if !known {
                return Ok(Err(format!(
                    "unexpected entry '{}'",
                    entry.to_string_lossy()
                )));
            }
        }
        Ok(Ok((cache, path)))
    }
}

/// One Waking's hold on one cache: the generation it mounts, and its own
/// overlay layers.
///
/// Dropping a claim releases its locks and nothing else, exactly as a
/// crash would: the Waking directory is left for `prune`.
#[derive(Debug)]
pub struct CacheClaim {
    cache: PathBuf,
    name: CacheName,
    generation: CacheGenerationId,
    /// The three layers by the kernel's own names for them, because the
    /// separately executed helper mounts them and `cache` may run through
    /// this process's descriptor table.
    lower: PathBuf,
    upper: PathBuf,
    work: PathBuf,
    directory: PathBuf,
    /// Where the Waking directory goes when the claim is released.
    trashed: PathBuf,
    generation_lock: Flock<File>,
    _waking_lock: Flock<File>,
}

impl CacheClaim {
    #[must_use]
    pub const fn name(&self) -> &CacheName {
        &self.name
    }

    /// The generation this claim mounts.
    #[must_use]
    pub const fn generation(&self) -> CacheGenerationId {
        self.generation
    }

    /// The generation's directory, the overlay's lower layer.
    #[must_use]
    pub fn lower(&self) -> &Path {
        &self.lower
    }

    /// This Waking's private write layer.
    #[must_use]
    pub fn upper(&self) -> &Path {
        &self.upper
    }

    /// The overlay's work directory, beside the upper layer.
    #[must_use]
    pub fn work(&self) -> &Path {
        &self.work
    }

    /// The held generation's directory, proved still to be the one held.
    ///
    /// # Errors
    ///
    /// Returns `NotFound` when something removed it behind the cache's back.
    pub fn held_lower(&self) -> io::Result<PathBuf> {
        if still_at(&self.generation_lock, &self.lower) {
            return Ok(self.lower.clone());
        }
        Err(io::ErrorKind::NotFound.into())
    }

    /// Replays this Waking's upper layer onto a copy of the newest current
    /// generation and makes that the cache's current one.
    #[must_use]
    pub fn publish(self) -> CacheOutcome {
        let outcome = match self.replayed() {
            Ok(Ok(generation)) => CacheOutcome::Published { generation },
            Ok(Err(reason)) => CacheOutcome::Miss(reason),
            Err(error) => CacheOutcome::Miss(format!("the generation could not be built: {error}")),
        };
        self.release();
        outcome
    }

    /// Throws this Waking's writes away, for `reason`.
    #[must_use]
    pub fn discard(self, reason: &str) -> CacheOutcome {
        self.release();
        CacheOutcome::Discarded(reason.to_owned())
    }

    /// Throws this Waking's writes away because it ran against an empty
    /// private cache instead, for `reason`.
    #[must_use]
    pub fn fall_back(self, reason: &str) -> CacheOutcome {
        self.release();
        CacheOutcome::Fallback(reason.to_owned())
    }

    /// The new generation, or why the upper layer cannot become one.
    fn replayed(&self) -> io::Result<Result<CacheGenerationId, String>> {
        let upper = self.directory.join(UPPER);
        if let Err(reason) = admissible(&upper)? {
            return Ok(Err(reason));
        }
        let base = resolve(&self.cache)?;
        let (generation, _held) = build(&self.cache, &self.directory, |staging| {
            let mut modes = BTreeMap::new();
            if let Resolved::Held(base, _) = &base {
                let base = self.cache.join(generation_name(*base));
                linked_copy(&base, staging, &mut modes)?;
            }
            replay(&upper, staging, &mut modes)?;
            // The root is replayed too: its mode and ordinary attributes are
            // the merged root's, and only its children are entries.
            modes.insert(staging.to_path_buf(), fs::metadata(&upper)?.mode() & 0o7777);
            copy_attributes(&upper, staging)?;
            // Children before parents, so no directory is sealed while
            // something beneath it still needs its mode set.
            for (path, mode) in modes.iter().rev() {
                fs::set_permissions(path, fs::Permissions::from_mode(*mode))?;
            }
            Ok(())
        })?;
        install(&self.cache, generation)?;
        Ok(Ok(generation))
    }

    /// Moves the Waking directory into the trash and deletes it. Whatever a
    /// failure leaves is an unlocked Waking directory, which prune removes.
    fn release(self) {
        if fs::rename(&self.directory, &self.trashed).is_ok() {
            drop(remove_tree(&self.trashed));
        }
    }
}

/// `gen-<id>`.
fn generation_name(generation: CacheGenerationId) -> String {
    format!("{GENERATION_PREFIX}{generation}")
}

/// Whether `name` is `prefix` followed by a `UUIDv7`.
fn identified(name: &OsStr, prefix: &str) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(prefix))
        .is_some_and(|id| CacheGenerationId::from_str(id).is_ok())
}

fn starts_with(name: &OsStr, prefix: &str) -> bool {
    name.to_str().is_some_and(|name| name.starts_with(prefix))
}

/// Every name in `directory`, sorted.
fn entry_names(directory: &Path) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        names.push(entry?.file_name());
    }
    names.sort();
    Ok(names)
}

/// `result`, with an absent path counted as done.
fn absent_ok(result: io::Result<()>) -> io::Result<()> {
    unless_absent(result).map(drop)
}

/// The directory at `path`, opened without following a link there.
fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags((OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW).bits())
        .open(path)
}

/// The kernel's own name for the directory at `path`, for another program.
fn exported(path: &Path) -> io::Result<PathBuf> {
    Directory::open(path)?.exported_path()
}

/// `file` locked as `how` asks: `None` when a non-blocking lock is
/// contended.
fn lock(file: File, how: FlockArg) -> io::Result<Option<Flock<File>>> {
    unless_kind(io::ErrorKind::WouldBlock, lock_waiting(file, how))
}

/// `result`'s value, or `None` when what it reached for is not there.
fn unless_absent<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    unless_kind(io::ErrorKind::NotFound, result)
}

/// `result`'s value, or `None` when it failed with `kind`.
fn unless_kind<T>(kind: io::ErrorKind, result: io::Result<T>) -> io::Result<Option<T>> {
    if result.as_ref().is_err_and(|error| error.kind() == kind) {
        return Ok(None);
    }
    result.map(Some)
}

/// `file` locked as `how` asks, waiting for it unless `how` is a
/// non-blocking lock, which fails with [`io::ErrorKind::WouldBlock`].
fn lock_waiting(file: File, how: FlockArg) -> io::Result<Flock<File>> {
    Flock::lock(file, how).map_err(errno_of)
}

/// The refusal of a lock, without the file it gives back.
fn errno_of((_, errno): (File, posix::errno::Errno)) -> io::Error {
    errno.into()
}

/// Whether `held` is still the directory standing at `path`.
fn still_at(held: &File, path: &Path) -> bool {
    match (held.metadata(), fs::symlink_metadata(path)) {
        (Ok(held), Ok(standing)) => held.dev() == standing.dev() && held.ino() == standing.ino(),
        _ => false,
    }
}

/// The generation `current` names, or `None` with no `current`.
fn read_current(cache: &Path) -> io::Result<Option<OsString>> {
    let read = fs::read_link(cache.join(CURRENT));
    // Something that is not a link stands at `current`: it names no
    // generation, and the next swap replaces it.
    if read
        .as_ref()
        .is_err_and(|error| error.kind() == io::ErrorKind::InvalidInput)
    {
        return Ok(Some(OsString::new()));
    }
    Ok(unless_absent(read)?.map(PathBuf::into_os_string))
}

/// The generation `current` names, held shared.
///
/// A generation read from `current` can be pruned before it is locked — a
/// publisher swapped `current` away from it in between — so the hold is
/// proved after it is taken, and the read repeated if it no longer stands.
fn resolve(cache: &Path) -> io::Result<Resolved> {
    loop {
        let read = read_current(cache)?;
        reached(CachePoint::CurrentRead);
        let Some(target) = read else {
            return Ok(Resolved::Absent);
        };
        let Some(generation) = target
            .to_str()
            .and_then(|target| target.strip_prefix(GENERATION_PREFIX))
            .and_then(|id| CacheGenerationId::from_str(id).ok())
        else {
            return Ok(Resolved::Missing);
        };
        let path = cache.join(&target);
        let Some(file) = unless_absent(open_directory(&path))? else {
            // Gone because `current` moved on, or gone while `current` still
            // names it: only the second is a cache with nothing in it.
            if read_current(cache)?.as_ref() == Some(&target) {
                return Ok(Resolved::Missing);
            }
            continue;
        };
        reached(CachePoint::GenerationOpened);
        let held = lock_waiting(file, FlockArg::LockShared)?;
        if still_at(&held, &path) {
            return Ok(Resolved::Held(generation, held));
        }
    }
}

/// Makes this Waking's directory in `cache`, held exclusive.
fn waking_directory(cache: &Path, waking: WakingId) -> io::Result<(PathBuf, Flock<File>)> {
    let path = cache.join(format!("{WAKING_PREFIX}{waking}"));
    loop {
        fs::create_dir(&path)?;
        let opened = open_directory(&path)?;
        reached(CachePoint::WakingDirectoryMade);
        let held = lock_waiting(opened, FlockArg::LockExclusive)?;
        // A prune that took the lock between the creation and this one
        // removed the directory; the Waking makes another.
        if still_at(&held, &path) {
            return Ok((path, held));
        }
    }
}

/// Builds a new generation inside the Waking directory, through `fill`,
/// and moves it to its name in `cache`, held shared all the while.
fn build(
    cache: &Path,
    waking: &Path,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<(CacheGenerationId, Flock<File>)> {
    let generation = CacheGenerationId::generate();
    let name = generation_name(generation);
    let staging = waking.join(&name);
    fs::create_dir(&staging)?;
    let held = lock_waiting(open_directory(&staging)?, FlockArg::LockShared)?;
    fill(&staging)?;
    fs::rename(&staging, cache.join(&name))?;
    reached(CachePoint::GenerationBuilt);
    Ok((generation, held))
}

/// Makes `current` name `generation`, whatever it named before: the last
/// writer wins.
fn swap(cache: &Path, generation: CacheGenerationId) -> io::Result<()> {
    let directory = Directory::open(cache)?;
    let replacement = OsString::from(format!("{SWAP_PREFIX}{}", CacheGenerationId::generate()));
    directory.create_symlink(&replacement, generation_name(generation).as_bytes())?;
    loop {
        let exchanged = directory.exchange_within(&replacement, OsStr::new(CURRENT));
        if exchanged
            .as_ref()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            // No `current` yet: take the name, unless another Waking took
            // it first, in which case exchange with what it put there.
            reached(CachePoint::CurrentAbsent);
            let renamed = directory.rename_within(&replacement, OsStr::new(CURRENT));
            if renamed
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists)
            {
                continue;
            }
            renamed?;
            break;
        }
        // A filesystem without an atomic exchange cannot keep `current`
        // naming a complete generation at every instant, so it publishes
        // nothing rather than something weaker.
        let performed = exchanged? == Exchanged::Performed;
        performed.then_some(()).ok_or(io::ErrorKind::Unsupported)?;
        directory.remove(&replacement, false)?;
        break;
    }
    reached(CachePoint::Swapped);
    Ok(())
}

/// Makes the built `generation` current, durably: everything it holds is
/// synced before the swap, and the swap itself after.
fn install(cache: &Path, generation: CacheGenerationId) -> io::Result<()> {
    sync_filesystem(cache)?;
    reached(CachePoint::FilesystemSynced);
    swap(cache, generation)?;
    File::open(cache)?.sync_all()?;
    reached(CachePoint::DirectorySynced);
    Ok(())
}

/// Makes everything written to the filesystem holding `cache` durable.
fn sync_filesystem(cache: &Path) -> io::Result<()> {
    Ok(posix::unistd::syncfs(File::open(cache)?)?)
}

/// Whether every entry beneath `upper` can be replayed into a generation,
/// or the reason one cannot.
///
/// A redirect or a metacopy stub would make the upper layer mean something
/// only overlayfs can read; anything but a directory, a file, a link or a
/// whiteout is nothing a cache needs and nothing a generation keeps.
fn admissible(upper: &Path) -> io::Result<Result<(), String>> {
    let mut pending = vec![upper.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let path = entry?.path();
            let metadata = fs::symlink_metadata(&path)?;
            let kind = metadata.file_type();
            if !kind.is_symlink() {
                for attribute in xattr::list(&path)? {
                    let attribute = attribute.to_string_lossy();
                    if CONTROL_PREFIXES.iter().any(|prefix| {
                        ["redirect", "metacopy"]
                            .iter()
                            .any(|control| attribute == format!("{prefix}{control}"))
                    }) {
                        return Ok(Err(format!(
                            "{} carries {attribute}, which only overlayfs can read",
                            path.display()
                        )));
                    }
                }
            }
            if kind.is_dir() {
                pending.push(path);
            } else if !(kind.is_file() || kind.is_symlink() || is_device_erasure(&metadata)) {
                return Ok(Err(format!(
                    "{} is neither a file, a directory, a link, nor a whiteout",
                    path.display()
                )));
            }
        }
    }
    Ok(Ok(()))
}

fn is_device_erasure(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_char_device() && metadata.rdev() == 0
}

/// Whether `path` is a whiteout in either of overlayfs's forms.
fn is_erasure(path: &Path, metadata: &fs::Metadata) -> io::Result<bool> {
    if is_device_erasure(metadata) {
        return Ok(true);
    }
    if !metadata.is_file() || metadata.len() != 0 {
        return Ok(false);
    }
    has_control(path, "whiteout")
}

/// Whether `path` carries the overlay control attribute `control`.
fn has_control(path: &Path, control: &str) -> io::Result<bool> {
    for prefix in CONTROL_PREFIXES {
        if xattr::get(path, format!("{prefix}{control}"))?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the directory `path` is opaque: `y` hides everything beneath it
/// in the lower layer, and `x` marks only that it once was merged.
fn is_opaque(path: &Path) -> io::Result<bool> {
    for prefix in CONTROL_PREFIXES {
        if xattr::get(path, format!("{prefix}opaque"))?.as_deref() == Some(b"y") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every attribute of `path` that is not overlayfs's own.
fn ordinary_attributes(path: &Path) -> io::Result<Vec<OsString>> {
    Ok(xattr::list(path)?
        .filter(|name| {
            let name = name.to_string_lossy();
            !CONTROL_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
        .collect())
}

/// Copies `from`'s ordinary attributes onto the directory `to`.
fn copy_attributes(from: &Path, to: &Path) -> io::Result<()> {
    for name in ordinary_attributes(from)? {
        // An attribute removed since the listing has nothing to copy.
        xattr::get(from, &name)?.map_or(Ok(()), |value| xattr::set(to, &name, &value))?;
    }
    Ok(())
}

/// Removes overlayfs's attributes from the upper-layer file `path`, whose
/// inode the new generation takes over.
fn strip_control(path: &Path) -> io::Result<()> {
    for name in xattr::list(path)? {
        let spelled = name.to_string_lossy();
        if CONTROL_PREFIXES
            .iter()
            .any(|prefix| spelled.starts_with(prefix))
        {
            xattr::remove(path, &name)?;
        }
    }
    Ok(())
}

/// A directory `to` made for building: private until its final mode,
/// recorded in `modes`, is applied once the build is done.
fn build_directory(to: &Path, mode: u32, modes: &mut BTreeMap<PathBuf, u32>) -> io::Result<()> {
    fs::create_dir(to)?;
    fs::set_permissions(to, fs::Permissions::from_mode(0o700))?;
    modes.insert(to.to_path_buf(), mode & 0o7777);
    Ok(())
}

/// Copies the generation `from` into `to`, every file a hardlink to the
/// one it already shares, so nothing is written through an earlier
/// generation's inode.
fn linked_copy(from: &Path, to: &Path, modes: &mut BTreeMap<PathBuf, u32>) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source)?;
        if metadata.is_dir() {
            build_directory(&target, metadata.mode(), modes)?;
            copy_attributes(&source, &target)?;
            linked_copy(&source, &target, modes)?;
        } else if metadata.file_type().is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(&source)?, &target)?;
        } else {
            fs::hard_link(&source, &target)?;
        }
    }
    Ok(())
}

/// Removes whatever stands at `path`, if anything.
fn remove_existing(path: &Path) -> io::Result<()> {
    let Some(metadata) = unless_absent(fs::symlink_metadata(path))? else {
        return Ok(());
    };
    if metadata.is_dir() {
        remove_tree(path)
    } else {
        fs::remove_file(path)
    }
}

/// Removes whatever stands at `path` in a generation being built, and
/// forgets the final mode of every directory that was beneath it — a mode
/// left recorded would be applied to whatever now stands at that name,
/// which may be a file sharing an earlier generation's inode.
fn displace(path: &Path, modes: &mut BTreeMap<PathBuf, u32>) -> io::Result<()> {
    modes.retain(|recorded, _| !recorded.starts_with(path));
    remove_existing(path)
}

/// Replays the upper layer `upper` onto `target`, the way overlayfs would
/// have presented the two merged.
fn replay(upper: &Path, target: &Path, modes: &mut BTreeMap<PathBuf, u32>) -> io::Result<()> {
    for entry in fs::read_dir(upper)? {
        let entry = entry?;
        let source = entry.path();
        let destination = target.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source)?;
        if is_erasure(&source, &metadata)? {
            displace(&destination, modes)?;
        } else if metadata.is_dir() {
            let merges = fs::symlink_metadata(&destination).is_ok_and(|found| found.is_dir())
                && !is_opaque(&source)?;
            if merges {
                for name in ordinary_attributes(&destination)? {
                    xattr::remove(&destination, &name)?;
                }
                modes.insert(destination.clone(), metadata.mode() & 0o7777);
            } else {
                displace(&destination, modes)?;
                build_directory(&destination, metadata.mode(), modes)?;
            }
            copy_attributes(&source, &destination)?;
            replay(&source, &destination, modes)?;
        } else if metadata.file_type().is_symlink() {
            displace(&destination, modes)?;
            std::os::unix::fs::symlink(fs::read_link(&source)?, &destination)?;
        } else {
            displace(&destination, modes)?;
            strip_control(&source)?;
            fs::hard_link(&source, &destination)?;
        }
    }
    Ok(())
}

/// Removes the tree at `path`, first giving its owner back every directory
/// a tool or overlayfs sealed — `work/work` is left at mode 000. Only
/// directories are touched: a file's inode may be shared with a generation
/// that is still current.
fn remove_tree(path: &Path) -> io::Result<()> {
    fn unseal(directory: &Path) -> io::Result<()> {
        let mode = fs::symlink_metadata(directory)?.mode();
        if mode & 0o700 != 0o700 {
            let opened = (mode | 0o700) & 0o7777;
            fs::set_permissions(directory, fs::Permissions::from_mode(opened))?;
        }
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                unseal(&entry.path())?;
            }
        }
        Ok(())
    }
    unseal(path)?;
    fs::remove_dir_all(path)
}

/// Deletes everything in `trash` nobody holds.
fn sweep_trash(trash: &Path) -> io::Result<()> {
    for name in entry_names(trash)? {
        let path = trash.join(&name);
        if !fs::symlink_metadata(&path)?.is_dir() {
            fs::remove_file(&path)?;
            continue;
        }
        if let Some(_held) = lock(open_directory(&path)?, FlockArg::LockExclusiveNonblock)? {
            remove_tree(&path)?;
        }
    }
    Ok(())
}

/// Prunes one cache: every generation that is neither current nor held,
/// and every Waking directory no live Waking holds. Returns how many.
fn prune_cache(cache: &Path) -> io::Result<usize> {
    let trash = cache.join(TRASH);
    fs::create_dir_all(&trash)?;
    let mut removed = 0;
    // An entry that cannot be opened — gone to a concurrent prune, or one
    // this process may not read — is never deleted: what cannot be locked
    // cannot be proved unused.
    let candidates = entry_names(cache)?.into_iter().filter_map(|name| {
        let removable = starts_with(&name, GENERATION_PREFIX) || starts_with(&name, WAKING_PREFIX);
        let opened = removable.then(|| open_directory(&cache.join(&name)).ok());
        opened.flatten().map(|file| (name, file))
    });
    for (name, file) in candidates {
        let generation = starts_with(&name, GENERATION_PREFIX);
        let path = cache.join(&name);
        let Some(held) = lock(file, FlockArg::LockExclusiveNonblock)? else {
            continue;
        };
        // Read after the lock is held: a generation becomes current only
        // through a publisher holding it, so with the lock taken, `current`
        // can no longer come to name it.
        if !still_at(&held, &path)
            || (generation && read_current(cache)?.as_deref() == Some(name.as_os_str()))
        {
            continue;
        }
        let trashed = trash.join(&name);
        fs::rename(&path, &trashed)?;
        remove_tree(&trashed)?;
        removed += 1;
    }
    sweep_trash(&trash)?;
    Ok(removed)
}

/// What `list` reports for one cache.
fn summarize(name: CacheName, cache: &Path) -> io::Result<CacheSummary> {
    let mut generations = 0;
    let mut in_use = false;
    for entry in entry_names(cache)? {
        if starts_with(&entry, GENERATION_PREFIX) {
            generations += 1;
        } else if starts_with(&entry, WAKING_PREFIX) {
            let opened = open_directory(&cache.join(&entry)).ok();
            let taken = opened.map(|file| lock(file, FlockArg::LockExclusiveNonblock));
            in_use |= taken.transpose()?.is_some_and(|held| held.is_none());
        }
    }
    // The kernel closes a mounted overlay's own work directory, so a cache in
    // use always holds one this cannot read.
    let bytes = Directory::open(cache)?
        .usage_within(Usage::new(u64::MAX, u64::MAX))?
        .usage()
        .bytes();
    Ok(CacheSummary {
        name,
        generations,
        bytes,
        in_use,
    })
}

#[cfg(test)]
mod tests;
