//! Reading what a payload says, under a ceiling this side enforces.
//!
//! # Why the engine owns the endpoint
//!
//! A pipe's read end has no deadline of its own. The write end belongs to
//! everything the payload started, so a read ends when the last of them lets
//! go — which an arbitrary command's descendant is free never to do. A reader
//! blocked in that read cannot be told anything, and a thread nobody can tell
//! anything to is a thread the engine keeps for as long as somebody else's
//! process chooses to live.
//!
//! So the descriptor is made non-blocking and the wait is `poll(2)`
//! with a timeout, which turns "wait for bytes" into "wait for bytes, for
//! [`POLL_INTERVAL`]". Between two of those the reader is asked whether this
//! side still wants the answer.
//!
//! # One reader, two callers
//!
//! This module holds the whole of GIWRI's bounded stream reading, and both of
//! its callers use it rather than either writing a second one. The Nix provider
//! transport reads a tool's statement through it; the Waking boundary reads a
//! payload's own streams through it. The two want the same three properties —
//! a bound the reader stops at, a give-up flag it answers within a poll, and a
//! partial answer that is still whatever arrived — and two hand-written poll
//! loops would drift on all three. That is the same one-canonical-implementation
//! rule GIWRI applies to storage verification, applied to the one place a
//! descriptor is read without a deadline.

use crate::spec::{
    CAPTURE_BUDGET_BYTES, CaptureMode, CapturedBytes, DIAGNOSTIC_HEAD_BYTES, DIAGNOSTIC_TAIL_BYTES,
    StreamCapture,
};
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write as _};
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// How often anything in this crate asks whether the thing it is waiting on
/// has happened.
///
/// One constant rather than two. The supervisor and the stream readers used to
/// carry their own — 2 ms and 20 ms — and the difference was never a decision
/// about either: the supervisor's bounds a Waking's ceiling overshoot, and 2 ms
/// is a rounding error against the roughly 10 ms a sandboxed launch costs,
/// while the reader's 20 ms was chosen for a provider invocation measured in
/// seconds, where 18 ms more is immaterial. The tighter value satisfies both,
/// and a constant that is occasionally tighter than one caller needs is a
/// better trade than two that can drift apart while both are described as "how
/// often this asks".
pub const POLL_INTERVAL: Duration = Duration::from_millis(2);

/// How long anything the payload started may keep a stream open after the
/// payload itself has ended.
///
/// A process's exit is not its stream's end. Everything it forked inherited
/// the write end, and a descendant still holding it keeps the read unfinished
/// after the child is reaped — with neither ceiling watching, since the
/// wall-clock one stops at the exit and the byte one only fires on a stream
/// that keeps arriving. A descendant part-way through flushing what it has to
/// say is ordinary and deserves to be waited for; one that will hold the
/// stream for as long as it lives is indistinguishable from it after a moment,
/// and this is that moment. Seconds rather than milliseconds because a flush
/// is scheduling, not work, and far short of any ceiling because waiting
/// longer would be waiting on a process that has already finished speaking.
pub const COMPLETION_GRACE: Duration = Duration::from_secs(5);

/// How much of a stream a reader takes in one read.
///
/// The reader appends to a shared buffer as it goes rather than answering once
/// at the end, so the size is the granularity at which a waiter can see what
/// has arrived — and the interval over which the lock is held. A pipe's own
/// buffer is 64 KiB on Linux, so this is a bound on the lock hold rather than
/// a bound on throughput.
const READ_CHUNK: usize = 8_192;

/// How many more turns a reader takes after the give-up before it stops.
///
/// The drain is what the payload had ALREADY said, not a pursuit of one that is
/// still talking — and two of the three sinks never fill, so the sink's own
/// ceiling cannot be what ends it. A pipe holds at most its own buffer, 64 KiB
/// on Linux, so eight turns of [`READ_CHUNK`] empty what was waiting without
/// following a writer that has not stopped. Turns rather than bytes because a
/// turn that takes nothing must still bring the end nearer.
const DRAIN_TURNS: usize = 64 * 1_024 / READ_CHUNK;

/// Reads what a process says, until it stops saying it or this side stops
/// waiting for it.
///
/// What is read is appended to `collected` as it arrives rather than returned
/// at the end, so what was said up to any moment is already there for a caller
/// that stops waiting. `bound` is one byte past what the caller accepts:
/// reaching it raises `breached` and ends the read, which is the observation
/// that a statement had more to it rather than an inference from a length.
/// `give_up` is raised by whichever waiting path ended the invocation, and
/// raising it ends this within one [`POLL_INTERVAL`] — the descriptor is
/// dropped with `stream`, and the write end is left to whoever is holding it.
///
/// A stream this call does not finish reading leaves what it read. Nothing
/// downstream trusts a partial statement: the provider transport accepts an
/// answer only in an exact shape, and a Waking's semantic capture is exact or
/// failed.
pub fn drain<S: Read + AsFd>(
    stream: S,
    bound: usize,
    collected: &Mutex<Vec<u8>>,
    breached: &AtomicBool,
    give_up: &AtomicBool,
) {
    let mut sink = SharedSink { collected, bound };
    if read_through(stream, &mut sink, give_up) == ReadOutcome::Breached {
        breached.store(true, Ordering::SeqCst);
    }
}

/// The provider transport's sink: everything into one shared buffer, bounded.
struct SharedSink<'a> {
    collected: &'a Mutex<Vec<u8>>,
    bound: usize,
}

impl Sink for SharedSink<'_> {
    fn wants(&self) -> usize {
        self.bound.saturating_sub(
            self.collected
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
        )
    }

    fn take(&mut self, bytes: &[u8]) {
        self.collected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
    }
}

/// What a reader does with the bytes it takes, and how many more it will take.
///
/// The poll loop is one implementation and the *policy* is this trait, because
/// the four policies GIWRI has differ in nothing else: a provider statement, a
/// semantic capture, a bounded diagnostic fragment, and a stream read only so
/// that it can be dropped all want the same descriptor discipline and differ
/// only in what they keep.
trait Sink {
    /// How many more bytes this sink will accept. Reaching zero ends the read
    /// as a breach, which is the observation that a stream had more to it
    /// rather than an inference from a length. A sink that never fills answers
    /// [`usize::MAX`] and is ended only by the stream or by the give-up flag.
    fn wants(&self) -> usize;

    /// Takes what was read. Called only with a non-empty slice no longer than
    /// the last [`Sink::wants`].
    fn take(&mut self, bytes: &[u8]);
}

/// How one bounded read ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadOutcome {
    /// Every write end closed, so the stream reached its own end.
    Ended,
    /// The sink filled: there was more, and this side stopped taking it.
    Breached,
    /// The caller stopped waiting.
    GaveUp,
}

