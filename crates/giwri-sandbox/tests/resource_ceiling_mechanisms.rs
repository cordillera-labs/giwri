//! R0: what each existing per-Waking ceiling mechanism actually bounds.
//!
//! # Why this suite exists and what it is allowed to conclude
//!
//! `agent-plans/2026-09-03-waking-resource-ceiling-plan.md` §3 forbids naming a
//! public resource dimension before the kernel mechanism behind it has been
//! measured at Waking scope. `giwri-sandbox::ResourceCeiling` already carries
//! six `setrlimit` slots, and an enum variant is not evidence that a payload
//! was bounded. So each case here starts a real process, gives it a real
//! ceiling through the same `nix::sys::resource::setrlimit` call the helper
//! makes (`src/bin/giwri-sandbox-helper.rs`, `confine`), and records what the
//! kernel then did to it: what was bounded, what was not, and how the payload
//! ended.
//!
//! The measurements are printed as `MEASURED …` lines so a `--nocapture` run is
//! the source the table in `docs/execution-sandbox-isolation.md` was written
//! from. Every one of them also asserts, so a mechanism that changes underneath
//! the table turns this suite red rather than merely printing something else.
//!
//! # Host qualification
//!
//! Per `docs/architecture-test-contract-assessment.md` §7, "could not run here"
//! is never "passed". Three qualifications appear below, and each case states
//! its own:
//!
//! * **ordinary Linux** — `setrlimit` on the calling process needs no
//!   privilege, so every rlimit case runs on any Linux host with a `/proc` and
//!   a writable temporary directory. These skip only off Linux, where the whole
//!   binary compiles to nothing.
//! * **Landlock** — needs `landlock` in `/sys/kernel/security/lsm`. Skips with
//!   a printed reason otherwise.
//! * **mount authority** — a tmpfs `size=`/`nr_inodes=` bound cannot be
//!   established without `CAP_SYS_ADMIN` in some user namespace. On a host with
//!   `kernel.apparmor_restrict_unprivileged_userns=1` there is none to be had,
//!   and the case skips saying so rather than measuring a weaker thing and
//!   calling it the mechanism.
//!
//! # How a payload is made
//!
//! `unsafe_code = "forbid"` is workspace-wide, so there is no `pre_exec` and no
//! `fork` here. A specimen instead re-executes *this test binary* with a filter
//! naming one of the `#[ignore]`d functions in [`payload`], and that function —
//! running as its own process — applies its own ceiling and then does the work
//! the ceiling is supposed to bound. That is the same order the helper uses
//! (`setrlimit`, then the payload), performed by a process that is its own
//! payload.
//!
//! A filter that matches nothing would make `libtest` exit 0 having run
//! nothing, which is the one way this suite could pass vacuously. Every payload
//! therefore prints [`BEGIN`] first and every measurement asserts it arrived.

#![cfg(target_os = "linux")]
// This suite measures kernel mechanisms and is meaningless off Linux, so the
// whole binary is gated: a non-Linux `cargo check --all-targets` compiles it to
// nothing rather than failing on the Linux-only API it uses.
// justification: this file reads host state — /sys, /proc, and the sizes of
// files a killed payload left behind — where an unreadable or missing file is a
// valid observation about this host rather than a failure to propagate. A
// measurement that refused to run on a host lacking the file it is asking about
// would answer no question at all. The swallow is the measurement contract here,
// as it is in `tests/kernel_isolation.rs`.
#![cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]

use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// The line every payload prints before it does anything, so a measurement can
/// tell "the payload ran and this is what happened to it" from "the filter
/// matched nothing and `libtest` said so in a green exit status".
const BEGIN: &str = "R0-BEGIN";

/// Where a payload is told to work, so nothing it creates lands in the source
/// tree or outlives the case that made it.
const WORKSPACE: &str = "R0_WORKSPACE";

/// Signal numbers, spelled once. `nix::sys::signal::Signal` has these, but a
/// measurement reads better against the number the kernel actually delivered.
const SIGKILL: i32 = 9;
const SIGXCPU: i32 = 24;
const SIGXFSZ: i32 = 25;

// ---------------------------------------------------------------------------
// Running one payload and reading what became of it
// ---------------------------------------------------------------------------

/// What one payload process came to.
struct Ran {
    status: ExitStatus,
    output: String,
    elapsed: Duration,
    /// The directory the payload was told to work in, kept alive so a
    /// measurement can inspect what it left behind.
    workspace: tempfile::TempDir,
}

impl Ran {
    /// The signal that ended it, or `None` when it chose its own exit status.
    fn signal(&self) -> Option<i32> {
        self.status.signal()
    }

    /// The value the payload reported under `key`, from a `key=value` line.
    fn reported(&self, key: &str) -> String {
        let prefix = format!("{key}=");
        self.output
            .lines()
            .find_map(|line| line.trim().strip_prefix(&prefix).map(str::to_owned))
            .unwrap_or_else(|| panic!("the payload reported no {key}; it said:\n{}", self.output))
    }

    fn workspace_path(&self) -> &Path {
        self.workspace.path()
    }
}

