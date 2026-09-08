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
use std::os::unix::process::CommandExt;
use std::process::Command;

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

macro_rules! became {
    ($command:expr) => {
        $command.exec()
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

#[test]
fn a_witness_may_reach_the_operating_system_itself() {
    let mut command = Command::new("/bin/true");
    let _child = command.spawn();
    let _status = command.status();
    let _output = command.output();
    command.process_group(0);
    // Reaching for the lifecycle syscalls directly: not flagged here,
    // because this compiles as a test target.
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

    // Replacing this process's image, in every spelling, and a receiver rustc
    // dereferences on the way to the method: the same crossings the sibling
    // fixture is flagged for, silent here.
    let _refused = command.exec();
    let _refused = CommandExt::exec(&mut command);
    let _refused = became!(command);
    let mut boxed = Box::new(Command::new("/bin/true"));
    let _child = boxed.spawn();
}