fn read_through<S: Read + AsFd>(
    mut stream: S,
    sink: &mut impl Sink,
    give_up: &AtomicBool,
) -> ReadOutcome {
    // A descriptor this call owns for as long as it reads through it, so the
    // mode is nobody else's business. A refusal here is not a reason to stop
    // reading: `poll` still says when there is something to read, and a read
    // taken only after `poll` said so returns what is there rather than
    // blocking — so the give-up flag is still consulted between reads. What a
    // blocking descriptor loses is only the guarantee against a read that
    // returns less than was promised, which the loop tolerates by asking again.
    let _ = nix::fcntl::fcntl(
        stream.as_fd(),
        nix::fcntl::FcntlArg::F_SETFL(nix::fcntl::OFlag::O_NONBLOCK),
    );
    // `poll` takes whole milliseconds, and the interval is stated in them. A
    // value it could not take would only make this ask more often than it
    // needs to, never wait longer than it says.
    let interval =
        nix::poll::PollTimeout::try_from(POLL_INTERVAL).unwrap_or(nix::poll::PollTimeout::ZERO);
    let mut chunk = [0_u8; READ_CHUNK];
    let mut turns_left = DRAIN_TURNS;
    loop {
        // A give-up ends the WAITING, not the reading. Whatever the payload
        // already said is sitting readable in the pipe, and it is the evidence
        // a failed Waking is diagnosed from — so once the flag is up this asks
        // with no timeout and takes what is there, rather than testing the flag
        // and walking away from bytes it could see. Reading the flag once per
        // turn also keeps the two states one loop: a reader that drained in a
        // second loop of its own would say all of this twice.
        let giving_up = give_up.load(Ordering::SeqCst);
        if giving_up {
            // Bounded in turns rather than bytes, so that a turn which takes
            // nothing still spends one. A read that answers nothing after a
            // poll said otherwise — a signal took it, or the race went the
            // other way — would otherwise leave the end no nearer, and a
            // descriptor that stayed readable and unreadable would spin here
            // forever. Counting turns makes every path through the loop
            // advance the same bound, so the drain needs no second way out.
            if turns_left == 0 {
                return ReadOutcome::GaveUp;
            }
            turns_left -= 1;
        }
        let asking = if giving_up {
            nix::poll::PollTimeout::ZERO
        } else {
            interval
        };
        let mut watched = [nix::poll::PollFd::new(
            stream.as_fd(),
            nix::poll::PollFlags::POLLIN,
        )];
        // Nothing yet, or an ask the kernel would not answer, which is read as
        // "nothing yet". Before the give-up that means asking again; after it,
        // nothing readable is the drain's own end — what was already said has
        // all been taken.
        if !matches!(nix::poll::poll(&mut watched, asking), Ok(1..)) {
            if giving_up {
                return ReadOutcome::GaveUp;
            }
            continue;
        }
        // Never past what the sink will take, so the length held is the
        // observation itself rather than however much a last read happened to
        // bring.
        let want = READ_CHUNK.min(sink.wants());
        // A readable descriptor that then has nothing to give is a race this
        // side lost, and a read a signal interrupted said nothing either. Both
        // are "nothing yet" rather than an end: an end is a read of zero, and
        // only the write ends closing produces one.
        let Ok(read) = stream.read(&mut chunk[..want]) else {
            continue;
        };
        if read == 0 {
            // An end reached while giving up is still a give-up. The drain
            // rescues what was said; it does not license a claim this side did
            // not establish by waiting — and "complete" is what a semantic
            // capture is judged exact by. A launch that never happened leaves a
            // stream already at its end, and calling that complete would say a
            // payload finished speaking when none ever started.
            return if giving_up {
                ReadOutcome::GaveUp
            } else {
                ReadOutcome::Ended
            };
        }
        sink.take(&chunk[..read]);
        if sink.wants() == 0 {
            return ReadOutcome::Breached;
        }
    }
}

/// The mode a spill is created with: owner read/write only, matching the
/// FIFO the same capture arrives through.
const SPILL_MODE: u32 = 0o600;

/// A semantic capture: everything, up to one byte past the ceiling, spilling
/// to a file once the resident budget is gone.
struct SemanticSink {
    bound: usize,
    taken: u64,
    resident: Vec<u8>,
    spill: Option<(PathBuf, File)>,
    spill_at: PathBuf,
    refused: Option<io::Error>,
}

impl SemanticSink {
    fn new(limit: u64, spill_at: PathBuf) -> Self {
        Self {
            // One byte past the ceiling, so reaching the bound *is* the
            // observation that the stream had more than the contract admits.
            bound: usize::try_from(limit.saturating_add(1)).unwrap_or(usize::MAX),
            taken: 0,
            resident: Vec::new(),
            spill: None,
            spill_at,
            refused: None,
        }
    }
}

impl Sink for SemanticSink {
    fn wants(&self) -> usize {
        self.bound
            .saturating_sub(usize::try_from(self.taken).unwrap_or(usize::MAX))
    }

    fn take(&mut self, bytes: &[u8]) {
        self.taken += bytes.len() as u64;
        if self.spill.is_none() && self.resident.len() + bytes.len() <= CAPTURE_BUDGET_BYTES {
            self.resident.extend_from_slice(bytes);
            return;
        }
        // The first byte past the budget moves the whole capture to a file:
        // what is already resident goes with it, so the file is the capture
        // rather than its remainder and nothing has to be joined back together
        // at the terminal boundary. The already-resident bytes go through the
        // same write as everything after them, so there is one place a refused
        // spill is recorded rather than two that could disagree.
        if self.spill.is_none() && !self.opened() {
            return;
        }
        self.spilling(bytes);
    }
}

impl SemanticSink {
    /// Opens the spill and moves what is already resident into it, answering
    /// whether there is now somewhere to write.
    ///
    /// A spill this side cannot open is recorded and the read continues:
    /// stopping would turn an engine-side storage fault into a payload's
    /// truncated statement, and the caller refuses the capture on the recorded
    /// error instead.
    ///
    /// Minted owner-only, as the FIFO beside it is: the spill holds whatever
    /// the payload wrote, and its mode is stated here rather than left to the
    /// process umask. And minted new: a node already at the path is somebody
    /// else's, and is refused rather than truncated into.
    fn opened(&mut self) -> bool {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(SPILL_MODE)
            .open(&self.spill_at)
        {
            Ok(file) => {
                self.spill = Some((self.spill_at.clone(), file));
                let flushed = std::mem::take(&mut self.resident);
                self.spilling(&flushed);
                true
            }
            Err(error) => {
                self.refused = Some(error);
                false
            }
        }
    }

