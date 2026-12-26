//! A sandboxed Waking's `/tmp` and home are a per-Waking directory on disk
//! beneath the engine's state directory, bounded by the engine's watchdog
//! rather than by a tmpfs (`docs/waking-resource-ceiling-semantics.md` §8).
//!
//! Measured here, against the real sandbox and the real watchdog:
//!
//! - a payload that writes past the bound is stopped by the engine and
//!   terminalizes `execution_failed` / `scratch_limit_exceeded`;
//! - a directory closed for a moment stops nothing, and one that stays closed
//!   is stopped as `scratch_unmeasurable`;
//! - a Summon's authored `scratch` moves the byte bound the watchdog holds;
//! - `/tmp` and `$HOME` are writable, on one disk-backed directory rather than
//!   a tmpfs;
//! - the directory is gone once the Waking has ended;
//! - a directory a dead Waking left behind is swept when the executor starts
//!   its sandboxed work.
//!
//! The bootstrap Runtime projects no userspace into a sandbox, so the payload
//! is this host's statically linked `busybox`, preserved into the CAS and
//! bound read-only at `/bin/busybox`; a host without one skips, saying so.
//! It runs against the workspace's own built helper, never a packaged one, and
//! skips with a printed reason on a host that cannot sandbox unless
//! `GIWRI_REQUIRE_SANDBOX` says it must not.
#![cfg(target_os = "linux")]

use giwri_domain::{
    ActivationId, DetailCode, Disposition, ExecutionContinuationId, ExecutorInstanceId, RecordId,
    RecordKind,
};
use giwri_engine::{
    ActivationOutcome, ActivationPlan, Attempt, BoundScope, CleanupOutcome, CopyMechanism,
    Executor, MaterializationCache, MaterializationSource, ViewSpec,
};
use giwri_grammar::{BindingKind, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{Availability, LinuxNamespaceSandbox, probe};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use std::path::Path;
use std::time::{Duration, Instant};

fn required() -> bool {
    std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_some_and(|value| value != "0")
}

fn sandbox(scratch: &Path) -> Option<LinuxNamespaceSandbox> {
    let executable = std::env::current_exe().expect("the test binary has a path");
    let Some(helper) = executable
        .ancestors()
        .map(|directory| directory.join("giwri-sandbox-helper"))
        .find(|candidate| candidate.is_file())
    else {
        assert!(
            !required(),
            "GIWRI_REQUIRE_SANDBOX is set and no workspace helper is built beside {}; \
             run the workspace tests",
            executable.display()
        );
        println!("SKIPPED: no workspace helper is built");
        return None;
    };
    match probe(
        &LinuxNamespaceSandbox::unconfined_at(&helper),
        scratch.join("probe"),
    ) {
        Availability::Available => Some(LinuxNamespaceSandbox::unconfined_at(&helper)),
        Availability::Unavailable(why) => {
            assert!(!required(), "GIWRI_REQUIRE_SANDBOX is set: {why}");
            println!("SKIPPED: this host provides no sandbox — {why}");
            None
        }
    }
}

fn busybox() -> Option<Vec<u8>> {
    let found = ["/bin/busybox", "/usr/bin/busybox"]
        .iter()
        .find_map(|path| std::fs::read(path).ok());
    if found.is_none() {
        println!("SKIPPED: this host has no static busybox to run inside the sandbox");
    }
    found
}

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

/// One sandboxed attempt at `script`, run by busybox's shell, in a project
/// beneath `scratch`.
fn attempt(
    scratch: &Path,
    sandbox: &LinuxNamespaceSandbox,
    busybox: &[u8],
    script: &str,
) -> Attempt {
    attempt_declaring(scratch, sandbox, busybox, script, "")
}

/// The same attempt, its Summon declaring `keys` beside its command.
fn attempt_declaring(
    scratch: &Path,
    sandbox: &LinuxNamespaceSandbox,
    busybox: &[u8],
    script: &str,
    keys: &str,
) -> Attempt {
    attempt_declaring_with_debug_retention(scratch, sandbox, busybox, script, keys, false)
}

fn attempt_declaring_with_debug_retention(
    scratch: &Path,
    sandbox: &LinuxNamespaceSandbox,
    busybox: &[u8],
    script: &str,
    keys: &str,
    retain_scratch_on_limit: bool,
) -> Attempt {
    let document = format!(
        "{}[ritual]\nruntime.local.capabilities = []\n\
         default-runtime = \"local\"\nname = \"r\"\nentries = [\"work\"]\n\
         [ritual.summon.work]\n\
         command = [\"/bin/busybox\", \"sh\", \"-c\", {script:?}]\n{keys}",
        giwri_grammar::schema_line!()
    );
    let ritual = ValidatedConsumerRitual::validate(
        ConsumerRitualDocument::parse(&document)
            .unwrap()
            .into_plain()
            .unwrap(),
    )
    .unwrap();
    let summon = ritual.ritual().summons[&name("work")].clone();
    let definition = effective_runtime(ritual.ritual(), &name("work"))
        .unwrap()
        .definition()
        .clone();
    let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let busybox = store
        .preserve(giwri_domain::DigestDomain::FileContent, busybox)
        .unwrap()
        .digest();
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("work"),
        &summon,
        &definition,
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([BoundScope::inheriting(
            BindingKind::Read,
            ViewPath::new("/bin/busybox").unwrap(),
            MaterializationSource::File {
                content: busybox,
                executable: true,
            },
        )]),
    );
    let runtime = effective_runtime(ritual.ritual(), &name("work")).unwrap();
    let registry = MemoryRecordRegistry::new();
    let cache = MaterializationCache::with_mechanism(&project(scratch), CopyMechanism::Copying);
    let executor = Executor::new(
        &store,
        &registry,
        sandbox,
        &cache,
        scratch.join("attempts"),
        ExecutorInstanceId::generate(),
    );
    let executor = if retain_scratch_on_limit {
        executor.retaining_scratch_on_limit()
    } else {
        executor
    };
    match executor.execute(&plan, runtime).unwrap() {
        ActivationOutcome::Attempted(attempt) => *attempt,
        other @ ActivationOutcome::Substituted { .. } => {
            panic!("a fresh plan is attempted rather than substituted: {other:?}")
        }
    }
}

