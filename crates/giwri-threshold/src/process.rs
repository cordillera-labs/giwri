//! The short process lifecycle: starting a child, asking whether it has ended,
//! and ending everything it started.
//!
//! Three mechanisms, and the relationships between them are as much the point
//! as the mechanisms themselves. A start waits out the kernel's transient
//! refusal to execute an image somebody is still writing. A group end reaches
//! the descendants a payload forked away from itself. And the question "has it
//! ended?" is asked in the one form that does not destroy the identifier the
//! group end is about to use.
//!
//! Each of those has been got wrong here at least once, and each was got wrong
//! separately, in a different crate, by somebody who had no way to reach the
//! version that was already right. What this module offers is not three
//! functions but the impossibility of the combinations that were the defects:
//! a group cannot be named without a child that leads one, and it cannot be
//! named at all once that child has been collected.
//!
//! # Running and collected are two states, not one state and a rule
//!
//! There is exactly one handle here, [`GroupLeader`], and it exists only while
//! its child is running and uncollected. Collecting the child is
//! [`GroupLeader::reap`], which *consumes* the handle and answers with an exit
//! status: after it there is no leader, so there is nothing left to ask for a
//! group. The collected state is therefore not a second type with a narrower
//! set of methods but the absence of any handle at all, which is the narrowest
//! set there is.
//!
//! That is the difference between this and the version it replaces. The earlier
//! shape handed out `&mut Child` and derived the group from `&self`, so the
//! borrow checker rejected only the interleaved form — a group still
//! outstanding at the moment of the collection. The sequential form,
//!
//! ```text
//! leader.child_mut().wait().unwrap();   // reaps; the kernel may recycle the pid
//! leader.group().end();                 // signals whoever holds it now
//! ```
//!
//! borrowed twice in succession and so compiled, which is precisely the defect
//! #95 had to fix by hand in `giwri-sandbox`. A consuming collection makes both
//! forms the same mistake, and the second one is now a use of a moved value.

use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{Id, WaitPidFlag, WaitStatus, waitid};
use nix::unistd::Pid;
use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Output};
use std::time::{Duration, Instant};

/// How long a start refused with `ETXTBSY` keeps being retried.
///
/// Public because it is part of the contract rather than an implementation
/// detail: a caller holding a child to a ceiling of its own is entitled to know
/// that reaching the image at all may legitimately have taken this long, and a
/// test asserting that the wait-out happened has to name the window it expects.
///
/// The kernel refuses to execute a file any process still holds open for
/// writing. That is a race rather than a fault: something writes an image,
/// closes it, and a process that forked in between still holds the inherited
/// descriptor until its own `exec` clears the close-on-exec flag.
///
/// The window is not the microseconds a bare `fork`/`exec` pair would hold it
/// for. The holder may be a sandbox stage that unshares namespaces, mounts a
/// view and pivots into it before reaching its own `exec` — milliseconds of
/// setup, and more on a loaded host — so the budget is the setup a holder can
/// plausibly be part-way through rather than the length of a scheduling hiccup.
/// Half a second is far longer than any legitimate holder and still short
/// enough that a genuinely busy image is reported promptly.
///
/// # Why a deadline rather than a count of attempts
///
/// The two implementations this replaced disagreed on the encoding: the sandbox
/// counted 125 attempts four milliseconds apart, the engine watched half a
/// second elapse. They arrived at the same 500 ms, but only recently — the
/// sandbox's budget was 100 ms until #92 widened it — so the equality was a
/// coincidence rather than a shared decision, and it is not treated as one here.
///
/// The deadline is chosen because the thing being waited out is measured in
/// wall-clock time. "The setup a holder can plausibly be part-way through" is a
/// statement about how long that setup takes, and it stays the same statement on
/// a host where each attempt costs more than it does here. A count of attempts
/// would bound the number of syscalls instead, and would silently mean something
/// different — a longer or shorter real window — on every host that is not this
/// one. Bounding syscalls is not a property anything here needs; bounding the
/// wait is.
pub const BUSY_GRACE: Duration = Duration::from_millis(500);

/// How long to wait between attempts while the grace runs.
///
/// Short enough that the common case — a holder microseconds from its own
/// `exec` — costs one sleep rather than a perceptible pause, and long enough
/// that waiting out the whole grace is a few dozen syscalls rather than a spin.
const BUSY_POLL: Duration = Duration::from_millis(4);

