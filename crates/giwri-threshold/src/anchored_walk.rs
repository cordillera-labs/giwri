//! The one descriptor-anchored filesystem walk both boundary crossings use.
//!
//! Every crossing between GIWRI's immutable state and an external mutable
//! filesystem — Capture inward, Publish outward — has to answer the same two
//! questions about a path: *what is there now*, and *may I put something there*.
//! Asking those questions of a **path** is asking them of a name the kernel
//! resolves afresh every time, so the answer describes whatever the name meant
//! at that instant and the action describes whatever it means at the next one.
//! Between the two, a concurrent writer may replace any component of the path
//! with a symbolic link and send the action somewhere the answer never
//! described.
//!
//! This module asks them of a **descriptor** instead. An anchor is a directory
//! the walk holds open; every name is resolved against it by exactly one
//! component with `openat(O_NOFOLLOW | O_DIRECTORY)`; and the descriptor a
//! descent produced is the same descriptor the creation writes through. Nothing
//! is ever re-resolved, so there is no window between the inspection and the
//! use for a swapped component to open. A component that turns into a symbolic
//! link after it was descended still refers to the directory that was
//! descended, because the walk is holding it.
//!
//! # The three properties the callers depend on
//!
//! **A symbolic link is never followed, at any depth.** Descent is
//! `O_NOFOLLOW`, so a link component refuses with `ELOOP` rather than
//! redirecting. Reads are `O_NOFOLLOW` for the same reason: a link's content is
//! its target bytes, read with [`Directory::read_symlink`], and never the bytes
//! of whatever it names.
//!
//! **A node is classified and consumed through one descriptor.** Resolving a
//! name to decide what it is and resolving it again to read it are two
//! resolutions, and between them the name can come to mean a *different node of
//! the same kind* — which no kind check would catch. So the readers do not take
//! a classification as input: [`Directory::read_file`] opens the name once and
//! answers with the regular-file check, the owner-execute bit, and the bytes
//! all taken from that one descriptor, and [`Directory::read_symlink`] opens
//! the link itself with `O_PATH` and reads its target from that descriptor. An
//! earlier [`Directory::inspect`] chooses which reader to call; it never
//! decides what gets recorded, and a node replaced after it refuses at the
//! reader rather than contributing half of a record.
//!
//! **Creation is exclusive.** `mkdirat`, `openat(O_CREAT | O_EXCL)`, and
//! `symlinkat` are refusals rather than overwrites when something is already
//! there. The one tolerated collision is a directory where a directory was
//! wanted, which is coexistence and is reported as [`Created::AlreadyPresent`]
//! rather than claimed as a creation.
//!
//! **A mode lands on the file that was created.** [`Directory::create_file`]
//! applies its mode with `fchmod` on the descriptor the exclusive open
//! returned, so a link swapped in at that name after the creation and before
//! the mode cannot receive it. A path-based `chmod` there is exactly the
//! check-then-use seam this module exists to close.
//!
//! # What this module does not decide
//!
//! It has no opinion about which paths a caller may touch, what a collision
//! means, or what gets recorded. It classifies, descends, and creates; every
//! policy question belongs to its caller — the Capture and Publish walks in
//! `giwri-engine` are the two that exist today — which is why one primitive
//! can serve both directions without either one's semantics leaking into the
//! other.
//!
//! There is no exception to that. The one policy this module used to carry —
//! at which depths a walk refuses GIWRI's engine-reserved names — stayed
//! behind in `giwri-engine` when the mechanism moved here, because it knows
//! what `.giwri` means to a project and this crate must know nothing of the
//! kind.
//!
//! # Where it does not build
//!
//! The module is gated `#[cfg(target_os = "linux")]`, as this crate's other
//! module is, and there is no non-Linux story for any of it: `openat`,
//! `openat2` and `RENAME_EXCHANGE` are Linux's.
//!
//! The gate is deliberately *broader* than the true constraint, which is
//! linux-gnu rather than Linux. [`Directory::exchange_within`] calls
//! `renameat2`, which `nix` itself gates on
//! `all(target_os = "linux", target_env = "gnu")`, so a musl build would fail
//! to resolve that one call however this module were gated. Gating the method
//! alone would make a musl build possible for everything else, and nothing in
//! this workspace builds musl; inventing a configuration nobody has asked for
//! is the worse trade. The residual is stated here so the next reader of a
//! musl build failure finds the answer beside the cause rather than in a
//! dependency's own `cfg`.

use nix::dir::Dir;
use nix::fcntl::{AT_FDCWD, Flock, FlockArg, OFlag, RenameFlags, openat, readlinkat, renameat2};
use nix::sys::stat::{FileStat, Mode, SFlag, fchmod, fstat, fstatat, mkdirat};
use nix::unistd::{Gid, UnlinkatFlags, Whence, fchownat, lseek, symlinkat, unlinkat};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd, AsRawFd as _, BorrowedFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The flags every descent shares: a directory, opened for reading, never
/// through a link, and never inherited across an exec.
const DESCEND: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_DIRECTORY)
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_CLOEXEC);

/// What stood at a path when the walk looked at it.
///
/// One vocabulary serves every caller, because a pre-state, a collision's
/// occupant, and a Capture entry's kind are the same observation asked at
/// different paths. The distinctions are exactly the ones a boundary crossing
/// decides on: whether a path is free, whether it is a directory that may be
/// added to, and — when it is neither — what is in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// Nothing is there.
    Absent,
    /// A directory.
    Directory,
    /// A regular file.
    File,
    /// A symbolic link, never followed.
    Symlink,
    /// Something else entirely — a socket, a fifo, a device node. A boundary
    /// crossing has no way to coexist with one and no authority to remove it.
    Other,
}

impl NodeState {
    /// The stable keyword this state records as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Directory => "directory",
            Self::File => "file",
            Self::Symlink => "symlink",
            Self::Other => "other",
        }
    }

    /// The state a completed `stat` describes.
    fn of(status: &FileStat) -> Self {
        let kind = SFlag::from_bits_truncate(status.st_mode) & SFlag::S_IFMT;
        if kind == SFlag::S_IFDIR {
            Self::Directory
        } else if kind == SFlag::S_IFREG {
            Self::File
        } else if kind == SFlag::S_IFLNK {
            Self::Symlink
        } else {
            Self::Other
        }
    }
}

impl std::fmt::Display for NodeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What a tree beneath one held directory occupies on its filesystem.
///
/// Both halves are what the filesystem *charges*, which is the question a
/// footprint bound asks: an entry is any node at all, and the bytes are the
/// blocks each node holds (`st_blocks × 512`), so a sparse file counts for
/// what it wrote rather than the size it claims, and a hard link's blocks
/// count once however many names it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    bytes: u64,
    entries: u64,
}

impl Usage {
    /// `bytes` of allocated storage across `entries` nodes.
    #[must_use]
    pub const fn new(bytes: u64, entries: u64) -> Self {
        Self { bytes, entries }
    }

    /// The allocated bytes.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.bytes
    }

    /// The number of nodes.
    #[must_use]
    pub const fn entries(self) -> u64 {
        self.entries
    }

    /// Whether either half is past the same half of `ceiling`.
    #[must_use]
    pub const fn exceeds(self, ceiling: Self) -> bool {
        self.bytes > ceiling.bytes || self.entries > ceiling.entries
    }
}

/// What one walk of a tree could count, and whether it could count all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    usage: Usage,
    closed: Option<PathBuf>,
}

impl Measured {
    /// What was counted. A directory this process cannot read is counted as
    /// itself, and what it holds is not.
    #[must_use]
    pub const fn usage(&self) -> Usage {
        self.usage
    }

    /// The first path the walk was refused, relative to where it began, or
    /// `None` when everything it reached was counted.
    #[must_use]
    pub fn closed(&self) -> Option<&Path> {
        self.closed.as_deref()
    }
}

/// Kernel identity of one no-follow directory entry.
///
/// Callers use it to prove that a later destructive operation still
/// addresses the node they observed, never as durable filesystem evidence: it
/// is a within-operation guard, and nothing that outlives one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeIdentity {
    state: NodeState,
    device: u64,
    inode: u64,
    /// Status-change time, seconds and nanoseconds. A device and inode pair
    /// alone is not proof of sameness: a node removed and recreated in the
    /// window can be handed the freed inode straight back, and a guard
    /// trusting the pair would then delete a stranger's file as its own. The
    /// change time moves on every such recreation, so carrying it makes the
    /// reused-inode impostor distinguishable.
    ///
    /// Where it is consulted is the whole of its meaning, so it is stated
    /// exactly: [`NodeIdentity::same_leaf`] reads it, and
    /// [`NodeIdentity::same_object`] deliberately does not. A leaf — a file, a
    /// symbolic link, anything that is not a directory — has no legitimate
    /// reason for its change time to move underneath an operation that decided
    /// to remove it, so there the change time is admissible evidence and
    /// inode reuse is refused. A directory's does move, on every entry a walk
    /// adds or takes out of it, so a removal that empties a directory before
    /// unlinking it would refuse its own work if it read this field. Nothing
    /// else reads it: it is not durable evidence and it never leaves the
    /// crate.
    changed: (i64, i64),
}

impl NodeIdentity {
    /// Whether this names the same filesystem object: kind, device, and inode
    /// — deliberately not the change time.
    ///
    /// This is the predicate for a node whose own metadata is legitimately in
    /// motion while the operation runs. Two callers are in that position. A
    /// directory is the first: its change time moves whenever an entry inside
    /// it is added or removed, which is exactly what a removal walk does to
    /// the directories it is emptying and what an ordinary writer does to an
    /// ancestor an anchored chain is holding. A caller that itself moved the
    /// object between the two readings is the second: a rename moves the
    /// change time by definition, so requiring it to match there would be
    /// requiring the caller not to have done what it just did. Sameness of the
    /// *object* is the guard in both, not absence of modification.
    ///
    /// It is deliberately the weaker of the two: everywhere the two readings
    /// straddle no move of the caller's own, the change time is evidence and
    /// should be spent, so a caller that can afford the stronger predicate
    /// asks [`Self::same_leaf`] instead.
    #[must_use]
    pub fn same_object(&self, other: &Self) -> bool {
        self.state == other.state && self.device == other.device && self.inode == other.inode
    }

    /// The same question asked of a leaf, where the change time is evidence.
    ///
    /// A file or a symbolic link that is still the node that was observed has
    /// the change time it was observed with; one that was unlinked and
    /// recreated at the same name does not, however the allocator happened to
    /// hand the freed inode straight back. Same-tick inode reuse is not
    /// hypothetical — it is the ordinary result of a remove-and-recreate — so
    /// a destructive confirmation on a leaf asks this and not
    /// [`Self::same_object`].
    #[must_use]
    pub fn same_leaf(&self, other: &Self) -> bool {
        self.same_object(other) && self.changed == other.changed
    }

    /// Whether this identity names the object `held` — a device and inode pair
    /// read from a descriptor rather than from a name.
    ///
    /// The pairing is what makes it worth having. A caller comparing against a
    /// pair it read from an *open descriptor* is comparing against an inode
    /// that cannot be recycled underneath it, because a descriptor keeps its
    /// inode alive through an unlink. So the weaker of the two predicates is
    /// the complete one there, and the change time this deliberately does not
    /// read would have been evidence of nothing: the object is held, and being
    /// held is the whole proof.
    ///
    /// The kind is not compared because a descriptor that answered is a
    /// directory already, and a device and inode name one object on one
    /// filesystem whatever a second reading calls it.
    #[must_use]
    pub const fn names_object(&self, held: (u64, u64)) -> bool {
        self.device == held.0 && self.inode == held.1
    }

    /// The predicate a destructive confirmation should use for *this* node.
    ///
    /// The kind decides it, and the kind is part of the recorded identity, so
    /// no caller has to remember the rule: a directory is confirmed as an
    /// object, because emptying it is what moves its change time, and
    /// everything else is confirmed as a leaf.
    #[must_use]
    pub fn still_the_same(&self, other: &Self) -> bool {
        if self.state == NodeState::Directory {
            self.same_object(other)
        } else {
            self.same_leaf(other)
        }
    }
}

/// The owner-execute bit, the only mode information a tree record carries.
const OWNER_EXECUTE: u32 = 0o100;

/// The access state a directory this crate creates lands with, independent of
/// the process umask. `docs/portable-tree-and-effect-semantics.md` states it,
/// and [`Directory::create_directory`] applies it.
const FRESH_DIRECTORY_MODE: u32 = 0o755;

/// Every access bit a node carries, the three permission triads and the three
/// set-user/set-group/sticky bits above them. The whole of what a chmod says
/// and the whole of what a mode read reports, kept apart from the kind bits
/// `stat` returns in the same word.
pub const ACCESS_BITS: u32 = 0o7777;

/// The access state one node stands under: the bits it carries and the
/// identity those bits speak about.
///
/// Read together, by [`Directory::access_state`], because a boundary crossing
/// that replaces a node owes both — the bits, which §2.4 has it reapply, and
/// the owner and group, which it has no authority to change and therefore has
/// to be able to refuse over.
#[derive(Debug, Clone, Copy)]
pub struct AccessState {
    /// The access bits, masked to [`ACCESS_BITS`].
    pub bits: u32,
    /// The user the node belongs to.
    pub owner: u32,
    /// The group it belongs to.
    pub group: u32,
}

/// How far a creation got before the operating system refused it.
///
/// Safe Publish never rolls back, so what it records has to distinguish a path
/// it never touched from one it brought into existence and could not finish.
/// Both leaves and directories answer it: `mkdirat` returns no descriptor, so a
/// directory's mode is applied after the name already exists, and every refusal
/// from that point on is a refusal with a destination standing behind it.
#[derive(Debug)]
pub enum NodeCreation {
    /// Nothing was created; the path is exactly as it was found.
    Refused(io::Error),
    /// The node exists, and its content, its mode, or the proof that it is the
    /// one this walk made did not land.
    Incomplete(io::Error),
}

impl NodeCreation {
    /// The operating system's own refusal.
    #[must_use]
    pub const fn error(&self) -> &io::Error {
        match self {
            Self::Refused(error) | Self::Incomplete(error) => error,
        }
    }

    /// Whether the path exists because of this attempt.
    #[must_use]
    pub const fn created(&self) -> bool {
        matches!(self, Self::Incomplete(_))
    }
}

impl std::fmt::Display for NodeCreation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error().fmt(f)
    }
}

impl std::error::Error for NodeCreation {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.error())
    }
}

/// Whether a directory creation brought the directory into existence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Created {
    /// This walk created it.
    Fresh,
    /// A directory was already there, and coexistence is not creation.
    AlreadyPresent,
}

// What a test does to a name between its `mkdirat` and the descent that proves
// what that `mkdirat` made.
//
// The window it opens is exactly the one `Directory::create_directory` closes,
// and it cannot be opened from outside this process: a concurrent writer fast
// enough to win that race by chance is not something a test can arrange, so the
// race is arranged here instead. Test-only, and there is no production path
// that reads it.
#[cfg(test)]
pub(crate) type Tamper = std::cell::RefCell<Option<Box<dyn Fn(&Directory, &OsStr)>>>;

