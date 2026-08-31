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

use nix::fcntl::{FcntlArg, OFlag, fcntl};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use std::io::{self, Read as _, Write as _};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};

/// How often the supervisor asks whether the child has ended.
///
/// Small enough that the overshoot on a ceiling is a rounding error against
/// the roughly 10ms a sandboxed launch costs, and large enough that a long
/// Waking does not spin a core waiting for it.
const POLL_INTERVAL: Duration = Duration::from_millis(2);

/// How long a spawn refused with `ETXTBSY` keeps being retried.
///
/// The kernel refuses to execute a file any process still holds open for
/// writing. That is a race rather than a fault: an engine writes a helper or a
/// payload, closes it, and another thread that forked in between has not yet
/// reached its own `exec`, where the descriptor's close-on-exec flag finally
/// clears it. The window is microseconds, so a short bounded wait covers it,
/// and a bound rather than a spin means a file genuinely held open by a writer
/// is still reported instead of hanging.
const BUSY_ATTEMPTS: u32 = 25;
const BUSY_INTERVAL: Duration = Duration::from_millis(4);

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
    TimedOut {
        /// Whatever it wrote to the captured stream before the ceiling — a
        /// report racing the backstop must survive it, not be discarded with
        /// the process group.
        captured: String,
    },
}

impl RunOutcome {
    /// What the child wrote to the captured stream.
    pub(crate) fn captured(&self) -> &str {
        match self {
            Self::Exited { captured, .. }
            | Self::Signalled { captured, .. }
            | Self::TimedOut { captured } => captured,
        }
    }
}

