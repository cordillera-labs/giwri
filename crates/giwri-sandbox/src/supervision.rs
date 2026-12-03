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
use giwri_grammar::StreamName;
use giwri_threshold::process::{
    GroupLeader, ProcessGroup, start_leading_group, start_payload_leading_group,
};
use nix::fcntl::{FcntlArg, OFlag, fcntl};
use std::io::{self, Read as _, Write as _};
use std::process::{ChildStdin, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use std::os::unix::process::ExitStatusExt as _;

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

/// A running child, the process group it leads, and the ceiling it runs under.
///
/// The child is held as a [`GroupLeader`] rather than as a bare handle, so the
/// group this module signals can only be named while the child is still
/// uncollected. That was previously an ordering this file kept in prose.
#[derive(Debug)]
pub(crate) struct Supervised {
    payload: GroupLeader,
    limit: Duration,
    stopping: Option<Stopping>,
}

/// How a stop reaches the payload of one supervised child.
#[derive(Debug)]
pub(crate) enum StopDelivery {
    /// A v7 control frame on the helper's retained standard input. The
    /// helper terminates its namespace, waits out the grace and kills it.
    Frame(ChildStdin),
    /// `SIGTERM` to the child's own process group, for a payload supervised
    /// directly.
    Signal,
}

impl StopDelivery {
    /// A frame delivery over `pipe`, made nonblocking so a stop can never
    /// wedge the wait loop that delivers it.
    pub(crate) fn frame(pipe: ChildStdin) -> io::Result<Self> {
        fcntl(&pipe, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).map_err(io::Error::from)?;
        Ok(Self::Frame(pipe))
    }
}

/// A stop request one wait loop answers: delivered once, then forced once
/// the grace has run out.
#[derive(Debug)]
struct Stopping {
    request: crate::StopRequest,
    delivery: StopDelivery,
    grace: Duration,
    delivered: bool,
    forced_at: Option<Instant>,
}

impl Stopping {
    /// Acts on the request, if it has been made, from inside the one loop
    /// that also observes the child's end, so delivery and observation are
    /// serialized. A frame that cannot be written yet is retried on the next
    /// pass; one the helper can no longer read changes nothing, because the
    /// forced kill below still lands.
    fn advance(&mut self, group: &ProcessGroup<'_>) {
        if !self.request.is_requested() {
            return;
        }
        if !self.delivered {
            self.delivered = match &mut self.delivery {
                StopDelivery::Frame(pipe) => !matches!(
                    pipe.write(crate::encode_control_frame(crate::HelperControl::Stop).as_bytes()),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock
                ),
                StopDelivery::Signal => {
                    group.terminate();
                    true
                }
            };
            if self.delivered {
                self.forced_at = Some(Instant::now() + self.grace);
            }
        }
        if self
            .forced_at
            .is_some_and(|forced| Instant::now() >= forced)
        {
            group.end();
            self.forced_at = None;
        }
    }
}

impl Supervised {
    /// Starts `command` as the leader of its own process group, bounded by
    /// `limit`.
    ///
    /// The caller configures the child's streams. Any stream it piped is
    /// drained after the child ends rather than while it runs, so the caller
    /// must only pipe something bounded — the helper's single report line is,
    /// and a payload's own output never travels this way.
    ///
    /// This is the start for an unsandboxed *payload*, whose argument vector
    /// and environment are authored, so it starts through
    /// [`start_payload_leading_group`]: a `/proc/self` name a Waking wrote
    /// means the payload's own process, which is what its author meant. The
    /// helper, whose request is composed by the engine, is started through
    /// [`Self::start_telling`] or [`Self::start_controlled`], which refuse one.
    pub(crate) fn start(command: Command, limit: Duration) -> io::Result<Self> {
        Ok(Self {
            payload: start_payload_leading_group(command)?,
            limit,
            stopping: None,
        })
    }

    /// Starts the engine-composed helper `command` as the leader of its own
    /// process group, bounded by `limit`, first writing `input` to its standard
    /// input and closing it. Unlike [`Self::start`], an argument or environment
    /// value beneath `/proc/self` is refused before anything is started.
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
        command: Command,
        limit: Duration,
        input: &str,
    ) -> io::Result<Self> {
        // A group of its own, so the timeout kill can address the payload's
        // descendants without ever being able to address the engine's. Asked
        // for at the start rather than arranged afterwards, which is the only
        // placement with no window in which the child is running and not yet
        // where it belongs.
        let payload = start_leading_group(command)?;
        // Constructed before the request is written rather than after, so the
        // transmission can reach the same process-group kill the wait does.
        let mut supervised = Self {
            payload,
            limit,
            stopping: None,
        };
        // Taken rather than borrowed, so the descriptor is dropped — and the
        // helper's read reaches end of file — the moment it is written.
        let mut pipe = supervised
            .payload
            .take_stdin()
            .ok_or_else(|| io::Error::other("the child was given no standard input to read"))?;
        supervised.tell(&mut pipe, input.as_bytes())
    }

    /// Starts `command`, sends a bounded initial request, and returns its still
    /// open standard-input handle for a later control frame.
    ///
    /// The initial request uses the same deadline and process-group cleanup as
    /// [`Self::start_telling`]. After this method returns, writes through the
    /// returned handle are blocking; the caller is responsible for bounding
    /// them and for ordering any stop-send decision against observed child
    /// completion. Dropping the handle closes standard input and delivers EOF.
    /// This additive entry point does not alter the existing v6 launch path.
    pub(crate) fn start_controlled(
        command: Command,
        limit: Duration,
        initial_request: &[u8],
    ) -> io::Result<(Self, ChildStdin)> {
        let payload = start_leading_group(command)?;
        let mut supervised = Self {
            payload,
            limit,
            stopping: None,
        };
        let mut pipe = supervised
            .payload
            .take_stdin()
            .ok_or_else(|| io::Error::other("the child was given no standard input to read"))?;
        let original_flags =
            OFlag::from_bits_truncate(fcntl(&pipe, FcntlArg::F_GETFL).map_err(io::Error::from)?);
        supervised = supervised.tell(&mut pipe, initial_request)?;
        // `tell` makes the descriptor nonblocking so the initial transmission
        // cannot outlive the launch ceiling. Restore ordinary blocking writes
        // for the opt-in transport handle returned to the caller.
        fcntl(&pipe, FcntlArg::F_SETFL(original_flags)).map_err(io::Error::from)?;
        Ok((supervised, pipe))
    }

    /// Writes `input` to `pipe` under the child's own ceiling.
    ///
    /// The descriptor is made non-blocking so no single write can outlast the
    /// deadline, and the wait between attempts is the same poll this module
    /// waits on a child with. Reaching the ceiling ends the process group and
    /// reaps the direct child through the one kill idiom
    /// [`Self::wait_draining`] uses, so a helper that never read its request
    /// leaves nothing behind.
    ///
    /// Taken and handed back rather than borrowed, because the ceiling's path
    /// out of here collects the payload — and collecting it consumes the leader
    /// this is holding, so there is no `&mut self` for which both paths are
    /// expressible.
    fn tell(self, pipe: &mut std::process::ChildStdin, input: &[u8]) -> io::Result<Self> {
        fcntl(&*pipe, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).map_err(io::Error::from)?;
        let deadline = Instant::now() + self.limit;
        let mut written = 0;
        while written < input.len() {
            if Instant::now() >= deadline {
                self.payload.group().end();
                self.payload.reap()?;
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
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(self),
                settled => written += settled?,
            }
        }
        Ok(self)
    }

    /// The same child, answering `request` through `delivery` and forcing
    /// the end `grace` after delivery.
    ///
    /// A frame pipe is made nonblocking, so a helper that has stopped reading
    /// can never hold the wait loop: the frame is shorter than `PIPE_BUF`, so
    /// each write is all of it or nothing.
    pub(crate) fn stoppable(
        mut self,
        request: crate::StopRequest,
        delivery: StopDelivery,
        grace: Duration,
    ) -> Self {
        self.stopping = Some(Stopping {
            request,
            delivery,
            grace,
            delivered: false,
            forced_at: None,
        });
        self
    }

    /// The child's process identifier, which is also its process group.
    pub(crate) fn pid(&self) -> u32 {
        self.payload.pid()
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
            if let Some(stopping) = self.stopping.as_mut() {
                stopping.advance(&self.payload.group());
            }
            if self.payload.has_ended() {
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
                    drain.settle(&self.payload.group());
                }
                // The stream is taken before the collection, because the
                // collection consumes the child that holds it. Nothing is read
                // yet: the read is below, in the same place it always was.
                let stream = self.payload.take_stdout();
                let status = self.payload.reap()?;
                let captured = drained(stream)?;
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
                self.payload.group().end();
                let stream = self.payload.take_stdout();
                // The direct child is reaped so it cannot be left a zombie; the
                // rest of the group is already unreachable from here.
                self.payload.reap()?;
                if let Some(drain) = drain.as_deref_mut() {
                    drain.release();
                    drain.give_up.store(true, Ordering::SeqCst);
                }
                let captured = drained(stream)?;
                return Ok(RunOutcome::TimedOut { captured });
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

/// Reads a captured stream to its end, or answers with nothing when the caller
/// piped none.
///
/// A free function rather than a method, because by the time it runs the child
/// it came from has been collected and there is no `Supervised` left to call it
/// on. That ordering is the point: the stream is taken while the payload is
/// still a payload, and read once it is not.
fn drained(stream: Option<std::process::ChildStdout>) -> io::Result<String> {
    let Some(mut stream) = stream else {
        return Ok(String::new());
    };
    let mut captured = String::new();
    stream.read_to_string(&mut captured)?;
    Ok(captured)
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
    ///
    /// The group arrives as a [`ProcessGroup`] rather than as a child handle
    /// this would derive one from. That is the point of the type: the group
    /// borrows the child that leads it, so a caller cannot have collected that
    /// child — and freed its identifier for the kernel to hand to somebody
    /// else — before the grace below runs out and the kill lands.
    fn settle(&self, group: &ProcessGroup<'_>) {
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
        group.end();
        self.give_up.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The regression witness below probes the kernel's own view of the child
    // directly, precisely so that it is not asking the same code it is
    // checking. It therefore keeps its own handle on the wait primitives that
    // the module under test no longer imports.
    use nix::sys::wait::{Id, WaitPidFlag, WaitStatus, waitid};
    use nix::unistd::Pid;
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
        Supervised::start(command, limit).unwrap()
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
        let outcome = Supervised::start(command, Duration::from_secs(30))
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
        Supervised::start(command, Duration::from_secs(30))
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
        let command = Command::new("/nonexistent/giwri-sandbox-helper");
        let error = Supervised::start(command, Duration::from_secs(1))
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
        let error = Supervised::start_telling(command, Duration::from_millis(200), "x")
            .expect_err("there is nothing to write to");
        assert!(error.to_string().contains("no standard input"));
    }

    /// The controlled launch refuses the same way: a stop frame could never
    /// reach a helper whose standard input was not piped.
    #[test]
    fn a_controlled_launch_of_a_child_with_no_piped_input_is_reported() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("exit 0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        assert!(matches!(
            Supervised::start_controlled(command, Duration::from_millis(200), b"x"),
            Err(error) if error.to_string().contains("no standard input")
        ));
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
        let error = Supervised::start_telling(command, Duration::from_millis(300), &request)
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
        let supervised = Supervised::start_telling(command, Duration::from_secs(5), &request)
            .expect("the child started");
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 3,
                captured: String::new()
            }
        );
    }

    #[test]
    fn controlled_launch_delivers_later_frame_and_closes_cleanly() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("IFS= read -r request; IFS= read -r control; printf '%s|%s\\n' \"$request\" \"$control\"")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let (supervised, mut control) =
            Supervised::start_controlled(command, Duration::from_secs(2), b"request frame\n")
                .expect("controlled child starts after consuming its request");
        control.write_all(b"stop\n").unwrap();
        drop(control);

        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 0,
                captured: "request frame|stop\n".to_owned(),
            }
        );
    }

    #[test]
    fn dropping_control_handle_delivers_eof_to_child() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("IFS= read -r request; if IFS= read -r control; then exit 9; else printf eof; fi")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let (supervised, control) =
            Supervised::start_controlled(command, Duration::from_secs(2), b"request\n")
                .expect("controlled child starts");
        drop(control);

        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 0,
                captured: "eof".to_owned(),
            }
        );
    }

    #[test]
    fn legacy_start_telling_still_closes_stdin_after_request() {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg("IFS= read -r request; if IFS= read -r extra; then exit 9; else printf '%s' \"$request\"; fi")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let supervised =
            Supervised::start_telling(command, Duration::from_secs(2), "legacy request")
                .expect("legacy helper launch remains supported");
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 0,
                captured: "legacy request".to_owned(),
            }
        );
    }

    #[test]
    fn controlled_initial_write_timeout_cleans_up_and_hides_request() {
        let mut command = Command::new("/bin/sleep");
        command
            .arg("30")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let secret = "control-test-secret";
        let mut request = vec![b'x'; 1 << 20];
        request.extend_from_slice(secret.as_bytes());
        let request = String::from_utf8(request).unwrap();

        let started = Instant::now();
        let error =
            Supervised::start_controlled(command, Duration::from_millis(100), request.as_bytes())
                .expect_err("a child that never reads has a bounded initial write");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(!error.to_string().contains(secret));
        assert!(started.elapsed() < Duration::from_secs(5));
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

    fn piped(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        command
    }

    fn stop_after(request: &crate::StopRequest, delay: Duration) {
        let request = request.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            request.request();
        });
    }

    /// A payload that honours `SIGTERM` ends with it, well before the grace.
    #[test]
    fn a_stop_terminates_the_group_and_the_payload_answers_it() {
        let request = crate::StopRequest::new();
        let supervised = Supervised::start(piped("exec sleep 30"), Duration::from_secs(60))
            .unwrap()
            .stoppable(
                request.clone(),
                StopDelivery::Signal,
                Duration::from_secs(30),
            );
        stop_after(&request, Duration::from_millis(100));
        let started = Instant::now();
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Signalled {
                signal: 15,
                captured: String::new()
            }
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// One that ignores it is killed when the grace runs out, and so is
    /// everything it forked away: the heartbeat stops for good.
    #[test]
    fn a_stop_the_payload_ignores_is_forced_once_the_grace_runs_out() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        let script = format!(
            "trap '' TERM; ( trap '' TERM; while : ; do printf x >> '{}' ; sleep 0.02 ; done ) & while : ; do sleep 0.05 ; done",
            beats.display()
        );
        let request = crate::StopRequest::new();
        let supervised = Supervised::start(piped(&script), Duration::from_secs(60))
            .unwrap()
            .stoppable(
                request.clone(),
                StopDelivery::Signal,
                Duration::from_millis(300),
            );
        stop_after(&request, Duration::from_millis(200));
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Signalled {
                signal: 9,
                captured: String::new()
            }
        );
        let at_kill = std::fs::read(&beats).unwrap().len();
        assert!(at_kill > 0, "the descendant was running");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::read(&beats).unwrap().len(), at_kill);
    }

    /// A helper is told through its control stream, and what it then does is
    /// its own report.
    #[test]
    fn a_stop_reaches_a_controlled_child_as_one_frame() {
        let request = crate::StopRequest::new();
        let (supervised, control) = Supervised::start_controlled(
            piped("IFS= read -r request; IFS= read -r control; printf '%s' \"$control\""),
            Duration::from_secs(30),
            b"request\n",
        )
        .unwrap();
        let supervised = supervised.stoppable(
            request.clone(),
            StopDelivery::frame(control).unwrap(),
            Duration::from_secs(30),
        );
        request.request();
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 0,
                captured: "control stop".to_owned()
            }
        );
    }

    /// A frame the pipe cannot take yet is not delivered, so nothing is
    /// forced on its account; the child ends on its own.
    #[test]
    fn a_frame_a_full_pipe_cannot_take_is_retried_rather_than_forced() {
        let request = crate::StopRequest::new();
        let (supervised, mut control) =
            Supervised::start_controlled(piped("sleep 0.3"), Duration::from_secs(30), b"request\n")
                .unwrap();
        fcntl(&control, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).unwrap();
        let filler = [b'x'; 4096];
        while control.write(&filler).is_ok() {}
        while control.write(b"x").is_ok() {}
        let supervised = supervised.stoppable(
            request.clone(),
            StopDelivery::frame(control).unwrap(),
            Duration::ZERO,
        );
        request.request();
        assert_eq!(
            supervised.wait_draining(None).unwrap(),
            RunOutcome::Exited {
                code: 0,
                captured: String::new()
            }
        );
    }
}