#[cfg(test)]
thread_local! {
    pub(crate) static AFTER_MKDIR: Tamper = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Runs between a removal walk reading an entry's identity and descending
    /// into it, which is the window a directory can be swapped in through.
    pub(crate) static BEFORE_DESCENT: Tamper = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Whether to answer the whole-path resolver as a kernel that has none.
    ///
    /// `openat2` arrived in Linux 5.6 and its absence is a real path this code
    /// takes on a real host — one older than that, or a seccomp policy that
    /// refuses the syscall — but no host this suite runs on can be made into
    /// that host. So the *answer* is substituted rather than the syscall, at
    /// the one point that reads it, which is the same shape the exchange
    /// protocol uses for a filesystem with no `RENAME_EXCHANGE`.
    pub(crate) static WITHOUT_OPENAT2: std::cell::Cell<bool> = const {
        std::cell::Cell::new(false)
    };

    /// Runs between the whole-path resolution and the component descent, which
    /// is the window the two answers straddle and the only way to make them
    /// disagree.
    pub(crate) static BETWEEN_RESOLUTIONS: std::cell::RefCell<Option<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Runs before a usage walk inspects each listed entry and again before
    /// it descends into one, which are the windows a running writer's own
    /// deletions land in.
    pub(crate) static BEFORE_USAGE_ENTRY: std::cell::RefCell<Option<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs whatever a test installed for the window before a usage inspection.
#[cfg(test)]
fn tamper_before_usage_entry() {
    BEFORE_USAGE_ENTRY.with(|slot| {
        if let Some(tamper) = slot.borrow().as_ref() {
            tamper();
        }
    });
}

/// Lets a report continue past a directory that is closed to this process,
/// and past nothing else.
fn pass_over_closed(error: io::Error) -> io::Result<()> {
    if error.kind() == io::ErrorKind::PermissionDenied {
        return Ok(());
    }
    Err(error)
}

/// `name` beneath the directories `trail` descends through.
fn path_beneath(trail: &[OsString], name: &OsStr) -> PathBuf {
    trail
        .iter()
        .map(OsString::as_os_str)
        .chain([name])
        .collect()
}

/// Runs whatever a test installed for the window between the two resolutions.
#[cfg(test)]
fn tamper_between_resolutions() {
    BETWEEN_RESOLUTIONS.with(|slot| {
        if let Some(tamper) = slot.borrow().as_ref() {
            tamper();
        }
    });
}

/// Runs whatever a test installed for the window above.
#[cfg(test)]
fn tamper_after_mkdir(within: &Directory, name: &OsStr) {
    AFTER_MKDIR.with(|slot| {
        if let Some(tamper) = slot.borrow().as_ref() {
            tamper(within, name);
        }
    });
}

/// Runs whatever a test installed for the window before a removal descent.
#[cfg(test)]
fn tamper_before_descent(within: &Directory, name: &OsStr) {
    BEFORE_DESCENT.with(|slot| {
        if let Some(tamper) = slot.borrow().as_ref() {
            tamper(within, name);
        }
    });
}

/// Whether an errno says the operation itself is absent rather than that it was
/// refused.
///
/// A kernel too old for the operation answers `ENOSYS`; one whose filesystem
/// driver does not implement it answers `EINVAL` or `EOPNOTSUPP`. None of the
/// three says anything about the names that were passed, which is what makes
/// them an answer about the *operation* and not a refusal of the request.
fn absent_operation(errno: nix::errno::Errno) -> bool {
    matches!(
        errno,
        nix::errno::Errno::EINVAL | nix::errno::Errno::ENOSYS | nix::errno::Errno::EOPNOTSUPP
    )
}

/// Whether a filesystem performed the atomic exchange it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exchanged {
    /// The two names swapped what they refer to.
    Performed,
    /// This kernel or this filesystem has no such operation, and nothing
    /// happened. The caller falls back and reports that it did.
    Unsupported,
}

/// One directory the walk holds, and the only thing it resolves names against.
///
/// A `Directory` is a capability rather than a location: it cannot be
/// redirected, it names no path, and every operation on it is one component
/// deep. Descending produces another `Directory`, so a walk is a chain of held
/// capabilities from the anchor down, and the deepest one is what creation
/// writes through.
pub struct Directory {
    held: OwnedFd,
}

/// A node of any kind, held open so that its inode cannot be recycled.
///
/// Taken by [`Directory::hold`] across a window in which the node's name may be
/// taken from it. Its whole value is the guarantee the open descriptor carries:
/// whatever else arrives at that name, it cannot be *this* object, and cannot
/// wear this object's inode number while the hold lasts.
#[derive(Debug)]
pub struct HeldNode {
    _held: OwnedFd,
    identity: (u64, u64),
}

impl HeldNode {
    /// The device and inode this descriptor holds.
    ///
    /// Read once, when the hold was taken, because that is the moment the pair
    /// starts being guaranteed: the descriptor is what keeps the inode from
    /// being recycled, so reading it again later could only produce the same
    /// answer or a refusal that means nothing. Asking at construction leaves
    /// callers with one failure to handle instead of two.
    #[must_use]
    pub const fn identity(&self) -> (u64, u64) {
        self.identity
    }
}

/// A directory reached from an anchor through a chain of held descriptors.
///
/// Before every operation the chain is checked from its anchor: a component
/// that no longer names the directory originally descended is a refusal.  The
/// operation itself still uses the held final descriptor, so a check can never
/// race into a replacement tree.
#[derive(Debug, Clone)]
pub struct AnchoredDirectory {
    directories: Vec<Arc<Directory>>,
    components: Vec<(OsString, NodeIdentity)>,
}

impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Directory(held descriptor)")
    }
}

impl Directory {
    /// The process working directory, opened once and then held.
    ///
    /// A relative path has always been resolved against the working directory,
    /// and this is still that anchor — but it is resolved *once*, at the moment
    /// the walk starts, and every name below it is resolved against the
    /// descriptor that resolution produced. The alternative, naming `AT_FDCWD`
    /// and letting each syscall re-read the process working directory, would
    /// make the anchor itself the one component of the walk that is re-resolved
    /// on every operation: a `chdir` anywhere in the process — or a rename of a
    /// directory above the old one — would silently move the boundary crossing
    /// after its pre-flight had already inspected somewhere else. That is the
    /// exact check-then-use seam this module exists to close, so the anchor is
    /// closed the same way every other component is.
    ///
    /// Evidence paths are unaffected: a relative destination is still recorded
    /// verbatim as the caller wrote it, because holding the anchor changes what
    /// the names resolve against and not what they are.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the working directory cannot
    /// be opened — it has been removed, or its permissions do not admit it.
    pub fn current() -> io::Result<Self> {
        Self::open(Path::new("."))
    }

    /// The filesystem root, which is what an absolute path is resolved against.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when `/` cannot be opened.
    pub fn filesystem_root() -> io::Result<Self> {
        Self::open(Path::new("/"))
    }

    /// Opens `path` as an anchor.
    ///
    /// The anchor itself is resolved by the kernel in the ordinary way, because
    /// it is the location the caller named — a project root reached through a
    /// symbolic link is still that project's root. Everything *below* an anchor
    /// is descended one no-follow component at a time.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when `path` is not an openable
    /// directory.
    pub fn open(path: &Path) -> io::Result<Self> {
        let fd = openat(
            AT_FDCWD,
            path,
            OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        Ok(Self { held: fd })
    }

    fn fd(&self) -> BorrowedFd<'_> {
        self.held.as_fd()
    }

