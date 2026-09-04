//! The two publication modes that displace existing destination state, and the
//! machinery §15 of `docs/state-transition-and-dataflow-semantics.md` surrounds
//! them with.
//!
//! Safe Publish creates and refuses; it never overwrites and never deletes, so
//! it has no displaced pre-state to preserve. `--mode merge` (§13.2) and
//! `--mode force` (§13.3) do displace, and the whole of this module is the
//! obligation that follows from that:
//!
//! > **GIWRI must not irreversibly unlink or overwrite mutable state under its
//! > control until the exact displaced state is recoverable through recorded
//! > immutable GIWRI content.**
//!
//! # The order the transition runs in, and why each step is where it is
//!
//! 1. **Resolve the operands.** The source tree, and — when given — the base
//!    tree, are flattened into path-keyed projections through the same
//!    availability-checked expansion safe Publish plans with. A value that
//!    cannot be produced refuses the whole attempt before anything external is
//!    touched.
//! 2. **Refuse a destination that is engine state.** A destination that equals,
//!    contains, or lies beneath the project's engine-private root is refused
//!    *before* preservation, because preserving it would ingest the content
//!    store into itself and force could then delete the engine out from under
//!    the attempt recording the deletion.
//! 3. **Preserve.** The current destination subtree becomes an immutable CAS
//!    tree through [`preserve_anchored`], under the operator-anchored
//!    [`ReservedNamePolicy::EveryDepth`] reading, so a destination that happens
//!    to contain whole projects never reads their engine-private storage. The
//!    preservation is **grant-independent**: the project's authored `[capture]`
//!    boundary governs what a Capture of the *project* takes, and has no
//!    authority to make somebody else's file unrecoverable. Preservation is the
//!    data-loss law, which is absolute.
//! 4. **Merge, purely.** Three-way resolution over the three projections and
//!    nothing else — no filesystem, no host tooling, no clock. A conflict
//!    records [`crate::PublishAttemptOutcome::MergeConflicted`] with the
//!    destination untouched. A success becomes an immutable merged tree, and
//!    that tree is preserved **before** the first destination byte moves.
//! 5. **Apply.** Every replacement is built beside its destination under a
//!    reserved per-process staging name — in the destination's *own* directory,
//!    so no rename ever crosses a filesystem — the displaced node is renamed
//!    aside, and the staged node is renamed in. Deletions rename aside too.
//!    Nothing is unlinked until the whole set has established.
//! 6. **Verify, then record.** The managed projection is re-observed through
//!    the descriptors the apply held and compared against what was intended.
//!
//! # Rollback can never destroy state
//!
//! A failure part-way through the apply undoes what it did, in reverse: what
//! the attempt placed is removed, and what it displaced is renamed back with
//! `RENAME_NOREPLACE`. The exclusivity is the point. A rollback path found
//! occupied is a concurrent writer's file, and overwriting it to restore GIWRI's
//! own idea of the pre-state would be precisely the data loss this module
//! exists to prevent. So the restore is refused, the attempt terminalizes
//! `publish_ambiguous` naming the path, and the displaced node stays intact at
//! its staging name — recorded in the attempt, and recoverable from the CAS
//! besides.

use crate::anchored_walk::{
    Directory, Exchanged, NodeCreation, NodeIdentity, NodeState, ReservedNamePolicy,
};
use crate::capture_walk::{CaptureBoundary, CaptureError, preserve_anchored_at};
use crate::materialization_cache::MaterializationCache;
use crate::publish::{PlannedNode, PublishFailure, Refusal, Refused as _};
use giwri_core::{ContentDigest, DigestDomain, TreeEntry, TreeEntryKind, TreeRecord};
use giwri_definition::Capture;
use giwri_store::{ContentStore, PhysicalObjectStore, Preserved, StoreError};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// One destination state, keyed by the path relative to the destination root.
pub(crate) type Projection = BTreeMap<PathBuf, PlannedNode>;

/// The prefix every staging name this module mints wears.
///
/// It is engine-private and never authored: nothing reads it back, and the only
/// process that removes one is either the process that made it or a later
/// publish to the same destination finding residue its owner did not survive to
/// clear.
const STAGING: &str = ".giwri-publish.";

/// Distinguishes two staging names minted by one process in one directory.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The name a node wears beside its destination while it is being replaced.
///
/// Minted from the *destination* name rather than from whatever the node is
/// standing under now: the acquire protocol stages a node that is already
/// staged — a displaced occupant taken aside again so settlement can prove it
/// under a name nothing else is racing for — and nesting one staging name
/// inside another would grow the spelling by a whole prefix each time, with
/// `NAME_MAX` at the end of that road. It would also make a name carry two
/// purposes at once, so nothing could tell from a staging name what stage
/// minted it.
fn staging_name(name: &OsStr, purpose: &str) -> OsString {
    let mut staged = OsString::from(format!(
        "{STAGING}{}.{}.{purpose}.",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    staged.push(destination_name(name));
    staged
}

/// The destination name a staging name was minted from, or the name itself.
///
/// The grammar is `<prefix><pid>.<sequence>.<purpose>.<name>`, so the name is
/// what remains after three dot-separated fields. A prefixed spelling this
/// module did not mint — one whose fields are missing — is returned whole,
/// because guessing at it would be worse than staging it under a longer name.
fn destination_name(name: &OsStr) -> &OsStr {
    use std::os::unix::ffi::OsStrExt as _;
    let Some(tail) = name.as_bytes().strip_prefix(STAGING.as_bytes()) else {
        return name;
    };
    let mut fields = tail.splitn(4, |byte| *byte == b'.');
    let (Some(_), Some(_), Some(_), Some(rest)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return name;
    };
    OsStr::from_bytes(rest)
}

/// Whether `name` is one of this module's staging names, whoever minted it.
fn is_staging(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with(STAGING)
}

/// The process id one staging name states, when it has that spelling.
///
/// This parser intentionally proves no ownership and is retained only for the
/// staging-name grammar tests.
#[cfg(test)]
fn staging_owner(name: &OsStr) -> Option<u32> {
    name.to_string_lossy()
        .strip_prefix(STAGING)?
        .split('.')
        .next()?
        .parse()
        .ok()
}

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
    fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()>;

    /// Swaps what `a` and `b` refer to, in one operation, where the filesystem
    /// has one.
    ///
    /// Behind the seam because the fallback path — a filesystem with no such
    /// operation — is a path the tests have to be able to take on a filesystem
    /// that does have one.
    fn exchange(&self, directory: &Directory, a: &OsStr, b: &OsStr) -> io::Result<Exchanged>;

    /// Removes `name` from `directory`.
    fn remove(&self, directory: &Directory, name: &OsStr, is_directory: bool) -> io::Result<()>;
}

/// The operations as the operating system performs them.
pub(crate) struct HostMutations;

impl Mutations for HostMutations {
    fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
        directory.rename_within(from, to)
    }

    fn exchange(&self, directory: &Directory, a: &OsStr, b: &OsStr) -> io::Result<Exchanged> {
        directory.exchange_within(a, b)
    }

    fn remove(&self, directory: &Directory, name: &OsStr, is_directory: bool) -> io::Result<()> {
        directory.remove(name, is_directory)
    }
}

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
enum Acquired {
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
const PLACEHOLDER_MODE: u32 = 0o600;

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
fn acquire(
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
fn release(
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
fn vacate(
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
fn performed(answer: io::Result<Exchanged>) -> io::Result<()> {
    match answer? {
        Exchanged::Performed => Ok(()),
        Exchanged::Unsupported => Err(io::Error::other(
            "the atomic exchange that took this entry is no longer available, so it could not be \
             put back the same way",
        )),
    }
}

/// Puts an acquisition back where it was found, and says what could not be.
///
/// Both restorations can be refused: an occupant a racer has removed outright
/// cannot be exchanged back into a name, and the fallback's no-replace rename
/// cannot write over a name a racer has retaken. What must not be left either
/// way is the destination name holding this attempt's private placeholder, so a
/// refused restore still clears it — and says so when even that is refused.
///
/// Answers `None` when everything was put back, and otherwise the sentence to
/// append to the refusal the caller is already raising.
fn undo(
    held: &Directory,
    contested: &OsStr,
    private: &OsStr,
    acquired: Acquired,
    ops: &dyn Mutations,
) -> Option<String> {
    let Err(error) = release(held, contested, private, acquired, ops) else {
        return None;
    };
    let mut said = format!("could not be put back: {error}");

    if let Err(refused) = vacate(held, contested, acquired, ops) {
        use std::fmt::Write as _;
        let _ = write!(
            said,
            "; the destination name still holds this attempt's placeholder: {refused}"
        );
    }
    Some(said)
}

/// One displaced node settlement has proved and is about to clear: where it is
/// held, what it stands under, whether it is a directory, what it was, what it
/// holds, and the destination path it is answerable for.
type Proved = (
    PathBuf,
    OsString,
    bool,
    Option<NodeIdentity>,
    Option<Witness>,
    PathBuf,
);

/// What a node has to still be for this attempt to remove it.
struct Proof<'a> {
    /// The name it currently stands under.
    name: &'a OsStr,
    /// Whether it is a directory, which is removed differently and cannot be
    /// proved by content.
    directory: bool,
    /// Which object it was, as this attempt last read it.
    identity: Option<NodeIdentity>,
    /// What it holds, for a leaf.
    holds: Option<Witness>,
}

/// Takes the node the proof names under a private name, re-proves it there, and
/// removes it.
///
/// The proof and the removal used to address the same name, and a name is what
/// a concurrent writer controls: a replacement swapped in between them is
/// exactly as unlinkable as the node that was proved, so the removal could
/// delete a stranger's file on the strength of a proof about ours. Acquiring
/// first moves the question somewhere nothing else is racing for — see
/// [`Acquired`] — and the unlink then addresses a name only this attempt knows.
///
/// Answers `true` when the node was proved and removed, and `false` when it was
/// not this attempt's and has been put back exactly where it was found.
///
/// # Errors
///
/// Returns the operating system's refusal. A removal refused after the proof —
/// a displaced directory that grew an entry, most often — leaves the node back
/// under the name it was found at, so the caller reports it as residue there
/// rather than under a private name nothing else can find.
fn clear_the_proven(held: &Directory, proof: &Proof<'_>, ops: &dyn Mutations) -> io::Result<bool> {
    let private = staging_name(proof.name, "acquired");
    let acquired = acquire(held, proof.name, &private, ops)?;
    if !still_ours(held, &private, proof) {
        release(held, proof.name, &private, acquired, ops)?;
        return Ok(false);
    }
    let removal = if proof.directory {
        remove_subtree(held, &private, ops)
    } else {
        ops.remove(held, &private, false)
    };
    if let Err(error) = removal {
        release(held, proof.name, &private, acquired, ops)?;
        return Err(error);
    }
    vacate(held, proof.name, acquired, ops)?;
    Ok(true)
}

/// Whether the node now under `private` is the one the proof describes.
///
/// The identity is compared without its change time, and only here: this
/// attempt's own acquire has just renamed the node, and a rename moves the
/// change time by definition — requiring it to match would be requiring the
/// attempt not to have done what it just did. The change time still does its
/// full work in the reading taken before the move, which this one stands beside
/// rather than replaces. Together the two say that the name held this object an
/// instant ago and that the object which moved is that same object, which is
/// stronger than either reading alone.
fn still_ours(held: &Directory, private: &OsStr, proof: &Proof<'_>) -> bool {
    let same = match (held.entry_identity(private).ok().flatten(), proof.identity) {
        (Some(moved), Some(recorded)) => moved.is_the_same_object_as(&recorded),
        // Nothing was recorded to compare against, so the content witness is
        // the whole proof — and a node with no witness either is not proved at
        // all.
        (Some(_), None) => proof.holds.is_some(),
        (None, _) => false,
    };
    same && proof
        .holds
        .is_none_or(|witness| holds_exactly(held, private, witness))
}

/// What a displaced leaf held, for the settlement proof, or `None` for a
/// directory — which holds no single value and is proved by identity alone.
const fn witness_of(expected: &PlannedNode) -> Option<Witness> {
    match expected {
        PlannedNode::Directory => None,
        PlannedNode::File {
            content,
            executable,
        } => Some(Witness {
            value: *content,
            symlink: false,
            executable: *executable,
        }),
        PlannedNode::Symlink { target } => Some(Witness {
            value: *target,
            symlink: true,
            executable: false,
        }),
    }
}

/// One path the three-way merge could not resolve from its operands alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeConflict {
    path: PathBuf,
    base: NodeState,
    target: NodeState,
    destination: NodeState,
}

impl MergeConflict {
    /// The destination-relative path that conflicts.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What the common base holds there.
    #[must_use]
    pub const fn base(&self) -> NodeState {
        self.base
    }

    /// What the published target holds there.
    #[must_use]
    pub const fn target(&self) -> NodeState {
        self.target
    }

    /// What the destination holds there.
    #[must_use]
    pub const fn destination(&self) -> NodeState {
        self.destination
    }

    /// The three sides, as the record states them.
    pub(crate) fn sides(&self) -> [(&'static str, NodeState); 3] {
        [
            ("base", self.base),
            ("destination", self.destination),
            ("target", self.target),
        ]
    }

    /// The conflict one recorded triple states.
    pub(crate) const fn restored(
        path: PathBuf,
        base: NodeState,
        destination: NodeState,
        target: NodeState,
    ) -> Self {
        Self {
            path,
            base,
            target,
            destination,
        }
    }
}

impl std::fmt::Display for MergeConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: the base holds {}, the target holds {}, and the destination holds {}",
            self.path.display(),
            self.base,
            self.target,
            self.destination
        )
    }
}

