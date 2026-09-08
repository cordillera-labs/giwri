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

/// A domain type of GIWRI's own whose methods happen to share the names of two
/// execution verbs. `NixStatus` is the live example, and it is called in
/// production, so a rule matching method names rather than receiver types would
/// refuse shipped code that never touches a process.
struct NixStatus;

impl NixStatus {
    fn status(&self) -> u8 {
        0
    }

    fn output(&self) -> u8 {
        0
    }
}

fn main() {
    let mut command = Command::new("/bin/true");

    // Starting a process outside the boundary crate: flagged, three ways.
    let _child = command.spawn();
    let _status = command.status();
    let _output = command.output();

    // Asking for group leadership outside the boundary crate: flagged.
    command.process_group(0);

    // Reaching for the lifecycle syscalls directly: flagged.
    let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);
    let _ = waitid(Id::Pid(Pid::from_raw(1)), WaitPidFlag::WEXITED);

    // The domain type: not flagged, because the receiver is not a Command.
    let answered = NixStatus;
    let _ = answered.status();
    let _ = answered.output();
}