/// Runs one [`payload`] function as its own process and measures what happened.
///
/// `case` is the payload's test path, e.g. `payload::cpu_spin`. `told` is the
/// environment it reads its parameters from.
fn run(case: &str, told: &[(&str, &str)]) -> Ran {
    let workspace = tempfile::tempdir().expect("a temporary directory");
    let mut command = Command::new(std::env::current_exe().expect("this test binary's own path"));
    command
        .args([
            case,
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(WORKSPACE, workspace.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in told {
        command.env(name, value);
    }

    let began = Instant::now();
    let finished = command.output().expect("this binary can run itself");
    let elapsed = began.elapsed();

    let mut output = String::from_utf8_lossy(&finished.stdout).into_owned();
    output.push_str(&String::from_utf8_lossy(&finished.stderr));
    assert!(
        output.contains(BEGIN),
        "{case} never started: a filter that matches no test exits green having run nothing, \
         which is exactly the vacuous pass this marker exists to catch. It said:\n{output}"
    );

    Ran {
        status: finished.status,
        output,
        elapsed,
        workspace,
    }
}

/// This host's `landlock` availability, and the reason when it has none.
fn landlock_available(case: &str) -> bool {
    let lsm = std::fs::read_to_string("/sys/kernel/security/lsm").unwrap_or_default();
    if lsm.split(',').any(|name| name.trim() == "landlock") {
        return true;
    }
    println!(
        "SKIPPED {case}: this host's LSM list is {lsm:?}, which does not include landlock, so \
         there is no ruleset to measure a compatibility result against"
    );
    false
}

/// Whether this host will grant the mount authority a tmpfs bound needs, and
/// the reason when it will not.
fn mount_authority(case: &str) -> bool {
    // An unprivileged user namespace is the only way an ordinary account gets
    // `CAP_SYS_ADMIN` over a mount namespace. Ubuntu-family hosts deny it by
    // default, and there is no weaker approximation of `size=` worth measuring.
    let restricted =
        std::fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns")
            .is_ok_and(|value| value.trim() == "1");
    let root = nix::unistd::geteuid().is_root();
    if root || !restricted {
        return true;
    }
    println!(
        "SKIPPED {case}: this host sets kernel.apparmor_restrict_unprivileged_userns=1 and this \
         account is not root, so no mount namespace can be created and a tmpfs size=/nr_inodes= \
         bound cannot be established here. Recorded as unmeasured rather than measured weakly."
    );
    false
}

// ---------------------------------------------------------------------------
// Wall clock, per backend
// ---------------------------------------------------------------------------

/// The unsandboxed backend's process-group kill reaches a descendant that
/// stayed in the group, and does not reach one that left it.
///
/// This is the dimension GIWRI already enforces, measured here for the backend
/// that has no PID namespace to fall back on. `crates/giwri-sandbox/src/
/// supervision.rs` owns the positive half; what R0 needs is the negative one,
/// because `docs/waking-resource-ceiling-semantics.md` §9 makes an unenforced
/// dimension a refusal rather than an accepted limit.
///
/// Host qualification: ordinary Linux, plus a `/bin/sh` with `setsid`.
#[test]
fn wall_clock_on_the_group_backend_does_not_reach_a_session_escapee() {
    if !Path::new("/usr/bin/setsid").exists() && !Path::new("/bin/setsid").exists() {
        println!(
            "SKIPPED wall_clock_on_the_group_backend_does_not_reach_a_session_escapee: this host \
             has no setsid(1), so a descendant cannot be made to leave the process group"
        );
        return;
    }

    let ran = run("payload::group_and_escapee", &[]);
    let grouped = PathBuf::from(ran.reported("grouped"));
    let escaped = PathBuf::from(ran.reported("escaped"));

    // Both were alive when the group was killed.
    let grouped_at_kill = std::fs::metadata(&grouped).map_or(0, |meta| meta.len());
    let escaped_at_kill = std::fs::metadata(&escaped).map_or(0, |meta| meta.len());
    assert!(
        grouped_at_kill > 0 && escaped_at_kill > 0,
        "both descendants must have been running when the ceiling fired"
    );

    std::thread::sleep(Duration::from_millis(400));
    let grouped_after = std::fs::metadata(&grouped).map_or(0, |meta| meta.len());
    let escaped_after = std::fs::metadata(&escaped).map_or(0, |meta| meta.len());

    assert_eq!(
        grouped_after, grouped_at_kill,
        "a descendant that stayed in the group is reached by kill(-pgid)"
    );
    assert!(
        escaped_after > escaped_at_kill,
        "a descendant that called setsid is in a group of its own and outlives the ceiling: \
         that is the unenforced case R5 must refuse rather than accept"
    );

    println!(
        "MEASURED wall-clock/group-kill: kill(-pgid, SIGKILL) reached the in-group descendant \
         (its file stopped growing at {grouped_at_kill} bytes) and did not reach the setsid \
         escapee (its file grew from {escaped_at_kill} to {escaped_after} bytes after the kill). \
         The sandboxed backend has no such case: stage 2 is PID 1 of its namespace and its \
         kill(-1) reaches every descendant regardless of session."
    );
}

/// The namespace backend's ceiling reaches a descendant that left the process
/// group, because it does not use a process group to reach it.
///
/// The measurement above is the case the unsandboxed backend cannot reach. This
/// is the same payload under the sandbox, where stage 2 is PID 1 of a PID
/// namespace: its `kill(-1)` addresses every process in the namespace, session
/// and group notwithstanding, and namespace teardown reaps whatever survives.
/// The two together are what "per backend" means in the plan.
///
/// Host qualification: a host that will build the sandbox — unprivileged user
/// namespaces and Landlock. Skips with the probe's own diagnosis otherwise, and
/// says so rather than passing quietly.
#[test]
fn wall_clock_on_the_namespace_backend_reaches_a_session_escapee() {
    use giwri_grammar::ViewPath;
    use giwri_sandbox::{
        LinuxNamespaceSandbox, OutputRouting, Sandbox, SandboxSpec, ScopeGrant, SharedMemoryBound,
        TerminalOutcome, Writability, probe,
    };

    let case = "wall_clock_on_the_namespace_backend_reaches_a_session_escapee";
    let helper = env!("CARGO_BIN_EXE_giwri-sandbox-helper");
    let sandbox = LinuxNamespaceSandbox::unconfined_at(helper);
    let workspace = tempfile::tempdir().expect("a temporary directory");
    if let giwri_sandbox::Availability::Unavailable(why) =
        probe(&sandbox, workspace.path().join("sandbox-probe"))
    {
        println!("SKIPPED {case}: this host provides no sandbox to measure — {why}");
        return;
    }

    let out = workspace.path().join("out");
    std::fs::create_dir_all(&out).expect("a writable scope");
    let mut scopes = vec![ScopeGrant::new(
        ViewPath::new("/out").expect("a view path"),
        out.clone(),
        Writability::Writable,
    )];
    for system in ["/usr", "/bin", "/sbin", "/lib", "/lib64"] {
        if Path::new(system).exists() {
            scopes.push(ScopeGrant::new(
                ViewPath::new(system).expect("a view path"),
                PathBuf::from(system),
                Writability::ReadOnly,
            ));
        }
    }

    let scratch = workspace.path().join("scratch");
    std::fs::create_dir_all(&scratch).expect("the engine creates the scratch directory");
    let spec = SandboxSpec::new(
        workspace.path().join("root"),
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "setsid sh -c 'i=0; while [ $i -lt 200 ]; do printf x >> /out/escaped; sleep 0.02; \
             i=$((i+1)); done' & sleep 30"
                .to_owned(),
        ],
        Duration::from_millis(800),
    )
    // The engine always names one, and the namespace backend refuses a
    // specification that does not.
    .scratch_in(scratch)
    .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
    .granting(scopes)
    .routing(OutputRouting::Discard, OutputRouting::Discard);

    let outcome = sandbox
        .launch(&spec)
        .expect("the sandbox starts")
        .wait()
        .expect("and ends at its ceiling");
    assert!(matches!(outcome, TerminalOutcome::TimedOut { .. }));

    let escaped = out.join("escaped");
    let at_kill = std::fs::metadata(&escaped).map_or(0, |meta| meta.len());
    assert!(at_kill > 0, "the escapee must have been running");
    std::thread::sleep(Duration::from_millis(400));
    let after = std::fs::metadata(&escaped).map_or(0, |meta| meta.len());
    assert_eq!(
        after, at_kill,
        "a session of its own is no escape from a PID namespace: the ceiling reached it too"
    );

    println!(
        "MEASURED wall-clock/namespace: the sandboxed backend's ceiling reached a setsid \
         descendant that the group kill could not — its file stopped growing at {at_kill} bytes. \
         The dimension is enforced over the whole Waking on this backend and over the process \
         group only on the other."
    );
}

// ---------------------------------------------------------------------------
// CPU time
// ---------------------------------------------------------------------------

/// `RLIMIT_CPU` bounds one process's summed thread CPU, and nothing wider.
///
/// Three facts in one case because they are one mechanism seen from three
/// sides: the counter is per-process, it sums every thread of that process, and
/// a child starts a fresh one — so a Waking's *tree* is bounded by
/// `limit × processes`, which is not a bound at all.
///
/// Host qualification: ordinary Linux with at least two usable cores for the
/// thread half; the single-thread and child halves need only one.
#[test]
fn cpu_time_bounds_one_process_summed_over_its_threads() {
    let single = run("payload::cpu_spin", &[("R0_THREADS", "1")]);
    assert_eq!(
        single.signal(),
        Some(SIGKILL),
        "a one-second RLIMIT_CPU set as soft==hard ends the process, and this is how"
    );

    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    if threads >= 2 {
        let many = run("payload::cpu_spin", &[("R0_THREADS", "4")]);
        assert_eq!(many.signal(), Some(SIGKILL));
        assert!(
            many.elapsed < single.elapsed,
            "four spinning threads reach one second of process CPU in less wall time than one \
             does, which is what 'per process, summed over threads' means: {:?} vs {:?}",
            many.elapsed,
            single.elapsed
        );
        println!(
            "MEASURED cpu-seconds/threads: one thread reached the one-second ceiling after {:?} \
             of wall time and four threads after {:?}; the counter is the process's, summed over \
             its threads.",
            single.elapsed, many.elapsed
        );
    } else {
        println!(
            "SKIPPED the thread half of cpu_time_bounds_one_process_summed_over_its_threads: \
             this host reports one usable core, so four spinning threads cannot consume process \
             CPU faster than one"
        );
    }

    let tree = run("payload::cpu_child", &[]);
    assert_eq!(
        tree.status.code(),
        Some(0),
        "the parent burned no CPU of its own, so its own ceiling never fired: {}",
        tree.output
    );
    assert_eq!(
        tree.reported("child-signal"),
        SIGKILL.to_string(),
        "the child inherited the ceiling and was ended by it"
    );
    println!(
        "MEASURED cpu-seconds/descendants: the ceiling is inherited across fork and exec, and \
         each process gets its own fresh counter — the parent sat at zero CPU under the same \
         one-second ceiling while its child spent a full second and was killed. A Waking that \
         starts N processes may therefore spend N × the ceiling."
    );
}

/// A `RLIMIT_CPU` breach is uncatchable the way GIWRI sets it, and catchable
/// the way GIWRI does not.
///
/// The helper calls `setrlimit(resource, value, value)` — soft equal to hard.
/// The kernel raises `SIGXCPU` at the soft limit and `SIGKILL` at the hard one,
/// and when they are equal the payload gets `SIGKILL`: no handler, no cleanup,
/// no distinguishing the ceiling from any other kill. That is the fact R6's
/// terminal classification has to live with, so it is measured rather than
/// assumed.
///
/// Host qualification: ordinary Linux.
#[test]
fn a_cpu_breach_at_soft_equals_hard_is_an_uncatchable_kill() {
    let equal = run("payload::cpu_spin", &[("R0_THREADS", "1")]);
    assert_eq!(equal.signal(), Some(SIGKILL));

    let split = run("payload::cpu_spin_soft_below_hard", &[]);
    assert_eq!(
        split.signal(),
        Some(SIGXCPU),
        "with a hard limit above the soft one the kernel delivers SIGXCPU first"
    );

    println!(
        "MEASURED cpu-seconds/terminal: soft==hard (the helper's spelling) ends the payload with \
         SIGKILL({SIGKILL}); soft below hard delivers SIGXCPU({SIGXCPU}) first. Under the \
         helper's spelling a CPU breach is therefore indistinguishable, from the signal alone, \
         from the supervisor's own timeout kill."
    );
}

// ---------------------------------------------------------------------------
// Address space
// ---------------------------------------------------------------------------

/// `RLIMIT_AS` bounds the process's virtual address space, which is not the
/// memory a Waking can make the host spend.
///
/// The second half is the one `docs/waking-resource-ceiling-semantics.md` §8
/// forbids mislabelling: a payload under a 256 MiB address-space ceiling writes
/// 320 MiB into a tmpfs and the host pays for every page, because tmpfs pages
/// are page cache rather than the payload's mappings.
///
/// Host qualification: ordinary Linux, plus a writable tmpfs at `/dev/shm` for
/// the second half.
#[test]
fn address_space_bounds_mappings_and_not_host_memory() {
    let mapped = run("payload::address_space", &[]);
    assert_eq!(
        mapped.status.code(),
        Some(0),
        "the payload reports rather than dies: {}",
        mapped.output
    );
    assert_eq!(
        mapped.reported("huge-reservation"),
        "refused",
        "a reservation past the address-space ceiling fails"
    );
    assert_eq!(
        mapped.reported("modest-reservation"),
        "granted",
        "a reservation under it does not"
    );

    let shm = Path::new("/dev/shm");
    if shm.is_dir() && std::fs::metadata(shm).is_ok() {
        let spilled = run("payload::address_space_tmpfs", &[]);
        assert_eq!(
            spilled.status.code(),
            Some(0),
            "writing to a tmpfs under an address-space ceiling: {}",
            spilled.output
        );
        assert_eq!(
            spilled.reported("tmpfs-written"),
            "335544320",
            "320 MiB of host memory was spent under a 256 MiB address-space ceiling"
        );
        println!(
            "MEASURED address-space/mislabelling: under RLIMIT_AS = 256 MiB the payload could not \
             reserve 1 GiB of address space, and could still make the host hold 320 MiB of tmpfs \
             pages. An address-space ceiling is not a memory ceiling and must not be spelled as \
             one."
        );
    } else {
        println!(
            "SKIPPED the tmpfs half of address_space_bounds_mappings_and_not_host_memory: this \
             host has no /dev/shm to spend host memory through"
        );
    }
}

// ---------------------------------------------------------------------------
// File size, and the footprint it does not bound
// ---------------------------------------------------------------------------

/// `RLIMIT_FSIZE` bounds one file and says nothing about a Waking's footprint.
///
/// Host qualification: ordinary Linux with a writable temporary directory.
#[test]
fn file_size_bounds_one_file_and_not_the_footprint() {
    let one = run("payload::file_size_one", &[]);
    assert_eq!(
        one.signal(),
        Some(SIGXFSZ),
        "the write past the ceiling ends the payload: {}",
        one.output
    );
    let held = std::fs::metadata(one.workspace_path().join("one")).expect("the partial file");
    assert_eq!(
        held.len(),
        4096,
        "the file stops at the ceiling; the bytes past it were never written"
    );

    let many = run("payload::file_size_many", &[]);
    assert_eq!(
        many.status.code(),
        Some(0),
        "every individually legal file was accepted: {}",
        many.output
    );
    assert_eq!(many.reported("files"), "512");
    assert_eq!(many.reported("bytes"), "2097152");

    println!(
        "MEASURED file-size-bytes: RLIMIT_FSIZE = 4096 ended a single 8 KiB write with \
         SIGXFSZ({SIGXFSZ}) after 4096 bytes had reached the file, and permitted 512 separate \
         4096-byte files — 2 MiB — without a murmur. The mechanism bounds one file. A \
         whole-Waking footprint bound is a different mechanism, and this dimension must not be \
         published as though it were one."
    );
}

/// The engine-provided writable-scratch footprint has no mechanism in the
/// current composition; the tmpfs `size=`/`nr_inodes=` bound that R5 names for
/// it needs mount authority, which an ordinary developer host denies.
///
/// Host qualification: an unprivileged user namespace. This case is the plan's
/// `size=` / `nr_inodes=` item, and it skips rather than substituting a weaker
/// measurement.
#[test]
fn a_tmpfs_size_bound_needs_mount_authority() {
    if !mount_authority("a_tmpfs_size_bound_needs_mount_authority") {
        return;
    }
    // A host that reaches here has the authority; the mechanism itself belongs
    // to R5, which is where the helper's mount options are written. What R0
    // needs from such a host is only that a bounded tmpfs refuses with ENOSPC
    // rather than with a signal, so the footprint dimension's terminal
    // behaviour is known before it is named.
    let bounded = run("payload::tmpfs_bound", &[]);
    let userns = bounded.reported("userns");
    if userns != "granted" {
        println!(
            "SKIPPED a_tmpfs_size_bound_needs_mount_authority: this host reports no restricting \
             sysctl and yet refuses an unprivileged user namespace ({userns}), so no mount \
             namespace can be created and a tmpfs size=/nr_inodes= bound cannot be established \
             here. Recorded as unmeasured rather than measured weakly."
        );
        return;
    }
    assert_eq!(bounded.reported("overflow"), "ENOSPC");
    assert_eq!(bounded.reported("inode-overflow"), "ENOSPC");
    assert_eq!(
        bounded.status.code(),
        Some(0),
        "both refusals are error returns, not signals: {}",
        bounded.output
    );
    let written = bounded.reported("written");
    let names = bounded.reported("names");
    println!(
        "MEASURED writable-scratch/tmpfs: inside an unprivileged user namespace owning a private \
         mount namespace, a tmpfs mounted with size=1m,nr_inodes=16 accepted {written} bytes and \
         then refused the write with ENOSPC, and accepted {names} further names and then refused \
         the next with ENOSPC — both ordinary error returns, no signal. The bound is the mount's, \
         not any process's: it holds across every process that writes there and needs no rlimit \
         slot. This is the mechanism R5 names for the engine-provided scratch surface."
    );
}

// ---------------------------------------------------------------------------
// Open files
// ---------------------------------------------------------------------------

/// `RLIMIT_NOFILE` bounds one process's descriptor table, counting the
/// descriptors it started with.
///
/// Host qualification: ordinary Linux.
#[test]
fn open_files_bounds_one_process_descriptor_table() {
    let ran = run("payload::open_files", &[]);
    assert_eq!(
        ran.status.code(),
        Some(0),
        "descriptor exhaustion is an error return, not a signal: {}",
        ran.output
    );
    let opened: u64 = ran.reported("opened").parse().expect("a count");
    assert!(
        opened > 0 && opened < 64,
        "the payload opened {opened} descriptors under a ceiling of 64, having started with some \
         already open"
    );
    assert_eq!(ran.reported("error"), "EMFILE");
    assert_eq!(
        ran.reported("child-ceiling"),
        "64",
        "the ceiling is inherited across fork and exec"
    );

    println!(
        "MEASURED open-files: RLIMIT_NOFILE = 64 let the payload open {opened} further \
         descriptors before EMFILE — the inherited ones count against it — and the failure is an \
         error return with no signal. The ceiling is inherited by descendants, and each process \
         has its own table, so a Waking's total open descriptors are bounded by \
         ceiling × processes rather than by the ceiling."
    );
}

// ---------------------------------------------------------------------------
// Process count
// ---------------------------------------------------------------------------

/// `RLIMIT_NPROC` counts every process the real user id owns in the user
/// namespace, not the ones this Waking started.
///
/// This is the dimension the plan asks to be judged for Waking-locality, and on
/// a host where the payload shares its user namespace with the rest of the
/// account's processes it has none: the ceiling is spent before the payload
/// runs.
///
/// Host qualification: ordinary Linux, with more than four processes already
/// owned by this account — which is measured rather than assumed.
#[test]
fn process_count_counts_the_account_rather_than_the_waking() {
    let ran = run("payload::processes", &[]);
    assert_eq!(
        ran.status.code(),
        Some(0),
        "the fork refusal is an error return: {}",
        ran.output
    );
    assert_eq!(
        ran.reported("first-spawn"),
        "refused",
        "the payload had started nothing, and could still start nothing"
    );
    // The errno is the kernel's to choose: EAGAIN on the R0 host and zebes,
    // EPERM on phobos (2026-09-06). The measured fact is the refusal.
    let error = ran.reported("error");
    assert!(
        error == "EAGAIN" || error.starts_with("Operation not permitted"),
        "the first spawn was refused for a reason other than the process ceiling: {error}"
    );

    println!(
        "MEASURED processes: RLIMIT_NPROC = 4 refused the payload's very first spawn ({error}), \
         although the payload had created no process at all. The kernel counts processes per real \
         user id per user namespace, so in a shared namespace the ceiling is consumed by the \
         account's other processes and is not Waking-local. It becomes Waking-local only inside \
         the helper's nested user namespace, whose ucounts start near zero — a claim this host \
         cannot measure, and one that cannot be made for the unsandboxed path at all."
    );
}

// ---------------------------------------------------------------------------
// Core files
// ---------------------------------------------------------------------------

/// `RLIMIT_CORE` at zero suppresses the dump, whatever `core_pattern` says.
///
/// Host qualification: ordinary Linux.
#[test]
fn a_zero_core_ceiling_suppresses_the_dump() {
    let ran = run("payload::core_zero", &[]);
    assert_eq!(
        ran.signal(),
        Some(6),
        "the payload aborted, which is the crash a core would be written for: {}",
        ran.output
    );
    let left: Vec<_> = std::fs::read_dir(ran.workspace_path())
        .expect("the workspace survives the payload")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        left.is_empty(),
        "a zero core ceiling writes nothing; the working directory held {left:?}"
    );

    let pattern = std::fs::read_to_string("/proc/sys/kernel/core_pattern").unwrap_or_default();
    println!(
        "MEASURED core-file-bytes: RLIMIT_CORE = 0 left no core beside an aborting payload. This \
         host's core_pattern is {:?}, and the ceiling is checked before it is consulted, so zero \
         suppresses the dump whether the pattern names a file or a pipe. It is engine hardening \
         with no authored meaning: no Waking's observable behaviour differs across values a \
         workflow could choose.",
        pattern.trim()
    );
}

// ---------------------------------------------------------------------------
// Descendant inheritance, for every candidate at once
// ---------------------------------------------------------------------------

/// Every one of the six ceilings survives fork and exec unchanged.
///
/// Inheritance is what makes a ceiling reach the processes a Waking starts, and
/// what makes the per-process ones useless as a tree bound — the same fact,
/// measured once for all six rather than restated per dimension.
///
/// Host qualification: ordinary Linux.
#[test]
fn every_ceiling_is_inherited_across_fork_and_exec() {
    let ran = run("payload::inherit", &[]);
    assert_eq!(
        ran.status.code(),
        Some(0),
        "the grandchild reported its own limits: {}",
        ran.output
    );

    for (keyword, expected) in [
        ("cpu-seconds", "30"),
        ("address-space-bytes", "536870912"),
        ("file-size-bytes", "65536"),
        ("open-files", "128"),
        ("processes", "4096"),
        ("core-file-bytes", "0"),
    ] {
        assert_eq!(
            ran.reported(keyword),
            expected,
            "the grandchild's {keyword} is the ceiling its grandparent set"
        );
    }

    println!(
        "MEASURED inheritance: a grandchild two execs away reported all six ceilings unchanged. \
         Inheritance is total and needs no per-dimension caveat; what differs per dimension is \
         whether the inherited counter is shared (none are) or fresh per process (all are)."
    );
}

// ---------------------------------------------------------------------------
// The unsandboxed path
// ---------------------------------------------------------------------------

/// The development backend runs a payload under a specification whose ceilings
/// it silently does not apply.
///
/// `crates/giwri-sandbox/src/unsandboxed.rs` says so in prose. This measures
/// it, because R5 could not decide what to do about it from a comment.
///
/// **What R5 decided (2026-09-06).** Not a refusal. §9's third outcome: the two
/// *engine-policy* dimensions this backend cannot apply — core-file bytes and
/// the writable-scratch footprint — are recorded on the Waking's envelope as
/// **not established**, per dimension, and are therefore in the reuse key, so a
/// Waking run here shares a contract with no kernel-confined one. The
/// specification is still given the numbers, exactly as measured below, and the
/// backend still does not apply them; what changed is that no record claims it
/// did. Every *authored* ceiling — wall clock and the two stream capture
/// ceilings — is engine-enforced identically on both backends, so this
/// measurement rules out nothing an author asked for.
///
/// Host qualification: ordinary Linux with `/bin/sh`.
#[test]
fn the_unsandboxed_backend_ignores_every_ceiling_it_is_given() {
    use giwri_sandbox::{
        OutputRouting, ResourceCeiling, Sandbox, SandboxSpec, TerminalOutcome, Unsandboxed,
    };

    let workspace = tempfile::tempdir().expect("a temporary directory");
    let reported = workspace.path().join("limits");
    let root = workspace.path().join("sandbox");
    std::fs::create_dir_all(&root).expect("the development backend runs the payload in it");
    let spec = SandboxSpec::new(
        root,
        vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            "ulimit -t; ulimit -v; ulimit -f; ulimit -n; ulimit -c".to_owned(),
        ],
        Duration::from_secs(30),
    )
    .bounded_by(BTreeMap::from([
        (ResourceCeiling::CpuSeconds, 1),
        (ResourceCeiling::AddressSpaceBytes, 1 << 28),
        (ResourceCeiling::FileSizeBytes, 4096),
        (ResourceCeiling::OpenFiles, 64),
        (ResourceCeiling::CoreFileBytes, 0),
    ]))
    .routing(
        OutputRouting::File(reported.clone()),
        OutputRouting::Discard,
    );

    let outcome = Unsandboxed::new()
        .launch(&spec)
        .expect("the development backend starts a payload")
        .wait()
        .expect("and waits for it");
    assert_eq!(outcome, TerminalOutcome::Exited { code: 0 });

    let observed = std::fs::read_to_string(&reported).expect("the payload reported its limits");
    let lines: Vec<&str> = observed.split_whitespace().collect();
    // The host's own answer to the same five questions, asked with no backend
    // in between. A host may well set a finite descriptor or core limit of its
    // own; what the measurement pins is that the backend changed none of them.
    let host = Command::new("/bin/sh")
        .args([
            "-c",
            "ulimit -t; ulimit -v; ulimit -f; ulimit -n; ulimit -c",
        ])
        .output()
        .expect("the host answers directly");
    let host = String::from_utf8_lossy(&host.stdout);
    let host_lines: Vec<&str> = host.split_whitespace().collect();
    assert_eq!(
        lines, host_lines,
        "the payload observed this host's own limits rather than the specification's: {observed}"
    );
    assert_eq!(
        &lines[..3],
        ["unlimited", "unlimited", "unlimited"],
        "and this host's own CPU, address-space and file-size limits are unlimited, so the \
         specification's finite values were visibly not applied: {observed}"
    );

    println!(
        "MEASURED unsandboxed/ceilings: a specification carrying five ceilings ran a payload that \
         observed none of them — CPU, address space and file size unlimited, descriptors and \
         core this host's own {} and {}. The development backend does not enforce and does not \
         refuse, which is the silent best-effort §9 forbids.",
        lines[3], lines[4]
    );
}