/// What one side holds at a path, as a conflict states it.
fn side(node: Option<&PlannedNode>) -> NodeState {
    node.map_or(NodeState::Absent, PlannedNode::needed)
}

/// Resolves `base`, `target`, and `destination` into one projection, or reports
/// every path that cannot be resolved from those three operands alone.
///
/// Whole-file resolution, per path, and nothing narrower: GIWRI does not merge
/// *inside* a file in V1, so a file changed on both sides to different content
/// is a conflict rather than a hunk-wise reconciliation. The rules are the
/// three-way rules, in the order they apply:
///
/// - the target and the destination already agree, so there is nothing to do;
/// - the target did not move from the base, so the destination's own change
///   stands;
/// - the destination did not move from the base, so the target's change lands;
/// - otherwise both sides moved, to different states, and only a person can say
///   which was meant.
///
/// A fourth rule is structural rather than per-path: a resolution that would
/// place a leaf where another resolved path needs a parent directory is not a
/// state a filesystem can hold, so it conflicts at the path underneath.
///
/// The result depends on the three operands and nothing else — no filesystem,
/// no host tooling, no locale, no clock.
pub(crate) fn three_way(
    base: &Projection,
    target: &Projection,
    destination: &Projection,
) -> Result<Projection, Vec<MergeConflict>> {
    let mut resolved = Projection::new();
    let mut conflicts = Vec::new();
    let paths: BTreeSet<&PathBuf> = base
        .keys()
        .chain(target.keys())
        .chain(destination.keys())
        .collect();

    for path in paths {
        let (from_base, from_target, from_destination) =
            (base.get(path), target.get(path), destination.get(path));
        let taken = if from_target == from_destination || from_target == from_base {
            from_destination
        } else if from_destination == from_base {
            from_target
        } else {
            conflicts.push(MergeConflict {
                path: path.clone(),
                base: side(from_base),
                target: side(from_target),
                destination: side(from_destination),
            });
            continue;
        };
        if let Some(node) = taken {
            resolved.insert(path.clone(), node.clone());
        }
    }

    conflicts.extend(unholdable(&resolved));
    if conflicts.is_empty() {
        return Ok(resolved);
    }
    conflicts.sort_by(|left, right| left.path.cmp(&right.path));
    Err(conflicts)
}

/// Every resolved path whose parent the same resolution made a leaf.
///
/// Two independently-correct per-path resolutions can still describe a state no
/// filesystem holds — a file at `a` and anything at all at `a/b`. Reporting it
/// as a conflict is the honest answer: the operands genuinely disagree about
/// what `a` is, and neither side's reading can be applied without discarding
/// the other's.
fn unholdable(resolved: &Projection) -> Vec<MergeConflict> {
    resolved
        .iter()
        .filter_map(|(path, node)| {
            let parent = path.parent()?;
            let above = resolved.get(parent)?;
            (*above != PlannedNode::Directory).then(|| MergeConflict {
                path: path.clone(),
                base: NodeState::Absent,
                target: node.needed(),
                destination: above.needed(),
            })
        })
        .collect()
}

/// The managed transition set and the state it must reach.
///
/// §14 is the whole of the deletion authority: publishing a project-state
/// transition must not imply that every destination-only file beneath the root
/// is deleted. So the managed set is the paths the *recorded* states name — the
/// target's, and the base's when one was given — and a destination-only path
/// outside it is never in the transition at all.
pub(crate) struct Transition {
    /// What the destination's managed projection must hold when this finishes.
    pub(crate) intended: Projection,
    /// Managed paths that must no longer be there. Empty without a base:
    /// without one there is no recorded statement that a path *was* managed and
    /// is now gone, so force replaces and creates but deletes nothing.
    pub(crate) removals: BTreeSet<PathBuf>,
}

impl Transition {
    /// The transition force applies: the target, plus — with a base — the
    /// deletion of every managed path the target no longer names.
    pub(crate) fn forced(target: &Projection, base: Option<&Projection>) -> Self {
        let removals = base.map_or_else(BTreeSet::new, |base| {
            base.keys()
                .filter(|path| !target.contains_key(*path))
                .cloned()
                .collect()
        });
        Self {
            intended: target.clone(),
            removals,
        }
    }

    /// The transition a successful merge applies: the resolved projection, and
    /// the deletion of everything the destination held that it no longer names.
    pub(crate) fn merged(resolved: Projection, destination: &Projection) -> Self {
        let removals = destination
            .keys()
            .filter(|path| !resolved.contains_key(*path))
            .cloned()
            .collect();
        Self {
            intended: resolved,
            removals,
        }
    }
}

