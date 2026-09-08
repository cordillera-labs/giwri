// The real `nix`, loaded from the sysroot: `rustc-dev` ships it, and the lint
// resolves these two calls by their `DefId`, so a stand-in auxiliary crate of
// the same name would be both ambiguous against the sysroot copy and a weaker
// test than the crate the rule is actually about.
#![feature(rustc_private)]

extern crate nix;

use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{Id, WaitPidFlag, waitid};
use nix::unistd::Pid;
use std::os::unix::process::CommandExt;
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

/// A free function whose name collides with an execution verb and whose first
/// argument is a `Command`.
///
/// This is the shape the boundary rule invites an author to write: a helper
/// that configures a command and hands it on. Nothing about it crosses the
/// boundary, so a rule that classified a universal call by the callee's name
/// and the type of its first argument — rather than by which type owns the
/// callee — would break the build over a coincidence of English.
fn status(command: &mut Command, arguments: &[&str]) -> u8 {
    command.args(arguments);
    0
}

/// A wrapper macro over each forbidden operation.
///
/// An expansion is not an exemption. A rule a `macro_rules!` can hide is a rule
/// that holds only until somebody writes the wrapper, and the wrapper is the
/// obvious thing to write when the rule is in the way.
macro_rules! started {
    ($command:expr) => {
        $command.spawn()
    };
}

macro_rules! signalled {
    ($pid:expr) => {
        kill($pid, Signal::SIGKILL)
    };
}

macro_rules! asked {
    ($pid:expr) => {
        waitid(Id::Pid($pid), WaitPidFlag::WEXITED)
    };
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

    // Universal call syntax spells every one of them, compiles the same, and
    // is a different HIR node — so the rule has to reach it there too.
    let _child = Command::spawn(&mut command);
    let _status = Command::status(&mut command);
    let _output = Command::output(&mut command);
    CommandExt::process_group(&mut command, 0);

    // And a macro expansion hides none of them.
    let _hidden = started!(command);
    let _ = signalled!(Pid::from_raw(-1));
    let _ = asked!(Pid::from_raw(1));

    // The domain type: not flagged, because the receiver is not a Command.
    let answered = NixStatus;
    let _ = answered.status();
    let _ = answered.output();

    // The free function: not flagged either, because `status` here is owned by
    // nobody but this file, whatever its first argument happens to be.
    let _ = status(&mut command, &["--version"]);
}
