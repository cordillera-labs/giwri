//! The exchange-acquire protocol: taking a contested name under a private one,
//! so that a proof about what stands there and the act that follows address the
//! same object rather than the same *name*.
//!
//! Two callers need it, for the same reason and in the same shape. Publication
//! displaces what stands at a destination and settles it afterwards; runtime
//! cache reclamation stages an assessed entry aside and removes it afterwards.
//! Both prove an identity and then act on it, and in a directory another
//! process may write to, the gap between the two is where a concurrent writer's
//! replacement gets moved or deleted on the strength of a proof about somebody
//! else's node. The protocol closes it, and it lives here rather than in either
//! caller so there is one of it.
//!
//! What the protocol does *not* claim is stated in
//! `docs/execution-sandbox-isolation.md`'s threat model, which this module does
//! not restate: a same-user adversary is out of the model, and what is closed
//! here is the ordinary concurrent-writer race between cooperating processes
//! and the accidental collisions that look like one.

use crate::anchored_walk::{Directory, Exchanged, NodeIdentity};
use std::ffi::OsStr;
use std::io;

/// The filesystem operations the apply and its rollback go through.
///
/// Every one of them is a rename or an unlink, and every one of them is the
/// step whose *failure* the attempt has to survive honestly: an `EXDEV` that
/// should be impossible, an `ENOTEMPTY` on a directory that grew an entry
/// between the plan and the rename, a rollback restore refused because a
/// concurrent writer took the path back. None of those can be provoked by
/// permissions a test may set, because every rename here shares one directory
/// and one filesystem — which is exactly why they arrive through a seam the
/// tests can substitute. The production caller passes [`HostMutations`] and
/// nothing else does.
pub(crate) trait Mutations {
    /// Lets tests stage a concurrent replacement immediately before GIWRI
    /// takes the occupant it is about to displace.
    fn before_displace(&self, _directory: &Directory, _name: &OsStr) {}

    /// Lets tests stage a concurrent replacement of this attempt's own
    /// placeholder, in the one window the acquire protocol cannot close.
    fn before_vacating(&self, _directory: &Directory, _name: &OsStr) {}

    /// Lets tests stage a concurrent writer at the destination name a
    /// displacement has just freed — which is a name standing empty until the
    /// placement that follows takes it.
    fn after_displacing(&self, _directory: &Directory, _name: &OsStr) {}

    /// Renames `from` to `to` inside `directory`, never over an occupant.
    ///
    /// Defaulted to the operating system's own, like every operation here: a
    /// script exists to bend *one* step, and one that had to restate the other
    /// two would be saying something about them it does not mean.
    fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
        directory.rename_within(from, to)
    }

    /// Swaps what `a` and `b` refer to, in one operation, where the filesystem
    /// has one.
    ///
    /// Behind the seam because the fallback path — a filesystem with no such
    /// operation — is a path the tests have to be able to take on a filesystem
    /// that does have one.
    fn exchange(&self, directory: &Directory, a: &OsStr, b: &OsStr) -> io::Result<Exchanged> {
        directory.exchange_within(a, b)
    }

    /// Removes `name` from `directory`.
    fn remove(&self, directory: &Directory, name: &OsStr, is_directory: bool) -> io::Result<()> {
        directory.remove(name, is_directory)
    }

    /// The no-follow identity of `name` in `directory`, or `None` for a name
    /// that holds nothing.
    ///
    /// Behind the seam for the reason the renames are: this is a read the
    /// acquisition has to *survive*, not merely perform. The occupant's
    /// identity is what the fallback compares across its unprotected window and
    /// what the exchange path records for the placeholder, and a refusal of
    /// either read puts the protocol in a state it has to report honestly
    /// rather than propagate. No permission a test can set refuses one `fstat`
    /// in a directory it can otherwise write, so the case arrives here or it is
    /// never exercised at all.
    ///
    /// The placeholder bookkeeping deliberately stays outside this seam — see
    /// [`vacate`] — so what travels through it is the identity of the
    /// *occupant*, which is the transition's own business.
    fn identity(&self, directory: &Directory, name: &OsStr) -> io::Result<Option<NodeIdentity>> {
        directory.entry_identity(name)
    }
}