/// The access state one replacement lands with, per
/// `docs/portable-tree-and-effect-semantics.md` §2.4.
///
/// GIWRI owns exactly the access bits its flags speak to, and the host owns
/// everything else:
///
/// - Host state **narrower than or equal to** what the flag requires survives
///   unchanged: a `0750` file receiving an executable update stays `0750`,
///   because the host already declared a narrower audience and GIWRI has no
///   opinion about group and other.
/// - Host state that **contradicts** the flag is corrected on the governed bits
///   only: the same `0750` file receiving a non-executable update becomes
///   `0640`, and a `0640` file receiving an executable one becomes `0740`.
/// - A flag's absence is a value: "not executable" clears execute, or a stale
///   `+x` would outlive a Publish that deliberately removed it.
///
/// Ownership is not among the bits, here or anywhere: the engine has no
/// authority over it, and a node it cannot chmod is a recorded refusal rather
/// than a `chown`.
pub(crate) const fn merged_access_bits(host: u32, executable: bool) -> u32 {
    if executable {
        host | OWNER_EXECUTE
    } else {
        host & !EXECUTE_BITS
    }
}

/// The owner-execute bit, the whole of the mode vocabulary a tree records.
const OWNER_EXECUTE: u32 = 0o100;
/// Every execute bit. "Not executable" clears all three: leaving group-execute
/// on a file whose owner may not execute it states nothing anybody meant.
const EXECUTE_BITS: u32 = 0o111;

/// The access bits a node the destination did not already hold is created with.
const FRESH_MODE: u32 = 0o644;
/// The same, for a node the tree records as executable.
const FRESH_EXECUTABLE_MODE: u32 = 0o755;

/// Refuses a destination that is, holds, or sits inside the project's
/// engine-private root.
///
/// Three refusals, one law: the engine's own storage is not publishable
/// destination state.
///
/// - A destination **beneath** the engine root would have force replace and
///   delete content-addressed objects and authoritative records.
/// - A destination that **is** the engine root is the same thing said outright.
/// - A destination that **contains** the engine root would have the
///   preservation walk read the content store into itself before force went on
///   to delete it — the store ingesting a copy of every object it holds, under
///   an attempt that could then remove the originals.
///
/// It runs before preservation, because a refusal after preservation would have
/// already done the reading.
///
/// # Errors
///
/// Returns [`PublishFailure::Destination`] naming which of the three it is.
pub(crate) fn refuse_engine_root(destination: &Path, engine_root: &Path) -> Result<(), Refusal> {
    let (destination, engine) = (resolved_prefix(destination), resolved_prefix(engine_root));
    let refusal = |message: &str| {
        Err(Refusal::at(
            destination.clone(),
            format!("the destination {message}"),
        ))
    };
    if destination == engine {
        return refusal("is the project's engine-private root");
    }
    if destination.starts_with(&engine) {
        return refusal("lies beneath the project's engine-private root");
    }
    if engine.starts_with(&destination) {
        return refusal("contains the project's engine-private root");
    }
    Ok(())
}

/// `path` made absolute, with its deepest existing ancestor resolved through
/// the host's own view of links and the rest appended verbatim.
///
/// A containment question is a question about *which filesystem objects* two
/// spellings name, so comparing the spellings alone would let a symbolic link
/// carry a destination inside the engine root under a name that does not look
/// like it. The tail is appended rather than resolved because it does not exist
/// yet: there is nothing there to alias.
fn resolved_prefix(path: &Path) -> PathBuf {
    // Deliberately a fallback rather than a propagation. A relative
    // destination means whatever the process working directory means, exactly
    // as the kernel reads it — and a process that has no working directory
    // cannot resolve a relative path at all, so there is no containment answer
    // to give and no destination to reach either. The spelled path is used, and
    // the anchored walk's own anchor produces the real refusal a moment later,
    // at the one place that can state what the operating system said.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    // The deepest ancestor that exists, resolved, with the rest appended
    // verbatim. An absolute path's ancestors always end at the filesystem root,
    // which always resolves, so the search always answers.
    absolute
        .ancestors()
        .find_map(|ancestor| {
            let resolved = ancestor.canonicalize().ok()?;
            Some(resolved.join(absolute.strip_prefix(ancestor).ok()?))
        })
        .unwrap_or(absolute)
}

/// The destination's current state, preserved as immutable content and read
/// back as a projection.
///
/// Two statements from one walk: the CAS tree is what makes the pre-state
/// recoverable — §15's obligation, discharged before anything is displaced —
/// and the projection is what the transition plans against. Reading the
/// projection out of the preserved tree rather than out of a second look at the
/// filesystem is what keeps the plan describing the state that was actually
/// preserved.
///
/// The boundary is a whole-root take with no includes and no excludes: the
/// project's authored `[capture]` grant governs what a Capture of the *project*
/// takes and has no authority to make an unrelated destination file
/// unrecoverable.
///
/// # Errors
///
/// Returns [`CaptureError`] when the destination cannot be read, or holds a
/// node — a fifo, a socket, a device — no tree can represent. That refusal
/// arrives before any mutation, which is the point of preserving first.
/// `held` is the destination's own descriptor, opened once by the attempt that
/// is about to mutate it and never resolved again: preserving through a second
/// resolution of the pathname would let a rename between the two make the
/// preserved pre-state a picture of a different directory from the one the
/// transition goes on to change, which is the one thing a recoverable pre-state
/// may not be. `destination` names it for diagnostics only.
pub(crate) fn preserve_destination<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    held: &Directory,
    destination: &Path,
) -> Result<Preserved, CaptureError> {
    let whole = Capture::default();
    preserve_anchored_at(
        content,
        held,
        destination,
        CaptureBoundary::new(&whole),
        ReservedNamePolicy::EveryDepth,
    )
}

/// Flattens the tree `digest` names into one path-keyed projection, proving
/// every value it references available on the way.
///
/// It composes the same expansion safe Publish plans with, so availability,
/// entry-kind reading, and name handling are stated once for every mode.
///
/// # Errors
///
/// Returns [`PublishFailure::Source`] when the tree or any value beneath it
/// cannot be produced.
pub(crate) fn projected<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    digest: &ContentDigest,
) -> Result<Projection, PublishFailure> {
    Ok(crate::publish::planned_tree(content, digest)?
        .into_iter()
        .collect())
}

/// Preserves `projection` as an immutable tree and returns its identity.
///
/// The merged result `R18` becomes GIWRI state through this, **before** the
/// destination is mutated toward it (§13.2, §16): the merge result exists
/// independently of whether the external mutation that follows resolves.
///
/// # Errors
///
/// Returns the storage failure that prevented the tree from becoming durable.
pub(crate) fn preserve_projection<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    projection: &Projection,
) -> Result<ContentDigest, StoreError> {
    preserve_directory_of(content, projection, Path::new("")).map(|preserved| preserved.digest())
}

/// Preserves the subtree of `projection` rooted at `prefix`, children first.
///
/// # Panics
///
/// Cannot panic. Every name here came from a tree entry a
/// [`giwri_core::TreeRecord`] already admitted, and every child digest from the
/// domain its kind requires, so [`TreeEntry::new`] has nothing left to refuse.
/// The direct children of one prefix are the keys of a [`BTreeMap`], so they
/// are distinct and already in canonical order, which is the whole of what
/// [`TreeRecord::new`] asks.
fn preserve_directory_of<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    projection: &Projection,
    prefix: &Path,
) -> Result<Preserved, StoreError> {
    let mut entries = Vec::new();
    let mut children = Vec::new();
    for (path, node) in projection {
        if path.parent() != Some(prefix) {
            continue;
        }
        // A projection path came from a tree entry name or from a walk that
        // already validated one, so it always has a final component.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let (kind, proof) = match node {
            PlannedNode::Directory => (
                TreeEntryKind::Directory,
                preserve_directory_of(content, projection, path)?,
            ),
            PlannedNode::File {
                content: value,
                executable,
            } => (
                if *executable {
                    TreeEntryKind::ExecutableFile
                } else {
                    TreeEntryKind::File
                },
                // A real proof rather than an assumed one. Every leaf identity
                // here came from an operand tree whose availability was already
                // established, so re-preserving its bytes is idempotent — and
                // it is the only honest way to obtain the token
                // `preserve_tree` requires.
                content.preserve(DigestDomain::FileContent, &content.load(value)?)?,
            ),
            PlannedNode::Symlink { target } => (
                TreeEntryKind::Symlink,
                content.preserve(DigestDomain::FileContent, &content.load(target)?)?,
            ),
        };
        let child = proof.digest();
        children.push(proof);
        entries.push(
            TreeEntry::new(name.into_owned(), kind, child)
                .expect("a projection entry's name and child domain came from a validated tree"),
        );
    }
    let record = TreeRecord::new(entries)
        .expect("a projection's direct children are distinct and canonically ordered");
    content.preserve_tree(&record, &children)
}

/// The access state a node the destination did not already hold is created
/// with: the ordinary published mode, or the executable one when the tree
/// records the bit.
pub(crate) const fn fresh_mode(executable: bool) -> u32 {
    if executable {
        FRESH_EXECUTABLE_MODE
    } else {
        FRESH_MODE
    }
}

/// Every staging-shaped path at this destination, reported but never removed,
/// as paths relative to the directory the walk started at.
///
/// A name is not durable ownership evidence: it may have been minted by a
/// person, reused by another process, or left by an attempt whose history is
/// unavailable. Callers must therefore leave every such occupant in place.
///
/// The walk is recursive because staging is: a leaf is always staged in the
/// directory it is going into, so an attempt whose settlement was refused deep
/// in a tree leaves its occupant deep in that tree. Listing only the immediate
/// names would have made whether an operator is told about stranded state a
/// function of how far down it happens to be — and the nested case is exactly
/// the one nobody would find by looking.
///
/// It is a descriptor walk like every other in this module: each directory is
/// descended from the one holding it, so no name below the start is resolved
/// twice, and a symbolic link is never followed out of the tree.
///
/// # Errors
///
/// Returns the operating system's refusal when a directory beneath the start
/// cannot be listed, inspected, or descended.
pub(crate) fn residue(directory: &Directory) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    gather_residue(directory, Path::new(""), &mut found)?;
    Ok(found)
}

