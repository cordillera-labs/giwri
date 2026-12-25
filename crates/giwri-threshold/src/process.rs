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
//! # And no name that only this process can read
//!
//! A held descriptor's `/proc/self/fd/<n>` is how GIWRI names an anchored
//! directory, and a started program resolves that text against its *own*
//! descriptor table. Every start here therefore refuses an argument or
//! environment value beneath `/proc/self` or `/proc/thread-self` before
//! anything is started ([`crate::process_relative`]), so a provider that
//! composes such a name into a command fails with that diagnosis instead of a
//! tool's own confused refusal. The working directory and the program path are
//! not examined: both are resolved before the image is replaced, in this
//! process's descriptor table. The exceptions are named —
//! [`start_payload`] and [`start_payload_leading_group`] — and are for a
//! payload's *authored* vector, where `/proc/self` means what its author wrote.
//!
//! # No raw child crosses out of here
//!
//! Both starts hand back a handle of this module's own — [`GroupMember`] from
//! [`start`], [`GroupLeader`] from [`start_leading_group`] — and never a
//! [`std::process::Child`]. That is not decoration. A `Child` carries `kill`,
//! `wait` and `try_wait`, which are a signal sent by somebody with no
//! supervision duty and two collections that free the identifier a later signal
//! might still be addressed to; handing one back from the function the boundary
//! lint recommends would give away, undiagnosed, both halves of the defect this
//! module exists to retire. Each handle instead names the operations its own
//! caller legitimately has, and the difference between the two handles is the
//! only difference between the two starts: a leader can name its group and a
//! member has none to name.
//!
//! # Running and collected are two states, not one state and a rule
//!
//! [`GroupLeader`] exists only while its child is running and uncollected.
//! Collecting the child is [`GroupLeader::reap`], which *consumes* the handle
//! and answers with an exit status: after it there is no leader, so there is
//! nothing left to ask for a group. The collected state is therefore not a
//! second type with a narrower set of methods but the absence of any handle at
//! all, which is the narrowest set there is.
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

use crate::process_relative::refuse_process_relative;
use nix::errno::Errno;
use nix::sys::signal::{Signal, kill};
use nix::sys::wait::{Id, WaitPidFlag, WaitStatus, waitid};
use nix::unistd::Pid;
use std::io;
use std::num::NonZeroI32;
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
/// lead one: a [`GroupMember`] has no `group`, where a [`GroupLeader`] does.
/// That is the whole difference between the two starts, and it is expressed in
/// the return type rather than in a warning.
///
/// # Why the group is inherited and not stated
///
/// This performs no process-group operation at all. Inheritance is what a fork
/// does on its own, so the child arrives in its caller's group without anything
/// being asked for, and a start that promises nothing about groups must
/// therefore ask for nothing.
///
/// Stating the caller's own group instead — `setpgid(0, getpgrp())` in the
/// child, which [`CommandExt::process_group`] arranges between the fork and the
/// exec — looks like a no-op and is not one. The child of an
/// `unshare(CLONE_NEWPID)` is PID 1 of a *new* PID namespace, in which its
/// parent's group identifier names nothing; `setpgid` refuses the move with
/// `EPERM` and the start fails before the image is ever reached. That is
/// precisely this function's principal caller: the sandbox helper's stage-1 →
/// stage-2 re-exec happens after the unshare, and stating the group there broke
/// every namespaced Waking on hosts where the isolation actually works.
///
/// The residue this once guarded against is handled where it arises instead.
/// [`Command`] is a builder and [`CommandExt::process_group`] is a setter with
/// no way to clear it, so a value that reached [`start_leading_group`] first
/// would hand a later `start` a group leader typed as something that cannot
/// name the group it leads. [`start_leading_group`] therefore *consumes* its
/// `Command`: the second start is a use of a moved value, refused by the
/// compiler, rather than a runtime surprise a group operation here has to paper
/// over.
///
/// [`CommandExt::process_group`]: std::os::unix::process::CommandExt::process_group
///
/// # Why this borrows where [`start_leading_group`] consumes
///
/// The asymmetry is the difference in what each start leaves behind. This one
/// leaves the `Command` exactly as it found it, so starting the same value
/// again — a retry, a probe and then the real run, a loop over attempts — is
/// meaningful and gets the same child every time. Consuming here would forbid
/// that for no invariant's sake. A leadership request, by contrast, cannot be
/// taken back off the value, so the value must not survive the call.
///
/// # Errors
///
/// Whatever the start itself refused with, unchanged — including the `ETXTBSY`
/// this waits out, once it has stopped being transient — and, before anything
/// is started, the refusal of an argument or environment value the started
/// program would resolve against its own `/proc/self`
/// ([`refuse_process_relative`]).
pub fn start(command: &mut Command) -> io::Result<GroupMember> {
    refuse_process_relative(command)?;
    start_payload(command)
}