/// Retries `attempt` while it is refused only because the image is busy, for at
/// most [`BUSY_GRACE`].
///
/// Every way of starting a process in this module goes through here, which is
/// the point: the wait-out is a property of reaching an image at all, not of
/// one particular verb, and a verb added later gets it without being asked to.
fn past_transient_busy<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let began = Instant::now();
    loop {
        match attempt() {
            Err(refusal)
                if refusal.kind() == io::ErrorKind::ExecutableFileBusy
                    && began.elapsed() < BUSY_GRACE =>
            {
                std::thread::sleep(BUSY_POLL);
            }
            // Anything else — including a busy image that stayed busy past the
            // grace — is handed back as the operating system phrased it, so a
            // caller reports the errno the kernel gave rather than a fault of
            // this crate's invention.
            settled => return settled,
        }
    }
}

/// Starts `command` in the process group its caller is already in.
///
/// This is the start for a child that must remain reachable by the signal its
/// caller's own supervisor sends — the sandbox helper's second stage, which the
/// engine's ceiling ends by addressing the group stage one is in, and the
/// payload that stage two execs. Moving either into a group of its own would
/// put it beyond the only thing that can end it.
///
/// The child that comes back cannot name a process group, because it does not
/// lead one. That is the whole difference between this and
/// [`start_leading_group`], and it is expressed in the return type rather than
/// in a warning.
///
/// # Errors
///
/// Whatever the start itself refused with, unchanged — including the `ETXTBSY`
/// this waits out, once it has stopped being transient.
pub fn start(command: &mut Command) -> io::Result<Child> {
    past_transient_busy(|| command.spawn())
}

/// Starts `command` as the leader of a process group of its own.
///
/// A payload that double-forks would otherwise survive the end of the child it
/// was forked from. Leading its own group means the end can be addressed to the
/// negated group identifier and reach everything descended from that child —
/// and, just as importantly, nothing else. Leadership is asked for here rather
/// than assumed, because whether a group is the right unit is the caller's
/// judgement: `docs/execution-sandbox-isolation.md` records that GIWRI's two
/// sandbox backends end a Waking by different mechanisms on purpose.
///
/// # Errors
///
/// As [`start`].
pub fn start_leading_group(command: &mut Command) -> io::Result<GroupLeader> {
    // Requested on the command rather than arranged after the fact: setting the
    // group between the fork and the exec is the only placement with no window
    // in which the child is running and not yet where it belongs.
    command.process_group(0);
    past_transient_busy(|| command.spawn()).map(|child| GroupLeader {
        child,
        collected: false,
    })
}

/// Runs `command` to completion and collects what it said.
///
/// The verb for a caller that wants an answer rather than a process — asking
/// Git what revision a worktree is at, and nothing longer-lived than that. It
/// takes no group because there is nothing to end: the call does not return
/// until the child has, so there is no moment at which a ceiling could fire.
///
/// # Errors
///
/// As [`start`], and whatever reading the child's streams refused with.
pub fn collect_output(command: &mut Command) -> io::Result<Output> {
    past_transient_busy(|| command.output())
}

/// The process identifier of `child`, as a signal can address it.
///
/// A process identifier always fits a signed integer on Linux, where `pid_max`
/// is bounded far below [`i32::MAX`], so the conversion is total rather than a
/// case that could be taken.
///
/// Stated as an assertion rather than as a fallback, because the fallback this
/// replaced was the shape this whole module exists to refuse. A substituted
/// [`i32::MAX`] names no process group on any host where the invariant above
/// holds, so [`ProcessGroup::end`] would have addressed a group that cannot
/// exist, been refused with `ESRCH`, and discarded the refusal — a payload
/// silently not ended, in the one operation this module is here to make
/// reliable. A violated invariant is worth a panic; it is not worth a plausible
/// wrong number.
fn identifier(child: &Child) -> Pid {
    Pid::from_raw(i32::try_from(child.id()).expect("Linux bounds `pid_max` far below `i32::MAX`"))
}