    /// The kernel's own name for this very descriptor, for handing to something
    /// that takes a pathname and nothing else.
    ///
    /// Some interfaces cannot be given a descriptor at all — an external program
    /// that takes a directory argument is the standing example — and handing one
    /// the *pathname the anchor was opened by* re-resolves it, which is the
    /// whole seam this module exists to close: the program would look up the
    /// name afresh, and a rename in between makes it read somewhere else.
    ///
    /// `/proc/self/fd/<n>` is not a second name for that lookup. Resolving it is
    /// the kernel handing back the object the descriptor already holds, so a
    /// `chdir` through it is `fchdir` written as a path — nothing about it can
    /// be renamed out from under the caller, because there is no directory entry
    /// in it to rename.
    ///
    /// `self` is what makes it safe to hand out: the name is only meaningful
    /// while this descriptor is open, and the borrow says so. A child process is
    /// the intended consumer, and it reads the name after `fork` and before
    /// `exec` — the descriptor is inherited across the first and `FD_CLOEXEC`
    /// only acts on the second, so the name still resolves at the moment the
    /// child uses it however the descriptor is flagged.
    ///
    /// After `exec` it means nothing of the kind. `/proc/self` is resolved
    /// against the *reading* process's descriptor table, so a program that
    /// reads this name — from an argument, a request, a file — resolves it
    /// against whatever that program has open at the same number: usually
    /// nothing, sometimes a pipe, never this directory. A name that will be
    /// read by another program is [`Self::exported_path`]'s, not this.
    #[must_use]
    pub fn descriptor_path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.held.as_raw_fd()))
    }

    /// An ordinary absolute pathname that resolves, now, to this very
    /// directory — for handing to a separately executed program, which
    /// [`Self::descriptor_path`] cannot be handed to.
    ///
    /// The name is the kernel's own current name for the held descriptor, so
    /// it is not the spelling anything was opened by and cannot have been
    /// redirected before this was asked: it is where the held directory *is*.
    /// It is then confirmed by [`Self::still_names`], which refuses a directory
    /// that has been removed (the kernel names it with a ` (deleted)` suffix
    /// that resolves to nothing, or to a stranger) and one whose name was taken
    /// over between the two reads.
    ///
    /// That is the strongest a pathname can be, and it is weaker than a
    /// descriptor in exactly the way [`Self::still_names`] states: the program
    /// that receives it resolves it again, and a rename after this returns is
    /// not seen here. A crossing that can carry the descriptor itself should.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the read, and an
    /// `InvalidData` refusal when the kernel's name for the directory is not an
    /// absolute pathname that still resolves to it.
    pub fn exported_path(&self) -> io::Result<PathBuf> {
        let named = std::fs::read_link(self.descriptor_path())?;
        if named.is_absolute() && self.still_names(&named) {
            return Ok(named);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "the held directory is no longer reachable by the name the kernel gives it ({})",
                named.display()
            ),
        ))
    }

    /// What is at `name` inside this directory, without following a link there.
    ///
    /// Absence is an answer rather than a refusal: a boundary crossing that
    /// creates what is not there needs *absent* to be a state it can act on.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the name exists in some
    /// sense but cannot be inspected.
    pub fn observe(&self, name: &OsStr) -> io::Result<NodeState> {
        match self.stat(name) {
            Ok(status) => Ok(NodeState::of(&status)),
            Err(nix::errno::Errno::ENOENT | nix::errno::Errno::ENOTDIR) => Ok(NodeState::Absent),
            Err(errno) => Err(errno.into()),
        }
    }

    /// The no-follow identity of `name`, or `None` when it is absent.
    ///
    /// # Errors
    ///
    /// Returns whatever the operating system refuses the `fstatat` with, other
    /// than the absence this answers with `None`.
    pub fn entry_identity(&self, name: &OsStr) -> io::Result<Option<NodeIdentity>> {
        match self.stat(name) {
            Ok(status) => Ok(Some(NodeIdentity {
                state: NodeState::of(&status),
                device: status.st_dev,
                inode: status.st_ino,
                changed: (status.st_ctime, status.st_ctime_nsec),
            })),
            Err(nix::errno::Errno::ENOENT | nix::errno::Errno::ENOTDIR) => Ok(None),
            Err(errno) => Err(errno.into()),
        }
    }

    /// What `name` is, for a caller that has just listed it and to whom its
    /// disappearance is a refusal rather than an answer.
    ///
    /// A Capture walk is in exactly that position: an entry the directory
    /// listing named and the `stat` cannot find has been removed underneath the
    /// walk, and preserving a tree that silently lacks it would name a project
    /// state that never existed.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal, absence included.
    /// The answer is the kind alone. The owner-execute bit — the only mode
    /// information a canonical tree record carries — deliberately does *not*
    /// travel with it: carrying it here would invite a caller to record a mode
    /// taken from this resolution beside bytes taken from a later one, which is
    /// the very two-resolution seam this module closes. [`Directory::read_file`]
    /// answers with the bit and the bytes from one descriptor instead.
    pub fn inspect(&self, name: &OsStr) -> io::Result<NodeState> {
        Ok(NodeState::of(&self.stat(name)?))
    }

    fn stat(&self, name: &OsStr) -> nix::Result<FileStat> {
        fstatat(self.fd(), name, nix::fcntl::AtFlags::AT_SYMLINK_NOFOLLOW)
    }

    /// What this directory itself is.
    ///
    /// Always a directory in practice — nothing else opens with `O_DIRECTORY` —
    /// but a caller whose destination *is* its anchor (publishing to `/`, say)
    /// still needs the pre-state stated in the same vocabulary as every other
    /// node's.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the held descriptor cannot
    /// be inspected.
    pub fn observe_self(&self) -> io::Result<NodeState> {
        // Asked of the held descriptor itself. Every anchor is one, so there is
        // no name here to resolve and nothing for a concurrent rename to move.
        Ok(NodeState::of(&fstat(&self.held)?))
    }

    /// Descends into `name`, holding it open.
    ///
    /// # Errors
    ///
    /// Returns `ENOTDIR` when `name` is not a directory — which a symbolic
    /// link, however it resolves, is not — `ENOENT` when it is not there, and
    /// whatever else the operating system refuses with. Callers observe before
    /// they descend, so the two are told apart by [`Self::observe`] rather than
    /// by which refusal the open produced.
    pub fn descend(&self, name: &OsStr) -> io::Result<Self> {
        let fd = openat(self.fd(), name, DESCEND, Mode::empty())?;
        Ok(Self { held: fd })
    }

    /// Creates `name` as a directory, tolerating one that is already a
    /// directory.
    ///
    /// A fresh directory is chmod-ed to [`FRESH_DIRECTORY_MODE`] through its own
    /// descriptor, for the two reasons [`Self::create_file`] does the same. The
    /// mode `mkdirat` is given is masked by whatever umask the process inherited
    /// from whoever started it, and `docs/portable-tree-and-effect-semantics.md`
    /// states the published mode as a fact about GIWRI rather than about the
    /// caller's shell — a Publish that lands 0700 directories under one operator
    /// and 0755 under another has made the tree's meaning depend on process
    /// state no tree records.
    ///
    /// `mkdirat` returns no descriptor, so unlike every other creation here the
    /// mode cannot simply be applied to what the creating call handed back:
    /// there has to be a second lookup of the same name, and a second lookup is
    /// a second chance for the name to mean something else. So the descended
    /// descriptor is *proved* to be a plausible fresh creation — on this
    /// directory's own filesystem, owned by this process, and empty — before it
    /// is chmod-ed. A directory that fails that proof is not chmod-ed at all:
    /// the creation is reported incomplete, with the destination standing, and
    /// nothing this walk cannot identify receives a mode from it.
    ///
    /// The already-present branch is deliberately left alone: §2.4 gives GIWRI
    /// authority over the bits its flags speak to, and a tree records no flag
    /// about a directory at all, so a directory the destination already held
    /// keeps the access state its owner gave it.
    ///
    /// # Errors
    ///
    /// Returns [`NodeCreation::Refused`] when nothing was brought into
    /// existence — `EEXIST` for anything that is not a directory already there,
    /// a symbolic link to a directory included, because a link is not the
    /// directory it names — and [`NodeCreation::Incomplete`] when `mkdirat`
    /// succeeded and the walk could not then descend, prove, or chmod what it
    /// made.
    pub fn create_directory(&self, name: &OsStr) -> Result<Created, NodeCreation> {
        match mkdirat(self.fd(), name, Mode::from_bits_truncate(0o777)) {
            Ok(()) => self
                .settle_fresh_directory(name)
                .map(|()| Created::Fresh)
                .map_err(NodeCreation::Incomplete),
            Err(nix::errno::Errno::EEXIST) => {
                match self.observe(name).map_err(NodeCreation::Refused)? {
                    NodeState::Directory => Ok(Created::AlreadyPresent),
                    _ => Err(NodeCreation::Refused(nix::errno::Errno::EEXIST.into())),
                }
            }
            Err(errno) => Err(NodeCreation::Refused(errno.into())),
        }
    }

    /// Gives the directory `mkdirat` has just made its stated mode, through a
    /// descriptor proved to be that directory.
    ///
    /// The proof is deliberately not an identity comparison: `mkdirat` reports
    /// no identity to compare against, so there is nothing to have recorded.
    /// What can be established is that the descended directory is *consistent
    /// with* having just been made here and by this process, and inconsistent
    /// with an arbitrary directory a racer swapped in: it lives on this
    /// directory's own filesystem, this process owns it, and it holds nothing.
    /// A racer that can satisfy all three has handed us a directory
    /// indistinguishable from the one we made, on our own filesystem, that it
    /// created as us — which is the same-user adversary
    /// `docs/boundary-summon-semantics.md` states is outside the model.
    fn settle_fresh_directory(&self, name: &OsStr) -> io::Result<()> {
        #[cfg(test)]
        tamper_after_mkdir(self, name);
        let fresh = self.descend(name)?;
        if !self.made_this(&fresh)? {
            return Err(io::Error::other(format!(
                "the directory just created at '{}' is not the one standing there a moment \
                 later, so it was given no mode and left exactly as it is",
                name.to_string_lossy()
            )));
        }
        fchmod(&fresh.held, Mode::from_bits_truncate(FRESH_DIRECTORY_MODE))?;
        Ok(())
    }

    /// Whether `fresh` is consistent with having just been made inside this
    /// directory by this process.
    ///
    /// Three questions, each of which a directory this walk made answers and an
    /// arbitrary one need not: it is on this directory's own filesystem, this
    /// process owns it, and it holds nothing at all.
    fn made_this(&self, fresh: &Self) -> io::Result<bool> {
        let here = fstat(self.fd())?;
        let made = fstat(fresh.fd())?;
        let ours = made.st_uid == nix::unistd::geteuid().as_raw();
        let same_filesystem = made.st_dev == here.st_dev;
        let empty = fresh.entry_names()?.is_empty();
        Ok(ours && same_filesystem && empty)
    }

    /// Exchanges the nodes at `a` and `b` in one operation.
    ///
    /// The two names swap what they refer to atomically: there is no instant in
    /// which either is empty, and no instant in which one of them refers to
    /// something a caller has not accounted for. That is what makes it the
    /// primitive an ownership proof can be built on — a name taken under a
    /// private one this way can be inspected at leisure, because the inspection
    /// no longer addresses a name anything else is racing for.
    ///
    /// `RENAME_EXCHANGE` arrived in Linux 3.15 and is implemented by ext4,
    /// btrfs, xfs, and tmpfs among others, but not by every filesystem a
    /// destination can live on. Absence is therefore an *answer* rather than an
    /// error: the kernel says `EINVAL`, `ENOSYS`, or `EOPNOTSUPP`, and this
    /// reports [`Exchanged::Unsupported`] so the caller can fall back to a
    /// weaker protocol and say honestly that it did. Probing by attempting the
    /// operation is the same shape the walk's `openat2` witness uses, and for
    /// the same reason: what a filesystem supports is not answerable from a
    /// version number.
    ///
    /// # Errors
    ///
    /// Returns `ENOENT` when either name is absent, and whatever else the
    /// operating system refuses with. Absence of the operation itself is not
    /// among them.
    pub fn exchange_within(&self, a: &OsStr, b: &OsStr) -> io::Result<Exchanged> {
        match renameat2(self.fd(), a, self.fd(), b, RenameFlags::RENAME_EXCHANGE) {
            Ok(()) => Ok(Exchanged::Performed),
            Err(errno) if absent_operation(errno) => Ok(Exchanged::Unsupported),
            Err(errno) => Err(errno.into()),
        }
    }

    /// Creates `name` as an ordinary file holding `bytes` at `mode`.
    ///
    /// The open is exclusive, so nothing already at `name` is ever truncated,
    /// and the mode is applied to the descriptor the open returned rather than
    /// to the name — so neither a process umask nor a link swapped in
    /// afterwards can change which file ends up carrying it.
    ///
    /// # Errors
    ///
    /// Returns [`NodeCreation::Refused`] when nothing was brought into
    /// existence — `EEXIST` when something is already there, and whatever else
    /// the operating system refuses the exclusive open with — and
    /// [`NodeCreation::Incomplete`] when the file exists but its bytes or its
    /// mode did not land. The distinction is what lets a caller record what it
    /// actually created rather than what it meant to.
    pub fn create_file(&self, name: &OsStr, bytes: &[u8], mode: u32) -> Result<(), NodeCreation> {
        let fd = openat(
            self.fd(),
            name,
            OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::from_bits_truncate(mode),
        )
        .map_err(io::Error::from)
        .map_err(NodeCreation::Refused)?;
        let mut file = File::from(fd);
        file.write_all(bytes).map_err(NodeCreation::Incomplete)?;
        fchmod(&file, Mode::from_bits_truncate(mode))
            .map_err(io::Error::from)
            .map_err(NodeCreation::Incomplete)?;
        Ok(())
    }

    /// Creates `name` as a symbolic link holding `target` verbatim.
    ///
    /// The target is never resolved, so a dangling or absolute link is created
    /// as the link it is rather than refused or rewritten.
    ///
    /// # Errors
    ///
    /// Returns `EEXIST` when anything is already there — `symlinkat` is
    /// exclusive by definition — and whatever else the operating system
    /// refuses with.
    pub fn create_symlink(&self, name: &OsStr, target: &[u8]) -> io::Result<()> {
        symlinkat(OsStr::from_bytes(target), self.fd(), name)?;
        Ok(())
    }

    /// Reads `name` as a regular file, answering with its bytes *and* the only
    /// mode bit a tree record carries — both taken from one descriptor.
    ///
    /// This is the whole of the file arm of a Capture, and it is one call
    /// rather than a classification followed by a read for a reason. An earlier
    /// [`Directory::inspect`] answers about whatever `name` meant at that
    /// instant; a read that resolved `name` a second time would answer about
    /// whatever it means now. A concurrent writer that replaces one regular
    /// file with another between the two would then produce a record whose kind
    /// and owner-execute bit came from the first node and whose bytes came from
    /// the second — a tree entry describing a file that never existed.
    ///
    /// So the name is resolved exactly once. The descriptor that open returned
    /// is `fstat`ed for the regular-file check and for the execute bit, and is
    /// the same descriptor the bytes are read from. Whatever the answer
    /// describes is what the bytes came out of.
    ///
    /// The open is `O_NONBLOCK` because a FIFO swapped in at `name` would
    /// otherwise block until a writer appeared, turning a concurrent
    /// replacement into an indefinite hang instead of the refusal below. A
    /// regular file ignores `O_NONBLOCK`, so the ordinary read is unaffected.
    ///
    /// # Errors
    ///
    /// Returns `ELOOP` when `name` is a symbolic link, an `InvalidInput`
    /// refusal when the opened object is not a regular file, and whatever else
    /// the operating system refuses the open or the read with.
    pub fn read_file(&self, name: &OsStr) -> io::Result<(Vec<u8>, bool)> {
        let fd = openat(
            self.fd(),
            name,
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        let status = fstat(&fd)?;
        if SFlag::from_bits_truncate(status.st_mode) & SFlag::S_IFMT != SFlag::S_IFREG {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the opened object is not a regular file",
            ));
        }
        let executable = status.st_mode & OWNER_EXECUTE != 0;
        let mut bytes = Vec::new();
        File::from(fd).read_to_end(&mut bytes)?;
        Ok((bytes, executable))
    }

    /// Opens `name` for reading as a regular file, or answers `None` when what
    /// stands there is not one.
    ///
    /// The name is resolved once, without following a link, and the regular-file
    /// check is made on the descriptor that open returned, so the file handed
    /// back is the object the check described. Absence, a symbolic link, and any
    /// node that is not a regular file all answer `None` rather than refusing,
    /// because a caller holding a cache entry treats each of them the same way:
    /// as something it must replace. The file's bytes are not read here, and
    /// nothing is classified from a second resolution. `O_NONBLOCK` is set for
    /// the reason [`Self::read_file`] gives.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the open or of the `fstat`,
    /// other than the absence and link refusals answered with `None`.
    pub fn open_regular(&self, name: &OsStr) -> io::Result<Option<File>> {
        let fd = match openat(
            self.fd(),
            name,
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(nix::errno::Errno::ENOENT | nix::errno::Errno::ELOOP) => return Ok(None),
            Err(errno) => return Err(errno.into()),
        };
        let status = fstat(&fd)?;
        if SFlag::from_bits_truncate(status.st_mode) & SFlag::S_IFMT != SFlag::S_IFREG {
            return Ok(None);
        }
        Ok(Some(File::from(fd)))
    }

    /// The `(device, inode)` pair naming the directory this descriptor holds.
    ///
    /// Taken from the descriptor rather than from any pathname, so it names the
    /// directory itself: whatever a path may come to mean later, this is the
    /// object the walk is holding open.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the held descriptor cannot
    /// be `fstat`ed.
    pub fn identity(&self) -> io::Result<(u64, u64)> {
        let status = fstat(self.fd())?;
        Ok((status.st_dev, status.st_ino))
    }

    /// Holds `name` open as an object, whatever kind it is.
    ///
    /// The hold is the point, not the descriptor: an inode cannot be recycled
    /// while something has it open, so a device and inode pair read from this
    /// descriptor keeps meaning *this* node for as long as the hold lasts. The
    /// same pair read from a *name* means only what the name meant at the
    /// moment it was read, and an allocator hands a just-freed inode straight
    /// back — so a stranger created at that name after an unlink wears the
    /// number the observation recorded, and a comparison cannot tell them
    /// apart. [`NodeIdentity::names_object`] states the rule this satisfies.
    ///
    /// `O_PATH | O_NOFOLLOW` opens the object itself without following a link
    /// or opening what it names, so a hold may be taken of any kind and taking
    /// one grants no authority over the content.
    ///
    /// # Errors
    ///
    /// Returns `ENOENT` when nothing stands at `name`, and whatever else the
    /// operating system refuses the open or the `fstat` with.
    pub fn hold(&self, name: &OsStr) -> io::Result<HeldNode> {
        let held = openat(
            self.fd(),
            name,
            OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        let status = fstat(&held)?;
        Ok(HeldNode {
            _held: held,
            identity: (status.st_dev, status.st_ino),
        })
    }

    /// Whether `path` still resolves to the very directory this descriptor
    /// holds.
    ///
    /// A held descriptor cannot be redirected, but a *pathname* can: any
    /// component of it may be renamed or replaced, and every stage of an
    /// operation that resolves the same path again may therefore be looking at
    /// a different directory than the stage before it. Where a pathname must
    /// still be handed to something that only takes one — an external program,
    /// a store that opens its own files — this is what binds that stage back to
    /// the anchor: the path is stated to name this directory, or the operation
    /// refuses rather than describing two places as one.
    ///
    /// It is a point-in-time check and it says so: it closes the window between
    /// stages, not the instant inside a stage that resolves the path itself.
    /// A crossing that can hold the descriptor instead should hold it.
    ///
    /// # What device and inode do not prove
    ///
    /// The comparison is [`Self::identity`]'s pair and nothing more, so it is
    /// not proof of sameness: a filesystem is free to hand a freshly created
    /// directory the inode a removed one has just released, and a replacement
    /// that wins that reuse answers this check as the original. Nothing short of
    /// a stronger identity would close that, and the obvious candidate — the
    /// change time — is not one this can adopt. A directory's change time moves
    /// whenever an entry inside it is created or removed, which is *ordinary*
    /// activity in a project root somebody is working in, so folding it in would
    /// turn a rare adversarial substitution into a routine refusal of honest
    /// Captures. Trading a real false refusal for a theoretical false
    /// confirmation is a bad trade when the confirmation is not what the
    /// operation rests on.
    ///
    /// And it is not what the operation rests on. Every stage that reads or
    /// writes content resolves through the held descriptor, and the one stage
    /// that used to hand a pathname to an external program — Git provenance —
    /// now runs the program *inside* that descriptor instead
    /// ([`Self::descriptor_path`]). What is left for this to state is narrower
    /// and weaker on purpose: that the pathname a record is about to *name* as
    /// its root still means the directory the record describes. That is a claim
    /// about a name, it is defence in depth behind the descriptor rather than
    /// the binding itself, and an inode-reused replacement defeating it does not
    /// reach the content.
    #[must_use]
    pub fn still_names(&self, path: &Path) -> bool {
        let held = self.identity();
        let named = Self::open(path).and_then(|opened| opened.identity());
        matches!((held, named), (Ok(held), Ok(named)) if held == named)
    }

    /// Reads `name`'s link target, verbatim and unresolved, through a
    /// descriptor on the link itself.
    ///
    /// Held to the same one-resolution rule as [`Self::read_file`], and for the
    /// same reason: a `readlinkat` on the *name* would read whatever link is
    /// there now rather than the link the walk classified. `O_PATH | O_NOFOLLOW`
    /// opens the link as an object without following it or opening what it
    /// names, `fstat` on that descriptor confirms it really is one, and the
    /// target is read from that descriptor with an empty path — the kernel's
    /// documented way (Linux 2.6.39 and later) of saying *this very link*.
    ///
    /// # Errors
    ///
    /// Returns an `InvalidInput` refusal when the opened object is not a
    /// symbolic link, and the operating system's refusal when `name` cannot be
    /// opened or its target cannot be read.
    pub fn read_symlink(&self, name: &OsStr) -> io::Result<OsString> {
        let fd = openat(
            self.fd(),
            name,
            OFlag::O_PATH | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::empty(),
        )?;
        let status = fstat(&fd)?;
        if SFlag::from_bits_truncate(status.st_mode) & SFlag::S_IFMT != SFlag::S_IFLNK {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the opened object is not a symbolic link",
            ));
        }
        Ok(readlinkat(&fd, "")?)
    }

    /// The access state `name` currently carries, read without following a
    /// link.
    ///
    /// This is the *read* half of the read-merge-reapply
    /// `docs/portable-tree-and-effect-semantics.md` §2.4 requires of every
    /// mode that writes over an existing node: the host's declared access
    /// state has to be known before a replacement can preserve the parts of
    /// it GIWRI has no opinion about.
    ///
    /// The bits and the identity they speak about come from one `stat` and
    /// not from two. A mode preserved from one reading and an ownership
    /// checked against another describe two different moments, and a caller
    /// that acted on the pair would be acting on a node neither reading
    /// wholly saw.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when `name` cannot be stated.
    pub fn access_state(&self, name: &OsStr) -> io::Result<AccessState> {
        let status = self.stat(name)?;
        Ok(AccessState {
            bits: status.st_mode & ACCESS_BITS,
            owner: status.st_uid,
            group: status.st_gid,
        })
    }

    /// Gives `name` the group `group`, without following a link.
    ///
    /// The owning half is deliberately absent. A publisher may hand a node it
    /// owns to a group it belongs to, which is the whole of what preserving a
    /// replacement's group needs; handing a node to another *user* is an
    /// authority GIWRI has no business exercising and every boundary crossing
    /// refuses rather than reaches for.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal, `EPERM` for a group this
    /// process does not belong to among them.
    pub fn set_group(&self, name: &OsStr, group: u32) -> io::Result<()> {
        let group = Gid::from_raw(group);
        let flag = nix::fcntl::AtFlags::AT_SYMLINK_NOFOLLOW;
        Ok(fchownat(self.fd(), name, None, Some(group), flag)?)
    }

    /// Renames `from` to `to` inside this one directory.
    ///
    /// Both names are resolved against the held descriptor, so a rename is the
    /// same no-re-resolution statement every other operation here is.
    ///
    /// It is always `RENAME_NOREPLACE`, and there is deliberately no way to ask
    /// for anything else. A boundary crossing that renames over an occupied
    /// path destroys whatever was there without ever having looked at it, which
    /// is precisely the data loss the preservation law forbids — so the
    /// exclusivity is a property of the operation rather than a choice a caller
    /// makes and could forget to make.
    ///
    /// # Errors
    ///
    /// Returns `EEXIST` when `to` is occupied, `ENOENT` when `from` is not
    /// there, `EXDEV` when the two names somehow name different filesystems,
    /// and whatever else the operating system refuses with.
    pub fn rename_within(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        renameat2(
            self.fd(),
            from,
            self.fd(),
            to,
            RenameFlags::RENAME_NOREPLACE,
        )?;
        Ok(())
    }

    /// Removes `name`, as a directory when `directory` and as anything else
    /// otherwise.
    ///
    /// # Errors
    ///
    /// Returns `ENOTEMPTY` for a directory that still holds entries, `ENOENT`
    /// for a name that is already gone, and whatever else the operating system
    /// refuses with.
    pub fn remove(&self, name: &OsStr, directory: bool) -> io::Result<()> {
        let flag = if directory {
            UnlinkatFlags::RemoveDir
        } else {
            UnlinkatFlags::NoRemoveDir
        };
        unlinkat(self.fd(), name, flag)?;
        Ok(())
    }

    /// Every entry name in this directory, without `.` and `..`.
    ///
    /// The listing is taken through this directory's own descriptor, so it
    /// describes the directory the walk is holding rather than whatever the
    /// path that led here means now — and describes it as it stands when the
    /// listing is taken, not when the descriptor was opened, however long the
    /// anchor has been held. Order is the filesystem's and is never relied on:
    /// a caller that needs determinism sorts.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the directory cannot be
    /// listed.
    pub fn entry_names(&self) -> io::Result<Vec<OsString>> {
        // The listing is taken from a duplicate of the held descriptor rather
        // than by reopening `.` through it. Reopening would resolve a name —
        // needing search permission the directory may not grant — and would
        // reintroduce exactly the re-resolution this module exists to remove.
        //
        // The duplicate shares the held description's position, so the listing
        // seeks it to the start before reading rather than trusting wherever
        // an earlier reader left it. That seek is also what makes the listing
        // current on btrfs: since Linux 6.5 it bounds a directory read by the
        // last index recorded when the description was *opened*, and refreshes
        // that bound only on a seek to the start. Without it, an anchor opened
        // before entries were made beside it lists none of them — which is
        // exactly the order a project root is opened, read, and then walked in.
        let duplicate = self.held.try_clone()?;
        lseek(&duplicate, 0, Whence::SeekSet)?;
        let mut dir = Dir::from_fd(duplicate)?;
        let mut names = Vec::new();
        for entry in dir.iter() {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            names.push(OsString::from_vec(name.to_vec()));
        }
        Ok(names)
    }

    /// What the tree beneath this directory occupies, read no-follow, and
    /// read only until either half is past `ceiling`.
    ///
    /// Every node beneath — not this directory itself — is one entry, and its
    /// allocated blocks are its bytes. A symbolic link is a node of its own,
    /// charged its own blocks and never its target's: the walk descends with
    /// the same no-follow open as every other walk here, so a link cannot send
    /// it, or the count, anywhere else.
    ///
    /// The walk stops at the first node that takes either half past `ceiling`
    /// and answers with what it had counted by then. That is what bounds its
    /// cost by the ceiling rather than by whatever a writer made: a caller
    /// asking "is this within the bound?" learns "no" one node past it.
    ///
    /// It is iterative, holding one descriptor per level of the tree it is
    /// inside, so a deep tree costs descriptors rather than stack.
    ///
    /// A node removed between the listing and its inspection is skipped: a
    /// running writer deletes its own temporary files, and a node that is no
    /// longer there occupies nothing.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of a listing, an inspection, or
    /// a descent other than that absence or a permission refusal beneath this
    /// directory. What refused permission is passed over and named by
    /// [`Measured::closed`], because whatever it holds went uncounted.
    pub fn usage_within(&self, ceiling: Usage) -> io::Result<Measured> {
        let mut usage = Usage::default();
        let mut closed = None;
        // The names of the directories the walk is inside, below this one.
        let mut trail: Vec<OsString> = Vec::new();
        let mut linked = std::collections::HashSet::new();
        let mut pending = vec![(
            Self {
                held: self.held.try_clone()?,
            },
            self.entry_names()?.into_iter(),
        )];
        while let Some((directory, names)) = pending.last_mut() {
            let Some(name) = names.next() else {
                pending.pop();
                trail.pop();
                continue;
            };
            #[cfg(test)]
            tamper_before_usage_entry();
            let status = match directory.stat(&name) {
                Ok(status) => status,
                Err(nix::errno::Errno::ENOENT) => continue,
                Err(errno) => {
                    pass_over_closed(errno.into())?;
                    closed.get_or_insert_with(|| path_beneath(&trail, &name));
                    continue;
                }
            };
            let state = NodeState::of(&status);
            usage.entries = usage.entries.saturating_add(1);
            // A second name for a file already charged adds an entry and no
            // bytes. A directory cannot have a second name, so only files are
            // remembered.
            if state == NodeState::Directory
                || status.st_nlink <= 1
                || linked.insert((status.st_dev, status.st_ino))
            {
                let blocks = u64::try_from(status.st_blocks).unwrap_or(0);
                usage.bytes = usage.bytes.saturating_add(blocks.saturating_mul(512));
            }
            if usage.exceeds(ceiling) {
                return Ok(Measured { usage, closed });
            }
            if state != NodeState::Directory {
                continue;
            }
            #[cfg(test)]
            tamper_before_usage_entry();
            let child = match directory.descend(&name) {
                Ok(child) => child,
                // Gone, or replaced by something that is not a directory,
                // since it was inspected: it was counted as what it was.
                Err(error)
                    if matches!(
                        error.raw_os_error().map(nix::errno::Errno::from_raw),
                        Some(
                            nix::errno::Errno::ENOENT
                                | nix::errno::Errno::ENOTDIR
                                | nix::errno::Errno::ELOOP
                        )
                    ) =>
                {
                    continue;
                }
                Err(error) => {
                    pass_over_closed(error)?;
                    closed.get_or_insert_with(|| path_beneath(&trail, &name));
                    continue;
                }
            };
            let names = child.entry_names()?;
            pending.push((child, names.into_iter()));
            trail.push(name);
        }
        Ok(Measured { usage, closed })
    }

    /// Takes an exclusive advisory lock on this directory itself, or answers
    /// `None` at once when another open description of it holds one.
    ///
    /// The lock is `flock` on a duplicate of the held descriptor, so it lives
    /// as long as the returned guard, and a process that dies releases it with
    /// its descriptors — which is what makes "nobody holds it" mean "nobody
    /// alive is using it".
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the duplicate or the lock,
    /// other than the contention this answers with `None`.
    pub fn try_lock_exclusive(&self) -> io::Result<Option<Flock<File>>> {
        let duplicate = File::from(self.held.try_clone()?);
        match Flock::lock(duplicate, FlockArg::LockExclusiveNonblock) {
            Err((_, nix::errno::Errno::EWOULDBLOCK)) => Ok(None),
            attempt => taken(attempt).map(Some),
        }
    }

    /// Removes `name` and everything beneath it, proving every node before it
    /// is unlinked.
    ///
    /// # Why the recursion is not depth-bounded
    ///
    /// The recursion goes as deep as the tree nests, so a tree nested deeply
    /// enough would exhaust this thread's stack rather than refuse. That is
    /// accepted rather than overlooked: the only caller is `giwri-engine`'s
    /// runtime cache reclamation, which removes a cache tree the engine built
    /// itself beneath `.giwri`, under a name only this invocation knows. A
    /// depth that could reach the stack is a depth the engine wrote, and a
    /// bound imposed here would turn the engine's own materialization
    /// into an unremovable one — residue that could never be reclaimed, which
    /// is a worse failure than the one it would be guarding against. A caller
    /// that walked a tree somebody else composed would need that bound, and
    /// would be the reason to add it.
    fn remove_tree(&self, name: &OsStr) -> io::Result<()> {
        let identity = self.entry_identity(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "the entry disappeared before removal",
            )
        })?;
        if identity.state == NodeState::Directory {
            #[cfg(test)]
            tamper_before_descent(self, name);
            let child = self.descend(name)?;
            // Before anything below is destroyed, not after. `descend` is a
            // bare no-follow open: it proves the thing it opened is a
            // directory, never that it is the directory whose identity was
            // just read. Confirming only at the unlink below would contain the
            // *name* while the recursion had already emptied whatever had
            // taken it — a walk that refuses to remove a directory it has
            // nonetheless left empty. The question is asked of the descriptor
            // rather than of the name because the descriptor is the thing the
            // recursion will actually act through.
            child.confirmed_is(&identity)?;
            for child_name in child.entry_names()? {
                child.remove_tree(&child_name)?;
            }
        }
        self.confirmed_same(name, &identity)?;
        self.remove(name, identity.state == NodeState::Directory)
    }

    /// Refuses when this held directory is not the object `expected` describes.
    ///
    /// The descriptor counterpart to [`Self::confirmed_same`]. That one asks
    /// the question of a *name*, which is the right question before an unlink;
    /// this one asks it of the descriptor a descent just returned, which is the
    /// right question before a recursion. A directory is confirmed as an
    /// object — [`NodeIdentity::same_object`]'s rule — because a walk moves the
    /// change time of every directory it works in, its own included.
    fn confirmed_is(&self, expected: &NodeIdentity) -> io::Result<()> {
        if !expected.names_object(self.identity()?) {
            return Err(io::Error::other(
                "the entry changed identity before removal",
            ));
        }
        Ok(())
    }

    /// Refuses when `name` no longer names the object `expected` describes.
    ///
    /// The strength of the question is the node's own: a leaf must still carry
    /// the change time it was observed with, and a directory need only still
    /// be the same object, because the walk that is about to unlink it has
    /// just moved its change time itself. [`NodeIdentity::still_the_same`]
    /// holds that rule in one place so this call site cannot drift from the
    /// ones that ask it of an anchored chain.
    fn confirmed_same(&self, name: &OsStr, expected: &NodeIdentity) -> io::Result<()> {
        if !self
            .entry_identity(name)?
            .is_some_and(|current| current.still_the_same(expected))
        {
            return Err(io::Error::other(
                "the entry changed identity before removal",
            ));
        }
        Ok(())
    }
}

