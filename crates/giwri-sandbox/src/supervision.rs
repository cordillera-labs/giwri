//! One canonical way to run a child under a wall-clock ceiling and to end
//! everything it started.
//!
//! Both sandbox implementations use this and neither reimplements it. That is
//! the same one-canonical-implementation rule GIWRI applies to storage
//! verification, and it matters here for a specific reason: the development
//! implementation is only usable as a comparison against the real one if its
//! timeout and its process-group kill behave identically. Two hand-written
//! wait loops would drift.
//!
//! # Why a process group rather than a single child
//!
//! A payload that double-forks would otherwise survive the kill that ended its
//! parent. Every child is therefore started as the leader of its own process
//! group, and the timeout kill is addressed to the negated group identifier, so
//! it reaches everything descended from it and nothing else. For the real
//! sandbox this is a second line behind the PID namespace collapsing; for the
//! development implementation it is the only line there is.

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use std::io::{self, Read as _};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};

/// How often the supervisor asks whether the child has ended.
///
/// Small enough that the overshoot on a ceiling is a rounding error against
/// the roughly 10ms a sandboxed launch costs, and large enough that a long
/// Waking does not spin a core waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(2);

/// How a supervised child ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunOutcome {
    /// The child chose its own exit status.
    Exited {
        /// The status it chose.
        code: i32,
        /// Whatever it wrote to the captured stream, empty when nothing was
        /// captured.
        captured: String,
    },
    /// The child was terminated by a signal.
    Signalled {
        /// The signal number.
        signal: i32,
        /// Whatever it wrote to the captured stream before it died.
        captured: String,
    },
    /// The ceiling was reached and the whole process group was killed.
    TimedOut,
}

impl RunOutcome {
    /// What the child wrote to the captured stream.
    pub(crate) fn captured(&self) -> &str {
        match self {
            Self::Exited { captured, .. } | Self::Signalled { captured, .. } => captured,
            Self::TimedOut => "",
        }
    }
}

/// A running child, its process group, and the ceiling it runs under.
#[derive(Debug)]
pub(crate) struct Supervised {
    child: Child,
    pid: u32,
    limit: Duration,
}

impl Supervised {
    /// Starts `command` as the leader of its own process group, bounded by
    /// `limit`.
    ///
    /// The caller configures the child's streams. Any stream it piped is
    /// drained after the child ends rather than while it runs, so the caller
    /// must only pipe something bounded — the helper's single report line is,
    /// and a payload's own output never travels this way.
    pub(crate) fn start(command: &mut Command, limit: Duration) -> io::Result<Self> {
        // A group of its own, so the timeout kill can address the payload's
        // descendants without ever being able to address the engine's.
        command.process_group(0);
        let child = command.spawn()?;
        let pid = child.id();
        Ok(Self { child, pid, limit })
    }

    /// The child's process identifier, which is also its process group.
    pub(crate) const fn pid(&self) -> u32 {
        self.pid
    }

    /// Waits for the child, killing its whole process group if the ceiling is
    /// reached first.
    pub(crate) fn wait(mut self) -> io::Result<RunOutcome> {
        let deadline = Instant::now() + self.limit;
        loop {
            if let Some(status) = self.child.try_wait()? {
                let captured = self.drain()?;
                return Ok(match status.code() {
                    Some(code) => RunOutcome::Exited { code, captured },
                    // A reaped child that chose no exit status was ended by a
                    // signal, and `wait(2)` produces no third shape, so the
                    // fallback below is a total conversion rather than a case.
                    None => RunOutcome::Signalled {
                        signal: status.signal().unwrap_or(0),
                        captured,
                    },
                });
            }
            if Instant::now() >= deadline {
                self.terminate_group();
                // The direct child is reaped so it cannot be left a zombie; the
                // rest of the group is already unreachable from here.
                self.child.wait()?;
                self.drain()?;
                return Ok(RunOutcome::TimedOut);
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// Kills everything in the child's process group.
    ///
    /// Addressed to the negated group identifier rather than to the child, so a
    /// payload that double-forked away from its parent is reached too.
    fn terminate_group(&self) {
        // A process identifier always fits a signed integer on Linux, where
        // pid_max is bounded far below `i32::MAX`, so this is a total
        // conversion rather than a case that could be taken.
        let group = i32::try_from(self.pid).unwrap_or(i32::MAX);
        // A group that has already ended is not an error: the race between the
        // deadline and the last member exiting is ordinary.
        let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);
    }

    fn drain(&mut self) -> io::Result<String> {
        let Some(mut stream) = self.child.stdout.take() else {
            return Ok(String::new());
        };
        let mut captured = String::new();
        stream.read_to_string(&mut captured)?;
        Ok(captured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    fn shell(script: &str, limit: Duration) -> Supervised {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Supervised::start(&mut command, limit).unwrap()
    }

    #[test]
    fn an_exit_status_is_reported_with_whatever_was_captured() {
        let supervised = shell("printf 'hello there'; exit 3", Duration::from_secs(30));
        assert!(supervised.pid() > 0);
        let outcome = supervised.wait().unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Exited {
                code: 3,
                captured: "hello there".to_owned()
            }
        );
        assert_eq!(outcome.captured(), "hello there");
        assert_eq!(outcome.clone(), outcome);
        assert!(format!("{outcome:?}").contains("Exited"));
    }

    #[test]
    fn a_signalled_child_is_distinguished_from_one_that_chose_its_status() {
        let outcome = shell("printf partial; kill -9 $$", Duration::from_secs(30))
            .wait()
            .unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Signalled {
                signal: 9,
                captured: "partial".to_owned()
            },
            "a signal is not an exit status, and collapsing them loses the fault"
        );
        assert_eq!(outcome.captured(), "partial");
    }

    #[test]
    fn a_child_whose_stream_was_never_piped_captures_nothing() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("printf ignored")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let outcome = Supervised::start(&mut command, Duration::from_secs(30))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Exited {
                code: 0,
                captured: String::new()
            }
        );
    }

    #[test]
    fn a_child_that_cannot_be_started_is_a_refusal_rather_than_a_running_sandbox() {
        let mut command = Command::new("/nonexistent/giwri-sandbox-helper");
        let error = Supervised::start(&mut command, Duration::from_secs(1))
            .expect_err("there is no such program");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// The grandchild is the whole point: a payload that double-forks must not
    /// outlive the ceiling that ended its parent. It heartbeats into a file so
    /// the assertion is about a process that was actually still running, not
    /// about one that might never have started.
    #[test]
    fn a_ceiling_kills_the_whole_process_group_including_what_it_forked_away() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        let script = format!(
            "( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) & sleep 30",
            beats = beats.display()
        );

        let outcome = shell(&script, Duration::from_millis(300)).wait().unwrap();
        assert_eq!(outcome, RunOutcome::TimedOut);
        assert_eq!(outcome.captured(), "");

        let at_kill = std::fs::read(&beats).unwrap().len();
        assert!(
            at_kill > 0,
            "the grandchild must have been running, or this proves nothing"
        );
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            std::fs::read(&beats).unwrap().len(),
            at_kill,
            "heartbeats stop dead at the kill and never resume"
        );
    }
}