/// A running child that leads a process group, held unreaped.
///
/// Only [`start_leading_group`] produces one, so holding a `GroupLeader` is
/// itself the evidence that a group exists to be ended — and it is *running*
/// evidence, because the only way to collect the child is [`Self::reap`], which
/// takes the handle away. What it will not do is hand out the group identifier:
/// [`Self::group`] hands out a [`ProcessGroup`] that borrows the child instead,
/// so the group cannot outlive the caller's promise not to collect it.
///
/// No `&mut Child` leaves this type. A caller that needs a stream takes the one
/// it needs, by name, through [`Self::take_stdin`] or [`Self::take_stdout`];
/// nothing else a `Child` offers is anything but a way to collect it under
/// another name, and collecting is the operation this type is about.
///
/// The one derive here is deliberate and is the only one in this module. A
/// supervision handle in `giwri-sandbox` holds a leader and derives `Debug`, so
/// this has to; and a derive that nothing calls is elided before it reaches the
/// coverage map, where a hand-written impl of the same shape would not be. That
/// asymmetry was measured on this gate rather than assumed.
///
/// # A leader that is never collected still ends its group
///
/// The type makes the wrong *order* unspellable, which is a different thing
/// from making the collection happen. A `?` between the start and the wait —
/// `giwri-sandbox` has three — or a panic on the thread holding the leader
/// drops it, and [`Child`] detaches on drop: the payload would keep running,
/// unsignalled and past whatever wall-clock ceiling the caller never reached to
/// enforce, and would become a permanent zombie when it finally ended. That is
/// the one member of this defect family the typestate does not reach, so it is
/// reached by drop glue instead.
#[derive(Debug)]
pub struct GroupLeader {
    child: Child,
    /// Whether [`Self::reap`] has already collected the child.
    ///
    /// Not a state anybody may ask about or act on — there is no accessor, and
    /// the collected leader is unreachable anyway, because `reap` consumes it.
    /// It exists because Rust will not let a type with a [`Drop`] move a field
    /// out of itself: `reap` records the collection rather than taking the
    /// child away, and the drop glue reads it to know there is nothing left to
    /// end. Signalling a group derived from an identifier that has already been
    /// collected is exactly the defect #95 shipped, so the drop glue must be
    /// able to tell the two cases apart.
    collected: bool,
}

impl GroupLeader {
    /// The child's own process identifier, which is also its group's.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Takes the child's standard input, if it was piped and not already taken.
    ///
    /// Narrow on purpose. What a caller wants from a `Child` here is a stream,
    /// and a stream is all it gets: handing back `&mut Child` would hand back
    /// [`Child::wait`] and [`Child::try_wait`] with it, and those are the two
    /// operations whose whole point is that they must not be reachable while a
    /// group can still be named.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    /// Takes the child's standard output, if it was piped and not already taken.
    ///
    /// As [`Self::take_stdin`]. A caller that means to read the stream after
    /// the child has ended must take it before [`Self::reap`], which consumes
    /// the child the stream is held on.
    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    /// Whether the child has ended — asked without collecting it.
    ///
    /// # Why this is not [`Child::try_wait`]
    ///
    /// `try_wait` answers the same question and *collects* the child while
    /// doing so, and collecting it is what makes the answer dangerous. The
    /// child leads its own process group, so the group identifier is this
    /// child's own process identifier. A collected identifier is free for the
    /// kernel to hand to an unrelated process immediately, and everything a
    /// caller does after seeing the exit — a grace it waits out, a group it
    /// then ends — would be holding nothing but a recycled number. A host busy
    /// enough to wrap around inside that window would have had an unrelated
    /// process group killed by a signal that had no business reaching it.
    ///
    /// `waitid` with `WNOWAIT` reports the exit and leaves the child a zombie.
    /// A zombie still owns its process identifier — that is what a zombie *is*
    /// — so the group identifier derived from it cannot be reused by anybody
    /// while the caller still has a use for it. The collection happens
    /// afterwards, through [`Self::reap`], once there is nothing left to
    /// address.
    ///
    /// An unanswerable wait is read as "not yet", so a caller's own deadline
    /// remains the one thing that always ends its loop.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        // `WEXITED` states which transition is being asked about, `WNOWAIT`
        // leaves it standing for the collection that follows, and `WNOHANG` is
        // what makes this a question rather than a wait.
        let flags = WaitPidFlag::WEXITED | WaitPidFlag::WNOWAIT | WaitPidFlag::WNOHANG;
        !matches!(
            waitid(Id::Pid(identifier(&self.child)), flags),
            Ok(WaitStatus::StillAlive) | Err(_)
        )
    }

    /// The group this child leads, for as long as the child is not collected.
    #[must_use]
    pub fn group(&self) -> ProcessGroup<'_> {
        ProcessGroup(&self.child)
    }

    /// Collects the child, and with it the leader.
    ///
    /// Consuming rather than `&mut`, which is the whole of the guarantee. A
    /// collected process identifier is free for the kernel to hand to somebody
    /// else at once, so every operation that would address it has to be
    /// unreachable from here on — and the way to make an operation unreachable
    /// is to take away the handle it is spelled on, not to write a rule about
    /// the order in which the handle may be used. There is no reaped-leader
    /// type because a reaped leader has nothing anyone may ask it.
    ///
    /// A stream is taken before this, not after: the child that holds it is
    /// consumed here.
    ///
    /// # Errors
    ///
    /// Whatever `wait(2)` refused with.
    pub fn reap(mut self) -> io::Result<ExitStatus> {
        // The one deliberate call to `Child::wait` in GIWRI, and the reason the
        // accessors above are narrow: reaching it requires having given up the
        // leader. (The drop glue below makes the same call, for the leader
        // nobody reached this with.)
        let collected = self.child.wait();
        // Recorded whatever the wait answered, including a refusal. The only
        // refusal `wait(2)` has to give here is `ECHILD` — the child is already
        // collected — and a group derived from a collected identifier is the
        // one thing the drop glue must never signal.
        self.collected = true;
        collected
    }
}