/// The operations as the operating system performs them.
pub(crate) struct HostMutations;

impl Mutations for HostMutations {}

/// How a contested name was taken under a private one.
///
/// # The exchange-acquire protocol
///
/// Proving that a name still refers to the node this attempt is answerable
/// for, and then acting on that name, is two operations with a window between
/// them — and in a destination directory other processes may write to, that
/// window is where a concurrent writer's replacement gets deleted, displaced,
/// or settled away as though it were ours. No amount of care in the proof
/// closes it, because the proof and the act address the same *name* and the
/// name is what the racer controls.
///
/// So the name stops being what the act addresses. A private placeholder is
/// created in the same held directory, and `renameat2(…, RENAME_EXCHANGE)`
/// swaps the two in one kernel operation. Whatever occupied the contested name
/// is now under a name only this attempt knows; the placeholder stands where it
/// was, so at no instant is the contested name empty. The occupant can then be
/// inspected at leisure — identity, content witness, anything — because the
/// inspection no longer addresses a name anything is racing for. Proven ours,
/// it is acted on under the private name. Not ours, it is exchanged back, which
/// cannot be refused for occupancy because both names exist.
///
/// `RENAME_EXCHANGE` is Linux 3.15 and up, on ext4, btrfs, xfs, and tmpfs among
/// others — but not on every filesystem a destination can live on. Availability
/// is therefore probed the way the walk probes `openat2`: by attempting the
/// operation and reading `EINVAL`/`ENOSYS`/`EOPNOTSUPP` as absence rather than
/// as failure. Where it is absent the fallback is a plain no-replace rename
/// aside, which is equally atomic in the *move* — nothing is ever destroyed —
/// but whose restore can be refused by a name a racer has re-occupied. That
/// case is reported as a retained entry naming its staging path, never as a
/// clean result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Acquired {
    /// Exchanged. This attempt's placeholder stands at the contested name,
    /// with the identity recorded here — `None` where even that could not be
    /// read, which makes the placeholder unprovable and therefore unremovable.
    ///
    /// The unreadable case is reached two ways and means the same thing in
    /// both. The name may hold nothing, which is a racer that removed the
    /// placeholder between the exchange and the read. Or the read itself may
    /// have been refused and the exchange that would have undone it refused
    /// too, in which case the acquisition *completed* and could not be taken
    /// back: the occupant is staged under the private name and the placeholder
    /// stands at the contested one. Reporting that as a clean refusal would
    /// hide filesystem state the caller is now answerable for, so it is
    /// reported as what it is — an acquisition whose placeholder cannot be
    /// proved, which [`vacate`] refuses to remove rather than deleting
    /// something it cannot identify.
    Placeheld(Option<NodeIdentity>),
    /// Moved aside. The contested name is free.
    Vacated,
}

/// The mode this attempt's placeholders are created with: readable and
/// writable by their owner and by nobody else, because nothing is ever meant to
/// read one.
pub(crate) const PLACEHOLDER_MODE: u32 = 0o600;

/// Takes whatever stands at `contested` under `private`, atomically.
///
/// See [`Acquired`] for why. On return the occupant is under `private` and can
/// be inspected without racing anything; the contested name holds this
/// attempt's placeholder, or nothing where the exchange was unavailable.
///
/// # Errors
///
/// Returns the operating system's refusal, `ENOENT` for a contested name that
/// holds nothing among them, and a refusal of its own on the fallback path for
/// an occupant a racer replaced in the unprotected window — see [`vacated`].
/// Nothing is left behind by a refusal: the placeholder is cleared on every
/// path out that is not a successful acquire. The one case where an acquisition
/// cannot be undone is reported as the acquisition it is rather than as a
/// refusal, which [`Acquired::Placeheld`] states.
pub(crate) fn acquire(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    ops: &dyn Mutations,
) -> io::Result<Acquired> {
    held.create_file(private, &[], PLACEHOLDER_MODE)
        .map_err(|refused| io::Error::other(refused.error().to_string()))?;
    match ops.exchange(held, contested, private) {
        Ok(Exchanged::Performed) => placeheld(held, contested, private, ops),
        Ok(Exchanged::Unsupported) => vacated(held, contested, private, ops),
        Err(error) => {
            discard_placeholder(held, private);
            Err(error)
        }
    }
}