#[test]
fn debug_option_retains_only_the_watchdog_stopped_scratch_directory() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    let attempt = attempt_declaring_with_debug_retention(
        scratch.path(),
        &sandbox,
        &busybox,
        "i=0; while [ $i -lt 70000 ]; do : > /tmp/n$i; i=$((i+1)); done; \\
         while : ; do /bin/busybox sleep 1; done",
        "",
        true,
    );
    assert_eq!(
        attempt
            .result()
            .classification()
            .detail()
            .map(giwri_engine::DispositionDetail::code),
        Some(DetailCode::ScratchLimitExceeded)
    );
    assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Retained);
    let retained = project(scratch.path())
        .join(".giwri/scratch")
        .join(attempt.waking().waking().as_uuid().to_string());
    assert!(
        retained.is_dir(),
        "retained path is the ordinary per-Waking scratch location"
    );
    std::fs::remove_dir_all(retained).unwrap();
}

fn project(scratch: &Path) -> std::path::PathBuf {
    let project = scratch.join("project");
    std::fs::create_dir_all(&project).unwrap();
    project
}

/// The per-Waking directories the engine's scratch root holds now — every
/// entry but the lock file that orders their creation against a sweep.
fn scratch_entries(scratch: &Path) -> Vec<String> {
    let root = project(scratch).join(".giwri").join("scratch");
    match std::fs::read_dir(&root) {
        Ok(entries) => entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != ".lock")
            .collect(),
        // No scratch root yet holds no Waking's directory.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!(
            "the scratch root {} cannot be read: {error}",
            root.display()
        ),
    }
}