/// Ends the group and collects the child, for a leader nobody collected.
///
/// The correct path pays nothing for this: [`GroupLeader::reap`] consumes the
/// handle, so by the time drop glue would run there is a collection to
/// remember and this returns at once.
///
/// The wait blocks, deliberately. What precedes it is `SIGKILL` to the whole
/// group, which is uncatchable, so the child is already dying when the wait
/// begins; the wait is the collection of a corpse rather than a supervision
/// loop, and its cost is the kernel's delivery latency. Collecting
/// non-blockingly would leave a zombie behind for the sake of avoiding a wait
/// that has nothing left to wait for.
impl Drop for GroupLeader {
    fn drop(&mut self) {
        if self.collected {
            return;
        }
        // Ending a group whose last member has already gone is not a failure —
        // `ProcessGroup::end` says so and means it here too. The child may have
        // exited on its own long before the handle was dropped; the wait then
        // collects the zombie it left, which is the other half of the leak.
        self.group().end();
        // justification: there is no caller left to tell. The handle is being
        // dropped, so the only refusal `wait(2)` can give — the child was
        // already collected — is the case this branch would not have been
        // reached in, and a panic in drop glue would abort a process that is
        // already unwinding.
        #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
        let _ = self.child.wait();
    }
}

/// A process group, named through the unreaped child that leads it.
///
/// The borrow is the mechanism and not a formality. GIWRI has already shipped a
/// `SIGKILL` addressed to a group derived from an identifier that had been
/// collected moments earlier, which the kernel was free to have handed to
/// somebody else; the fix was a rule about ordering, written in prose, that the
/// next caller would have had to read and honour. Here the rule is the borrow
/// checker's: [`Child::wait`] needs `&mut`, this holds `&`, and so the mistake
/// cannot be spelled.
///
/// ```
/// use std::process::{Command, Stdio};
///
/// let leader = giwri_threshold::process::start_leading_group(
///     Command::new("/bin/true").stdin(Stdio::null()),
/// )
/// .unwrap();
/// leader.group().end();
/// leader.reap().unwrap();
/// ```
///
/// Ending the group *after* collecting the child does not compile, which is the
/// defect made unspellable. Written as one sequence — the exact form #95 had to
/// fix by hand, and the form a pair of successive borrows would have accepted —
/// the group is asked for from a leader that no longer exists:
///
/// ```compile_fail
/// use std::process::{Command, Stdio};
///
/// let leader = giwri_threshold::process::start_leading_group(
///     Command::new("/bin/true").stdin(Stdio::null()),
/// )
/// .unwrap();
/// leader.reap().unwrap();
/// leader.group().end();
/// ```
///
/// And written as an interleaving — the group taken out first and held across
/// the collection — the collection is the thing refused, because it needs the
/// leader the outstanding group has borrowed:
///
/// ```compile_fail
/// use std::process::{Command, Stdio};
///
/// let leader = giwri_threshold::process::start_leading_group(
///     Command::new("/bin/true").stdin(Stdio::null()),
/// )
/// .unwrap();
/// let group = leader.group();
/// leader.reap().unwrap();
/// group.end();
/// ```
pub struct ProcessGroup<'unreaped>(&'unreaped Child);

