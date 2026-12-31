//! A sandboxed Waking's scratch surface on disk, and the engine watchdog that
//! bounds it (`docs/waking-resource-ceiling-semantics.md` §8).
//!
//! # Where it lives
//!
//! Each kernel-sandboxed Waking gets one directory,
//! `<engine state dir>/scratch/<waking uuid>/`, which the sandbox helper binds
//! as the staging point of the payload's `/tmp` and home. It is on disk rather
//! than in a tmpfs so that many Wakings running at once do not each pin their
//! scratch in host memory, and it is beneath the state directory — created
//! through the same anchored creation as every other engine-private directory
//! — so it is always on that directory's own filesystem, where a reflink out
//! of it stays possible.
//!
//! # How it is bounded
//!
//! A directory carries no kernel bound of its own, so the engine watches it:
//! [`watch`] polls the tree's allocated bytes and entry count through a
//! no-follow anchored walk, and when either is past the bound it requests the
//! Waking's stop and answers [`ScratchVerdict::Exceeded`]. The Waking then
//! terminalizes under `scratch_limit_exceeded`, which only this mechanism can
//! claim, because only it knows why the payload was stopped. A scratch part of
//! which stays closed to the walk for [`UNMEASURED_POLLS`] polls running is
//! stopped too, under `scratch_unmeasurable`: nothing was seen past the bound,
//! and nothing shows it held. A write between
//! two polls can pass the bound before the stop lands, which is why the
//! envelope records the footprint as `monitored` with its poll interval rather
//! than as `enforced`.
//!
//! # How it goes away
//!
//! The directory is removed on every terminal path, refusals included, and the
//! removal is part of the Waking's recorded cleanup fact. A process that dies
//! mid-Waking cannot remove it, so each directory is held under an exclusive
//! advisory lock for its Waking's life: [`sweep`] removes exactly the ones
//! nobody alive holds, whichever process created them, and leaves every live
//! one alone. A crash therefore leaves at most one sweepable directory per
//! in-flight Waking rather than growth without bound.

use crate::engine_private_location::EnginePrivateLocation;
use crate::{CleanupOutcome, DispositionDetail};
use giwri_domain::WakingId;
use giwri_sandbox::{StopRequest, SurfaceBound};
use giwri_threshold::anchored_walk::{Directory, Measured, Usage};
use posix::fcntl::Flock;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Where the per-Waking scratch directories live, beneath the engine-private
/// root.
pub(crate) const SCRATCH_DIRECTORY: &str = "scratch";

/// How many polls running may leave part of a scratch unmeasured before the
/// Waking is stopped for it.
///
/// A payload closes a directory for a moment for its own reasons — a test of
/// what a program does with one, say — and that is not a reason to stop it. One
/// that stays closed could hold anything. What *can* be read is held to the
/// bound at every poll regardless.
const UNMEASURED_POLLS: u32 = 5;

/// The lock file beneath [`SCRATCH_DIRECTORY`] that orders a creation against
/// a sweep: a creator holds it shared from the `mkdir` until its own lock is
/// taken, and a sweep holds it exclusively, so a sweep can never mistake a
/// directory created a moment ago for one nobody holds.
const CREATION_LOCK: &str = ".lock";

/// One Waking's scratch directory, held and locked for as long as the Waking
/// runs.
pub(crate) struct ScratchDirectory {
    /// This process's own name for the directory, which it is removed by.
    path: PathBuf,
    /// The kernel's name for it, for the separately executed helper.
    exported: PathBuf,
    /// The directory itself, descended no-follow from its held parent, which
    /// the watchdog walks.
    held: Directory,
    /// Held until the directory is discarded, so a sweep leaves it alone.
    _live: Flock<File>,
}

