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

use std::io::Read;
use std::os::fd::AsFd;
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
    mut stream: S,
    bound: usize,
    collected: &Mutex<Vec<u8>>,
    breached: &AtomicBool,
    give_up: &AtomicBool,
) {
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
    let asking =
        nix::poll::PollTimeout::try_from(POLL_INTERVAL).unwrap_or(nix::poll::PollTimeout::ZERO);
    let mut chunk = [0_u8; READ_CHUNK];
    let mut total = 0_usize;
    while !give_up.load(Ordering::SeqCst) {
        let mut watched = [nix::poll::PollFd::new(
            stream.as_fd(),
            nix::poll::PollFlags::POLLIN,
        )];
        // Nothing yet, or an ask the kernel would not answer, which is read as
        // "nothing yet": the give-up flag remains the one thing that always
        // ends this loop.
        if !matches!(nix::poll::poll(&mut watched, asking), Ok(1..)) {
            continue;
        }
        // Never past the bound, so the length held is the observation itself
        // rather than however much a last read happened to bring.
        let want = READ_CHUNK.min(bound - total);
        // A readable descriptor that then has nothing to give is a race this
        // side lost, and a read a signal interrupted said nothing either. Both
        // are "nothing yet" rather than an end: an end is a read of zero, and
        // only the write ends closing produces one.
        let Ok(read) = stream.read(&mut chunk[..want]) else {
            continue;
        };
        if read == 0 {
            break;
        }
        total += read;
        collected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(&chunk[..read]);
        if total == bound {
            breached.store(true, Ordering::SeqCst);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::sync::Arc;
    use std::time::Instant;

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
        let deadline = Instant::now() + Duration::from_secs(10);
        while collected.lock().expect("an unpoisoned buffer").is_empty() {
            assert!(Instant::now() < deadline, "the reader never read anything");
            std::thread::sleep(POLL_INTERVAL);
        }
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
        assert_eq!(
            writer
                .write_all(b"late")
                .expect_err("the read end went with the reader")
                .kind(),
            std::io::ErrorKind::BrokenPipe
        );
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
}