/// One directory's staging-shaped occupants and those of everything beneath it.
fn gather_residue(
    directory: &Directory,
    prefix: &Path,
    found: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for name in directory.entry_names()? {
        let path = prefix.join(&name);
        if is_staging(&name) {
            found.push(path.clone());
        }
        if directory.observe(&name)? == NodeState::Directory {
            gather_residue(&directory.descend(&name)?, &path, found)?;
        }
    }
    Ok(())
}

/// Sorted destination-relative directory paths, so the walk opens each once.
pub(crate) fn directory_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new("")).to_path_buf()
}

/// The mutable-filesystem side of the transition: which directories are held
/// open, and what has been done to them so far.
pub(crate) struct Apply<'a> {
    root: &'a Directory,
    recorded_root: &'a Path,
    held: BTreeMap<PathBuf, Directory>,
    done: Vec<Step>,
    /// The paths this attempt brought into existence.
    pub(crate) created: Vec<PathBuf>,
    /// The paths whose prior content this attempt replaced.
    pub(crate) replaced: Vec<PathBuf>,
    /// The managed paths this attempt removed.
    pub(crate) removed: Vec<PathBuf>,
    /// The staging names this attempt's own settlement could not clear, as the
    /// paths an operator would find them at.
    pub(crate) residue: Vec<PathBuf>,
    /// Whether the refusal that stopped the apply was the displacement race:
    /// a preserved occupant replaced between the preservation walk and the
    /// rename that was to move it aside.
    ///
    /// A typed signal rather than a reading of the refusal's own words. The
    /// rollback has to treat that one refusal differently from every other —
    /// it is the only one naming a node the attempt never got to touch — and a
    /// classification made by searching the message for a phrase would change
    /// meaning the next time somebody improves the wording, silently and with
    /// nothing to fail.
    occupant_replaced: bool,
}

/// One leaf about to be written beside where it is going, and the access state
/// §2.4 says it lands with.
struct Staging<'a> {
    /// The destination-relative directory the node is built in — the same one
    /// it is renamed into, so no rename ever crosses a filesystem.
    directory: &'a Path,
    /// The engine-private name it wears until the rename.
    staged: &'a OsStr,
    /// The immutable value it holds: a file's bytes, or a link's target.
    value: &'a ContentDigest,
    /// Whether it is a symbolic link rather than an ordinary file.
    symlink: bool,
    /// The access state §2.4 says it lands with. Meaningless for a link.
    mode: u32,
    /// The path the attempt records for it.
    recorded: &'a Path,
}

/// What a node must still hold for this attempt to be its owner.
///
/// Ownership is never asserted from a name: a staging name can be minted by
/// anyone and a destination name belongs to whoever last wrote it. Before this
/// module removes anything it therefore proves that what stands there is still
/// the very thing it put there — the value, and the access state §2.4 gives
/// GIWRI authority over. The execute bit is part of the proof rather than an
/// afterthought: a file whose bytes are identical but whose mode somebody
/// changed is that somebody's file, and deleting it as this attempt's own would
/// be exactly the silent data loss the module exists to prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Witness {
    /// The immutable value it holds: a file's bytes, or a link's target.
    value: ContentDigest,
    /// Whether it is a symbolic link, which holds no access state at all.
    symlink: bool,
    /// The owner-execute bit a file must still carry. Always false for a link.
    executable: bool,
}

/// One thing the apply did, in the order it did it, so undoing is reading the
/// list backwards.
enum Step {
    /// A node this attempt brought into existence at `name` inside `at`.
    Placed {
        at: PathBuf,
        name: OsString,
        directory: bool,
        /// What the leaf holds — its proof of ownership at rollback, compared
        /// by value and access state rather than by a device/inode pair a
        /// remove and recreate can hand straight back. A directory holds no
        /// single value, so it carries none and is proved by `identity`.
        holds: Option<Witness>,
        /// The identity the node had when this attempt created it, for a
        /// directory.
        ///
        /// Without it a placed directory had no ownership proof at all: its
        /// rollback removed whatever empty directory stood at the name, and a
        /// concurrent writer's replacement is exactly as removable as ours. The
        /// leaf's witness is a statement about content; a directory has none to
        /// make, so the statement it makes is about which object it is.
        /// `None` only where the creation could not be read back at all, which
        /// is itself a reason not to remove anything.
        identity: Option<NodeIdentity>,
    },
    /// A node that was already there, renamed aside to `staged`.
    Displaced {
        at: PathBuf,
        name: OsString,
        staged: OsString,
        recorded: PathBuf,
        directory: bool,
        /// The identity the occupant had once it was under its staging name.
        ///
        /// Optional because the step is recorded the instant the move
        /// completes, before anything is read back: a move that happened and is
        /// absent from this ledger is a move the rollback cannot undo and the
        /// outcome would call an exact restoration. So the move is written down
        /// first and the reading follows, and a reading that fails leaves
        /// `None` — which settlement treats as unprovable and therefore
        /// unremovable.
        identity: Option<NodeIdentity>,
        /// What the preserved occupant held, for leaves. Settlement proves
        /// ownership by *both* this and `identity`: the identity alone could be
        /// a freed inode handed straight back, and the value alone could be a
        /// stranger's byte-identical file, so the removal waits on the two
        /// answers agreeing. A directory carries none and keeps its identity.
        held_value: Option<Witness>,
    },
}

/// Why an apply stopped, and what state that leaves.
pub(crate) enum Halted {
    /// The apply stopped and the rollback put everything back. The destination
    /// is exactly as it was found.
    RolledBack(Refusal),
    /// The apply stopped and the rollback could not establish the prior state.
    /// Whatever `displaced` names is intact under its staging name and nothing
    /// removes it.
    Unestablished {
        refusal: Refusal,
        rollback: Vec<Refusal>,
        displaced: Vec<PathBuf>,
    },
}

impl<'a> Apply<'a> {
    /// An apply over the destination directory `root` holds open.
    pub(crate) fn new(root: &'a Directory, recorded_root: &'a Path) -> Self {
        Self {
            root,
            recorded_root,
            held: BTreeMap::new(),
            done: Vec::new(),
            created: Vec::new(),
            replaced: Vec::new(),
            removed: Vec::new(),
            residue: Vec::new(),
            occupant_replaced: false,
        }
    }

    /// The path this attempt records for a destination-relative `path`.
    pub(crate) fn recorded(&self, path: &Path) -> PathBuf {
        self.recorded_root.join(path)
    }

    /// The descriptor for the destination-relative directory `relative`,
    /// descended once and held for the rest of the attempt.
    ///
    /// Every write goes through one of these rather than through a path, so a
    /// component swapped after it was descended still names the directory that
    /// was descended.
    fn open(&mut self, relative: &Path) -> Result<&Directory, Refusal> {
        if relative.as_os_str().is_empty() {
            return Ok(self.root);
        }
        if !self.held.contains_key(relative) {
            let parent = directory_of(relative);
            self.open(&parent)?;
            let name = relative
                .file_name()
                .map(OsStr::to_os_string)
                .unwrap_or_default();
            let recorded = self.recorded(relative);
            let held = self.at(&parent).descend(&name).refused_at(&recorded)?;
            self.held.insert(relative.to_path_buf(), held);
        }
        Ok(&self.held[relative])
    }

    /// The descriptor for a directory [`Self::open`] has already descended.
    fn at(&self, relative: &Path) -> &Directory {
        self.held.get(relative).unwrap_or(self.root)
    }
}

