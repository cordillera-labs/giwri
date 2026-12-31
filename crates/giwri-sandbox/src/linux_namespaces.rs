//! The engine's side of the real sandbox.
//!
//! Everything this module does is spawn one ordinary process, write it one
//! ordinary request on a pipe, and read one ordinary line back. That is the
//! whole point of the composition the S11 spike validated: the primitives that
//! build a
//! sandbox are all `unsafe` when reached through `fork` and `pre_exec`, and all
//! safe when reached through a re-executed helper, so the engine never touches
//! them and `unsafe_code = "forbid"` survives intact workspace-wide.
//!
//! # Where the timeout is enforced
//!
//! In both places, deliberately. Stage 2 is PID 1 of the sandbox's PID
//! namespace and enforces the specification's ceiling from inside, which is the
//! only place a kill can reach a payload that double-forked away. The engine
//! keeps a second ceiling a short grace later, so that a helper which has itself
//! been wedged cannot hold a Waking open forever. In the ordinary case the
//! helper's own report arrives first and is what gets recorded.

use crate::boundary::{Sandbox, SandboxHandle, SandboxKind, StopRequest};
use crate::failure::{SandboxError, SetupStage, Unavailability, UnavailableReason};
use crate::installation::{HelperTrust, InstalledHelper};
use crate::protocol::{STOP_REQUEST_GRACE, encode_request, encode_stop_control_request};
use crate::spec::SandboxSpec;
use crate::supervision::{StopDelivery, Supervised};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How long after the specification's own ceiling the engine's backstop fires.
///
/// Long enough that stage 2's internal kill, its reaping, and its report all
/// complete first in the ordinary case — the spike measured about 12ms of
/// overshoot on an 800ms ceiling — and short enough that a wedged helper is not
/// mistaken for a long Waking.
///
/// This clock starts when stage 1 is spawned and the helper's own payload
/// deadline starts when the payload is, so every millisecond of isolation setup
/// is spent out of this grace rather than out of the Waking's ceiling. One
/// invocation can now spend the busy wait-out twice in series: stage 1's
/// re-exec of stage 2 goes through `giwri_threshold::process::start`, as the
/// payload exec already did, and each may take up to
/// `giwri_threshold::process::BUSY_GRACE` before it is refused. The two are
/// strictly serial, so the grace is sized as the earlier setup allowance of one
/// second plus both wait-outs rather than one. A stage-2 `ETXTBSY` that never
/// clears is still reported with the kernel's own phrasing instead of being
/// classified from silence by the backstop.
const BACKSTOP_GRACE: Duration = Duration::from_millis(3000);

/// Kernel-enforced isolation through the installed stage-1 helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxNamespaceSandbox {
    helper: PathBuf,
}

