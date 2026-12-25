//! A Summon run by the executor inside the real sandbox, from its authored
//! text, for the tests that need both halves.

use giwri_domain::{
    ActivationId, ClockQuality, DigestDomain, Disposition, ExecutionContinuationId,
    ExecutorInstanceId, RecordId, RecordKind,
};
use giwri_engine::{
    ActivationPlan, BoundScope, CacheBinding, CacheReport, Executor, MaterializationCache,
    MaterializationSource, ViewSpec,
};
use giwri_grammar::{BindingKind, CacheName, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{Availability, LinuxNamespaceSandbox, probe};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use std::path::PathBuf;

fn required() -> bool {
    std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_some_and(|value| value != "0")
}

pub fn sandbox(scratch: &std::path::Path) -> Option<LinuxNamespaceSandbox> {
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
pub fn busybox() -> Option<Vec<u8>> {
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

/// Runs `script` in a fresh Waking of a Summon that also declares `declared`
/// and binds the cache `c` at `/cache/c`, and returns its disposition and what
/// became of the cache.
pub fn run(
    sandbox: &LinuxNamespaceSandbox,
    cache: &MaterializationCache,
    attempts: PathBuf,
    busybox: &[u8],
    declared: &str,
    script: &str,
) -> (Disposition, Vec<CacheReport>) {
    let document = [
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\n\
        default-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\
        [ritual.summon.build]\n\
        command = [\"/bin/busybox\", \"sh\", \"-c\", '''",
        script,
        "''']\n",
        declared,
        "\n\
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