/// [`start`], for a *payload*: a command whose argument vector and
/// environment were authored rather than composed by GIWRI.
///
/// Every other start refuses a `/proc/self` name among what it hands over,
/// because a name GIWRI composed from a held descriptor means nothing to the
/// program that reads it. An authored one is the opposite case: a Waking that
/// runs `cat /proc/self/status` means its own process, and that is what it
/// gets. So the refusal is skipped here, and only here — naming the verb is
/// the statement that what crosses is the author's, not the engine's.
///
/// # Errors
///
/// Whatever the start itself refused with, as [`start`].
pub fn start_payload(command: &mut Command) -> io::Result<GroupMember> {
    past_transient_busy(|| command.spawn()).map(|child| GroupMember { child })
}

/// A running child that leads no process group of its own.
///
/// What [`start`] hands back, and deliberately not a [`Child`]. A `Child` is
/// four operations, and two of them are the halves of the defect this crate
/// exists to retire: [`Child::kill`] is a `SIGKILL` addressed by a caller that
/// has no supervision duty attached to it, and [`Child::wait`] /
/// [`Child::try_wait`] collect the child, after which the kernel is free to
/// hand its identifier to somebody else. Handing back the whole type would hand
/// back both, with no diagnostic, from the very function the boundary lint
/// tells an author to reach for.
///
/// So the vocabulary is named rather than inherited, and it is the vocabulary a
/// caller of `start` actually has: the identifier, the standard input it piped,
/// and the collection. What it withholds is the signal — a member leads no group,
/// so there is nothing here a caller may end; ending is the business of whoever
/// owns the group this child was placed in, which is the caller's own
/// supervisor and not the caller.
///
/// # Why collecting is safe here and consuming there
///
/// [`GroupLeader::reap`] consumes its handle because the identifier it gives
/// up is a *group* identifier that a later `SIGKILL` would address. A member
/// leads no group, so no such signal can be derived from it, and collecting it
/// is the ordinary thing a parent does — the sandbox helper's first stage
/// waiting on its second is exactly that. [`Self::reap`] consumes all the same,
/// for the smaller reason that a collected identifier is a stale one and
/// nothing here should be able to read it afterwards.
///
/// A member that is never collected is simply detached, as a dropped [`Child`]
/// is. That is deliberate and is the difference from [`GroupLeader`]'s drop
/// glue: a member is in somebody else's group, and that somebody is the one
/// whose ceiling ends it. Ending it here would be this crate deciding a
/// question the module documentation says belongs to the caller.
#[derive(Debug)]
pub struct GroupMember {
    child: Child,
}

impl GroupMember {
    /// The child's own process identifier.
    ///
    /// Its group's identifier is not this and is not derivable from it, which
    /// is the point of the type: a member names itself and nothing wider.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Takes the child's standard input, if it was piped and not already taken.
    ///
    /// As [`GroupLeader::take_stdin`]: a stream is what a caller wants from a
    /// child handle, and a stream is all it gets.
    pub fn take_stdin(&mut self) -> Option<ChildStdin> {
        self.child.stdin.take()
    }

