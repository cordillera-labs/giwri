//! A stop request ends a running sandboxed Waking for real: the helper's
//! control stream carries one `control stop` frame, stage 2 terminates every
//! process in the payload's PID namespace, and whatever ignored the request
//! is killed once the grace runs out. Nothing the payload forked survives.
//!
//! These run against the built helper, and skip with a printed reason on a
//! host that cannot sandbox, unless `GIWRI_REQUIRE_SANDBOX` says it must.
#![cfg(target_os = "linux")]

use giwri_grammar::ViewPath;
use giwri_sandbox::{
    Availability, LinuxNamespaceSandbox, OutputRouting, STOP_REQUEST_GRACE, Sandbox, SandboxSpec,
    ScopeGrant, SharedMemoryBound, StopRequest, TerminalOutcome, Writability, probe,
};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const BUILT_HELPER: &str = env!("CARGO_BIN_EXE_giwri-sandbox-helper");
const SYSTEM_SCOPES: [&str; 5] = ["/usr", "/bin", "/sbin", "/lib", "/lib64"];

fn sandbox() -> Option<LinuxNamespaceSandbox> {
    static PROBED: OnceLock<Availability> = OnceLock::new();
    let availability = PROBED.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stop-probe-root");
        std::fs::create_dir_all(&root).expect("cargo's target scratch is writable");
        let leaf = root.join("sandbox-probe");
        drop(std::fs::remove_dir_all(&leaf));
        probe(&LinuxNamespaceSandbox::unconfined_at(BUILT_HELPER), leaf)
    });
    match availability {
        Availability::Available => Some(LinuxNamespaceSandbox::unconfined_at(BUILT_HELPER)),
        Availability::Unavailable(unavailability) => {
            assert!(
                std::env::var_os("GIWRI_REQUIRE_SANDBOX").is_none_or(|value| value == "0"),
                "GIWRI_REQUIRE_SANDBOX is set, so the stop request may not be skipped: \
                 {unavailability}"
            );
            println!("SKIPPED: this host provides no sandbox to measure — {unavailability}");
            None
        }
    }
}

fn running(directory: &Path, script: &str) -> SandboxSpec {
    std::fs::create_dir_all(directory.join("out")).unwrap();
    std::fs::create_dir_all(directory.join("scratch")).unwrap();
    let mut scopes = vec![ScopeGrant::new(
        ViewPath::new("/out").unwrap(),
        directory.join("out"),
        Writability::Writable,
    )];
    for system in SYSTEM_SCOPES {
        if Path::new(system).exists() {
            scopes.push(ScopeGrant::new(
                ViewPath::new(system).unwrap(),
                PathBuf::from(system),
                Writability::ReadOnly,
            ));
        }
    }
    SandboxSpec::new(
        directory.join("root"),
        vec!["/bin/sh".to_owned(), "-c".to_owned(), script.to_owned()],
        Duration::from_secs(60),
    )
    .scratch_in(directory.join("scratch"))
    .sharing_memory(SharedMemoryBound::new(64 << 20, 4_096))
    .granting(scopes)
    .routing(OutputRouting::Discard, OutputRouting::Discard)
}

fn heartbeats(directory: &Path) -> usize {
    std::fs::read(directory.join("out").join("beats")).map_or(0, |bytes| bytes.len())
}

/// Waits for the payload's heartbeat, requests the stop, and returns how
/// the Waking ended and how long the stop took.
fn stopped(script: &str, directory: &Path) -> Option<(TerminalOutcome, Duration)> {
    let sandbox = sandbox()?;
    let stop = StopRequest::new();
    let handle = sandbox
        .launch_stoppable(&running(directory, script), &stop)
        .expect("the sandbox starts");
    let ready = Instant::now() + Duration::from_secs(20);
    while heartbeats(directory) == 0 {
        assert!(Instant::now() < ready, "the payload never started beating");
        std::thread::sleep(Duration::from_millis(20));
    }
    let started = Instant::now();
    stop.request();
    let outcome = handle.wait().expect("a stopped Waking still ends");
    Some((outcome, started.elapsed()))
}

fn assert_silent_afterwards(directory: &Path) {
    let at_end = heartbeats(directory);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        heartbeats(directory),
        at_end,
        "nothing the payload forked survives the stop"
    );
}

#[test]
fn a_stop_the_payload_honours_ends_it_and_everything_it_forked() {
    let scratch = tempfile::tempdir().unwrap();
    let Some((outcome, took)) = stopped(
        "( while : ; do printf x >> /out/beats ; sleep 0.02 ; done ) & while : ; do sleep 0.05 ; done",
        scratch.path(),
    ) else {
        return;
    };
    assert_eq!(outcome, TerminalOutcome::Signalled { signal: 15 });
    assert!(
        took < STOP_REQUEST_GRACE,
        "termination needed no grace: {took:?}"
    );
    assert_silent_afterwards(scratch.path());
}

#[test]
fn a_stop_the_payload_ignores_is_forced_once_the_grace_runs_out() {
    let scratch = tempfile::tempdir().unwrap();
    let Some((outcome, took)) = stopped(
        "trap '' TERM; ( trap '' TERM; while : ; do printf x >> /out/beats ; sleep 0.02 ; done ) & while : ; do sleep 0.05 ; done",
        scratch.path(),
    ) else {
        return;
    };
    assert_eq!(outcome, TerminalOutcome::Signalled { signal: 9 });
    assert!(
        took >= STOP_REQUEST_GRACE,
        "the grace was honoured: {took:?}"
    );
    assert!(
        took < STOP_REQUEST_GRACE + Duration::from_secs(5),
        "the helper, not the engine's backstop, forced it: {took:?}"
    );
    assert_silent_afterwards(scratch.path());
}

#[test]
fn a_stoppable_waking_nobody_stops_runs_to_its_own_end() {
    let Some(sandbox) = sandbox() else {
        return;
    };
    let scratch = tempfile::tempdir().unwrap();
    let handle = sandbox
        .launch_stoppable(&running(scratch.path(), "exit 7"), &StopRequest::new())
        .unwrap();
    assert_eq!(handle.wait().unwrap(), TerminalOutcome::Exited { code: 7 });
}
