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

use crate::capture::{COMPLETION_GRACE, EngineWriteEnd, POLL_INTERVAL};
use crate::spec::StreamCapture;
use giwri_definition::StreamName;
use nix::fcntl::{FcntlArg, OFlag, fcntl};
use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{Id, WaitPidFlag, WaitStatus, waitid};
use nix::unistd::Pid;
use std::io::{self, Read as _, Write as _};
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};

/// How long a spawn refused with `ETXTBSY` keeps being retried.
///
/// The kernel refuses to execute a file any process still holds open for
/// writing. That is a race rather than a fault: an engine writes a helper or a
/// payload, closes it, and another thread that forked in between has not yet
/// reached its own `exec`, where the descriptor's close-on-exec flag finally
/// clears it. A bound rather than a spin means a file genuinely held open by a
/// writer is still reported instead of hanging.
///
/// The window is not the microseconds a bare `fork`/`exec` pair would hold it
/// for. The process holding the inherited descriptor may be a sandbox stage
/// that unshares namespaces, mounts a view and pivots into it before reaching
/// its own `exec` — milliseconds of setup, and more on a loaded host — so the
/// budget is the setup a holder can plausibly be part-way through rather than
/// the length of a scheduling hiccup. Half a second is far longer than any
/// legitimate holder and still short enough that a genuinely busy file is
/// reported promptly.
const BUSY_ATTEMPTS: u32 = 125;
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
/// This sits here, in the one primitive every child of a sandbox is started
/// through, rather than at any one call site. Anything that writes an
/// executable and then runs it can lose this race — the engine materializing a
/// payload into an execution view every bit as much as a test writing a
/// stand-in helper — so a mitigation at one call site would leave the others
/// exposed. It is public because the stage-1 helper is a separate binary and
/// starts the payload itself: the exec that runs a *just-materialized* image is
/// the one most exposed to this, and it is reached from there rather than from
/// [`Supervised::start`].
///
/// It is bounded rather than indefinite. A file some process is genuinely
/// holding open for writing is a real fault, and it has to be reported as the
/// errno the kernel gave rather than waited on forever.
///
/// # Errors
///
/// Whatever the spawn itself refused with, unchanged — including the
/// `ETXTBSY` this waits out, once it has stopped being transient. A caller
/// sees the errno the kernel gave rather than a fault of this function's own
/// invention, so a genuinely busy image is still reported as busy.
pub fn spawn_past_transient_busy(command: &mut Command) -> io::Result<Child> {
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
    /// reached first, and answering to `drain` while it does.
    ///
    /// One loop rather than two, because the three things that can end an
    /// attempt — the payload ending, the wall-clock ceiling, and a capture
    /// breach — are decided against each other and a second loop would have to
    /// guess what the first had decided.
    ///
    /// A breach is checked beside the deadline and acted on identically: the
    /// group is ended for it. Which of the two happened is not recorded here —
    /// the capture itself says whether it breached, and the terminal boundary
    /// is where "a breach outranks whatever the wait saw" is applied, because
    /// that is where the recorded disposition is decided.
    ///
    /// `None` is a Waking whose streams nothing drains, which is every Waking
    /// the availability probe runs and every one whose routing names no pipe.
    pub(crate) fn wait_draining(
        mut self,
        mut drain: Option<&mut StreamDrain>,
    ) -> io::Result<RunOutcome> {
        let deadline = Instant::now() + self.limit;
        loop {
            if exited(&self.child) {
                // The payload tree has ended, so the engine lets its own write
                // ends go: from here on an end of stream means the payload's
                // last writer closed rather than that it had not opened yet.
                //
                // `exited` asked without reaping, so the child is still a
                // zombie here and still owns the process identifier `settle`
                // may need to address as a group. Only once `settle` is done
                // with it — the readers finished, or the group it may have
                // signalled is settled — is the child actually collected,
                // below, so the identifier it hands `settle` cannot have been
                // handed to some unrelated process in the meantime.
                if let Some(drain) = drain.as_deref_mut() {
                    drain.release();
                    drain.settle(&self.child);
                }
                let status = self.child.wait()?;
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
            let breached = drain
                .as_deref()
                .is_some_and(|drain| drain.breached.load(Ordering::SeqCst));
            if breached || Instant::now() >= deadline {
                self.terminate_group();
                // The direct child is reaped so it cannot be left a zombie; the
                // rest of the group is already unreachable from here.
                self.child.wait()?;
                if let Some(drain) = drain.as_deref_mut() {
                    drain.release();
                    drain.give_up.store(true, Ordering::SeqCst);
                }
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

/// Whether the direct child has ended — asked without reaping it.
///
/// # Why this is not `Child::try_wait`
///
/// [`Child::try_wait`] answers the same question and *collects* the child
/// while doing so, and collecting it is what makes the answer dangerous here.
/// The child was started as the leader of its own process group, so the group
/// identifier [`StreamDrain::settle`] may still need to signal is this
/// child's own process identifier. A reaped process identifier is free for
/// the kernel to hand to an unrelated process immediately, and everything
/// that runs after the exit — the whole of `settle`'s grace, and the kill it
/// may end with — would otherwise run holding nothing but that recycled
/// number. A host busy enough to wrap around inside the grace would have had
/// an unrelated process group killed by a signal that had no business
/// reaching it.
///
/// `waitid` with `WNOWAIT` reports the exit and leaves the child a zombie. A
/// zombie still owns its process identifier — that is what a zombie *is* — so
/// the group identifier derived from it cannot be reused by anybody while
/// this module still has a use for it. The reap happens afterwards, in
/// [`Supervised::wait_draining`], once `settle` is done with the identifier
/// and there is nothing left to address through it.
///
/// An unanswerable wait is read as "not yet", so the deadline in
/// [`Supervised::wait_draining`]'s loop remains the one thing that always
/// ends the wait.
fn exited(child: &Child) -> bool {
    // A process identifier always fits a signed integer on Linux, where
    // pid_max is bounded far below `i32::MAX`, so this is a total conversion
    // rather than a case that could be taken.
    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap_or(i32::MAX));
    // `WEXITED` states which transition is being asked about, `WNOWAIT` leaves
    // it standing for the reap that follows, and `WNOHANG` is what makes this
    // a question rather than a wait.
    let flags = WaitPidFlag::WEXITED | WaitPidFlag::WNOWAIT | WaitPidFlag::WNOHANG;
    !matches!(
        waitid(Id::Pid(pid), flags),
        Ok(WaitStatus::StillAlive) | Err(_)
    )
}

/// The engine's side of a payload's own streams, watched by the one wait loop
/// that decides when an attempt is over.
///
/// It holds the endpoints so that the write ends this side keeps are released
/// at exactly the moment an end of stream starts meaning something, and the
/// two flags so that a reader can end an attempt and be ended by one.
#[derive(Debug)]
pub(crate) struct StreamDrain {
    engine_ends: Vec<EngineWriteEnd>,
    readers: Vec<Reader>,
    breached: Arc<AtomicBool>,
    give_up: Arc<AtomicBool>,
}

/// What one reader thread's join answered.
///
/// A panicking reader is a thread that ended, which is all the join waits for;
/// there is nothing in the panic payload to act on, and the caller wants an
/// engine-side fault it can report rather than a second panic. Separated from
/// the join so the mapping is testable without contriving a panic inside a
/// reader.
fn joined(result: std::thread::Result<io::Result<StreamCapture>>) -> io::Result<StreamCapture> {
    result.unwrap_or_else(|_| Err(io::Error::other("the stream reader thread panicked")))
}

/// One stream's reader thread, named by the stream it drains.
#[derive(Debug)]
pub(crate) struct Reader {
    pub(crate) stream: StreamName,
    pub(crate) reading: std::thread::JoinHandle<io::Result<StreamCapture>>,
}

impl StreamDrain {
    pub(crate) const fn new(
        engine_ends: Vec<EngineWriteEnd>,
        readers: Vec<Reader>,
        breached: Arc<AtomicBool>,
        give_up: Arc<AtomicBool>,
    ) -> Self {
        Self {
            engine_ends,
            readers,
            breached,
            give_up,
        }
    }

    /// Joins every reader, once the wait has decided the attempt is over.
    pub(crate) fn collect(self) -> Vec<(StreamName, io::Result<StreamCapture>)> {
        self.readers
            .into_iter()
            .map(|reader| (reader.stream, joined(reader.reading.join())))
            .collect()
    }

    /// Lets the engine's own write ends go.
    fn release(&mut self) {
        for engine_end in &mut self.engine_ends {
            engine_end.release();
        }
    }

    /// Waits out a stream that outlived the payload, and then ends the group.
    ///
    /// The payload has ended, and if its streams ended with it there is
    /// nothing to do. What this is for is the other case — a descendant still
    /// holding a write end — where a reader would otherwise wait out that
    /// descendant's whole life with neither ceiling watching. So the flush is
    /// waited for, and then at [`COMPLETION_GRACE`] the group is ended, the
    /// write end closes with it, and the read reaches its end.
    ///
    /// For the real sandbox this is a no-op by construction: stage 2 is PID 1
    /// of the payload's PID namespace, so its exit collapses the namespace and
    /// every descendant's write end with it. It is the development
    /// implementation, which has no PID namespace, that needs it — and one
    /// implementation for both is what keeps the two comparable.
    fn settle(&self, child: &Child) {
        let grace = Instant::now() + COMPLETION_GRACE;
        while !self.give_up.load(Ordering::SeqCst) && Instant::now() < grace {
            if self
                .readers
                .iter()
                .all(|reader| reader.reading.is_finished())
            {
                return;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        // A process identifier always fits a signed integer on Linux, so this
        // is a total conversion rather than a case that could be taken.
        let group = i32::try_from(child.id()).unwrap_or(i32::MAX);
        let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);
        self.give_up.store(true, Ordering::SeqCst);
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
        let outcome = supervised.wait_draining(None).unwrap();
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
            .wait_draining(None)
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
    fn a_child_is_still_a_zombie_when_settle_is_asked_to_signal_its_group() {
        use crate::spec::{CaptureMode, CapturedBytes};
        use std::sync::mpsc;

        let supervised = shell("exit 0", Duration::from_secs(30));
        let pid = supervised.pid();
        let raw = Pid::from_raw(i32::try_from(pid).unwrap_or(i32::MAX));

        // A reader that will not finish until this test releases it, so
        // `settle` is still holding the group's identifier — and would still
        // address it if the grace it is watching ran out — for as long as
        // this test needs to look.
        let (release, held) = mpsc::channel::<()>();
        let reading = std::thread::spawn(move || -> io::Result<StreamCapture> {
            let _ = held.recv();
            Ok(StreamCapture::observed(
                CaptureMode::Discard,
                CapturedBytes::Resident(Vec::new()),
                Vec::new(),
                0,
                0,
                true,
                false,
            ))
        });
        let reader = Reader {
            stream: StreamName::Stdout,
            reading,
        };
        let mut drain = StreamDrain::new(
            Vec::new(),
            vec![reader],
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );

        let waiting = std::thread::spawn(move || supervised.wait_draining(Some(&mut drain)));

        // Poll — without reaping — whether the kernel still holds this child
        // as a zombie this test can address. `WNOWAIT` is what keeps the
        // probe itself from stealing the state it is trying to observe.
        // Seeing the exit and then losing the process entirely, before this
        // test released the reader, is the reap this fix has to prevent: it
        // would mean `wait_draining` collected the child — and freed its
        // process identifier for reuse — while `settle` still had a group to
        // address through it.
        //
        // Every iteration folds its observation into the two flags below
        // rather than branching on it, so the probing loop's own body is
        // exercised in full whichever way the race comes out — the property
        // under test lives in what the flags end up holding, not in which
        // lines a run happened to reach.
        let flags = WaitPidFlag::WEXITED | WaitPidFlag::WNOWAIT | WaitPidFlag::WNOHANG;
        let mut saw_it_exited = false;
        let mut still_owned_by_this_child = true;
        let probing_until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < probing_until {
            let probe = waitid(Id::Pid(raw), flags);
            saw_it_exited |= matches!(probe, Ok(WaitStatus::Exited(..)));
            still_owned_by_this_child &= !(saw_it_exited && probe.is_err());
            std::thread::sleep(Duration::from_millis(1));
        }

        // Let the reader finish so `wait_draining` can return and this test
        // can join it, whichever way the race above came out.
        drop(release);
        let outcome = waiting.join().unwrap().unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Exited {
                code: 0,
                captured: String::new()
            }
        );
        assert!(
            saw_it_exited,
            "the probe never observed the child exit; this test did not exercise the race it means to witness"
        );
        assert!(
            still_owned_by_this_child,
            "the child was reaped while its reader thread — and settle — still held its identifier"
        );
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
            .wait_draining(None)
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
            .wait_draining(None)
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
            .wait_draining(None)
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
            .wait_draining(None)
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

        let outcome = shell(&script, Duration::from_millis(300))
            .wait_draining(None)
            .unwrap();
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
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 3,
                captured: String::new()
            }
        );
    }

    /// A reader that panicked is a thread that ended, which is all the join
    /// waits for. What the caller wants back is an engine-side fault it can
    /// report, not a second panic thrown from the wait.
    #[test]
    fn a_reader_that_panicked_is_reported_rather_than_repanicked() {
        let panicked = std::thread::spawn(|| -> io::Result<StreamCapture> {
            panic!("a reader came apart");
        })
        .join();
        let reported = joined(panicked).expect_err("a panicking reader observed nothing");
        assert!(reported.to_string().contains("reader thread panicked"));

        let ordinary = std::thread::spawn(|| -> io::Result<StreamCapture> {
            Err(io::Error::other("the engine could not keep it"))
        })
        .join();
        assert!(
            joined(ordinary)
                .expect_err("its own refusal survives")
                .to_string()
                .contains("could not keep it"),
            "a reader's own answer is passed through rather than replaced"
        );
    }
}