impl ScratchDirectory {
    /// Creates `waking`'s scratch directory beneath `engine_root`, and locks
    /// it as live.
    ///
    /// # Errors
    ///
    /// Returns the refusal of any anchored creation, of either lock, or of the
    /// exported name; nothing has been launched, and the caller refuses the
    /// attempt on it.
    pub(crate) fn create(engine_root: &Path, waking: WakingId) -> io::Result<Self> {
        let root = EnginePrivateLocation::beneath(engine_root, SCRATCH_DIRECTORY);
        let parent = root.create()?;
        let creating = parent.lock(OsStr::new(CREATION_LOCK), false)?;
        let name = waking.as_uuid().to_string();
        let location = root.join(&name);
        location.create()?;
        let held = parent.proven()?.descend(OsStr::new(&name))?;
        // A fresh Waking's directory is one nobody else can hold.
        let live = held
            .try_lock_exclusive()?
            .ok_or(io::ErrorKind::AlreadyExists)?;
        drop(creating);
        Ok(Self {
            path: location.path(),
            exported: held.exported_path()?,
            held,
            _live: live,
        })
    }

    /// The directory's name for the sandbox helper.
    pub(crate) fn exported(&self) -> &Path {
        &self.exported
    }

    /// Watches this directory under `bound`, polling every `interval`, until
    /// `ended` says the Waking is over or the watchdog stops it.
    pub(crate) fn watch(
        &self,
        bound: SurfaceBound,
        interval: Duration,
        stop: &StopRequest,
        ended: &Receiver<()>,
    ) -> ScratchVerdict {
        watch(&self.held, bound, interval, stop, ended)
    }

    /// Removes the directory and everything the payload left in it, as the
    /// recorded cleanup fact.
    pub(crate) fn discard(self) -> CleanupOutcome {
        match crate::execution_view::discard_tree(&self.path) {
            Ok(()) => CleanupOutcome::Removed,
            Err(error) => CleanupOutcome::Failed(format!("{}: {error}", self.path.display())),
        }
    }

    /// Releases the live lock but leaves the directory for explicit debugging.
    pub(crate) fn retain(self) -> CleanupOutcome {
        drop(self);
        CleanupOutcome::Retained
    }
}

/// What the watchdog concluded about one Waking's scratch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScratchVerdict {
    /// The Waking ended with its scratch never measured past the bound.
    Within,
    /// The watchdog found the scratch past the bound, having counted this
    /// much, and requested the Waking's stop.
    Exceeded(Usage, SurfaceBound),
    /// The watchdog was refused part of the scratch for [`UNMEASURED_POLLS`]
    /// polls running, last for this reason, and requested the Waking's stop.
    Unmeasurable(String),
}

impl ScratchVerdict {
    /// The terminal detail this verdict decides, when it decides one.
    pub(crate) const fn detail(&self) -> Option<DispositionDetail> {
        match self {
            Self::Within => None,
            Self::Exceeded(..) => Some(DispositionDetail::scratch_limit_exceeded()),
            Self::Unmeasurable(_) => Some(DispositionDetail::scratch_unmeasurable()),
        }
    }

    /// Why the watchdog stopped the Waking, for an operator; `None` when it
    /// did not.
    pub(crate) fn diagnostic(&self) -> Option<String> {
        match self {
            Self::Within => None,
            Self::Exceeded(usage, bound) => Some(format!(
                "scratch went past its limit: at least {} bytes in {} entries, where {} bytes \
                 in {} entries are allowed",
                usage.bytes(),
                usage.entries(),
                bound.bytes(),
                bound.entries()
            )),
            Self::Unmeasurable(reason) => Some(format!(
                "scratch could not be measured on {UNMEASURED_POLLS} checks in a row, so its \
                 limit could not be checked: {reason}"
            )),
        }
    }
}