/// Removes a placeholder whose refusal there is nothing left to do about.
///
/// Every caller is already on its way out with a refusal of its own, and one
/// that swapped its own error for the cleanup's would be reporting the
/// janitor's complaint instead of what actually went wrong.
fn discard_placeholder(held: &Directory, private: &OsStr) {
    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    let _ = held.remove(private, false);
}

/// Finishes an exchange that has already happened, by reading what it took.
///
/// The exchange is the acquisition: once it returns, the occupant is under the
/// private name and this attempt's placeholder stands at the contested one,
/// and that is true whether or not the read that follows succeeds. So the read
/// cannot be allowed to `?` its way out. Doing that returned the operating
/// system's refusal to a caller whose documented reading of a refusal is that
/// nothing happened — while a staged occupant and a live placeholder stood in
/// the directory, invisible to the rollback the caller never got to record.
///
/// What is attempted first is the undo, and it is attempted with the same
/// operation that did the deed: exchanging the two names back puts the occupant
/// where it was found and the placeholder back under the private name, and
/// cannot be refused for occupancy because both names exist. That succeeding
/// makes the refusal honest again — nothing happened, and the original error is
/// what the caller hears.
///
/// Where the undo cannot be established the acquisition stands, and saying so
/// is the only truthful answer left. See [`Acquired::Placeheld`].
fn placeheld(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    ops: &dyn Mutations,
) -> io::Result<Acquired> {
    let error = match ops.identity(held, contested) {
        Ok(identity) => return Ok(Acquired::Placeheld(identity)),
        Err(error) => error,
    };
    if matches!(
        ops.exchange(held, contested, private),
        Ok(Exchanged::Performed)
    ) {
        discard_placeholder(held, private);
        return Err(error);
    }
    Ok(Acquired::Placeheld(None))
}

/// Takes the occupant aside where the filesystem has no atomic exchange.
///
/// The move itself is safe — `RENAME_NOREPLACE` destroys nothing — but the
/// contested name stands unprotected between clearing the placeholder and the
/// rename, and that gap is a window a concurrent writer can remove and refill.
/// The rename would then take the *replacement* aside and report a clean
/// `Vacated`, and the caller would go on to remove or restore it on the
/// strength of a proof about the node it saw before. Which is the exact
/// substitution this whole protocol exists to refuse, arriving by the one path
/// the exchange does not cover.
///
/// It cannot be closed — there is no atomic primitive here to close it with —
/// so it is *detected* instead. The occupant is identified before the window
/// opens and the node that arrived under the private name is identified after
/// it, and the two must be the same object. Sameness of the object and not of
/// the leaf, because this caller moved the node itself and a rename moves a
/// change time by definition; [`NodeIdentity::same_object`] states that rule.
///
/// A mismatch is somebody else's node under this attempt's staging name, so it
/// goes back: renamed to the contested name it came from, which restores the
/// directory and leaves the refusal clean. Where the contested name has been
/// re-occupied again the restore is refused, and then the node is *retained* —
/// named by its staging path in the refusal, in the protocol's own vocabulary
/// for a fallback restore a racer took the path back from, rather than deleted
/// on a guess about whose it was.
fn vacated(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    ops: &dyn Mutations,
) -> io::Result<Acquired> {
    let observed = match ops.identity(held, contested) {
        Ok(Some(identity)) => identity,
        Ok(None) => {
            discard_placeholder(held, private);
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the contested name held nothing to take aside",
            ));
        }
        Err(error) => {
            discard_placeholder(held, private);
            return Err(error);
        }
    };
    held.remove(private, false)?;
    ops.rename(held, contested, private)?;
    let staged = ops.identity(held, private)?;
    if staged.is_some_and(|moved| moved.same_object(&observed)) {
        return Ok(Acquired::Vacated);
    }
    Err(match ops.rename(held, private, contested) {
        Ok(()) => io::Error::other(
            "the entry at the contested name was replaced between observing it and taking it              aside, so what moved was not what was observed and it was put back",
        ),
        Err(refused) => io::Error::other(format!(
            "the entry at the contested name was replaced between observing it and taking it              aside, and the replacement could not be put back, so it is retained at {}: {refused}",
            private.to_string_lossy()
        )),
    })
}

