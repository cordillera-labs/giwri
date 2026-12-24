//! A cache that cannot be claimed, run inside the real sandbox: the payload
//! sees an empty private directory at the cache's path, can write to it and
//! read its write back, and nothing it wrote is published.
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
    ActivationPlan, BoundScope, CacheBinding, CacheOutcome, CopyMechanism, Executor,
    MaterializationCache, MaterializationSource, ViewSpec,
};
use giwri_grammar::{BindingKind, CacheName, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{Availability, LinuxNamespaceSandbox, probe};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};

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

#[test]
fn an_unclaimable_cache_is_an_empty_writable_private_directory_and_publishes_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = ["/bin/busybox", "/usr/bin/busybox"]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    else {
        assert!(
            !required(),
            "GIWRI_REQUIRE_SANDBOX is set and this host has no busybox"
        );
        println!("SKIPPED: this host has no static busybox to run inside the sandbox");
        return;
    };
    // Exits 0 only when the cache starts empty and its write reads back.
    let document = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\n\
        default-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\
        [ritual.summon.build]\n\
        command = [\"/bin/busybox\", \"sh\", \"-c\", \"set -e; \
        test -d /cache/c; test -z \\\"$(/bin/busybox ls -A /cache/c)\\\"; \
        echo written > /cache/c/f; test \\\"$(/bin/busybox cat /cache/c/f)\\\" = written\"]\n\
        binding = [{ kind = \"create\", path = \"/dist\" }, \
        { kind = \"cache\", name = \"c\", path = \"/cache/c\" }]\n"
    );
    let ritual = ValidatedConsumerRitual::validate(
        ConsumerRitualDocument::parse(document)
            .unwrap()
            .into_plain()
            .unwrap(),
    )
    .unwrap();
    let summon = ritual.ritual().summons[&name("build")].clone();
    let runtime = effective_runtime(ritual.ritual(), &name("build")).unwrap();
    let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let busybox = store
        .preserve(DigestDomain::FileContent, &busybox)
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

    let project = scratch.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let cache = MaterializationCache::with_mechanism(&project, CopyMechanism::Copying);
    std::fs::create_dir_all(cache.engine_root()).unwrap();
    // A file where the cache root belongs: no cache can be claimed.
    let blocked = cache.engine_root().join("cache");
    std::fs::write(&blocked, b"").unwrap();

    let registry = MemoryRecordRegistry::new();
    let attempt = Executor::new(
        &store,
        &registry,
        &sandbox,
        &cache,
        scratch.path().join("attempts"),
        ExecutorInstanceId::generate(),
    )
    .clocked(ClockQuality::Synchronized)
    .execute(&plan, runtime)
    .expect("the attempt reached a known outcome")
    .expect_attempted();

    assert_eq!(
        attempt.disposition(),
        Disposition::Resolved,
        "the payload found an empty cache and read its own write back: {:?}",
        attempt.result().outcome()
    );
    let reports = attempt.cache_reports();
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