impl Apply<'_> {
    /// Applies `transition` over the destination, staging every replacement
    /// beside the node it replaces and unlinking nothing until the whole set
    /// has established.
    ///
    /// The order is the only order that keeps preservation ahead of
    /// destruction:
    ///
    /// 1. parents before children, creating what is absent and staging what is
    ///    occupied;
    /// 2. children before parents, renaming aside what must go;
    /// 3. and only then, once every path has reached its intended state,
    ///    removing the aside-renamed nodes.
    ///
    /// A failure anywhere in the first two stages rolls the whole thing back.
    /// A failure in the third does not: everything the caller asked for is
    /// already true at the destination, and the residue that is left is
    /// reported by the next publish here and left for the operator.
    ///
    /// # Errors
    ///
    /// Returns [`Halted`] saying whether the destination was restored to the
    /// state the attempt found, or whether that could not be established.
    pub(crate) fn run<P: PhysicalObjectStore>(
        &mut self,
        content: &ContentStore<P>,
        cache: &MaterializationCache,
        transition: &Transition,
        current: &Projection,
        ops: &dyn Mutations,
    ) -> Result<(), Halted> {
        match self.mutate(content, cache, transition, current, ops) {
            Ok(()) => match self.settle(ops).split_first() {
                None => Ok(()),
                Some((refusal, rest)) => Err(Halted::Unestablished {
                    refusal: refusal.clone(),
                    rollback: rest.to_vec(),
                    displaced: Vec::new(),
                }),
            },
            Err(refusal) => Err(self.roll_back(refusal, ops)),
        }
    }

    /// The two mutating stages, stopping at the first refusal.
    fn mutate<P: PhysicalObjectStore>(
        &mut self,
        content: &ContentStore<P>,
        cache: &MaterializationCache,
        transition: &Transition,
        current: &Projection,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        // A directory the intended state turns into a leaf is the one place
        // where the two loops below cannot simply run in their own orders. The
        // intended state is keyed by path, so an ancestor is placed before its
        // descendants; the removals run children-first, which is right for
        // everything else. Together they would put the leaf at `a` and only
        // then go looking for `a/inner` — a descent the kernel answers with
        // ENOTDIR, rolling back a transition that was perfectly valid.
        //
        // So the descendants of a collapsing directory are removed while their
        // parent is still a directory, and everything else keeps the order it
        // had. Both loops go through the same `remove`, so the ownership proofs
        // and the rollback records are the ones they always were.
        let collapsing: Vec<&Path> = transition
            .intended
            .iter()
            .filter(|(path, node)| {
                **node != PlannedNode::Directory
                    && current.get(*path) == Some(&PlannedNode::Directory)
            })
            .map(|(path, _)| path.as_path())
            .collect();
        let beneath = |path: &PathBuf| {
            collapsing
                .iter()
                .any(|ancestor| path.starts_with(ancestor) && path.as_path() != *ancestor)
        };

        for path in transition
            .removals
            .iter()
            .rev()
            .filter(|path| beneath(path))
        {
            self.remove(path, current, ops)?;
        }
        for (path, node) in &transition.intended {
            let found = current.get(path);
            if found == Some(node) {
                continue;
            }
            self.place(content, cache, path, node, found, ops)?;
        }
        for path in transition
            .removals
            .iter()
            .rev()
            .filter(|path| !beneath(path))
        {
            self.remove(path, current, ops)?;
        }
        Ok(())
    }

    /// Renames one path the transition removes aside, if the destination still
    /// holds what the transition planned against.
    fn remove(
        &mut self,
        path: &Path,
        current: &Projection,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        let Some(node) = current.get(path) else {
            return Ok(());
        };
        self.displace(path, node, *node == PlannedNode::Directory, ops)?;
        self.removed.push(self.recorded(path));
        Ok(())
    }

    /// Brings one intended node into being, replacing whatever is there.
    fn place<P: PhysicalObjectStore>(
        &mut self,
        content: &ContentStore<P>,
        cache: &MaterializationCache,
        path: &Path,
        node: &PlannedNode,
        found: Option<&PlannedNode>,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        // A leaf holds exactly one immutable value, whichever kind it is, and
        // the two kinds differ only in how the kernel is asked to hold it. A
        // directory holds none, and is made in one step the kernel either
        // performs or refuses — so there is nothing to stage about it.
        match node {
            PlannedNode::Directory => self.place_directory(path, found, ops),
            PlannedNode::File {
                content: value,
                executable,
            } => self.place_leaf(
                content,
                cache,
                path,
                (value, false, *executable),
                found,
                ops,
            ),
            PlannedNode::Symlink { target } => {
                self.place_leaf(content, cache, path, (target, true, false), found, ops)
            }
        }
    }

    /// Makes the directory `path` names, displacing whatever else was there.
    ///
    /// An existing directory is left exactly as found: §2.4 gives GIWRI
    /// authority over the access bits its flags speak to, and a tree records no
    /// flag about a directory at all.
    fn place_directory(
        &mut self,
        path: &Path,
        found: Option<&PlannedNode>,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        // A directory where a directory is intended never reaches here: the
        // apply skips a path whose observed node already equals the intended
        // one, and that is the whole of "left exactly as found".
        if let Some(found) = found {
            self.displace(path, found, false, ops)?;
        }
        let recorded = self.recorded(path);
        let (directory, name) = (directory_of(path), name_of(path));
        self.open(&directory)?;
        let made = self.at(&directory).create_directory(&name);
        // Recorded before the creation is even read for its refusal: a
        // `mkdirat` that succeeded and whose mode then did not is a directory
        // this attempt brought into existence, and a rollback that does not
        // know about it leaves it standing while reporting an exact
        // restoration.
        let established = made.as_ref().err().is_none_or(NodeCreation::created);
        if established {
            self.done.push(Step::Placed {
                at: directory.clone(),
                name: name.clone(),
                directory: true,
                holds: None,
                identity: self.at(&directory).entry_identity(&name).ok().flatten(),
            });
        }
        made.refused_at(&recorded)?;
        if found.is_some() {
            self.replaced.push(recorded);
        } else {
            self.created.push(recorded);
        }
        Ok(())
    }

    /// Replaces or creates one leaf: staged beside its destination, then
    /// renamed in.
    ///
    /// `held` says what the leaf holds, whether it is a symbolic link, and
    /// whether the tree records its execute bit.
    fn place_leaf<P: PhysicalObjectStore>(
        &mut self,
        content: &ContentStore<P>,
        cache: &MaterializationCache,
        path: &Path,
        held: (&ContentDigest, bool, bool),
        found: Option<&PlannedNode>,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        let (value, symlink, executable) = held;
        let recorded = self.recorded(path);
        let (directory, name) = (directory_of(path), name_of(path));

        // The host's own declared access state, read before anything is
        // displaced, because after the rename there is nothing left to read.
        // §2.4's read half; the reapply half is the mode the staged node is
        // built with, below.
        let host = match found {
            Some(PlannedNode::File { .. }) => Some(
                self.open(&directory)?
                    .access_bits(&name)
                    .refused_at(&recorded)?,
            ),
            _ => None,
        };

        // The old node moves aside first and the new one is built beside where
        // it is going, so the destination path is free for exactly one rename
        // and the node that used to hold it is intact under a staging name the
        // whole time. Nothing is unlinked here.
        if let Some(found) = found {
            self.displace(path, found, *found == PlannedNode::Directory, ops)?;
        }
        let staged = staging_name(&name, "incoming");
        let mode = host.map_or_else(
            || fresh_mode(executable),
            |bits| merged_access_bits(bits, executable),
        );
        self.build(
            content,
            cache,
            &Staging {
                directory: &directory,
                staged: &staged,
                value,
                symlink,
                mode,
                recorded: &recorded,
            },
        )?;
        let witness = Witness {
            value: *value,
            symlink,
            executable: !symlink && executable,
        };
        self.done.push(Step::Placed {
            at: directory.clone(),
            name: staged.clone(),
            directory: false,
            holds: Some(witness),
            identity: None,
        });
        let anchored = self.open(&directory)?;
        ops.rename(anchored, &staged, &name).refused_at(&recorded)?;
        // The staging name is gone and the destination name is this attempt's
        // now, so the undo list stops naming the one and names the other. No
        // descriptor is asked about the placed node after the rename: a stat
        // taken then describes whatever stands at the name by that moment —
        // exactly the racer's window — so ownership is proven at rollback by
        // the value itself instead.
        self.done.pop();
        self.done.push(Step::Placed {
            at: directory,
            name,
            directory: false,
            holds: Some(witness),
            identity: None,
        });
        if found.is_some() {
            self.replaced.push(recorded);
        } else {
            self.created.push(recorded);
        }
        Ok(())
    }

    /// Writes one leaf under a staging name beside its destination.
    ///
    /// Only ever a leaf: a directory is created in place by [`Self::place`],
    /// which returns before it reaches here, because there is nothing to stage
    /// about a name the kernel either makes or refuses in one step.
    fn build<P: PhysicalObjectStore>(
        &mut self,
        content: &ContentStore<P>,
        cache: &MaterializationCache,
        staging: &Staging<'_>,
    ) -> Result<(), Refusal> {
        let recorded = staging.recorded;
        let bytes = cache.content(content, staging.value).refused_at(recorded)?;
        let held = self.open(staging.directory)?;
        if staging.symlink {
            // A symbolic link carries no access state at all, so §2.4 has
            // nothing to merge here and nothing to reapply.
            return held
                .create_symlink(staging.staged, &bytes)
                .refused_at(recorded);
        }
        held.create_file(staging.staged, &bytes, staging.mode)
            .refused_at(recorded)
    }

    /// Renames the node at `path` aside, leaving the path free and the node
    /// intact under its staging name.
    ///
    /// Nothing is unlinked here. That is the whole of the preservation-first
    /// ordering at the mechanical level: the live reference moves, and the
    /// bytes it referred to are still there — under a name this attempt knows,
    /// and in the CAS besides — until the attempt has established everything it
    /// set out to do.
    fn displace(
        &mut self,
        path: &Path,
        expected: &PlannedNode,
        directory: bool,
        ops: &dyn Mutations,
    ) -> Result<(), Refusal> {
        let recorded = self.recorded(path);
        let within = directory_of(path);
        let name = path
            .file_name()
            .map(OsStr::to_os_string)
            .unwrap_or_default();
        let staged = staging_name(&name, "displaced");
        self.open(&within)?;
        ops.before_displace(self.at(&within), &name);

        // Taken first, proved second. The old shape read the occupant and then
        // renamed the *name* it had read, and a rename addresses whatever the
        // name means at the instant it runs — so a replacement swapped in
        // between the two was the thing that got displaced, and the identity
        // recorded afterwards described the replacement. Acquiring first makes
        // the proof happen under a name only this attempt knows, which is the
        // whole of the fix: the object being proved and the object that moved
        // are the same object by construction.
        let acquired = acquire(self.at(&within), &name, &staged, ops).refused_at(&recorded)?;

        // Written down the instant the move completes, before anything is read
        // back. Everything below can refuse, and a refusal that leaves this
        // move out of the ledger is a refusal whose rollback restores nothing
        // and whose outcome claims the destination is exactly as it was found.
        self.done.push(Step::Displaced {
            at: within.clone(),
            name: name.clone(),
            staged: staged.clone(),
            recorded: recorded.clone(),
            directory,
            identity: None,
            held_value: witness_of(expected),
        });

        let observed = match observed_node(self.at(&within), &staged) {
            Ok(observed) => observed,
            Err(error) => {
                // The move happened and the ledger says so, which is what the
                // rollback needs. What must not stand is this attempt's
                // placeholder at the destination name: it would refuse the very
                // restore the rollback is about to attempt. Clearing it is best
                // effort, and deliberately so — a refusal here says nothing the
                // reading failure that caused it has not already said, and the
                // rollback reports the retained path either way.
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = vacate(self.at(&within), &name, acquired, ops);
                return Err(Refusal::at(recorded, error.to_string()));
            }
        };
        if &observed != expected {
            // Not ours. It goes back exactly where it was found — atomically
            // where the exchange is available, so the restore cannot be refused
            // for occupancy — and the ledger stops naming a displacement that
            // is no longer one.
            self.occupant_replaced = true;
            let mut message = format!(
                "its preserved occupant was replaced before displacement (found {})",
                described(&observed)
            );
            if let Some(said) = undo(self.at(&within), &name, &staged, acquired, ops) {
                use std::fmt::Write as _;
                let _ = write!(
                    message,
                    "; the replacement is intact under '{}' and {said}",
                    staged.to_string_lossy()
                );
            } else {
                self.done.pop();
            }
            return Err(Refusal::at(recorded, message));
        }

        // Ours. The destination name has to be free for what comes next, and
        // where the exchange ran that means clearing this attempt's own
        // placeholder out of it.
        vacate(self.at(&within), &name, acquired, ops).refused_at(&recorded)?;

        // Read now, under the staging name, and only now: it is the proof
        // settlement will hold this node to, and a reading taken before the
        // move would describe a node the move has since given a new change
        // time.
        let identity = self
            .at(&within)
            .entry_identity(&staged)
            .refused_at(&recorded)?;
        ops.after_displacing(self.at(&within), &name);
        if let Some(Step::Displaced {
            identity: recorded_identity,
            ..
        }) = self.done.last_mut()
        {
            *recorded_identity = identity;
        }
        Ok(())
    }

    /// Removes everything the apply renamed aside, now that the destination
    /// holds the state the caller asked for.
    ///
    /// A removal refused here is not a failure of the transition: the intended
    /// state is already true, and the residue keeps a staging name that the
    /// next publish to this destination sweeps and reports.
    fn settle(&mut self, ops: &dyn Mutations) -> Vec<Refusal> {
        let mut unresolved = Vec::new();
        let mut residue = Vec::new();

        // Proved first, all of it, before anything is removed. Ownership is a
        // question about the state this attempt left behind, and the answer has
        // to be taken from that state rather than from one settlement's own
        // removals have already begun changing: emptying a displaced directory
        // of the staging inside it moves that directory's own change time, and
        // a proof taken afterwards would read this attempt's tidying as a
        // stranger's tampering.
        let mut proved: Vec<Proved> = Vec::new();
        for step in std::mem::take(&mut self.done).into_iter().rev() {
            if let Step::Displaced {
                at,
                staged,
                directory,
                identity,
                recorded,
                held_value,
                ..
            } = step
            {
                let held = self.held.get(&at).unwrap_or(self.root);
                // Both answers, for a leaf. The identity alone could be a freed
                // inode the kernel handed straight back to a recreation, and
                // the value alone could be a stranger's byte-identical file
                // standing where this attempt's used to — with a mode nobody
                // here chose. A displaced directory holds no single value, so
                // its witness is the identity by itself.
                //
                // `None` for the identity is a displacement whose move
                // completed and whose reading did not. There is nothing to
                // prove it against, so nothing is removed on its behalf.
                let owned = identity.is_some_and(|identity| {
                    held.entry_identity(&staged).ok().flatten() == Some(identity)
                }) && held_value
                    .is_none_or(|witness| holds_exactly(held, &staged, witness));
                if owned {
                    proved.push((at, staged, directory, identity, held_value, recorded));
                } else {
                    unresolved.push(Refusal::at(
                        recorded,
                        "the displaced node was replaced before settlement; it was left in place"
                            .to_owned(),
                    ));
                }
            }
        }

        // Deepest staging first. A directory renamed aside can hold staging of
        // its own — a descendant displaced before its parent collapsed into a
        // leaf — and this module removes no directory it cannot see the whole
        // of, so a parent reached before its children would simply be refused.
        proved.sort_by_key(|(at, ..)| std::cmp::Reverse(at.components().count()));
        for (at, staged, directory, identity, held_value, recorded) in proved {
            let held = self.held.get(&at).unwrap_or(self.root);
            // The proof above and this removal address the same *name*, and a
            // name is what a concurrent writer controls: a replacement swapped
            // in between them is exactly as unlinkable as the node that was
            // proved. So the staged node is taken under a private name first
            // and re-proved there, and the removal addresses the private name —
            // which nothing else knows and nothing else is racing for.
            let cleared = clear_the_proven(
                held,
                &Proof {
                    name: &staged,
                    directory,
                    identity,
                    holds: held_value,
                },
                ops,
            );
            let removal = match cleared {
                Ok(true) => Ok(()),
                // Re-proving under the private name failed: it is not the node
                // this attempt displaced, whatever it was a moment ago. It is
                // back where it was found and nothing removed it.
                Ok(false) => {
                    // Deliberately not the same sentence the proof above
                    // raises. That one says the node was already a stranger's
                    // when settlement looked; this one says it was *this
                    // attempt's* when settlement looked and a stranger's by the
                    // time it was taken aside — which is the window the acquire
                    // protocol exists to close, and an operator reading a
                    // recorded refusal should be able to tell the two apart.
                    unresolved.push(Refusal::at(
                        recorded,
                        "the displaced node was replaced after it was proved and before it \
                         could be removed; it was put back and nothing removed it"
                            .to_owned(),
                    ));
                    continue;
                }
                Err(error) => Err(error),
            };
            // Not a failure of the transition — everything the caller asked for
            // is already true at the destination, and what this removal would
            // have cleared is immutable in the CAS under the attempt's
            // preserved pre-state. But it is not nothing either: a node still
            // stands under a staging name, and an applied outcome naming no
            // residue would leave the operator unable to find the one occupant
            // this attempt is answerable for. So the path is reported rather
            // than the error discarded.
            if removal.is_err() {
                residue.push(self.recorded_root.join(&at).join(&staged));
            }
        }
        self.residue = residue;
        unresolved
    }

    /// Puts back exactly what the apply changed, in reverse.
    ///
    /// Every restore is exclusive. A rollback path found occupied belongs to a
    /// concurrent writer, and GIWRI overwriting it to reinstate its own idea of
    /// the pre-state would be the data loss this whole module exists to
    /// prevent — so the restore is refused, named, and the displaced node stays
    /// where it is.
    fn roll_back(&mut self, refusal: Refusal, ops: &dyn Mutations) -> Halted {
        let mut rollback = Vec::new();
        let mut stranded = Vec::new();
        // The displacement race is the one refusal naming a node this attempt
        // never touched, so it belongs in the unresolved list rather than only
        // at the head of the outcome. Asked of the typed signal the refusal was
        // raised with, never of its wording.
        if self.occupant_replaced {
            rollback.push(refusal.clone());
        }
        for step in std::mem::take(&mut self.done).into_iter().rev() {
            match step {
                Step::Placed {
                    at,
                    name,
                    directory,
                    holds,
                    identity,
                } => {
                    let held = self.held.get(&at).unwrap_or(self.root);
                    // A leaf is proved by what it holds and a directory by
                    // which object it is. A directory used to be proved by
                    // nothing at all — the removal was taken as its own proof,
                    // on the reasoning that a non-recursive remove refuses
                    // anything someone else put inside. But an *empty*
                    // replacement is removable, so that reasoning deleted a
                    // concurrently created directory and reported an exact
                    // restoration. The identity read at creation is the
                    // statement a directory can make instead.
                    match clear_the_proven(
                        held,
                        &Proof {
                            name: &name,
                            directory,
                            identity,
                            holds,
                        },
                        ops,
                    ) {
                        Ok(true) => {}
                        Ok(false) => rollback.push(Refusal::at(
                            self.recorded(&at.join(&name)),
                            "the node this attempt placed was replaced before rollback; it was \
                             left in place"
                                .to_owned(),
                        )),
                        Err(error) => rollback.push(Refusal::at(
                            self.recorded(&at.join(&name)),
                            format!("this attempt placed it and could not remove it: {error}"),
                        )),
                    }
                }
                Step::Displaced {
                    at,
                    name,
                    staged,
                    recorded,
                    ..
                } => {
                    let held = self.held.get(&at).unwrap_or(self.root);
                    if let Err(error) = ops.rename(held, &staged, &name) {
                        rollback.push(Refusal::at(
                            recorded.clone(),
                            format!(
                                "it was moved aside to '{}' and the path is occupied, so nothing \
                                 was written over to restore it: {error}",
                                staged.to_string_lossy()
                            ),
                        ));
                        stranded.push(recorded);
                    }
                }
            }
        }
        self.created.clear();
        self.replaced.clear();
        self.removed.clear();
        if rollback.is_empty() {
            Halted::RolledBack(refusal)
        } else {
            Halted::Unestablished {
                refusal,
                rollback,
                displaced: stranded,
            }
        }
    }

    /// Re-observes the managed projection through the descriptors the apply
    /// held, and reports every path that does not hold what was intended.
    ///
    /// §15's fifth property. It is a second, independent reading rather than a
    /// restatement of what the apply believes it did: the apply's own record of
    /// its renames cannot notice a node something else moved afterwards, and
    /// the point of the property is to catch exactly that.
    pub(crate) fn verify(&mut self, transition: &Transition) -> Vec<Refusal> {
        let mut disagreements = Vec::new();
        for (path, node) in &transition.intended {
            if let Err(refusal) = self.confirm(path, node) {
                disagreements.push(refusal);
            }
        }
        // Every removal is a path the transition does not also intend: both
        // constructors build the removal set out of paths the intended state
        // does not name, so the two are disjoint by construction.
        for path in &transition.removals {
            if let Err(refusal) = self.confirm_absent(path) {
                disagreements.push(refusal);
            }
        }
        disagreements
    }

    /// Whether one path the transition removed is really gone.
    fn confirm_absent(&mut self, path: &Path) -> Result<(), Refusal> {
        let recorded = self.recorded(path);
        let name = name_of(path);
        let held = self.open(&directory_of(path))?;
        let state = held.observe(&name).refused_at(&recorded)?;
        if state == NodeState::Absent {
            return Ok(());
        }
        Err(Refusal::at(
            recorded,
            format!("it was to be removed and a {state} is there"),
        ))
    }

    /// Whether one managed path holds exactly what the transition intended.
    ///
    /// The observed node is read back into the same vocabulary the intended
    /// state is written in — kind, executable bit, and the identity of what it
    /// holds, hashed from the bytes actually on disk — so the comparison is of
    /// the destination's content rather than of the attempt's own belief about
    /// it. That is the whole difference between verifying and restating.
    fn confirm(&mut self, path: &Path, node: &PlannedNode) -> Result<(), Refusal> {
        let recorded = self.recorded(path);
        let name = name_of(path);
        let held = self.open(&directory_of(path))?;
        let observed = observed_node(held, &name).refused_at(&recorded)?;
        if observed == *node {
            return Ok(());
        }
        Err(Refusal::at(
            recorded,
            format!(
                "{} is there and {} was intended",
                described(&observed),
                described(node)
            ),
        ))
    }
}