    /// Whether the child has ended — asked without collecting it, exactly as
    /// [`GroupLeader::has_ended`] asks, so a caller that must keep serving
    /// the child while it runs can tell when to stop.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        ended(&self.child)
    }

    /// Waits for the child and collects it.
    ///
    /// Consuming, so the identifier this gives up cannot be read back off a
    /// handle afterwards.
    ///
    /// # Errors
    ///
    /// Whatever `wait(2)` refused with.
    pub fn reap(mut self) -> io::Result<ExitStatus> {
        self.child.wait()
    }
}

/// Whether `child` has ended, asked with `WNOWAIT` so it stays collectable.
/// [`GroupLeader::has_ended`] states why this is not [`Child::try_wait`].
fn ended(child: &Child) -> bool {
    // `WEXITED` states which transition is being asked about, `WNOWAIT`
    // leaves it standing for the collection that follows, and `WNOHANG` is
    // what makes this a question rather than a wait.
    let flags = WaitPidFlag::WEXITED | WaitPidFlag::WNOWAIT | WaitPidFlag::WNOHANG;
    !matches!(
        waitid(Id::Pid(identifier(child)), flags),
        Ok(WaitStatus::StillAlive) | Err(Errno::EINTR)
    )
}

/// Starts `command` as the leader of a process group of its own.
///
/// A payload that double-forks would otherwise survive the end of the child it
/// was forked from. Leading its own group means the end can be addressed to the
/// negated group identifier and reach everything descended from that child that
/// stayed in its group — and, just as importantly, nothing else. A descendant
/// that calls `setsid` or `setpgid` leaves the group and is not reached;
/// `docs/execution-sandbox-isolation.md` records that as an unenforced
/// dimension of the unsandboxed backend, and as the reason the namespace
/// backend ends a Waking by `kill(-1)` from its own PID 1 instead. Leadership is asked for here rather
/// than assumed, because whether a group is the right unit is the caller's
/// judgement: `docs/execution-sandbox-isolation.md` records that GIWRI's two
/// sandbox backends end a Waking by different mechanisms on purpose.
///
/// # Why this consumes its `Command`
///
/// [`Command`] is a builder and [`CommandExt::process_group`] is a setter with
/// no way to clear it, so the leadership this asks for outlives the call and is
/// carried by that value into every later start from it. A value started again
/// through [`start`] would hand back a group leader typed as a [`GroupMember`]
/// — a child leading a group nothing can name, and so beyond the reach of the
/// supervisor whose signal was the only thing that could end it.
///
/// Taking the `Command` by value makes that unspellable rather than corrected
/// after the fact: the second start is a use of a moved value. It is the same
/// discipline as [`GroupLeader::reap`], which consumes for the same reason —
/// what the call leaves behind would be read as something it no longer is.
///
/// ```compile_fail
/// use std::process::{Command, Stdio};
///
/// let mut command = Command::new("/bin/true");
/// command.stdin(Stdio::null());
/// let leader = giwri_threshold::process::start_leading_group(command).unwrap();
/// // The leadership asked for above is still set on `command`, so this start
/// // would produce a second group leader typed as a member. It does not
/// // compile: `command` was moved.
/// let member = giwri_threshold::process::start(&mut command).unwrap();
/// ```
///
/// [`CommandExt::process_group`]: std::os::unix::process::CommandExt::process_group
///
/// # Errors
///
/// As [`start`], including its refusal of a `/proc/self` name.
pub fn start_leading_group(command: Command) -> io::Result<GroupLeader> {
    refuse_process_relative(&command)?;
    start_payload_leading_group(command)
}