impl LinuxNamespaceSandbox {
    /// The production constructor: the sandbox that reaches the kernel
    /// through `installed`, refusing a helper file the host will not confine.
    ///
    /// The path is ordinary configuration rather than a compiled-in constant
    /// for a reason the spike named: `AppArmor` attaches profiles by executable
    /// path, so a deployment confines the helper by installing it at a fixed,
    /// non-user-writable location and telling the engine where that is. That
    /// same fact is why this constructor inspects the file before believing
    /// the path: a profile is worthless on a file an unprivileged user can
    /// rewrite, and a launch through such a helper would carry the
    /// [`SandboxKind::LinuxNamespaces`] label without the kernel boundary the
    /// label claims. An absent helper is ordinary unavailability rather than a
    /// trust verdict, so it is diagnosed the way a probe of it would be.
    ///
    /// # Errors
    ///
    /// The diagnosed unavailability: [`UnavailableReason::HelperMissing`] when
    /// there is no file to inspect, [`UnavailableReason::HelperUnconfined`]
    /// when the file is not one the host will confine.
    pub fn confined(installed: &InstalledHelper) -> Result<Self, Unavailability> {
        match std::fs::symlink_metadata(installed.path()) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Unavailability::new(
                UnavailableReason::HelperMissing,
                format!("{} does not exist", installed.path().display()),
            )),
            _ => match installed.trust() {
                HelperTrust::Trusted => Ok(Self {
                    helper: installed.path().to_path_buf(),
                }),
                HelperTrust::Untrusted(reason) => Err(Unavailability::new(
                    UnavailableReason::HelperUnconfined,
                    reason,
                )),
            },
        }
    }

    /// The sandbox that reaches the kernel through whatever is at `helper`,
    /// with no inspection of the file at all.
    ///
    /// This is the operator's explicit insecure choice and the test suite's
    /// stand-in seam: an override or development helper the host will not
    /// confine, selected with a warning and never silently. Production
    /// selection goes through [`Self::confined`].
    #[must_use]
    pub fn unconfined_at(helper: impl Into<PathBuf>) -> Self {
        Self {
            helper: helper.into(),
        }
    }

    /// Where the stage-1 helper is installed.
    #[must_use]
    pub fn helper(&self) -> &Path {
        &self.helper
    }

    /// The stage-1 helper's command, before its request is written.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.helper);
        command
            // Protocol version 2 hands the request over this pipe rather than
            // as `argv[1]`, because a request may now carry ephemeral secret
            // delivery and `/proc/<pid>/cmdline` is world-readable.
            .stdin(Stdio::piped())
            // The payload's own streams are routed by stage 2, from inside the
            // sandbox and against paths resolved before the pivot. What flows
            // on this pipe is one payload-started marker and one bounded
            // report line, and nothing else.
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_clear();
        command
    }
}

impl Sandbox for LinuxNamespaceSandbox {
    fn kind(&self) -> SandboxKind {
        SandboxKind::LinuxNamespaces
    }