/// The node standing at `name`, read through the held descriptor.
///
/// # Errors
///
/// Returns the operating system's refusal when the node cannot be inspected or
/// read — an absent path and a node no tree can represent among them, both of
/// which are disagreements with any intended state.
fn observed_node(held: &Directory, name: &OsStr) -> io::Result<PlannedNode> {
    match held.inspect(name)? {
        NodeState::Directory => Ok(PlannedNode::Directory),
        NodeState::Symlink => Ok(PlannedNode::Symlink {
            target: ContentDigest::compute(
                DigestDomain::FileContent,
                held.read_symlink(name)?.as_encoded_bytes(),
            ),
        }),
        // Anything else is read as a file, and anything that is not one refuses
        // the read rather than being described as something it is not.
        _ => {
            let (bytes, executable) = held.read_file(name)?;
            Ok(PlannedNode::File {
                content: ContentDigest::compute(DigestDomain::FileContent, &bytes),
                executable,
            })
        }
    }
}

/// One node, in the vocabulary a tree records it in.
fn described(node: &PlannedNode) -> String {
    match node {
        PlannedNode::Directory => "a directory".to_owned(),
        PlannedNode::File {
            content,
            executable,
        } => format!(
            "{} holding {content}",
            if *executable {
                "an executable file"
            } else {
                "a file"
            }
        ),
        PlannedNode::Symlink { target } => format!("a symbolic link holding {target}"),
    }
}

