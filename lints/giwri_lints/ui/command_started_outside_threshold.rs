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

/// An extension trait of this file's own, with a method whose name collides
/// with an execution verb and which is implemented for `Command` itself.
///
/// This is the mirror of the free function above, and the receiver's type
/// cannot tell them apart: the receiver here *is* a `Command`. Only the
/// resolved method can, and rustc has already resolved it.
///
/// The trait is kept in a module of its own because it is in scope wherever it
/// is imported, and `Ext::status` takes `&self` where the inherent operation
/// takes `&mut self` — so an import at file scope would win `main`'s ordinary
/// `command.status()` too, and quietly delete the very case this fixture is
/// mostly here to hold. That the ascription below compiles at all is the proof
/// that it wins here: the inherent `status` returns an `io::Result`.
mod extended {
    use std::process::Command;

    pub trait Ext {
        fn status(&self) -> u8;
    }

    impl Ext for Command {
        fn status(&self) -> u8 {
            0
        }
    }

    /// Not flagged: the receiver is a `Command`, the name is an execution
    /// verb, and the resolved method still touches no process.
    pub fn asked(command: &Command) -> u8 {
        let extended: u8 = command.status();
        extended
    }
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

    // Starting a process outside the boundary crate: flagged, three ways.
    let _child = command.spawn();
    let _status = command.status();
    let _output = command.output();

    // Asking for group leadership outside the boundary crate: flagged.
    command.process_group(0);

    // Reaching for the lifecycle syscalls directly: flagged.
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

    // Replacing this process's image is the fourth way `std` starts a
    // process with a `Command`, and the only one that leaves no child behind.
    let _refused = command.exec();
    let _refused = CommandExt::exec(&mut command);
    let _refused = became!(command);

    // A receiver rustc dereferences on the way to the method. Method
    // resolution finds `std::process::Command::spawn` through the `Box` just
    // as it does through a reference, so a rule reading the type the author
    // wrote rather than the method the compiler chose would let this through.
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

    // The domain type: not flagged, because the receiver is not a Command.
    let answered = NixStatus;
    let _ = answered.status();
    let _ = answered.output();

    // The free function: not flagged either, because `status` here is owned by
    // nobody but this file, whatever its first argument happens to be.
    let _ = status(&mut command, &["--version"]);

    // The extension trait, from the module that owns it: not flagged
    // either. Its receiver is a `Command`, its name is an execution verb, and
    // only the resolved method says it is neither of this rule's concerns.
    let _extended = extended::asked(&command);
}