    /// Writes into the spill, recording a refusal rather than raising one.
    fn spilling(&mut self, bytes: &[u8]) {
        if let Some((_, file)) = self.spill.as_mut()
            && let Err(error) = file.write_all(bytes)
        {
            self.refused = Some(error);
        }
    }
}

/// A diagnostic capture: a bounded head, then a rolling tail, and never a
/// breach.
struct DiagnosticSink {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    written: u64,
}

impl DiagnosticSink {
    const fn new() -> Self {
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            written: 0,
        }
    }
}

impl Sink for DiagnosticSink {
    fn wants(&self) -> usize {
        // Never fills. A diagnostic stream is read to its own end whatever its
        // length, because the point of the tail is that the end is where a
        // failure explains itself, and a reader that stopped early would keep
        // the middle of a long stream and call it the end.
        usize::MAX
    }

    fn take(&mut self, bytes: &[u8]) {
        self.written += bytes.len() as u64;
        let mut bytes = bytes;
        if self.head.len() < DIAGNOSTIC_HEAD_BYTES {
            let room = DIAGNOSTIC_HEAD_BYTES - self.head.len();
            let (into_head, rest) = bytes.split_at(room.min(bytes.len()));
            self.head.extend_from_slice(into_head);
            bytes = rest;
        }
        self.tail.extend(bytes.iter().copied());
        while self.tail.len() > DIAGNOSTIC_TAIL_BYTES {
            self.tail.pop_front();
        }
    }
}

/// A stream read only so that it can be dropped.
struct DiscardSink;

impl Sink for DiscardSink {
    fn wants(&self) -> usize {
        usize::MAX
    }

    fn take(&mut self, _bytes: &[u8]) {}
}

/// Reads one of a payload's streams under `mode`, spilling a large semantic
/// capture to `spill_at`.
///
/// # Errors
///
/// Returns the filesystem error a spill was refused with. The stream is still
/// read to its end first, because stopping would turn an engine-side storage
/// fault into a payload's truncated statement.
pub fn capture<S: Read + AsFd>(
    mut stream: S,
    mode: CaptureMode,
    spill_at: PathBuf,
    breached: &AtomicBool,
    give_up: &AtomicBool,
) -> io::Result<StreamCapture> {
    match mode {
        CaptureMode::Semantic { limit } => {
            let mut sink = SemanticSink::new(limit, spill_at);
            let mut outcome = read_through(&mut stream, &mut sink, give_up);
            // This stream's own fact, decided by this stream's own read. The
            // flag is shared by every reader of one attempt, because the
            // group is ended for whichever of them breached — but a neighbour
            // ended by that is incomplete, not overlong, and reading the
            // shared flag back here would record one stream's excess against
            // another.
            let breached_here = outcome == ReadOutcome::Breached;
            if breached_here {
                // Raised at once, because ending the process group is the
                // supervisor's job and a payload this side has stopped keeping
                // would otherwise block on a full pipe until the wall-clock
                // ceiling.
                breached.store(true, Ordering::SeqCst);
                // And then the reading continues, into nothing. Closing the
                // read end here would leave the payload writing to a pipe with
                // no reader, and the `SIGPIPE` that follows would be recorded
                // as `Signalled(13)` — GIWRI's own decision, attributed to the
                // command. The descriptor is held until the group has ended,
                // which is what raising the flag above brings about.
                outcome = read_through(&mut stream, &mut DiscardSink, give_up);
            }
            if let Some(error) = sink.refused {
                return Err(error);
            }
            let head = match sink.spill {
                Some((path, _)) => CapturedBytes::Spilled(path),
                None => CapturedBytes::Resident(sink.resident),
            };
            Ok(StreamCapture::observed(
                mode,
                head,
                Vec::new(),
                sink.taken,
                // A breach is the observation that there was more, so what was
                // written is stated as more than what is held whatever the
                // discarded remainder came to.
                if breached_here {
                    sink.taken.saturating_add(1)
                } else {
                    sink.taken
                },
                outcome == ReadOutcome::Ended && !breached_here,
                breached_here,
            ))
        }
        CaptureMode::Diagnostic => {
            let mut sink = DiagnosticSink::new();
            let outcome = read_through(stream, &mut sink, give_up);
            let tail: Vec<u8> = sink.tail.into();
            let retained = (sink.head.len() + tail.len()) as u64;
            Ok(StreamCapture::observed(
                mode,
                CapturedBytes::Resident(sink.head),
                tail,
                retained,
                sink.written,
                outcome == ReadOutcome::Ended,
                false,
            ))
        }
        CaptureMode::Discard => {
            let outcome = read_through(stream, &mut DiscardSink, give_up);
            Ok(StreamCapture::observed(
                mode,
                CapturedBytes::Resident(Vec::new()),
                Vec::new(),
                0,
                0,
                outcome == ReadOutcome::Ended,
                false,
            ))
        }
    }
}

/// One stream's engine-side endpoint: the named pipe, the read end this side
/// drains, and the write end this side holds until the payload has one.
///
/// # Why a FIFO the engine creates
///
/// A file would be written and then read, which measures a ceiling after the
/// payload has already exceeded it. A FIFO the engine holds the read end of is
/// *enforcement*: when this side stops reading, the payload's writes block, and
/// when this side ends the group they stop altogether. That is what makes
/// "semantic capture is exact or failed" a property of the mechanism rather
/// than a promise about it.
///
/// # Why the engine holds a write end of its own
///
/// A FIFO with zero writers reports end of stream, and the reader treats end of
/// stream as the payload having finished speaking. Between the engine opening
/// the read end and the helper opening the write end there are no writers at
/// all, so a reader started in that window would immediately conclude that a
/// payload which had not yet been launched had said everything it was going to.
/// The engine therefore opens a write end of its own before the launch and
/// closes it once the payload exists ([`Self::release`]), after which an end of
/// stream means what it says.
#[derive(Debug)]
pub struct CaptureEndpoint {
    path: PathBuf,
    read: File,
    write: Option<File>,
}