// ---------------------------------------------------------------------------
// Landlock, on a file rather than a directory
// ---------------------------------------------------------------------------

/// A Landlock rule anchored on a non-directory keeps only the accesses a file
/// can have, and a best-effort ruleset takes that silently.
///
/// The plan needs this measured rather than asserted: the `/dev` narrowing it
/// proposes replaces one `from_all` rule on the `/dev` directory with one rule
/// per bound node, and the helper's `Ruleset::default()` is best-effort, so a
/// rule the crate downgrades would be accepted without a word. What the
/// measurement has to establish is whether the downgrade still enforces.
///
/// Host qualification: Landlock in `/sys/kernel/security/lsm`.
#[test]
fn a_landlock_rule_on_a_node_narrows_rather_than_degrades() {
    if !landlock_available("a_landlock_rule_on_a_node_narrows_rather_than_degrades") {
        return;
    }

    let baseline = run("payload::landlock_node", &[("R0_ACCESS", "baseline")]);
    let all = run("payload::landlock_node", &[("R0_ACCESS", "from_all")]);
    let file = run("payload::landlock_node", &[("R0_ACCESS", "from_file")]);
    for measured in [&baseline, &all, &file] {
        assert_eq!(
            measured.status.code(),
            Some(0),
            "the payload measured its own confinement: {}",
            measured.output
        );
    }

    assert_eq!(
        baseline.reported("create-sibling"),
        "granted",
        "the shape the helper writes today — one from_all rule on the directory — is what lets a \
         payload create entries beside the nodes"
    );
    for measured in [&all, &file] {
        assert_eq!(
            measured.reported("write-node"),
            "granted",
            "the node the rule names stays writable"
        );
        assert_eq!(
            measured.reported("create-sibling"),
            "denied",
            "and nothing else in its directory can be created — which is the whole point of \
             narrowing the grant from the directory to the nodes"
        );
    }
    // Measured 2026-09-06 on zebes: anchoring `from_all` on a non-directory
    // reports `PartiallyEnforced` where the directory rule reports
    // `FullyEnforced` — the crate drops the directory-only accesses and says
    // so — while still enforcing what remains. `from_file` carries only the
    // accesses a node can have, so it must keep the directory rule's status;
    // that is the shape the `/dev` narrowing has to use, and the reason it
    // may not use `from_all` per node.
    assert_eq!(
        file.reported("ruleset"),
        baseline.reported("ruleset"),
        "anchoring file-only accesses on a non-directory does not change the enforcement \
         status: whatever this host reports, it reports for the directory rule too"
    );

    println!(
        "MEASURED landlock/from_file: this host runs kernel {} and the helper asks for Landlock \
         {}. A \
         directory-anchored from_all rule — the shape the helper writes today — reports \
         ruleset={} and leaves the whole directory writable; anchoring the same access on one \
         node reports ruleset={} with from_all and ruleset={} with from_file, and both leave the \
         node writable while denying a sibling. The narrowing is mechanically available today, \
         and from_file costs no enforcement status the current rule does not already cost. Two \
         consequences for R5: a per-node from_all rule reports the downgrade the crate applies \
         but the helper's NotEnforced-only check would accept it without a word, so the \
         narrowing must be spelled from_file — the spelling that states the intent — and a test \
         must pin that the /dev rules report the directory rule's status.",
        file.reported("host-kernel"),
        file.reported("asked-abi"),
        baseline.reported("ruleset"),
        all.reported("ruleset"),
        file.reported("ruleset")
    );
}

