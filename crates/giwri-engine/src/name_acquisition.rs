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

use giwri_threshold::anchored_walk::{Directory, Exchanged, NodeIdentity};
use std::ffi::OsStr;
use std::fmt;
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

/// The refusal a substitution raises, as something a caller can recognise.
///
/// A caller has to be able to tell this apart from an ordinary refusal, because
/// the two are different statements about the world: the operating system
/// declining an unlink says the transition left residue, while a node swapped
/// out from under a proof says nobody can state what happened to whose node.
/// Reported as a message alone, both read as "something went wrong" and the
/// second one's whole meaning is lost.
///
/// `restored` is whether the stranger went back to the name it was created at.
/// Where it did, the directory is as it was found and the refusal is clean;
/// where it did not, a node is retained under a staging name and the caller is
/// answerable for saying so.
#[derive(Debug)]
pub(crate) struct Substituted {
    pub(crate) restored: bool,
    message: String,
}

impl fmt::Display for Substituted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Substituted {}

impl Substituted {
    fn refusal(restored: bool, message: String) -> io::Error {
        io::Error::other(Self { restored, message })
    }
}

/// Whether `error` reports a node substituted under this attempt's proof, and
/// whether the stranger was put back.
pub(crate) fn substituted(error: &io::Error) -> Option<bool> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Substituted>())
        .map(|substituted| substituted.restored)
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
/// path out that is not a successful acquire — with one exception, which is
/// the removal of the placeholder itself. The fallback path takes the
/// placeholder's own name for the occupant, so it unlinks the placeholder
/// before the move; a host that refuses *that* unlink leaves the placeholder
/// standing, and there is no honest cleanup to offer for it. Retrying the
/// removal that has just been refused is not one, and neither is reporting a
/// clearance that did not happen. What is left is an empty file, mode 0600,
/// under the private name the caller chose, which is a name the caller can
/// still account for. The one case where an
/// acquisition cannot be undone is reported as the acquisition it is rather
/// than as a refusal, which [`Acquired::Placeheld`] states.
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
    // Held across the window, and that is what makes the comparison below mean
    // anything. The occupant's device and inode were read from a *name*, and an
    // unlink frees that inode for immediate reuse — measured on ext4, a
    // remove-and-recreate gets the same number essentially every time — so a
    // stranger created at the contested name wears the pair this attempt just
    // recorded and `same_object` calls it the node that was observed. That is
    // the substitution this function exists to refuse, arriving through the
    // comparison meant to catch it. An open descriptor keeps the inode alive,
    // so nothing else can be given that number while this hold lasts, and the
    // pair therefore keeps naming the node it was read from.
    let occupant = match held.hold(contested) {
        Ok(occupant) => occupant,
        Err(error) => {
            discard_placeholder(held, private);
            return Err(error);
        }
    };
    let pinned = occupant.identity();
    // The hold was taken after the observation, so the two are proved to be one
    // node before the window opens; a replacement made in between is refused
    // here rather than carried past as a proof about the wrong object.
    if !observed.names_object(pinned) {
        discard_placeholder(held, private);
        return Err(Substituted::refusal(
            true,
            "the entry at the contested name was replaced between observing it and holding it, so what was observed is no longer there".to_owned(),
        ));
    }

    held.remove(private, false)?;
    ops.rename(held, contested, private)?;
    // Past this rename the occupant is under the staging name, so every way
    // out of this function has to say what became of it. A read refused here
    // cannot `?` its way out any more than the mismatch below can: that would
    // hand the caller an ordinary refusal — nothing happened — over a node
    // this attempt had already moved and nobody was left to move back.
    let staged = match ops.identity(held, private) {
        Ok(staged) => staged,
        Err(unread) => return Err(restored(held, contested, private, ops, unread)),
    };
    if staged.is_some_and(|moved| moved.names_object(pinned)) {
        return Ok(Acquired::Vacated);
    }
    Err(match ops.rename(held, private, contested) {
        Ok(()) => Substituted::refusal(
            true,
            "the entry at the contested name was replaced between observing it and taking it aside, so what moved was not what was observed and it was put back".to_owned(),
        ),
        Err(refused) => Substituted::refusal(
            false,
            format!(
                "the entry at the contested name was replaced between observing it and taking it aside, and the replacement could not be put back, so it is retained at {}: {refused}",
                private.to_string_lossy()
            ),
        ),
    })
}