/// Spawns `command`, waiting out a transient `ETXTBSY`.
///
/// This sits here, in the one primitive both sandbox implementations start
/// their children through, rather than at either call site. Anything that
/// writes an executable and then runs it can lose this race — the engine
/// materializing a payload into an execution view every bit as much as a test
/// writing a stand-in helper — so a mitigation at one call site would leave the
/// other exposed.
///
/// It is bounded rather than indefinite. A file some process is genuinely
/// holding open for writing is a real fault, and it has to be reported as the
/// errno the kernel gave rather than waited on forever.
fn spawn_past_transient_busy(command: &mut Command) -> io::Result<Child> {
    for _ in 0..BUSY_ATTEMPTS {
        match command.spawn() {
            Err(error) if error.kind() == io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(BUSY_INTERVAL);
            }
            settled => return settled,
        }
    }
    command.spawn()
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
        Self::start_telling(command, limit, None)
    }

    /// Starts `command` as [`Self::start`] does, first writing `input` to its
    /// standard input and closing it.
    ///
    /// The write happens before the wait rather than during it, and it runs
    /// under the same wall-clock ceiling the wait would have imposed. A helper
    /// ordinarily reads its whole request as its first act, so the write
    /// completes on its first attempt and the ceiling never enters into it; a
    /// helper that starts and then never drains would otherwise fill the pipe
    /// buffer and hold this thread forever, with no deadline, no kill, and no
    /// reap. That is the one supervision promise this module makes, so the
    /// transmission keeps it too.
    pub(crate) fn start_telling(
        command: &mut Command,
        limit: Duration,
        input: Option<&str>,
    ) -> io::Result<Self> {
        // A group of its own, so the timeout kill can address the payload's
        // descendants without ever being able to address the engine's.
        command.process_group(0);
        let child = spawn_past_transient_busy(command)?;
        let pid = child.id();
        // Constructed before the request is written rather than after, so the
        // transmission can reach the same process-group kill the wait does.
        let mut supervised = Self { child, pid, limit };
        if let Some(input) = input {
            // Taken rather than borrowed, so the descriptor is dropped — and
            // the helper's read reaches end of file — the moment it is written.
            let mut pipe =
                supervised.child.stdin.take().ok_or_else(|| {
                    io::Error::other("the child was given no standard input to read")
                })?;
            supervised.tell(&mut pipe, input.as_bytes())?;
        }
        Ok(supervised)
    }

    /// Writes `input` to `pipe` under the child's own ceiling.
    ///
    /// The descriptor is made non-blocking so no single write can outlast the
    /// deadline, and the wait between attempts is the same poll this module
    /// waits on a child with. Reaching the ceiling ends the process group and
    /// reaps the direct child through the one kill idiom [`Self::wait`] uses,
    /// so a helper that never read its request leaves nothing behind.
    fn tell(&mut self, pipe: &mut std::process::ChildStdin, input: &[u8]) -> io::Result<()> {
        fcntl(&*pipe, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).map_err(io::Error::from)?;
        let deadline = Instant::now() + self.limit;
        let mut written = 0;
        while written < input.len() {
            if Instant::now() >= deadline {
                self.terminate_group();
                self.child.wait()?;
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the child never read its request within its ceiling",
                ));
            }
            let settled = pipe.write(&input[written..]);
            if matches!(&settled, Err(error) if error.kind() == io::ErrorKind::WouldBlock) {
                std::thread::sleep(POLL_INTERVAL);
                continue;
            }
            // A child that ended before reading its request is not a failure to
            // start it: it is a child that will report — or fail to report — for
            // its own reasons, and diagnosing that as an unstartable helper
            // would name the wrong fault. A truncated request is read as a
            // protocol refusal at the far end, which is the truthful diagnosis.
            match settled {
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                settled => written += settled?,
            }
        }
        Ok(())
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
                let captured = self.drain()?;
                return Ok(RunOutcome::TimedOut { captured });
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
    use std::path::{Path, PathBuf};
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

    /// An executable still held open for writing, which is the exact condition
    /// the kernel refuses with `ETXTBSY`. Holding the handle makes it
    /// deterministic rather than a race to be hoped for.
    fn written_but_still_open(directory: &Path) -> (PathBuf, std::fs::File) {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;

        let path = directory.join("payload");
        let mut writer = std::fs::File::create(&path).unwrap();
        writer.write_all(b"#!/bin/sh\nexit 0\n").unwrap();
        writer.flush().unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        (path, writer)
    }

    fn starting(path: &Path) -> io::Result<Supervised> {
        let mut command = Command::new(path);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Supervised::start(&mut command, Duration::from_secs(30))
    }

    /// The race the retry exists for: the writer lets go while the supervisor
    /// is still waiting, and the child starts normally.
    #[test]
    fn a_transiently_busy_executable_is_waited_out_rather_than_refused() {
        let scratch = tempfile::tempdir().unwrap();
        let (path, writer) = written_but_still_open(scratch.path());

        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            drop(writer);
        });

        let outcome = starting(&path)
            .expect("a file somebody is about to stop writing is not an unstartable one")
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

    /// The bound: a file genuinely held open for writing is reported as the
    /// errno the kernel gave, not waited on forever and not renamed into some
    /// other fault.
    #[test]
    fn a_persistently_busy_executable_is_reported_as_busy() {
        let scratch = tempfile::tempdir().unwrap();
        let (path, writer) = written_but_still_open(scratch.path());

        let error = starting(&path).expect_err("the file is still open for writing");
        assert_eq!(error.kind(), io::ErrorKind::ExecutableFileBusy);

        drop(writer);
        starting(&path)
            .expect("and it starts once the writer lets go")
            .wait()
            .unwrap();
    }

    #[test]
    fn a_child_that_cannot_be_started_is_a_refusal_rather_than_a_running_sandbox() {
        let mut command = Command::new("/nonexistent/giwri-sandbox-helper");
        let error = Supervised::start(&mut command, Duration::from_secs(1))
            .expect_err("there is no such program");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// A helper's report can land on the pipe in the same instant the backstop
    /// fires. Draining the stream and then discarding it turned that report
    /// into silence; the timeout must carry whatever was captured before it.
    #[test]
    fn a_ceiling_preserves_whatever_was_captured_before_it() {
        let outcome = shell("printf late-words; sleep 30", Duration::from_millis(300))
            .wait()
            .unwrap();
        assert_eq!(
            outcome,
            RunOutcome::TimedOut {
                captured: "late-words".to_owned()
            }
        );
        assert_eq!(outcome.captured(), "late-words");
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
        assert_eq!(
            outcome,
            RunOutcome::TimedOut {
                captured: String::new()
            }
        );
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

    /// A caller that asks for a request to be written but pipes no standard
    /// input is a caller with a bug, and it is reported as one rather than
    /// silently starting a helper that will never receive its request.
    #[test]
    fn writing_a_request_to_a_child_with_no_piped_input_is_reported() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("exit 0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let error = Supervised::start_telling(&mut command, Duration::from_millis(200), Some("x"))
            .expect_err("there is nothing to write to");
        assert!(error.to_string().contains("no standard input"));
    }

    /// A helper that starts and then never drains its standard input must not
    /// hold the engine thread forever once the pipe buffer fills. The write is
    /// bounded by the same ceiling the run is, and reaching it ends the whole
    /// process group exactly as the wait's backstop would.
    #[test]
    fn a_child_that_starts_but_never_reads_is_bounded_by_its_ceiling() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        let script = format!(
            "( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) & sleep 30",
            beats = beats.display()
        );
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Larger than any pipe buffer, so the write cannot complete without a
        // reader and the ceiling is what decides.
        let request = "x".repeat(1 << 20);

        let started = Instant::now();
        let error =
            Supervised::start_telling(&mut command, Duration::from_millis(300), Some(&request))
                .expect_err("a child that never reads its request cannot be waited on forever");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the write returned only because the ceiling bounded it"
        );

        let at_kill = std::fs::read(&beats).unwrap().len();
        assert!(
            at_kill > 0,
            "the group must have been running, or this proves nothing"
        );
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            std::fs::read(&beats).unwrap().len(),
            at_kill,
            "the ceiling ends the whole process group, not merely the write"
        );
    }

    /// A child that ends before reading is not an unstartable child. The write
    /// fails with `EPIPE`, and the child's own report — or its absence — is the
    /// fact, not the broken pipe.
    #[test]
    fn a_child_that_never_reads_its_request_is_not_reported_as_unstartable() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("exit 3")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Large enough that the write cannot fit the pipe buffer, so it is the
        // reader's absence rather than a buffer that decides.
        let request = "x".repeat(1 << 20);
        let supervised =
            Supervised::start_telling(&mut command, Duration::from_secs(5), Some(&request))
                .expect("the child started");
        assert_eq!(
            supervised.wait().unwrap(),
            RunOutcome::Exited {
                code: 3,
                captured: String::new()
            }
        );
    }
}