/// Puts an acquired occupant back where it was found.
///
/// # Errors
///
/// Returns the operating system's refusal. On the fallback path that includes
/// `EEXIST`, for a contested name a racer has re-occupied since the move — the
/// one thing the exchange path cannot be refused for.
pub(crate) fn release(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    acquired: Acquired,
    ops: &dyn Mutations,
) -> io::Result<()> {
    if matches!(acquired, Acquired::Placeheld(_)) {
        // One operation puts the occupant back and takes the placeholder back,
        // and both names exist, so there is nothing for it to be refused over.
        performed(ops.exchange(held, contested, private))?;
        return held.remove(private, false);
    }
    ops.rename(held, private, contested)
}

/// Frees the contested name of an acquisition this attempt is keeping.
///
/// # Errors
///
/// Returns the operating system's refusal, and a refusal of its own for a
/// placeholder that is no longer the one this attempt put there. That is the
/// one destructive act in the protocol that cannot be made atomic — the
/// placeholder is removed by name — so it is proved rather than assumed, and
/// refuses rather than deleting something it cannot identify.
pub(crate) fn vacate(
    held: &Directory,
    contested: &OsStr,
    acquired: Acquired,
    ops: &dyn Mutations,
) -> io::Result<()> {
    let Acquired::Placeheld(placeholder) = acquired else {
        return Ok(());
    };
    ops.before_vacating(held, contested);
    if held.entry_identity(contested)? != placeholder {
        return Err(io::Error::other(
            "this attempt's own placeholder was replaced before it could be cleared, so the \
             name was left holding whatever stands there",
        ));
    }
    // Not through the [`Mutations`] seam. That seam scripts the moves and
    // removals of the *transition* — the nodes a publication displaces, places,
    // and settles — and a script written about those should not also be
    // answering for the private bookkeeping of the protocol that carries them.
    // A placeholder is an empty file this attempt created two syscalls ago
    // under a name nothing else has seen.
    held.remove(contested, false)
}