/// [`start_leading_group`], for a payload whose argument vector and
/// environment were authored: the one leading start that does not refuse a
/// `/proc/self` name, for the reason [`start_payload`] gives.
///
/// # Errors
///
/// As [`start_payload`].
pub fn start_payload_leading_group(mut command: Command) -> io::Result<GroupLeader> {
    // Requested on the command rather than arranged after the fact: setting the
    // group between the fork and the exec is the only placement with no window
    // in which the child is running and not yet where it belongs.
    //
    // The request outlives the call, because `Command` is a builder and nothing
    // clears the setting — which is why the value does not outlive the call.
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
/// # What the caller owes, because this cannot bound it
///
/// The absence of a bound here is deliberate, and it is the boundary between
/// this crate and its callers rather than an omission. A byte cap and a
/// wall-clock deadline are both statements about how much work is worth doing,
/// and how much a Waking's work is worth is the engine's question — the module
/// header says as much: a caller keeps every decision about *when* and
/// *whether*, and this crate owns only *how*. A cap chosen here would be this
/// crate legislating a policy for callers it cannot see.
///
/// Two obligations follow, and they are the caller's:
///
/// - Standard input should be [`Stdio::null`](std::process::Stdio::null)
///   unless the caller genuinely means an interactive child. Inherited, a child
///   that prompts blocks this call forever, and there is no handle with which
///   to abandon it.
/// - The output is read to end of file into memory, so the caller is choosing
///   to hold whatever the child writes. Use this for a child whose answer is
///   bounded by its own nature — a revision, a status — and reach for
///   [`start_leading_group`] when the volume or the duration is the child's to
///   decide, since that hands back a handle a ceiling can act on.
///
/// # Errors
///
/// As [`start`] — including its refusal of a `/proc/self` name — and whatever
/// reading the child's streams refused with.
pub fn collect_output(command: &mut Command) -> io::Result<Output> {
    refuse_process_relative(command)?;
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
///
/// Zero is refused on the same line and for a sharper reason. [`i32::MAX`]
/// fails safe: the signal lands nowhere. Zero fails destructively, because
/// negating it yields zero and `kill(2)` reads that as *every process in the
/// caller's own group* — GIWRI would `SIGKILL` itself, and `end`'s deliberate
/// discard of the result means nothing would record that it had. Both
/// invariants are held where the identifier is built, so the negation in `end`
/// can only ever be applied to a number that names a real group.
fn identifier(child: &Child) -> Pid {
    let raw = i32::try_from(child.id())
        .ok()
        .and_then(NonZeroI32::new)
        .expect("a started child has a positive identifier, bounded far below `i32::MAX`");
    Pid::from_raw(raw.get())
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
    /// # A refusal is not automatically "not yet"
    ///
    /// `waitid(2)` has three refusals and only one of them means ask again.
    /// `EINTR` is a signal arriving mid-call, which is transient by
    /// definition, so it answers "not yet" and the caller's own deadline
    /// remains the thing that ends its loop. `EINVAL` cannot arise here: the
    /// flags are constants of this function and the identifier is a running
    /// child's.
    ///
    /// `ECHILD` is the one that must not be read as "not yet", and reading it
    /// that way was the earlier shape's mistake. It is *permanent*: an ancestor
    /// leaving `SIGCHLD` at `SIG_IGN`, or installing a handler with
    /// `SA_NOCLDWAIT`, makes the kernel auto-reap children, and both
    /// dispositions survive `fork` and `exec` into anything embedding this
    /// crate. Under it the child has ended *and its identifier has already been
    /// freed for reuse* — precisely the hazard the `WNOWAIT` design exists to
    /// prevent — while the answer "not yet" would spin a supervision loop to
    /// its full ceiling, record a clean exit as a timeout, and then signal a
    /// group the identifier may no longer name. So `ECHILD` is read as ended.
    /// [`Self::reap`] will then refuse with `ECHILD` in its turn, which is the
    /// truthful report of an end whose status nobody can recover.
    ///
    /// Both halves of that are witnessed rather than argued, in
    /// `tests/auto_reaped_children.rs`: a run of this test binary under a shell
    /// that has ignored `SIGCHLD` sees `has_ended` become true and the
    /// collection after it refuse. The witness needs its own process, because
    /// the disposition it turns on is process-wide, and it needs no `unsafe`,
    /// because an ignored disposition is inherited across `exec` — which is the
    /// same inheritance the paragraph above rests on.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        ended(&self.child)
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
/// let mut command = Command::new("/bin/true");
/// command.stdin(Stdio::null());
/// let leader = giwri_threshold::process::start_leading_group(command).unwrap();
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
/// let mut command = Command::new("/bin/true");
/// command.stdin(Stdio::null());
/// let leader = giwri_threshold::process::start_leading_group(command).unwrap();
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
/// let mut command = Command::new("/bin/true");
/// command.stdin(Stdio::null());
/// let leader = giwri_threshold::process::start_leading_group(command).unwrap();
/// let group = leader.group();
/// leader.reap().unwrap();
/// group.end();
/// ```
pub struct ProcessGroup<'unreaped>(&'unreaped Child);

impl ProcessGroup<'_> {
    /// Requests graceful termination of every process in the group.
    ///
    /// This sends `SIGTERM` to the negated group identifier, so descendants a
    /// child forked away from its parent receive the request too. The caller
    /// keeps the group borrow — and therefore its unreaped leader — across any
    /// grace period, then may use [`Self::end`] as the forced-kill step. A
    /// group that has already ended is not reported: an ending race is
    /// ordinary, and the caller decides how to classify it.
    pub fn terminate(&self) {
        let group = identifier(self.0);
        let _ = kill(Pid::from_raw(-group.as_raw()), Signal::SIGTERM);
    }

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
    use super::{
        BUSY_GRACE, GroupLeader, GroupMember, collect_output, start, start_leading_group,
        start_payload, start_payload_leading_group,
    };
    use nix::errno::Errno;
    use nix::sys::signal::{Signal, kill};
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
    /// adds an interpreter between the test and the thing it is asserting. It
    /// is the shell, which ends at once on empty input, and not `true`: where
    /// coreutils is one binary answering to many names, a renamed `true` fails.
    fn held_open(scratch: &Path) -> (PathBuf, File) {
        let image = scratch.join("payload");
        std::fs::copy("/bin/sh", &image).unwrap();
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

        let child = start(&mut quiet(&image)).expect("the hold was released inside the budget");
        assert!(child.reap().unwrap().success());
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
            waited < BUSY_GRACE,
            "a fault that is not the busy race is not waited out: {waited:?}"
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

        assert_eq!(
            refusal.kind(),
            ErrorKind::NotFound,
            "and the wait-out is not entered: {waited:?}"
        );
        assert!(waited < BUSY_GRACE, "not waited out: {waited:?}");
    }

    /// A command that, run, would tell whether `/proc/self/fd/<n>` — a
    /// descriptor this process holds open — means anything to the child.
    fn resolving_this_process_s_descriptor(held: &File) -> (Command, String) {
        use std::os::fd::AsRawFd as _;
        let name = format!("/proc/self/fd/{}", held.as_raw_fd());
        let mut command = quiet(Path::new("/bin/sh"));
        command.args(["-c", "test -e \"$1\"", "sh", &name]);
        (command, name)
    }

    /// Every start GIWRI composes refuses a name the started program would
    /// resolve against its own descriptor table, before anything is started —
    /// in an argument or in an environment value — and says which one.
    #[test]
    fn every_composed_start_refuses_a_name_only_this_process_can_resolve() {
        let held = File::open("/").unwrap();
        let (mut argued, name) = resolving_this_process_s_descriptor(&held);
        let (leading, _) = resolving_this_process_s_descriptor(&held);
        let mut environed = quiet(Path::new("/bin/true"));
        environed.env("HELD", format!("{name}/held"));

        for refusal in [
            start(&mut argued).map(drop),
            start_leading_group(leading).map(drop),
            collect_output(&mut environed).map(drop),
        ] {
            let refusal = refusal.expect_err("refused before anything was started");
            assert_eq!(refusal.kind(), ErrorKind::InvalidInput);
            assert!(refusal.to_string().contains(&name), "{refusal}");
        }
    }

    /// A payload's vector is authored, and `/proc/self` there means the
    /// payload's own process: the payload starts take it as written. The child
    /// shows why the composed starts cannot — the descriptor this process
    /// holds is nothing to it.
    #[test]
    fn a_payload_start_hands_an_authored_name_through_as_written() {
        let held = File::open("/").unwrap();
        let (mut member, _) = resolving_this_process_s_descriptor(&held);
        let (leader, _) = resolving_this_process_s_descriptor(&held);

        assert!(
            !start_payload(&mut member)
                .unwrap()
                .reap()
                .unwrap()
                .success(),
            "the child resolves the name against its own descriptor table, where it is nothing"
        );
        assert!(
            !start_payload_leading_group(leader)
                .unwrap()
                .reap()
                .unwrap()
                .success()
        );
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
        let leader = start_leading_group(dawdling()).unwrap();
        let child = identifier(&leader);

        assert_eq!(
            getpgid(Some(child)).unwrap(),
            child,
            "a leader's group identifier is its own process identifier"
        );

        leader.group().end();
        leader.reap().unwrap();
    }

    fn member_identifier(member: &GroupMember) -> Pid {
        Pid::from_raw(i32::try_from(member.pid()).unwrap())
    }

    /// Ends a member the way its own supervisor would, from outside.
    ///
    /// A [`GroupMember`] offers no signal, deliberately: it leads no group, and
    /// ending it is the business of whoever owns the group it was placed in.
    /// Here that owner is the test process, so the test sends the signal
    /// itself — which is what the boundary crate's own code is allowed to do
    /// and what a caller outside it is not.
    fn ended_from_outside(member: GroupMember) {
        kill(member_identifier(&member), Signal::SIGKILL).unwrap();
        member.reap().unwrap();
    }

    #[test]
    fn a_member_says_when_it_has_ended_and_is_still_collectable() {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 0.2; exit 4"])
            .stdin(std::process::Stdio::null());
        let member = start(&mut command).unwrap();
        assert!(!member.has_ended());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !member.has_ended() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(member.reap().unwrap().code(), Some(4));
    }

    #[test]
    fn a_child_not_asked_to_lead_stays_in_the_group_its_parent_is_in() {
        let member = start(&mut dawdling()).unwrap();

        assert_eq!(
            getpgid(Some(member_identifier(&member))).unwrap(),
            getpgid(None).unwrap(),
            "a caller that declines leadership must stay where its own \
             supervisor's signal can reach it"
        );

        ended_from_outside(member);
    }

    #[test]
    fn one_command_started_twice_yields_two_members_of_the_caller_s_group() {
        // The shape a retry, a probe-then-run, or a loop over attempts has, and
        // the reason `start` borrows where `start_leading_group` consumes: this
        // start leaves nothing on the value, so starting it again is meaningful
        // and means the same thing. The start that *does* leave something —
        // leadership, which no setter can clear — takes the value away instead,
        // and the `compile_fail` example on `start_leading_group` witnesses that
        // the pair cannot be spelled in the other order.
        let mut command = dawdling();
        let first = start(&mut command).unwrap();
        let second = start(&mut command).unwrap();

        let ours = getpgid(None).unwrap();
        assert_eq!(
            (
                getpgid(Some(member_identifier(&first))).unwrap(),
                getpgid(Some(member_identifier(&second))).unwrap()
            ),
            (ours, ours),
            "neither start asks for a group, so both children stay where their \
             caller's own supervisor's signal can reach them"
        );

        ended_from_outside(first);
        ended_from_outside(second);
    }

    #[test]
    fn a_member_hands_out_its_stream_once_and_is_collected_by_name() {
        let mut command = quiet(Path::new("/bin/sh"));
        command
            .arg("-c")
            .arg("read line; exit 3")
            .stdin(Stdio::piped());
        let mut member = start(&mut command).unwrap();

        let mut asking = member.take_stdin().expect("standard input was piped");
        assert!(
            member.take_stdin().is_none(),
            "a stream leaves the child once; a second taker gets nothing"
        );
        writeln!(asking, "so").unwrap();
        drop(asking);

        assert_eq!(
            member.reap().unwrap().code(),
            Some(3),
            "collecting a member is the ordinary thing its parent does, and it \
             answers with the status the child chose"
        );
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
        // Two seconds rather than a fifth of one. The assertion below is that
        // the child has *not* ended yet, and on a host running several
        // instrumented builds at once a fifth of a second is a scheduling
        // hiccup — the flake would be a red gate on an unchanged, correct
        // implementation. Being generous costs a fraction of a second here too.
        let mut command = quiet(Path::new("/bin/sleep"));
        command.arg("2");
        let leader = start_leading_group(command).unwrap();
        let child = identifier(&leader);

        assert!(
            !leader.has_ended(),
            "it has not ended yet, and is not asked to"
        );
        assert!(
            ended_within(&leader, Duration::from_secs(30)),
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
        let mut command = quiet(Path::new("/bin/sh"));
        // The path is a positional argument rather than spliced into the
        // program text: `$TMPDIR` is where it comes from, and a directory whose
        // name contains a space would otherwise redirect into the wrong file
        // and leave the group assertion below asserting about a file nobody
        // writes.
        command
            .arg("-c")
            .arg("( while : ; do printf x >> \"$1\" ; sleep 0.02 ; done ) & sleep 30")
            .arg("sh")
            .arg(beats);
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
        let leader = start_leading_group(heartbeating(&beats)).unwrap();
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
        let leader = start_leading_group(heartbeating(&beats)).unwrap();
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
        let mut leader = start_leading_group(command).unwrap();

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
        let mut leader = start_leading_group(quiet(Path::new("/bin/true"))).unwrap();

        assert!(
            leader.take_stdin().is_none() && leader.take_stdout().is_none(),
            "a child given no pipes has no streams to hand out"
        );
        assert!(leader.reap().unwrap().success());
    }

    #[test]
    fn ending_a_group_whose_only_member_has_already_exited_is_not_a_failure() {
        let leader = start_leading_group(quiet(Path::new("/bin/true"))).unwrap();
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

/// The compiled half of `raw_process_syscall_outside_threshold`.
///
/// The lint recognizes a raw lifecycle syscall by the definition-path string of
/// the resolved callee, and its ui fixtures resolve `nix` from the pinned
/// nightly's sysroot rather than from this workspace's pin. So the fixtures
/// cannot notice a `nix` release that *moves* one of those definitions: the
/// rule would stop matching production code and every fixture would go on
/// passing.
///
/// This module is what notices. It imports the same paths — from the one file
/// that lists them, which the lint expands into its match — against the `nix`
/// this workspace actually builds. There is nothing to run and nothing to
/// assert: a path that moved or was withdrawn does not resolve, and the failure
/// is the compilation, naming the path.
#[cfg(test)]
mod every_named_syscall_still_resolves {
    // The imports exist to be resolved, not used, which is what
    // `unused_imports` is for the rest of the time.
    #![allow(unused_imports)]

    macro_rules! giwri_process_lifecycle_syscalls {
        ($($group:ident { $($krate:ident $(:: $segment:ident)+ ),+ $(,)? })+) => {
            $($( use $krate $(:: $segment)+ as _; )+)+
        };
    }

    include!("../../../lints/process-lifecycle-syscalls.rs");
}