/// The single component `path` ends in.
fn name_of(path: &Path) -> OsString {
    path.file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_default()
}

/// Whether the node at `name` holds exactly `value` — read through the held
/// descriptor and compared by content, because a device/inode pair (or its
/// change time, under a coarse file clock) can be handed straight back to a
/// same-tick recreation. Content is the one witness a swap cannot carry over,
/// and a byte-identical occupant is semantically lossless to remove.
fn holds_exactly(held: &Directory, name: &OsStr, witness: Witness) -> bool {
    let read = if witness.symlink {
        held.read_symlink(name)
            .map(|target| (std::os::unix::ffi::OsStringExt::into_vec(target), false))
    } else {
        held.read_file(name)
    };
    read.is_ok_and(|(bytes, executable)| {
        ContentDigest::compute(witness.value.domain(), &bytes) == witness.value
            && executable == witness.executable
    })
}

/// Removes only an empty directory or one non-directory node.
///
/// A recursive walk cannot prove that every descendant still belongs to this
/// attempt, so an occupied directory is deliberately retained as residue.
fn remove_subtree(within: &Directory, name: &OsStr, ops: &dyn Mutations) -> io::Result<()> {
    ops.remove(within, name, within.observe(name)? == NodeState::Directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::ContentDigest;

    fn digest(bytes: &[u8]) -> ContentDigest {
        ContentDigest::compute(DigestDomain::FileContent, bytes)
    }

    fn file(bytes: &[u8]) -> PlannedNode {
        PlannedNode::File {
            content: digest(bytes),
            executable: false,
        }
    }

    fn projection(entries: &[(&str, PlannedNode)]) -> Projection {
        entries
            .iter()
            .map(|(path, node)| (PathBuf::from(path), node.clone()))
            .collect()
    }

    /// A staging name is minted from the destination name, not from whatever
    /// the node is standing under now — so staging an already-staged node does
    /// not nest one spelling inside another.
    ///
    /// Nesting is not only a `NAME_MAX` hazard. A nested name carries two
    /// purposes at once, so nothing reading the directory can tell which stage
    /// minted it, and anything looking for "the displaced entry" would find two
    /// of them. The acquire protocol stages already-staged nodes as a matter of
    /// course, so this is the ordinary case rather than a corner of one.
    #[test]
    fn a_staging_name_is_minted_from_the_destination_name_however_deeply_staged() {
        let once = staging_name(OsStr::new("a.txt"), "displaced");
        assert!(is_staging(&once));
        assert!(once.to_string_lossy().ends_with(".displaced.a.txt"));

        let twice = staging_name(&once, "acquired");
        assert!(is_staging(&twice));
        assert!(
            twice.to_string_lossy().ends_with(".acquired.a.txt"),
            "the second staging names the destination, not the first staging: {twice:?}"
        );
        assert_eq!(
            twice.to_string_lossy().matches(STAGING).count(),
            1,
            "and it wears the prefix once: {twice:?}"
        );

        // An ordinary name is its own destination name, and a prefixed spelling
        // this module did not mint — no sequence, no purpose — is returned
        // whole rather than guessed at, so staging it is merely verbose and
        // never wrong.
        assert_eq!(destination_name(OsStr::new("a.txt")), OsStr::new("a.txt"));
        let malformed = OsString::from(format!("{STAGING}nonsense"));
        assert_eq!(destination_name(&malformed), malformed.as_os_str());
    }

    /// The resolution table of §13.2, row by row, over three operands and
    /// nothing else. Every row states which side moved and what that means.
    #[test]
    fn three_way_resolution_takes_the_side_that_moved_and_conflicts_when_both_did() {
        let base = projection(&[
            ("agreed", file(b"base")),
            ("target-moved", file(b"base")),
            ("destination-moved", file(b"base")),
            ("both-moved", file(b"base")),
            ("both-moved-alike", file(b"base")),
            ("target-removed", file(b"base")),
            ("kind-conflict", file(b"base")),
        ]);
        let target = projection(&[
            ("agreed", file(b"base")),
            ("target-moved", file(b"target")),
            ("destination-moved", file(b"base")),
            ("both-moved", file(b"target")),
            ("both-moved-alike", file(b"agreed")),
            ("kind-conflict", PlannedNode::Directory),
            ("target-only", file(b"target")),
        ]);
        let destination = projection(&[
            ("agreed", file(b"base")),
            ("target-moved", file(b"base")),
            ("destination-moved", file(b"destination")),
            ("both-moved", file(b"destination")),
            ("both-moved-alike", file(b"agreed")),
            ("target-removed", file(b"base")),
            (
                "kind-conflict",
                PlannedNode::Symlink {
                    target: digest(b"elsewhere"),
                },
            ),
            ("destination-only", file(b"destination")),
        ]);

        let conflicts =
            three_way(&base, &target, &destination).expect_err("two paths cannot be settled");
        assert_eq!(
            conflicts
                .iter()
                .map(|conflict| conflict.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["both-moved", "kind-conflict"],
            "and only those two"
        );
        let kind = &conflicts[1];
        assert_eq!(kind.base(), NodeState::File);
        assert_eq!(kind.target(), NodeState::Directory);
        assert_eq!(kind.destination(), NodeState::Symlink);
        assert!(
            kind.to_string()
                .contains("the base holds file, the target holds directory"),
            "{kind}"
        );

        // The same operands with the two conflicting paths dropped resolve
        // completely, one row per rule.
        let without = |projection: &Projection| -> Projection {
            projection
                .iter()
                .filter(|(path, _)| {
                    !path.to_string_lossy().contains("conflict") && *path != Path::new("both-moved")
                })
                .map(|(path, node)| (path.clone(), node.clone()))
                .collect()
        };
        let resolved = three_way(&without(&base), &without(&target), &without(&destination))
            .expect("nothing is left to conflict about");
        assert_eq!(resolved.get(Path::new("agreed")), Some(&file(b"base")));
        assert_eq!(
            resolved.get(Path::new("target-moved")),
            Some(&file(b"target")),
            "changed on the target side alone"
        );
        assert_eq!(
            resolved.get(Path::new("destination-moved")),
            Some(&file(b"destination")),
            "changed on the destination side alone"
        );
        assert_eq!(
            resolved.get(Path::new("both-moved-alike")),
            Some(&file(b"agreed")),
            "both sides moved, and to the same state: there is nothing to settle"
        );
        assert_eq!(
            resolved.get(Path::new("target-removed")),
            None,
            "removed on the target side alone"
        );
        assert_eq!(
            resolved.get(Path::new("target-only")),
            Some(&file(b"target"))
        );
        assert_eq!(
            resolved.get(Path::new("destination-only")),
            Some(&file(b"destination")),
            "absent from base and target alike, so the destination's own file stands"
        );
    }

    /// Two independently-correct per-path resolutions can still describe a
    /// state no filesystem holds. Reporting it as a conflict is the honest
    /// answer: the operands genuinely disagree about what the parent is.
    #[test]
    fn a_resolution_that_puts_a_leaf_where_a_parent_is_needed_conflicts() {
        let base = projection(&[("a", PlannedNode::Directory), ("a/inner", file(b"base"))]);
        let target = projection(&[("a", file(b"target"))]);
        let destination = projection(&[
            ("a", PlannedNode::Directory),
            ("a/inner", file(b"base")),
            ("a/mine", file(b"disjoint")),
        ]);

        let conflicts = three_way(&base, &target, &destination)
            .expect_err("a file at `a` and a file at `a/mine` is not a state");
        assert_eq!(
            conflicts
                .iter()
                .map(|conflict| conflict.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["a/mine"],
            "reported underneath, where the state is actually unholdable"
        );
        assert_eq!(conflicts[0].destination(), NodeState::File);
    }

    /// The result depends on the three operands and nothing else: no
    /// filesystem, no host tooling, no locale, no clock. Stated as a property
    /// over repeated evaluation and over operand order within each map.
    #[test]
    fn a_resolution_depends_on_its_three_operands_and_nothing_else() {
        let base = projection(&[("one", file(b"base")), ("two", file(b"base"))]);
        let target = projection(&[("one", file(b"target")), ("two", file(b"base"))]);
        let destination = projection(&[("one", file(b"base")), ("two", file(b"destination"))]);

        let first = three_way(&base, &target, &destination).expect("resolvable");
        for _ in 0..8 {
            assert_eq!(
                three_way(&base, &target, &destination).expect("resolvable"),
                first,
                "the same three operands always resolve to the same state"
            );
        }
        // And an empty base is a base: everything either side holds is novel.
        let conflicts = three_way(&Projection::new(), &target, &destination)
            .expect_err("both sides introduced different content at both paths");
        assert_eq!(conflicts.len(), 2);
        assert_eq!(conflicts[0].base(), NodeState::Absent);
    }

    /// §14 as a function of its operands. Without a base there is no recorded
    /// statement that a path was managed, so nothing may be removed; with one,
    /// the managed set is base and target together.
    #[test]
    fn the_managed_transition_set_grants_deletion_only_through_a_base() {
        let base = projection(&[("kept", file(b"base")), ("retired", file(b"base"))]);
        let target = projection(&[("kept", file(b"target"))]);

        let unbased = Transition::forced(&target, None);
        assert_eq!(unbased.intended, target);
        assert!(
            unbased.removals.is_empty(),
            "force without a base deletes nothing at all"
        );

        let based = Transition::forced(&target, Some(&base));
        assert_eq!(based.intended, target);
        assert_eq!(
            based.removals.iter().collect::<Vec<_>>(),
            [Path::new("retired")],
            "and only the managed path the target no longer names"
        );

        // A merge removes what its own resolution no longer names, and nothing
        // the destination holds outside it.
        let destination = projection(&[("kept", file(b"base")), ("mine", file(b"disjoint"))]);
        let merged = Transition::merged(target.clone(), &destination);
        assert_eq!(
            merged.removals.iter().collect::<Vec<_>>(),
            [Path::new("mine")],
            "a resolution that drops a path drops it"
        );
    }

    /// §2.4's access-bit arithmetic, as a table over the host's declaration and
    /// the one flag a tree records.
    #[test]
    fn merged_access_bits_correct_only_the_bits_the_flag_governs() {
        for (host, executable, expected, why) in [
            (
                0o750,
                true,
                0o750,
                "narrower than the flag requires, preserved whole",
            ),
            (
                0o750,
                false,
                0o640,
                "contradicted, corrected on the governed bits",
            ),
            (
                0o640,
                true,
                0o740,
                "owner-execute corrected and nothing else",
            ),
            (0o644, false, 0o644, "already agreed"),
            (
                0o4755,
                true,
                0o4755,
                "a set-user-id bit is the host's, not GIWRI's",
            ),
        ] {
            assert_eq!(
                merged_access_bits(host, executable),
                expected,
                "{host:o} + {executable}: {why}"
            );
        }
    }

    /// A staging name is engine-private, states the process that minted it, and
    /// is never the same twice.
    #[test]
    fn a_staging_name_states_its_owner_and_is_never_reused() {
        let first = staging_name(OsStr::new("one.txt"), "displaced");
        let second = staging_name(OsStr::new("one.txt"), "displaced");
        assert_ne!(first, second, "no two staging names anywhere are one name");
        assert!(is_staging(&first) && is_staging(&second));
        assert!(!is_staging(OsStr::new("one.txt")));
        assert_eq!(staging_owner(&first), Some(std::process::id()));
        assert_eq!(staging_owner(OsStr::new("one.txt")), None);
        assert_eq!(
            staging_owner(OsStr::new(".giwri-publish.not-a-process.x")),
            None,
            "a name that states no readable owner has none, and is still only reported"
        );
        assert!(
            first.to_string_lossy().ends_with("one.txt"),
            "and it still says which node it is: {first:?}"
        );
    }

    /// Which refusal the rollback treats as the displacement race is a typed
    /// question, asked of the signal the refusal was raised with.
    ///
    /// It used to be asked of the refusal's own words, by searching the message
    /// for a phrase. That made an operator-facing sentence load-bearing: the
    /// next person to improve the wording would have silently dropped the race
    /// from the ambiguous outcome's unresolved list, with nothing to fail.
    #[test]
    fn the_displacement_race_is_classified_by_its_signal_rather_than_its_wording() {
        let root = tempfile::TempDir::new().expect("a temporary root");
        let held = Directory::open(root.path()).expect("the anchor opens");
        let recorded = Path::new("out");

        // How many refusals a halt carries into the unresolved list, which is
        // the whole of what the classification decides.
        let unresolved = |halted: &Halted| match halted {
            Halted::RolledBack(_) => 0,
            Halted::Unestablished { rollback, .. } => rollback.len(),
        };

        let mut raced = Apply::new(&held, recorded);
        raced.occupant_replaced = true;
        let carried = raced.roll_back(
            Refusal::at(PathBuf::from("out/one"), "any wording at all".to_owned()),
            &HostMutations,
        );
        assert_eq!(
            unresolved(&carried),
            1,
            "the signal is what puts the race in the unresolved list"
        );

        let mut ordinary = Apply::new(&held, recorded);
        let worded = Refusal::at(
            PathBuf::from("out/one"),
            "its preserved occupant was replaced before displacement (found a file)".to_owned(),
        );
        assert_eq!(
            unresolved(&ordinary.roll_back(worded, &HostMutations)),
            0,
            "and the old phrase is just words: nothing classifies by it"
        );
    }

    /// The containment refusal answers about filesystem objects rather than
    /// spellings, so a link cannot carry a destination inside the engine root
    /// under a name that does not look like it.
    #[test]
    fn engine_root_containment_is_asked_of_objects_rather_than_spellings() {
        let root = tempfile::TempDir::new().expect("a temporary root");
        let engine = root.path().join(".giwri");
        std::fs::create_dir_all(engine.join("objects")).expect("the fixture engine root");
        let alias = root.path().join("alias");
        std::os::unix::fs::symlink(&engine, &alias).expect("the fixture link");

        for (destination, expected) in [
            (engine.clone(), "is the project's engine-private root"),
            (alias.clone(), "is the project's engine-private root"),
            (alias.join("objects"), "lies beneath"),
            (alias.join("objects/not/there/yet"), "lies beneath"),
            (root.path().to_path_buf(), "contains"),
        ] {
            let refused = refuse_engine_root(&destination, &engine)
                .expect_err("engine state is not a destination");
            assert!(refused.to_string().contains(expected), "{refused}");
        }
        refuse_engine_root(&root.path().join("out"), &engine)
            .expect("an ordinary destination beside the engine root is fine");
        // A destination with nothing existing above it at all still answers.
        refuse_engine_root(Path::new("/nowhere/at/all/out"), &engine)
            .expect("nothing about it is engine state");
    }
}
