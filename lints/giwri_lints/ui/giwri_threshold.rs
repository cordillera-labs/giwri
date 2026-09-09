// This file compiles as crate `giwri_threshold` — a dylint ui fixture's crate
// name is its file stem — so it stands in for the boundary crate's own source.
// Everything below is exactly what the sibling fixture is flagged for, and none
// of it is flagged here: implementing the rules is not breaking them.
// The real `nix`, loaded from the sysroot: `rustc-dev` ships it, and the lint
// resolves these two calls by their `DefId`, so a stand-in auxiliary crate of
// the same name would be both ambiguous against the sysroot copy and a weaker
// test than the crate the rule is actually about.
#![feature(rustc_private)]

extern crate nix;

use nix::fcntl::AtFlags;
use nix::sys::signal::{Signal, kill, killpg};
use nix::sys::wait::{Id, WaitPidFlag, wait, waitid, waitpid};
use nix::unistd::{Pid, execv, execve, execveat, execvp, execvpe, fexecve};
use std::ffi::CStr;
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

fn main() {
    let mut command = Command::new("/bin/true");
    let _child = command.spawn();
    let _status = command.status();
    let _output = command.output();
    command.process_group(0);
    // Reaching for the lifecycle syscalls directly: not flagged here,
    // because this is the boundary crate itself.
    let _ = kill(Pid::from_raw(-1), Signal::SIGKILL);
    let _ = waitid(Id::Pid(Pid::from_raw(1)), WaitPidFlag::WEXITED);

    // The siblings of those two, which are the same three mechanisms under
    // different names: a group signal that needs no negation to be one, and the
    // two reaping collections — the step that frees the identifier a later
    // signal may still be addressed to, which is the incident behind the rule.
    let _ = killpg(Pid::from_raw(1), Signal::SIGKILL);
    let _ = waitpid(Pid::from_raw(-1), Some(WaitPidFlag::WNOHANG));
    let _ = wait();

    // Replacing this process's image, spelled through `nix` rather than
    // through `CommandExt::exec`. Safe code, and the same crossing.
    let program = CStr::from_bytes_with_nul(b"/bin/true\0").unwrap();
    let argv = [program];
    let env: [&CStr; 0] = [];
    let _ = execv(program, &argv);
    let _ = execve(program, &argv, &env);
    let _ = execvp(program, &argv);
    let _ = execvpe(program, &argv, &env);
    let _ = fexecve(std::io::stdin(), &argv, &env);
    let _ = execveat(std::io::stdin(), program, &argv, &env, AtFlags::empty());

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

    // The operation named as a value rather than called here. Passing an
    // associated function to an iterator adapter is idiomatic Rust that an
    // author writes with no thought of evasion, and an indirect call through a
    // local resolves to the local rather than to what it holds — so this
    // expression is the only place the definition is still nameable.
    let mut prepared = [Command::new("/bin/true")];
    let _started: Vec<_> = prepared.iter_mut().map(Command::spawn).collect();
    let begin: fn(&mut Command) -> std::io::Result<std::process::Child> = Command::spawn;
    let _child = begin(&mut command);
    let signal: fn(Pid, Signal) -> nix::Result<()> = kill;
    let _ = signal(Pid::from_raw(-1), Signal::SIGKILL);
}
