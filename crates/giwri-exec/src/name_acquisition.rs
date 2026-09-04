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
/// holds nothing among them. Nothing is left behind by a refusal: the
/// placeholder is cleared on every path out that is not a successful acquire.
pub(crate) fn acquire(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    ops: &dyn Mutations,
) -> io::Result<Acquired> {
    held.create_file(private, &[], PLACEHOLDER_MODE)
        .map_err(|refused| io::Error::other(refused.error().to_string()))?;
    match ops.exchange(held, contested, private) {
        Ok(Exchanged::Performed) => Ok(Acquired::Placeheld(held.entry_identity(contested)?)),
        Ok(Exchanged::Unsupported) => {
            held.remove(private, false)?;
            ops.rename(held, contested, private)?;
            Ok(Acquired::Vacated)
        }
        Err(error) => {
            #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
            let _ = held.remove(private, false);
            Err(error)
        }
    }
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
