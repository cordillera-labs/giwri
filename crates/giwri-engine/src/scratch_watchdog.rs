#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DispositionDetail, ScratchBound};
    use giwri_domain::DetailCode;
    use giwri_sandbox::StopRequest;
    use giwri_threshold::anchored_walk::Directory;
    use std::fs;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    use std::sync::mpsc;
    use std::time::Duration;

    const QUICK: Duration = Duration::from_millis(5);

    /// Watches `directory` under `bound` until either the watchdog decides or
    /// `settle` has passed, and reports the verdict and whether the stop was
    /// requested.
    fn watched(directory: &std::path::Path, bound: ScratchBound, settle: Duration) -> (ScratchVerdict, bool) {
        let held = Directory::open(directory).expect("the directory opens");
        let stop = StopRequest::new();
        let (ended, finished) = mpsc::channel::<()>();
        let verdict = std::thread::scope(|scope| {
            let watching = scope.spawn(|| watch(&held, bound, QUICK, &stop, &finished));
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
            ScratchBound::new(1024 * 1024, 64),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Within);
        assert!(!stopped, "nothing was over, so nothing was stopped");
        assert_eq!(verdict.detail(), None);
    }

    #[test]
    fn a_scratch_past_its_byte_bound_is_stopped_with_its_own_detail() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("large"), vec![1_u8; 256 * 1024]).unwrap();
        // Held open far longer than the watchdog needs: a verdict that waited
        // for the end of the Waking would be no watchdog at all.
        let (verdict, stopped) = watched(
            root.path(),
            ScratchBound::new(64 * 1024, 64),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Exceeded);
        assert!(stopped, "the stop was requested");
        let detail = verdict.detail().expect("a breach is detailed");
        assert_eq!(detail, DispositionDetail::scratch_limit_exceeded());
        assert_eq!(detail.code(), DetailCode::ScratchLimitExceeded);
        assert_eq!(detail.code().keyword(), "scratch_limit_exceeded");
    }

    #[test]
    fn a_scratch_past_its_entry_bound_is_stopped() {
        let root = tempfile::tempdir().unwrap();
        for index in 0..16 {
            fs::write(root.path().join(format!("n{index}")), b"").unwrap();
        }
        let (verdict, stopped) = watched(
            root.path(),
            ScratchBound::new(u64::MAX, 8),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Exceeded);
        assert!(stopped);
    }

    /// A link to a large file elsewhere is one entry and the link's own
    /// blocks, never its target's.
    #[test]
    fn a_link_out_of_the_scratch_is_not_counted_as_what_it_names() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("large"), vec![1_u8; 1024 * 1024]).unwrap();
        std::os::unix::fs::symlink(outside.path().join("large"), root.path().join("link"))
            .unwrap();
        let (verdict, stopped) = watched(
            root.path(),
            ScratchBound::new(64 * 1024, 64),
            Duration::from_millis(60),
        );
        assert_eq!(verdict, ScratchVerdict::Within);
        assert!(!stopped);
    }

    /// A scratch the watchdog cannot measure is a scratch it cannot keep
    /// within the bound, so the payload is stopped rather than left
    /// unwatched.
    #[test]
    fn a_scratch_that_cannot_be_measured_is_stopped() {
        let root = tempfile::tempdir().unwrap();
        let closed = root.path().join("closed");
        fs::create_dir(&closed).unwrap();
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        let (verdict, stopped) = watched(
            root.path(),
            ScratchBound::new(u64::MAX, u64::MAX),
            Duration::from_millis(60),
        );
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(verdict, ScratchVerdict::Exceeded);
        assert!(stopped);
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

    /// A directory whose Waking is not live — nobody holds its lock — is
    /// swept; one whose Waking is live is not, whichever process holds it.
    #[test]
    fn a_sweep_removes_only_what_no_live_waking_holds() {
        let (_project, engine) = engine_root();
        let live = ScratchDirectory::create(&engine, waking()).expect("created");
        let leftover = engine.join(SCRATCH_DIRECTORY).join(waking().as_uuid().to_string());
        fs::create_dir_all(leftover.join("tmp")).unwrap();
        fs::write(leftover.join("tmp/residue"), b"a crashed Waking's").unwrap();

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