/// Measures `directory` against `bound` at once and then every `interval`,
/// until `ended` is signalled or dropped, or until a measurement decides
/// against the scratch — in which case `stop` is requested, once, and the
/// watch ends.
pub(crate) fn watch(
    directory: &Directory,
    bound: SurfaceBound,
    interval: Duration,
    stop: &StopRequest,
    ended: &Receiver<()>,
) -> ScratchVerdict {
    let ceiling = Usage::new(bound.bytes(), bound.entries());
    let mut unmeasured = 0;
    loop {
        if let Some(verdict) = judge(directory.usage_within(ceiling), bound, &mut unmeasured) {
            stop.request();
            return verdict;
        }
        if ended.recv_timeout(interval) != Err(RecvTimeoutError::Timeout) {
            return ScratchVerdict::Within;
        }
    }
}

/// What one poll decides against the scratch, if anything. `unmeasured` counts
/// the polls running that could not measure all of it.
///
/// The bound comes first: what was counted past it is a breach whatever else
/// was closed to the walk.
fn judge(
    polled: io::Result<Measured>,
    bound: SurfaceBound,
    unmeasured: &mut u32,
) -> Option<ScratchVerdict> {
    let refusal = match polled {
        Ok(measured) => {
            let usage = measured.usage();
            if usage.exceeds(Usage::new(bound.bytes(), bound.entries())) {
                return Some(ScratchVerdict::Exceeded(usage, bound));
            }
            measured
                .closed()
                .map(|path| format!("'{}' in it cannot be read", path.display()))
        }
        Err(error) => Some(error.to_string()),
    };
    let Some(refusal) = refusal else {
        *unmeasured = 0;
        return None;
    };
    *unmeasured += 1;
    (*unmeasured >= UNMEASURED_POLLS).then_some(ScratchVerdict::Unmeasurable(refusal))
}

/// Removes every scratch directory beneath `engine_root` that no live Waking
/// holds, ignoring every failure to.
///
/// Opportunistic, as the hermetic blob cache's own sweep is: a directory that
/// cannot be swept now is inert residue the next sweep will try again, and an
/// executor that refused to run because it could not tidy up would trade a
/// real capability for a cosmetic one.
pub(crate) fn sweep(engine_root: &Path) {
    drop(sweep_unheld(engine_root));
}