impl CaptureEndpoint {
    /// Creates the FIFO at `path` and opens both of the engine's ends.
    ///
    /// The read end is non-blocking so that opening it does not wait for a
    /// writer, and the write end is opened second for the same reason in
    /// reverse: a blocking `O_WRONLY` open of a FIFO waits for a reader, and
    /// this side is the reader. Both ends are close-on-exec: the helper is
    /// launched while the engine holds them, and a payload that inherited the
    /// read end could read its own stream out from under the bounded reader.
    /// The write end gets that from [`OpenOptions`], which opens every file
    /// close-on-exec; the read end is opened raw for its `O_NONBLOCK` and so
    /// asks for it by name.
    ///
    /// # Errors
    ///
    /// Returns the filesystem error the FIFO could not be created or opened
    /// with. Every caller refuses the Waking before launch on it: a ceiling
    /// this side cannot enforce is not a ceiling.
    pub fn create(path: PathBuf) -> io::Result<Self> {
        nix::unistd::mkfifo(&path, nix::sys::stat::Mode::from_bits_truncate(0o600))
            .map_err(io::Error::from)?;
        let read = File::from(
            nix::fcntl::open(
                &path,
                nix::fcntl::OFlag::O_RDONLY
                    | nix::fcntl::OFlag::O_NONBLOCK
                    | nix::fcntl::OFlag::O_CLOEXEC,
                nix::sys::stat::Mode::empty(),
            )
            .map_err(io::Error::from)?,
        );
        let write = OpenOptions::new().write(true).open(&path)?;
        Ok(Self {
            path,
            read,
            write: Some(write),
        })
    }

    /// Where the payload's side of this stream is, as the helper will open it.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Splits this endpoint into the read end its reader drains and the write
    /// end the engine holds until the payload tree has ended.
    ///
    /// Consuming rather than lending, and infallible: there is exactly one read
    /// end and exactly one reader, so handing it over is a move. Lending a
    /// duplicate would introduce a descriptor nobody owns and a failure mode —
    /// a refused `dup` — that only a caller could then be asked what to do
    /// about.
    #[must_use]
    pub fn split(self) -> (File, EngineWriteEnd) {
        (self.read, EngineWriteEnd(self.write))
    }
}

/// The write end the engine holds so that a FIFO with no writer yet does not
/// read as a stream that ended.
///
/// Its own type rather than a bare `Option<File>` because the *moment* it is
/// let go is a decision — the payload tree has ended — and a descriptor whose
/// closing time is load-bearing should not be closed by falling out of scope.
#[derive(Debug)]
pub struct EngineWriteEnd(Option<File>);

impl EngineWriteEnd {
    /// Closes it, so that an end of stream from here on means the payload tree
    /// closed.
    ///
    /// Idempotent, because the caller that knows the payload ended and the
    /// caller tearing an attempt down are not always the same one.
    pub fn release(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;
    use std::time::Instant;

    /// Polls until `settled` holds, failing with `or_else` if ten seconds pass
    /// first. One place to wait, so a caller whose condition is already true at
    /// the first look leaves the waiting path to the callers that do wait.
    fn wait_until(settled: impl Fn() -> bool, or_else: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !settled() {
            assert!(Instant::now() < deadline, "{or_else}");
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// A give-up ends the waiting, not the reading.
    ///
    /// What the payload had already said is sitting readable in the pipe when
    /// the flag goes up, and it is the evidence a failed Waking is diagnosed
    /// from. A reader that tested the flag before looking would discard it and
    /// — worse — report that nothing had been dropped, so whether a crash
    /// explained itself would come down to thread scheduling.
    #[test]
    fn what_a_stream_already_said_is_kept_when_the_give_up_arrives() {
        let scratch = tempfile::tempdir().unwrap();
        let breached = Arc::new(AtomicBool::new(false));
        // Already raised, which is what a reader that has not yet had its first
        // turn observes.
        let give_up = Arc::new(AtomicBool::new(true));
        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        writer.write_all(b"so far").expect("a writable pipe");

        let kept = capture(
            reader,
            CaptureMode::Semantic { limit: 1_024 },
            scratch.path().join("kept"),
            &breached,
            &give_up,
        )
        .expect("nothing to spill");

        assert_eq!(
            captured(&kept),
            b"so far",
            "what was already said outlives the give-up"
        );
        assert_eq!(kept.retained(), 6);
        assert!(
            !kept.complete(),
            "the stream did not reach its own end, it was let go of"
        );
        assert!(!kept.truncated(), "and nothing it said was dropped");
        assert!(!kept.breached());
    }

    /// The drain is what was already said, not a pursuit of one still talking.
    ///
    /// A give-up exists for a payload that will not stop, so a reader that kept
    /// taking whatever kept arriving would never end — and two of the three
    /// sinks never fill, so the sink's own ceiling cannot be what stops it. The
    /// pipe here is widened past what the drain will take and filled before the
    /// read begins, so the turn budget is demonstrably what ends this and not a
    /// writer that happened to pause.
    #[test]
    fn a_give_up_takes_what_was_waiting_and_no_more() {
        let scratch = tempfile::tempdir().unwrap();
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(true));
        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        // Past the drain's own bound, so the bound is what is being observed.
        let held = 256 * 1_024;
        nix::fcntl::fcntl(
            writer.as_fd(),
            nix::fcntl::FcntlArg::F_SETPIPE_SZ(i32::try_from(held).expect("a pipe size")),
        )
        .expect("a widened pipe");
        writer.write_all(&vec![b'x'; held]).expect("a filled pipe");

        let let_go = capture(
            reader,
            // A ceiling far above what the drain will take, so the sink cannot
            // be what ends this and the turn budget demonstrably is.
            CaptureMode::Semantic { limit: held as u64 },
            scratch.path().join("still-waiting"),
            &breached,
            &give_up,
        )
        .expect("nothing to spill");

        assert!(
            !let_go.complete(),
            "the payload never closed its end; this side let go"
        );
        assert!(
            !let_go.breached(),
            "and it stopped far short of the ceiling, so the sink did not end it"
        );
        assert_eq!(
            let_go.retained(),
            u64::try_from(DRAIN_TURNS * READ_CHUNK).expect("a drain bound"),
            "exactly the turns the drain is bounded to, and not the whole pipe"
        );
        drop(writer);
    }

    /// The reader ends when the engine gives up on it, and not before.
    ///
    /// This is the escaped descendant's case reduced to its mechanism: a write
    /// end nothing will close, and a reader that must nonetheless be endable.
    /// The stream stays open throughout, so a reader waiting on the stream's
    /// own end would still be waiting when this specimen finished — and the
    /// give-up flag is the whole of what ends it, within a poll of being
    /// raised.
    #[test]
    fn a_reader_whose_stream_will_not_close_ends_when_its_owner_gives_up() {
        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        let collected = Arc::new(Mutex::new(Vec::new()));
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(false));
        let (collecting, raising, giving_up) = (
            Arc::clone(&collected),
            Arc::clone(&breached),
            Arc::clone(&give_up),
        );
        let draining =
            std::thread::spawn(move || drain(reader, 1_024, &collecting, &raising, &giving_up));

        writer.write_all(b"early").expect("a writable pipe");
        wait_until(
            || !collected.lock().expect("an unpoisoned buffer").is_empty(),
            "the reader never read anything",
        );
        assert!(
            !draining.is_finished(),
            "the write end is still open, so the read has not reached an end of its own"
        );

        give_up.store(true, Ordering::SeqCst);
        let raised = Instant::now();
        // One poll interval is always waited before the reader is asked, so a
        // reader that ends within the first interval — the usual case — walks
        // the same path as one that takes several.
        let ended = std::iter::repeat_with(|| {
            std::thread::sleep(POLL_INTERVAL);
            draining.is_finished() || raised.elapsed() > COMPLETION_GRACE
        })
        .find(|settled| *settled)
        .is_some_and(|_| draining.is_finished());
        assert!(
            ended,
            "the reader must end at the give-up rather than at a stream nobody will close"
        );
        drop(draining.join());
        let took = raised.elapsed();
        assert!(
            took < Duration::from_secs(1),
            "and it ends within a poll of being told, not within a grace: {took:?}"
        );

        assert_eq!(
            collected.lock().expect("an unpoisoned buffer").as_slice(),
            b"early",
            "what was said before the give-up is what the invocation answers with"
        );
        assert!(!breached.load(Ordering::SeqCst), "and nothing was overlong");
        // And the reader let its own descriptor go rather than merely stopping
        // reading through it, which is the property this is about: the write
        // end that outlived it now has nobody on the other side at all.
        // Another test in this binary may be between `fork` and `exec` at this
        // instant, and that child holds a copy of the read end until the exec
        // closes it; the pipe breaks within that window, not necessarily on
        // the first write.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut broken = None;
        while broken.is_none() {
            assert!(Instant::now() < deadline, "the read end never went away");
            std::thread::sleep(POLL_INTERVAL);
            broken = writer.write_all(b"late").err().map(|error| error.kind());
        }
        assert_eq!(broken, Some(std::io::ErrorKind::BrokenPipe));
    }

    /// A read that cannot be answered is nothing said yet, not the stream's
    /// end.
    ///
    /// A non-blocking descriptor may answer a read with "not now" even after a
    /// poll said it was readable — a race this side lost — and a signal may
    /// interrupt one. A reader that treated either as an end would truncate a
    /// statement the tool made in full, silently, and a truncated statement is
    /// refused downstream rather than believed: the invocation would report a
    /// perfectly ordinary tool as unusable. So both are answered by asking
    /// again, and the balky reader below is the substituted answer that reaches
    /// the arm no host can be made to produce on demand.
    #[test]
    fn a_read_that_cannot_be_answered_is_asked_again_rather_than_read_as_an_end() {
        /// A pipe that refuses its first `refusals` reads the way a
        /// non-blocking descriptor refuses one, and then answers ordinarily.
        struct Balky {
            pipe: std::io::PipeReader,
            refusals: u8,
        }

        impl std::io::Read for Balky {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if let Some(left) = self.refusals.checked_sub(1) {
                    self.refusals = left;
                    return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
                }
                self.pipe.read(buffer)
            }
        }

        impl AsFd for Balky {
            fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
                self.pipe.as_fd()
            }
        }