/// An exchange this protocol has already seen work once, so its absence now is
/// a fault rather than an answer.
pub(crate) fn performed(answer: io::Result<Exchanged>) -> io::Result<()> {
    match answer? {
        Exchanged::Performed => Ok(()),
        Exchanged::Unsupported => Err(io::Error::other(
            "the atomic exchange that took this entry is no longer available, so it could not be \
             put back the same way",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use posix::errno::Errno;
    use std::cell::Cell;
    use tempfile::TempDir;

    /// A directory with one occupant standing at the contested name, and a
    /// second node standing aside for the scripts that need a racer's own.
    ///
    /// The racer's node exists from the start rather than being written in the
    /// window it is used in, and that is the point: a node created where one
    /// was just removed can be handed the freed inode back in the same tick,
    /// and a test whose two nodes might share an inode would be asking the
    /// identity comparison a question it cannot answer. Two nodes that existed
    /// at once are two objects, always.
    fn occupied(root: &TempDir, contested: &str) -> Directory {
        std::fs::write(root.path().join(contested), b"the occupant\n").expect("the occupant");
        std::fs::write(root.path().join(DECOY), b"a racer's own file\n").expect("the racer's own");
        Directory::open(root.path()).expect("the directory opens")
    }

    /// The name the racer's node waits under until a script moves it into
    /// place.
    const DECOY: &str = "the-racers-own";

    /// What stands at `name`, as bytes, or nothing.
    fn standing(held: &Directory, name: &str) -> Option<Vec<u8>> {
        held.read_file(OsStr::new(name))
            .ok()
            .map(|(bytes, _)| bytes)
    }

    /// A script that refuses the identity reads, and optionally the exchange
    /// that would undo an acquisition those reads could not finish.
    ///
    /// The first exchange is the acquisition and always happens: the point of
    /// the script is a protocol standing *after* a completed exchange with no
    /// way to read what it took. The second is the undo.
    struct RefusedIdentity {
        undo: bool,
        exchanges: Cell<usize>,
    }

    impl RefusedIdentity {
        fn new(undo: bool) -> Self {
            Self {
                undo,
                exchanges: Cell::new(0),
            }
        }
    }

    impl Mutations for RefusedIdentity {
        fn exchange(&self, directory: &Directory, a: &OsStr, b: &OsStr) -> io::Result<Exchanged> {
            let index = self.exchanges.get();
            self.exchanges.set(index + 1);
            if index == 1 && !self.undo {
                return Err(io::Error::from_raw_os_error(Errno::EIO as i32));
            }
            directory.exchange_within(a, b)
        }

        fn identity(
            &self,
            _directory: &Directory,
            _name: &OsStr,
        ) -> io::Result<Option<NodeIdentity>> {
            Err(io::Error::from_raw_os_error(Errno::EIO as i32))
        }
    }

    /// An acquisition whose identity read is refused, and whose undo works, is
    /// a refusal that left the directory as it found it.
    #[test]
    fn an_undone_acquisition_is_a_clean_refusal() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &RefusedIdentity::new(true),
        )
        .expect_err("the identity read was refused");

        assert_eq!(refused.raw_os_error(), Some(Errno::EIO as i32));
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"the occupant\n"[..]),
            "the occupant is back where it was found"
        );
        assert!(
            standing(&held, "private").is_none(),
            "and the placeholder was cleared"
        );
    }

    /// One whose undo is refused too *completed*, and says so, because the
    /// caller is answerable for the state it left standing.
    #[test]
    fn an_acquisition_that_cannot_be_undone_reports_itself() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let acquired = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &RefusedIdentity::new(false),
        )
        .expect("the acquisition stands and is reported rather than refused");

        assert_eq!(
            acquired,
            Acquired::Placeheld(None),
            "an unprovable placeholder, which vacate refuses to remove"
        );
        assert_eq!(
            standing(&held, "private").as_deref(),
            Some(&b"the occupant\n"[..]),
            "the occupant is staged under the private name"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b""[..]),
            "and this attempt's placeholder stands at the contested name"
        );

        let refused = vacate(&held, OsStr::new("contested"), acquired, &HostMutations)
            .expect_err("a placeholder that cannot be proved is never removed");
        assert!(
            refused.to_string().contains("replaced"),
            "and the refusal says why: {refused}"
        );
    }

    /// The fallback path, scripted: no exchange, and a writer who replaces the
    /// occupant in the window the fallback cannot close.
    struct Fallback {
        replace: bool,
        refuse_restore: Cell<bool>,
        renames: Cell<usize>,
    }

    impl Mutations for Fallback {
        fn exchange(
            &self,
            _directory: &Directory,
            _a: &OsStr,
            _b: &OsStr,
        ) -> io::Result<Exchanged> {
            Ok(Exchanged::Unsupported)
        }

        fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
            let index = self.renames.get();
            self.renames.set(index + 1);
            if index == 0 && self.replace {
                // The concurrent writer, in the gap between the observation
                // and the move: the name is emptied and refilled, so what the
                // rename below takes aside is somebody else's node.
                directory.remove(from, false)?;
                directory.rename_within(OsStr::new(DECOY), from)?;
            }
            if index == 1 && self.refuse_restore.get() {
                return Err(io::Error::from_raw_os_error(Errno::EXDEV as i32));
            }
            directory.rename_within(from, to)
        }
    }

    impl Fallback {
        fn new(replace: bool, refuse_restore: bool) -> Self {
            Self {
                replace,
                refuse_restore: Cell::new(refuse_restore),
                renames: Cell::new(0),
            }
        }
    }

    /// Undisturbed, the fallback takes the occupant aside and says so.
    #[test]
    fn the_fallback_takes_the_observed_occupant_aside() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let acquired = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &Fallback::new(false, false),
        )
        .expect("the fallback acquires");

        assert_eq!(acquired, Acquired::Vacated);
        assert_eq!(
            standing(&held, "private").as_deref(),
            Some(&b"the occupant\n"[..]),
            "the node that was observed is the node that moved"
        );
        assert!(
            standing(&held, "contested").is_none(),
            "and the name is free"
        );
    }

    /// Disturbed, it refuses and puts the stranger's node back.
    #[test]
    fn a_replacement_taken_by_the_fallback_is_put_back() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &Fallback::new(true, false),
        )
        .expect_err("what moved was not what was observed");

        assert!(
            refused.to_string().contains("put back"),
            "the refusal says what became of it: {refused}"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"a racer's own file\n"[..]),
            "the racer's node is back under the name it was written at"
        );
        assert!(
            standing(&held, "private").is_none(),
            "and nothing is left under this attempt's staging name"
        );
    }

    /// Disturbed, and refused the restore, it retains rather than deletes.
    #[test]
    fn a_replacement_that_cannot_be_put_back_is_retained_by_name() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &Fallback::new(true, true),
        )
        .expect_err("what moved was not what was observed");

        assert!(
            refused.to_string().contains("retained at private"),
            "the refusal names the staging path it is retained at: {refused}"
        );
        assert_eq!(
            standing(&held, "private").as_deref(),
            Some(&b"a racer's own file\n"[..]),
            "the racer's node is retained rather than deleted on a guess"
        );
    }

    /// A contested name holding nothing is refused before the placeholder is
    /// cleared, and the placeholder goes with the refusal.
    #[test]
    fn a_contested_name_holding_nothing_is_refused_cleanly() {
        let root = TempDir::new().expect("a temporary root");
        let held = Directory::open(root.path()).expect("the directory opens");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &Fallback::new(false, false),
        )
        .expect_err("there was nothing to take aside");

        assert_eq!(refused.kind(), io::ErrorKind::NotFound);
        assert!(
            standing(&held, "private").is_none(),
            "and the placeholder was cleared"
        );
    }

    /// A refused identity read on the fallback path clears the placeholder too.
    #[test]
    fn a_refused_observation_on_the_fallback_path_leaves_nothing() {
        struct Unreadable;
        impl Mutations for Unreadable {
            fn exchange(
                &self,
                _directory: &Directory,
                _a: &OsStr,
                _b: &OsStr,
            ) -> io::Result<Exchanged> {
                Ok(Exchanged::Unsupported)
            }
            fn identity(
                &self,
                _directory: &Directory,
                _name: &OsStr,
            ) -> io::Result<Option<NodeIdentity>> {
                Err(io::Error::from_raw_os_error(Errno::EIO as i32))
            }
        }

        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &Unreadable,
        )
        .expect_err("the occupant could not be observed");

        assert_eq!(refused.raw_os_error(), Some(Errno::EIO as i32));
        assert!(
            standing(&held, "private").is_none(),
            "and the placeholder was cleared"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"the occupant\n"[..]),
            "and the occupant was never moved"
        );
    }
}