impl AnchoredDirectory {
    /// Opens the caller-named anchor once.  Components beneath it are always
    /// descended with no-follow descriptors.
    ///
    /// The anchor itself is resolved the ordinary way, for
    /// [`Directory::open`]'s reason: it is the location the caller named, and
    /// a project root reached through a symbolic link is still that project's
    /// root. A root the *engine* named rather than the caller is a different
    /// question, and [`Self::open_beneath`] answers it.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the anchor open.
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            directories: vec![Arc::new(Directory::open(path)?)],
            components: Vec::new(),
        })
    }

    /// Opens the directory `relative` names beneath the trusted root at
    /// `root`, descending every component of the remainder no-follow.
    ///
    /// The difference from [`Self::open`] is the whole point of having two.
    /// An anchor a caller named is the caller's own claim about where its
    /// storage is, and honouring a link there is honouring the claim. The
    /// remainder is nobody's claim: the caller composed it out of its own
    /// constants, no author wrote a character of it, and the only thing that
    /// may stand at any component of it is the directory the caller itself put
    /// there. That matters most where the operation is destructive. A caller
    /// that renames and then recursively removes what it finds beneath this
    /// anchor is the standing case, and every descriptor guard below it — the
    /// no-follow descents, the chain re-verification, the pre-removal identity
    /// confirmations — contains the operation within whatever directory the
    /// anchor opened. Containment within the *wrong* directory is not a guard
    /// at all, so the anchor is where the question has to be settled, and it
    /// has to be settled for every component rather than for the last one.
    ///
    /// The last one alone was the earlier reading, and it was not enough: a
    /// symbolic link standing at the first component redirects the remainder before
    /// the final component is ever reached, and every rename and removal that
    /// follows then runs inside a directory somebody else chose.
    ///
    /// So the resolution is asked two ways and both must agree.
    ///
    /// The primary is one `openat2` with `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`
    /// over the whole of `relative`: the kernel resolves every component in a
    /// single operation, refuses a symbolic link anywhere along it, and refuses
    /// to leave the tree beneath `root` at all. There is no window in it to
    /// race, because there is no intermediate result to race against.
    ///
    /// The primary cannot be the whole answer, because one descriptor is not a
    /// chain: everything this type does afterwards re-reads its components to
    /// prove that none of them was replaced while the operation ran, and a
    /// single opened leaf has nothing to re-read. So the components are also
    /// descended one at a time with `O_DIRECTORY | O_NOFOLLOW`, which is what
    /// builds that chain — and the leaf the descent arrives at must be the very
    /// object `openat2` opened, or the two resolutions saw different trees and
    /// neither is trusted.
    ///
    /// Where the kernel has no usable `openat2` — it arrived in Linux 5.6, and
    /// absence is read from `ENOSYS` the way the walk's own witness reads it —
    /// the descent stands alone. That is weaker only in atomicity: no component
    /// of it can follow a link either, and the chain re-verification catches a
    /// component swapped after the fact. It is not weaker in what it admits.
    ///
    /// # Errors
    ///
    /// Returns `InvalidInput` when `relative` is not a sequence of ordinary
    /// names — a composed remainder never contains `..`, a root, or a
    /// prefix, and one that appears to is a caller fault rather than a path to
    /// resolve — and otherwise whatever the operating system refuses the root
    /// open, the whole-path resolution, or a no-follow descent with.
    pub fn open_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
        Self::beneath(root, relative, false)
    }

    /// The same resolution, creating any component that is not there yet.
    ///
    /// Creation is `mkdirat` through the descriptor of the component above it,
    /// so a directory this brings into existence is created *inside* the held
    /// parent and not at a pathname something could have redirected. An
    /// `EEXIST` is the ordinary answer — another process got there first — and
    /// is followed by the same no-follow descent every present component gets,
    /// so a link raced into the name is refused rather than descended.
    ///
    /// # Errors
    ///
    /// As [`Self::open_beneath`], and additionally whatever the
    /// operating system refuses a component's creation with.
    pub fn create_beneath(root: &Path, relative: &Path) -> io::Result<Self> {
        Self::beneath(root, relative, true)
    }

    fn beneath(root: &Path, relative: &Path, creating: bool) -> io::Result<Self> {
        let names = ordinary_names(relative)?;
        if creating {
            // The claimed root is brought into existence the ordinary way,
            // because it is the caller's own claim about where its storage
            // goes and creating what a caller named is not this function's
            // question. What *is* its question begins one component later.
            std::fs::create_dir_all(root)?;
        }
        // The root is opened the ordinary way, for [`Self::open`]'s reason: it
        // is the location the caller named. Every component *of the engine's
        // own remainder* is what this function refuses to resolve that way.
        let mut anchored = Self::open(root)?;
        // Asked before anything is created, so that the whole-path answer is an
        // answer about the tree as it stood, and asked at all only when there
        // is a remainder to ask about: `openat2` on an empty relative path is
        // not the question.
        let witnessed = if creating || names.is_empty() {
            None
        } else {
            beneath_without_symlinks(anchored.last(), relative)?
        };
        #[cfg(test)]
        tamper_between_resolutions();
        for name in &names {
            // Deliberately `mkdirat` and not [`Directory::create_directory`].
            // That routine proves it *authored* what it made — same filesystem,
            // ours, and still empty when it descends — which is exactly right
            // for a publication placing a node nothing else may have touched,
            // and exactly wrong here. A directory this resolution creates
            // is shared by every process working beneath the same root: a
            // sibling that wins the `mkdirat` and starts writing into the
            // directory before this one descends has done nothing suspicious,
            // and refusing over a non-empty directory would make a shared
            // cache unusable under concurrency.
            //
            // What is still proved is the thing this function exists for: the
            // descent below is `O_DIRECTORY | O_NOFOLLOW` through the held
            // parent, so a symbolic link or a plain file raced into the name is
            // refused rather than followed, whoever put it there.
            let made = creating
                && match mkdirat(
                    anchored.last().fd(),
                    name.as_os_str(),
                    Mode::from_bits_truncate(0o777),
                ) {
                    Ok(()) => true,
                    Err(nix::errno::Errno::EEXIST) => false,
                    Err(errno) => return Err(errno.into()),
                };
            anchored = anchored.descend(name)?;
            if made {
                // Applied to the descriptor rather than to the name, so neither
                // the process umask nor anything swapped in afterwards decides
                // which directory ends up carrying it.
                let fresh = anchored.last();
                fchmod(&fresh.held, Mode::from_bits_truncate(FRESH_DIRECTORY_MODE))?;
            }
        }
        if let Some(witness) = witnessed
            && anchored.last().identity()? != witness
        {
            return Err(io::Error::other(
                "the anchored path resolved to one directory component by component and \
                 to another as a whole, so neither resolution is trusted",
            ));
        }
        Ok(anchored)
    }

    /// Descends one component while retaining every parent descriptor.
    ///
    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, the
    /// `NotFound` of an absent component, the `NotADirectory` of one that is
    /// not a directory, and the operating system's refusal of the descent.
    pub fn descend(&self, name: &OsStr) -> io::Result<Self> {
        self.verify()?;
        let parent = self.last();
        let identity = parent.entry_identity(name)?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "the directory component is absent")
        })?;
        if identity.state != NodeState::Directory {
            return Err(io::Error::new(
                io::ErrorKind::NotADirectory,
                "the component is not a directory",
            ));
        }
        let mut directories = self.directories.clone();
        directories.push(Arc::new(parent.descend(name)?));
        let mut components = self.components.clone();
        components.push((name.to_os_string(), identity));
        Ok(Self {
            directories,
            components,
        })
    }

    fn last(&self) -> &Directory {
        self.directories
            .last()
            .expect("an anchored directory has its anchor")
    }

    fn verify(&self) -> io::Result<()> {
        for (at, (name, identity)) in self.components.iter().enumerate() {
            if !self.directories[at]
                .entry_identity(name)?
                .is_some_and(|current| current.same_object(identity))
            {
                return Err(io::Error::other(
                    "an anchored directory component changed identity",
                ));
            }
        }
        Ok(())
    }

    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn entry_names(&self) -> io::Result<Vec<OsString>> {
        self.verify()?;
        self.last().entry_names()
    }

    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn inspect(&self, name: &OsStr) -> io::Result<NodeState> {
        self.verify()?;
        self.last().inspect(name)
    }

    /// The no-follow identity of `name`, or `None` when it is absent — asked
    /// of the held descriptor, after the chain above it has been re-verified.
    ///
    /// A caller that means to act destructively on `name` later reads this
    /// now and confirms it then: anchoring proves the ancestry, and only an
    /// identity proves the entry.
    ///
    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn entry_identity(&self, name: &OsStr) -> io::Result<Option<NodeIdentity>> {
        self.verify()?;
        self.last().entry_identity(name)
    }

    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn read_symlink(&self, name: &OsStr) -> io::Result<OsString> {
        self.verify()?;
        self.last().read_symlink(name)
    }

    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn modified_unix_millis(&self, name: &OsStr) -> io::Result<i64> {
        self.verify()?;
        let status = self.last().stat(name)?;
        unix_millis(status.st_mtime, status.st_mtime_nsec)
    }

    /// The held leaf descriptor, after the chain above it has been re-verified.
    ///
    /// For handing to something that operates on one directory and one name —
    /// the exchange-acquire protocol is the standing case, because its whole
    /// point is that every step of it addresses the *same* held directory. The
    /// verification is what makes handing it out safe: the caller receives a
    /// descriptor whose ancestry was proved an instant ago, and the descriptor
    /// itself cannot afterwards be redirected.
    ///
    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises.
    pub fn proven(&self) -> io::Result<&Directory> {
        self.verify()?;
        Ok(self.last())
    }

    /// [`Directory::exported_path`] of the held leaf, after the chain above it
    /// has been re-verified: the name a separately executed program can be
    /// handed for the directory this walk reached.
    ///
    /// # Errors
    ///
    /// As [`Self::proven`] and [`Directory::exported_path`].
    pub fn exported_path(&self) -> io::Result<PathBuf> {
        self.proven()?.exported_path()
    }

    /// An exclusive or shared advisory lock on `name` beneath this directory,
    /// created there if it is not there yet.
    ///
    /// Opened through the held descriptor, so the lock file is the one inside
    /// *this* directory and not whatever a pathname would resolve to now, and
    /// with `O_NOFOLLOW`, so a link standing at the name is refused rather than
    /// locked through.
    ///
    /// The lock is `flock`, which is advisory: it serializes the processes that
    /// ask for it and nothing else. What that is worth, and what it is not, is
    /// the caller's contract to state.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the open, and of the lock —
    /// the latter carrying whichever `errno` the wait was interrupted with.
    pub fn lock(&self, name: &OsStr, exclusive: bool) -> io::Result<Flock<File>> {
        self.verify()?;
        let fd = openat(
            self.last().fd(),
            name,
            OFlag::O_RDWR | OFlag::O_CREAT | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;
        let argument = if exclusive {
            FlockArg::LockExclusive
        } else {
            FlockArg::LockShared
        };
        taken(Flock::lock(File::from(fd), argument))
    }

    /// # Errors
    ///
    /// Returns the refusal a component that changed identity raises, and
    /// whatever the operating system refuses the question itself with.
    pub fn remove_tree(&self, name: &OsStr) -> io::Result<()> {
        self.verify()?;
        self.last().remove_tree(name)
    }
}