impl ProcessGroup<'_> {
    /// Kills everything in the group.
    ///
    /// Addressed to the negated group identifier rather than to the child, so a
    /// payload that double-forked away from its parent is reached too.
    ///
    /// A group that has already ended is not reported: the race between
    /// deciding to end one and its last member leaving is ordinary, both orders
    /// have to be survivable, and there is no second thing a caller could try.
    pub fn end(&self) {
        let group = identifier(self.0);
        let _ = kill(Pid::from_raw(-group.as_raw()), Signal::SIGKILL);
    }
}

#[cfg(test)]
mod tests {
    use super::{BUSY_GRACE, GroupLeader, collect_output, start, start_leading_group};
    use nix::errno::Errno;
    use nix::sys::signal::kill;
    use nix::sys::wait::{Id, WaitPidFlag, waitid};
    use nix::unistd::{Pid, getpgid};
    use std::fs::{File, OpenOptions};
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A private copy of a real executable, and a writer holding it open.
    ///
    /// `ETXTBSY` is the kernel refusing to execute a file some process still
    /// has open for writing, so the fixture has to be a file this test owns
    /// rather than anything already installed on the host. A copy of an ELF
    /// binary is used rather than a script because the property under test is
    /// the kernel's own refusal on the image it is about to map, and a script
    /// adds an interpreter between the test and the thing it is asserting.
    fn held_open(scratch: &Path) -> (PathBuf, File) {
        let image = scratch.join("payload");
        std::fs::copy("/bin/true", &image).unwrap();
        std::fs::set_permissions(&image, std::fs::Permissions::from_mode(0o755)).unwrap();
        let writer = OpenOptions::new().write(true).open(&image).unwrap();
        (image, writer)
    }

