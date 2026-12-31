//! The two-stage isolation helper, which is where every namespace, mount,
//! pivot, and Landlock call in GIWRI lives.
//!
//! It is a separate binary rather than a module of the engine for one reason:
//! the engine reaches it through an ordinary `Command::spawn`, so nothing in
//! the composition needs `fork` or `pre_exec`, and every primitive used here is
//! a safe `pub fn`. `unsafe_code = "forbid"` holds workspace-wide, enforced by
//! the compiler rather than asserted.
//!
//! It is also deliberately not a coverage target. Everything the engine
//! reasons about — the request and report encodings, the stage and step
//! vocabulary, the classification of a failure into a host diagnosis, the
//! supervisor — lives in the library and is unit-covered in process. What is
//! left here is kernel behaviour, which no in-process test can exercise and
//! which `tests/kernel_isolation.rs` measures against a real kernel or skips
//! with a reason.
//!
//! ```text
//! stage 1                              stage 2 (PID 1 of the new namespace)
//!   PR_SET_PDEATHSIG                     PR_SET_PDEATHSIG
//!   unshare(user, mount, pid, ipc,       open the routed output files
//!           uts [, net])                 make the mount tree private
//!   setgroups=deny                       tmpfs over the sandbox root
//!   uid_map, gid_map                     project the Runtime userspace
//!   re-exec self as stage 2  ----------> scratch surface at /tmp and home
//!   wait, exit with its status           bind each scope; remount ro
//!                                        minimal /dev; /etc; secrets
//!                                        mount /proc  (before the pivot)
//!                                        pivot_root; detach the old root
//!                                        Landlock; setrlimit; host name
//!                                        spawn the payload as PID 2
//!                                        mark the payload started
//!                                        reap, enforce the ceiling, report
//! ```

use std::process::ExitCode;

