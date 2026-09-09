//! The witness for `has_ended` under an ancestor that auto-reaps.
//!
//! `GroupLeader::has_ended` folds `ECHILD` into "ended", and the reasoning is
//! the subtle part of that method: an ancestor leaving `SIGCHLD` at `SIG_IGN`,
//! or installing a handler with `SA_NOCLDWAIT`, makes the kernel collect
//! children itself. Under either, a child that has ended leaves no zombie, its
//! identifier is already free for reuse, and `waitid` answers `ECHILD` rather
//! than an exit. Reading that as "not yet" — which an earlier shape of the
//! method did — spins a supervision loop to its ceiling, records a clean exit
//! as a timeout, and then signals a group the identifier may no longer name.
//!
//! Nothing in the unit tests enters through that door, because entering it
//! means changing a signal disposition: `nix`'s ways of doing that are `unsafe`
//! and the workspace `forbid`s unsafe code, and the disposition is
//! process-wide, so a test that set it would set it for every other test
//! sharing the harness process.
//!
//! This target enters from outside instead. It re-runs itself under a shell
//! that has ignored `SIGCHLD`, which costs no `unsafe` — an ignored disposition
//! is inherited across `exec`, and that inheritance is precisely what the
//! method's argument rests on — and it is its own process, so nothing else
//! sees the disposition.
//!
//! # Why the disposition is asserted rather than assumed
//!
//! Not every shell propagates it. Measured on this host: `bash` does, and
//! `dash` — which is `/bin/sh` on Debian and Ubuntu — does not; it restores
//! `SIGCHLD` to `SIG_DFL` before `exec`, wanting the signal for its own job
//! control. A test that assumed the propagation and got `dash`'s behavior would
//! still pass, on an ordinary zombie and an ordinary exit status, having
//! witnessed nothing at all. So the inner run reads its own disposition out of
//! `/proc/self/status` first and fails if the door did not open. Degrading
//! silently into a test that proves nothing is the failure this file exists to
//! avoid, and not one to leave to a shell's discretion.

use giwri_threshold::process::{start, start_leading_group};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Set on the inner run, and the only thing that tells the two halves apart.
const INNER_RUN: &str = "GIWRI_THRESHOLD_AUTO_REAPED_WITNESS";

/// The test's own name, for the `--exact` the outer half passes the inner.
const TEST_NAME: &str = "a_child_the_kernel_collected_is_reported_as_ended";

/// The bit `/proc/self/status` sets in `SigIgn` for an ignored `SIGCHLD`.
///
/// The field is a hexadecimal mask over the signal numbers, counted from one:
/// `SIGCHLD` is 17, so it is bit 16.
const SIGCHLD_IGNORED: u64 = 1 << 16;

/// `ECHILD`, which is 10 on every architecture GIWRI builds on. `nix` is a
/// dependency of the crate under test rather than of this target.
const ECHILD: i32 = 10;

#[test]
fn a_child_the_kernel_collected_is_reported_as_ended() {
    if std::env::var_os(INNER_RUN).is_none() {
        run_again_with_sigchld_ignored();
        return;
    }

    assert!(
        sigchld_is_ignored(),
        "the ignored SIGCHLD did not survive the exec, so this run would witness an \
         ordinary zombie rather than an auto-reaped child, and prove nothing"
    );

    let mut child = Command::new("/bin/sh");
    child
        .arg("-c")
        .arg("exit 3")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let leader = start_leading_group(child).expect("a shell that exits at once starts");

    // The kernel collects this child the moment it exits, so what `has_ended`
    // has to read is `ECHILD` and not an exit status. The deadline is the
    // supervision loop this method exists to serve: the wrong answer here is
    // "not yet", forever, and a hang is what that looks like.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !leader.has_ended() {
        assert!(
            Instant::now() < deadline,
            "an auto-reaped child was still being reported as running; `ECHILD` is \
             being read as 'ask again', which is the defect this witnesses against"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // And the collection that follows refuses, which is the other half of the
    // claim: the end is reported truthfully and its status is gone, because the
    // kernel took it. A caller learns that the child ended and cannot learn what
    // it ended with — the truth of the situation, and better than a fabricated
    // status or a wait that never returns.
    let refusal = leader
        .reap()
        .expect_err("the kernel already collected this child");
    assert_eq!(
        refusal.raw_os_error(),
        Some(ECHILD),
        "the refusal was `{refusal}`, not the ECHILD that says the child is nobody's \
         left to collect"
    );
}

/// Runs this same test again, in a process whose `SIGCHLD` is ignored.
///
/// `trap '' CHLD` sets the disposition to `SIG_IGN` and `exec` replaces the
/// shell with this test binary, which inherits it. Standard streams are
/// inherited too and the inner run is given `--nocapture`, so a failure inside
/// it reports as itself rather than as an exit code.
fn run_again_with_sigchld_ignored() {
    let executable = std::env::current_exe().expect("a running test binary has a path");
    let mut under_bash = Command::new("bash");
    under_bash
        .arg("-c")
        .arg("trap '' CHLD; exec \"$0\" \"$@\"")
        .arg(&executable)
        .arg("--exact")
        .arg(TEST_NAME)
        .arg("--nocapture")
        .env(INNER_RUN, "1");

    let inner = start(&mut under_bash).expect("every script in this repository needs bash");
    let ended = inner.reap().expect("the inner run is this process's child");
    assert!(
        ended.success(),
        "the run under an ignored SIGCHLD failed: {ended}"
    );
}

/// Whether this process inherited an ignored `SIGCHLD`.
///
/// Read out of `/proc/self/status` rather than asked of the kernel through
/// `sigaction`, which is an `unsafe fn` the workspace forbids. The file is the
/// same fact by another route.
fn sigchld_is_ignored() -> bool {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux has /proc/self/status");
    let ignored = status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .expect("/proc/self/status states the ignored-signal mask");
    let mask = u64::from_str_radix(ignored.trim(), 16).expect("the mask is hexadecimal");
    mask & SIGCHLD_IGNORED != 0
}
