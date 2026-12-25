//! A cache binding run inside the real sandbox by the executor. A cache that
//! cannot be claimed is an empty private directory the payload can use and
//! nothing publishes; one beneath a project named through a held descriptor,
//! as every invocation names it, carries one Waking's writes to the next.
//!
//! The bootstrap Runtime projects no userspace into a sandbox, so the payload
//! is this host's statically linked `busybox`, preserved into the CAS and
//! bound read-only at `/bin/busybox`; a host without one skips, saying so.
//!
//! This runs against the workspace's own built helper. It skips with a
//! printed reason on a host that cannot sandbox, unless
//! `GIWRI_REQUIRE_SANDBOX` says it must not.
#![cfg(target_os = "linux")]

mod support;

use giwri_domain::Disposition;
use giwri_engine::{CacheOutcome, CopyMechanism, MaterializationCache};
use giwri_threshold::anchored_walk::Directory;
use support::{busybox, run, sandbox};

#[test]
fn an_unclaimable_cache_is_an_empty_writable_private_directory_and_publishes_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    let project = scratch.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let cache = MaterializationCache::with_mechanism(&project, CopyMechanism::Copying);
    std::fs::create_dir_all(cache.engine_root()).unwrap();
    // A file where the cache root belongs: no cache can be claimed.
    let blocked = cache.engine_root().join("cache");
    std::fs::write(&blocked, b"").unwrap();

    let (disposition, reports) = run(
        &sandbox,
        &cache,
        scratch.path().join("attempts"),
        &busybox,
        "",
        "set -e; test -d /cache/c; test -z \"$(/bin/busybox ls -A /cache/c)\"; \
         echo written > /cache/c/f; test \"$(/bin/busybox cat /cache/c/f)\" = written",
    );
    assert_eq!(
        disposition,
        Disposition::Resolved,
        "the payload found an empty cache and read its own write back"
    );
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].mounted(), None);
    assert!(
        matches!(reports[0].outcome(), CacheOutcome::Fallback(reason) if reason.contains("could not be claimed")),
        "{reports:?}"
    );
    assert!(
        std::fs::symlink_metadata(&blocked).unwrap().is_file(),
        "nothing was published"
    );
}

/// An invocation names its project through the descriptor it holds, and the
/// helper is another program: a cache path spelled through this process's
/// descriptor table reaches it as nothing.
#[test]
fn a_cache_beneath_a_held_project_carries_one_wakings_writes_to_the_next() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = busybox() else {
        return;
    };
    let project = scratch.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let held = Directory::open(&project).unwrap();
    let cache =
        MaterializationCache::with_mechanism(&held.descriptor_path(), CopyMechanism::Copying);
    std::fs::create_dir_all(cache.engine_root()).unwrap();

    for script in [
        "echo first > /cache/c/f",
        "test \"$(/bin/busybox cat /cache/c/f)\" = first",
    ] {
        let (disposition, reports) = run(
            &sandbox,
            &cache,
            scratch.path().join("attempts"),
            &busybox,
            "",
            script,
        );
        assert_eq!(disposition, Disposition::Resolved, "{script}: {reports:?}");
        assert!(
            matches!(reports[0].outcome(), CacheOutcome::Published { .. }),
            "{script}: {reports:?}"
        );
    }
}