/// The components of a composed remainder, refused unless every one of them
/// is an ordinary name.
///
/// `..`, a root, and a prefix are the three ways a path can mean somewhere
/// other than beneath what it is resolved against, and none of them appears in
/// a remainder a caller builds out of its own constants. So one that
/// does is not a path to resolve carefully; it is a caller fault, and saying so
/// is more useful than resolving it. `.` is dropped rather than refused,
/// because `Path` produces it for spellings that mean exactly what they say.
fn ordinary_names(relative: &Path) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for component in relative.components() {
        match component {
            std::path::Component::Normal(name) => names.push(name.to_os_string()),
            std::path::Component::CurDir => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "an anchored remainder is a sequence of ordinary names",
                ));
            }
        }
    }
    Ok(names)
}

/// The `(device, inode)` of the directory `relative` names beneath `root`, when
/// this kernel can answer the whole question at once.
///
/// `RESOLVE_BENEATH` refuses a resolution that leaves the tree beneath `root`,
/// and `RESOLVE_NO_SYMLINKS` refuses one that passes through a symbolic link at
/// *any* component rather than only at the last. Together they are the whole of
/// what an anchored remainder is allowed to be, asked in one operation with no
/// intermediate state for a concurrent writer to act on.
///
/// `openat2` arrived in Linux 5.6. A kernel without it answers `ENOSYS`, and
/// that is an answer about the *operation* rather than about the path, so it
/// becomes `None` — no witness — and the caller's component walk stands alone.
/// Probing by attempting the call is the same shape the exchange protocol uses
/// for `RENAME_EXCHANGE`, and for the same reason: what a kernel implements is
/// not answerable from a version number.
///
/// # Errors
///
/// Returns the operating system's refusal of the resolution itself — including
/// the `ELOOP` and `EXDEV` that are the two flags doing their work — and
/// whatever the `fstat` of the opened directory refuses.
fn beneath_without_symlinks(root: &Directory, relative: &Path) -> io::Result<Option<(u64, u64)>> {
    use nix::fcntl::{OpenHow, ResolveFlag, openat2};

    let how = OpenHow::new()
        .flags(OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC)
        .resolve(ResolveFlag::RESOLVE_BENEATH | ResolveFlag::RESOLVE_NO_SYMLINKS);
    let resolved = openat2(root.fd(), relative, how);
    // Substituted *after* the call rather than instead of it, so that the
    // answer a kernel without the syscall gives is read by the same arm that
    // reads a real one's.
    #[cfg(test)]
    let resolved = if WITHOUT_OPENAT2.with(std::cell::Cell::get) {
        Err(nix::errno::Errno::ENOSYS)
    } else {
        resolved
    };
    match resolved {
        Ok(fd) => {
            let status = fstat(fd.as_fd())?;
            Ok(Some((status.st_dev, status.st_ino)))
        }
        Err(nix::errno::Errno::ENOSYS) => Ok(None),
        Err(errno) => Err(errno.into()),
    }
}

/// One advisory lock attempt, as this crate's own answer.
///
/// The platform wrapper hands back the file it was given alongside the refusal,
/// so that a caller can retry with it. Nothing here retries — a lock this
/// engine waits for is one it needs — so the file is dropped and the refusal is
/// all that survives.
///
/// A named function, and separate from the syscall, because the refusal is one
/// no test can provoke *through* the syscall: `flock` waiting on a lock is
/// refused only by a signal arriving mid-wait. Separated, the conversion is a
/// total function over both answers and is measured as one.
fn taken(attempt: Result<Flock<File>, (File, nix::errno::Errno)>) -> io::Result<Flock<File>> {
    match attempt {
        Ok(held) => Ok(held),
        Err((_, errno)) => Err(errno.into()),
    }
}

/// The instant `seconds` and `nanos` name, in unix milliseconds.
fn unix_millis(seconds: i64, nanos: i64) -> io::Result<i64> {
    i64::try_from(i128::from(seconds) * 1_000 + i128::from(nanos) / 1_000_000)
        .map_err(|_| io::Error::other("the timestamp is outside millisecond range"))
}

#[cfg(test)]
mod tests {
    use crate::anchored_walk::{
        ACCESS_BITS, AFTER_MKDIR, AnchoredDirectory, BEFORE_DESCENT, BEFORE_USAGE_ENTRY,
        BETWEEN_RESOLUTIONS, Created, Directory, Exchanged, NodeIdentity, NodeState, Usage,
        WITHOUT_OPENAT2, beneath_without_symlinks, taken,
    };
    use nix::errno::Errno;
    use nix::fcntl::{Flock, FlockArg};
    use nix::sys::stat::{Mode, mkdirat, umask};
    use std::ffi::OsStr;
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;
    use tempfile::TempDir;

    #[test]
    fn open_regular_answers_none_for_absent_linked_and_non_regular_names() {
        let workspace = tempfile::tempdir().expect("a workspace");
        let directory = Directory::open(workspace.path()).expect("an anchor");
        let outside = tempfile::tempdir().expect("an external file");
        let target = outside.path().join("target");
        fs::write(&target, b"outside").expect("an external target");
        std::os::unix::fs::symlink(&target, workspace.path().join("link"))
            .expect("a symbolic link");
        fs::create_dir(workspace.path().join("subdirectory")).expect("a directory");
        fs::write(workspace.path().join("file"), b"inside").expect("a regular file");

        assert!(
            directory
                .open_regular(OsStr::new("absent"))
                .expect("absence is an answer")
                .is_none()
        );
        assert!(
            directory
                .open_regular(OsStr::new("link"))
                .expect("a link is an answer")
                .is_none(),
            "a symbolic link is never followed"
        );
        assert!(
            directory
                .open_regular(OsStr::new("subdirectory"))
                .expect("a directory is an answer")
                .is_none()
        );
        let mut file = directory
            .open_regular(OsStr::new("file"))
            .expect("a regular file opens")
            .expect("a regular file is an answer");
        let mut bytes = Vec::new();
        io::Read::read_to_end(&mut file, &mut bytes).expect("the descriptor reads");
        assert_eq!(bytes, b"inside");
        assert_eq!(fs::read(&target).expect("the target"), b"outside");
    }

    #[test]
    fn an_anchored_directory_refuses_a_parent_that_changed_identity() {
        let workspace = tempfile::tempdir().expect("a workspace");
        let managed = workspace.path().join("managed");
        fs::create_dir(&managed).expect("a managed directory");
        let outside = tempfile::tempdir().expect("an external directory");
        let sentinel = outside.path().join("must-survive");
        fs::write(&sentinel, b"external").expect("a sentinel");
        let held = AnchoredDirectory::open(workspace.path())
            .expect("an anchor")
            .descend(OsStr::new("managed"))
            .expect("a held child");
        let displaced = workspace.path().join("displaced");
        fs::rename(&managed, &displaced).expect("move the original parent aside");
        std::os::unix::fs::symlink(outside.path(), &managed).expect("replace it with a link");

        assert!(
            held.entry_names().is_err(),
            "the changed parent is a refusal"
        );
        assert!(sentinel.exists(), "the link target was never listed");
    }

    /// The exported name is where the held directory is now — not the
    /// spelling it was opened by, and not this process's descriptor alias —
    /// and a directory that is no longer anywhere is refused rather than
    /// named.
    #[test]
    fn an_exported_path_names_the_held_directory_wherever_it_now_is() {
        let root = TempDir::new().expect("a temporary root");
        let canonical = fs::canonicalize(root.path()).expect("a canonical root");
        fs::create_dir(canonical.join("held")).expect("the fixture directory");

        let project = Directory::open(root.path()).expect("the root opens");
        let anchor = AnchoredDirectory::open(&project.descriptor_path())
            .expect("the descriptor name opens")
            .descend(OsStr::new("held"))
            .expect("descends");
        assert_eq!(
            anchor.exported_path().expect("an exported name"),
            canonical.join("held"),
            "an anchor spelled through /proc/self/fd exports an ordinary name"
        );

        let held = Directory::open(&canonical.join("held")).expect("the directory opens");
        fs::rename(canonical.join("held"), canonical.join("moved")).expect("renamed");
        assert_eq!(
            held.exported_path().expect("an exported name"),
            canonical.join("moved"),
            "the name is the directory's current one"
        );

        fs::remove_dir(canonical.join("moved")).expect("removed");
        assert_eq!(
            held.exported_path()
                .expect_err("a removed directory has no name")
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    /// Identity answers absence as `None`, and carries any other refusal as
    /// the refusal it is.
    #[test]
    fn identity_answers_absence_and_carries_refusals() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        assert_eq!(
            anchor
                .entry_identity(OsStr::new("never"))
                .expect("absence is an answer"),
            None
        );

        fs::create_dir(root.path().join("sealed")).expect("the fixture directory");
        fs::write(root.path().join("sealed/inside"), b"x").expect("the fixture file");
        let held = anchor.descend(OsStr::new("sealed")).expect("descends");
        fs::set_permissions(
            root.path().join("sealed"),
            fs::Permissions::from_mode(0o000),
        )
        .expect("sealed");
        let refused = held
            .entry_identity(OsStr::new("inside"))
            .expect_err("a refusal is carried");
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        fs::set_permissions(
            root.path().join("sealed"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("restored");
    }

    /// The millisecond conversion carries an ordinary instant exactly and
    /// refuses one no millisecond clock can name.
    #[test]
    fn unix_millis_carries_an_instant_and_refuses_the_unnameable() {
        assert_eq!(
            super::unix_millis(1_000, 5_000_000).expect("an ordinary instant"),
            1_000_005
        );
        let refused = super::unix_millis(i64::MAX, 999_999_999)
            .expect_err("an instant past the millisecond range is a refusal");
        assert!(refused.to_string().contains("outside millisecond range"));
    }

    /// Removing what is not there is the operating system's own refusal,
    /// named as the disappearance it is.
    #[test]
    fn removing_an_absent_tree_names_the_disappearance() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let refused = anchor
            .remove_tree(OsStr::new("never"))
            .expect_err("nothing is there");
        assert_eq!(refused.kind(), io::ErrorKind::NotFound);
        assert!(refused.to_string().contains("disappeared before removal"));
    }

    /// The pre-removal recheck refuses an occupant that is a different object
    /// from the one whose removal was decided — and absence counts.
    #[test]
    fn the_removal_recheck_refuses_a_different_object() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("one"), b"1").expect("the fixture file");
        fs::write(root.path().join("two"), b"2").expect("the fixture file");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let one = anchor
            .entry_identity(OsStr::new("one"))
            .expect("read")
            .expect("present");

        anchor
            .confirmed_same(OsStr::new("one"), &one)
            .expect("the same object confirms");
        let swapped = anchor
            .confirmed_same(OsStr::new("two"), &one)
            .expect_err("a different object is a refusal");
        assert!(swapped.to_string().contains("changed identity"));
        let gone = anchor
            .confirmed_same(OsStr::new("never"), &one)
            .expect_err("absence is a refusal too");
        assert!(gone.to_string().contains("changed identity"));
    }