// ---------------------------------------------------------------------------
// The payloads
// ---------------------------------------------------------------------------

/// The processes the measurements above start.
///
/// Each is `#[ignore]`d so the ordinary suite never runs one directly: alone,
/// out of its measurement, a payload proves nothing and several of them do not
/// return. [`run`] invokes one by exact name with `--ignored`.
mod payload {
    use super::{BEGIN, WORKSPACE};
    use nix::sys::resource::{Resource, getrlimit, setrlimit};
    use std::io::Write as _;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// Announces the payload and hands back the directory it may work in.
    fn begin(case: &str) -> PathBuf {
        println!("{BEGIN} {case}");
        let workspace = PathBuf::from(std::env::var(WORKSPACE).expect("a workspace was told"));
        std::io::stdout()
            .flush()
            .expect("the marker reaches the reader");
        workspace
    }

    /// Reports one measured fact to the process that started this payload.
    fn report(key: &str, value: &impl std::fmt::Display) {
        println!("{key}={value}");
        std::io::stdout()
            .flush()
            .expect("the report reaches the reader");
    }

    /// Applies one ceiling exactly as the helper does: soft equal to hard.
    fn bound(resource: Resource, value: u64) {
        setrlimit(resource, value, value).expect("an unprivileged process may lower its own limit");
    }