        let (reader, mut writer) = std::io::pipe().expect("a pipe");
        writer.write_all(b"said in full").expect("a writable pipe");
        drop(writer);

        let collected = Mutex::new(Vec::new());
        let breached = AtomicBool::new(false);
        let give_up = AtomicBool::new(false);
        drain(
            Balky {
                pipe: reader,
                refusals: 2,
            },
            1_024,
            &collected,
            &breached,
            &give_up,
        );

        assert_eq!(
            collected.into_inner().expect("an unpoisoned buffer"),
            b"said in full",
            "the refusals cost the reader two polls and nothing else"
        );
        assert!(!breached.load(Ordering::SeqCst));
    }

    /// A `/bin/sh` writer on the far side of a real FIFO, so every ordering
    /// below is measured against the kernel rather than against a stand-in.
    fn writing(path: &std::path::Path, script: &str) -> std::process::Child {
        std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("exec 3>{} ; {script}", path.display()))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("a shell")
    }

    fn endpoint(directory: &std::path::Path, name: &str) -> CaptureEndpoint {
        CaptureEndpoint::create(directory.join(name)).expect("a FIFO the engine owns")
    }

    /// A read end that says how much has been taken through it, so a test
    /// can wait for a reader to have read rather than assume it was
    /// scheduled to. Counting is the only addition: reads and the descriptor
    /// are the pipe's own.
    struct Witnessed {
        inner: std::io::PipeReader,
        taken: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Read for Witnessed {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let read = self.inner.read(buf)?;
            self.taken.fetch_add(read, Ordering::SeqCst);
            Ok(read)
        }
    }

    impl AsFd for Witnessed {
        fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
            self.inner.as_fd()
        }
    }

    /// Waits until a witnessed reader has taken at least `bytes`, within the
    /// same deadline the other waits here use.
    fn taken_at_least(taken: &std::sync::atomic::AtomicUsize, bytes: usize, of: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while taken.load(Ordering::SeqCst) < bytes {
            assert!(
                Instant::now() < deadline,
                "the {of} reader never took what was written to it"
            );
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    #[test]
    fn taken_at_least_waits_for_a_reader_to_observe_bytes() {
        let taken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reader_progress = Arc::clone(&taken);
        let reader = std::thread::spawn(move || {
            std::thread::sleep(POLL_INTERVAL * 50);
            reader_progress.store(1, Ordering::SeqCst);
        });

        taken_at_least(&taken, 1, "delayed");
        reader.join().expect("the reader progress thread");
        assert_eq!(taken.load(Ordering::SeqCst), 1);
    }

    fn captured(capture: &StreamCapture) -> Vec<u8> {
        match capture.head() {
            CapturedBytes::Resident(bytes) => bytes.clone(),
            CapturedBytes::Spilled(path) => std::fs::read(path).expect("the spill file"),
        }
    }

    /// One attempt's real ordering, which every specimen below runs.
    ///
    /// The reader starts first, the payload writes, the payload ends, and only
    /// *then* does the engine let its own write end go. That order is not a
    /// convenience: it is what makes an end of stream mean "the payload tree
    /// closed" rather than "the payload has not opened its end yet".
    fn attempt(
        directory: &std::path::Path,
        mode: CaptureMode,
        script: &str,
    ) -> (StreamCapture, Arc<AtomicBool>) {
        drained(directory, mode, script, directory.join("spill"))
            .expect("nothing the engine could not write")
    }

    /// The same, answering with the engine's own refusal when there was one.
    fn drained(
        directory: &std::path::Path,
        mode: CaptureMode,
        script: &str,
        spill: PathBuf,
    ) -> io::Result<(StreamCapture, Arc<AtomicBool>)> {
        // Named for the spill it belongs to, so two attempts in one directory
        // are two FIFOs rather than one the second cannot create.
        let endpoint = endpoint(
            directory,
            &format!("out-{}", spill.file_name().unwrap_or_default().display()),
        );
        let path = endpoint.path().to_path_buf();
        let (stream, mut engine_end) = endpoint.split();
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(false));
        let reading = {
            let (raising, giving_up) = (Arc::clone(&breached), Arc::clone(&give_up));
            std::thread::spawn(move || capture(stream, mode, spill, &raising, &giving_up))
        };

        let mut writer = writing(&path, script);
        drop(writer.wait());
        engine_end.release();

        let observed = reading.join().expect("the reader thread")?;
        Ok((observed, breached))
    }

    /// The first of the three orderings: a FIFO nobody has written to yet must
    /// not read as a stream that ended.
    ///
    /// A FIFO with zero writers reports end of stream, and the reader treats
    /// that as the payload having finished. Between the engine opening the
    /// read end and the payload opening the write end there are no writers at
    /// all, so without the engine's own write end a reader started in that
    /// window would conclude that a payload which had not yet been launched
    /// had said everything it was going to.
    #[test]
    fn a_fifo_with_no_writer_yet_is_not_a_stream_that_ended() {
        let scratch = tempfile::tempdir().unwrap();
        let (stream, _engine_end) = endpoint(scratch.path(), "out").split();
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(false));

        let reading = {
            let (raising, giving_up) = (Arc::clone(&breached), Arc::clone(&give_up));
            std::thread::spawn(move || {
                capture(
                    stream,
                    CaptureMode::Diagnostic,
                    PathBuf::from("/nonexistent"),
                    &raising,
                    &giving_up,
                )
                .unwrap()
            })
        };

        std::thread::sleep(POLL_INTERVAL * 50);
        assert!(
            !reading.is_finished(),
            "the engine holds a write end, so there is no end of stream to reach"
        );

        give_up.store(true, Ordering::SeqCst);
        let observed = reading.join().unwrap();
        assert!(
            !observed.complete(),
            "and a reader ended by the give-up never claims the stream finished"
        );
        assert_eq!(observed.retained(), 0);
    }

    /// The second: a payload that is never launched leaves a FIFO nothing will
    /// ever write to, and the give-up flag is the whole of what ends the
    /// reader.
    #[test]
    fn a_fifo_that_never_gets_a_writer_ends_at_the_give_up() {
        let scratch = tempfile::tempdir().unwrap();
        let (stream, mut engine_end) = endpoint(scratch.path(), "out").split();
        let breached = AtomicBool::new(false);
        let give_up = AtomicBool::new(true);
        engine_end.release();

        let observed = capture(
            stream,
            CaptureMode::Discard,
            PathBuf::from("/nonexistent"),
            &breached,
            &give_up,
        )
        .unwrap();
        assert!(
            !observed.complete(),
            "a launch that never happened produced no stream to complete"
        );
        assert_eq!(observed.retained(), 0);
    }

    /// The third: once the payload has ended and the engine has let go, the
    /// stream reaches its own end and what was said arrives whole.
    #[test]
    fn a_writer_closing_after_the_engine_lets_go_is_the_end_of_the_stream() {
        let scratch = tempfile::tempdir().unwrap();
        let (observed, breached) = attempt(
            scratch.path(),
            CaptureMode::Semantic { limit: 1_024 },
            "printf 'said it all' >&3",
        );

        assert!(observed.complete(), "every payload-side write end closed");
        assert!(!observed.breached());
        assert!(!breached.load(Ordering::SeqCst));
        assert!(!observed.truncated());
        assert_eq!(captured(&observed), b"said it all");
        assert_eq!(observed.retained(), 11);
        assert_eq!(observed.mode(), CaptureMode::Semantic { limit: 1_024 });
        assert!(observed.tail().is_empty(), "a semantic capture has no tail");
    }

    /// An empty semantic stream is a value, not an absence: the empty capture,
    /// complete and untruncated.
    #[test]
    fn an_empty_semantic_stream_is_a_complete_empty_capture() {
        let scratch = tempfile::tempdir().unwrap();
        let (observed, _) = attempt(
            scratch.path(),
            CaptureMode::Semantic { limit: 1_024 },
            "true",
        );

        assert!(observed.complete());
        assert_eq!(observed.retained(), 0);
        assert_eq!(captured(&observed), [] as [u8; 0]);
        assert!(!observed.truncated());
    }

    /// A semantic capture is exact or failed. The reader takes one byte past
    /// the ceiling, because "there was more" is an observation rather than an
    /// inference from a length — and then keeps reading, so the payload never
    /// takes a `SIGPIPE` this side would have caused.
    #[test]
    fn a_semantic_capture_past_its_ceiling_is_a_breach_rather_than_a_truncation() {
        let scratch = tempfile::tempdir().unwrap();
        let (observed, breached) = attempt(
            scratch.path(),
            CaptureMode::Semantic { limit: 16 },
            &format!(
                "head -c 200000 /dev/zero | tr '\\0' x >&3 ; printf %s $? > {}",
                scratch.path().join("done").display()
            ),
        );

        assert!(observed.breached(), "the stream had more than the contract");
        assert!(
            breached.load(Ordering::SeqCst),
            "and the flag is raised at once, so the supervisor can end the group"
        );
        assert!(
            !observed.complete(),
            "a breached capture is never the whole of what was said"
        );
        assert!(observed.truncated());
        assert_eq!(
            observed.retained(),
            17,
            "exactly one byte past the ceiling, which is the observation itself"
        );
        assert_eq!(
            std::fs::read_to_string(scratch.path().join("done")).unwrap(),
            "0",
            "the writer finished on its own terms: this side kept reading rather than \
             closing the read end and breaking its pipe"
        );
    }

    /// A breach is one stream's own fact. Every reader of one attempt shares
    /// the flag that asks the supervisor to end the group, and the group is
    /// ended for all of them — but the stream that exceeded its ceiling is the
    /// only one that breached. A stream that finished on its own while the
    /// group was coming down said everything it had to say, and a stream the
    /// give-up ended is incomplete without having been overlong: recording
    /// either as a breach would attribute one stream's excess to another.
    #[test]
    fn a_breach_on_one_stream_is_not_recorded_against_the_others() {
        let scratch = tempfile::tempdir().unwrap();
        let breached = Arc::new(AtomicBool::new(false));
        let give_up = Arc::new(AtomicBool::new(false));
        let reading = |name: &str, limit: u64| {
            let (reader, writer) = std::io::pipe().expect("a pipe");
            let taken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let reader = Witnessed {
                inner: reader,
                taken: Arc::clone(&taken),
            };
            let spill = scratch.path().join(name);
            let (raising, giving_up) = (Arc::clone(&breached), Arc::clone(&give_up));
            let thread = std::thread::spawn(move || {
                capture(
                    reader,
                    CaptureMode::Semantic { limit },
                    spill,
                    &raising,
                    &giving_up,
                )
                .expect("nothing to spill")
            });
            (thread, writer, taken)
        };
        let (overlong, mut overlong_writer, _) = reading("overlong", 16);
        let (finished, mut finished_writer, finished_taken) = reading("finished", 1_024);
        let (cut_short, mut cut_short_writer, cut_short_taken) = reading("cut-short", 1_024);

        finished_writer
            .write_all(b"whole")
            .expect("a writable pipe");
        cut_short_writer
            .write_all(b"so far")
            .expect("a writable pipe");
        // What the neighbours said is in their records before the group is
        // brought down. The give-up is consulted before every read, so a
        // reader the scheduler had not yet run when the breach was raised
        // would end with nothing — and the test would be asserting scheduling
        // rather than the ordering it is about.
        taken_at_least(&finished_taken, b"whole".len(), "finished");
        taken_at_least(&cut_short_taken, b"so far".len(), "cut-short");
        overlong_writer
            .write_all(&[b'x'; 64])
            .expect("a writable pipe");
        wait_until(
            || breached.load(Ordering::SeqCst),
            "the overlong stream never breached",
        );
        // The group is coming down. One neighbour's writer closes on its own
        // before the give-up reaches its reader; the other's is still open
        // when it does, which is the supervisor ending the attempt.
        drop(finished_writer);
        let finished = finished.join().expect("the reader thread");
        drop(overlong_writer);
        give_up.store(true, Ordering::SeqCst);
        let overlong = overlong.join().expect("the reader thread");
        let cut_short = cut_short.join().expect("the reader thread");
        drop(cut_short_writer);

        assert!(
            overlong.breached(),
            "the stream that had more than its contract"
        );
        assert!(!overlong.complete());
        assert_eq!(overlong.retained(), 17);
        assert!(
            overlong.truncated(),
            "more was written than is held: there was more"
        );

        assert!(
            !finished.breached(),
            "a neighbour that stayed under its own ceiling"
        );
        assert!(
            finished.complete(),
            "and reached its own end before the give-up"
        );
        assert!(!finished.truncated());
        assert_eq!(captured(&finished), b"whole");
        assert_eq!(finished.retained(), 5);

        assert!(
            !cut_short.breached(),
            "a neighbour the give-up ended did not breach"
        );
        assert!(
            !cut_short.complete(),
            "though it is not the whole of what was said"
        );
        assert!(!cut_short.truncated(), "and nothing it said was dropped");
        assert_eq!(captured(&cut_short), b"so far");
        assert_eq!(cut_short.retained(), 6);
    }

    /// The diagnostic window: a bounded head, a bounded tail, and a
    /// discontinuity that is structural rather than a marker inside the bytes.
    #[test]
    fn a_diagnostic_capture_keeps_a_bounded_head_and_tail() {
        let scratch = tempfile::tempdir().unwrap();
        let says = DIAGNOSTIC_HEAD_BYTES + DIAGNOSTIC_TAIL_BYTES + 4_096;
        let (observed, _) = attempt(
            scratch.path(),
            CaptureMode::Diagnostic,
            &format!("head -c {says} /dev/zero | tr '\\0' m >&3 ; printf 'END' >&3"),
        );

        assert!(
            observed.complete(),
            "a diagnostic stream is read to its end"
        );
        assert!(
            !observed.breached(),
            "however long it is: overflow here is not a breach"
        );
        assert!(
            observed.truncated(),
            "and the middle is gone, which it says"
        );
        assert_eq!(captured(&observed).len(), DIAGNOSTIC_HEAD_BYTES);
        assert_eq!(observed.tail().len(), DIAGNOSTIC_TAIL_BYTES);
        assert!(
            observed.tail().ends_with(b"END"),
            "the tail is the end, which is where a failure explains itself"
        );
        assert_eq!(
            observed.retained(),
            (DIAGNOSTIC_HEAD_BYTES + DIAGNOSTIC_TAIL_BYTES) as u64
        );
    }

    /// A short diagnostic stream is entirely head, with nothing dropped and so
    /// no tail at all.
    #[test]
    fn a_short_diagnostic_capture_is_all_head_and_is_not_truncated() {
        let scratch = tempfile::tempdir().unwrap();
        let (observed, _) = attempt(
            scratch.path(),
            CaptureMode::Diagnostic,
            "printf 'brief' >&3",
        );

        assert_eq!(captured(&observed), b"brief");
        assert!(
            observed.tail().is_empty(),
            "nothing was dropped, so there is no gap to state"
        );
        assert!(!observed.truncated());
        assert_eq!(observed.retained(), 5);
    }

    /// A discarded stream is read under the same discipline and kept not at
    /// all, which is what makes the policy a retention decision rather than an
    /// execution one.
    #[test]
    fn a_discarded_stream_is_still_drained_and_still_nothing_is_kept() {
        let scratch = tempfile::tempdir().unwrap();
        let (observed, _) = attempt(
            scratch.path(),
            CaptureMode::Discard,
            "head -c 200000 /dev/zero | tr '\\0' s >&3",
        );

        assert!(
            observed.complete(),
            "far more than a pipe buffer went through, so it was really read"
        );
        assert_eq!(observed.retained(), 0);
        assert_eq!(captured(&observed), [] as [u8; 0]);
        assert_eq!(observed.tail(), &[] as &[u8]);
        assert!(
            !observed.truncated(),
            "nothing was kept and nothing is claimed to have been dropped"
        );
    }

    /// Past the resident budget a semantic capture goes to a file the engine
    /// owns, whole rather than in two halves.
    #[test]
    fn a_semantic_capture_past_the_resident_budget_spills_whole() {
        let scratch = tempfile::tempdir().unwrap();
        let says = CAPTURE_BUDGET_BYTES + 1_024;
        let (observed, _) = attempt(
            scratch.path(),
            CaptureMode::Semantic {
                limit: says as u64 * 2,
            },
            &format!("head -c {says} /dev/zero | tr '\\0' p >&3"),
        );

        assert_eq!(
            observed.head(),
            &CapturedBytes::Spilled(scratch.path().join("spill")),
            "the capture is the file rather than a remainder beside a buffer"
        );
        assert_eq!(observed.retained(), says as u64);
        assert_eq!(captured(&observed).len(), says);
        assert_eq!(
            std::fs::read(scratch.path().join("spill")).unwrap().len(),
            says
        );
        assert!(observed.complete());
        // Owner-only, as the FIFO beside it is: the spill holds whatever the
        // payload wrote, and its mode is stated at creation rather than left to
        // the process umask. Asserted under the test process's own umask, which
        // an explicit `0o600` is unaffected by unless the umask strips owner
        // bits — and no umask a test runner runs under does.
        assert_eq!(
            std::fs::metadata(scratch.path().join("spill"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            SPILL_MODE,
            "the spill is owner-only whatever the umask"
        );
    }

    /// A node already at the spill path is refused, not truncated into. The
    /// spill is minted for exactly one capture, so anything already there is
    /// somebody else's — and writing a payload's bytes into a file this side
    /// did not create is the one thing an engine-owned spill must never do.
    #[test]
    fn a_spill_path_that_is_already_occupied_is_refused_rather_than_truncated_into() {
        let scratch = tempfile::tempdir().unwrap();
        let occupied = scratch.path().join("spill");
        std::fs::write(&occupied, b"somebody else's").unwrap();
        let says = CAPTURE_BUDGET_BYTES + 1_024;

        let refused = drained(
            scratch.path(),
            CaptureMode::Semantic {
                limit: says as u64 * 2,
            },
            &format!("head -c {says} /dev/zero | tr '\\0' p >&3"),
            occupied.clone(),
        )
        .expect_err("the node is there");
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(&occupied).unwrap(),
            b"somebody else's",
            "and what was there is untouched"
        );
    }

    /// A spill the engine cannot open, and one it can open and not write, are
    /// both engine-side storage faults, and both are reported as such rather
    /// than as a payload's truncated statement.
    #[test]
    fn a_spill_that_cannot_be_kept_is_refused_rather_than_truncated() {
        let scratch = tempfile::tempdir().unwrap();
        let says = CAPTURE_BUDGET_BYTES + 1_024;
        let writes = format!("head -c {says} /dev/zero | tr '\\0' p >&3");
        let mode = CaptureMode::Semantic {
            limit: says as u64 * 2,
        };

        let unopenable = drained(
            scratch.path(),
            mode,
            &writes,
            scratch.path().join("no-such-directory").join("spill"),
        )
        .expect_err("there is no directory to spill into");
        assert_eq!(unopenable.kind(), std::io::ErrorKind::NotFound);

        // The other half of the fault: a spill that opened and then refuses a
        // write. `/dev/full` refuses every write, but it is a node that already
        // exists and the reader refuses to open one of those — so the write end
        // of the fault is reached on the sink itself, with the device standing
        // in for the file the reader would have minted.
        let mut sink = SemanticSink::new(says as u64 * 2, PathBuf::from("/dev/full"));
        sink.spill = Some((
            PathBuf::from("/dev/full"),
            OpenOptions::new().write(true).open("/dev/full").unwrap(),
        ));
        sink.take(b"kept nowhere");
        assert_eq!(
            sink.refused
                .expect("a device that accepts nothing keeps nothing")
                .kind(),
            std::io::ErrorKind::StorageFull
        );
    }

    /// Creating the endpoint twice at one path is refused rather than reusing
    /// whatever is already there, which is what a caller needs in order to
    /// refuse the Waking before launch.
    #[test]
    fn an_endpoint_that_cannot_be_created_is_reported() {
        let scratch = tempfile::tempdir().unwrap();
        let first = endpoint(scratch.path(), "out");
        assert_eq!(first.path(), scratch.path().join("out"));
        assert!(format!("{first:?}").contains("CaptureEndpoint"));

        let again =
            CaptureEndpoint::create(scratch.path().join("out")).expect_err("the node is there");
        assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);

        let nowhere = CaptureEndpoint::create(scratch.path().join("absent").join("out"))
            .expect_err("there is no directory to create it in");
        assert_eq!(nowhere.kind(), std::io::ErrorKind::NotFound);
    }

    /// Neither of the engine's ends crosses an `exec`. The read end is the
    /// enforcement itself — a payload holding a copy could read its own
    /// stream out from under the bounded reader and leave the record silently
    /// short — and the helper is launched while both ends are open, so the
    /// flag on the descriptor, not any later hygiene, is what keeps them
    /// engine-side. Both are pinned by the flag and by an exec'd child that
    /// looks for them and finds nothing.
    #[test]
    fn the_engines_ends_do_not_cross_an_exec() {
        use std::os::fd::AsRawFd as _;

        let scratch = tempfile::tempdir().unwrap();
        let held = endpoint(scratch.path(), "out");
        let ends = [&held.read, held.write.as_ref().expect("held until release")];
        for file in ends {
            let end = file.as_raw_fd();
            let flags = nix::fcntl::fcntl(file, nix::fcntl::FcntlArg::F_GETFD)
                .expect("the descriptor is open");
            assert!(
                nix::fcntl::FdFlag::from_bits_truncate(flags)
                    .contains(nix::fcntl::FdFlag::FD_CLOEXEC),
                "descriptor {end} would survive an exec"
            );
            let looked = std::process::Command::new("/bin/sh")
                .args(["-c", &format!("readlink /proc/self/fd/{end}")])
                .output()
                .expect("a shell to look from");
            // The child's table is the parent's minus what was close-on-exec,
            // so the number either names this FIFO there or nothing at all.
            let seen = String::from_utf8_lossy(&looked.stdout);
            assert_ne!(
                seen.trim(),
                held.path().to_string_lossy(),
                "an exec'd child found the engine's end: {seen}"
            );
        }
    }

    /// Releasing is idempotent: the caller that knows the payload ended and
    /// the caller tearing an attempt down are not always the same one.
    #[test]
    fn releasing_the_engines_write_end_twice_is_the_same_as_releasing_it_once() {
        let scratch = tempfile::tempdir().unwrap();
        let endpoint = endpoint(scratch.path(), "out");
        let (_, mut engine_end) = endpoint.split();
        engine_end.release();
        engine_end.release();
    }

    /// The vocabulary's own shape, which the recorded facts are written from.
    #[test]
    fn the_capture_vocabulary_renders_and_compares() {
        assert_ne!(
            CaptureMode::Semantic { limit: 1 },
            CaptureMode::Semantic { limit: 2 }
        );
        assert_ne!(CaptureMode::Diagnostic, CaptureMode::Discard);
        assert!(format!("{:?}", CaptureMode::Diagnostic).contains("Diagnostic"));
        let resident = CapturedBytes::Resident(vec![1]);
        assert_eq!(resident.clone(), resident);
        assert_ne!(resident, CapturedBytes::Spilled(PathBuf::from("/x")));
        assert!(format!("{resident:?}").contains("Resident"));
    }
}