    fn image(&self) -> Option<&Path> {
        Some(&self.helper)
    }

    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
        let request = encode_request(spec, SetupStage::NamespaceCreation)?;
        // The mount point before the mount. Stage 2 mounts the private tmpfs
        // over the engine-owned root, and a mount over a path that does not
        // exist fails with ENOENT from inside a helper that had no way to know
        // whose fault that was. Preparing it here — after validation, before
        // anything is spawned — makes every producer of a specification,
        // including the availability probe, reach the helper the same way.
        spec.prepare_root()?;
        let supervised =
            Supervised::start_telling(self.command(), spec.timeout() + BACKSTOP_GRACE, &request)
                .map_err(|error| {
                    SandboxError::unstartable(&self.helper.display().to_string(), &error)
                })?;
        Ok(SandboxHandle::of_helper(supervised, spec.timeout()))
    }

    /// The same sandbox, over the v7 framed request so its standard input
    /// stays open for one `control stop` frame. Stage 1 relays it to stage
    /// 2, which terminates every process in the namespace, waits out
    /// [`STOP_REQUEST_GRACE`] and kills them. Should the helper not have
    /// ended by that grace plus [`BACKSTOP_GRACE`], the engine kills the
    /// helper's own group, which collapses the namespace with it.
    fn launch_stoppable(
        &self,
        spec: &SandboxSpec,
        stop: &StopRequest,
    ) -> Result<SandboxHandle, SandboxError> {
        let request = encode_stop_control_request(spec, SetupStage::NamespaceCreation)?;
        spec.prepare_root()?;
        let unstartable = |error: &std::io::Error| {
            SandboxError::unstartable(&self.helper.display().to_string(), error)
        };
        let (supervised, control) = Supervised::start_controlled(
            self.command(),
            spec.timeout() + BACKSTOP_GRACE,
            request.as_bytes(),
        )
        .and_then(|(supervised, control)| Ok((supervised, StopDelivery::frame(control)?)))
        .map_err(|error| unstartable(&error))?;
        let supervised =
            supervised.stoppable(stop.clone(), control, STOP_REQUEST_GRACE + BACKSTOP_GRACE);
        Ok(SandboxHandle::of_helper(supervised, spec.timeout()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::boundary::TerminalOutcome;
    use crate::failure::{SetupStep, UnavailableReason};
    use crate::protocol::{HelperReport, encode_payload_started, encode_report};
    use crate::spec::SharedMemoryBound;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    /// A file with the packaged helper's trust shape — a regular, non-symlink
    /// file owned by uid 0 and writable by neither group nor other — as this
    /// process's user namespace sees it, so it stands in for a helper the host
    /// will confine without this suite needing to create a root-owned file.
    ///
    /// procfs creates `/proc/version` root:root 0444, never a symlink, which is
    /// that shape on an ordinary host. Inside a rootless container (the mercury
    /// CI runner) host root is unmapped, so procfs entries read as the overflow
    /// uid 65534; there a file from the container's own image, which its root
    /// owns, is the stand-in. Which image files are regular rather than symlinks
    /// varies with the distribution, so the first candidate the trust check
    /// accepts is taken rather than any one path being assumed; a fixed binary
    /// path made these tests pass locally and fail on hosts laid out differently.
    /// (Host identity files such as the passwd database are not candidates: a
    /// sandbox's `/etc/passwd` is GIWRI's generated one, so the host's is host
    /// state no test here should lean on.)
    fn trusted_file() -> &'static Path {
        ["/proc/version", "/usr/bin/env", "/etc/shells"]
            .into_iter()
            .map(Path::new)
            .find(|path| {
                InstalledHelper::new(*path, crate::installation::HelperOrigin::Packaged)
                    .trust()
                    .is_trusted()
            })
            .expect(
                "this host has a root-owned, unwritable /proc/version, /usr/bin/env or /etc/shells",
            )
    }

    /// A stand-in stage-1 helper: an ordinary program at an ordinary path,
    /// reached exactly the way an installed one is. Nothing about the engine
    /// side is bypassed, so these tests exercise the real launch path.
    ///
    /// Writing an executable and then running it races `ETXTBSY` against every
    /// other thread's forks, so three things keep this honest. Each distinct
    /// script is written exactly once, under a lock, which shrinks the window to
    /// one write per script rather than one per test. The file handle is closed
    /// explicitly before the path is ever handed to a launcher, so this thread
    /// is never itself the writer holding it open. And the residual race — a
    /// descriptor another thread's fork inherited and has not yet `exec`ed past
    /// — is waited out by [`crate::supervision`], in the product path, because
    /// the engine can lose exactly the same race when it materializes a payload.
    pub(crate) fn stand_in(script: &str) -> LinuxNamespaceSandbox {
        use std::collections::BTreeMap;
        use std::io::Write as _;
        use std::sync::{Mutex, OnceLock};

        static SCRIPTS: OnceLock<Mutex<BTreeMap<String, PathBuf>>> = OnceLock::new();
        static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

        // One directory for every run of every test binary, holding one file
        // per distinct script, named by what the script *is*. Neither of the
        // obvious alternatives works: a `TempDir` in a `static` is never
        // dropped, so each run would abandon one more in the system temporary
        // directory with nothing left running to remove it; and a directory
        // beside the test binary lands inside the coverage target tree, where
        // `llvm-cov` walks every file and refuses a shell script as a malformed
        // object file. A content-addressed cache needs neither: it is reused by
        // every later run rather than added to, so what it holds is bounded by
        // how many distinct stand-ins this suite has, not by how many times it
        // has been run.
        let directory = DIRECTORY.get_or_init(|| {
            let shared = std::env::temp_dir().join("giwri-stand-ins");
            fs::create_dir_all(&shared).expect("the temporary directory is writable");
            shared
        });
        let mut written = SCRIPTS
            .get_or_init(|| Mutex::new(BTreeMap::new()))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let next = written.len();
        let helper = written
            .entry(script.to_owned())
            .or_insert_with(|| {
                use std::hash::{Hash as _, Hasher as _};

                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                script.hash(&mut hasher);
                let helper =
                    directory.join(format!("giwri-sandbox-helper-{:016x}", hasher.finish()));
                // Written under a name only this process uses and renamed into
                // place, so a concurrently running test binary either sees no
                // file or sees a whole one — never the half a shell would run.
                // The rename also makes the write idempotent across runs: the
                // content decides the name, so re-writing it changes nothing.
                let staged = directory.join(format!("staged-{}-{next}", std::process::id()));
                let mut writer = fs::File::create(&staged).unwrap();
                writer
                    .write_all(format!("#!/bin/sh\n{script}\n").as_bytes())
                    .unwrap();
                writer.flush().unwrap();
                // Closed before anybody can try to execute it: this thread must
                // never be the writer that makes its own file unexecutable.
                drop(writer);
                fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)).unwrap();
                fs::rename(&staged, &helper).unwrap();
                helper
            })
            .clone();
        LinuxNamespaceSandbox::unconfined_at(helper)
    }

    pub(crate) fn reporting(report: &HelperReport) -> LinuxNamespaceSandbox {
        stand_in(&format!("printf '%s' '{}'", encode_report(report)))
    }

    fn spec(root: &Path) -> SandboxSpec {
        SandboxSpec::new(
            root.to_path_buf(),
            vec!["/bin/true".to_owned()],
            Duration::from_millis(400),
        )
        .scratch_in(PathBuf::from("/engine/scratch/waking"))
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
    }

    #[test]
    fn the_sandbox_states_its_kind_and_where_its_helper_lives() {
        let sandbox = LinuxNamespaceSandbox::unconfined_at("/usr/lib/giwri/giwri-sandbox-helper");
        assert_eq!(sandbox.kind(), SandboxKind::LinuxNamespaces);
        assert!(sandbox.kind().is_kernel_enforced());
        assert_eq!(
            sandbox.helper(),
            Path::new("/usr/lib/giwri/giwri-sandbox-helper")
        );
        assert_eq!(sandbox.clone(), sandbox);
        assert!(format!("{sandbox:?}").contains("giwri-sandbox-helper"));
    }

    /// An installation without a helper is unavailable, not a reason to run the
    /// Waking some other way.
    #[test]
    fn a_missing_helper_is_diagnosed_as_unavailability_before_anything_runs() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = LinuxNamespaceSandbox::unconfined_at(scratch.path().join("absent-helper"));
        let error = sandbox
            .launch(&spec(scratch.path()))
            .expect_err("there is no helper to launch");
        let unavailability = error
            .unavailability()
            .expect("a missing helper is an unavailable host, not a runnable one");
        assert_eq!(unavailability.reason(), UnavailableReason::HelperMissing);
        assert!(unavailability.diagnosis().contains("absent-helper"));
        assert!(unavailability.guidance().contains("non-user-writable path"));
    }

    #[test]
    fn a_confined_sandbox_refuses_a_helper_the_host_will_not_confine() {
        let scratch = tempfile::tempdir().unwrap();
        let helper = scratch.path().join("giwri-sandbox-helper");
        fs::write(&helper, "#!/bin/sh\nexit 0\n").unwrap();
        // World-writable: untrusted whatever user the suite runs as.
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o777)).unwrap();
        let installed = InstalledHelper::new(
            helper.as_path(),
            crate::installation::HelperOrigin::Override,
        );
        let refusal = LinuxNamespaceSandbox::confined(&installed)
            .expect_err("a world-writable helper is replaceable, so no profile confines it");
        assert_eq!(refusal.reason(), UnavailableReason::HelperUnconfined);
        // Which trust rule fires first depends on who runs the suite (a
        // non-root owner is reported before the mode), so the pinned fact is
        // that the diagnosis names the file it judged.
        assert!(refusal.diagnosis().contains("giwri-sandbox-helper"));
    }

    #[test]
    fn a_confined_sandbox_refuses_an_absent_helper_as_missing_not_untrusted() {
        let scratch = tempfile::tempdir().unwrap();
        let installed = InstalledHelper::new(
            scratch.path().join("absent-helper"),
            crate::installation::HelperOrigin::Packaged,
        );
        let refusal = LinuxNamespaceSandbox::confined(&installed)
            .expect_err("there is nothing to inspect, let alone confine");
        assert_eq!(refusal.reason(), UnavailableReason::HelperMissing);
        assert!(refusal.diagnosis().contains("absent-helper"));
    }

    #[test]
    fn a_confined_sandbox_accepts_a_root_owned_untouchable_file() {
        // Root-owned, non-symlink, not group- or other-writable: the trust
        // shape the packaged helper ships with, reached without this suite
        // having to create a root-owned file of its own (see `trusted_file`).
        let installed =
            InstalledHelper::new(trusted_file(), crate::installation::HelperOrigin::Packaged);
        // `expect` renders the refusal itself, so a host that disagrees says
        // why without this test carrying a closure that only a failure runs.
        let sandbox = LinuxNamespaceSandbox::confined(&installed)
            .expect("a root-owned, unwritable file is one the host can confine");
        assert_eq!(sandbox.helper(), trusted_file());
    }

    #[test]
    fn a_specification_that_cannot_be_realized_never_reaches_the_helper() {
        let sandbox = reporting(&HelperReport::Exited { code: 0 });
        let invalid = SandboxSpec::new(
            PathBuf::from("relative/root"),
            Vec::new(),
            Duration::from_millis(100),
        );
        assert!(matches!(
            sandbox.launch(&invalid),
            Err(SandboxError::Refused(_))
        ));
    }

    /// The blocker this module was changed for. Every producer of a
    /// specification names a root that is engine-owned and, in production, has
    /// never been created — the probe names `<workspace>/sandbox-probe`, a
    /// Waking names `<attempt>/sandbox`. The mount point has to exist before
    /// the helper mounts a tmpfs over it, and this is where it comes into
    /// being.
    #[test]
    fn a_root_that_does_not_exist_yet_is_prepared_before_the_helper_is_spawned() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().join("invocation").join("sandbox-probe");
        assert!(!root.exists());

        let sandbox = reporting(&HelperReport::Exited { code: 0 });
        assert_eq!(
            sandbox.launch(&spec(&root)).unwrap().wait().unwrap(),
            TerminalOutcome::Exited { code: 0 }
        );
        assert!(
            root.is_dir(),
            "the mount point exists by the time the helper could mount over it"
        );
    }

    /// And a root that cannot be created is refused here, so the failure names
    /// the engine-owned directory rather than arriving as a mount error from a
    /// helper that should never have been started.
    #[test]
    fn a_root_that_cannot_be_created_never_reaches_the_helper() {
        use std::os::unix::fs::PermissionsExt as _;

        let scratch = tempfile::tempdir().unwrap();
        let mut permissions = fs::metadata(scratch.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(scratch.path(), permissions.clone()).unwrap();

        let sandbox = stand_in("printf 'the helper must never run'");
        let error = sandbox
            .launch(&spec(&scratch.path().join("sandbox")))
            .expect_err("an unwritable parent cannot hold a sandbox root");

        permissions.set_mode(0o755);
        fs::set_permissions(scratch.path(), permissions).unwrap();

        assert!(
            error
                .refusal()
                .is_some_and(|detail| detail.contains("could not be prepared as the sandbox root")),
            "a root that cannot be prepared is a staging refusal: {error}"
        );
    }

    #[test]
    fn each_reported_outcome_becomes_the_terminal_fact_it_names() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().to_path_buf();

        let cases = [
            (
                HelperReport::Exited { code: 7 },
                TerminalOutcome::Exited { code: 7 },
            ),
            (
                HelperReport::Signalled { signal: 11 },
                TerminalOutcome::Signalled { signal: 11 },
            ),
            (
                HelperReport::TimedOut { limit_ms: 400 },
                TerminalOutcome::TimedOut {
                    limit: Duration::from_millis(400),
                },
            ),
        ];
        for (report, expected) in cases {
            let sandbox = reporting(&report);
            let handle = sandbox.launch(&spec(&root)).unwrap();
            assert_eq!(handle.kind(), SandboxKind::LinuxNamespaces);
            assert!(handle.pid() > 0);
            assert_eq!(handle.wait().unwrap(), expected);
        }
    }

    /// A report naming a cache that fell back hands the fallback to the
    /// engine beside the terminal fact; a plain wait still answers the same
    /// terminal fact.
    #[test]
    fn a_reported_cache_fallback_reaches_the_engine_beside_the_terminal_fact() {
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path().to_path_buf();
        let fallback = crate::CacheFallback::new(
            giwri_grammar::CacheName::new("c").unwrap(),
            "no overlay".to_owned(),
        );
        let sandbox = stand_in(&format!(
            "printf '%s' '{}'",
            crate::protocol::encode_report_noting(
                &HelperReport::Exited { code: 0 },
                std::slice::from_ref(&fallback)
            )
        ));
        let (outcome, _, fallbacks) = sandbox
            .launch(&spec(&root))
            .unwrap()
            .wait_reporting()
            .unwrap();
        assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });
        assert_eq!(fallbacks, vec![fallback]);

        let (_, _, none) = reporting(&HelperReport::Exited { code: 0 })
            .launch(&spec(&root))
            .unwrap()
            .wait_reporting()
            .unwrap();
        assert_eq!(none, Vec::new());
    }

    /// The distinction criterion 9 of the spike insists on: a staging failure
    /// and a payload that started and chose to fail are not the same fact.
    #[test]
    fn a_setup_failure_keeps_its_stage_and_step_across_the_boundary() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = reporting(&HelperReport::SetupFailed {
            stage: SetupStage::RootConstruction,
            step: SetupStep::ReadOnlyRemount,
            detail: "Operation not permitted (os error 1)".to_owned(),
        });
        let error = sandbox
            .launch(&spec(scratch.path()))
            .unwrap()
            .wait()
            .expect_err("setup failed");
        assert_eq!(
            error,
            SandboxError::SetupFailed {
                stage: SetupStage::RootConstruction,
                step: SetupStep::ReadOnlyRemount,
                detail: "Operation not permitted (os error 1)".to_owned(),
            }
        );
    }

    #[test]
    fn a_payload_that_could_not_be_started_is_not_a_setup_failure() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = reporting(&HelperReport::SpawnFailed {
            detail: "No such file or directory (os error 2)".to_owned(),
        });
        let error = sandbox
            .launch(&spec(scratch.path()))
            .unwrap()
            .wait()
            .expect_err("the payload image is absent");
        assert!(matches!(error, SandboxError::SpawnFailed { .. }));
    }

    /// A report is believed on its own terms. A helper that reports a payload
    /// exit and then exits non-zero itself has still told the engine what
    /// happened.
    #[test]
    fn a_report_is_believed_whatever_status_the_helper_itself_exited_with() {
        let scratch = tempfile::tempdir().unwrap();
        let text = encode_report(&HelperReport::Exited { code: 0 });
        let sandbox = stand_in(&format!("printf '%s' '{text}'; exit 42"));
        assert_eq!(
            sandbox
                .launch(&spec(scratch.path()))
                .unwrap()
                .wait()
                .unwrap(),
            TerminalOutcome::Exited { code: 0 }
        );
    }

    #[test]
    fn a_helper_that_says_nothing_readable_is_unavailability_rather_than_a_guess() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in("printf 'not a report'; exit 9");
        let error = sandbox
            .launch(&spec(scratch.path()))
            .unwrap()
            .wait()
            .expect_err("the report cannot be read");
        let unavailability = error.unavailability().expect("the helper is not readable");
        assert_eq!(
            unavailability.reason(),
            UnavailableReason::HelperProtocolMismatch
        );
        assert!(unavailability.diagnosis().contains("exited 9"));
        assert!(unavailability.diagnosis().contains("not a report"));
    }

    /// A helper that dies before the payload-started marker has ended nothing
    /// but setup. Recording a signal here would fabricate a terminal fact for
    /// a Waking that never started.
    #[test]
    fn a_helper_killed_during_setup_never_produced_a_waking() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in("kill -9 $$");
        let error = sandbox
            .launch(&spec(scratch.path()))
            .unwrap()
            .wait()
            .expect_err("a Waking that never started is not a Waking that ended");
        let unavailability = error
            .unavailability()
            .expect("setup's death is unavailability, not a terminal fact");
        assert_eq!(
            unavailability.reason(),
            UnavailableReason::HelperDiedInSetup
        );
        assert!(unavailability.diagnosis().contains("signal 9"));
        assert!(
            unavailability
                .diagnosis()
                .contains("before any payload started")
        );
    }

    /// A stoppable launch hands the helper the framed v7 request, keeps its
    /// standard input open, and delivers one `control stop` frame on request.
    #[test]
    fn a_stoppable_launch_relays_one_stop_frame_to_the_helper() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in(&format!(
            "IFS= read -r header; case \"$header\" in *' 7 '*) ;; *) exit 3 ;; esac; while IFS= read -r line; do [ \"$line\" = 'control stop' ] && break; done; printf '%s%s' '{}' '{}'",
            encode_payload_started(),
            encode_report(&HelperReport::Signalled { signal: 15 })
        ));
        let stop = StopRequest::new();
        let handle = sandbox
            .launch_stoppable(&spec(scratch.path()), &stop)
            .unwrap();
        stop.request();
        assert_eq!(
            handle.wait().unwrap(),
            TerminalOutcome::Signalled { signal: 15 }
        );

        let missing = LinuxNamespaceSandbox::unconfined_at(scratch.path().join("absent"));
        assert!(
            missing
                .launch_stoppable(&spec(scratch.path()), &stop)
                .is_err()
        );
    }

    /// Once the marker is on the pipe, the same kill is the ambiguous end of a
    /// running payload, which is exactly what `Signalled` exists to record.
    #[test]
    fn a_helper_killed_after_the_payload_started_reports_the_signal() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in(&format!(
            "printf '%s' '{}'; kill -9 $$",
            encode_payload_started()
        ));
        assert_eq!(
            sandbox
                .launch(&spec(scratch.path()))
                .unwrap()
                .wait()
                .unwrap(),
            TerminalOutcome::Signalled { signal: 9 }
        );
    }

    /// The backstop is the engine's own ceiling behind stage 2's. A helper
    /// that hangs before the marker must still end, and what it ends is setup:
    /// there is no Waking to have timed out.
    #[test]
    fn a_helper_that_hangs_in_setup_is_ended_and_never_produced_a_waking() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in("sleep 30");
        let spec = SandboxSpec::new(
            scratch.path().to_path_buf(),
            Vec::new(),
            Duration::from_millis(1),
        )
        .scratch_in(PathBuf::from("/engine/scratch/waking"))
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096));
        let error = sandbox
            .launch(&spec)
            .unwrap()
            .wait()
            .expect_err("setup that never ends is not a Waking that timed out");
        let unavailability = error
            .unavailability()
            .expect("setup's death is unavailability, not a terminal fact");
        assert_eq!(
            unavailability.reason(),
            UnavailableReason::HelperDiedInSetup
        );
        assert!(unavailability.diagnosis().contains("backstop"));
        assert!(
            unavailability
                .diagnosis()
                .contains("before any payload started")
        );
    }

    /// And behind a marker, the backstop ends a running payload: a timeout
    /// carrying the ceiling the specification asked for, not the backstop.
    #[test]
    fn a_helper_that_never_reports_after_the_payload_started_is_a_timeout() {
        let scratch = tempfile::tempdir().unwrap();
        let sandbox = stand_in(&format!(
            "printf '%s' '{}'; sleep 30",
            encode_payload_started()
        ));
        let spec = SandboxSpec::new(
            scratch.path().to_path_buf(),
            Vec::new(),
            Duration::from_millis(1),
        )
        .scratch_in(PathBuf::from("/engine/scratch/waking"))
        .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096));
        assert_eq!(
            sandbox.launch(&spec).unwrap().wait().unwrap(),
            TerminalOutcome::TimedOut {
                limit: Duration::from_millis(1)
            },
            "the recorded ceiling is the declared one, not the backstop grace"
        );
    }
}