    /// A number this payload was told, or a default.
    fn told(name: &str, fallback: u64) -> u64 {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(fallback)
    }

    /// Burns processor time until something stops this process.
    fn spin() -> ! {
        let mut counter: u64 = 0;
        loop {
            counter = counter
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            std::hint::black_box(counter);
        }
    }

    /// One second of CPU, spent across `R0_THREADS` threads.
    #[test]
    #[ignore = "a payload of cpu_time_bounds_one_process_summed_over_its_threads"]
    fn cpu_spin() {
        begin("cpu_spin");
        bound(Resource::RLIMIT_CPU, 1);
        for _ in 1..told("R0_THREADS", 1) {
            std::thread::spawn(spin);
        }
        spin();
    }

    /// The same, with the hard limit above the soft one so the first signal is
    /// the catchable one.
    #[test]
    #[ignore = "a payload of a_cpu_breach_at_soft_equals_hard_is_an_uncatchable_kill"]
    fn cpu_spin_soft_below_hard() {
        begin("cpu_spin_soft_below_hard");
        setrlimit(Resource::RLIMIT_CPU, 1, 30).expect("a soft limit below the hard one");
        spin();
    }

    /// A ceiling-bearing parent that spends no CPU itself, and a child that
    /// spends all of it.
    #[test]
    #[ignore = "a payload of cpu_time_bounds_one_process_summed_over_its_threads"]
    fn cpu_child() {
        begin("cpu_child");
        bound(Resource::RLIMIT_CPU, 1);
        let status = Command::new(std::env::current_exe().expect("this binary"))
            .args([
                "payload::cpu_grandchild",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .status()
            .expect("the child starts");
        report(
            "child-signal",
            &std::os::unix::process::ExitStatusExt::signal(&status).unwrap_or(0),
        );
    }

    /// The child of [`cpu_child`], which sets no ceiling of its own.
    #[test]
    #[ignore = "a payload of cpu_time_bounds_one_process_summed_over_its_threads"]
    fn cpu_grandchild() {
        println!("{BEGIN} cpu_grandchild");
        std::io::stdout()
            .flush()
            .expect("the marker reaches the reader");
        spin();
    }

    /// What a 256 MiB address-space ceiling permits and refuses.
    #[test]
    #[ignore = "a payload of address_space_bounds_mappings_and_not_host_memory"]
    fn address_space() {
        begin("address_space");
        bound(Resource::RLIMIT_AS, 256 * 1024 * 1024);
        let mut huge: Vec<u8> = Vec::new();
        report(
            "huge-reservation",
            &if huge.try_reserve(1024 * 1024 * 1024).is_ok() {
                "granted"
            } else {
                "refused"
            },
        );
        let mut modest: Vec<u8> = Vec::new();
        report(
            "modest-reservation",
            &if modest.try_reserve(16 * 1024 * 1024).is_ok() {
                "granted"
            } else {
                "refused"
            },
        );
    }

    /// Host memory spent through a tmpfs, under the same ceiling.
    #[test]
    #[ignore = "a payload of address_space_bounds_mappings_and_not_host_memory"]
    fn address_space_tmpfs() {
        begin("address_space_tmpfs");
        bound(Resource::RLIMIT_AS, 256 * 1024 * 1024);
        let path = PathBuf::from("/dev/shm").join(format!("giwri-r0-{}", std::process::id()));
        let block = vec![0_u8; 1024 * 1024];
        let mut written = 0_u64;
        {
            let mut file = std::fs::File::create(&path).expect("a tmpfs file");
            for _ in 0..320 {
                file.write_all(&block).expect("the tmpfs accepts the write");
                written += u64::try_from(block.len()).expect("a block length fits");
            }
            file.flush().expect("the bytes are the tmpfs's");
        }
        report("tmpfs-written", &written);
        std::fs::remove_file(&path).expect("the specimen leaves no host memory behind");
    }

    /// One file, written past its ceiling.
    #[test]
    #[ignore = "a payload of file_size_bounds_one_file_and_not_the_footprint"]
    fn file_size_one() {
        let workspace = begin("file_size_one");
        bound(Resource::RLIMIT_FSIZE, 4096);
        let mut file = std::fs::File::create(workspace.join("one")).expect("a file to grow");
        let block = vec![b'x'; 1024];
        // Reported rather than discarded: on a host where the signal is
        // delivered this loop never finishes, and on one where it is blocked or
        // handled the write returns EFBIG instead — which is the other half of
        // the terminal behaviour under measurement.
        let mut refusal = String::from("none");
        for _ in 0..8 {
            if let Err(failure) = file.write_all(&block).and_then(|()| file.flush()) {
                refusal = format!("{failure}");
                break;
            }
        }
        report("write-error", &refusal);
        report("survived", &"yes");
    }

    /// Many files, each under it.
    #[test]
    #[ignore = "a payload of file_size_bounds_one_file_and_not_the_footprint"]
    fn file_size_many() {
        let workspace = begin("file_size_many");
        bound(Resource::RLIMIT_FSIZE, 4096);
        let block = vec![b'x'; 4096];
        let mut bytes = 0_u64;
        let mut files = 0_u64;
        for index in 0..512 {
            let path = workspace.join(format!("legal-{index}"));
            std::fs::write(&path, &block).expect("an individually legal file");
            files += 1;
            bytes += u64::try_from(block.len()).expect("a block length fits");
        }
        report("files", &files);
        report("bytes", &bytes);
    }

    /// A tmpfs bounded by `size=`, on a host that grants the authority to mount
    /// one. Reached only from a host that passed `mount_authority`.
    #[test]
    #[ignore = "a payload of a_tmpfs_size_bound_needs_mount_authority"]
    fn tmpfs_bound() {
        let workspace = begin("tmpfs_bound");
        // `unshare(CLONE_NEWUSER)` refuses a multithreaded caller with EINVAL,
        // and every libtest payload runs on a thread beside the harness's main
        // thread — which is why the namespace is entered by exec rather than
        // in place. util-linux's `unshare(1)` writes the deny-setgroups /
        // uid_map / gid_map triple and makes the root private, exactly the
        // helper's first two steps, and then execs this binary into the inner
        // payload as PID 1's peer in a fresh mount namespace.
        //
        // The sysctl the test process read is one host's spelling of the
        // refusal; a kernel without it (phobos, 2026-09-06) can still deny
        // the namespace. The namespace itself is the qualification, so the
        // payload reports the answer rather than assuming it.
        let inner = Command::new("unshare")
            .args([
                "--user",
                "--map-root-user",
                "--mount",
                "--propagation",
                "private",
                "--",
            ])
            .arg(std::env::current_exe().expect("this test binary's own path"))
            .args([
                "payload::tmpfs_bound_inside",
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(WORKSPACE, &workspace)
            .stdin(Stdio::null())
            .output()
            .expect("util-linux unshare is on the path");
        let stdout = String::from_utf8_lossy(&inner.stdout);
        if stdout.contains("userns=granted") {
            print!("{stdout}");
            return;
        }
        let refusal = String::from_utf8_lossy(&inner.stderr);
        report("userns", &refusal.trim().replace('\n', " / "));
    }

    /// The inside of [`tmpfs_bound`]: already root in a user namespace that
    /// owns a private mount namespace.
    #[test]
    #[ignore = "a payload of a_tmpfs_size_bound_needs_mount_authority, inside its namespaces"]
    fn tmpfs_bound_inside() {
        use nix::mount::{MsFlags, mount};

        let point =
            PathBuf::from(std::env::var(WORKSPACE).expect("a workspace was told")).join("bounded");
        std::fs::create_dir_all(&point).expect("a mount point");
        // libtest prints its own `test … ...` prefix without a newline, so the
        // first report must start a fresh line to be read back.
        println!();
        report("userns", &"granted");
        mount::<str, PathBuf, str, str>(
            Some("tmpfs"),
            &point,
            Some("tmpfs"),
            MsFlags::empty(),
            Some("size=1m,nr_inodes=16"),
        )
        .expect("this namespace grants the mount");
        let block = vec![0_u8; 64 * 1024];
        let mut file = std::fs::File::create(point.join("filler")).expect("a file on the tmpfs");
        let (written, overflow) = until_refused(0..64, |_| {
            file.write_all(&block).and_then(|()| file.flush())
        });
        report("overflow", &overflow);
        report("written", &(written * block.len()));
        // The inode bound is the second half of the option pair: the sixteenth
        // name is refused as ENOSPC too, once the root and the filler are
        // counted.
        let (names, inode_overflow) = until_refused(0..32, |index| {
            std::fs::File::create(point.join(format!("name-{index}"))).map(drop)
        });
        report("inode-overflow", &inode_overflow);
        report("names", &names);
    }

    /// Repeats `attempt` until it is refused: how many attempts succeeded, and
    /// the refusal's spelling — `ENOSPC` by name, any other errno by number,
    /// `none` when every attempt succeeded.
    fn until_refused(
        attempts: std::ops::Range<usize>,
        mut attempt: impl FnMut(usize) -> std::io::Result<()>,
    ) -> (usize, String) {
        let mut succeeded = 0_usize;
        for index in attempts {
            if let Err(error) = attempt(index) {
                let refusal = match error.raw_os_error() {
                    Some(28) => "ENOSPC".to_owned(),
                    other => format!("{other:?}"),
                };
                return (succeeded, refusal);
            }
            succeeded += 1;
        }
        (succeeded, "none".to_owned())
    }

    /// Descriptors, opened until the table is full.
    #[test]
    #[ignore = "a payload of open_files_bounds_one_process_descriptor_table"]
    fn open_files() {
        let workspace = begin("open_files");
        let path = workspace.join("descriptor-source");
        std::fs::write(&path, b"x").expect("something to open repeatedly");
        bound(Resource::RLIMIT_NOFILE, 64);

        let mut held = Vec::new();
        let error = loop {
            match std::fs::File::open(&path) {
                Ok(file) => held.push(file),
                Err(failure) => {
                    break if failure.raw_os_error() == Some(24) {
                        "EMFILE".to_owned()
                    } else {
                        format!("{failure}")
                    };
                }
            }
        };
        report("opened", &held.len());
        report("error", &error);
        drop(held);

        let child = Command::new(std::env::current_exe().expect("this binary"))
            .args([
                "payload::report_limits",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .output()
            .expect("the child starts");
        let said = String::from_utf8_lossy(&child.stdout).into_owned();
        let ceiling = said
            .lines()
            .find_map(|line| line.trim().strip_prefix("open-files="))
            .unwrap_or("absent")
            .to_owned();
        report("child-ceiling", &ceiling);
    }

    /// A process ceiling spent before the payload starts anything.
    #[test]
    #[ignore = "a payload of process_count_counts_the_account_rather_than_the_waking"]
    fn processes() {
        begin("processes");
        bound(Resource::RLIMIT_NPROC, 4);
        let started = Command::new("/bin/true").status();
        match started {
            Ok(_) => report("first-spawn", &"granted"),
            Err(failure) => {
                report("first-spawn", &"refused");
                report(
                    "error",
                    &if failure.raw_os_error() == Some(11) {
                        "EAGAIN".to_owned()
                    } else {
                        format!("{failure}")
                    },
                );
            }
        }
    }

    /// A crash under a zero core ceiling, in a directory of its own.
    #[test]
    #[ignore = "a payload of a_zero_core_ceiling_suppresses_the_dump"]
    fn core_zero() {
        let workspace = begin("core_zero");
        bound(Resource::RLIMIT_CORE, 0);
        std::env::set_current_dir(&workspace).expect("a working directory a core would land in");
        std::process::abort();
    }

    /// All six ceilings, set and then handed down two execs.
    #[test]
    #[ignore = "a payload of every_ceiling_is_inherited_across_fork_and_exec"]
    fn inherit() {
        begin("inherit");
        bound(Resource::RLIMIT_CPU, 30);
        bound(Resource::RLIMIT_AS, 512 * 1024 * 1024);
        bound(Resource::RLIMIT_FSIZE, 65536);
        bound(Resource::RLIMIT_NOFILE, 128);
        bound(Resource::RLIMIT_NPROC, 4096);
        bound(Resource::RLIMIT_CORE, 0);
        let child = Command::new(std::env::current_exe().expect("this binary"))
            .args([
                "payload::report_limits",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .output()
            .expect("the child starts");
        print!("{}", String::from_utf8_lossy(&child.stdout));
        std::io::stdout()
            .flush()
            .expect("the report reaches the reader");
    }

    /// Reports every ceiling this process inherited.
    #[test]
    #[ignore = "a payload of every_ceiling_is_inherited_across_fork_and_exec"]
    fn report_limits() {
        println!("{BEGIN} report_limits");
        for (keyword, resource) in [
            ("cpu-seconds", Resource::RLIMIT_CPU),
            ("address-space-bytes", Resource::RLIMIT_AS),
            ("file-size-bytes", Resource::RLIMIT_FSIZE),
            ("open-files", Resource::RLIMIT_NOFILE),
            ("processes", Resource::RLIMIT_NPROC),
            ("core-file-bytes", Resource::RLIMIT_CORE),
        ] {
            let (soft, _) = getrlimit(resource).expect("this process may read its own limits");
            println!("{keyword}={soft}");
        }
        std::io::stdout()
            .flush()
            .expect("the report reaches the reader");
    }

    /// A payload confined to one node, measuring what the rule left it.
    #[test]
    #[ignore = "a payload of a_landlock_rule_on_a_node_narrows_rather_than_degrades"]
    fn landlock_node() {
        use landlock::{
            ABI, Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
        };

        let workspace = begin("landlock_node");
        let node = workspace.join("node");
        std::fs::write(&node, b"x").expect("a non-directory to anchor a rule on");

        // The same ABI the helper asks for, and the one this kernel actually
        // provides. They differ on any kernel below the one V5 landed in, and
        // the difference is itself a compatibility downgrade — which is why the
        // directory-anchored baseline below has to be measured beside the
        // node-anchored rules rather than assumed to be fully enforced.
        let abi = ABI::V5;
        report("asked-abi", &format!("{abi:?}"));
        // The crate exposes no reader for the ABI the running kernel provides,
        // so the kernel release stands in: ABI::V5 landed in 6.10, and anything
        // below that is a kernel the asked-for ABI is downgraded against.
        report(
            "host-kernel",
            &std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .unwrap_or_default()
                .trim(),
        );

        // Named explicitly rather than defaulted from an absent variable: each
        // of the three shapes is a case the measurement asks for by name.
        let anchored =
            std::env::var("R0_ACCESS").expect("the measurement names which rule shape to build");
        let readable = PathBeneath::new(
            PathFd::new("/").expect("the root is openable"),
            AccessFs::from_read(abi),
        );
        // `baseline` is the shape the helper writes today: one `from_all` rule
        // on a *directory*. The other two anchor the same access on a
        // non-directory, which is the narrowing under measurement.
        let writable = match anchored.as_str() {
            "baseline" => PathBeneath::new(
                PathFd::new(&workspace).expect("the directory is openable"),
                AccessFs::from_all(abi),
            ),
            "from_file" => PathBeneath::new(
                PathFd::new(&node).expect("the node is openable"),
                AccessFs::from_file(abi),
            ),
            _ => PathBeneath::new(
                PathFd::new(&node).expect("the node is openable"),
                AccessFs::from_all(abi),
            ),
        };
        let status = Ruleset::default()
            .handle_access(AccessFs::from_all(abi))
            .and_then(Ruleset::create)
            .and_then(|ruleset| ruleset.add_rule(readable))
            .and_then(|ruleset| ruleset.add_rule(writable))
            .and_then(landlock::RulesetCreated::restrict_self)
            .expect("this host enforces a ruleset");
        report("ruleset", &format!("{:?}", status.ruleset));

        report(
            "write-node",
            &if std::fs::OpenOptions::new().write(true).open(&node).is_ok() {
                "granted"
            } else {
                "denied"
            },
        );
        report(
            "create-sibling",
            &if std::fs::write(workspace.join("sibling"), b"y").is_ok() {
                "granted"
            } else {
                "denied"
            },
        );
    }

    /// A supervised payload that leaves two descendants behind: one in its
    /// process group and one in a session of its own.
    #[test]
    #[ignore = "a payload of wall_clock_on_the_group_backend_does_not_reach_a_session_escapee"]
    fn group_and_escapee() {
        use giwri_sandbox::{OutputRouting, Sandbox, SandboxSpec, TerminalOutcome, Unsandboxed};

        let workspace = begin("group_and_escapee");
        // Beside the workspace rather than in it: the measurement reads these
        // after the payload has ended, and the caller owns the directory.
        let grouped = workspace.join("grouped-beats");
        let escaped = workspace.join("escaped-beats");
        report("grouped", &grouped.display());
        report("escaped", &escaped.display());

        let script = format!(
            "setsid sh -c 'i=0; while [ $i -lt 200 ]; do printf x >> {escaped}; sleep 0.02; \
             i=$((i+1)); done' & \
             ( while : ; do printf y >> {grouped} ; sleep 0.02 ; done ) & \
             sleep 30",
            escaped = escaped.display(),
            grouped = grouped.display()
        );
        let root = workspace.join("sandbox");
        std::fs::create_dir_all(&root).expect("a working directory for the payload");
        let spec = SandboxSpec::new(
            root,
            vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
            Duration::from_millis(600),
        )
        .routing(OutputRouting::Discard, OutputRouting::Discard);

        let began = Instant::now();
        let outcome = Unsandboxed::new()
            .launch(&spec)
            .expect("the development backend starts a payload")
            .wait()
            .expect("and waits for it");
        assert!(matches!(outcome, TerminalOutcome::TimedOut { .. }));
        assert!(began.elapsed() < Duration::from_secs(20));
    }
}
