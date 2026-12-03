//! Names that mean something different in the program that reads them.
//!
//! `/proc/self` and `/proc/thread-self` are resolved against the process doing
//! the resolving. Inside this process a held descriptor's `/proc/self/fd/<n>`
//! names the directory it holds — which is why an anchored project roots its
//! caches there, and why every path derived from that root is correct *here*.
//! Handed to another program, the same text is resolved against *that*
//! program's descriptor table, where `<n>` names nothing, a pipe, or somebody
//! else's file.
//!
//! GIWRI shipped that defect twice, one provider at a time: the OCI provider
//! handed such a root to the sandbox helper as a projection source (#169), and
//! the Nix provider handed one to `nix build --out-link`. Each was correct by
//! every in-process test, because an in-process test resolves the name through
//! the table that made it. So the refusal is stated once, here, and applied at
//! the crossing every external command already takes —
//! [`crate::process`]'s starts — rather than at each place a path happens to
//! be composed. A name that must reach another program is
//! [`crate::anchored_walk::Directory::exported_path`]'s, never the descriptor
//! alias.
//!
//! # What is and is not examined
//!
//! The *arguments* and *environment values* are examined, because those are
//! the text the started program reads and resolves for itself. The program
//! path and the working directory are not: both are resolved by the starting
//! side — `chdir` and `execve` run in the forked child before the image is
//! replaced, while its descriptor table is still this process's — so a
//! descriptor alias there means what it meant here. That is deliberate and
//! relied upon: a held directory is a working directory by its descriptor
//! name.
//!
//! This module is plain text inspection with no operating-system call, so it
//! is compiled on every target: `giwri-sandbox`'s specification validation is
//! portable and states the same refusal through [`is_process_relative`].

use std::ffi::OsStr;
use std::io;
use std::process::Command;

/// The `/proc` entries that name whichever process reads them.
const PROCESS_RELATIVE_ROOTS: [&str; 2] = ["/proc/self", "/proc/thread-self"];

/// Whether `value`, read by another program, would be resolved through that
/// program's own `/proc/self` or `/proc/thread-self` rather than this one's.
///
/// The value is examined whole, and so is each `:`-separated member of it and
/// whatever follows its first `=`, because a program reads a path out of
/// `--option=<path>` and out of a search list as surely as out of a bare
/// argument. Containment is by whole component, so `/proc/selfish` is not
/// refused: it names a different entry, and the same one in every process.
#[must_use]
pub fn is_process_relative(value: &OsStr) -> bool {
    let bytes = value.as_encoded_bytes();
    let assigned = bytes
        .iter()
        .position(|byte| *byte == b'=')
        .map(|at| &bytes[at + 1..]);
    std::iter::once(bytes)
        .chain(assigned)
        .flat_map(|candidate| candidate.split(|byte| *byte == b':'))
        .any(|member| {
            PROCESS_RELATIVE_ROOTS.iter().any(|root| {
                member
                    .strip_prefix(root.as_bytes())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
            })
        })
}

/// Refuses `command` when any argument or environment value it would hand the
/// started program is [`is_process_relative`].
///
/// # Errors
///
/// An [`io::ErrorKind::InvalidInput`] refusal naming the first such value,
/// before anything is started.
pub fn refuse_process_relative(command: &Command) -> io::Result<()> {
    let arguments = command.get_args();
    let values = command.get_envs().filter_map(|(_, value)| value);
    match arguments
        .chain(values)
        .find(|value| is_process_relative(value))
    {
        None => Ok(()),
        Some(value) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} would be handed {}, a name beneath /proc/self that the started program \
                 resolves against its own process rather than this one",
                command.get_program().to_string_lossy(),
                value.to_string_lossy()
            ),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_through_the_reader_s_own_process_is_recognized_wherever_it_is_spelled() {
        for spelled in [
            "/proc/self",
            "/proc/self/fd/3/.giwri/runtime/nix-held-roots/x",
            "/proc/thread-self/fd/4",
            "--out-link=/proc/self/fd/3/held",
            "/usr/bin:/proc/self/fd/5/bin",
            "NAME=/usr/bin:/proc/thread-self/cwd",
        ] {
            assert!(is_process_relative(OsStr::new(spelled)), "{spelled}");
        }
        for spelled in [
            "",
            "/proc/selfish/fd/3",
            "/proc/1234/fd/3",
            "proc/self/fd/3",
            "./runtime#toolchain",
            "/home/user/project/.giwri/runtime",
            "--print-out-paths",
            "sandbox",
        ] {
            assert!(!is_process_relative(OsStr::new(spelled)), "{spelled}");
        }
    }

    #[test]
    fn a_command_is_refused_for_an_argument_or_an_environment_value_and_nothing_else() {
        let mut plain = Command::new("/proc/self/exe");
        plain
            .current_dir("/proc/self/fd/3")
            .args(["build", "--out-link", "/home/user/held"])
            .env("HOME", "/home/user")
            .env_remove("NIX_CONFIG");
        assert!(
            refuse_process_relative(&plain).is_ok(),
            "the program and the working directory are resolved before the image is replaced"
        );

        let mut argument = Command::new("nix");
        argument.args(["build", "--out-link", "/proc/self/fd/3/held"]);
        let refusal = refuse_process_relative(&argument).expect_err("an argument");
        assert_eq!(refusal.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(
            refusal.to_string(),
            "nix would be handed /proc/self/fd/3/held, a name beneath /proc/self that the started \
             program resolves against its own process rather than this one"
        );

        let mut environment = Command::new("git");
        environment.env("GIT_DIR", "/proc/thread-self/fd/7");
        assert!(
            refuse_process_relative(&environment)
                .expect_err("an environment value")
                .to_string()
                .contains("/proc/thread-self/fd/7")
        );
    }
}