    /// A command that inherits nothing and says nothing, so a test asserts on
    /// the start rather than on a stream.
    fn quiet(program: &Path) -> Command {
        let mut command = Command::new(program);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Releases the writer part-way through the wait, on a thread, so the start
    /// under test is the one racing it.
    fn release_after(writer: File, delay: Duration) {
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            drop(writer);
        });
    }

    #[test]
    fn a_busy_image_released_part_way_through_the_wait_starts_and_runs() {
        let scratch = tempfile::tempdir().unwrap();
        let (image, writer) = held_open(scratch.path());
        release_after(writer, Duration::from_millis(80));

        let mut child = start(&mut quiet(&image)).expect("the hold was released inside the budget");
        assert!(child.wait().unwrap().success());
    }

    #[test]
    fn an_image_held_open_for_the_whole_wait_is_refused_as_the_kernel_refused_it() {
        let scratch = tempfile::tempdir().unwrap();
        let (image, writer) = held_open(scratch.path());

        let began = Instant::now();
        let refusal = start(&mut quiet(&image)).expect_err("the writer never let go");
        let waited = began.elapsed();

        assert_eq!(
            refusal.kind(),
            ErrorKind::ExecutableFileBusy,
            "the errno the kernel gave, not a fault of this crate's invention"
        );
        assert!(
            waited >= BUSY_GRACE,
            "the whole budget was spent before giving up: {waited:?}"
        );
        drop(writer);
    }

    #[test]
    fn a_start_that_fails_for_another_reason_is_returned_at_once() {
        let scratch = tempfile::tempdir().unwrap();
        let absent = scratch.path().join("never-written");

        let began = Instant::now();
        let refusal = start(&mut quiet(&absent)).expect_err("there is no such file");
        let waited = began.elapsed();

        assert_eq!(refusal.kind(), ErrorKind::NotFound);
        assert!(
            waited < BUSY_GRACE / 4,
            "a fault that is not the busy race spends none of the budget: {waited:?}"
        );
    }

    #[test]
    fn collecting_output_waits_out_an_image_released_part_way_through() {
        let scratch = tempfile::tempdir().unwrap();
        let (image, writer) = held_open(scratch.path());
        release_after(writer, Duration::from_millis(80));

        let finished =
            collect_output(&mut quiet(&image)).expect("the hold was released inside the budget");
        assert!(finished.status.success());
    }

    #[test]
    fn collecting_output_refuses_an_image_held_open_for_the_whole_wait() {
        let scratch = tempfile::tempdir().unwrap();
        let (image, writer) = held_open(scratch.path());

        let began = Instant::now();
        let refusal = collect_output(&mut quiet(&image)).expect_err("the writer never let go");
        let waited = began.elapsed();

        assert_eq!(refusal.kind(), ErrorKind::ExecutableFileBusy);
        assert!(
            waited >= BUSY_GRACE,
            "the whole budget was spent: {waited:?}"
        );
        drop(writer);
    }

    #[test]
    fn collecting_output_returns_another_failure_at_once() {
        let scratch = tempfile::tempdir().unwrap();
        let absent = scratch.path().join("never-written");

        let began = Instant::now();
        let refusal = collect_output(&mut quiet(&absent)).expect_err("there is no such file");
        let waited = began.elapsed();

        assert_eq!(refusal.kind(), ErrorKind::NotFound);
        assert!(waited < BUSY_GRACE / 4, "none of the budget: {waited:?}");
    }

    /// A long-lived child this test ends itself, so leadership can be observed
    /// while the child is still running.
    fn dawdling() -> Command {
        let mut command = quiet(Path::new("/bin/sleep"));
        command.arg("30");
        command
    }

    fn identifier(leader: &GroupLeader) -> Pid {
        Pid::from_raw(i32::try_from(leader.pid()).unwrap())
    }

    #[test]
    fn a_child_asked_to_lead_its_own_group_does() {
        let leader = start_leading_group(&mut dawdling()).unwrap();
        let child = identifier(&leader);

        assert_eq!(
            getpgid(Some(child)).unwrap(),
            child,
            "a leader's group identifier is its own process identifier"
        );

        leader.group().end();
        leader.reap().unwrap();
    }

    #[test]
    fn a_child_not_asked_to_lead_stays_in_the_group_its_parent_is_in() {
        let mut child = start(&mut dawdling()).unwrap();
        let started = Pid::from_raw(i32::try_from(child.id()).unwrap());

        assert_eq!(
            getpgid(Some(started)).unwrap(),
            getpgid(None).unwrap(),
            "a caller that declines leadership must stay where its own \
             supervisor's signal can reach it"
        );

        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// Polls the non-reaping question to a decision, so the assertions below
    /// are about what it answered rather than about how quickly it answered.
    fn ended_within(leader: &GroupLeader, bound: Duration) -> bool {
        let deadline = Instant::now() + bound;
        // Folded into the answer rather than returned from inside the loop, so
        // the polling body is exercised in full however the race comes out. The
        // property under test is what this ends up holding, not which lines a
        // particular run happened to reach.
        let mut ended = false;
        while !ended && Instant::now() < deadline {
            ended = leader.has_ended();
            std::thread::sleep(Duration::from_millis(5));
        }
        ended
    }

    #[test]
    fn the_exit_question_answers_without_taking_the_identifier_away() {
        let mut command = quiet(Path::new("/bin/sleep"));
        command.arg("0.2");
        let leader = start_leading_group(&mut command).unwrap();
        let child = identifier(&leader);

        assert!(
            !leader.has_ended(),
            "it has not ended yet, and is not asked to"
        );
        assert!(
            ended_within(&leader, Duration::from_secs(5)),
            "a child that exits is reported as having exited"
        );
        assert!(
            kill(child, None).is_ok(),
            "and is still addressable afterwards, which is the whole point: a \
             reaped identifier is free for the kernel to hand to somebody else"
        );

        assert!(leader.reap().unwrap().success());
    }

    /// A payload that heartbeats into `beats` from a process it forked away
    /// from itself, so an assertion about the group is about a process that was
    /// demonstrably running rather than one that might never have started.
    fn heartbeating(beats: &Path) -> Command {
        let script = format!(
            "( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) & sleep 30",
            beats = beats.display()
        );
        let mut command = quiet(Path::new("/bin/sh"));
        command.arg("-c").arg(&script);
        command
    }

    /// How long a beat that was already in flight is given to land.
    ///
    /// Fifteen heartbeat intervals, which is generous, because being generous
    /// costs a fraction of a second and being stingy costs a flake.
    const SETTLING: Duration = Duration::from_millis(300);

    /// Reads the beat count once the payload has been given [`SETTLING`] to
    /// stop, then asserts that no further beat arrives in another such window.
    ///
    /// The baseline is deliberately read *after* termination rather than
    /// before it. A beat written between a pre-termination read and the
    /// kernel's delivery of the signal is one the payload was still entitled
    /// to write, and counting it as survival fails a correct implementation on
    /// timing alone. What no correct implementation may do is beat again once
    /// the group is gone, and that is what a settled baseline witnesses: an
    /// unterminated payload beats every 20ms, so a payload that survived
    /// cannot hold this assertion however the earlier race came out.
    fn beats_stop_dead(beats: &Path, why: &str) {
        std::thread::sleep(SETTLING);
        let settled = std::fs::read(beats).unwrap().len();
        std::thread::sleep(SETTLING);
        assert_eq!(std::fs::read(beats).unwrap().len(), settled, "{why}");
    }

    #[test]
    fn ending_a_group_reaches_a_descendant_the_child_forked_away() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        // The grandchild is the whole point: a payload that double-forks must
        // not outlive the end of the group its parent led.
        let leader = start_leading_group(&mut heartbeating(&beats)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            !std::fs::read(&beats).unwrap().is_empty(),
            "the grandchild must have been running, or this proves nothing"
        );

        leader.group().end();
        leader.reap().unwrap();

        beats_stop_dead(
            &beats,
            "heartbeats stop dead at the group's end and never resume",
        );
    }

    #[test]
    fn a_leader_dropped_without_being_collected_takes_its_payload_with_it() {
        let scratch = tempfile::tempdir().unwrap();
        let beats = scratch.path().join("beats");
        let leader = start_leading_group(&mut heartbeating(&beats)).unwrap();
        let child = identifier(&leader);
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            !std::fs::read(&beats).unwrap().is_empty(),
            "the payload must have been running, or this proves nothing"
        );

        // No collection: the handle simply goes, exactly as it does on a `?`
        // between the start and the wait, or on a panic between them. Nothing
        // in the type system required the caller to get any further than this.
        drop(leader);

        beats_stop_dead(
            &beats,
            "an uncollected leader still ends the group it led, so the payload \
             cannot outlive it and escape the caller's ceiling",
        );
        assert_eq!(
            waitid(
                Id::Pid(child),
                WaitPidFlag::WEXITED | WaitPidFlag::WNOHANG | WaitPidFlag::WNOWAIT
            )
            .expect_err("the child is nobody's to wait for any more"),
            Errno::ECHILD,
            "and the child was collected rather than left a zombie"
        );
    }

    #[test]
    fn a_stream_is_taken_once_and_is_gone_the_second_time() {
        let mut command = quiet(Path::new("/bin/sh"));
        command
            .arg("-c")
            .arg("read line; printf 'said %s' \"$line\"")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut leader = start_leading_group(&mut command).unwrap();

        let mut asking = leader.take_stdin().expect("standard input was piped");
        assert!(
            leader.take_stdin().is_none(),
            "a stream leaves the child once; a second taker gets nothing"
        );
        writeln!(asking, "so").unwrap();
        drop(asking);

        let mut hearing = leader.take_stdout().expect("standard output was piped");
        assert!(
            leader.take_stdout().is_none(),
            "and the same holds for the other direction"
        );

        // Read before the collection, because the collection consumes the
        // child — which is the ordering the accessors exist to make sayable.
        let mut said = String::new();
        hearing.read_to_string(&mut said).unwrap();
        assert_eq!(said, "said so");
        assert!(leader.reap().unwrap().success());
    }

    #[test]
    fn a_stream_that_was_never_piped_is_absent_rather_than_awaited() {
        let mut leader = start_leading_group(&mut quiet(Path::new("/bin/true"))).unwrap();

        assert!(
            leader.take_stdin().is_none() && leader.take_stdout().is_none(),
            "a child given no pipes has no streams to hand out"
        );
        assert!(leader.reap().unwrap().success());
    }

    #[test]
    fn ending_a_group_whose_only_member_has_already_exited_is_not_a_failure() {
        let leader = start_leading_group(&mut quiet(Path::new("/bin/true"))).unwrap();
        assert!(ended_within(&leader, Duration::from_secs(5)));

        // The race between deciding to end a group and its last member leaving
        // is ordinary, and both orders have to be survivable. Ending it twice
        // over is the same question asked twice.
        leader.group().end();
        leader.group().end();

        assert_eq!(
            leader.reap().unwrap().code(),
            Some(0),
            "the signal landed on a process that had already chosen its exit \
             status, and did not overwrite it"
        );
    }
}