/// The refusal for a move the fallback made and then could not read, once the
/// move has been put back — or once putting it back has failed too.
///
/// The move was this attempt's own and the node under the staging name is the
/// one it took, whoever that node turns out to belong to; what is missing is
/// only the reading that would have proved it. So the undo is the same rename
/// the mismatch arm performs, and it means the same thing: with the occupant
/// back at the name it was found under, nothing happened and `unread` — the
/// operating system's own refusal — is the whole of what the caller hears.
/// Where the restore is refused as well the answer is the protocol's other
/// one, a node retained under a staging name and named there, because a caller
/// told only about the failed read would never learn there was anything left
/// standing.
fn restored(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    ops: &dyn Mutations,
    unread: io::Error,
) -> io::Error {
    match ops.rename(held, private, contested) {
        Ok(()) => unread,
        Err(refused) => Substituted::refusal(
            false,
            format!(
                "the entry taken aside from the contested name could not be read there ({unread}), and it could not be put back either, so it is retained at {}: {refused}",
                private.to_string_lossy()
            ),
        ),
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

    /// A fallback script that recycles the contested name's inode inside the
    /// window, which is what an ordinary remove-and-recreate does.
    ///
    /// The replacement is made immediately before the rename that takes the
    /// occupant aside — the window `vacated` documents and cannot close — and
    /// it is made by unlinking and recreating rather than by moving a node in,
    /// because that is the case a device-and-inode comparison cannot see: the
    /// allocator hands the just-freed inode straight back. Measured on ext4,
    /// it does so essentially always.
    struct RecyclingRacer {
        forced: Cell<bool>,
    }

    impl RecyclingRacer {
        fn new() -> Self {
            Self {
                forced: Cell::new(false),
            }
        }
    }

    impl Mutations for RecyclingRacer {
        fn exchange(
            &self,
            _directory: &Directory,
            _a: &OsStr,
            _b: &OsStr,
        ) -> io::Result<Exchanged> {
            // The fallback is the path under test, so this stands in for a
            // filesystem that has no atomic exchange to offer.
            Ok(Exchanged::Unsupported)
        }

        fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
            if !self.forced.replace(true) {
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.remove(from, false);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.create_file(from, b"a stranger's node\n", 0o644);
            }
            directory.rename_within(from, to)
        }
    }

    /// The fallback refuses a replacement that reused the occupant's inode.
    ///
    /// A device and inode pair read from a *name* cannot answer this: the
    /// number is recycled the moment the occupant is unlinked, so a stranger
    /// created at the same name wears the same pair and the comparison calls
    /// it the node that was observed. The occupant is therefore held open
    /// across the window, which is what makes the pair mean something — an
    /// inode cannot be reused while a descriptor keeps it alive — so the
    /// stranger is necessarily a different object and is seen to be one.
    #[test]
    fn a_replacement_that_recycled_the_occupants_inode_is_still_refused() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &RecyclingRacer::new(),
        )
        .expect_err("a stranger wearing the occupant's inode is not the occupant");

        assert!(
            refused
                .to_string()
                .contains("was replaced between observing it"),
            "the refusal is the substitution one: {refused}"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"a stranger's node\n"[..]),
            "the stranger goes back to the name it was created at"
        );
        assert!(
            standing(&held, "private").is_none(),
            "and nothing is left under this attempt's staging name"
        );
    }

    /// A fallback script answering the identity read with some *other* node's.
    ///
    /// Which is what the observation looks like when the contested name changed
    /// underneath it: the pair describes a node, and the node it describes is
    /// not the one standing there now.
    struct MisreadOccupant<'a> {
        answer: &'a Directory,
        name: &'a str,
    }

    impl Mutations for MisreadOccupant<'_> {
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
            self.answer.entry_identity(OsStr::new(self.name))
        }
    }

    /// An occupant that was already gone when the hold was taken is refused,
    /// and the placeholder does not outlive the refusal.
    #[test]
    fn an_occupant_that_cannot_be_held_is_a_refusal_that_clears_its_placeholder() {
        let root = TempDir::new().expect("a temporary root");
        // Only the decoy exists; the observation will describe it while the
        // contested name stands for nothing, so the hold has nothing to open.
        std::fs::write(root.path().join(DECOY), b"a racer's own file\n").expect("the racer's own");
        let held = Directory::open(root.path()).expect("the directory opens");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &MisreadOccupant {
                answer: &held,
                name: DECOY,
            },
        )
        .expect_err("nothing stands at the contested name to hold");

        assert_eq!(refused.raw_os_error(), Some(Errno::ENOENT as i32));
        assert!(
            standing(&held, "private").is_none(),
            "the placeholder was cleared"
        );
    }

    /// A node replaced between the observation and the hold is refused there,
    /// rather than carried past as a proof about the wrong object.
    #[test]
    fn a_replacement_made_before_the_hold_is_refused_at_the_hold() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            // The observation answers with the decoy's identity, so what the
            // hold pins is provably not what was observed.
            &MisreadOccupant {
                answer: &held,
                name: DECOY,
            },
        )
        .expect_err("what was observed is not what is standing there");

        assert!(
            refused
                .to_string()
                .contains("replaced between observing it and holding it"),
            "the refusal is the pre-window one: {refused}"
        );
        assert_eq!(
            substituted(&refused),
            Some(true),
            "and it is recognisable as a substitution whose node stayed put"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"the occupant\n"[..]),
            "nothing was moved"
        );
        assert!(
            standing(&held, "private").is_none(),
            "and the placeholder was cleared"
        );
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

    /// A fallback script that reads the contested name and then refuses to
    /// read the staging name the move puts the occupant under.
    ///
    /// The first read has to succeed, or the attempt never mutates anything
    /// and the window this scripts is never opened. It is the *second* read —
    /// the one that proves what arrived under the private name — that is
    /// refused, at the one moment where the occupant is no longer where it was
    /// found and not yet proved to be anywhere.
    struct UnreadableStaging {
        private: &'static str,
        refuse_restore: bool,
        renames: Cell<usize>,
    }

    impl UnreadableStaging {
        fn new(private: &'static str, refuse_restore: bool) -> Self {
            Self {
                private,
                refuse_restore,
                renames: Cell::new(0),
            }
        }
    }

    impl Mutations for UnreadableStaging {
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
            if index == 1 && self.refuse_restore {
                return Err(io::Error::from_raw_os_error(Errno::EXDEV as i32));
            }
            directory.rename_within(from, to)
        }

        fn identity(
            &self,
            directory: &Directory,
            name: &OsStr,
        ) -> io::Result<Option<NodeIdentity>> {
            if name == OsStr::new(self.private) {
                return Err(io::Error::from_raw_os_error(Errno::EIO as i32));
            }
            directory.entry_identity(name)
        }
    }

    /// A move the fallback cannot read afterwards is put back, and then the
    /// refusal is the read's own.
    ///
    /// The occupant was already under the staging name when the read was
    /// refused, so returning that refusal as it stood would have told the
    /// caller nothing happened while the node it is answerable for sat under a
    /// name only this attempt knew.
    #[test]
    fn a_move_the_fallback_cannot_read_is_put_back_before_it_is_refused() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &UnreadableStaging::new("private", false),
        )
        .expect_err("what moved could not be read where it moved to");

        assert_eq!(
            refused.raw_os_error(),
            Some(Errno::EIO as i32),
            "with the move undone the read's own refusal is the whole answer: {refused}"
        );
        assert_eq!(
            standing(&held, "contested").as_deref(),
            Some(&b"the occupant\n"[..]),
            "the occupant is back where it was found"
        );
        assert!(
            standing(&held, "private").is_none(),
            "and nothing is left under this attempt's staging name"
        );
    }

    /// One that cannot be put back either is retained by name rather than
    /// silently stranded.
    #[test]
    fn a_move_that_cannot_be_read_or_put_back_is_retained_by_name() {
        let root = TempDir::new().expect("a temporary root");
        let held = occupied(&root, "contested");

        let refused = acquire(
            &held,
            OsStr::new("contested"),
            OsStr::new("private"),
            &UnreadableStaging::new("private", true),
        )
        .expect_err("what moved could be neither read nor put back");

        assert!(
            refused.to_string().contains("retained at private"),
            "the refusal names the staging path it is retained at: {refused}"
        );
        assert_eq!(
            substituted(&refused),
            Some(false),
            "and says the directory is not as it was found"
        );
        assert_eq!(
            standing(&held, "private").as_deref(),
            Some(&b"the occupant\n"[..]),
            "the occupant is retained rather than deleted on a guess"
        );
        assert!(
            standing(&held, "contested").is_none(),
            "and the name it was taken from stands empty"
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
