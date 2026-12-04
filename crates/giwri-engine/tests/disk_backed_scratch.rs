//! A sandboxed Waking's `/tmp` and home are a per-Waking directory on disk
//! beneath the engine's state directory, bounded by the engine's watchdog
//! rather than by a tmpfs (`docs/waking-resource-ceiling-semantics.md` §8).
//!
//! Measured here, against the real sandbox and the real watchdog:
//!
//! - a payload that writes past the bound is stopped by the engine and
//!   terminalizes `execution_failed` / `scratch_limit_exceeded`;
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
    let document = format!(
        "{}[ritual]\nruntime.local.capabilities = []\n\
         default-runtime = \"local\"\nname = \"r\"\nentries = [\"work\"]\n\
         [ritual.summon.work]\n\
         command = [\"/bin/busybox\", \"sh\", \"-c\", {script:?}]\n",
        giwri_grammar::schema_line!()
    );
    let ritual =
        ValidatedConsumerRitual::validate(ConsumerRitualDocument::parse(&document).unwrap().ritual)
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
    match executor.execute(&plan, runtime).unwrap() {
        ActivationOutcome::Attempted(attempt) => *attempt,
        other @ ActivationOutcome::Substituted { .. } => {
            panic!("a fresh plan is attempted rather than substituted: {other:?}")
        }
    }
}

fn project(scratch: &Path) -> std::path::PathBuf {
    let project = scratch.join("project");
    std::fs::create_dir_all(&project).unwrap();
    project
}

/// The per-Waking directories the engine's scratch root holds now — every
/// entry but the lock file that orders their creation against a sweep.
fn scratch_entries(scratch: &Path) -> Vec<String> {
    std::fs::read_dir(project(scratch).join(".giwri").join("scratch"))
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name != ".lock")
                .collect()
        })
        .unwrap_or_default()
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

    let attempt = attempt(
        scratch.path(),
        &sandbox,
        &busybox,
        "echo a > /tmp/a && echo b > \"$HOME/b\" && \
         [ \"$(/bin/busybox stat -c %d /tmp)\" = \"$(/bin/busybox stat -c %d \"$HOME\")\" ] && \
         [ \"$(/bin/busybox stat -f -c %T /tmp)\" != tmpfs ]",
    );
    assert_eq!(
        attempt.result().classification().disposition(),
        Disposition::Resolved,
        "{:?}",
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
