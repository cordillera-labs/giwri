// compile-flags: --test
//
// Compiled as a test harness, which is the other exemption and a different
// predicate from the one `giwri_threshold.rs` exercises: a crate's unit tests
// share its crate name, and an integration test compiles under a name of its
// own, so neither is reachable by a crate-name check. A witness that starts
// `/bin/true` to find out what this host can do must reach the kernel directly,
// or it is asserting about GIWRI's own wrapper rather than about the kernel.
// The real `nix`, loaded from the sysroot: `rustc-dev` ships it, and the lint
// resolves these two calls by their `DefId`, so a stand-in auxiliary crate of
// the same name would be both ambiguous against the sysroot copy and a weaker
// test than the crate the rule is actually about.
#![feature(rustc_private)]

extern crate nix;

use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{Id, WaitPidFlag, waitid};
use nix::unistd::Pid;
use std::os::unix::process::CommandExt as _;
use std::process::Command;

#[test]
fn a_witness_may_reach_the_operating_system_itself() {
    let mut command = Command::new("/bin/true");
    let _child = command.spawn();
    let _status = command.status();
    let _output = command.output();
    command.process_group(0);
    // Reaching for the lifecycle syscalls directly: flagged.
    let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);
    let _ = waitid(Id::Pid(Pid::from_raw(1)), WaitPidFlag::WEXITED);
}