    /// An anchored descent refuses a component that is not a directory,
    /// naming what it is instead.
    #[test]
    fn an_anchored_descent_refuses_a_non_directory_component() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("leaf"), b"x").expect("the fixture file");
        let anchor = AnchoredDirectory::open(root.path()).expect("the anchor opens");
        let refused = anchor
            .descend(OsStr::new("leaf"))
            .expect_err("a file is not a directory component");
        assert_eq!(refused.kind(), io::ErrorKind::NotADirectory);
    }

    /// The inspect-to-read race, staged at its seam: what `inspect` classified
    /// as a file may be a FIFO by the time the read opens it. A blocking open
    /// would wait for a writer forever; the non-blocking open plus the
    /// descriptor check turn the replacement into a refusal.
    #[test]
    fn reading_a_node_swapped_to_a_fifo_is_a_refusal_rather_than_a_hang() {
        let root = TempDir::new().expect("a temporary root");
        nix::unistd::mkfifo(
            &root.path().join("swapped"),
            nix::sys::stat::Mode::from_bits_truncate(0o644),
        )
        .expect("the fixture fifo");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let error = anchor
            .read_file(OsStr::new("swapped"))
            .expect_err("a fifo where a file was inspected is a refusal");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(
            error.to_string().contains("not a regular file"),
            "the refusal names the mismatch: {error}"
        );
    }

    #[test]
    fn descent_classifies_every_node_kind_the_path_walk_can_meet() {
        let root = TempDir::new().expect("a temporary root");
        fs::create_dir(root.path().join("dir")).expect("the fixture directory");
        fs::write(root.path().join("file"), b"bytes\n").expect("the fixture file");
        std::os::unix::fs::symlink("dir", root.path().join("link")).expect("the fixture link");
        std::os::unix::net::UnixListener::bind(root.path().join("socket")).expect("the socket");

        let anchor = Directory::open(root.path()).expect("the anchor opens");
        assert_eq!(
            anchor.observe(OsStr::new("dir")).expect("observed"),
            NodeState::Directory
        );
        assert_eq!(
            anchor.observe(OsStr::new("file")).expect("observed"),
            NodeState::File
        );
        assert_eq!(
            anchor.observe(OsStr::new("link")).expect("observed"),
            NodeState::Symlink,
            "a link to a directory is a link, never what it points at"
        );
        assert_eq!(
            anchor.observe(OsStr::new("socket")).expect("observed"),
            NodeState::Other
        );
        assert_eq!(
            anchor.observe(OsStr::new("absent")).expect("observed"),
            NodeState::Absent
        );
        assert_eq!(
            anchor.observe_self().expect("observed"),
            NodeState::Directory
        );
    }

    #[test]
    fn inspection_answers_the_kind_alone_and_refuses_absence() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("plain"), b"").expect("the fixture file");
        fs::write(root.path().join("runnable"), b"").expect("the fixture file");
        fs::set_permissions(
            root.path().join("runnable"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the execute bit");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        assert_eq!(
            anchor.inspect(OsStr::new("plain")).expect("inspected"),
            NodeState::File
        );
        let (_, executable) = anchor
            .read_file(OsStr::new("runnable"))
            .expect("the runnable file reads");
        assert!(executable, "the execute bit travels with the bytes");
        let (_, plain) = anchor
            .read_file(OsStr::new("plain"))
            .expect("the plain file reads");
        assert!(!plain, "and a plain file carries none");

        let vanished = anchor
            .inspect(OsStr::new("never"))
            .expect_err("an entry that is not there is a refusal, not an answer");
        assert_eq!(vanished.kind(), io::ErrorKind::NotFound);
        assert_eq!(
            anchor.observe(OsStr::new("never")).expect("observed"),
            NodeState::Absent,
            "while the creating walk still needs absence to be a state it can act on"
        );
    }

    #[test]
    fn descending_a_symlink_is_refused_rather_than_followed() {
        let root = TempDir::new().expect("a temporary root");
        fs::create_dir(root.path().join("dir")).expect("the fixture directory");
        std::os::unix::fs::symlink("dir", root.path().join("link")).expect("the fixture link");
        fs::write(root.path().join("file"), b"bytes\n").expect("the fixture file");

        let anchor = Directory::open(root.path()).expect("the anchor opens");
        anchor
            .descend(OsStr::new("dir"))
            .expect("a real directory is descended");
        let followed = anchor
            .descend(OsStr::new("link"))
            .expect_err("a symlink component is never followed");
        assert_eq!(
            followed.raw_os_error(),
            Some(Errno::ENOTDIR as i32),
            "the link resolves to a directory, and is still not one"
        );
        assert_eq!(
            anchor.observe(OsStr::new("link")).expect("observed"),
            NodeState::Symlink,
            "which is why the walk observes before it descends"
        );
        let not_directory = anchor
            .descend(OsStr::new("file"))
            .expect_err("a file is not a directory");
        assert_eq!(not_directory.raw_os_error(), Some(Errno::ENOTDIR as i32));
    }

    #[test]
    fn a_created_file_carries_its_mode_and_bytes_from_the_descriptor() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        anchor
            .create_file(OsStr::new("plain"), b"ours\n", 0o644)
            .expect("created");
        anchor
            .create_file(OsStr::new("runnable"), b"#!/bin/sh\n", 0o755)
            .expect("created");

        assert_eq!(
            fs::read(root.path().join("plain")).expect("reads"),
            b"ours\n"
        );
        assert_eq!(
            fs::symlink_metadata(root.path().join("plain"))
                .expect("stats")
                .permissions()
                .mode()
                & 0o777,
            0o644
        );
        assert_eq!(
            fs::symlink_metadata(root.path().join("runnable"))
                .expect("stats")
                .permissions()
                .mode()
                & 0o777,
            0o755,
            "the mode lands on the descriptor rather than on a re-resolved path"
        );

        let occupied = anchor
            .create_file(OsStr::new("plain"), b"theirs\n", 0o644)
            .expect_err("exclusive creation refuses an occupant");
        assert_eq!(occupied.error().raw_os_error(), Some(Errno::EEXIST as i32));
        assert!(
            !occupied.created(),
            "a refused creation brought nothing into existence"
        );
        assert_eq!(occupied.to_string(), occupied.error().to_string());
        assert!(std::error::Error::source(&occupied).is_some());
        assert!(format!("{occupied:?}").contains("Refused"));
        assert_eq!(
            fs::read(root.path().join("plain")).expect("reads"),
            b"ours\n"
        );
    }

    #[test]
    fn directory_creation_coexists_with_a_directory_and_refuses_everything_else() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        assert_eq!(
            anchor
                .create_directory(OsStr::new("fresh"))
                .expect("created"),
            Created::Fresh
        );
        assert_eq!(
            anchor
                .create_directory(OsStr::new("fresh"))
                .expect("coexists"),
            Created::AlreadyPresent,
            "a directory that is already a directory is coexistence"
        );

        fs::write(root.path().join("occupant"), b"theirs\n").expect("the fixture file");
        let refused = anchor
            .create_directory(OsStr::new("occupant"))
            .expect_err("a file is not a directory to coexist with");
        assert!(!refused.created(), "nothing was brought into existence");
        assert_eq!(refused.error().raw_os_error(), Some(Errno::EEXIST as i32));

        std::os::unix::fs::symlink("fresh", root.path().join("aimed")).expect("the fixture link");
        let redirected = anchor
            .create_directory(OsStr::new("aimed"))
            .expect_err("a symlink to a directory is not a directory");
        assert!(!redirected.created(), "nothing was brought into existence");
        assert_eq!(
            redirected.error().raw_os_error(),
            Some(Errno::EEXIST as i32)
        );
    }

    /// `mkdirat` returns no descriptor, so the mode has to be applied through a
    /// second lookup of the same name — and a directory swapped in during that
    /// window does not receive it. The creation is reported incomplete, with
    /// the destination standing, rather than as a plain refusal a caller would
    /// read as "nothing happened".
    #[test]
    fn a_directory_replaced_between_its_creation_and_its_proof_is_not_given_a_mode() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        // The racer's directory is this process's own and on the same
        // filesystem — everything the swapped-in object can be made to share —
        // and it is not empty, which is the one thing a directory `mkdirat`
        // just returned from cannot be.
        AFTER_MKDIR.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(|within: &Directory, name: &OsStr| {
                within.remove(name, true).expect("the racer removes ours");
                mkdirat(within.fd(), name, Mode::from_bits_truncate(0o700))
                    .expect("the racer puts its own there");
                let theirs = within.descend(name).expect("the racer's directory");
                theirs
                    .create_file(OsStr::new("theirs"), b"mine\n", 0o600)
                    .expect("the racer's own content");
            }));
        });
        let refused = anchor.create_directory(OsStr::new("contested"));
        AFTER_MKDIR.with(|slot| *slot.borrow_mut() = None);

        let refused = refused.expect_err("the proof fails and the mode is withheld");
        assert!(
            refused.created(),
            "the destination exists and the outcome has to say so"
        );
        assert!(
            refused
                .error()
                .to_string()
                .contains("left exactly as it is"),
            "{refused}"
        );
        assert_eq!(
            fs::metadata(root.path().join("contested"))
                .expect("the racer's directory is still there")
                .permissions()
                .mode()
                & ACCESS_BITS,
            0o700,
            "the racer's directory keeps the mode the racer gave it"
        );
    }

    /// Two names swap what they refer to in one operation, with no instant in
    /// which either is empty. Where the operation does not exist its absence is
    /// an answer rather than a refusal, so a caller can fall back and say so.
    #[test]
    fn an_exchange_swaps_two_names_atomically_or_reports_that_it_cannot() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        fs::write(root.path().join("first"), b"one\n").expect("the first fixture");
        fs::write(root.path().join("second"), b"two\n").expect("the second fixture");

        // Every filesystem this suite runs on — tmpfs, ext4, btrfs, xfs — has
        // the operation, so its absence here is a fact worth failing over
        // rather than skipping past: the fallback below is exercised through
        // the publication seam that can take the operation away on purpose.
        assert_eq!(
            anchor
                .exchange_within(OsStr::new("first"), OsStr::new("second"))
                .expect("the exchange is attempted"),
            Exchanged::Performed
        );
        assert_eq!(
            fs::read(root.path().join("first")).expect("reads"),
            b"two\n",
            "the names swapped what they hold"
        );
        assert_eq!(
            fs::read(root.path().join("second")).expect("reads"),
            b"one\n"
        );

        // A name that is not there is an ordinary refusal, and distinct from
        // the operation itself being absent.
        assert_eq!(
            anchor
                .exchange_within(OsStr::new("first"), OsStr::new("absent"))
                .expect_err("there is nothing at the second name")
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    /// The published mode is a fact about GIWRI, not about whoever started the
    /// process: a fresh directory lands at 0755 however narrow the inherited
    /// umask is, and a directory that was already there keeps its owner's bits.
    #[test]
    fn a_fresh_directory_lands_at_its_stated_mode_whatever_the_umask_is() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        fs::create_dir(root.path().join("theirs")).expect("the fixture directory");
        fs::set_permissions(
            root.path().join("theirs"),
            fs::Permissions::from_mode(0o700),
        )
        .expect("the fixture mode");

        // Restored before anything is asserted, so a failure cannot leave the
        // rest of this process publishing under a mask it never chose.
        let restrictive = Mode::from_bits_truncate(0o077);
        let previous = umask(restrictive);
        let fresh = anchor.create_directory(OsStr::new("fresh"));
        let present = anchor.create_directory(OsStr::new("theirs"));
        umask(previous);

        assert_eq!(fresh.expect("created"), Created::Fresh);
        assert_eq!(present.expect("coexists"), Created::AlreadyPresent);
        assert_eq!(
            fs::metadata(root.path().join("fresh"))
                .expect("reads")
                .permissions()
                .mode()
                & ACCESS_BITS,
            0o755,
            "the umask has no say in what a published directory carries"
        );
        assert_eq!(
            fs::metadata(root.path().join("theirs"))
                .expect("reads")
                .permissions()
                .mode()
                & ACCESS_BITS,
            0o700,
            "a directory that was already there is its owner's, not this attempt's"
        );
    }

    #[test]
    fn a_created_symlink_holds_the_recorded_bytes_verbatim() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        anchor
            .create_symlink(OsStr::new("dangling"), b"../nowhere/at/all")
            .expect("created");
        assert_eq!(
            fs::read_link(root.path().join("dangling")).expect("reads"),
            std::path::Path::new("../nowhere/at/all")
        );
        assert_eq!(
            anchor.read_symlink(OsStr::new("dangling")).expect("reads"),
            std::ffi::OsString::from("../nowhere/at/all")
        );

        let occupied = anchor
            .create_symlink(OsStr::new("dangling"), b"elsewhere")
            .expect_err("a link creation is exclusive by definition");
        assert_eq!(occupied.raw_os_error(), Some(Errno::EEXIST as i32));
    }

    #[test]
    fn reading_through_the_descriptor_never_follows_a_link() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("real"), b"bytes\n").expect("the fixture file");
        std::os::unix::fs::symlink("real", root.path().join("aimed")).expect("the fixture link");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        assert_eq!(
            anchor.read_file(OsStr::new("real")).expect("reads"),
            (b"bytes\n".to_vec(), false),
            "one descriptor answers with both the bytes and the execute bit"
        );
        let refused = anchor
            .read_file(OsStr::new("aimed"))
            .expect_err("a link is never read as the file it names");
        assert_eq!(refused.raw_os_error(), Some(Errno::ELOOP as i32));
    }

    /// One held directory, listed twice, answers the same both times.
    ///
    /// The listing is taken through a duplicate of the held descriptor, and a
    /// duplicate shares the *open file description* — the directory offset
    /// included. A listing that walked that offset to the end and left it there
    /// would make the second call on the same handle answer with nothing, and
    /// silently: a caller listing a directory twice would see its work
    /// disappear rather than fail. So the invariant is pinned here rather than
    /// left to the iterator's own habits.
    #[test]
    fn one_held_directory_lists_the_same_entries_every_time() {
        let root = TempDir::new().expect("a temporary root");
        for name in ["a", "b", "c"] {
            fs::write(root.path().join(name), b"").expect("the fixture file");
        }
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        let mut first = anchor.entry_names().expect("the first listing");
        let mut second = anchor.entry_names().expect("the second listing");
        first.sort_unstable();
        second.sort_unstable();
        assert_eq!(
            first,
            [std::ffi::OsString::from("a"), "b".into(), "c".into()],
            "the first listing answers with what stands there"
        );
        assert_eq!(
            second, first,
            "and so does the second, through the same held descriptor"
        );
    }

    /// An anchor is held across work — a project root is opened, its manifest
    /// read, and only then walked — so a listing has to describe the directory
    /// as it stands when the listing is taken, not as it stood when the anchor
    /// was opened.
    ///
    /// btrfs (since Linux 6.5) records a directory's last index when it is
    /// *opened* and answers a read of that open file description with nothing
    /// newer, refreshing the bound only on a seek to the start. A duplicate
    /// shares the description, so listing through one without first seeking
    /// it to the start omits every entry made after the anchor opened: a
    /// Capture on btrfs saw a project's manifest and none of the directories
    /// created beside it. ext4 and tmpfs answer with the current entries
    /// either way, so on them this test is a regression witness only; on
    /// btrfs it is the failure itself.
    #[test]
    fn an_entry_made_after_the_anchor_opened_is_listed() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("giwri.toml"), b"").expect("the fixture file");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        fs::create_dir(root.path().join("src")).expect("a directory made after opening");
        fs::write(root.path().join("later"), b"").expect("a file made after opening");

        let mut names = anchor.entry_names().expect("listed");
        names.sort_unstable();
        assert_eq!(
            names,
            [OsString::from("giwri.toml"), "later".into(), "src".into()]
        );
    }

    /// The local, filesystem-neutral form of the same defect: the held
    /// description's position is shared with every duplicate, so a listing
    /// that reads from wherever that position was left — here, its end, which
    /// is where an abandoned read leaves it — answers with nothing at all.
    /// A listing starts from the start of the directory, always.
    #[test]
    fn a_listing_starts_from_the_start_wherever_the_held_position_was_left() {
        let root = TempDir::new().expect("a temporary root");
        for name in ["a", "b"] {
            fs::write(root.path().join(name), b"").expect("the fixture file");
        }
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let mut exhausted = nix::dir::Dir::from_fd(anchor.held.try_clone().expect("a duplicate"))
            .expect("a directory stream over the shared description");
        let mut reader = exhausted.iter();
        assert_eq!(reader.by_ref().count(), 4, "`.`, `..`, `a` and `b`");
        // Skipping the iterator's drop skips the `rewinddir` it would issue,
        // so the shared position stays at the end, as an abandoned read
        // leaves it.
        std::mem::forget(reader);
        drop(exhausted);

        let mut names = anchor.entry_names().expect("listed");
        names.sort_unstable();
        assert_eq!(names, [OsString::from("a"), "b".into()]);
    }

    #[test]
    fn entry_names_omit_the_two_self_referential_entries() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("b"), b"").expect("the fixture file");
        fs::create_dir(root.path().join("a")).expect("the fixture directory");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        let mut names = anchor.entry_names().expect("listed");
        names.sort_unstable();
        assert_eq!(names, [std::ffi::OsString::from("a"), "b".into()]);
        assert!(
            !Directory::current()
                .expect("the working directory opens")
                .entry_names()
                .expect("the working directory lists")
                .is_empty(),
            "and the working-directory anchor lists what it means"
        );
    }

    /// A directory that cannot be searched refuses rather than answering, and
    /// the refusal is the operating system's own.
    #[test]
    fn an_unsearchable_directory_refuses_every_question_asked_of_it() {
        let root = TempDir::new().expect("a temporary root");
        let sealed = root.path().join("sealed");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).expect("sealed");

        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let refused = anchor
            .descend(OsStr::new("sealed"))
            .expect_err("an unsearchable directory cannot be descended");
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert!(Directory::open(&sealed).is_err());

        // A descriptor held from before the directory was sealed answers the
        // same way: absence is an answer, and a refusal to look is not.
        let open = TempDir::new().expect("a temporary root");
        fs::write(open.path().join("inside"), b"").expect("the fixture file");
        let held = Directory::open(open.path()).expect("the anchor opens");
        fs::set_permissions(open.path(), fs::Permissions::from_mode(0o000)).expect("sealed");
        let blind = held
            .observe(OsStr::new("inside"))
            .expect_err("an unsearchable directory cannot answer for its entries");
        assert_eq!(blind.kind(), io::ErrorKind::PermissionDenied);
        fs::set_permissions(open.path(), fs::Permissions::from_mode(0o755)).expect("restored");

        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// A NUL cannot be part of one filesystem component. Every operation that
    /// resolves a caller supplied name must preserve that refusal rather than
    /// treating it as absence or reaching a different path.
    #[test]
    fn a_nul_component_is_refused_by_every_name_operation() {
        use std::os::unix::ffi::OsStrExt;

        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let invalid = OsStr::from_bytes(b"bad\0name");

        assert!(anchor.observe(invalid).is_err());
        assert!(anchor.entry_identity(invalid).is_err());
        assert!(anchor.inspect(invalid).is_err());
        assert!(anchor.descend(invalid).is_err());
        assert!(anchor.access_state(invalid).is_err());
        assert!(anchor.set_group(invalid, 0).is_err());
        assert!(
            anchor
                .rename_within(invalid, OsStr::new("elsewhere"))
                .is_err()
        );
        assert!(anchor.remove(invalid, false).is_err());
        assert!(anchor.read_file(invalid).is_err());
        assert!(anchor.read_symlink(invalid).is_err());
        assert!(anchor.hold(invalid).is_err());

        assert!(
            !anchor
                .create_directory(invalid)
                .expect_err("a NUL is refused before creation")
                .created()
        );
        assert!(
            !anchor
                .create_file(invalid, b"x", 0o644)
                .expect_err("a NUL is refused before creation")
                .created()
        );
        assert!(anchor.create_symlink(invalid, b"target").is_err());
    }

    #[test]
    fn an_exported_path_refuses_a_directory_removed_after_opening() {
        let root = TempDir::new().expect("a temporary root");
        let path = root.path().join("held");
        fs::create_dir(&path).unwrap();
        let held = Directory::open(&path).unwrap();
        fs::remove_dir(&path).unwrap();

        let error = held
            .exported_path()
            .expect_err("the held directory no longer has a usable name");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("no longer reachable"));
    }

    /// The per-component descent is the only production path resolver, and this
    /// pins that it decides the same way the kernel's own beneath-and-no-links
    /// resolver does.
    ///
    /// Where the kernel has no usable `openat2` there is no witness to ask, so
    /// the check states its skip and stops rather than comparing a refusal
    /// with a refusal and reporting that as agreement.
    #[test]
    fn the_component_walk_agrees_with_the_kernels_own_beneath_resolver() {
        let root = TempDir::new().expect("a temporary root");
        fs::create_dir_all(root.path().join("real/deep")).expect("the fixture directories");
        std::os::unix::fs::symlink("real", root.path().join("aimed")).expect("the fixture link");
        std::os::unix::fs::symlink("/etc", root.path().join("outward")).expect("the fixture link");

        // The probe is the witness's own baseline: a kernel that admits the
        // plainest possible descent has a usable `openat2` to be compared
        // against, and one that refuses it has none.
        let witnessed = openat2_admits(root.path(), "real");
        assert_eq!(
            compare_with_openat2(root.path(), witnessed),
            witnessed,
            "the comparison runs exactly where there is a witness to run it against"
        );
        // And the skip itself is walked on every host, witness or not, so the
        // arm that carries this test through a kernel without `openat2` cannot
        // rot unnoticed on the hosts that do have one.
        assert!(
            !compare_with_openat2(root.path(), false),
            "an unwitnessed run compares nothing and says so"
        );
    }

    /// Whether the kernel's own beneath-and-no-links resolver admits `path`
    /// from an anchor at `root`.
    ///
    /// `openat2` is deliberately *not* production code: one resolver with one
    /// behavior everywhere is worth more than a fallback matrix nobody can
    /// hold in their head. It is used here, and only here, as an independent
    /// witness.
    fn openat2_admits(root: &Path, path: &str) -> bool {
        use nix::fcntl::{OFlag, OpenHow, ResolveFlag, openat2};
        use nix::sys::stat::Mode;

        let anchor = Directory::open(root).expect("the anchor opens");
        let how = OpenHow::new()
            .flags(OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC)
            .mode(Mode::empty())
            .resolve(ResolveFlag::RESOLVE_BENEATH | ResolveFlag::RESOLVE_NO_SYMLINKS);
        openat2(anchor.fd(), path, how).is_ok()
    }

    /// Compares the per-component descent against the witness at every fixture
    /// path, and reports whether it compared anything at all.
    ///
    /// Returning that is what keeps the skip honest. Where there is no witness
    /// there is nothing to disagree with, and folding the missing witness into
    /// the assertion — `walked && witnessed == admitted && witnessed` — makes
    /// both sides `false` and reports a pass nobody checked. The comparison is
    /// asserted directly instead, and the absence of a witness leaves through
    /// its own stated exit.
    fn compare_with_openat2(root: &Path, witnessed: bool) -> bool {
        if !witnessed {
            println!(
                "SKIPPED the openat2 agreement: this kernel has no usable openat2 to witness with"
            );
            return false;
        }
        for (path, components) in [
            ("real", vec!["real"]),
            ("real/deep", vec!["real", "deep"]),
            ("aimed", vec!["aimed"]),
            ("aimed/deep", vec!["aimed", "deep"]),
            ("outward", vec!["outward"]),
        ] {
            let mut cursor = Some(Directory::open(root).expect("the anchor opens"));
            for component in components {
                cursor = cursor.and_then(|held| held.descend(OsStr::new(component)).ok());
            }
            assert_eq!(
                cursor.is_some(),
                openat2_admits(root, path),
                "{path}: the component walk and openat2 disagree"
            );
        }
        true
    }

    /// Reading a link that is not there is the operating system's own refusal,
    /// carried as it was said.
    #[test]
    fn reading_an_absent_symlink_is_the_kernels_own_refusal() {
        let root = TempDir::new().expect("a temporary root");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let error = anchor
            .read_symlink(OsStr::new("never"))
            .expect_err("nothing is there");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// A file arm and a link arm each resolve their name exactly once, and the
    /// answer they give is the answer that descriptor gave.
    ///
    /// The classification and the consumption cannot disagree, because there is
    /// only one resolution to disagree about: `read_file` reports the execute
    /// bit of the very descriptor it read the bytes from, and each reader
    /// refuses outright when the descriptor it opened is not the kind it
    /// consumes — which is what a same-type-window swap would have to survive.
    #[test]
    fn a_reader_classifies_and_consumes_through_one_descriptor() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("plain"), b"plain\n").expect("the fixture file");
        fs::write(root.path().join("runnable"), b"runnable\n").expect("the fixture file");
        fs::set_permissions(
            root.path().join("runnable"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("the fixture is executable");
        std::os::unix::fs::symlink("plain", root.path().join("aimed")).expect("the fixture link");
        nix::unistd::mkfifo(
            &root.path().join("pipe"),
            nix::sys::stat::Mode::from_bits_truncate(0o644),
        )
        .expect("the fixture fifo");
        let anchor = Directory::open(root.path()).expect("the anchor opens");

        assert_eq!(
            anchor.read_file(OsStr::new("plain")).expect("reads"),
            (b"plain\n".to_vec(), false)
        );
        assert_eq!(
            anchor.read_file(OsStr::new("runnable")).expect("reads"),
            (b"runnable\n".to_vec(), true),
            "the execute bit comes from the descriptor the bytes came from"
        );

        // Not a regular file: refused rather than read, and refused without
        // blocking, which is what `O_NONBLOCK` buys on a fifo nobody writes to.
        let refused = anchor
            .read_file(OsStr::new("pipe"))
            .expect_err("only a regular file is read as one");
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);

        assert_eq!(
            anchor.read_symlink(OsStr::new("aimed")).expect("reads"),
            OsString::from("plain")
        );
        let not_a_link = anchor
            .read_symlink(OsStr::new("plain"))
            .expect_err("only a symbolic link has a target");
        assert_eq!(not_a_link.kind(), io::ErrorKind::InvalidInput);
    }

    /// Every anchor, the working directory included, is a descriptor the walk
    /// holds — not a name the kernel re-resolves on each syscall.
    #[test]
    fn the_working_directory_and_the_filesystem_root_are_both_anchors() {
        let cwd = Directory::current().expect("the working directory opens");
        assert_eq!(format!("{cwd:?}"), "Directory(held descriptor)");
        let mut listed = cwd.entry_names().expect("the anchor lists");
        listed.sort_unstable();
        let mut expected = fs::read_dir(".")
            .expect("the working directory reads")
            .map(|entry| entry.expect("an entry").file_name())
            .collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(
            listed, expected,
            "the held anchor is the working directory it was opened from"
        );
        assert_eq!(cwd.observe_self().expect("observed"), NodeState::Directory);
        let root = Directory::filesystem_root().expect("the filesystem root opens");
        assert_eq!(root.observe_self().expect("observed"), NodeState::Directory);
        assert_eq!(
            root.observe(OsStr::new("proc")).expect("observed"),
            NodeState::Directory,
            "and resolve ordinary names against themselves"
        );
    }

    /// A leaf that was unlinked and recreated at the same name is refused even
    /// when the allocator handed the freed inode straight back — which is the
    /// ordinary result of a remove-and-recreate, not an exotic one. The
    /// impostor is constructed rather than raced for, because the property
    /// under test is what the predicate decides, and a test that waited for
    /// the allocator to reuse an inode would be measuring the allocator.
    #[test]
    fn a_recreated_leaf_is_refused_though_its_kind_device_and_inode_all_match() {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("one"), b"1").expect("the fixture file");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let seen = anchor
            .entry_identity(OsStr::new("one"))
            .expect("read")
            .expect("present");

        let recreated = NodeIdentity {
            changed: (seen.changed.0 - 1, seen.changed.1),
            ..seen
        };
        assert!(
            seen.same_object(&recreated),
            "kind, device and inode all agree, which is exactly the impostor's shape"
        );
        assert!(!seen.same_leaf(&recreated));
        assert!(!seen.still_the_same(&recreated));

        let refused = anchor
            .confirmed_same(OsStr::new("one"), &recreated)
            .expect_err("a leaf whose change time moved is not the leaf that was seen");
        assert!(
            refused
                .to_string()
                .contains("changed identity before removal")
        );
    }

    /// A directory's change time moves whenever an entry is added to or taken
    /// out of it, and emptying it is precisely what a removal walk does — so
    /// the directory question stays sameness of the object, and a walk does
    /// not refuse its own work.
    #[test]
    fn a_directory_emptied_beneath_the_walk_is_still_confirmed_and_removed() {
        let root = TempDir::new().expect("a temporary root");
        let held = root.path().join("held");
        fs::create_dir(&held).expect("the fixture directory");
        fs::write(held.join("child"), b"c").expect("the fixture child");
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        let seen = anchor
            .entry_identity(OsStr::new("held"))
            .expect("read")
            .expect("present");

        let moved = NodeIdentity {
            changed: (seen.changed.0 + 1, seen.changed.1),
            ..seen
        };
        assert!(
            seen.still_the_same(&moved),
            "a directory is confirmed as an object, so its own change time is not evidence"
        );

        anchor
            .remove_tree(OsStr::new("held"))
            .expect("emptying a directory does not make it a stranger");
        assert!(!held.exists());
    }

    /// A directory swapped in at the same name before the walk descends is
    /// refused, and the replacement's contents survive.
    ///
    /// The counterpart to the test above, and the half the confirmation used to
    /// miss: `confirmed_same` guarded only the terminal unlink, so a walk that
    /// had already recursed destroyed the replacement's children and *then*
    /// declined to unlink the directory holding nothing. Refusing the descent
    /// is what makes the guard mean what `open_beneath` says it means —
    /// the removal is contained in the object that was assessed.
    ///
    /// The race is arranged through the seam rather than waited for, for the
    /// reason the recreated-leaf test gives: a test that waited for a real
    /// concurrent writer would be measuring the scheduler.
    #[test]
    fn a_directory_swapped_in_before_the_descent_is_refused_with_its_contents_intact() {
        let root = TempDir::new().expect("a temporary root");
        let held = root.path().join("held");
        fs::create_dir(&held).expect("the fixture directory");
        fs::create_dir(held.join("victim")).expect("the fixture subdirectory");
        fs::write(held.join("victim").join("doomed"), b"d").expect("the fixture child");

        let outcome = {
            let anchor = Directory::open(root.path()).expect("the anchor opens");
            let holder = anchor.descend(OsStr::new("held")).expect("the descent");
            // A different directory takes the name in the window between the
            // identity read and the descent. The seam fires exactly once here:
            // the walk refuses before it recurses, and it is only reached for a
            // directory entry in the first place, so the closure needs no guard
            // against a second call — and a guard it could never take would be
            // an uncoverable line standing for a case that cannot arise.
            BEFORE_DESCENT.with(|slot| {
                let victim = held.join("victim");
                let replacement = held.join("replacement");
                *slot.borrow_mut() = Some(Box::new(move |_: &Directory, _: &OsStr| {
                    fs::create_dir(&replacement).expect("the replacement directory");
                    fs::write(replacement.join("precious"), b"p")
                        .expect("the replacement's own child");
                    fs::remove_dir_all(&victim).expect("the assessed directory goes");
                    fs::rename(&replacement, &victim).expect("the replacement takes the name");
                }));
            });
            holder.remove_tree(OsStr::new("victim"))
        };
        BEFORE_DESCENT.with(|slot| *slot.borrow_mut() = None);

        let refused = outcome.expect_err(
            "a directory that is not the object that was assessed is not this walk's to remove",
        );
        assert!(
            refused.to_string().contains("changed identity"),
            "the refusal names the reason: {refused}"
        );
        assert!(
            held.join("victim").join("precious").exists(),
            "the replacement's contents must survive a walk that never confirmed it"
        );
    }

    /// Both answers the platform wrapper can give, as this crate's own.
    ///
    /// The refusal arrives with the file that was to be locked, which is
    /// dropped: nothing here retries, so the refusal is the whole answer.
    #[test]
    fn an_advisory_lock_answers_with_the_hold_or_with_the_refusal() {
        let workspace = TempDir::new().expect("a workspace");
        let path = workspace.path().join("lock");
        fs::write(&path, b"").expect("a writable workspace");
        let file = || fs::File::open(&path).expect("the lock file opens");

        let held = taken(Flock::lock(file(), FlockArg::LockShared)).expect("a free lock is taken");
        drop(held);

        let refused = taken(Err((file(), Errno::EINTR))).expect_err("a refusal is carried");
        assert_eq!(refused.raw_os_error(), Some(Errno::EINTR as i32));
    }

    /// Whether a refusal is one of the two ways a link at a descended
    /// component is worded.
    ///
    /// `openat2` refuses `RESOLVE_NO_SYMLINKS` with `ELOOP`, which is
    /// `FilesystemLoop`, and it is asked first — so that is the answer on any
    /// kernel that has it. Where it does not, the component descent's own
    /// no-follow reading arrives instead: a link is not a directory, so
    /// `NotADirectory`. The test asserts the refusal rather than which of the
    /// two kernels this is. `ELOOP` is read as a number because the standard
    /// library's own name for it is not stable.
    fn refused_the_link(refused: &io::Error) -> bool {
        refused.raw_os_error() == Some(Errno::ELOOP as i32)
            || refused.kind() == io::ErrorKind::NotADirectory
    }

    /// The anchor refuses a symbolic link standing where a directory of the
    /// remainder should be, rather than anchoring the operation inside
    /// whatever the link chose.
    #[test]
    fn a_beneath_anchor_refuses_a_symlinked_final_component() {
        let workspace = TempDir::new().expect("a workspace");
        let victim = workspace.path().join("victim");
        fs::create_dir(&victim).expect("the victim directory");
        std::os::unix::fs::symlink(&victim, workspace.path().join("runtime"))
            .expect("a writable workspace");

        let refused = AnchoredDirectory::open_beneath(workspace.path(), Path::new("runtime"))
            .expect_err("a link is not the engine's own directory");
        assert!(
            refused_the_link(&refused),
            "a link is refused however this kernel words it: {refused}"
        );

        let real = workspace.path().join("real");
        fs::create_dir(&real).expect("the engine's own directory");
        fs::write(real.join("inside"), b"i").expect("a writable directory");
        let anchored = AnchoredDirectory::open_beneath(workspace.path(), Path::new("real"))
            .expect("a real directory anchors");
        assert_eq!(
            anchored.entry_names().expect("the anchor lists"),
            vec![OsString::from("inside")]
        );
    }

    /// The case the final-component test cannot reach: a link standing at an
    /// *intermediate* component redirects everything below it, and the earlier
    /// shape — parent opened by pathname, last component descended — followed
    /// it without a word.
    #[test]
    fn a_beneath_anchor_refuses_a_symlinked_intermediate_component() {
        let workspace = TempDir::new().expect("a workspace");
        let victim = workspace.path().join("victim");
        fs::create_dir_all(victim.join("runtime")).expect("the victim tree");
        fs::write(victim.join("runtime/precious"), b"p").expect("a writable victim");
        std::os::unix::fs::symlink(&victim, workspace.path().join(".giwri"))
            .expect("a writable workspace");

        let refused =
            AnchoredDirectory::open_beneath(workspace.path(), Path::new(".giwri/runtime"))
                .expect_err(
                    "a link at an intermediate component is not the engine's own directory",
                );
        assert!(
            refused_the_link(&refused),
            "a link is refused however this kernel words it: {refused}"
        );
        assert!(
            victim.join("runtime/precious").exists(),
            "nothing beneath the link's target was reached"
        );
    }

    /// Every component of the remainder is descended, and the whole of it is
    /// the anchor.
    #[test]
    fn a_beneath_anchor_descends_the_whole_remainder() {
        let workspace = TempDir::new().expect("a workspace");
        fs::create_dir_all(workspace.path().join(".giwri/runtime/roots")).expect("the engine tree");
        fs::write(workspace.path().join(".giwri/runtime/roots/one"), b"1").expect("writable");

        let anchored =
            AnchoredDirectory::open_beneath(workspace.path(), Path::new(".giwri/runtime/roots"))
                .expect("the whole remainder descends");
        assert_eq!(
            anchored.entry_names().expect("the anchor lists"),
            vec![OsString::from("one")]
        );
    }

    /// Creation brings every missing component into existence through the
    /// descriptor of the one above it, and is idempotent.
    #[test]
    fn a_beneath_anchor_creates_the_remainder_it_is_asked_for() {
        let workspace = TempDir::new().expect("a workspace");
        let relative = Path::new(".giwri/runtime/nix-held-roots");
        let created = AnchoredDirectory::create_beneath(workspace.path(), relative)
            .expect("the remainder is created");
        assert_eq!(
            created.entry_names().expect("the anchor lists"),
            [] as [std::ffi::OsString; 0]
        );
        assert!(workspace.path().join(relative).is_dir());

        AnchoredDirectory::create_beneath(workspace.path(), relative)
            .expect("a second creation finds what the first made");
    }

    /// A link raced into a component the creation is about to descend is
    /// refused rather than followed, which is what makes the creation path as
    /// safe as the opening one.
    #[test]
    fn a_beneath_creation_refuses_a_link_at_a_component() {
        let workspace = TempDir::new().expect("a workspace");
        let victim = workspace.path().join("victim");
        fs::create_dir(&victim).expect("the victim directory");
        std::os::unix::fs::symlink(&victim, workspace.path().join(".giwri"))
            .expect("a writable workspace");

        let refused =
            AnchoredDirectory::create_beneath(workspace.path(), Path::new(".giwri/runtime"))
                .expect_err("a link is not a component the engine created");
        assert!(
            refused_the_link(&refused) || refused.kind() == io::ErrorKind::AlreadyExists,
            "a link is refused however this kernel words it: {refused}"
        );
        assert!(
            !victim.join("runtime").exists(),
            "nothing was created inside the link's target"
        );
    }

    /// A composed remainder is a sequence of ordinary names. A
    /// spelling that could mean somewhere else is a caller fault and is said to
    /// be one, rather than resolved carefully.
    #[test]
    fn a_beneath_anchor_refuses_a_remainder_that_is_not_ordinary_names() {
        let workspace = TempDir::new().expect("a workspace");
        for spelling in ["../elsewhere", "/absolute", ".giwri/../../escape"] {
            let refused = AnchoredDirectory::open_beneath(workspace.path(), Path::new(spelling))
                .expect_err("a composed remainder never spells this");
            assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
            assert!(refused.to_string().contains("ordinary names"));
        }
        // `.` is dropped rather than refused: it is what `Path` produces for a
        // spelling that means exactly what it says.
        AnchoredDirectory::open_beneath(workspace.path(), Path::new("./"))
            .expect("a remainder that names the root itself is the root itself");
    }

    /// The component walk and `openat2`'s whole-path resolution answer the same
    /// question, and the anchor requires them to agree.
    #[test]
    fn the_beneath_anchor_agrees_with_the_whole_path_resolver() {
        let workspace = TempDir::new().expect("a workspace");
        fs::create_dir_all(workspace.path().join("a/b")).expect("the engine tree");
        let victim = workspace.path().join("victim");
        fs::create_dir(&victim).expect("the victim");
        std::os::unix::fs::symlink(&victim, workspace.path().join("a/linked"))
            .expect("a writable workspace");

        let anchor = Directory::open(workspace.path()).expect("the workspace opens");
        for (spelling, admitted) in [("a/b", true), ("a/linked", false)] {
            let witnessed = beneath_without_symlinks(&anchor, Path::new(spelling))
                .is_ok_and(|seen| seen.is_some());
            let walked =
                AnchoredDirectory::open_beneath(workspace.path(), Path::new(spelling)).is_ok();
            assert_eq!(walked, admitted, "{spelling}: the component walk disagrees");
            assert_eq!(
                witnessed, admitted,
                "{spelling}: the component walk and openat2 disagree"
            );
        }
    }

    /// A kernel with no whole-path resolver leaves the component descent
    /// standing alone, which admits and refuses exactly what it admits and
    /// refuses beside a witness.
    ///
    /// The absence is substituted at the point that reads the answer rather
    /// than by finding a kernel without the syscall, which is what
    /// [`WITHOUT_OPENAT2`] is for.
    #[test]
    fn a_kernel_without_the_whole_path_resolver_still_refuses_every_link() {
        let workspace = TempDir::new().expect("a workspace");
        fs::create_dir_all(workspace.path().join("a/b")).expect("the engine tree");
        let victim = workspace.path().join("victim");
        fs::create_dir(&victim).expect("the victim");
        std::os::unix::fs::symlink(&victim, workspace.path().join("a/linked"))
            .expect("a writable workspace");

        WITHOUT_OPENAT2.with(|absent| absent.set(true));
        let anchor = Directory::open(workspace.path()).expect("the workspace opens");
        assert_eq!(
            beneath_without_symlinks(&anchor, Path::new("a/b")).expect("absence is an answer"),
            None,
            "a kernel with no resolver witnesses nothing"
        );
        for (spelling, admitted) in [("a/b", true), ("a/linked", false)] {
            assert_eq!(
                AnchoredDirectory::open_beneath(workspace.path(), Path::new(spelling)).is_ok(),
                admitted,
                "{spelling}: the descent alone is not weaker in what it admits"
            );
        }
        WITHOUT_OPENAT2.with(|absent| absent.set(false));
    }

    /// The two resolutions must describe one directory. A component replaced
    /// between them means they saw different trees, and neither is trusted.
    ///
    /// Only a test can make them disagree — that is the whole point of asking
    /// twice — so the window between them is a seam, the way the fresh
    /// directory proof's window is.
    #[test]
    fn resolutions_that_disagree_are_refused_rather_than_chosen_between() {
        let workspace = TempDir::new().expect("a workspace");
        fs::create_dir(workspace.path().join("runtime")).expect("the engine directory");
        let replacement = workspace.path().join("replacement");
        fs::create_dir(&replacement).expect("another directory entirely");

        let at = workspace.path().join("runtime");
        let swap = move || {
            if at.exists() {
                fs::remove_dir(&at).expect("the engine directory goes");
                fs::rename(&replacement, &at).expect("and another stands where it was");
            }
        };
        BETWEEN_RESOLUTIONS.with(|slot| *slot.borrow_mut() = Some(Box::new(swap)));
        let refused = AnchoredDirectory::open_beneath(workspace.path(), Path::new("runtime"))
            .expect_err("two answers about two directories are not an answer");
        BETWEEN_RESOLUTIONS.with(|slot| *slot.borrow_mut() = None);

        assert!(
            refused
                .to_string()
                .contains("neither resolution is trusted"),
            "{refused}"
        );
    }

    /// Allocated bytes and entries beneath a held directory, read the way the
    /// filesystem charges them: every node counts as an entry, a file counts
    /// for the blocks it holds rather than the size it claims, a hard link's
    /// blocks count once, and a symbolic link is a node of its own rather than
    /// whatever it names.
    #[test]
    fn usage_counts_what_the_filesystem_charges_and_never_follows_a_link() {
        let root = TempDir::new().expect("a scratch root");
        let outside = TempDir::new().expect("somewhere else entirely");
        fs::write(outside.path().join("large"), vec![7_u8; 1024 * 1024]).expect("a large file");
        fs::create_dir_all(root.path().join("tmp/nested")).expect("nested directories");
        fs::write(root.path().join("tmp/nested/data"), vec![1_u8; 64 * 1024]).expect("data");
        fs::hard_link(
            root.path().join("tmp/nested/data"),
            root.path().join("tmp/again"),
        )
        .expect("a second name");
        std::os::unix::fs::symlink(outside.path().join("large"), root.path().join("tmp/link"))
            .expect("a link out");
        let sparse = fs::File::create(root.path().join("tmp/sparse")).expect("a sparse file");
        sparse
            .set_len(512 * 1024 * 1024)
            .expect("claimed, never written");

        let held = Directory::open(root.path()).expect("the root opens");
        let usage = held
            .usage_within(Usage::new(u64::MAX, u64::MAX))
            .expect("the tree is measured")
            .usage();
        assert_eq!(
            usage.entries(),
            6,
            "tmp, nested, data, again, link and sparse: {usage:?}"
        );
        assert!(
            usage.bytes() >= 64 * 1024,
            "the written data is charged: {usage:?}"
        );
        assert!(
            usage.bytes() < 512 * 1024,
            "neither the second name, the link's target, nor the sparse file's claimed size \
             is charged: {usage:?}"
        );
    }

    /// The walk stops as soon as either half is past the ceiling, so its cost
    /// is bounded by the ceiling rather than by whatever a writer made.
    #[test]
    fn usage_stops_once_either_half_is_past_the_ceiling() {
        let root = TempDir::new().expect("a scratch root");
        for index in 0..32 {
            fs::write(root.path().join(format!("n{index}")), b"").expect("an entry");
        }
        let held = Directory::open(root.path()).expect("the root opens");
        let entries = held
            .usage_within(Usage::new(u64::MAX, 4))
            .expect("the tree is measured")
            .usage();
        assert_eq!(entries.entries(), 5, "one past the ceiling, and no further");
        assert!(entries.exceeds(Usage::new(u64::MAX, 4)));
        assert!(!entries.exceeds(Usage::new(u64::MAX, 5)));

        fs::write(root.path().join("big"), vec![1_u8; 256 * 1024]).expect("data");
        let bytes = held
            .usage_within(Usage::new(4096, u64::MAX))
            .expect("the tree is measured")
            .usage();
        assert!(bytes.exceeds(Usage::new(4096, u64::MAX)), "{bytes:?}");
        assert_eq!(Usage::default(), Usage::new(0, 0));
    }

    /// A node removed between the listing and its inspection is gone, which is
    /// not a refusal: a running writer deletes its own temporary files.
    #[test]
    fn usage_skips_a_node_removed_while_it_was_measured() {
        let root = TempDir::new().expect("a scratch root");
        fs::create_dir(root.path().join("going")).expect("a directory that will go");
        let held = Directory::open(root.path()).expect("the root opens");
        let going = root.path().join("going");
        BEFORE_USAGE_ENTRY.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || drop(fs::remove_dir(&going))));
        });
        let usage = held.usage_within(Usage::new(u64::MAX, u64::MAX));
        BEFORE_USAGE_ENTRY.with(|slot| *slot.borrow_mut() = None);
        assert_eq!(
            usage.expect("a vanished node is skipped").usage().entries(),
            0
        );
    }

    /// The same, when the directory goes between its inspection and the
    /// descent into it: it was counted as what it was, and nothing beneath it
    /// is there to count.
    #[test]
    fn usage_skips_a_directory_removed_before_its_descent() {
        let root = TempDir::new().expect("a scratch root");
        fs::create_dir(root.path().join("going")).expect("a directory that will go");
        let held = Directory::open(root.path()).expect("the root opens");
        let going = root.path().join("going");
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let counted = std::rc::Rc::clone(&calls);
        BEFORE_USAGE_ENTRY.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                counted.set(counted.get() + 1);
                if counted.get() == 2 {
                    fs::remove_dir(&going).expect("removed before the descent");
                }
            }));
        });
        let usage = held.usage_within(Usage::new(u64::MAX, u64::MAX));
        BEFORE_USAGE_ENTRY.with(|slot| *slot.borrow_mut() = None);
        assert_eq!(
            calls.get(),
            2,
            "once before the inspection, once before the descent"
        );
        assert_eq!(
            usage
                .expect("a vanished directory is skipped")
                .usage()
                .entries(),
            1
        );
    }

    /// What is closed to the walk is counted as itself and named, however deep
    /// it is, whether it cannot be opened or only cannot be searched; the rest
    /// is still counted.
    #[test]
    fn usage_counts_around_what_it_cannot_read_and_names_it() {
        for (mode, closed, entries) in [
            (0o000, "tmp/closed", 4),
            // Listed but not searched: its one entry is what refuses.
            (0o400, "tmp/closed/inside", 4),
        ] {
            let root = TempDir::new().expect("a scratch root");
            let directory = root.path().join("tmp/closed");
            fs::create_dir_all(&directory).expect("a directory");
            fs::create_dir(root.path().join("tmp/entered")).expect("a readable sibling");
            fs::write(directory.join("inside"), b"content").expect("content");
            fs::write(root.path().join("open"), vec![1_u8; 4096]).expect("content");
            fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).expect("closed");
            let held = Directory::open(root.path()).expect("the root opens");
            let measured = held.usage_within(Usage::new(u64::MAX, u64::MAX));
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o755)).expect("reopened");
            let measured = measured.expect("a closed directory is passed over");
            assert_eq!(measured.closed(), Some(Path::new(closed)));
            assert_eq!(measured.usage().entries(), entries);
            assert!(measured.usage().bytes() >= 4096);
            let reopened = held
                .usage_within(Usage::new(u64::MAX, u64::MAX))
                .expect("the tree is measured");
            assert_eq!(reopened.closed(), None);
            assert_eq!(reopened.usage().entries(), 5);
        }
    }

    /// Only a closed directory is passed over: a failing disk is not a tree
    /// that occupies less.
    #[test]
    fn a_report_passes_over_a_permission_refusal_and_nothing_else() {
        let refusal = |errno: nix::errno::Errno| super::pass_over_closed(errno.into());
        refusal(nix::errno::Errno::EACCES).expect("a closed directory is passed over");
        assert_eq!(
            refusal(nix::errno::Errno::EIO)
                .expect_err("a failed read is reported")
                .raw_os_error(),
            Some(nix::errno::Errno::EIO as i32)
        );
    }

    /// A held directory takes an exclusive advisory lock on itself, and a
    /// second description of the same directory cannot take it while the
    /// first holds it.
    #[test]
    fn a_held_directory_locks_itself_exclusively() {
        let root = TempDir::new().expect("a directory");
        let first = Directory::open(root.path()).expect("opens");
        let second = Directory::open(root.path()).expect("opens again");
        let held = first
            .try_lock_exclusive()
            .expect("asked")
            .expect("the first takes it");
        assert!(
            second.try_lock_exclusive().expect("asked").is_none(),
            "a live holder keeps it"
        );
        drop(held);
        assert!(
            second.try_lock_exclusive().expect("asked").is_some(),
            "and a released one is free"
        );
    }
}
