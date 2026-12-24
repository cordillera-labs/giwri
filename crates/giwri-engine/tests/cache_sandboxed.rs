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

use giwri_domain::{
    ActivationId, ClockQuality, DigestDomain, Disposition, ExecutionContinuationId,
    ExecutorInstanceId, RecordId, RecordKind,
};
use giwri_engine::{
    ActivationPlan, BoundScope, CacheBinding, CacheOutcome, CacheReport, CopyMechanism, Executor,
    MaterializationCache, MaterializationSource, ViewSpec,
};
use giwri_grammar::{BindingKind, CacheName, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{Availability, LinuxNamespaceSandbox, probe};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use giwri_threshold::anchored_walk::Directory;
use std::path::PathBuf;

fn required() -> bool {
    std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_some_and(|value| value != "0")
}

fn sandbox(scratch: &std::path::Path) -> Option<LinuxNamespaceSandbox> {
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

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

/// This host's statically linked `busybox`, or a printed skip without one.
fn busybox() -> Option<Vec<u8>> {
    let found = ["/bin/busybox", "/usr/bin/busybox"]
        .iter()
        .find_map(|path| std::fs::read(path).ok());
    if found.is_none() {
        assert!(
            !required(),
            "GIWRI_REQUIRE_SANDBOX is set and this host has no busybox"
        );
        println!("SKIPPED: this host has no static busybox to run inside the sandbox");
    }
    found
}

/// Runs `script` in a fresh Waking that binds the cache `c` at `/cache/c`,
/// and returns its disposition and what became of the cache.
fn run(
    sandbox: &LinuxNamespaceSandbox,
    cache: &MaterializationCache,
    attempts: PathBuf,
    busybox: &[u8],
    script: &str,
) -> (Disposition, Vec<CacheReport>) {
    let document = [
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\n\
        default-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\
        [ritual.summon.build]\n\
        command = [\"/bin/busybox\", \"sh\", \"-c\", '''",
        script,
        "''']\n\
        binding = [{ kind = \"create\", path = \"/dist\" }, \
        { kind = \"cache\", name = \"c\", path = \"/cache/c\" }]\n",
    ]
    .concat();
    let ritual = ValidatedConsumerRitual::validate(
        ConsumerRitualDocument::parse(&document)
            .unwrap()
            .into_plain()
            .unwrap(),
    )
    .unwrap();
    let summon = ritual.ritual().summons[&name("build")].clone();
    let runtime = effective_runtime(ritual.ritual(), &name("build")).unwrap();
    let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let busybox = store
        .preserve(DigestDomain::FileContent, busybox)
        .unwrap()
        .digest();
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        name("build"),
        &summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new([
            BoundScope::inheriting(
                BindingKind::Read,
                ViewPath::new("/bin/busybox").unwrap(),
                MaterializationSource::File {
                    content: busybox,
                    executable: true,
                },
            ),
            BoundScope::fresh(BindingKind::Create, ViewPath::new("/dist").unwrap()),
        ])
        .with_caches(vec![CacheBinding::new(
            CacheName::new("c").unwrap(),
            ViewPath::new("/cache/c").unwrap(),
        )]),
    );

    let registry = MemoryRecordRegistry::new();
    let attempt = Executor::new(
        &store,
        &registry,
        sandbox,
        cache,
        attempts,
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized)
    .execute(&plan, runtime)
    .expect("the attempt reached a known outcome")
    .expect_attempted();

    (attempt.disposition(), attempt.cache_reports().to_vec())
}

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
            script,
        );
        assert_eq!(disposition, Disposition::Resolved, "{script}: {reports:?}");
        assert!(
            matches!(reports[0].outcome(), CacheOutcome::Published { .. }),
            "{script}: {reports:?}"
        );
    }
}
