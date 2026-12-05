//! A fail-fast member stopped while it runs inside the real sandbox is
//! cancelled for real: the stop claim wins, its process tree is ended through
//! the helper's control stream, and nothing it wrote reaches the CAS.
//!
//! The bootstrap Runtime projects no userspace into a sandbox, so the payload
//! is this host's statically linked `busybox`, preserved into the CAS and
//! bound read-only at `/bin/busybox`; a host without one skips, saying so.
//!
//! This runs against the workspace's own built helper — the one beside this
//! test binary's `deps` directory, which `cargo test --workspace` builds —
//! never a packaged one, which may predate the stop control stream. It skips
//! with a printed reason on a host that cannot sandbox, unless
//! `GIWRI_REQUIRE_SANDBOX` says it must not.
#![cfg(target_os = "linux")]

use giwri_domain::{
    ActivationId, ContentDigest, DigestDomain, ExecutionContinuationId, ExecutorInstanceId,
    RecordId, RecordKind,
};
use giwri_engine::{
    ActivationPlan, BoundScope, CopyMechanism, Executor, GroupArbiter, GroupStopKey,
    MaterializationCache, MaterializationSource, MemberGate, StagedOutcome, ViewSpec,
};
use giwri_grammar::{BindingKind, ConsumerRitualDocument, Name, ViewPath};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{Availability, LinuxNamespaceSandbox, STOP_REQUEST_GRACE, probe};
use giwri_store::{
    AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry, RecordRegistry,
};
use std::time::{Duration, Instant};

fn required() -> bool {
    std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_some_and(|value| value != "0")
}

fn sandbox(scratch: &std::path::Path) -> Option<LinuxNamespaceSandbox> {
    // The build directory's layout differs between toolchains, so the
    // helper is the nearest one in the profile directories this binary sits
    // beneath.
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
#[expect(
    clippy::too_many_lines,
    reason = "one real sandboxed attempt, its concurrent stop, and every fact that must not follow, read in order"
)]
fn a_running_sandboxed_member_whose_stop_wins_is_cancelled_and_publishes_nothing() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(sandbox) = sandbox(scratch.path()) else {
        return;
    };
    let Some(busybox) = ["/bin/busybox", "/usr/bin/busybox"]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
    else {
        println!("SKIPPED: this host has no static busybox to run inside the sandbox");
        return;
    };
    let document = concat!(
        giwri_grammar::schema_line!(),
        "[ritual]\nruntime.local.capabilities = []\n\
        default-runtime = \"local\"\nname = \"r\"\nentries = [\"slow\"]\n\
        [ritual.summon.slow]\n\
        command = [\"/bin/busybox\", \"sh\", \"-c\", \"printf partial > /dist/report.txt; \
        ( while : ; do /bin/busybox sleep 0.02 ; done ) & \
        while : ; do /bin/busybox sleep 0.05 ; done\"]\n\
        slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n"
    );
    let ritual = ValidatedConsumerRitual::validate(
        ConsumerRitualDocument::parse(document)
            .unwrap()
            .into_plain()
            .unwrap(),
    )
    .unwrap();
    let summon = ritual.ritual().summons[&name("slow")].clone();
    let definition = effective_runtime(ritual.ritual(), &name("slow"))
        .unwrap()
        .definition()
        .clone();
    let activation = ActivationId::generate();
    let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
    let busybox = store
        .preserve(DigestDomain::FileContent, &busybox)
        .unwrap()
        .digest();
    let plan = ActivationPlan::of_summon(
        activation,
        ExecutionContinuationId::generate(),
        name("slow"),
        &summon,
        &definition,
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
        ]),
    );
    let runtime = effective_runtime(ritual.ritual(), &name("slow")).unwrap();

    let project = scratch.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let registry = MemoryRecordRegistry::new();
    let cache = MaterializationCache::with_mechanism(&project, CopyMechanism::Copying);
    let executor = Executor::new(
        &store,
        &registry,
        &sandbox,
        &cache,
        scratch.path().join("attempts"),
        ExecutorInstanceId::generate(),
    );
    let member = RecordId::new(RecordKind::Activation, activation.as_uuid()).unwrap();
    let key = GroupStopKey::new(
        RecordId::generate(RecordKind::ExecutionContinuation),
        name("suites"),
        Vec::new(),
        vec![RecordId::generate(RecordKind::Activation)],
    )
    .unwrap();
    let arbiter = GroupArbiter::new();
    arbiter.dispatched(&key, member);
    let gate = MemberGate::new(
        &arbiter,
        key.clone(),
        member,
        RecordId::generate(RecordKind::ExecutionContinuation),
        &store,
        &registry,
    );

    let wakings = || registry.enumerate(Some(RecordKind::Waking)).unwrap().len();
    let (outcome, stopped, took) = std::thread::scope(|scope| {
        let stopping = scope.spawn(|| {
            let ready = Instant::now() + Duration::from_secs(20);
            while wakings() == 0 {
                assert!(
                    Instant::now() < ready,
                    "the member's Waking was never admitted"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            // Long enough for the helper to have started the payload.
            std::thread::sleep(Duration::from_millis(500));
            let started = Instant::now();
            let stopped = arbiter
                .stop(&key, |open| {
                    Ok::<_, ()>(
                        open.iter()
                            .map(|_| RecordId::generate(RecordKind::TerminalDisposition))
                            .collect(),
                    )
                })
                .unwrap();
            (stopped, started)
        });
        let outcome = executor.execute_staged(&plan, runtime, &gate).unwrap();
        let (stopped, started) = stopping.join().unwrap();
        (outcome, stopped, started.elapsed())
    });

    let StagedOutcome::Cancelled { waking, cancelled } = outcome else {
        panic!("a stopped member settled: {outcome:?}");
    };
    assert!(waking.is_some(), "it had started");
    assert_eq!(stopped, [(member, cancelled)]);
    assert!(
        took < STOP_REQUEST_GRACE,
        "the payload honoured the stop, so no grace was spent: {took:?}"
    );
    assert!(
        !store
            .contains(&ContentDigest::compute(
                DigestDomain::FileContent,
                b"partial"
            ))
            .unwrap(),
        "the partial slot never reached the CAS"
    );
    for kind in [RecordKind::WakingResult, RecordKind::MemberClaim] {
        assert_eq!(registry.enumerate(Some(kind)).unwrap().len(), 0, "{kind:?}");
    }
    assert!(
        !project
            .join(".giwri")
            .join("staging")
            .join(waking.unwrap().as_uuid().to_string())
            .exists(),
        "its staging was discarded"
    );
}