/// The engine reaches this helper through an ordinary `Command::spawn` on
/// Linux only; every namespace, mount, and Landlock primitive it uses exists
/// only there. On any other host the binary still compiles — the manifest
/// promises a non-Linux workspace build does — and refuses at runtime rather
/// than pretending an isolation boundary it cannot build.
fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    {
        linux::run()
    }
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("giwri-sandbox-helper builds kernel-enforced isolation and runs on Linux only");
        ExitCode::FAILURE
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use giwri_sandbox::{
        CacheFallback, CacheMount, ETC_FACILITY, HOME_FACILITY, HelperControl, HelperReport,
        InputRouting, NetworkAuthority, OutputRouting, PIVOT_PARKING, ProjectedEntry,
        ResourceCeiling, SCRATCH_STAGING, STOP_REQUEST_GRACE, SandboxSpec, ScopeGrant,
        SecretDelivery, SetupStage, SetupStep, Writability, cache_overlay_refusal,
        decode_any_request, encode_control_frame, encode_payload_started, encode_report_noting,
        encode_request, encode_stop_control_request, projected_entries, read_control_frame,
    };
    use giwri_threshold::process::GroupMember;
    use std::fs::{self, File, OpenOptions};
    use std::io::Write as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _, symlink};
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use nix::mount::{MntFlags, MsFlags, mount, umount2};
    use nix::sched::{CloneFlags, unshare};
    use nix::sys::prctl::set_pdeathsig;
    use nix::sys::resource::{Resource, setrlimit};
    use nix::sys::signal::{Signal, kill};
    use nix::sys::statvfs::statvfs;
    use nix::sys::wait::{WaitPidFlag, WaitStatus, waitpid};
    use nix::unistd::{Pid, chdir, getgid, getuid, pivot_root, sethostname};

    /// The host name every sandbox reports, so a payload cannot read the engine's.
    const SANDBOX_HOST_NAME: &str = "giwri-waking";

    /// How often stage 2 asks whether the payload has ended.
    const REAP_INTERVAL: Duration = Duration::from_millis(2);

    /// The device nodes a payload may reasonably expect, bound from the host's own
    /// `/dev` rather than created, since creating them needs `CAP_MKNOD` the
    /// namespace may not carry.
    const DEVICE_NODES: [&str; 5] = ["null", "zero", "full", "random", "urandom"];

    /// The names in `/dev` for what a process already holds open, each with
    /// what it links to. A shell's process substitution opens `/dev/fd/<n>`.
    const DESCRIPTOR_LINKS: [(&str, &str); 4] = [
        ("fd", "/proc/self/fd"),
        ("stdin", "/proc/self/fd/0"),
        ("stdout", "/proc/self/fd/1"),
        ("stderr", "/proc/self/fd/2"),
    ];

    /// The fixed bound on the sandbox's own root tmpfs.
    ///
    /// Helper hardening rather than a recorded dimension: it is identical for
    /// every sandboxed Waking, like the zero core-file ceiling, and no
    /// envelope states it. What it holds is the root the payload cannot write
    /// to by any path Landlock grants — nothing but mount points, projected
    /// symlinks and the facility directories live here, so a small figure is
    /// ample, and an unbounded root would otherwise default to half of host
    /// memory behind a `/dev` grant.
    /// `docs/waking-resource-ceiling-semantics.md` §8 permits a fixed engine
    /// constant exactly on that condition.
    const ROOT_TMPFS_BYTES: u64 = 16 * 1024 * 1024;

    /// The entry half of the same fixed bound.
    const ROOT_TMPFS_ENTRIES: u64 = 8_192;

    /// Where a payload's POSIX semaphores and shared memory objects live.
    const SHARED_MEMORY: &str = "/dev/shm";

    /// A failure at a named step, which is the whole diagnostic value of this
    /// binary.
    struct StepFailure {
        step: SetupStep,
        detail: String,
    }

    type Staged<T> = Result<T, StepFailure>;

    /// Runs `work`, attributing any failure to `step`.
    fn at<T, E: std::fmt::Display>(step: SetupStep, work: Result<T, E>) -> Staged<T> {
        work.map_err(|error| StepFailure {
            step,
            detail: error.to_string(),
        })
    }

    /// The rest of a v7 request stream: the control frames that may follow
    /// the request, read from the same buffered reader that read it.
    ///
    /// Read through a duplicate of the descriptor rather than through
    /// [`std::io::Stdin`], whose own hidden buffer could hold a frame that
    /// polling the descriptor would never report.
    type Control = std::io::BufReader<File>;

    pub(super) fn run() -> ExitCode {
        // Protocol version 2: the request arrives on standard input rather than in
        // `argv`, because it may carry ephemeral secret delivery and a process's
        // command line is world-readable. A v7 request is framed, and the
        // stream stays open after it for one `control stop`.
        let input = {
            use std::os::fd::AsFd as _;
            std::io::stdin()
                .as_fd()
                .try_clone_to_owned()
                .map(File::from)
        };
        let mut input = match input {
            Ok(input) => std::io::BufReader::new(input),
            Err(error) => {
                return report(&HelperReport::SetupFailed {
                    stage: SetupStage::NamespaceCreation,
                    step: SetupStep::ProtocolDecode,
                    detail: format!("the helper could not read its request: {error}"),
                });
            }
        };
        let (stage, spec, controlled) = match decode_any_request(&mut input) {
            Ok(decoded) => decoded,
            Err(error) => {
                return report(&HelperReport::SetupFailed {
                    stage: SetupStage::NamespaceCreation,
                    step: SetupStep::ProtocolDecode,
                    detail: error.to_string(),
                });
            }
        };
        let control = controlled.then_some(input);

        match stage {
            SetupStage::NamespaceCreation => create_namespaces(&spec, control),
            SetupStage::RootConstruction => construct_root(&spec, control),
        }
    }

    /// Reads control frames until the stream ends, answering a stop with
    /// `stopped`. Anything unreadable ends the reading, never the Waking:
    /// the engine's own forced kill is the backstop for a stop that cannot
    /// be heard.
    fn on_stop(mut control: Control, stopped: impl FnOnce() + Send + 'static) {
        std::thread::spawn(move || {
            if let Ok(Some(HelperControl::Stop)) = read_control_frame(&mut control) {
                stopped();
            }
        });
    }

    fn report(report: &HelperReport) -> ExitCode {
        report_noting(report, &[])
    }

    /// Reports `report`, noting every cache that fell back ahead of it.
    fn report_noting(report: &HelperReport, fallbacks: &[CacheFallback]) -> ExitCode {
        let mut out = std::io::stdout().lock();
        // justification: the report write is the helper's last act on its only
        // channel; a failure here leaves the engine reading an absent or truncated
        // report, which it already classifies as staging ambiguity, and there is
        // no second channel on which the helper could report the write failure.
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        let _ = out.write_all(encode_report_noting(report, fallbacks).as_bytes());
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        let _ = out.flush();
        // A setup failure is a staging failure rather than a Waking, so the exit
        // status is deliberately uninformative: the report is the fact.
        match report {
            HelperReport::Exited { code } => ExitCode::from(u8::try_from(*code).unwrap_or(u8::MAX)),
            _ => ExitCode::FAILURE,
        }
    }

    fn failed(stage: SetupStage, failure: StepFailure) -> ExitCode {
        report(&HelperReport::SetupFailed {
            stage,
            step: failure.step,
            detail: failure.detail,
        })
    }

    // ---------------------------------------------------------------------------
    // Stage 1 — create the namespaces, then become somebody else's parent
    // ---------------------------------------------------------------------------

    /// Creates the namespaces and re-executes this binary inside them.
    ///
    /// The re-exec is what makes the composition work at all. `unshare` with
    /// `CLONE_NEWPID` moves the caller's *subsequent children* into the new PID
    /// namespace rather than the caller, so the process that can mount a procfs
    /// reflecting it, and whose death collapses it, is the next one — not this one.
    fn create_namespaces(spec: &SandboxSpec, control: Option<Control>) -> ExitCode {
        let entered = enter_namespaces(spec, control).map(|(stage_two, relay)| {
            if let Some(relay) = relay {
                relay.serve(&stage_two);
            }
            stage_two.reap()
        });
        match entered {
            Ok(reaped) => match reaped {
                // Stage 2 wrote its report onto the same standard output, so there
                // is nothing to add here; its status is carried through so a
                // supervisor sees one process tree end once.
                Ok(status) => {
                    ExitCode::from(u8::try_from(status.code().unwrap_or(1)).unwrap_or(u8::MAX))
                }
                Err(error) => failed(
                    SetupStage::NamespaceCreation,
                    StepFailure {
                        step: SetupStep::ReExec,
                        detail: error.to_string(),
                    },
                ),
            },
            Err(failure) => failed(SetupStage::NamespaceCreation, failure),
        }
    }

    /// Stage 1's half of a v7 control stream: frames from the engine,
    /// relayed to stage 2, which alone can reach every process in the
    /// namespace.
    ///
    /// Served from stage 1's one thread, because no other exists: after
    /// `unshare(CLONE_NEWPID)` the kernel refuses to create a thread in a
    /// process whose children's PID namespace is not its own. So the loop
    /// asks the engine's stream whether a frame is waiting and stage 2
    /// whether it has ended, in turn, and stops at whichever comes first.
    struct Relay {
        control: Control,
        stage_two: std::process::ChildStdin,
    }

    impl Relay {
        fn serve(mut self, stage_two: &GroupMember) {
            use std::os::fd::AsFd as _;
            loop {
                if stage_two.has_ended() {
                    return;
                }
                let waiting = !self.control.buffer().is_empty() || {
                    let mut watched = [nix::poll::PollFd::new(
                        self.control.get_ref().as_fd(),
                        nix::poll::PollFlags::POLLIN,
                    )];
                    matches!(
                        nix::poll::poll(&mut watched, nix::poll::PollTimeout::from(20_u16)),
                        Ok(ready) if ready > 0
                    )
                };
                if !waiting {
                    continue;
                }
                // A frame, the stream's end, or something unreadable: the
                // last two end the relay, never the Waking, because the
                // engine's own forced kill is the backstop for a stop that
                // cannot be heard.
                if let Ok(Some(HelperControl::Stop)) = read_control_frame(&mut self.control) {
                    // justification: a stage 2 that has already ended cannot
                    // be stopped, and there is nobody else to tell.
                    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                    let _ = self
                        .stage_two
                        .write_all(encode_control_frame(HelperControl::Stop).as_bytes());
                }
                return;
            }
        }
    }

    fn enter_namespaces(
        spec: &SandboxSpec,
        control: Option<Control>,
    ) -> Staged<(GroupMember, Option<Relay>)> {
        at(SetupStep::DeathSignal, set_pdeathsig(Signal::SIGKILL))?;

        // Read the identities before unsharing: afterwards the process sees the
        // namespace's own view, and the map has to be written in the outer terms.
        let uid = getuid();
        let gid = getgid();

        let mut flags = CloneFlags::CLONE_NEWUSER
            | CloneFlags::CLONE_NEWNS
            | CloneFlags::CLONE_NEWPID
            | CloneFlags::CLONE_NEWIPC
            | CloneFlags::CLONE_NEWUTS;
        if spec.network() == NetworkAuthority::Denied {
            // Denial is an empty network namespace: loopback exists but is down, so
            // even a local connection fails immediately with ENETUNREACH rather
            // than hanging. A grant is the absence of this flag, which keeps the
            // engine's own namespace — coarse, and recorded as such.
            flags |= CloneFlags::CLONE_NEWNET;
        }
        at(SetupStep::Unshare, unshare(flags))?;

        // Denying setgroups is a precondition of writing the group map as an
        // unprivileged user, not an optional hardening step.
        at(
            SetupStep::SetgroupsDeny,
            fs::write("/proc/self/setgroups", b"deny"),
        )?;
        at(
            SetupStep::UidMap,
            fs::write("/proc/self/uid_map", format!("0 {uid} 1")),
        )?;
        at(
            SetupStep::GidMap,
            fs::write("/proc/self/gid_map", format!("0 {gid} 1")),
        )?;

        let executable = at(SetupStep::ReExec, std::env::current_exe())?;
        let request = at(
            SetupStep::ReExec,
            if control.is_some() {
                encode_stop_control_request(spec, SetupStage::RootConstruction)
            } else {
                encode_request(spec, SetupStage::RootConstruction)
            },
        )?;
        // Through the crate that owns the boundary, which is what gives this
        // re-exec the busy wait-out it never had: stage 2 is this very binary,
        // and a packaging step or an installer still holding it open for
        // writing would otherwise refuse the whole Waking outright.
        //
        // Leadership is declined, deliberately. Stage 2 must stay in the group
        // stage 1 is in, because that is the group the engine's ceiling
        // signals; a group of its own would make the ceiling unable to reach it.
        //
        // And declining means asking for nothing at all, not asking for the
        // group this stage is already in. The unshare above has happened, so
        // this child is PID 1 of a new PID namespace in which stage 1's group
        // identifier names nothing: a `setpgid` restating it — a no-op anywhere
        // else — is refused with `EPERM`, and the whole Waking is reported as
        // an unavailable sandbox. `start` performs no group operation for
        // exactly this call site's sake.
        let mut stage_two = at(
            SetupStep::ReExec,
            giwri_threshold::process::start(
                Command::new(executable)
                    .stdin(Stdio::piped())
                    // Stage 2 reports onto the same pipe the engine is already reading.
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::null())
                    .env_clear(),
            ),
        )?;
        let mut pipe = at(
            SetupStep::ReExec,
            stage_two
                .take_stdin()
                .ok_or("stage 2 was given no standard input to read"),
        )?;
        at(SetupStep::ReExec, pipe.write_all(request.as_bytes()))?;
        // With a control stream the pipe stays open for the relay; without
        // one it closes here, as it always did.
        let relay = control.map(|control| Relay {
            control,
            stage_two: pipe,
        });
        Ok((stage_two, relay))
    }

    // ---------------------------------------------------------------------------
    // Stage 2 — become PID 1, build the root, confine it, run the payload
    // ---------------------------------------------------------------------------

    fn construct_root(spec: &SandboxSpec, control: Option<Control>) -> ExitCode {
        let (streams, fallbacks) = match build(spec) {
            Ok(built) => built,
            Err(failure) => return failed(SetupStage::RootConstruction, failure),
        };
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(control) = control {
            let stopped = Arc::clone(&stop);
            on_stop(control, move || stopped.store(true, Ordering::SeqCst));
        }
        report_noting(&run_payload(spec, streams, &stop), &fallbacks)
    }

    /// Where the payload's own streams go, opened while the paths still resolve.
    struct Streams {
        input: Option<File>,
        out: Option<File>,
        err: Option<File>,
    }

    fn open(routing: &OutputRouting) -> Staged<Option<File>> {
        match routing {
            OutputRouting::Discard => Ok(None),
            // Opened before the pivot, so the payload inherits a descriptor onto a
            // file whose path it can no longer name, let alone reach.
            OutputRouting::File(path) => at(SetupStep::BindSource, File::create(path)).map(Some),
            // The same place and the same rule, and deliberately not
            // `File::create`: an `O_CREAT` would quietly make an ordinary file
            // if the FIFO the engine promised were missing, and the payload
            // would write into something nobody is draining under a record
            // saying its capture was enforced.
            OutputRouting::Pipe(path) => at(
                SetupStep::BindSource,
                OpenOptions::new().write(true).open(path),
            )
            .map(Some),
        }
    }

    /// Where the payload reads its standard input from, opened here for the
    /// same reason: stage 2's own standard input is the protocol request, so a
    /// payload's is opened for it rather than inherited.
    fn source(routing: &InputRouting) -> Staged<Option<File>> {
        match routing {
            InputRouting::Null => Ok(None),
            InputRouting::File(path) => at(SetupStep::BindSource, File::open(path)).map(Some),
        }
    }

    fn build(spec: &SandboxSpec) -> Staged<(Streams, Vec<CacheFallback>)> {
        at(SetupStep::DeathSignal, set_pdeathsig(Signal::SIGKILL))?;

        let streams = Streams {
            input: source(spec.stdin())?,
            out: open(spec.stdout())?,
            err: open(spec.stderr())?,
        };

        // Nothing this stage mounts may propagate back to the engine's own tree.
        at(
            SetupStep::PrivateRoot,
            mount::<str, str, str, str>(
                None,
                "/",
                None,
                MsFlags::MS_REC | MsFlags::MS_PRIVATE,
                None,
            ),
        )?;

        let root = spec.sandbox_root();
        mount_bounded_tmpfs(
            root,
            "0755",
            ROOT_TMPFS_BYTES,
            ROOT_TMPFS_ENTRIES,
            MsFlags::empty(),
            "root",
            SetupStep::RootTmpfs,
        )?;

        // The realization's base userspace first, so that everything below —
        // GIWRI's own facilities and the workflow's declared scopes — is applied
        // over it rather than under it. What a payload finally sees at a path is
        // whatever was mounted there last.
        for entry in at(SetupStep::RuntimeProjection, projected_entries(spec))? {
            project(root, &entry)?;
        }

        // The scratch surface before the scopes: a scope may be declared
        // beneath the home, and its mount point is made inside the home's own
        // directory. No scope may sit beneath `/tmp`, so nothing here hides one.
        mount_scratch(root, spec)?;

        // Two passes, and the order is load-bearing. A nested read-only scope such
        // as `/app/out` inside `/app` must have its mount point created through the
        // parent's bind while that bind is still writable; remounting the parent
        // read-only first would make the child's `create_dir_all` fail with EROFS
        // on a perfectly valid nested authorization. So every scope is bound first,
        // then the read-only scopes are remounted once all targets exist.
        for scope in spec.scopes() {
            bind_scope(root, scope)?;
        }
        // A cache is its own mount and overlaps no scope, so where it goes
        // among the scopes changes nothing; before the read-only pass keeps
        // its mount point creatable whatever that pass seals.
        let mut fallbacks = Vec::new();
        for cache in spec.caches() {
            if let Some(fallback) = mount_cache(root, cache)? {
                fallbacks.push(fallback);
            }
        }
        for scope in spec.scopes() {
            if scope.writability() == Writability::ReadOnly {
                remount_read_only(root, scope)?;
            }
        }

        bind_devices(root)?;
        mount_shared_memory(root, spec)?;
        compose_etc(root, spec)?;
        deliver_secrets(root, spec.secrets())?;

        // Before the pivot, and this ordering is not stylistic. The kernel refuses
        // a fresh procfs when the mount namespace is owned by a non-initial user
        // namespace and no fully visible procfs is already present; detaching the
        // old root removes the last one. Mounting here still reflects the new PID
        // namespace, because this process is already inside it.
        let proc = root.join("proc");
        at(SetupStep::MountProc, fs::create_dir_all(&proc))?;
        at(
            SetupStep::MountProc,
            mount::<str, Path, str, str>(Some("proc"), &proc, Some("proc"), MsFlags::empty(), None),
        )?;

        pivot(root)?;
        confine(spec, &streams)?;
        Ok((streams, fallbacks))
    }

    /// The overlay options every cache is mounted with.
    ///
    /// `userxattr` because the namespace cannot write `trusted.*`;
    /// `redirect_dir=nofollow` because it is the only redirect mode the kernel
    /// accepts beside `userxattr`, and it still never follows a redirect;
    /// `metacopy=off` and `index=off` so the upper layer holds whole files the
    /// engine can replay without any overlay-private indirection.
    const CACHE_OVERLAY_OPTIONS: &str = "userxattr,redirect_dir=nofollow,metacopy=off,index=off";

    /// Mounts one cache's overlay at its view path, or — when the kernel
    /// refuses it or it reads back with other options — binds the cache's
    /// empty fallback directory there instead and says why.
    ///
    /// A fallback is never a setup failure: the payload runs against an empty
    /// cache, and the engine publishes nothing it wrote. Only a mount point
    /// that cannot be made, or a fallback that cannot be bound, fails setup.
    fn mount_cache(root: &Path, cache: &CacheMount) -> Staged<Option<CacheFallback>> {
        let target = root.join(cache.view_path().as_node().trim_start_matches('/'));
        at(SetupStep::BindTarget, fs::create_dir_all(&target))?;
        let options = format!(
            "lowerdir={},upperdir={},workdir={},{CACHE_OVERLAY_OPTIONS}",
            overlay_path(cache.lower()),
            overlay_path(cache.upper()),
            overlay_path(cache.work()),
        );
        let reason = match mount::<str, Path, str, str>(
            Some("overlay"),
            &target,
            Some("overlay"),
            MsFlags::empty(),
            Some(&options),
        ) {
            Err(error) => format!("the kernel refused the overlay: {error}"),
            Ok(()) => match read_back(&target) {
                None => return Ok(None),
                Some(reason) => {
                    at(SetupStep::Bind, umount2(&target, MntFlags::MNT_DETACH))?;
                    reason
                }
            },
        };
        at(
            SetupStep::Bind,
            mount::<Path, Path, str, str>(
                Some(cache.fallback()),
                &target,
                None,
                MsFlags::MS_BIND | MsFlags::MS_REC,
                None,
            ),
        )?;
        Ok(Some(CacheFallback::new(cache.cache().clone(), reason)))
    }

    /// One directory as an overlay option value: `\`, `,` and `:` are the
    /// option parser's own separators and are escaped.
    fn overlay_path(path: &Path) -> String {
        let mut escaped = String::new();
        for character in path.to_string_lossy().chars() {
            if matches!(character, '\\' | ',' | ':') {
                escaped.push('\\');
            }
            escaped.push(character);
        }
        escaped
    }

    /// Why the overlay at `target` is not the one asked for, or `None` when
    /// its super options satisfy [`cache_overlay_refusal`].
    fn read_back(target: &Path) -> Option<String> {
        let mountinfo = match fs::read_to_string("/proc/self/mountinfo") {
            Ok(text) => text,
            Err(error) => return Some(format!("the overlay's options could not be read: {error}")),
        };
        let wanted = target.to_string_lossy();
        let Some(options) = mountinfo
            .lines()
            .filter_map(|line| {
                let (mounted, rest) = line.split_once(" - ")?;
                let point = mounted.split(' ').nth(4)?;
                (unescape_octal(point) == wanted)
                    .then(|| rest.split(' ').nth(2).unwrap_or_default().to_owned())
            })
            .next_back()
        else {
            return Some("the overlay does not appear among this namespace's mounts".to_owned());
        };
        cache_overlay_refusal(&options)
    }

    /// A mountinfo field with its `\ooo` octal escapes decoded.
    fn unescape_octal(field: &str) -> String {
        let bytes = field.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            let octal = bytes
                .get(index + 1..index + 4)
                .and_then(|digits| std::str::from_utf8(digits).ok())
                .and_then(|digits| u8::from_str_radix(digits, 8).ok());
            match (bytes[index], octal) {
                (b'\\', Some(byte)) => {
                    out.push(byte);
                    index += 4;
                }
                (byte, _) => {
                    out.push(byte);
                    index += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// Reproduces one region of the resolved Runtime realization inside the
    /// private root, read-only and without exception.
    ///
    /// The classification was made in the library, against the realization's own
    /// tree, and this only carries it out: a directory and a file get a mount point
    /// of their own kind and a read-only bind, and a symlink is recreated as the
    /// link it is. Binding a symlink would follow it — `mount(2)` resolves its
    /// arguments — and attach whatever it points at, which is exactly the
    /// indirection a rootfs's `lib64 -> lib` depends on keeping.
    fn project(root: &Path, entry: &ProjectedEntry) -> Staged<()> {
        let inside = |target: &Path| root.join(target.to_string_lossy().trim_start_matches('/'));
        match entry {
            ProjectedEntry::Link { target, link } => {
                let target = inside(target);
                if let Some(parent) = target.parent() {
                    at(SetupStep::RuntimeProjection, fs::create_dir_all(parent))?;
                }
                at(
                    SetupStep::RuntimeProjection,
                    std::os::unix::fs::symlink(link, &target),
                )
            }
            ProjectedEntry::Directory { source, target }
            | ProjectedEntry::File { source, target } => {
                let mount_point = inside(target);
                if let Some(parent) = mount_point.parent() {
                    at(SetupStep::RuntimeProjection, fs::create_dir_all(parent))?;
                }
                if matches!(entry, ProjectedEntry::Directory { .. }) {
                    at(
                        SetupStep::RuntimeProjection,
                        fs::create_dir_all(&mount_point),
                    )?;
                } else {
                    at(SetupStep::RuntimeProjection, File::create(&mount_point))?;
                }
                at(
                    SetupStep::Bind,
                    mount::<Path, Path, str, str>(
                        Some(source),
                        &mount_point,
                        None,
                        MsFlags::MS_BIND | MsFlags::MS_REC,
                        None,
                    ),
                )?;
                // Sealed in the same call that bound it, and recursively, which
                // is where this deliberately parts company with `bind_scope`.
                // A scope needs two passes and a non-recursive remount because a
                // writable scope may be authorized *inside* a read-only one, and
                // flattening the child would deny a granted authorization.
                // Nothing may be authorized inside projected userspace at all:
                // `projected_entries` drops every GIWRI facility from a
                // whole-tree expansion and refuses a scope nested under a
                // projected directory, and `SandboxSpec::validate` refuses an
                // explicit projection that covers a facility or holds a scope —
                // all before this runs. So there is no nested writable mount to
                // preserve here, and a submount the recursive bind carried over
                // is part of the same engine-private tree: this tree is shared
                // by every Waking that resolves the same realization, so a
                // writable "read-only" bind here would let one payload edit the
                // base userspace of all of them.
                at(
                    SetupStep::ReadOnlyRemount,
                    mount::<str, Path, str, str>(
                        None,
                        &mount_point,
                        None,
                        MsFlags::MS_BIND
                            | MsFlags::MS_REC
                            | MsFlags::MS_REMOUNT
                            | MsFlags::MS_RDONLY
                            | locked_flags(&mount_point)?,
                        None,
                    ),
                )
            }
        }
    }

    fn bind_scope(root: &Path, scope: &ScopeGrant) -> Staged<()> {
        let source = scope.host_path();
        // Following symlinks, because `mount` follows them too: the mount point has
        // to be the same kind of thing the bind will actually attach there.
        let metadata = at(SetupStep::BindSource, fs::metadata(source))?;

        // A view path is absolute, portable, and free of `.` and `..`, so this join
        // can never leave the sandbox root.
        let target = root.join(scope.view_path().as_node().trim_start_matches('/'));
        if let Some(parent) = target.parent() {
            at(SetupStep::BindTarget, fs::create_dir_all(parent))?;
        }
        if metadata.is_dir() {
            at(SetupStep::BindTarget, fs::create_dir_all(&target))?;
        } else {
            at(SetupStep::BindTarget, File::create(&target))?;
        }

        at(
            SetupStep::Bind,
            mount::<Path, Path, str, str>(
                Some(source),
                &target,
                None,
                MsFlags::MS_BIND | MsFlags::MS_REC,
                None,
            ),
        )?;

        Ok(())
    }

    /// Remounts an already-bound scope read-only.
    ///
    /// A bind mount does not inherit read-only from the flags of the call that
    /// created it, so a read-only scope needs this second pass. It runs only after
    /// every scope has been bound, so remounting a parent read-only can never
    /// block the creation of a nested child's mount point — the defect a per-scope
    /// remount had when scopes arrive parent-before-child. Without it a read-only
    /// scope is silently writable, which `tests/kernel_isolation.rs` notices.
    ///
    /// The remount is deliberately non-recursive, and that is the other half of
    /// honoring nested authorization. A writable scope granted *inside* a
    /// read-only one — `/app/out` inside `/app` — is its own bind, already in
    /// place when this pass runs, and a recursive remount would mark that child
    /// mount read-only too: a flattening nothing later undoes, because Landlock
    /// can only deny access, never override a read-only mount. Submounts the
    /// initial recursive bind carried over from the host source keep the host's
    /// own mount flags instead of gaining read-only ones, and that is not a
    /// widened authorization: Landlock grants write access only to the scopes
    /// the specification declared writable, so everything else under a
    /// read-only scope stays write-denied whatever its mount flags say.
    fn remount_read_only(root: &Path, scope: &ScopeGrant) -> Staged<()> {
        let target = root.join(scope.view_path().as_node().trim_start_matches('/'));
        at(
            SetupStep::ReadOnlyRemount,
            mount::<str, Path, str, str>(
                None,
                &target,
                None,
                MsFlags::MS_BIND
                    | MsFlags::MS_REMOUNT
                    | MsFlags::MS_RDONLY
                    | locked_flags(&target)?,
                None,
            ),
        )
    }

    /// The flags a bind at `target` inherited from its source and may not
    /// shed.
    ///
    /// Inside a user namespace the kernel locks `nosuid`, `nodev` and `noexec`
    /// on a bind whose source carried them, and refuses with `EPERM` a remount
    /// that does not restate them — so a read-only scope from a `nosuid,nodev`
    /// tmpfs such as `/dev/shm` could never be sealed. Restating them only keeps
    /// what the source already imposed; the atime flags need no restating,
    /// because a bind remount that names none keeps the mount's own.
    fn locked_flags(target: &Path) -> Staged<MsFlags> {
        use nix::sys::statvfs::FsFlags;
        let held = at(SetupStep::ReadOnlyRemount, statvfs(target))?.flags();
        Ok([
            (FsFlags::ST_NOSUID, MsFlags::MS_NOSUID),
            (FsFlags::ST_NODEV, MsFlags::MS_NODEV),
            (FsFlags::ST_NOEXEC, MsFlags::MS_NOEXEC),
        ]
        .into_iter()
        .filter(|(observed, _)| held.contains(*observed))
        .fold(MsFlags::empty(), |flags, (_, restated)| flags | restated))
    }

    /// Builds the engine-provided scratch surface — the payload's `/tmp` and
    /// its home — from the per-Waking directory the engine created and named.
    ///
    /// The surface is staged once and exposed twice: its `tmp/` is bound at
    /// `/tmp` and its `home/` at the home facility, and the staging mount is
    /// then detached, leaving the two binds as the only ways to reach it. So
    /// the engine's one bound covers both, and the root tmpfs stays something
    /// the payload cannot write. Only [`stage_scratch`] knows what backs the
    /// surface; everything after it is the same whatever that is.
    fn mount_scratch(root: &Path, spec: &SandboxSpec) -> Staged<()> {
        let staging = root.join(SCRATCH_STAGING);
        stage_scratch(&staging, spec)?;
        for (within, mode, exposed) in [
            ("tmp", 0o1777, Path::new("/tmp")),
            ("home", 0o755, Path::new(HOME_FACILITY)),
        ] {
            let source = staging.join(within);
            at(SetupStep::ScratchSurface, fs::create_dir(&source))?;
            at(
                SetupStep::ScratchSurface,
                fs::set_permissions(&source, fs::Permissions::from_mode(mode)),
            )?;
            let target = root.join(exposed.to_string_lossy().trim_start_matches('/'));
            at(SetupStep::ScratchSurface, fs::create_dir_all(&target))?;
            at(
                SetupStep::ScratchSurface,
                mount::<Path, Path, str, str>(Some(&source), &target, None, MsFlags::MS_BIND, None),
            )?;
        }
        at(
            SetupStep::ScratchSurface,
            umount2(&staging, MntFlags::MNT_DETACH),
        )?;
        at(SetupStep::ScratchSurface, fs::remove_dir(&staging))
    }

    /// Stages the scratch surface at `staging`: a bind of the host directory
    /// the engine created for this Waking beneath its own state directory.
    ///
    /// Disk rather than memory, so that many Wakings running at once do not
    /// each pin their scratch in host RAM, and on the state directory's own
    /// filesystem. The helper establishes no bound here: the engine watches the
    /// directory and stops the payload over it
    /// (`docs/waking-resource-ceiling-semantics.md` §8). Not recursive: the
    /// directory is the engine's own and nothing is mounted beneath it.
    fn stage_scratch(staging: &Path, spec: &SandboxSpec) -> Staged<()> {
        let Some(directory) = spec.scratch_directory() else {
            return Err(StepFailure {
                step: SetupStep::ScratchSurface,
                detail: "the request named no scratch directory".to_owned(),
            });
        };
        at(SetupStep::ScratchSurface, fs::create_dir_all(staging))?;
        at(
            SetupStep::ScratchSurface,
            mount::<Path, Path, str, str>(Some(directory), staging, None, MsFlags::MS_BIND, None),
        )
    }

    /// Writes GIWRI's generated `/etc` from the fixed template the
    /// specification states; nothing is read from the host.
    ///
    /// The directory lives on the root tmpfs, which the payload cannot write:
    /// Landlock grants it nothing here. An image's own `/etc` entries are
    /// already there, projected first; GIWRI's files are written beside them,
    /// in place of the names they replace.
    fn compose_etc(root: &Path, spec: &SandboxSpec) -> Staged<()> {
        let etc = root.join(ETC_FACILITY.trim_start_matches('/'));
        at(SetupStep::EtcFacility, fs::create_dir_all(&etc))?;
        for (name, content) in spec.etc_files() {
            let mut file = at(
                SetupStep::EtcFacility,
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o644)
                    .open(etc.join(name)),
            )?;
            at(SetupStep::EtcFacility, file.write_all(&content))?;
        }
        Ok(())
    }

    /// Mounts one bounded tmpfs at `target` and refuses if the kernel did not
    /// take the bound.
    ///
    /// Two surfaces are mounted this way: the sandbox's own root and the
    /// payload's `/dev/shm`. The mount is the mechanism: a tmpfs
    /// `size=`/`nr_inodes=` bound holds across every process the payload
    /// starts and needs no `setrlimit` slot. The verification afterwards is not
    /// belt-and-braces: a kernel that accepted the mount while ignoring the
    /// options would leave the filesystem defaulting to half of host memory,
    /// which is what the bound exists to prevent, so neither is ever mounted
    /// without being read back.
    ///
    /// `step` is what a failure of either half is attributed to.
    fn mount_bounded_tmpfs(
        target: &Path,
        mode: &str,
        bytes: u64,
        entries: u64,
        flags: MsFlags,
        surface: &str,
        step: SetupStep,
    ) -> Staged<()> {
        at(
            step,
            mount::<str, Path, str, str>(
                Some("tmpfs"),
                target,
                Some("tmpfs"),
                flags,
                Some(&format!("mode={mode},size={bytes},nr_inodes={entries}")),
            ),
        )?;

        let observed = at(step, statvfs(target))?;
        // The kernel rounds `size=` up to whole pages and reports the result in
        // blocks, so the comparison is "no larger than asked for, rounded up"
        // rather than an equality that a page size would break. A mount that
        // ignored the option reports half of host memory and fails this by a
        // wide margin. One smaller than asked for did not take it either: a size
        // past the kernel's own page count wraps to zero, which a tmpfs reads as
        // no bound at all and reports as zero blocks.
        let blocks = observed.fragment_size().saturating_mul(observed.blocks());
        let page = nix::unistd::sysconf(nix::unistd::SysconfVar::PAGE_SIZE)
            .ok()
            .flatten()
            .and_then(|size| u64::try_from(size).ok())
            .unwrap_or(4_096);
        let admitted = bytes.saturating_add(page);
        if blocks > admitted || blocks < bytes || observed.files() != entries {
            return Err(StepFailure {
                step,
                detail: format!(
                    "the {surface} tmpfs was asked for {bytes} bytes over {entries} entries and \
                     reports {blocks} bytes over {} entries; this kernel did not take the bound",
                    observed.files()
                ),
            });
        }
        Ok(())
    }

    fn bind_devices(root: &Path) -> Staged<()> {
        let dev = root.join("dev");
        at(SetupStep::DeviceNodes, fs::create_dir_all(&dev))?;
        for node in DEVICE_NODES {
            let target = dev.join(node);
            at(SetupStep::DeviceNodes, File::create(&target))?;
            at(
                SetupStep::DeviceNodes,
                mount::<PathBuf, Path, str, str>(
                    Some(&PathBuf::from("/dev").join(node)),
                    &target,
                    None,
                    MsFlags::MS_BIND,
                    None,
                ),
            )?;
        }
        for (name, held) in DESCRIPTOR_LINKS {
            at(SetupStep::DeviceNodes, symlink(held, dev.join(name)))?;
        }
        Ok(())
    }

    /// Mounts the payload's private `/dev/shm`, bounded as the request states.
    ///
    /// Its own tmpfs, so nothing written there counts against the root's bound
    /// or reaches another Waking, and `noexec` because it holds shared data
    /// rather than programs. The mount namespace takes it away with the Waking.
    fn mount_shared_memory(root: &Path, spec: &SandboxSpec) -> Staged<()> {
        let Some(bound) = spec.shared_memory() else {
            return Err(StepFailure {
                step: SetupStep::SharedMemory,
                detail: "the request stated no shared memory bound".to_owned(),
            });
        };
        let target = root.join(SHARED_MEMORY.trim_start_matches('/'));
        at(SetupStep::SharedMemory, fs::create_dir(&target))?;
        mount_bounded_tmpfs(
            &target,
            "1777",
            bound.bytes(),
            bound.entries(),
            MsFlags::MS_NOSUID | MsFlags::MS_NODEV | MsFlags::MS_NOEXEC,
            "/dev/shm",
            SetupStep::SharedMemory,
        )
    }

    /// Mounts the private secret facility and writes the ephemeral files into it.
    ///
    /// `docs/runtime-environment-and-secret-semantics.md` §8.0 requires exactly
    /// this shape for a sandboxed realization: a GIWRI-created facility on the
    /// sandbox's own private `tmpfs`, owner-only, holding owner-read/write files.
    /// Because it is a `tmpfs` inside this mount namespace, the secret never
    /// touches the host filesystem and dies with the namespace — there is no
    /// cleanup step that could fail to run.
    fn deliver_secrets(root: &Path, secrets: &SecretDelivery) -> Staged<()> {
        let Some(facility) = secrets.facility() else {
            return Ok(());
        };
        // A view path is absolute and free of `.` and `..`, so this join stays
        // within the sandbox root.
        let target = root.join(facility.as_node().trim_start_matches('/'));
        at(SetupStep::SecretFacility, fs::create_dir_all(&target))?;
        at(
            SetupStep::SecretFacility,
            mount::<str, Path, str, str>(
                Some("tmpfs"),
                &target,
                Some("tmpfs"),
                MsFlags::empty(),
                Some("mode=0700"),
            ),
        )?;
        // The mount carries the mode, but a pre-existing mount point would not, and
        // the directory a payload sees must be owner-only either way.
        at(
            SetupStep::SecretFacility,
            fs::set_permissions(&target, fs::Permissions::from_mode(0o700)),
        )?;

        for (name, value) in secrets.files() {
            let path = target.join(name);
            let mut file = at(
                SetupStep::SecretFacility,
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    // Set at creation, so the file is never momentarily more
                    // readable than §8.0 permits.
                    .mode(0o600)
                    .open(&path),
            )?;
            at(
                SetupStep::SecretFacility,
                file.write_all(value.expose_for_delivery().as_bytes()),
            )?;
        }
        Ok(())
    }

    /// Pivots into the constructed root and removes the old one from the mount
    /// namespace entirely.
    ///
    /// `chroot` would leave the old root reachable through any retained descriptor.
    /// `pivot_root` followed by a detaching unmount does not: after this there is
    /// no mount in the namespace through which the engine's filesystem exists.
    fn pivot(root: &Path) -> Staged<()> {
        let parked = root.join(PIVOT_PARKING);
        at(SetupStep::PivotRoot, fs::create_dir_all(&parked))?;
        at(SetupStep::PivotRoot, pivot_root(root, &parked))?;
        at(SetupStep::PivotRoot, chdir("/"))?;

        let parked = PathBuf::from("/").join(PIVOT_PARKING);
        at(
            SetupStep::DetachOldRoot,
            umount2(&parked, MntFlags::MNT_DETACH),
        )?;
        at(SetupStep::DetachOldRoot, fs::remove_dir(&parked))?;
        Ok(())
    }

    /// The order here is load-bearing in both directions.
    ///
    /// The ceilings and the host name come first, while this process still
    /// holds the construction namespace's authority: `sethostname` needs
    /// `CAP_SYS_ADMIN` over a UTS namespace owned by *that* user namespace, and
    /// the capabilities the identity boundary clears would not be there to
    /// spend afterwards.
    ///
    /// Landlock comes last, after the identity boundary, and that is a measured
    /// constraint rather than a preference. The ruleset grants write access to
    /// `/tmp`, the home, `/dev` and the writable scopes only, so once `restrict_self` has
    /// run, opening `/proc/self/setgroups`, `/proc/self/uid_map` or
    /// `/proc/self/gid_map` for write is denied with `EACCES` — the nested map
    /// can only be written before the ruleset exists. Landlock itself needs no
    /// privilege and is inherited across the transition, so applying it as the
    /// payload identity confines the payload exactly as applying it earlier
    /// would have.
    fn confine(spec: &SandboxSpec, streams: &Streams) -> Staged<()> {
        for (ceiling, value) in spec.ceilings() {
            let resource = match ceiling {
                ResourceCeiling::CpuSeconds => Resource::RLIMIT_CPU,
                ResourceCeiling::AddressSpaceBytes => Resource::RLIMIT_AS,
                ResourceCeiling::FileSizeBytes => Resource::RLIMIT_FSIZE,
                ResourceCeiling::OpenFiles => Resource::RLIMIT_NOFILE,
                ResourceCeiling::Processes => Resource::RLIMIT_NPROC,
                ResourceCeiling::CoreFileBytes => Resource::RLIMIT_CORE,
            };
            at(
                SetupStep::ResourceCeiling,
                setrlimit(resource, *value, *value),
            )?;
        }

        at(SetupStep::HostName, sethostname(SANDBOX_HOST_NAME))?;
        enter_payload_identity(spec)?;
        apply_landlock(spec, streams)?;
        at(
            SetupStep::WorkingDirectory,
            chdir(spec.working_directory().as_node()),
        )?;
        Ok(())
    }

    /// Separates construction-root from the identity handed to arbitrary payload
    /// code. Every setup action that spends construction authority has run by
    /// this point; the nested map turns stage 2's namespace-local root into the
    /// explicitly selected identity while preserving the outer
    /// invoking-account mapping, so a write through a writable scope still
    /// lands owned by the invoking host account.
    ///
    /// The ordinary identity drops every capability before Landlock and the
    /// working directory follow. Namespace root keeps only capabilities of its
    /// nested user namespace; the mount namespace remains owned by its parent.
    /// `setgroups` is denied before the single gid map in either case, so no
    /// host supplementary group is ever mapped into the payload identity.
    fn enter_payload_identity(spec: &SandboxSpec) -> Staged<()> {
        at(
            SetupStep::PayloadUserNamespace,
            unshare(CloneFlags::CLONE_NEWUSER),
        )?;
        at(
            SetupStep::PayloadSetgroupsDeny,
            fs::write("/proc/self/setgroups", b"deny"),
        )?;
        at(
            SetupStep::PayloadUidMap,
            fs::write(
                "/proc/self/uid_map",
                format!("{} 0 1", spec.payload_identity().uid()),
            ),
        )?;
        at(
            SetupStep::PayloadGidMap,
            fs::write(
                "/proc/self/gid_map",
                format!("{} 0 1", spec.payload_identity().gid()),
            ),
        )?;

        // A newly created user namespace grants capabilities to its creator.
        // The default payload identity has no use for them, so every set is
        // cleared, bounding included. Explicit namespace root keeps these
        // capabilities, which are scoped to this nested user namespace.
        //
        // The order within this loop is load-bearing. Clearing the bounding set
        // is `PR_CAPBSET_DROP` once per capability, and the kernel gates each
        // drop on `CAP_SETPCAP` being effective in the current user namespace.
        // The namespace this stage just created still grants it, so the ceiling
        // must fall before Effective and Permitted give that authority up.
        if spec.payload_identity() == giwri_grammar::PayloadIdentity::User {
            for set in [
                caps::CapSet::Bounding,
                caps::CapSet::Inheritable,
                caps::CapSet::Ambient,
                caps::CapSet::Effective,
                caps::CapSet::Permitted,
            ] {
                at(SetupStep::PayloadCapabilities, caps::clear(None, set))?;
            }
        }
        Ok(())
    }

    /// Applies the Landlock ruleset, which is load-bearing rather than defence in
    /// depth.
    ///
    /// Mount topology alone leaves the sandbox's own tmpfs root writable: a payload
    /// can create files anywhere in the pivoted root that no read-only bind covers.
    /// The S11 spike measured exactly that, and measured the ruleset closing it at
    /// no observable cost. A kernel that will not enforce it is therefore a
    /// degraded configuration to be reported, not one to proceed on.
    fn apply_landlock(spec: &SandboxSpec, streams: &Streams) -> Staged<()> {
        use landlock::{
            ABI, Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
            RulesetStatus,
        };

        let abi = ABI::V5;
        let mut ruleset = at(
            SetupStep::Landlock,
            Ruleset::default()
                .handle_access(AccessFs::from_all(abi))
                .and_then(Ruleset::create),
        )?;

        let readable = at(
            SetupStep::Landlock,
            PathFd::new("/").map(|fd| PathBeneath::new(fd, AccessFs::from_read(abi))),
        )?;
        ruleset = at(SetupStep::Landlock, ruleset.add_rule(readable))?;

        let mut writable: Vec<PathBuf> = vec![
            PathBuf::from("/tmp"),
            PathBuf::from(HOME_FACILITY),
            // The mount, not the `/dev` it stands in: see the note below.
            PathBuf::from(SHARED_MEMORY),
        ];
        writable.extend(
            spec.scopes()
                .iter()
                .filter(|scope| scope.writability() == Writability::Writable)
                .map(|scope| PathBuf::from(scope.view_path().as_node())),
        );
        // Whatever stands at a cache's path — its overlay or its fallback —
        // is writable by the payload, and nothing beside it is.
        writable.extend(
            spec.caches()
                .iter()
                .map(|cache| PathBuf::from(cache.view_path().as_node())),
        );
        for path in writable {
            let rule = at(
                SetupStep::Landlock,
                PathFd::new(&path).map(|fd| PathBeneath::new(fd, AccessFs::from_all(abi))),
            )?;
            ruleset = at(SetupStep::Landlock, ruleset.add_rule(rule))?;
        }

        // `/dev` is a plain directory on the root tmpfs, so a whole-directory
        // grant would let a payload create entries beside the device nodes and
        // grow that tmpfs. One rule per bound node instead, which R0 measured
        // as leaving each node writable while denying a sibling.
        //
        // `from_file` rather than `from_all`, and that spelling is the whole
        // point: anchoring directory-only accesses on a regular file makes the
        // crate drop them and report `PartiallyEnforced`, which the
        // `NotEnforced`-only check below would accept without a word.
        // `from_file` carries only the accesses a node can have, so these rules
        // keep whatever status the directory rules report.
        for node in DEVICE_NODES {
            let path = PathBuf::from("/dev").join(node);
            let rule = at(
                SetupStep::Landlock,
                PathFd::new(&path).map(|fd| PathBeneath::new(fd, AccessFs::from_file(abi))),
            )?;
            ruleset = at(SetupStep::Landlock, ruleset.add_rule(rule))?;
        }

        // The streams the payload inherits stand outside its root, so opening
        // one again by `/dev/stdout` needs a rule of its own. Each allows only
        // what the inherited descriptor already does: the input file is the
        // engine's, and nothing here may let a payload write it.
        for (stream, access) in [
            (&streams.input, AccessFs::ReadFile),
            (&streams.out, AccessFs::WriteFile),
            (&streams.err, AccessFs::WriteFile),
        ] {
            if let Some(stream) = stream {
                ruleset = at(
                    SetupStep::Landlock,
                    ruleset.add_rule(PathBeneath::new(stream, access)),
                )?;
            }
        }

        let status = at(SetupStep::Landlock, ruleset.restrict_self())?;
        if status.ruleset == RulesetStatus::NotEnforced {
            return Err(StepFailure {
                step: SetupStep::Landlock,
                detail: "the kernel would not enforce the ruleset; Landlock requires Linux 5.13 \
                     or later with landlock in /sys/kernel/security/lsm"
                    .to_owned(),
            });
        }
        Ok(())
    }

    // ---------------------------------------------------------------------------
    // The payload, and this namespace's duty as its init
    // ---------------------------------------------------------------------------

    fn run_payload(spec: &SandboxSpec, streams: Streams, stop: &AtomicBool) -> HelperReport {
        let Some((program, arguments)) = spec.argv().split_first() else {
            // The no-payload form. Every setup step above has run; there is simply
            // nothing to start, which is exactly what the availability probe wants
            // to establish on a host whose sandbox contains no executable.
            return HelperReport::Exited { code: 0 };
        };

        let mut launching = Command::new(program);
        launching
            .args(arguments)
            .stdin(streams.input.map_or_else(Stdio::null, Stdio::from))
            .stdout(streams.out.map_or_else(Stdio::null, Stdio::from))
            .stderr(streams.err.map_or_else(Stdio::null, Stdio::from))
            .env_clear()
            .envs(spec.environment())
            .envs(
                spec.secrets()
                    .environment()
                    .iter()
                    .map(|(name, value)| (name, value.expose_for_delivery())),
            );
        // Through the crate that owns the boundary, not a bare spawn. This is
        // the exec of a JUST-MATERIALIZED image, so it is the one most exposed
        // to `ETXTBSY`: any process that forked while the engine was still
        // writing the view holds an inherited descriptor to it until its own
        // exec clears the close-on-exec flag. Refusing here would report that
        // race as a Waking that could not be started.
        //
        // Leadership is declined. The payload stays in the group stage two is
        // in, which is the group the engine's ceiling addresses; a group of its
        // own would put it beyond the only thing that can end it.
        //
        // And it is the payload start, because this vector is authored: a
        // `/proc/self` name in it means the payload's own process.
        let payload = giwri_threshold::process::start_payload(&mut launching);
        let payload = match payload {
            Ok(payload) => Pid::from_raw(i32::try_from(payload.pid()).unwrap_or(i32::MAX)),
            Err(error) => {
                return HelperReport::SpawnFailed {
                    detail: error.to_string(),
                };
            }
        };

        // The payload exists from this instant, so the marker goes onto the
        // engine's pipe before supervision begins. If this stage dies without
        // reporting — killed with the namespace, or ended by the engine's
        // backstop — the marker is what lets the engine record the ambiguous
        // end of a running Waking rather than fabricate one for a Waking that
        // never started.
        //
        // The discards are deliberate: the payload is already running, and a
        // broken engine pipe must not abort the supervision duty this stage
        // owes it — the report write would fail the same way, and the
        // engine's backstop already classifies a helper it cannot hear.
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(encode_payload_started().as_bytes());
            let _ = out.flush();
        }

        supervise(payload, spec.timeout(), stop)
    }

    /// Reaps as this namespace's init until the payload ends or the ceiling does.
    ///
    /// Waiting on `-1` rather than on the payload alone is what makes this an init:
    /// anything the payload orphans is reparented here and must be collected, or
    /// the namespace fills with zombies. The ceiling's kill is addressed to `-1`
    /// too, which inside a PID namespace reaches every process in it — including
    /// whatever the payload double-forked away — and cannot reach anything outside.
    ///
    /// A stop request is answered the same way, in the same loop: `SIGTERM`
    /// to every process in the namespace once, then `SIGKILL` once
    /// [`STOP_REQUEST_GRACE`] has run out. What the payload then did is
    /// reported as observed; the engine's stop claim, not this report,
    /// decides that the Waking was cancelled.
    fn supervise(payload: Pid, limit: Duration, stop: &AtomicBool) -> HelperReport {
        let deadline = Instant::now() + limit;
        let mut forced_at = None;
        loop {
            if forced_at.is_none() && stop.load(Ordering::SeqCst) {
                // justification: as for the ceiling's kill below — `kill(-1)`
                // from this namespace's init reaches every process in it and
                // nothing outside, which no process-group signal can say.
                #[cfg_attr(
                    dylint_lib = "giwri_lints",
                    allow(raw_process_syscall_outside_threshold)
                )]
                let _ = kill(Pid::from_raw(-1), Signal::SIGTERM);
                forced_at = Some(Instant::now() + STOP_REQUEST_GRACE);
            }
            if forced_at.is_some_and(|forced| Instant::now() >= forced) {
                #[cfg_attr(
                    dylint_lib = "giwri_lints",
                    allow(raw_process_syscall_outside_threshold)
                )]
                let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);
            }
            // justification: this is not the collection of a child anything in
            // `giwri-threshold` holds a handle to, and there is nothing there
            // that could express it. `GroupMember::reap` and
            // `GroupLeader::reap` each collect the one child their handle was
            // started with; this process is PID 1 of the payload's own PID
            // namespace and its duty is to collect whatever is reparented onto
            // it — anything the payload orphaned, which it never held a handle
            // to and could not name. Waiting on `-1` is what makes this an
            // init, and the neighbouring `kill(-1)` states the same case for
            // the same reason.
            #[cfg_attr(
                dylint_lib = "giwri_lints",
                allow(raw_process_syscall_outside_threshold)
            )]
            let collected = waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG));
            match collected {
                Ok(WaitStatus::Exited(pid, code)) if pid == payload => {
                    return HelperReport::Exited { code };
                }
                Ok(WaitStatus::Signaled(pid, signal, _)) if pid == payload => {
                    return HelperReport::Signalled {
                        signal: signal as i32,
                    };
                }
                // Somebody else's child, or nobody yet: keep reaping.
                Ok(_) => {}
                Err(error) => {
                    return HelperReport::SetupFailed {
                        stage: SetupStage::RootConstruction,
                        step: SetupStep::ProtocolDecode,
                        detail: format!("the sandbox init could not reap: {error}"),
                    };
                }
            }
            if Instant::now() >= deadline {
                // justification: this is not a process-group signal and there
                // is nothing in `giwri-threshold` that could express it. This
                // process is PID 1 of the payload's own PID namespace, and
                // `kill(-1)` from there addresses every process in that
                // namespace — every session and every group inside it, which
                // is exactly the guarantee the namespace backend rests on. A
                // group end would reach strictly less.
                #[cfg_attr(
                    dylint_lib = "giwri_lints",
                    allow(raw_process_syscall_outside_threshold)
                )]
                let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);
                return HelperReport::TimedOut {
                    limit_ms: u64::try_from(limit.as_millis()).unwrap_or(u64::MAX),
                };
            }
            std::thread::sleep(REAP_INTERVAL);
        }
    }
}