/// The filesystem type `busybox stat -f` names for `path`, read on the host
/// with the same busybox the payload runs, so the two spellings agree.
fn filesystem_type(busybox: &[u8], scratch: &Path, path: &Path) -> String {
    use std::os::unix::fs::PermissionsExt as _;
    // Named `busybox`, which is the applet name it dispatches on.
    let host = scratch.join("host");
    std::fs::create_dir_all(&host).unwrap();
    let host_busybox = host.join("busybox");
    std::fs::write(&host_busybox, busybox).unwrap();
    std::fs::set_permissions(&host_busybox, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = std::process::Command::new(&host_busybox)
        .args(["stat", "-f", "-c", "%T"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn a_payload_writing_past_the_scratch_bound_is_stopped_by_the_watchdog() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    // Past the default entry bound, then waiting forever: only the watchdog
    // can end this payload before its hour-long wall clock.
    let started = Instant::now();
    let attempt = attempt(
        scratch.path(),
        &sandbox,
        &busybox,
        "i=0; while [ $i -lt 70000 ]; do : > /tmp/n$i; i=$((i+1)); done; \
         while : ; do /bin/busybox sleep 1; done",
    );
    let took = started.elapsed();
    let classification = attempt.result().classification();
    assert_eq!(classification.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        classification
            .detail()
            .map(giwri_engine::DispositionDetail::code),
        Some(DetailCode::ScratchLimitExceeded),
        "{:?}",
        attempt.result().outcome()
    );
    assert!(
        took < Duration::from_secs(120),
        "the watchdog ended it, not the wall clock: {took:?}"
    );
    assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
    assert!(
        scratch_entries(scratch.path()).is_empty(),
        "the Waking's directory is gone: {:?}",
        scratch_entries(scratch.path())
    );
}

/// The payload closes a directory across at least one poll and opens it again,
/// as a test suite does, and is left to finish; one that leaves it closed is
/// stopped without a claim that it went past a limit.
#[test]
fn only_a_directory_that_stays_closed_stops_the_payload() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    let close = "/bin/busybox mkdir /tmp/closed; /bin/busybox chmod 000 /tmp/closed";
    let brief = attempt(
        scratch.path(),
        &sandbox,
        &busybox,
        &format!("{close}; /bin/busybox sleep 1; /bin/busybox chmod 700 /tmp/closed"),
    );
    assert_eq!(
        brief.result().classification().disposition(),
        Disposition::Resolved,
        "{:?}",
        brief.result().outcome()
    );

    let lasting = attempt(
        scratch.path(),
        &sandbox,
        &busybox,
        &format!("{close}; while : ; do /bin/busybox sleep 1; done"),
    );
    assert_eq!(
        lasting
            .result()
            .classification()
            .detail()
            .map(giwri_engine::DispositionDetail::code),
        Some(DetailCode::ScratchUnmeasurable)
    );
    assert_eq!(lasting.result().cleanup(), &CleanupOutcome::Removed);
}

#[test]
fn tmp_and_home_are_one_writable_disk_directory_removed_after_the_waking() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    // A leftover a crashed Waking left: nobody holds it, so it is swept.
    let leftover = project(scratch.path())
        .join(".giwri")
        .join("scratch")
        .join(giwri_domain::WakingId::generate().as_uuid().to_string());
    std::fs::create_dir_all(leftover.join("tmp")).unwrap();
    std::fs::write(leftover.join("tmp").join("residue"), b"a dead Waking's").unwrap();

    // `/tmp` is on the state directory's own filesystem, whatever that is:
    // a host whose temporary directory is itself a tmpfs (as a CI runner's
    // may be) puts the state directory, and so the scratch, there too.
    let state = filesystem_type(&busybox, scratch.path(), &project(scratch.path()));
    // Each check exits with its own status, so a failure names which one.
    let attempt = attempt(
        scratch.path(),
        &sandbox,
        &busybox,
        &format!(
            "echo a > /tmp/a || exit 11; echo b > \"$HOME/b\" || exit 12; \
             [ \"$(/bin/busybox stat -c %d /tmp)\" = \"$(/bin/busybox stat -c %d \"$HOME\")\" ] \
               || exit 13; \
             [ \"$(/bin/busybox stat -f -c %T /tmp)\" = {state:?} ] || exit 14"
        ),
    );
    assert_eq!(
        attempt.result().classification().disposition(),
        Disposition::Resolved,
        "{:?} (11: /tmp unwritable, 12: home unwritable, 13: /tmp and home on two \
         devices, 14: /tmp not on the state directory's filesystem, {state})",
        attempt.result().outcome()
    );
    assert_eq!(attempt.result().cleanup(), &CleanupOutcome::Removed);
    assert!(!leftover.exists(), "the dead Waking's directory was swept");
    assert!(
        scratch_entries(scratch.path()).is_empty(),
        "and this Waking's own is gone: {:?}",
        scratch_entries(scratch.path())
    );
}

/// A Summon's authored `scratch` is the byte bound the watchdog holds: the
/// same 1.5 GiB written to `/tmp` resolves under `scratch = "2GiB"` and is
/// stopped under the 1 GiB default. The payload lingers after writing so the
/// default's stop cannot be outrun by a writer that finishes between polls.
#[test]
fn an_authored_scratch_ceiling_is_the_bound_the_watchdog_holds() {
    const PAYLOAD: &str = "/bin/busybox dd if=/dev/zero of=/tmp/payload bs=1048576 count=1536 \
                           2>/dev/null || exit 11; /bin/busybox sleep 3";
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };

    let widened = attempt_declaring(
        scratch.path(),
        &sandbox,
        &busybox,
        PAYLOAD,
        "scratch = \"2GiB\"\n",
    );
    assert_eq!(
        widened.result().classification().disposition(),
        Disposition::Resolved,
        "1.5 GiB fits an authored 2 GiB scratch: {:?}",
        widened.result().outcome()
    );
    assert_eq!(widened.result().cleanup(), &CleanupOutcome::Removed);
    assert_eq!(
        widened.waking().envelope().ceilings().scratch().bytes(),
        2 << 30,
        "the authored bound is the one the Waking records"
    );

    let defaulted = attempt(scratch.path(), &sandbox, &busybox, PAYLOAD);
    let classification = defaulted.result().classification();
    assert_eq!(classification.disposition(), Disposition::ExecutionFailed);
    assert_eq!(
        classification
            .detail()
            .map(giwri_engine::DispositionDetail::code),
        Some(DetailCode::ScratchLimitExceeded),
        "the same payload under the default is stopped: {:?}",
        defaulted.result().outcome()
    );
    assert_eq!(
        defaulted.waking().envelope().ceilings().scratch().bytes(),
        giwri_engine::DEFAULT_SCRATCH_BYTES
    );
    assert!(
        scratch_entries(scratch.path()).is_empty(),
        "both Wakings' directories are gone: {:?}",
        scratch_entries(scratch.path())
    );
}