fn sweep_unheld(engine_root: &Path) -> io::Result<()> {
    let root = EnginePrivateLocation::beneath(engine_root, SCRATCH_DIRECTORY);
    let scratch = root.open()?;
    let _sweeping = scratch.lock(OsStr::new(CREATION_LOCK), true)?;
    let parent = scratch.proven()?;
    for name in parent.entry_names()? {
        if name == CREATION_LOCK {
            continue;
        }
        // A directory whose lock can be taken is one no live Waking holds,
        // because a Waking's lock dies only with its directory's discard or
        // its process.
        if let Ok(child) = parent.descend(&name)
            && let Ok(Some(_unheld)) = child.try_lock_exclusive()
        {
            drop(crate::execution_view::discard_tree(
                &root.path().join(&name),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DispositionDetail;
    use giwri_domain::DetailCode;
    use giwri_sandbox::{StopRequest, SurfaceBound};
    use giwri_threshold::anchored_walk::Directory;
    use std::fs;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::sync::mpsc;
    use std::time::Duration;

    const QUICK: Duration = Duration::from_millis(5);

    /// Watches `directory` under `bound` until either the watchdog decides or
    /// `settle` has passed, and reports the verdict and whether the stop was
    /// requested.
    fn watched(
        directory: &std::path::Path,
        bound: SurfaceBound,
        settle: Duration,
    ) -> (ScratchVerdict, bool) {
        let held = Directory::open(directory).expect("the directory opens");
        let stop = StopRequest::new();
        let (ended, finished) = mpsc::channel::<()>();
        let verdict = std::thread::scope(|scope| {
            let stop = &stop;
            let held = &held;
            let watching = scope.spawn(move || watch(held, bound, QUICK, stop, &finished));
            std::thread::sleep(settle);
            drop(ended);
            watching.join().expect("the watchdog does not panic")
        });
        (verdict, stop.is_requested())
    }

    #[test]
    fn a_scratch_within_its_bound_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("small"), vec![1_u8; 4096]).unwrap();
        let (verdict, stopped) = watched(
            root.path(),
            SurfaceBound::new(1024 * 1024, 64),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Within);
        assert!(!stopped, "nothing was over, so nothing was stopped");
        assert_eq!(verdict.detail(), None);
        assert_eq!(verdict.diagnostic(), None);
    }

    #[test]
    fn a_scratch_past_its_byte_bound_is_stopped_with_its_own_detail() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("large"), vec![1_u8; 256 * 1024]).unwrap();
        // Held open far longer than the watchdog needs: a verdict that waited
        // for the end of the Waking would be no watchdog at all.
        let (verdict, stopped) = watched(
            root.path(),
            SurfaceBound::new(64 * 1024, 64),
            Duration::from_millis(60),
        );
        assert!(
            matches!(verdict, ScratchVerdict::Exceeded(..)),
            "{verdict:?}"
        );
        assert!(stopped, "the stop was requested");
        let detail = verdict.detail().expect("a breach is detailed");
        assert_eq!(detail, DispositionDetail::scratch_limit_exceeded());
        assert_eq!(detail.code(), DetailCode::ScratchLimitExceeded);
        assert_eq!(detail.code().keyword(), "scratch_limit_exceeded");
        let told = verdict.diagnostic().expect("a breach is explained");
        assert!(
            told.starts_with("scratch went past its limit: at least "),
            "{told}"
        );
        assert!(
            told.ends_with("where 65536 bytes in 64 entries are allowed"),
            "{told}"
        );
    }

    #[test]
    fn a_scratch_past_its_entry_bound_is_stopped() {
        let root = tempfile::tempdir().unwrap();
        for index in 0..16 {
            fs::write(root.path().join(format!("n{index}")), b"").unwrap();
        }
        let (verdict, stopped) = watched(
            root.path(),
            SurfaceBound::new(u64::MAX, 8),
            Duration::from_millis(60),
        );
        assert!(
            matches!(verdict, ScratchVerdict::Exceeded(..)),
            "{verdict:?}"
        );
        assert!(stopped);
    }

    /// A link to a large file elsewhere is one entry and the link's own
    /// blocks, never its target's.
    #[test]
    fn a_link_out_of_the_scratch_is_not_counted_as_what_it_names() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("large"), vec![1_u8; 1024 * 1024]).unwrap();
        std::os::unix::fs::symlink(outside.path().join("large"), root.path().join("link")).unwrap();
        let (verdict, stopped) = watched(
            root.path(),
            SurfaceBound::new(64 * 1024, 64),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Within);
        assert!(!stopped);
    }

    /// A directory that stays closed could hold anything, so the payload is
    /// stopped — and told which one, rather than that it went past a limit.
    #[test]
    fn a_scratch_that_stays_unmeasurable_is_stopped_under_its_own_detail() {
        let root = tempfile::tempdir().unwrap();
        let closed = root.path().join("tmp/closed");
        fs::create_dir_all(&closed).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let held = Directory::open(root.path()).expect("the directory opens");
        let stop = StopRequest::new();
        let (_ended, finished) = mpsc::channel::<()>();
        let verdict = watch(
            &held,
            SurfaceBound::new(u64::MAX, u64::MAX),
            QUICK,
            &stop,
            &finished,
        );
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(stop.is_requested());
        assert_eq!(
            verdict.detail().map(|detail| detail.code()),
            Some(DetailCode::ScratchUnmeasurable)
        );
        assert_eq!(
            verdict.diagnostic().as_deref(),
            Some(
                "scratch could not be measured on 5 checks in a row, so its limit could not be \
                 checked: 'tmp/closed' in it cannot be read"
            )
        );
    }

    /// One poll that measures everything starts the count again, so a
    /// directory closed for a moment, however often, stops nothing.
    #[test]
    fn a_scratch_closed_only_for_a_moment_is_left_alone() {
        let bound = SurfaceBound::new(u64::MAX, u64::MAX);
        let refused = || Err(io::Error::from_raw_os_error(5));
        let root = tempfile::tempdir().unwrap();
        let held = Directory::open(root.path()).expect("the directory opens");
        let mut unmeasured = 0;
        for _ in 0..3 {
            for _ in 1..UNMEASURED_POLLS {
                assert_eq!(judge(refused(), bound, &mut unmeasured), None);
            }
            let measured = held.usage_within(Usage::new(u64::MAX, u64::MAX));
            assert_eq!(judge(measured, bound, &mut unmeasured), None);
        }
        for _ in 1..UNMEASURED_POLLS {
            assert_eq!(judge(refused(), bound, &mut unmeasured), None);
        }
        let verdict = judge(refused(), bound, &mut unmeasured).expect("the last one decides");
        assert!(
            matches!(&verdict, ScratchVerdict::Unmeasurable(reason) if reason.contains("error 5")),
            "a walk that failed outright says how: {verdict:?}"
        );
    }

    /// A closed directory hides nothing that can be seen: what is counted past
    /// the bound is a breach at once, and is reported as one.
    #[test]
    fn a_breach_beside_a_closed_directory_is_still_a_breach() {
        let root = tempfile::tempdir().unwrap();
        let closed = root.path().join("closed");
        fs::create_dir(&closed).unwrap();
        fs::write(root.path().join("large"), vec![1_u8; 256 * 1024]).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let held = Directory::open(root.path()).expect("the directory opens");
        let measured = held.usage_within(Usage::new(64 * 1024, 64));
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
        let verdict = judge(measured, SurfaceBound::new(64 * 1024, 64), &mut 0)
            .expect("the first poll decides");
        assert_eq!(
            verdict.detail(),
            Some(DispositionDetail::scratch_limit_exceeded())
        );
    }

    fn engine_root() -> (tempfile::TempDir, std::path::PathBuf) {
        let project = tempfile::tempdir().unwrap();
        let engine = project.path().join(".giwri");
        fs::create_dir_all(&engine).unwrap();
        (project, engine)
    }

    fn waking() -> giwri_domain::WakingId {
        giwri_domain::WakingId::generate()
    }

    /// The per-Waking directory is on the state directory's own filesystem,
    /// which is what keeps a reflink from it possible.
    #[test]
    fn the_scratch_directory_shares_the_state_directory_device() {
        let (_project, engine) = engine_root();
        let scratch = ScratchDirectory::create(&engine, waking()).expect("created");
        let exported = scratch.exported().to_path_buf();
        assert_eq!(
            fs::metadata(&exported).unwrap().dev(),
            fs::metadata(&engine).unwrap().dev()
        );
        assert!(exported.starts_with(fs::canonicalize(&engine).unwrap().join(SCRATCH_DIRECTORY)));
        assert_eq!(scratch.discard(), crate::CleanupOutcome::Removed);
        assert!(!exported.exists(), "the directory is gone after the Waking");
    }

    /// Removal takes whatever the payload left, however deep.
    #[test]
    fn a_discarded_scratch_takes_its_contents_with_it() {
        let (_project, engine) = engine_root();
        let scratch = ScratchDirectory::create(&engine, waking()).expect("created");
        let exported = scratch.exported().to_path_buf();
        fs::create_dir_all(exported.join("tmp/a/b")).unwrap();
        fs::write(exported.join("tmp/a/b/c"), b"left behind").unwrap();
        assert_eq!(scratch.discard(), crate::CleanupOutcome::Removed);
        assert!(!exported.exists());
    }

    #[test]
    fn retained_scratch_stays_in_place_and_releases_its_live_lock() {
        let (_project, engine) = engine_root();
        let id = waking();
        let scratch = ScratchDirectory::create(&engine, id).expect("created");
        let path = scratch.exported().to_path_buf();
        fs::write(path.join("debug.txt"), b"scratch is not harvested").unwrap();
        assert_eq!(scratch.retain(), crate::CleanupOutcome::Retained);
        assert_eq!(
            fs::read(path.join("debug.txt")).unwrap(),
            b"scratch is not harvested"
        );
        sweep(&engine);
        assert!(!path.exists());
    }

    /// Namespace root can leave directories unreadable by the host process;
    /// cleanup restores directory permissions before walking and removing them.
    #[test]
    fn a_discarded_scratch_relaxes_closed_directories() {
        let (_project, engine) = engine_root();
        let scratch = ScratchDirectory::create(&engine, waking()).expect("created");
        let exported = scratch.exported().to_path_buf();
        let closed = exported.join("tmp/closed/deeper");
        fs::create_dir_all(&closed).unwrap();
        fs::write(closed.join("kept"), b"left behind").unwrap();
        fs::set_permissions(exported.join("tmp/closed"), fs::Permissions::from_mode(0o0)).unwrap();
        assert_eq!(scratch.discard(), crate::CleanupOutcome::Removed);
        assert!(!exported.exists());
    }

    /// A removal the filesystem refuses is a recorded failure naming the
    /// directory, never a claim that the residue went.
    #[test]
    fn a_scratch_that_cannot_be_removed_says_so() {
        let (_project, engine) = engine_root();
        let scratch = ScratchDirectory::create(&engine, waking()).expect("created");
        let exported = scratch.exported().to_path_buf();
        let scratch_parent = engine.join(SCRATCH_DIRECTORY);
        fs::set_permissions(&scratch_parent, fs::Permissions::from_mode(0o500)).unwrap();
        let cleanup = scratch.discard();
        fs::set_permissions(&scratch_parent, fs::Permissions::from_mode(0o755)).unwrap();
        crate::execution_view::discard_tree(&exported).unwrap();
        assert!(
            matches!(&cleanup, crate::CleanupOutcome::Failed(detail) if detail.contains("scratch")),
            "{cleanup:?}"
        );
    }

    /// The watchdog of a held directory watches that very directory.
    #[test]
    fn a_scratch_directory_watches_itself() {
        let (_project, engine) = engine_root();
        let scratch = ScratchDirectory::create(&engine, waking()).expect("created");
        fs::write(scratch.exported().join("large"), vec![1_u8; 64 * 1024]).unwrap();
        let stop = StopRequest::new();
        let (_ended, finished) = mpsc::channel::<()>();
        assert!(matches!(
            scratch.watch(SurfaceBound::new(4096, 64), QUICK, &stop, &finished),
            ScratchVerdict::Exceeded(..)
        ));
        assert!(stop.is_requested());
        assert_eq!(scratch.discard(), crate::CleanupOutcome::Removed);
    }

    /// A directory whose Waking is not live — nobody holds its lock — is
    /// swept; one whose Waking is live is not, whichever process holds it.
    #[test]
    fn a_sweep_removes_only_what_no_live_waking_holds() {
        let (_project, engine) = engine_root();
        let live = ScratchDirectory::create(&engine, waking()).expect("created");
        let leftover = engine
            .join(SCRATCH_DIRECTORY)
            .join(waking().as_uuid().to_string());
        fs::create_dir_all(leftover.join("tmp/closed")).unwrap();
        fs::write(leftover.join("tmp/residue"), b"a crashed Waking's").unwrap();
        fs::set_permissions(leftover.join("tmp/closed"), fs::Permissions::from_mode(0o0)).unwrap();

        sweep(&engine);

        assert!(!leftover.exists(), "the dead Waking's directory was swept");
        assert!(live.exported().exists(), "the live one was not");
        assert_eq!(live.discard(), crate::CleanupOutcome::Removed);

        // An engine root with nothing beneath it has nothing to sweep.
        let (_empty, nothing) = engine_root();
        sweep(&nothing);
        assert!(!nothing.join(SCRATCH_DIRECTORY).exists());
    }
}
