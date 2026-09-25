//! Publish: the ordinary egress from immutable GIWRI state to an external
//! mutable filesystem, in all three of the modes §13 defines.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §13.1:
//!
//! > Default/safe Publish may create destination paths that do not exist but
//! > must not overwrite or delete existing destination content.
//! >
//! > If required paths collide, the operation fails without mutating
//! > conflicting state.
//!
//! [`publish_safe`] is that operation over one immutable tree, and
//! [`publish_safe_file`] is the same operation over one immutable file-content
//! value. Safe publication is create-only: it never displaces, never removes,
//! and never rolls back, because undoing would mean deleting.
//!
//! `--merge` (§13.2) and `--force` (§13.3) are the two modes that *do* displace
//! existing destination state, and both are implemented here:
//! [`publish_merge`] reconciles three states — a stated common base, the source
//! tree, and what the destination actually holds — and refuses whole when the
//! three cannot settle a path between them; [`publish_force`] takes the source
//! as the answer and displaces whatever disagrees. [`PublicationMode`] names
//! all three, and [`safe_publish_disposition`] maps each outcome onto the
//! boundary vocabulary a graph reads.
//!
//! Displacement is the machinery §15 surrounds with preservation-first
//! obligations, and it does not live here: `publish_mutation` owns the
//! displacement lifecycle — the plan, the staged move aside, the ledger of what
//! was done, the rollback that reads it backwards, the settlement that removes
//! only what it can still prove is its own, and the independent verification
//! that follows. This module builds the transition, hands it to that lifecycle,
//! and turns what comes back into a recorded attempt. A reader after the
//! *semantics* of a displacing publication wants `publish_mutation`; a reader
//! after what is recorded about one wants [`PublishAttempt`] below.
//!
//! # Four rules, in the order they apply
//!
//! **Coexistence is not overwriting.** §13 says safe Publish is "appropriate
//! for new experiment reports, summaries, generated artifacts, and other
//! outputs intended to coexist with existing project content". So an existing
//! *directory* where the plan needs a directory is not a collision: the attempt
//! adds entries beside what is already there and destroys nothing. Every other
//! overlap is a collision — a file, a symlink, or anything else where a
//! directory is needed, and anything at all where a leaf is needed.
//!
//! **The refusal is all-or-nothing.** Every destination path is inspected
//! before the first one is created. A collision anywhere refuses the whole
//! attempt with nothing written, which is the strongest honest reading of
//! "fails without mutating conflicting state": an attempt that cannot complete
//! leaves the destination exactly as it found it.
//!
//! **Creation is nevertheless exclusive.** Inspect-then-write is not atomic
//! against a concurrent external writer, so the pre-flight answer is never
//! trusted at the moment of writing. Every creation is `create_new`,
//! `create_dir`, or `symlink` — calls the kernel refuses when something is
//! already there. A pre-flight that says *absent* and a creation that says
//! *occupied* disagree only because reality changed between them, and the
//! creation is the one that is right.
//!
//! **A lost race is reported, never repaired.** §18: "If process/system failure
//! leaves the external effect outcome uncertain, GIWRI must record that
//! ambiguity rather than pretending exactly-once external mutation." When
//! exclusive creation is refused after the attempt has already created paths,
//! the attempt stops and records [`PublishAttemptOutcome::Partial`] naming exactly
//! what it brought into existence. It does **not** roll back. Undoing would
//! mean deleting, safe Publish may never delete, and an attempt that lost a
//! race cannot tell its own bytes from the racer's anyway. A partially
//! published destination is a truthful outcome; a destination silently cleaned
//! up by the loser of a race is not.
//!
//! # Publish is an effect, and effects are not implied
//!
//! §17: "A `GraphInstance` does not inherently modify the user's working tree.
//! Only an explicit external effect such as Publish does." Nothing preserves or
//! records its way into this module. A [`PublishAttempt`] exists in history if
//! and only if somebody called [`publish_safe`], which is what makes Record and
//! Publish distinguishable in persisted history
//! (`docs/storage-and-execution-view-semantics.md` §17 case 16).
//!
//! §16: publishing does not mutate or consume its source. Nothing here writes
//! to the store except the attempt's own body, so one immutable tree may be
//! published to as many destinations as a user likes, each attempt a separate
//! effect observation over one unchanged source identity.
//!
//! # Real copies, never aliases
//!
//! `docs/storage-and-execution-view-semantics.md` §17 case 17: "Publish cannot
//! obtain workflow-authoritative CAS or `RecordRegistry` access merely through
//! filesystem aliasing." The destination receives ordinary bytes, written
//! through the same [`MaterializationCache`] an execution view is built from —
//! which loads through the CAS's own verification and hands back bytes rather
//! than paths. There is no link, no shared inode, and no route from a published
//! file back into engine-authoritative storage.

use crate::materialization_cache::{CacheError, MaterializationCache};
use crate::name_acquisition::{HostMutations, Mutations};
use crate::publish_mutation::{
    Apply, Halted, MergeConflict, Projection, Transition, preserve_destination,
    preserve_projection, projected, refuse_engine_root, residue, three_way,
};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, member, parsed, path_array, path_member, path_value,
    paths, record_identity,
};
use crate::reserved_name_policy::ReservedNamePolicy;
use giwri_domain::ENGINE_STATE_DIRECTORY;
use giwri_domain::{
    AuthorityContext, ContentDigest, DigestDomain, PublishAttemptId, RecordId, RecordKind,
    TreeEntryKind,
};
use giwri_domain::{
    AuthorityEnvelopeError, CanonicalJson, authority_envelope, read_authority_envelope,
};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind,
};
use giwri_threshold::anchored_walk::{Created, Directory, NodeCreation, NodeState};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Component, Path, PathBuf};

/// The mode a published ordinary file carries.
const PUBLISHED_MODE: u32 = 0o644;
/// The mode a published file carries when the tree recorded its execute bit.
const PUBLISHED_EXECUTABLE_MODE: u32 = 0o755;

/// The publication mode an attempt was made under.
///
/// The architecture freezes exactly these three (§13), and each names a
/// different answer to one question: what may this attempt do to state that is
/// already at the destination?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationMode {
    /// Create-only. Creates what is absent, refuses every collision, and
    /// overwrites and deletes nothing.
    Safe,
    /// Three-way reconciliation against an explicit common base. Neither side
    /// is discarded: a path only one side moved takes that side's state, and a
    /// path both sides moved differently is a conflict that mutates nothing.
    Merge,
    /// Applies the target over conflicting managed state without
    /// reconciliation. Force bypasses reconciliation; it does not bypass
    /// preservation, and without an explicit base it deletes nothing at all.
    Force,
}

impl PublicationMode {
    /// Every mode, so a caller enumerating the vocabulary reads it from here.
    ///
    /// A hand-written list of variants is the one place this module's
    /// no-wildcard discipline does not reach on its own: a mode added to the
    /// enum and forgotten here still compiles, and its keyword simply stops
    /// being readable. The assertion below is what closes that — see it for
    /// how.
    pub const ALL: [Self; 3] = [Self::Safe, Self::Merge, Self::Force];

    /// The stable keyword this mode records as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Merge => "merge",
            Self::Force => "force",
        }
    }

    /// The mode one recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(keyword: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.keyword() == keyword)
    }

    /// Whether this mode may displace state that is already at the
    /// destination — and therefore whether it owes §15's preservation.
    #[must_use]
    pub const fn displaces(self) -> bool {
        !matches!(self, Self::Safe)
    }
}

impl fmt::Display for PublicationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// [`PublicationMode::ALL`] holds every mode exactly once, proved at compile
/// time.
///
/// The match below is exhaustive, so a mode added to the enum has no place in
/// the vocabulary until an arm is written for it. Whatever index that arm
/// hands out is then either past the array's end — which is a compile error in
/// this const, because the array of marks is exactly as long — or one another
/// mode already claimed, which the assertion refuses. Either way the only arm
/// that compiles is one whose mode is in `ALL`.
const _: () = {
    let mut claimed = [false; PublicationMode::ALL.len()];
    let mut index = 0;
    while index < PublicationMode::ALL.len() {
        let position = match PublicationMode::ALL[index] {
            PublicationMode::Safe => 0,
            PublicationMode::Merge => 1,
            PublicationMode::Force => 2,
        };
        assert!(
            !claimed[position],
            "every publication mode stands in ALL exactly once"
        );
        claimed[position] = true;
        index += 1;
    }
};

/// The destination state one recorded keyword names.
///
/// The inverse of [`NodeState::keyword`], and the only one: every recorded
/// member that spells a node state reads it back through here rather than
/// restating the vocabulary.
fn node_state_of(keyword: &str) -> Option<NodeState> {
    NODE_STATES
        .into_iter()
        .find(|state| state.keyword() == keyword)
}

/// Every destination state a record can spell, in the order the vocabulary
/// declares them.
///
/// Held apart from [`node_state_of`] so the assertion below has something to
/// address: a state added to the enum and forgotten here would otherwise
/// decode as nothing at all, which is the one drift an exhaustive match cannot
/// catch on a list nobody matches over.
const NODE_STATES: [NodeState; 5] = [
    NodeState::Absent,
    NodeState::Directory,
    NodeState::File,
    NodeState::Symlink,
    NodeState::Other,
];

/// [`NODE_STATES`] holds every state exactly once, proved at compile time, by
/// the same reading the publication modes get above.
const _: () = {
    let mut claimed = [false; NODE_STATES.len()];
    let mut index = 0;
    while index < NODE_STATES.len() {
        let position = match NODE_STATES[index] {
            NodeState::Absent => 0,
            NodeState::Directory => 1,
            NodeState::File => 2,
            NodeState::Symlink => 3,
            NodeState::Other => 4,
        };
        assert!(
            !claimed[position],
            "every node state stands in NODE_STATES exactly once"
        );
        claimed[position] = true;
        index += 1;
    }
};

/// One destination path the attempt would have had to overwrite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collision {
    path: PathBuf,
    found: NodeState,
    needed: NodeState,
}

impl Collision {
    /// The destination path that is occupied.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What is already there.
    #[must_use]
    pub const fn found(&self) -> NodeState {
        self.found
    }

    /// What the source tree needs there.
    #[must_use]
    pub const fn needed(&self) -> NodeState {
        self.needed
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("found", CanonicalJson::string(self.found.keyword())),
            member("needed", CanonicalJson::string(self.needed.keyword())),
            member("path", path_value(&self.path)),
        ])
    }

    /// The collision one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            path: path_member(reader, "path")?,
            found: reader.named("found", node_state_of)?,
            needed: reader.named("needed", node_state_of)?,
        })
    }
}

impl fmt::Display for Collision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: a {} is already here and a {} is needed",
            self.path.display(),
            self.found,
            self.needed
        )
    }
}

/// The refusal that stopped an attempt after it had begun creating paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    path: PathBuf,
    message: String,
}

impl Refusal {
    /// The refusal `message` states about `path`.
    ///
    /// One constructor for every mode, so a located refusal is spelled once
    /// however it was reached — a failed creation, a refused rename, a
    /// rollback that could not restore, or a verification that disagreed.
    ///
    /// Public so that a surface which *renders* refusals can be exercised
    /// against the values it will actually meet. Nothing outside this crate
    /// produces one in earnest: a located refusal is a statement the engine
    /// makes about a destination, and there is no path by which a caller's own
    /// composition of one becomes durable.
    #[must_use]
    pub fn at(path: PathBuf, message: String) -> Self {
        Self { path, message }
    }

    /// The destination path the attempt stopped at.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What refused it, in the reporter's own words.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("message", CanonicalJson::string(&self.message)),
            member("path", path_value(&self.path)),
        ])
    }

    /// The refusal one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            path: path_member(reader, "path")?,
            message: reader.text("message")?.to_owned(),
        })
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

/// The one translation from a failed creation to a located refusal, so a
/// stopped attempt reports where it stopped without each call site restating
/// how to say so.
pub(crate) trait Refused<T> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal>;
}

impl<T> Refused<T> for io::Result<T> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|error| Refusal {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
    }
}

impl<T> Refused<T> for Result<T, NodeCreation> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|refusal| Refusal {
            path: path.to_path_buf(),
            message: refusal.error().to_string(),
        })
    }
}

impl<T> Refused<T> for Result<T, CacheError> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|error| Refusal {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
    }
}

/// What actually happened at the destination.
///
/// These three are the whole outcome vocabulary of safe Publish, and the record
/// carries whichever one is true. None of them is a success that was really
/// something else: a refused attempt says it created nothing, and a stopped
/// attempt says exactly what it created before it stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishAttemptOutcome {
    /// The whole source tree was created at the destination.
    Created {
        /// Every path this attempt brought into existence, in creation order.
        created: Vec<PathBuf>,
    },
    /// The pre-flight found occupied destination paths, so nothing was written.
    RefusedCollision {
        /// Every path that was in the way, in inspection order.
        collisions: Vec<Collision>,
    },
    /// A displacing mode established its whole transition: what it created,
    /// what it replaced, what it removed, and what staging-shaped residue it
    /// found, reported, and left exactly where it was.
    Applied {
        /// Every path this attempt brought into existence.
        created: Vec<PathBuf>,
        /// Every path whose prior content this attempt replaced. The prior
        /// content is in the CAS under the attempt's preserved pre-state.
        replaced: Vec<PathBuf>,
        /// Every managed path this attempt removed, children before parents.
        /// Empty unless a base was given: without one there is no recorded
        /// statement that a path was managed and is now gone (§14).
        removed: Vec<PathBuf>,
        /// Every staging-shaped occupant found at the destination, reported
        /// for the operator and never removed: a name is not ownership
        /// evidence, so nothing this attempt did not itself stage is ever
        /// deleted on the strength of one.
        residue: Vec<PathBuf>,
    },
    /// Three-way resolution could not be established from the three operands
    /// alone. The destination is untouched and every operand is preserved.
    MergeConflicted {
        /// Every path the operands disagree about, in path order.
        conflicts: Vec<MergeConflict>,
    },
    /// The apply stopped, and everything it had done was put back. The
    /// destination holds exactly what the attempt found.
    Reverted {
        /// What stopped it.
        refusal: Refusal,
    },
    /// The apply stopped, or established and then failed its own verification,
    /// and GIWRI cannot establish the destination as either the prior state or
    /// the intended one.
    Ambiguous {
        /// What stopped it, or the verification that disagreed first.
        refusal: Refusal,
        /// Everything that could not be established, in the order it was met.
        unresolved: Vec<Refusal>,
        /// Every path whose displaced node is still intact under a staging
        /// name beside it. Nothing removes one.
        displaced: Vec<PathBuf>,
    },
    /// Creation was refused after the attempt had begun. Whatever is listed in
    /// `created` is at the destination and stays there.
    Partial {
        /// Every path this attempt brought into existence before it stopped.
        /// Empty when the very first creation was refused, which is still a
        /// partially applied attempt rather than a clean refusal — the
        /// pre-flight had already said the destination was free.
        created: Vec<PathBuf>,
        /// What stopped it.
        refusal: Refusal,
    },
}

impl PublishAttemptOutcome {
    /// The stable keyword this outcome records as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Created { .. } => "created",
            Self::RefusedCollision { .. } => "refused_collision",
            Self::Partial { .. } => "partial",
            Self::Applied { .. } => "applied",
            Self::MergeConflicted { .. } => "merge_conflicted",
            Self::Reverted { .. } => "reverted",
            Self::Ambiguous { .. } => "ambiguous",
        }
    }

    /// Every destination path this attempt brought into existence.
    #[must_use]
    pub fn created(&self) -> &[PathBuf] {
        match self {
            Self::Created { created }
            | Self::Partial { created, .. }
            | Self::Applied { created, .. } => created,
            Self::RefusedCollision { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// Every destination path whose prior content this attempt replaced.
    #[must_use]
    // clone-accepted: every PublishAttemptOutcome accessor lists all seven variants so adding a variant fails to compile in each one; a wildcard arm or an applied() helper would trade that for eight fewer lines
    pub fn replaced(&self) -> &[PathBuf] {
        match self {
            Self::Applied { replaced, .. } => replaced,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// Every managed destination path this attempt removed.
    #[must_use]
    // clone-accepted: exhaustive over PublishAttemptOutcome for the same reason as replaced: a new variant must be decided here, not defaulted to empty
    pub fn removed(&self) -> &[PathBuf] {
        match self {
            Self::Applied { removed, .. } => removed,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// Everything an ambiguous outcome could not establish, in the order it
    /// was met.
    #[must_use]
    // clone-accepted: exhaustive over PublishAttemptOutcome; the Ambiguous-only accessors list every other variant so a new one must be placed rather than defaulted to empty
    pub fn unresolved(&self) -> &[Refusal] {
        match self {
            Self::Ambiguous { unresolved, .. } => unresolved,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::Applied { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. } => &[],
        }
    }

    /// Every staging-shaped occupant this attempt reported and left in place.
    #[must_use]
    // clone-accepted: exhaustive over PublishAttemptOutcome like replaced and removed; the Applied-only accessors are written out so a new variant is decided in each
    pub fn residue(&self) -> &[PathBuf] {
        match self {
            Self::Applied { residue, .. } => residue,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// Every path the three-way resolution could not settle.
    #[must_use]
    pub fn conflicts(&self) -> &[MergeConflict] {
        match self {
            Self::MergeConflicted { conflicts } => conflicts,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::Applied { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// Whether the destination was mutated by the attempt this outcome
    /// describes.
    ///
    /// Asked at exactly one moment: when the observation of what happened
    /// cannot be made durable. Recording is what makes an external effect
    /// recoverable, so a persistence failure *after* the effect leaves history
    /// unable to distinguish "GIWRI wrote nothing" from "GIWRI wrote and forgot
    /// it". That is an ambiguity in the strict §18 sense, and this is the
    /// question that decides whether the failure has to say so.
    ///
    /// A collision refused before writing, a merge conflict, and an apply the
    /// rollback fully reverted all leave the destination exactly as it was
    /// found, so their unrecorded failure is an ordinary failure. Everything
    /// else touched something.
    #[must_use]
    pub fn mutated(&self) -> bool {
        match self {
            Self::RefusedCollision { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. } => false,
            Self::Created { created } => !created.is_empty(),
            // Empty or not, a partial had already been cleared to write when
            // something refused it: the pre-flight said the destination was
            // free, and what the attempt met instead is a state it cannot
            // describe as untouched.
            Self::Partial { .. } | Self::Ambiguous { .. } => true,
            // Residue is deliberately not among them. It is what an *earlier*
            // owner left standing at this destination, reported by this attempt
            // and never touched by it, so an apply whose only content is
            // residue changed nothing at all — and calling that a mutation
            // would turn a persistence failure into a claim of an external
            // effect this attempt did not have.
            Self::Applied {
                created,
                replaced,
                removed,
                residue: _,
            } => [created, replaced, removed]
                .into_iter()
                .any(|paths| !paths.is_empty()),
        }
    }

    /// Every path whose displaced node is still under a staging name beside it.
    #[must_use]
    // clone-accepted: exhaustive like unresolved: Ambiguous-only, every other variant named so a new variant is a compile error here
    pub fn displaced(&self) -> &[PathBuf] {
        match self {
            Self::Ambiguous { displaced, .. } => displaced,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::RefusedCollision { .. }
            | Self::Applied { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. } => &[],
        }
    }

    /// Every destination path that was in the way. Empty unless the attempt
    /// was refused, since a collision anywhere refuses it everywhere.
    #[must_use]
    pub fn collisions(&self) -> &[Collision] {
        match self {
            Self::RefusedCollision { collisions } => collisions,
            Self::Created { .. }
            | Self::Partial { .. }
            | Self::Applied { .. }
            | Self::MergeConflicted { .. }
            | Self::Reverted { .. }
            | Self::Ambiguous { .. } => &[],
        }
    }

    /// What stopped the attempt, when something did after it began writing.
    #[must_use]
    pub const fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Partial { refusal, .. }
            | Self::Reverted { refusal }
            | Self::Ambiguous { refusal, .. } => Some(refusal),
            Self::Created { .. }
            | Self::RefusedCollision { .. }
            | Self::Applied { .. }
            | Self::MergeConflicted { .. } => None,
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![member("kind", CanonicalJson::string(self.keyword()))];
        match self {
            Self::Created { created } => members.push(member("created", paths(created))),
            Self::RefusedCollision { collisions } => members.push(member(
                "collisions",
                CanonicalJson::array(collisions.iter().map(Collision::to_canonical_value)),
            )),
            Self::Partial { created, refusal } => {
                members.push(member("created", paths(created)));
                members.push(member("refusal", refusal.to_canonical_value()));
            }
            Self::Applied {
                created,
                replaced,
                removed,
                residue,
            } => {
                members.push(member("created", paths(created)));
                members.push(member("removed", paths(removed)));
                members.push(member("replaced", paths(replaced)));
                members.push(member("residue", paths(residue)));
            }
            Self::MergeConflicted { conflicts } => members.push(member(
                "conflicts",
                CanonicalJson::array(conflicts.iter().map(conflict_value)),
            )),
            Self::Reverted { refusal } => {
                members.push(member("refusal", refusal.to_canonical_value()));
            }
            Self::Ambiguous {
                refusal,
                unresolved,
                displaced,
            } => {
                members.push(member("displaced", paths(displaced)));
                members.push(member("refusal", refusal.to_canonical_value()));
                members.push(member(
                    "unresolved",
                    CanonicalJson::array(unresolved.iter().map(Refusal::to_canonical_value)),
                ));
            }
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The outcome one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        match reader.text("kind")? {
            "created" => Ok(Self::Created {
                created: path_array(reader, "created")?,
            }),
            "refused_collision" => Ok(Self::RefusedCollision {
                collisions: reader
                    .array("collisions")?
                    .iter()
                    .map(|entry| BodyReader::item("collisions", entry, Collision::decode))
                    .collect::<Result<Vec<_>, _>>()?,
            }),
            "partial" => Ok(Self::Partial {
                created: path_array(reader, "created")?,
                refusal: reader.object("refusal", Refusal::decode)?,
            }),
            "applied" => Ok(Self::Applied {
                created: path_array(reader, "created")?,
                replaced: path_array(reader, "replaced")?,
                removed: path_array(reader, "removed")?,
                residue: path_array(reader, "residue")?,
            }),
            "merge_conflicted" => Ok(Self::MergeConflicted {
                conflicts: reader
                    .array("conflicts")?
                    .iter()
                    .map(|entry| BodyReader::item("conflicts", entry, decode_conflict))
                    .collect::<Result<Vec<_>, _>>()?,
            }),
            "reverted" => Ok(Self::Reverted {
                refusal: reader.object("refusal", Refusal::decode)?,
            }),
            "ambiguous" => Ok(Self::Ambiguous {
                refusal: reader.object("refusal", Refusal::decode)?,
                unresolved: reader
                    .array("unresolved")?
                    .iter()
                    .map(|entry| BodyReader::item("unresolved", entry, Refusal::decode))
                    .collect::<Result<Vec<_>, _>>()?,
                displaced: path_array(reader, "displaced")?,
            }),
            other => Err(RecordDecodeError::UnreadableValue {
                member: "kind".to_owned(),
                value: other.to_owned(),
            }),
        }
    }
}

impl fmt::Display for PublishAttemptOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created { created } => write!(f, "created {} path(s)", created.len()),
            Self::RefusedCollision { collisions } => {
                write!(f, "refused: {} collision(s)", collisions.len())
            }
            Self::Partial { created, refusal } => {
                write!(f, "partial after {} path(s): {refusal}", created.len())
            }
            Self::Applied {
                created,
                replaced,
                removed,
                ..
            } => write!(
                f,
                "applied: created {}, replaced {}, removed {} path(s)",
                created.len(),
                replaced.len(),
                removed.len()
            ),
            Self::MergeConflicted { conflicts } => {
                write!(f, "conflicted: {} path(s)", conflicts.len())
            }
            Self::Reverted { refusal } => {
                write!(f, "reverted, the destination is as it was found: {refusal}")
            }
            Self::Ambiguous {
                refusal, displaced, ..
            } => write!(
                f,
                "ambiguous after {refusal}, with {} displaced node(s) intact beside their paths",
                displaced.len()
            ),
        }
    }
}

/// The canonical object one merge conflict records as.
fn conflict_value(conflict: &MergeConflict) -> CanonicalJson {
    let mut members: Vec<_> = conflict
        .sides()
        .into_iter()
        .map(|(side, state)| member(side, CanonicalJson::string(state.keyword())))
        .collect();
    members.push(member("path", path_value(conflict.path())));
    CanonicalJson::object_of_distinct_members(members)
}

/// The conflict one recorded object states.
fn decode_conflict(reader: &BodyReader<'_>) -> Result<MergeConflict, RecordDecodeError> {
    Ok(MergeConflict::restored(
        path_member(reader, "path")?,
        reader.named("base", node_state_of)?,
        reader.named("destination", node_state_of)?,
        reader.named("target", node_state_of)?,
    ))
}

/// Where an attempt published to, and what was there beforehand.
///
/// This is evidence rather than identity, in the same sense as Capture's
/// source-root evidence: a destination is a location on one machine's mutable
/// filesystem, and the same tree published elsewhere is the same tree. Safe
/// Publish displaces nothing, so the pre-state it needs to record is what was
/// standing at the destination root — not a Capture of it. Capturing the
/// destination is what §13.2 and §13.3 require *because* they displace, and
/// this mode has nothing to displace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinationEvidence {
    root: PathBuf,
    pre_state: NodeState,
}

impl DestinationEvidence {
    /// The external mutable destination that was written to.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What stood at the destination root before the attempt began.
    #[must_use]
    pub const fn pre_state(&self) -> NodeState {
        self.pre_state
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("pre_state", CanonicalJson::string(self.pre_state.keyword())),
            member("root", path_value(&self.root)),
        ])
    }

    /// The evidence one recorded `destination` object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            root: path_member(reader, "root")?,
            pre_state: reader.named("pre_state", node_state_of)?,
        })
    }
}

/// One durable observation that GIWRI attempted to apply immutable state to an
/// external mutable filesystem.
///
/// Its identity is its own `UUIDv7`, minted per attempt. The source it names is
/// content-derived and shared with every other attempt over that tree, so
/// §16's "the same tree may be published repeatedly to different destinations"
/// is a property of these two identity classes rather than a rule to enforce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishAttempt {
    attempt: PublishAttemptId,
    source: ContentDigest,
    destination: DestinationEvidence,
    mode: PublicationMode,
    outcome: PublishAttemptOutcome,
    authority: AuthorityContext,
    preserved_pre_state: Option<ContentDigest>,
    merged_result: Option<ContentDigest>,
}

impl PublishAttempt {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::PublishAttempt;

    /// This attempt's own identity.
    #[must_use]
    pub const fn attempt(&self) -> PublishAttemptId {
        self.attempt
    }

    /// The identity the registry admits this attempt under.
    ///
    /// An attempt identity and its record identity are one `UUIDv7` seen from
    /// two vocabularies rather than two identities to keep in agreement.
    ///
    /// # Panics
    ///
    /// Cannot panic: a [`PublishAttemptId`] is a validated version 7 UUID,
    /// which is exactly what [`RecordId::new`] requires.
    #[must_use]
    pub fn id(&self) -> RecordId {
        RecordId::new(RecordKind::PublishAttempt, self.attempt.as_uuid())
            .expect("an attempt identity is already a version 7 UUID")
    }

    /// The immutable content — one file or one tree — this attempt published.
    /// Unchanged by the attempt, whatever became of the destination.
    #[must_use]
    pub const fn source(&self) -> ContentDigest {
        self.source
    }

    /// Where it published to, and what was there beforehand.
    #[must_use]
    pub const fn destination(&self) -> &DestinationEvidence {
        &self.destination
    }

    /// Which publication mode was attempted.
    #[must_use]
    pub const fn mode(&self) -> PublicationMode {
        self.mode
    }

    /// What actually happened.
    #[must_use]
    pub const fn outcome(&self) -> &PublishAttemptOutcome {
        &self.outcome
    }

    /// The immutable tree holding exactly what stood at the destination before
    /// this attempt touched it, when the attempt was one that could displace
    /// something.
    ///
    /// This is §15's obligation as an identity: whatever the attempt went on to
    /// overwrite or delete is recoverable through recorded immutable GIWRI
    /// content, and this names it. It is **not** a `CaptureRecord`: source-root
    /// evidence structurally carries project-configuration facts, and an
    /// arbitrary destination on somebody's filesystem has none, so recording
    /// one would be a false statement about where the content came from
    /// (`docs/boundary-summon-semantics.md` §7). Safe Publish displaces
    /// nothing, so it records nothing here.
    #[must_use]
    pub const fn preserved_pre_state(&self) -> Option<ContentDigest> {
        self.preserved_pre_state
    }

    /// The immutable tree a successful three-way resolution produced — §13.2's
    /// `R18`, preserved before the destination was mutated toward it, and
    /// existing independently of whether that mutation resolved (§16).
    #[must_use]
    pub const fn merged_result(&self) -> Option<ContentDigest> {
        self.merged_result
    }

    /// Whose authority was exercised, when, and why.
    #[must_use]
    pub const fn authority(&self) -> &AuthorityContext {
        &self.authority
    }

    /// The canonical RFC 8785 bytes of this record body.
    ///
    /// # Errors
    ///
    /// Returns [`AuthorityEnvelopeError`] when the envelope's wall-clock
    /// reading has no exact canonical JSON number. Nothing else here can fail.
    pub fn to_canonical_bytes(&self) -> Result<Vec<u8>, AuthorityEnvelopeError> {
        let mut members = vec![
            member("authority", authority_envelope(&self.authority)?),
            member("destination", self.destination.to_canonical_value()),
            member("id", CanonicalJson::string(self.id().to_string())),
            member("mode", CanonicalJson::string(self.mode.keyword())),
            member("outcome", self.outcome.to_canonical_value()),
            member("source", CanonicalJson::string(self.source.to_string())),
        ];
        // Both are absent from a mode that has nothing to say with them, which
        // is what keeps safe Publish's recorded bytes exactly the bytes they
        // have always been: an optional member that is never present cannot
        // move an existing one.
        for (name, digest) in [
            ("merged_result", self.merged_result),
            ("preserved_pre_state", self.preserved_pre_state),
        ] {
            if let Some(digest) = digest {
                members.push(member(name, CanonicalJson::string(digest.to_string())));
            }
        }
        Ok(body(members))
    }

    /// The attempt one recorded body states.
    ///
    /// Beside [`PublishAttempt::to_canonical_bytes`], which it inverts exactly.
    /// The publication mode is read through the same closed vocabulary the
    /// encoder spelled: a body naming a mode this build does not implement is
    /// refused rather than read as `safe`, because a merge or force attempt
    /// misread as create-only would misreport what happened at a destination.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits — an `id` from
    /// another record family included.
    ///
    /// # Panics
    ///
    /// Cannot panic: a [`RecordId`] that parsed is already a validated version
    /// 7 UUID, which is exactly what [`PublishAttemptId::from_uuid`] requires.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        BodyReader::of_record(&parsed_body, |reader| {
            let id: RecordId = record_identity(reader, RecordKind::PublishAttempt)?;
            Ok(Self {
                attempt: PublishAttemptId::from_uuid(id.as_uuid())
                    .expect("a record identity is already a version 7 UUID"),
                source: reader.named("source", |source| source.parse().ok())?,
                destination: reader.object("destination", DestinationEvidence::decode)?,
                mode: reader.named("mode", PublicationMode::of_keyword)?,
                outcome: reader.object("outcome", PublishAttemptOutcome::decode)?,
                preserved_pre_state: optional_digest(reader, "preserved_pre_state")?,
                merged_result: optional_digest(reader, "merged_result")?,
                authority: read_authority_envelope(reader, "authority")?,
            })
        })
    }
}

/// The content identity one optional member names, when the body states it.
fn optional_digest(
    reader: &BodyReader<'_>,
    member: &'static str,
) -> Result<Option<ContentDigest>, RecordDecodeError> {
    reader
        .optional_text(member)?
        .map(|text| {
            text.parse()
                .map_err(|_| RecordDecodeError::UnreadableValue {
                    member: member.to_owned(),
                    value: text.to_owned(),
                })
        })
        .transpose()
}

/// The terminal disposition one completed safe-Publish outcome determines.
///
/// `docs/boundary-summon-semantics.md` §6 draws the line, and this is the only
/// place it is drawn: `execution_failed` is used only when the attempt can
/// establish a failed outcome *without uncertain external mutation*, and where
/// that distinction cannot be established the disposition must be
/// `publish_ambiguous`.
///
/// - `created` — the whole source is at the destination. `resolved`.
/// - `refused_collision` — the pre-flight established occupied paths and wrote
///   nothing, so the destination is exactly as the caller left it.
///   `execution_failed`, and the destination is unchanged.
/// - `partial` — creation had already begun when something refused it. Whatever
///   `created` lists is at the destination and stays there, and GIWRI cannot
///   establish the destination as either the prior state or the intended one.
///   `publish_ambiguous`, with its progress retained and no automatic replay.
///
/// A Publish that never reached an outcome at all is not this function's
/// business: every [`PublishFailure`] is refused before the destination is
/// touched, so it is an `execution_failed` with no attempt record to map.
///
/// The match is exhaustive over the whole outcome vocabulary rather than
/// defaulted, so a future merge or force mode that widens
/// [`PublishAttemptOutcome`] cannot inherit a mapping written for create-only
/// semantics: it fails to compile here, at the one function that decides what
/// an outcome means, which is the strongest refusal a defaulted arm could not
/// give.
#[must_use]
pub const fn safe_publish_disposition(outcome: &PublishAttemptOutcome) -> Disposition {
    match outcome {
        PublishAttemptOutcome::Created { .. } => Disposition::Resolved,
        PublishAttemptOutcome::RefusedCollision { .. } => Disposition::ExecutionFailed,
        PublishAttemptOutcome::Partial { .. } | PublishAttemptOutcome::Ambiguous { .. } => {
            Disposition::PublishAmbiguous
        }
        // The three displacing-mode outcomes that are not already ambiguous. A boundary Activation authors no
        // `mode` key at all (§13), so safe is the only mode it can reach and
        // none of these can arrive here from an authored graph. One that did
        // would mean the engine had run a mode the authored surface cannot
        // express, which is a defect in the contract between the two rather
        // than anything the destination did — so it is the typed
        // `contract_failed`, stated here once, and never a disposition that
        // reads as an ordinary execution outcome.
        PublishAttemptOutcome::Applied { .. }
        | PublishAttemptOutcome::MergeConflicted { .. }
        | PublishAttemptOutcome::Reverted { .. } => Disposition::ContractFailed,
    }
}

/// What one completed Publish attempt produced.
///
/// An attempt that refused a collision completed: it reached a definite outcome
/// and recorded it. Only a failure that prevented an outcome from existing at
/// all is a [`PublishFailure`].
#[derive(Debug, Clone)]
pub struct PublishOutcome {
    record: PublishAttempt,
    finalized: Finalized,
}

impl PublishOutcome {
    /// The admitted attempt.
    #[must_use]
    pub const fn record(&self) -> &PublishAttempt {
        &self.record
    }

    /// What happened at the destination.
    #[must_use]
    pub const fn outcome(&self) -> &PublishAttemptOutcome {
        &self.record.outcome
    }

    /// The registry admissions this attempt finalized.
    #[must_use]
    pub const fn finalized(&self) -> &Finalized {
        &self.finalized
    }
}

/// Why a Publish attempt has no admitted attempt record.
///
/// All but one of these is refused before the destination is touched, so the
/// failure is a destination in exactly the state the caller left it and no
/// attempt record because no attempt was made. [`PublishFailure::Unrecorded`]
/// is the exception, and it exists because the alternative was worse: an
/// external effect that really happened, reported as a plain storage error, is
/// indistinguishable from one that never began.
#[derive(Debug)]
pub enum PublishFailure {
    /// The destination was mutated and the observation of that could not be
    /// made durable.
    ///
    /// §18: "If process/system failure leaves the external effect outcome
    /// uncertain, GIWRI must record that ambiguity rather than pretending
    /// exactly-once external mutation." Recording is precisely what failed
    /// here, so the ambiguity cannot be recorded — it is carried out to the
    /// caller instead, with the outcome the destination actually reached and
    /// the paths that outcome names, so that a recovery has the same facts a
    /// record would have carried.
    Unrecorded {
        /// What actually happened at the destination.
        outcome: Box<PublishAttemptOutcome>,
        /// Why the observation could not become durable.
        reason: Box<PublishFailure>,
    },
    /// The immutable source could not be fully produced, so there was nothing
    /// truthful to publish. §4 of the storage semantics classifies an
    /// unavailable value as an infrastructure failure, never as content that
    /// happens to be absent.
    Source(StoreError),
    /// The source names preserved content of a kind this operation does not
    /// publish. Refused before any destination path is even inspected, and it
    /// names the kind that was found beside the kind that was needed — the
    /// content exists, so calling it missing would be untrue.
    SourceKind {
        /// The canonical identity that was offered.
        source: ContentDigest,
        /// The identity domain this operation publishes.
        needed: DigestDomain,
    },
    /// The destination could not be inspected, so no honest pre-flight answer
    /// exists and the attempt refuses rather than writing blind.
    Destination(Refusal),
    /// The attempt could not be canonicalized.
    Encoding(AuthorityEnvelopeError),
    /// The attempt could not become durable or authoritative.
    Storage(StoreError),
    /// A merge was asked for with no common base. The base is explicit and
    /// required, because there is no honest inference of "what both sides came
    /// from" available to the engine and a merge run against a guessed
    /// ancestor is a merge nobody authorized. Refused before anything is
    /// resolved and before the destination is inspected.
    MissingBase,
}

impl PublishFailure {
    /// The outcome the destination reached, and why recording it failed, when
    /// this is an external effect that really happened and was not recorded.
    ///
    /// Every other failure answers `None`, which is the honest reading: it was
    /// refused before the destination was touched, so there is no outcome to
    /// report and nothing uncertain about the destination.
    #[must_use]
    pub fn unrecorded(&self) -> Option<(&PublishAttemptOutcome, &Self)> {
        match self {
            Self::Unrecorded { outcome, reason } => Some((outcome, reason)),
            Self::Source(_)
            | Self::SourceKind { .. }
            | Self::Destination(_)
            | Self::Encoding(_)
            | Self::Storage(_)
            | Self::MissingBase => None,
        }
    }
}

impl fmt::Display for PublishFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Destination(refusal) => refusal.fmt(f),
            Self::Encoding(error) => error.fmt(f),
            Self::Source(error) | Self::Storage(error) => error.fmt(f),
            Self::SourceKind { source, needed } => write!(
                f,
                "{source} names {} content and this Publish applies {needed} content",
                source.domain()
            ),
            Self::MissingBase => f.write_str(
                "merge Publish reconciles three states and the common one is never inferred: \
                 state the base",
            ),
            Self::Unrecorded { outcome, reason } => write!(
                f,
                "the destination was mutated ({outcome}) and the attempt could not be \
                 recorded, so the effect is real and unrecorded: {reason}"
            ),
        }
    }
}

impl std::error::Error for PublishFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Source(error) | Self::Storage(error) => Some(error),
            Self::Destination(_) | Self::SourceKind { .. } | Self::MissingBase => None,
            Self::Encoding(error) => Some(error),
            Self::Unrecorded { reason, .. } => Some(reason.as_ref()),
        }
    }
}

impl From<AuthorityEnvelopeError> for PublishFailure {
    fn from(error: AuthorityEnvelopeError) -> Self {
        Self::Encoding(error)
    }
}

impl From<StoreError> for PublishFailure {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

/// One node the source tree requires at the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PlannedNode {
    Directory,
    File {
        content: ContentDigest,
        executable: bool,
    },
    Symlink {
        target: ContentDigest,
    },
}

impl PlannedNode {
    /// The destination state this node needs to occupy.
    pub(crate) const fn needed(&self) -> NodeState {
        match self {
            Self::Directory => NodeState::Directory,
            Self::File { .. } => NodeState::File,
            Self::Symlink { .. } => NodeState::Symlink,
        }
    }
}

/// One planned creation, at a path relative to the destination root.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlannedEntry {
    path: PathBuf,
    node: PlannedNode,
}

/// Publishes the immutable tree `source_tree` into `destination` in create-only
/// safe mode, then records one attempt saying what happened.
///
/// The source is neither mutated nor consumed: the same tree may be published
/// again, here or elsewhere, and each call is a separate effect observation
/// (§16). A collision refuses the attempt with the destination untouched and
/// still records it, because "GIWRI declined to overwrite your files" is a
/// historical fact worth having.
///
/// `cache` supplies the bytes, through the same expansion tier an execution
/// view is materialized from. It must sit beneath the *source* project's
/// engine-private root and never beneath the destination: the destination is
/// somebody else's filesystem and receives published content only.
///
/// # Errors
///
/// Returns [`PublishFailure::Source`] when the tree or any value beneath it
/// cannot be produced, [`PublishFailure::Destination`] when the destination
/// cannot be inspected, [`PublishFailure::Encoding`] when the authority
/// envelope has no canonical spelling, and [`PublishFailure::Storage`] when the
/// attempt could not be preserved or admitted. A collision is never among them.
pub fn publish_safe<P, R>(
    source_tree: &ContentDigest,
    destination: &Path,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    // The whole plan is built, and every value it needs proven available,
    // before one destination path is inspected. A source that cannot be fully
    // produced is an infrastructure failure with no external effect at all.
    let mut plan = Vec::new();
    plan_tree(content, source_tree, Path::new(""), &mut plan)?;

    let Approach {
        anchor,
        steps,
        chain,
    } = approach(destination, &plan)?;
    let (descent, collisions) = preflight(&anchor, &steps)?;

    // The pre-state is read out of the same descent that inspected everything
    // else, so the recorded evidence describes what the attempt found rather
    // than a second, later look at the same name.
    let pre_state = destination_state(&anchor, &descent, chain)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;

    let outcome = if collisions.is_empty() {
        apply(content, cache, &anchor, &steps, descent)
    } else {
        PublishAttemptOutcome::RefusedCollision { collisions }
    };

    let record = PublishAttempt {
        attempt: PublishAttemptId::generate(),
        source: *source_tree,
        destination: DestinationEvidence {
            root: destination.to_path_buf(),
            pre_state,
        },
        mode: PublicationMode::Safe,
        outcome,
        authority,
        preserved_pre_state: None,
        merged_result: None,
    };

    record_attempt(record, content, registry)
}

/// Preserves and admits one completed attempt, whichever source shape it
/// published. This is the one place an attempt becomes durable and
/// authoritative, so a change to the envelope reaches file and tree Publish
/// together.
///
/// The body is preserved before the identity that names it can be admitted.
/// The outcome is already known and already applied, so what an interruption
/// between these two leaves is unreferenced content in the store — never an
/// authoritative attempt whose body cannot be read.
fn record_attempt<P, R>(
    record: PublishAttempt,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    // Every refusal [`admit_attempt`] can return is a refusal *after* the
    // attempt reached its outcome, and the destination is whatever that outcome
    // says it is. A Publish that has already mutated never rolls back, so a
    // refusal from here cannot be reported as a plain failure without
    // discarding an external effect that already happened and that nothing is
    // going to undo. The outcome is carried out with the refusal instead —
    // every path it established included — so the caller can say what is true:
    // the effect stands and the record of it does not.
    //
    // The wrapping is done once, here, rather than at each fallible step, so
    // there is no persistence step whose refusal can be added later and quietly
    // escape as a plain failure.
    //
    // The one refusal that stays plain is the one whose outcome touched
    // nothing: a refused collision that then failed to record has no external
    // effect to be uncertain about, and calling it unrecorded would send a
    // recovery looking for changes that were never made.
    match admit_attempt(&record, content, registry) {
        Ok(finalized) => Ok(PublishOutcome { record, finalized }),
        Err(reason) if record.outcome.mutated() => Err(PublishFailure::Unrecorded {
            outcome: Box::new(record.outcome),
            reason: Box::new(reason),
        }),
        Err(reason) => Err(reason),
    }
}

/// Preserves one attempt's body and admits its identity, in that order.
///
/// Split out from [`record_attempt`] so the persistence sequence is one
/// expression whose every refusal has the same meaning to its caller: the
/// destination is in whatever state the outcome names and this record did not
/// happen. What an interruption between the two leaves is unreferenced content
/// in the store — never an authoritative attempt whose body cannot be read.
fn admit_attempt<P, R>(
    record: &PublishAttempt,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<Finalized, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let preserved = content.preserve(PublishAttempt::DOMAIN, &record.to_canonical_bytes()?)?;
    let mut transaction = registry.begin()?;
    transaction.admit(record.id(), preserved)?;
    Ok(transaction.finalize()?)
}

/// Publishes one immutable `file-content` value to exactly `destination` in
/// create-only safe mode, recording the same `PublishAttempt` family through
/// the same outcome vocabulary as tree Publish.
///
/// A bare file carries no tree intent metadata and therefore has one portable
/// publication shape: exactly one ordinary file at mode `0644` — an executable
/// single file is published from the tree that records its bit. Parents are
/// not synthesized either: unlike a tree, a file source contains no directory
/// structure to publish, so the destination's existing parent must be a
/// directory.
///
/// An occupied destination is a recorded refusal, not a failure, and the
/// collision names what actually stood there — a directory, a symlink, or
/// whatever else [`NodeState`] observed. A creation the pre-flight cleared but
/// the kernel then refused records [`PublishAttemptOutcome::Partial`], exactly
/// as a one-node tree attempt would.
///
/// # Errors
///
/// Returns [`PublishFailure::SourceKind`] when `source` is not file content —
/// refused before any destination path is inspected, naming the kind — and
/// otherwise the same failures as [`publish_safe`]. The source's bytes are
/// read only once the destination is proven absent: an occupied destination
/// is a recorded refusal that needs no bytes and pays no load.
pub fn publish_safe_file<P, R>(
    source: ContentDigest,
    destination: &Path,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if source.domain() != DigestDomain::FileContent {
        return Err(PublishFailure::SourceKind {
            source,
            needed: DigestDomain::FileContent,
        });
    }
    // The parent chain is descended rather than looked up: the same no-follow
    // walk the tree shape uses, stopping one node short of the destination
    // because a bare file synthesizes no directories. That is what absorbs the
    // old separate `metadata(parent)` check-then-use — the descriptor this
    // descent ends on is the descriptor the creation writes through.
    let Approach {
        anchor,
        steps,
        chain,
    } = approach(destination, &[])?;
    let parents = chain.saturating_sub(1);

    let mut open: Vec<Option<Directory>> = steps.iter().map(|_| None).collect();
    for (index, step) in steps.iter().enumerate().take(parents) {
        let ancestor = &step.recorded;
        let parent = descriptor(&anchor, &steps, &mut open, steps[index].parent, ancestor)
            .map_err(PublishFailure::Destination)?;
        let found = parent
            .observe(&steps[index].name)
            .refused_at(ancestor)
            .map_err(PublishFailure::Destination)?;
        if found != NodeState::Directory {
            return Err(PublishFailure::Destination(Refusal {
                path: ancestor.clone(),
                message: if found == NodeState::Absent {
                    "destination parent does not exist".to_owned()
                } else {
                    "destination parent is not a directory".to_owned()
                },
            }));
        }
    }

    // Observed first, so the recorded pre-state describes what the attempt
    // found rather than what it went on to create.
    let (parent, name) = match steps.last() {
        Some(leaf) => {
            let (above, recorded, name) = (leaf.parent, leaf.recorded.clone(), leaf.name.clone());
            let parent = descriptor(&anchor, &steps, &mut open, above, &recorded)
                .map_err(PublishFailure::Destination)?;
            (parent, Some(name))
        }
        // The destination is the anchor itself — publishing to `/`. There is no
        // parent pre-flight to run and no name to create.
        None => (&anchor, None),
    };
    let pre_state = match &name {
        Some(name) => parent.observe(name),
        None => parent.observe_self(),
    }
    .refused_at(destination)
    .map_err(PublishFailure::Destination)?;

    let outcome = if let (NodeState::Absent, Some(name)) = (pre_state, name.as_ref()) {
        // Loaded only now: cheap inspection precedes the expensive read, so
        // an occupied destination is refused without paying the source's
        // load and verification — the refusal needs no bytes.
        let bytes = content.load(&source).map_err(PublishFailure::Source)?;
        let mut created = Vec::new();
        match place_file_bytes(
            parent,
            name,
            &bytes,
            PUBLISHED_MODE,
            destination,
            &mut created,
        ) {
            Ok(()) => PublishAttemptOutcome::Created { created },
            Err(refusal) => PublishAttemptOutcome::Partial { created, refusal },
        }
    } else {
        PublishAttemptOutcome::RefusedCollision {
            collisions: vec![Collision {
                path: destination.to_path_buf(),
                found: pre_state,
                needed: NodeState::File,
            }],
        }
    };

    record_attempt(
        PublishAttempt {
            attempt: PublishAttemptId::generate(),
            source,
            destination: DestinationEvidence {
                root: destination.to_path_buf(),
                pre_state,
            },
            mode: PublicationMode::Safe,
            outcome,
            authority,
            preserved_pre_state: None,
            merged_result: None,
        },
        content,
        registry,
    )
}

/// The flattened projection of the tree `digest` names, availability proven.
///
/// The one expansion every mode plans from: safe Publish reads it as an ordered
/// creation list, and the displacing modes read it as a path-keyed state to
/// merge and to reach.
pub(crate) fn planned_tree<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    digest: &ContentDigest,
) -> Result<Vec<(PathBuf, PlannedNode)>, PublishFailure> {
    let mut plan = Vec::new();
    plan_tree(content, digest, Path::new(""), &mut plan)?;
    Ok(plan
        .into_iter()
        .map(|entry| (entry.path, entry.node))
        .collect())
}

/// Publishes `source_tree` over `destination` in three-way merge mode against
/// the explicit common `base`.
///
/// §13.2's ordering, in full and in this order: the destination's current state
/// is preserved as immutable content **inside the transition**; the three-way
/// resolution runs over the three immutable operands and nothing else; a
/// conflict records [`PublishAttemptOutcome::MergeConflicted`] with the
/// destination untouched; and a success becomes the immutable merged tree
/// `R18`, preserved **before** the destination is mutated toward it.
///
/// The base is explicit because it has to be. There is no honest inference of
/// "what both sides came from" available to the engine, and a merge run against
/// a guessed base is a merge whose result nobody authorized.
///
/// Resolution is whole-file: a path only one side moved takes that side, and a
/// path both sides moved differently is a conflict. GIWRI does not merge inside
/// a file in V1.
///
/// # Errors
///
/// Returns [`PublishFailure::MissingBase`] when `displacement` states none —
/// the common ancestor is never inferred — and otherwise the failures
/// [`publish_safe`] returns, plus [`PublishFailure::Destination`] when the
/// destination is, holds, or lies within the project's engine-private root,
/// when it cannot be preserved, or when it is not a directory.
pub fn publish_merge<P, R>(
    displacement: Displacement<'_>,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    if displacement.base.is_none() {
        return Err(PublishFailure::MissingBase);
    }
    displacing(
        Displacing {
            mode: PublicationMode::Merge,
            displacement,
        },
        authority,
        content,
        cache,
        registry,
        &HostMutations,
    )
}

/// Publishes `source_tree` over `destination` in force mode, applying it over
/// conflicting managed state without reconciliation.
///
/// §13.3, and the sentence under it that is the whole point:
///
/// > **Force bypasses reconciliation. It does not bypass preservation.**
///
/// The destination's current state becomes immutable GIWRI content before one
/// byte of it is displaced, so a forced choice that turns out to be wrong is
/// undone by publishing the preserved pre-state back.
///
/// `base` is force's **deletion authority and nothing else** (§14). Without
/// one, force replaces conflicting managed paths and deletes nothing at all:
/// there is no recorded statement that any path was managed and is now gone, so
/// inferring a deletion would be inventing one. With one, the managed
/// transition set is the base's paths together with the target's, and a managed
/// path the target no longer names may be removed. A destination-only file
/// outside that set is never in the transition and always survives.
///
/// # Errors
///
/// The same failures as [`publish_merge`].
pub fn publish_force<P, R>(
    displacement: Displacement<'_>,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    displacing(
        Displacing {
            mode: PublicationMode::Force,
            displacement,
        },
        authority,
        content,
        cache,
        registry,
        &HostMutations,
    )
}

/// What a displacing publication is asked to apply, and where.
///
/// One value rather than four arguments because the four are one statement:
/// this immutable state, reconciled against that recorded base, over that
/// destination, on behalf of that project — and reading any of them without the
/// others answers nothing.
#[derive(Debug, Clone, Copy)]
pub struct Displacement<'a> {
    /// The immutable tree to apply.
    pub source_tree: &'a ContentDigest,
    /// The recorded state both sides came from. Required by merge, where it is
    /// the common ancestor the resolution runs against; optional for force,
    /// where it is the deletion authority and nothing else (§14).
    pub base: Option<&'a ContentDigest>,
    /// The external mutable destination.
    pub destination: &'a Path,
    /// The project on whose behalf this is published — the one whose
    /// engine-private root is never a destination.
    pub project_root: &'a Path,
}

/// One displacing publication's operands, with the mode this module chose.
#[derive(Clone, Copy)]
struct Displacing<'a> {
    mode: PublicationMode,
    displacement: Displacement<'a>,
}

/// The whole displacing transition, in the order §15 requires it.
///
/// `ops` is the rename/unlink seam. Every step that can leave the destination
/// in a state the attempt has to describe honestly — a rollback restore refused
/// by a concurrent writer, a rename refused by the operating system for a
/// reason no permission bit can provoke — reaches the filesystem through it, so
/// that those arms are exercised by substitution rather than left as prose.
fn displacing<P, R>(
    operands: Displacing<'_>,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    registry: &R,
    ops: &dyn Mutations,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let Displacing {
        mode,
        displacement:
            Displacement {
                source_tree,
                base,
                destination,
                project_root,
            },
    } = operands;

    let Reached {
        ancestry,
        pre_state,
        ancestors,
        target,
        based,
        preserved,
        current,
    } = reach(source_tree, base, destination, project_root, content, cache)?;

    let root = ancestry.destination();

    // 4. Resolve, purely. A conflict mutates nothing.
    let (transition, merged_result) =
        match resolve(mode, &target, based.as_ref(), &current, content)? {
            Resolution::Applicable(transition, merged) => (transition, merged),
            Resolution::Conflicted(conflicts) => {
                return record_displacing(
                    Recorded {
                        mode,
                        source: *source_tree,
                        destination,
                        pre_state,
                        preserved,
                        merged: None,
                        // The conflict itself is the outcome only while the
                        // destination really is as it was found, which is what
                        // the unwind establishes for the ancestors this attempt
                        // created reaching it.
                        outcome: untouched(
                            PublishAttemptOutcome::MergeConflicted { conflicts },
                            &ancestry,
                            ops,
                        ),
                    },
                    authority,
                    content,
                    registry,
                );
            }
        };

    // 5. Apply, and 6. verify.
    let residue = sweep(root, destination);
    let mut apply = Apply::new(root, destination);
    let outcome = match apply.run(content, cache, &transition, &current, ops) {
        Err(Halted::RolledBack(refusal)) => {
            untouched(PublishAttemptOutcome::Reverted { refusal }, &ancestry, ops)
        }
        Err(Halted::Unestablished {
            refusal,
            rollback,
            displaced,
        }) => PublishAttemptOutcome::Ambiguous {
            refusal,
            unresolved: rollback,
            displaced,
        },
        Ok(()) => established(&mut apply, &transition, ancestors, residue),
    };

    record_displacing(
        Recorded {
            mode,
            source: *source_tree,
            destination,
            pre_state,
            preserved,
            merged: merged_result,
            outcome,
        },
        authority,
        content,
        registry,
    )
}

/// What an apply that ran to completion leaves, once §15's fifth property has
/// re-observed the destination.
///
/// The verification is a second, independent reading rather than a restatement
/// of what the apply believes it did, so a disagreement here is not a failure of
/// the apply — it is a destination something else changed underneath it, which
/// is exactly the ambiguity the outcome vocabulary has a word for.
fn established(
    apply: &mut Apply<'_>,
    transition: &Transition,
    ancestors: Vec<PathBuf>,
    residue: Vec<PathBuf>,
) -> PublishAttemptOutcome {
    match apply.verify(transition).split_first() {
        None => PublishAttemptOutcome::Applied {
            created: ancestors
                .into_iter()
                .chain(std::mem::take(&mut apply.created))
                .collect(),
            replaced: std::mem::take(&mut apply.replaced),
            removed: std::mem::take(&mut apply.removed),
            // The staging this settlement could not clear joins what an earlier
            // owner left standing: both are occupants nobody proved removable,
            // and an outcome naming only one of them would hide the one this
            // attempt is answerable for.
            residue: residue
                .into_iter()
                .chain(std::mem::take(&mut apply.residue))
                .collect(),
        },
        Some((first, rest)) => PublishAttemptOutcome::Ambiguous {
            refusal: first.clone(),
            unresolved: rest.to_vec(),
            displaced: Vec::new(),
        },
    }
}

/// `outcome`, once the destination it claims to have left alone really is.
///
/// Two outcomes say the destination is exactly as the attempt found it: a merge
/// that resolved to nothing appliable, and an apply whose rollback restored
/// everything. Both are stated *after* `reach` may already have created the
/// destination's missing ancestors, so the claim is only true once those are
/// gone again. An ancestor that cannot be removed makes the claim false, and
/// the honest reading of a destination this attempt changed and could not
/// restore is the ambiguous one — with the paths named, so an operator knows
/// which directories are the attempt's rather than theirs.
fn untouched(
    outcome: PublishAttemptOutcome,
    ancestry: &Ancestry,
    ops: &dyn Mutations,
) -> PublishAttemptOutcome {
    match ancestry.unwind(ops).split_first() {
        None => outcome,
        Some((refusal, rest)) => PublishAttemptOutcome::Ambiguous {
            refusal: refusal.clone(),
            unresolved: rest.to_vec(),
            displaced: Vec::new(),
        },
    }
}

/// What a resolution produced.
enum Resolution {
    /// A transition to apply, and the merged tree it produced when merging.
    Applicable(Transition, Option<ContentDigest>),
    /// Nothing to apply: the three operands disagree, and only a person can
    /// say which reading was meant.
    Conflicted(Vec<MergeConflict>),
}

/// The transition `mode` says to apply, and the merged tree it produced.
///
/// Merge resolves three ways and preserves its result as `R18` **before**
/// returning, so the destination is only ever mutated toward a state that is
/// already immutable GIWRI content (§13.2, §16). Force does not reconcile at
/// all: it applies the target, and deletes only what an explicit base makes
/// managed (§14).
///
/// # Errors
///
/// Returns [`PublishFailure::Storage`] when the merged result could not be
/// made durable — in which case nothing is applied toward it, because there
/// would be no recorded state to have applied.
fn resolve<P: PhysicalObjectStore>(
    mode: PublicationMode,
    target: &Projection,
    based: Option<&Projection>,
    current: &Projection,
    content: &ContentStore<P>,
) -> Result<Resolution, PublishFailure> {
    match mode {
        PublicationMode::Safe | PublicationMode::Force => Ok(Resolution::Applicable(
            Transition::forced(target, based),
            None,
        )),
        PublicationMode::Merge => {
            let empty = Projection::new();
            let resolved = match three_way(based.unwrap_or(&empty), target, current) {
                Ok(resolved) => resolved,
                Err(conflicts) => return Ok(Resolution::Conflicted(conflicts)),
            };
            let merged =
                preserve_projection(content, &resolved).map_err(PublishFailure::Storage)?;
            Ok(Resolution::Applicable(
                Transition::merged(resolved, current),
                Some(merged),
            ))
        }
    }
}

/// Everything the transition needs before it can decide what to do, obtained
/// in the one order §15 admits.
struct Reached {
    /// The chain the destination was reached through, still holding every
    /// descriptor it opened — the destination's own among them.
    ancestry: Ancestry,
    /// What stood at the destination root before the attempt began.
    pre_state: NodeState,
    /// Ancestor directories this attempt created to reach the destination.
    ancestors: Vec<PathBuf>,
    /// The immutable state to apply.
    target: Projection,
    /// The recorded state both sides came from, when one was given.
    based: Option<Projection>,
    /// The destination's own current state, now immutable content.
    preserved: Option<ContentDigest>,
    /// And the same state, as a projection to plan against.
    current: Projection,
}

/// Resolves the operands, refuses a destination that is engine state, reaches
/// the destination, and preserves what is there — in that order, because each
/// step's refusal has to arrive before the next step's reading.
fn reach<P: PhysicalObjectStore>(
    source_tree: &ContentDigest,
    base: Option<&ContentDigest>,
    destination: &Path,
    project_root: &Path,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
) -> Result<Reached, PublishFailure> {
    // 1. The operands, proven available, before anything external is touched.
    let target = projected(content, source_tree)?;
    let based = base.map(|base| projected(content, base)).transpose()?;

    // 2. The engine's own storage is not publishable destination state, and the
    //    refusal is *here* — before preservation, because a preservation walk
    //    over a destination containing the project would read the content store
    //    into itself before anything got around to refusing.
    let Approach {
        anchor,
        steps,
        chain,
    } = approach(destination, &[])?;
    refuse_engine_root(destination, &project_root.join(ENGINE_STATE_DIRECTORY))
        .map_err(PublishFailure::Destination)?;

    // The ancestor chain is reached create-only, exactly as safe Publish
    // reaches it: creating a missing parent displaces nothing, so it owes no
    // preservation and needs no separate walk.
    let (mut descent, collisions) = preflight(&anchor, &steps)?;
    let pre_state = destination_state(&anchor, &descent, chain)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    if let Some(collision) = collisions.first() {
        return Err(PublishFailure::Destination(Refusal {
            path: collision.path.clone(),
            message: format!(
                "a {} is here and a displacing Publish needs a directory",
                collision.found
            ),
        }));
    }
    // The destination's own descriptor, acquired from the parent the pre-flight
    // is already holding, and acquired exactly once. Everything after this —
    // preservation, the creation of what is missing, the transition, its
    // verification and its rollback — goes through this descriptor or one
    // descended from it, so the destination the attempt changes is provably the
    // destination it inspected. Resolving the pathname again here instead is
    // what would reopen the window the descent exists to close: the checked
    // name can be renamed and replaced with a symbolic link in between, and a
    // fresh `Directory::open` follows one.
    //
    // An existing destination is acquired now, because preservation has to read
    // through it. An absent one has no descriptor to acquire until `place_all`
    // below creates it.
    let deepest = chain.checked_sub(1);
    if pre_state != NodeState::Absent {
        acquire(&anchor, &steps, &mut descent.open, deepest, destination)?;
    }

    // 3. Preserve. The data-loss law is absolute and grant-independent: the
    //    project's authored `[capture]` boundary governs what a Capture of the
    //    project takes and has no authority to make somebody else's file
    //    unrecoverable.
    let preserved = if pre_state == NodeState::Absent {
        None
    } else {
        Some(preserve_destination(content, held(&anchor, &descent.open, deepest), destination)
            .map_err(|error| {
                PublishFailure::Destination(Refusal::at(
                    destination.to_path_buf(),
                    format!(
                        "its current state could not be preserved, so nothing was displaced: {error}"
                    ),
                ))
            })?
            .digest())
    };
    let current = match preserved {
        Some(digest) => projected(content, &digest)?,
        None => Projection::new(),
    };

    let mut ancestors = Vec::new();
    let mut fresh = Vec::new();
    place_all(
        content,
        cache,
        &anchor,
        &steps,
        &mut descent,
        &mut ancestors,
        &mut fresh,
    )
    .map_err(PublishFailure::Destination)?;
    // Acquired again rather than assumed: an absent destination has only just
    // been created, and this is where its descriptor joins the chain. For one
    // that already existed it is the descriptor preservation read through, and
    // asking for it a second time returns that same held capability.
    acquire(&anchor, &steps, &mut descent.open, deepest, destination)?;
    Ok(Reached {
        ancestry: Ancestry {
            anchor,
            steps,
            open: descent.open,
            created: fresh,
            deepest,
        },
        pre_state,
        ancestors,
        target,
        based,
        preserved,
        current,
    })
}

/// The chain of descriptors one attempt reached its destination through.
///
/// It is kept for two reasons that are really one. The destination's own
/// descriptor lives here, so the transition mutates the directory the
/// pre-flight inspected rather than whatever the pathname names by the time it
/// is asked again. And every ancestor this attempt *created* on the way is
/// named here beside the descriptor of the directory it was created in, so an
/// attempt that ends up reporting an untouched destination can put that claim
/// beyond doubt by removing them — with no path resolution anywhere in the
/// unwind either.
struct Ancestry {
    /// Where the descent started: `/`, or the process working directory.
    anchor: Directory,
    /// The ancestor chain, parents before children.
    steps: Vec<Step>,
    /// The descriptor each step is held open by, once it has been reached.
    open: Vec<Option<Directory>>,
    /// The steps this attempt brought into existence, outermost first.
    created: Vec<usize>,
    /// Which step is the destination itself, or `None` when the destination is
    /// the anchor.
    deepest: Option<usize>,
}

impl Ancestry {
    /// The destination directory itself, held open.
    fn destination(&self) -> &Directory {
        held(&self.anchor, &self.open, self.deepest)
    }

    /// Removes the ancestors this attempt created, deepest first.
    ///
    /// Called only where the outcome says the destination was left as it was
    /// found: a merge that resolved to nothing appliable, and an apply whose
    /// rollback restored everything. Creating the parents of a destination that
    /// was never written to is still a change to somebody's filesystem, and an
    /// outcome that says "nothing happened" while empty directories stand where
    /// there were none is the same false claim of restoration this module
    /// refuses everywhere else.
    ///
    /// Each removal is non-recursive, so an ancestor something else has since
    /// put content into is refused rather than emptied — preservation-first
    /// applies to a directory this attempt made no less than to one it found.
    /// What could not be removed is returned, named, and reported.
    ///
    /// # Why the name is proved before it is unlinked
    ///
    /// A removal by name is the one act in this module that a concurrent writer
    /// can redirect. `unlinkat(…, RemoveDir)` removes whatever empty directory
    /// stands at the name, and an ancestor this attempt created and is about to
    /// take away again is exactly the kind of node another process removes and
    /// remakes — it is empty, it is newly there, and it is on somebody else's
    /// path too. Unlinking the replacement would destroy state this attempt
    /// never made, under an outcome whose whole claim is that it left the
    /// filesystem as it found it. That is the same false restoration the
    /// displacement path refuses, arriving by the one route the acquire
    /// protocol does not cover, because a created ancestor was never acquired.
    ///
    /// So the name is proved to still mean the object first, and the proof is
    /// the descriptor the descent is already holding open on that very
    /// directory. Holding it is what makes the proof complete rather than
    /// merely likely: an inode a racer unlinked is not freed while a descriptor
    /// still refers to it, so the device-and-inode pair a replacement could
    /// otherwise be handed back is unavailable for as long as this comparison
    /// has any use for it. A directory is confirmed as an *object* and not as a
    /// leaf — [`NodeIdentity::same_object`] states why — which is the right
    /// question here for the same reason: what moves a directory's change time
    /// is entries going in and out of it, which is not evidence of anything.
    ///
    /// A name that cannot be proved is left standing and reported. That is a
    /// residue this attempt made and could not honestly take back, which is
    /// what the ambiguity the caller renders is for.
    fn unwind(&self, ops: &dyn Mutations) -> Vec<Refusal> {
        let mut refused = Vec::new();
        for &index in self.created.iter().rev() {
            let step = &self.steps[index];
            let parent = held(&self.anchor, &self.open, step.parent);
            if let Err(error) = self.still_what_was_created(index, parent, &step.name) {
                refused.push(Refusal::at(
                    step.recorded.clone(),
                    format!(
                        "this attempt created it to reach the destination and the name no longer \
                         provably means what it created, so it was left standing rather than \
                         removed: {error}"
                    ),
                ));
                continue;
            }
            if let Err(error) = ops.remove(parent, &step.name, true) {
                refused.push(Refusal::at(
                    step.recorded.clone(),
                    format!(
                        "this attempt created it to reach the destination and could not remove \
                         it again: {error}"
                    ),
                ));
            }
        }
        refused
    }

    /// Refuses when `name` in `parent` is no longer the directory this attempt
    /// created at step `index` and has held open ever since.
    fn still_what_was_created(
        &self,
        index: usize,
        parent: &Directory,
        name: &OsStr,
    ) -> io::Result<()> {
        let made = held(&self.anchor, &self.open, Some(index)).identity()?;
        let standing = parent.entry_identity(name)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "the name holds nothing, so something else already removed it",
            )
        })?;
        if standing.names_object(made) {
            return Ok(());
        }
        Err(io::Error::other(
            "the name holds a different object, so a concurrent writer replaced it",
        ))
    }
}

/// The descriptor step `index` is held open by, or the anchor when the chain
/// names no step at all.
///
/// One spelling of "the directory this index means", because the anchor is a
/// held capability exactly like the steps below it and the two are asked for in
/// the same breath — a destination that *is* the anchor, and a created ancestor
/// whose parent is.
fn held<'a>(
    anchor: &'a Directory,
    open: &'a [Option<Directory>],
    index: Option<usize>,
) -> &'a Directory {
    index
        .and_then(|index| open[index].as_ref())
        .unwrap_or(anchor)
}

/// Opens the descriptor for step `index`, so that [`held`] can answer with it.
///
/// The anchor needs no acquiring, which is what the absent index means.
fn acquire(
    anchor: &Directory,
    steps: &[Step],
    open: &mut [Option<Directory>],
    index: Option<usize>,
    blame: &Path,
) -> Result<(), PublishFailure> {
    descriptor(anchor, steps, open, index, blame)
        .map(|_| ())
        .map_err(PublishFailure::Destination)
}

/// Reports staging-shaped occupants from an earlier publish without removing
/// them. A name cannot prove GIWRI ownership, so cleanup belongs to the
/// operator who can inspect the residue.
fn sweep(root: &Directory, destination: &Path) -> Vec<PathBuf> {
    let mut reported = Vec::new();
    // Deliberately a fallback rather than a propagation, and reachable only if
    // it were not: the destination has already been listed in full by the
    // preservation that ran before this, so a directory this cannot enumerate
    // is a directory the attempt was already refused at. What a fallback would
    // mean here is "no residue was found", which sweeps nothing and reports
    // nothing — and leaving residue alone is this function's own safe answer,
    // the one it gives for every node whose owner may still be running.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    for name in residue(root).unwrap_or_default() {
        reported.push(destination.join(&name));
    }
    reported
}

/// One displacing attempt, ready to be preserved and admitted.
struct Recorded<'a> {
    mode: PublicationMode,
    source: ContentDigest,
    destination: &'a Path,
    pre_state: NodeState,
    preserved: Option<ContentDigest>,
    merged: Option<ContentDigest>,
    outcome: PublishAttemptOutcome,
}

fn record_displacing<P, R>(
    recorded: Recorded<'_>,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<PublishOutcome, PublishFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    record_attempt(
        PublishAttempt {
            attempt: PublishAttemptId::generate(),
            source: recorded.source,
            destination: DestinationEvidence {
                root: recorded.destination.to_path_buf(),
                pre_state: recorded.pre_state,
            },
            mode: recorded.mode,
            outcome: recorded.outcome,
            authority,
            preserved_pre_state: recorded.preserved,
            merged_result: recorded.merged,
        },
        content,
        registry,
    )
}

/// Expands `digest` into planned creations beneath `prefix`, parents before
/// children, in the tree's own canonical entry order.
///
/// Every leaf's availability is checked here rather than at creation time, so
/// an unavailable value refuses the attempt outright instead of stopping it
/// halfway through a destination it has already begun writing.
fn plan_tree<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    digest: &ContentDigest,
    prefix: &Path,
    plan: &mut Vec<PlannedEntry>,
) -> Result<(), PublishFailure> {
    let record = content.load_tree(digest).map_err(PublishFailure::Source)?;
    for entry in record.entries() {
        // A tree entry name can never be empty, `.`, `..`, or contain a
        // separator, so this join stays beneath the destination by
        // construction.
        let path = prefix.join(entry.name());
        let child = *entry.child();
        match entry.kind() {
            TreeEntryKind::Directory => {
                plan.push(PlannedEntry {
                    path: path.clone(),
                    node: PlannedNode::Directory,
                });
                plan_tree(content, &child, &path, plan)?;
            }
            TreeEntryKind::File | TreeEntryKind::ExecutableFile => {
                require_available(content, &child)?;
                plan.push(PlannedEntry {
                    path,
                    node: PlannedNode::File {
                        content: child,
                        executable: entry.kind() == TreeEntryKind::ExecutableFile,
                    },
                });
            }
            TreeEntryKind::Symlink => {
                require_available(content, &child)?;
                plan.push(PlannedEntry {
                    path,
                    node: PlannedNode::Symlink { target: child },
                });
            }
        }
    }
    Ok(())
}

fn require_available<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    digest: &ContentDigest,
) -> Result<(), PublishFailure> {
    if content.contains(digest).map_err(PublishFailure::Source)? {
        return Ok(());
    }
    Err(PublishFailure::Source(StoreError::new(
        digest.to_string(),
        StoreErrorKind::MissingContent,
    )))
}

/// Refuses a destination whose spelling disqualifies it, before anything
/// external is observed.
///
/// Two questions are asked of the same one pass over the segments, because
/// both are questions about the text the caller wrote rather than about what
/// is on the filesystem — and an attempt refused here is a destination in
/// exactly the state its owner left it.
///
/// **A `.` or `..` segment.** The anchored walk resolves one component at a
/// time against a held descriptor, and `..` asked of a descriptor means that
/// directory's *parent* — a step that leaves the inspected chain and defeats
/// the walk's no-re-resolution guarantee. A lexical `.` segment likewise makes
/// the spelled path and the descended chain different statements about the
/// same destination.
///
/// **An engine-reserved segment.** `docs/boundary-summon-semantics.md` §5
/// makes `.giwri`, `.git`, and the engine state beneath them invalid Publish
/// destinations outright, and §5.1 fixes the depth the refusal applies at: a
/// standalone destination is the operator-anchored reading — its anchor is the
/// filesystem root or the working directory, never one project's root — so a
/// reserved name at *any* depth is somebody's engine-private or repository
/// state rather than content, and creating beneath it would mutate state no
/// Publish was granted. Whether the reserved directory is already there is
/// beside the point, which is why this is answered from the spelling: an
/// absent `.giwri` would otherwise be synthesized on the way to a leaf.
///
/// The names are [`giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS`] — the
/// one authored vocabulary the Capture walk also consumes, via
/// [`ReservedNamePolicy::EveryDepth`] — matched as whole segments, so an
/// ordinary `.gitignore` stays ordinary. The component-level decision is
/// asked of that shared policy rather than restated here, so Capture and
/// Publish cannot silently diverge on which names are reserved; only the
/// `.`/`..` lexical check and the refusal construction below are
/// Publish-specific, because they answer a question `ReservedNamePolicy`
/// never has to: whether the *spelling itself* — not its meaning to the
/// anchored walk — is one this operation refuses.
fn refuse_unpublishable_spelling(destination: &Path) -> Result<(), PublishFailure> {
    let refuse = |message: &str| {
        Err(PublishFailure::Destination(Refusal {
            path: destination.to_path_buf(),
            message: message.to_owned(),
        }))
    };
    for segment in destination
        .as_os_str()
        .as_bytes()
        .split(|byte| *byte == b'/')
    {
        if segment == b"." || segment == b".." {
            return refuse("destination spells a `.` or `..` segment");
        }
        // A standalone Publish destination is the operator-anchored reading
        // `ReservedNamePolicy::EveryDepth` documents: its anchor is never one
        // project's root, so a reserved name at any depth is engine-private
        // or repository state, not content.
        if ReservedNamePolicy::EveryDepth.refuses_nested_bytes(segment) {
            return refuse("destination spells an engine-reserved segment");
        }
    }
    Ok(())
}

/// The destination root and every ancestor of it, outermost first.
///
/// §13.1 permits creating destination paths that do not exist, and a
/// destination whose parent is missing is exactly such a path. An empty
/// component — the tail of a relative path's ancestors — names nothing and is
/// dropped.
fn required_directories(destination: &Path) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = destination
        .ancestors()
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    directories.reverse();
    directories
}

/// One node the attempt must reach or create, named relative to its parent.
///
/// A step never carries a path the walk resolves. It carries the one component
/// the kernel is asked for, the step whose held descriptor that component is
/// asked of, and — separately, for the record alone — the path the caller
/// spelled. Evidence therefore stays byte-identical to the destination the
/// caller wrote while resolution stops being a path lookup at all.
#[derive(Debug)]
struct Step {
    /// The path this attempt records for the node, exactly as spelled.
    recorded: PathBuf,
    /// The single component naming the node inside its parent.
    name: OsString,
    /// The step holding this node's parent, or `None` for a child of the anchor.
    parent: Option<usize>,
    /// What the source requires here, and the value it is made of.
    node: PlannedNode,
}

/// What the pre-flight found at one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// A directory the attempt may descend and add entries beside.
    Directory,
    /// Nothing is there, so nothing beneath it is either.
    Absent,
    /// Either this node collided, or something above it did. Nothing beneath is
    /// inspected: on a filesystem its own answer would not be an answer at all,
    /// since resolving through a non-directory is a refusal rather than an
    /// absence. The obstruction is reported once, where it actually is.
    Obstructed,
}

/// The descriptors the pre-flight opened, indexed by step, and what it found.
///
/// This is the whole of the race-closing: the creation walk writes through
/// these held descriptors rather than re-resolving the paths the pre-flight
/// inspected, so a component replaced between the two still refers to the
/// directory that was inspected.
struct Descent {
    open: Vec<Option<Directory>>,
    presence: Vec<Presence>,
    /// What each step was observed to be, or `None` where an obstruction above
    /// it meant it was never inspected.
    found: Vec<Option<NodeState>>,
}

/// The destination chain, resolved from its anchor, as every mode reaches it.
///
/// The three publication entry points differ in what they do at a destination,
/// not in how they *reach* one: the same refusal of `.`/`..` spelling, the same
/// ancestor chain, the same anchor, and the same parents-before-children step
/// list. Stating that once is what keeps a change to path handling reaching
/// every mode rather than two of three.
struct Approach {
    /// Where descent starts: `/` for an absolute destination, the process
    /// working directory for a relative one.
    anchor: Directory,
    /// The ancestor chain and the plan, parents before children.
    steps: Vec<Step>,
    /// How many leading steps are the ancestor chain rather than the plan.
    chain: usize,
}

/// The destination `destination` names, and the steps `plan` needs beneath it.
///
/// # Errors
///
/// Returns [`PublishFailure::Destination`] for a `.`/`..` spelling, or when the
/// anchor itself cannot be opened.
fn approach(destination: &Path, plan: &[PlannedEntry]) -> Result<Approach, PublishFailure> {
    refuse_unpublishable_spelling(destination)?;
    let ancestors = required_directories(destination);
    let (anchor, anchored) = anchor_for(destination)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    let chain = &ancestors[anchored.min(ancestors.len())..];
    Ok(Approach {
        anchor,
        steps: plan_steps(destination, chain, plan),
        chain: chain.len(),
    })
}

/// The anchor a destination is resolved from, and how many of its ancestors the
/// anchor already accounts for.
///
/// An absolute destination is resolved from `/` and a relative one from the
/// process working directory — exactly the two anchors the operating system
/// itself uses, so a standalone `giwri publish --to` means what it has always
/// meant. The anchor is not descended into: it is where descent starts.
fn anchor_for(destination: &Path) -> io::Result<(Directory, usize)> {
    if destination.is_absolute() {
        // `/` is the first of `required_directories`' ancestors and is the
        // anchor rather than a step, so it is skipped.
        Ok((Directory::filesystem_root()?, 1))
    } else {
        Ok((Directory::current()?, 0))
    }
}

/// The single component `path` ends in, or `None` when `path` is a root that
/// names no component at all.
fn final_component(path: &Path) -> Option<OsString> {
    match path.components().next_back()? {
        Component::RootDir | Component::Prefix(_) => None,
        named => Some(named.as_os_str().to_os_string()),
    }
}

/// The ancestor chain and the plan, as one parents-before-children step list.
///
/// Ancestors form a chain from the anchor down to the destination; every
/// planned entry hangs off the destination or off a planned directory above it,
/// which the tree's own canonical order guarantees has already been listed.
fn plan_steps(destination: &Path, ancestors: &[PathBuf], plan: &[PlannedEntry]) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut deepest = None;
    for ancestor in ancestors {
        let Some(name) = final_component(ancestor) else {
            continue;
        };
        steps.push(Step {
            recorded: ancestor.clone(),
            name,
            parent: deepest,
            node: PlannedNode::Directory,
        });
        deepest = Some(steps.len() - 1);
    }

    let mut directories: BTreeMap<PathBuf, Option<usize>> = BTreeMap::new();
    directories.insert(PathBuf::new(), deepest);
    for entry in plan {
        // Both lookups are total for a plan `plan_tree` built: a tree entry
        // name is never empty, and a planned entry's parent directory is always
        // listed before it in the tree's own canonical order.
        let within = entry
            .path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf);
        let parent = directories.get(&within).copied().flatten();
        steps.push(Step {
            recorded: destination.join(&entry.path),
            name: final_component(&entry.path).unwrap_or_default(),
            parent,
            node: entry.node.clone(),
        });
        if entry.node.needed() == NodeState::Directory {
            directories.insert(entry.path.clone(), Some(steps.len() - 1));
        }
    }
    steps
}

/// The descriptor for step `index`, opened now if the walk has not needed it
/// before.
///
/// The blame for a refusal is the *child* the descriptor was wanted for, which
/// is where a path-based walk would have met the same refusal: a directory that
/// cannot be searched is discovered by asking about something inside it.
///
/// A step is only ever opened after it was observed to be a directory, and
/// observing it required its own parent to be open, so the parent descriptor
/// this reaches for is always already held.
fn descriptor<'a>(
    anchor: &'a Directory,
    steps: &[Step],
    open: &'a mut [Option<Directory>],
    index: Option<usize>,
    blame: &Path,
) -> Result<&'a Directory, Refusal> {
    let Some(index) = index else {
        return Ok(anchor);
    };
    if open[index].is_none() {
        let parent = match steps[index].parent {
            None => anchor,
            Some(above) => open[above]
                .as_ref()
                .expect("a node observed as a directory had its parent open"),
        };
        open[index] = Some(parent.descend(&steps[index].name).refused_at(blame)?);
    }
    Ok(open[index]
        .as_ref()
        .expect("the descriptor was just opened"))
}

/// Every destination path the attempt would have had to overwrite, and the
/// descriptors it opened on the way.
///
/// An existing directory where a directory is planned is not a collision: the
/// attempt coexists with it. Everything else is.
fn preflight(
    anchor: &Directory,
    steps: &[Step],
) -> Result<(Descent, Vec<Collision>), PublishFailure> {
    let mut open: Vec<Option<Directory>> = steps.iter().map(|_| None).collect();
    let mut presence = vec![Presence::Obstructed; steps.len()];
    let mut found = vec![None; steps.len()];
    let mut collisions = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        if step
            .parent
            .is_some_and(|above| presence[above] != Presence::Directory)
        {
            continue;
        }
        let parent = descriptor(anchor, steps, &mut open, step.parent, &step.recorded)
            .map_err(PublishFailure::Destination)?;
        let observed = parent
            .observe(&step.name)
            .refused_at(&step.recorded)
            .map_err(PublishFailure::Destination)?;
        found[index] = Some(observed);
        match observed {
            NodeState::Absent => presence[index] = Presence::Absent,
            NodeState::Directory if step.node.needed() == NodeState::Directory => {
                presence[index] = Presence::Directory;
            }
            occupied => collisions.push(Collision {
                path: step.recorded.clone(),
                found: occupied,
                needed: step.node.needed(),
            }),
        }
    }
    Ok((
        Descent {
            open,
            presence,
            found,
        },
        collisions,
    ))
}

/// What stood at the destination itself, as the pre-flight saw it.
///
/// The destination is the deepest ancestor step, unless the chain is empty —
/// which happens exactly when the destination *is* the anchor, as publishing to
/// `/` does. A destination the walk never reached, because something above it
/// obstructed the descent, holds nothing: a name that does not resolve names
/// nothing that could be overwritten.
fn destination_state(anchor: &Directory, descent: &Descent, chain: usize) -> io::Result<NodeState> {
    match chain.checked_sub(1) {
        None => anchor.observe_self(),
        Some(deepest) => Ok(descent.found[deepest].unwrap_or(NodeState::Absent)),
    }
}

/// Creates every planned path exclusively through the descriptors the
/// pre-flight held, stopping at the first refusal and keeping what it already
/// created.
fn apply<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    anchor: &Directory,
    steps: &[Step],
    mut descent: Descent,
) -> PublishAttemptOutcome {
    let mut created = Vec::new();
    // Safe Publish never rolls back: what it created it reports and keeps, so
    // it has no use for the steps it made.
    let mut fresh = Vec::new();
    match place_all(
        content,
        cache,
        anchor,
        steps,
        &mut descent,
        &mut created,
        &mut fresh,
    ) {
        Ok(()) => PublishAttemptOutcome::Created { created },
        Err(refusal) => PublishAttemptOutcome::Partial { created, refusal },
    }
}

/// `descent` is borrowed rather than consumed because the descriptors it holds
/// outlive the creation: the destination this reaches — or brings into
/// existence — is the very descriptor a displacing transition then mutates
/// through, and re-resolving the pathname to get it back would reopen the
/// check-then-use window the whole descent exists to close. `fresh` collects the
/// steps this call really created, which is what an attempt that has to undo its
/// own destination setup unwinds.
fn place_all<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    anchor: &Directory,
    steps: &[Step],
    descent: &mut Descent,
    created: &mut Vec<PathBuf>,
    fresh: &mut Vec<usize>,
) -> Result<(), Refusal> {
    let Descent {
        open,
        presence,
        found: _,
    } = descent;
    for (index, step) in steps.iter().enumerate() {
        // The pre-flight cleared every path, so a directory it already found is
        // coexistence and needs no creation — only its descriptor, which it is
        // already holding.
        if presence[index] == Presence::Directory {
            continue;
        }
        let parent = descriptor(anchor, steps, open, step.parent, &step.recorded)?;
        match &step.node {
            PlannedNode::Directory => {
                // A directory whose `mkdirat` succeeded and whose mode or proof
                // then did not is a destination that *exists* — and the path
                // has to enter `created` before the refusal leaves, or the
                // partial outcome reports no progress for an attempt that made
                // a directory. That is the difference between an
                // `execution_failed` a recovery can retry cleanly and a
                // `publish_ambiguous` naming what it established.
                let made = parent.create_directory(&step.name);
                // A directory already there was not brought into existence by
                // this attempt and is not its progress to claim; one this
                // attempt made is, whether or not the mode that follows landed.
                let established = made
                    .as_ref()
                    .map_or_else(NodeCreation::created, |made| *made == Created::Fresh);
                if established {
                    created.push(step.recorded.clone());
                }
                if made.refused_at(&step.recorded)? == Created::Fresh {
                    fresh.push(index);
                }
                // Held now, because whatever the tree puts beneath it is
                // created through this descriptor rather than through the name
                // it was reached by.
                open[index] = Some(parent.descend(&step.name).refused_at(&step.recorded)?);
            }
            PlannedNode::File {
                content: value,
                executable,
            } => {
                let bytes = cache.content(content, value).refused_at(&step.recorded)?;
                let mode = if *executable {
                    PUBLISHED_EXECUTABLE_MODE
                } else {
                    PUBLISHED_MODE
                };
                place_file_bytes(parent, &step.name, &bytes, mode, &step.recorded, created)?;
            }
            PlannedNode::Symlink { target } => {
                let bytes = cache.content(content, target).refused_at(&step.recorded)?;
                parent
                    .create_symlink(&step.name, &bytes)
                    .refused_at(&step.recorded)?;
                created.push(step.recorded.clone());
            }
        }
    }
    Ok(())
}

/// The exclusive creation of one file, shared with bare-file Publish.
///
/// A refusal that already brought the path into existence still records it as
/// created: safe Publish never rolls back, and a file whose bytes did not all
/// land is a truthful partial rather than something to hide.
fn place_file_bytes(
    parent: &Directory,
    name: &OsStr,
    bytes: &[u8],
    mode: u32,
    recorded: &Path,
    created: &mut Vec<PathBuf>,
) -> Result<(), Refusal> {
    let placed = parent.create_file(name, bytes, mode);
    if placed.as_ref().err().is_none_or(NodeCreation::created) {
        created.push(recorded.to_path_buf());
    }
    placed.map_err(|refusal| Refusal {
        path: recorded.to_path_buf(),
        message: refusal.error().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attribution_fixture::fixture_project;
    use crate::capture::capture;
    use crate::capture_walk::preserve_root;
    use crate::execution_view::aliases_beneath;
    use crate::publish_mutation::{PUBLISHER, Publisher, REFUSED_GROUP};
    use giwri_domain::{
        ClockQuality, Interface, InvocationCause, ObservationTimestamp, PrincipalCandidates,
        TreeEntry, TreeRecord,
    };
    use giwri_grammar::ProjectConfig;
    use giwri_store::AssumedDurable;
    use giwri_store::{
        DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry, RecordingDurability,
        RegistryFailPoint, verify,
    };
    use posix::unistd::{getegid, geteuid};
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::ffi::OsStringExt as _;
    use std::os::unix::fs::MetadataExt as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Arc;
    use tempfile::TempDir;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn authority() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            fixture_project(),
        )
    }

    fn config() -> ProjectConfig {
        ProjectConfig::parse(concat!(
            "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n",
            "[capture]\ninclude = [\"README.md\", \"absolute\", \"dangling\", \"relative\", \"run.sh\", \"src\"]\n"
        ))
            .expect("the fixture configuration parses")
    }

    /// A small project exercising every entry kind the frozen tree vocabulary
    /// admits: an ordinary file, an executable file, a nested directory, and
    /// three symlinks — relative, absolute, and dangling.
    fn project() -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        let at = |name: &str| root.path().join(name);
        fs::write(at("README.md"), b"readme\n").expect("the fixture is written");
        fs::create_dir(at("src")).expect("the fixture directory");
        fs::write(at("src/lib.rs"), b"pub fn main() {}\n").expect("the fixture is written");
        fs::write(at("run.sh"), b"#!/bin/sh\necho hello\n").expect("the fixture is written");
        fs::set_permissions(at("run.sh"), fs::Permissions::from_mode(0o755))
            .expect("the fixture is made executable");
        std::os::unix::fs::symlink("README.md", at("relative")).expect("the fixture link");
        std::os::unix::fs::symlink("/etc/hostname", at("absolute")).expect("the fixture link");
        std::os::unix::fs::symlink("../nowhere/at/all", at("dangling")).expect("the fixture link");
        root
    }

    /// Preserves a fixture directory as an immutable tree.
    ///
    /// The boundary is [`WholeRoot`], not a project grant: this is the helper
    /// that turns an arbitrary laid-out directory into the tree a publication
    /// applies, so what participates is everything the fixture laid out. A
    /// project grant here would silently narrow every source tree in the
    /// module to whatever that grant happened to name.
    fn source(store: &Store, root: &Path) -> ContentDigest {
        preserve_root(store, root, crate::capture_walk::WholeRoot)
            .expect("the fixture project preserves")
            .digest()
    }

    fn cache(project: &Path) -> MaterializationCache {
        MaterializationCache::under(project)
    }

    /// Every path beneath `root`, relative and sorted, with what it holds — the
    /// comparable form of "the destination is byte-identical".
    fn contents(root: &Path) -> BTreeMap<PathBuf, (NodeState, u32, Vec<u8>)> {
        let mut found = BTreeMap::new();
        collect(root, root, &mut found);
        found
    }

    fn collect(
        root: &Path,
        directory: &Path,
        found: &mut BTreeMap<PathBuf, (NodeState, u32, Vec<u8>)>,
    ) {
        let held = Directory::open(directory).expect("the directory opens");
        for entry in fs::read_dir(directory).expect("the directory reads") {
            let path = entry.expect("the entry reads").path();
            let name = path.file_name().expect("an entry has a name");
            let state = held.observe(name).expect("the entry is observable");
            let metadata = fs::symlink_metadata(&path).expect("the entry stats");
            let payload = match state {
                NodeState::Symlink => held.read_symlink(name).expect("the link reads").into_vec(),
                NodeState::File => fs::read(&path).expect("the file reads"),
                _ => Vec::new(),
            };
            let relative = path
                .strip_prefix(root)
                .expect("the entry is beneath the root")
                .to_path_buf();
            found.insert(
                relative,
                (state, metadata.permissions().mode() & 0o777, payload),
            );
            if state == NodeState::Directory {
                collect(root, &path, found);
            }
        }
    }

    #[test]
    fn one_file_is_published_byte_exact_at_mode_0644_and_recorded() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"review round\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("published.json");

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

        assert_eq!(published.record().source(), source);
        assert_eq!(
            published.record().destination().pre_state(),
            NodeState::Absent
        );
        assert_eq!(fs::read(&destination).unwrap(), b"review round\n");
        assert_eq!(
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(published.outcome().keyword(), "created");
        assert_eq!(
            published.outcome().created(),
            std::slice::from_ref(&destination)
        );
        assert_eq!(published.finalized().len(), 1);
    }

    #[test]
    fn an_occupied_file_destination_refuses_before_mutation() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"new\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("published.txt");
        fs::write(&destination, b"old\n").unwrap();

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

        assert_eq!(fs::read(&destination).unwrap(), b"old\n");
        assert_eq!(published.outcome().keyword(), "refused_collision");
        assert!(published.outcome().created().is_empty());
        assert_eq!(
            published.outcome().collisions().len(),
            1,
            "exactly one collision names the occupied destination"
        );
        let collision = &published.outcome().collisions()[0];
        assert_eq!(collision.found(), NodeState::File);
        assert_eq!(collision.needed(), NodeState::File);
        assert_eq!(
            published.record().destination().pre_state(),
            NodeState::File
        );
    }

    /// The destination's pre-state and the collision's occupant are the same
    /// observation tree Publish records, so a directory in the way is recorded
    /// as a directory rather than flattened to "file".
    #[test]
    fn a_directory_at_the_file_destination_is_recorded_as_a_directory() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("occupied");
        fs::create_dir(&destination).unwrap();

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

        assert_eq!(
            published.outcome().collisions().len(),
            1,
            "exactly one collision names the occupied destination"
        );
        let collision = &published.outcome().collisions()[0];
        assert_eq!(collision.found(), NodeState::Directory);
        assert_eq!(collision.needed(), NodeState::File);
        assert_eq!(
            published.record().destination().pre_state(),
            NodeState::Directory
        );
        let body = String::from_utf8(published.record().to_canonical_bytes().unwrap()).unwrap();
        assert!(body.contains("\"found\":\"directory\""), "{body}");
        assert!(body.contains("\"pre_state\":\"directory\""), "{body}");
    }

    #[test]
    fn a_symlink_at_the_file_destination_is_recorded_as_a_symlink() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("occupied");
        std::os::unix::fs::symlink("nowhere/at/all", &destination).unwrap();

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

        assert_eq!(
            published.outcome().collisions().len(),
            1,
            "exactly one collision names the occupied destination"
        );
        let collision = &published.outcome().collisions()[0];
        assert_eq!(collision.found(), NodeState::Symlink);
        assert_eq!(
            published.record().destination().pre_state(),
            NodeState::Symlink
        );
        let body = String::from_utf8(published.record().to_canonical_bytes().unwrap()).unwrap();
        assert!(body.contains("\"found\":\"symlink\""), "{body}");
    }

    /// The content exists — it is merely not a file — so the refusal names the
    /// kind instead of pretending the value is missing, and it lands before
    /// any destination path is inspected.
    #[test]
    fn a_non_file_source_is_refused_naming_the_kind_before_any_mutation() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = ContentDigest::compute(DigestDomain::Tree, b"a tree, not a file");
        let destination = workspace.path().join("out");

        let error =
            publish_safe_file(tree, &destination, authority(), &store, &registry).unwrap_err();

        assert_eq!(failure(&error), "source_kind");
        let rendered = error.to_string();
        assert!(rendered.contains("tree"), "{rendered}");
        assert!(rendered.contains("file-content"), "{rendered}");
        assert!(!destination.exists());
    }

    /// An occupied destination is refused before the source's bytes are
    /// read: the refusal needs no bytes, so a no-op re-publish never pays
    /// the load — even for a source the store cannot produce. The
    /// absent-destination path still loads, and still fails on a source
    /// that is missing, before anything external is touched.
    #[test]
    fn an_occupied_destination_is_refused_before_source_bytes_are_read() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
        let destination = workspace.path().join("out");
        fs::write(&destination, b"already here\n").unwrap();

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();
        assert_eq!(published.outcome().keyword(), "refused_collision");
        assert_eq!(fs::read(&destination).unwrap(), b"already here\n");

        let absent = workspace.path().join("fresh");
        let error = publish_safe_file(source, &absent, authority(), &store, &registry).unwrap_err();
        assert!(matches!(error, PublishFailure::Source(_)));
        assert!(!absent.exists());
    }

    /// The pre-flight can still observe an unwritable parent's child, so the
    /// exclusive creation is what gets refused — the same partial shape the
    /// tree suite drives, one node earlier, with nothing created.
    #[test]
    fn an_unwritable_parent_stops_a_file_attempt_at_a_recorded_partial() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("out");
        let mut permissions = fs::metadata(workspace.path()).unwrap().permissions();
        permissions.set_mode(0o555);
        fs::set_permissions(workspace.path(), permissions.clone()).unwrap();

        let published =
            publish_safe_file(source, &destination, authority(), &store, &registry).unwrap();

        permissions.set_mode(0o755);
        fs::set_permissions(workspace.path(), permissions).unwrap();
        assert_eq!(published.outcome().keyword(), "partial");
        assert!(published.outcome().created().is_empty());
        assert_eq!(
            published.outcome().refusal().unwrap().path(),
            destination.as_path()
        );
        assert!(!destination.exists());
        assert_eq!(published.finalized().len(), 1);
    }

    /// Parents are not synthesized for a bare file: a file source contains no
    /// directory structure to publish, so a missing or non-directory parent is
    /// a failure with no attempt record and no external effect.
    #[test]
    fn a_missing_or_non_directory_parent_is_a_destination_failure() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();

        let missing = workspace.path().join("absent").join("out");
        let error =
            publish_safe_file(source, &missing, authority(), &store, &registry).unwrap_err();
        assert!(matches!(error, PublishFailure::Destination(_)));
        assert!(!workspace.path().join("absent").exists());

        let blocker = workspace.path().join("blocker");
        fs::write(&blocker, b"a file where the parent must be\n").unwrap();
        let beneath = blocker.join("out");
        let error =
            publish_safe_file(source, &beneath, authority(), &store, &registry).unwrap_err();
        assert!(
            matches!(&error, PublishFailure::Destination(refusal)
                if refusal.path() == blocker.as_path()
                    && refusal.message().contains("not a directory")),
            "a non-directory parent is a destination failure: {error}"
        );
    }

    /// A destination spelling a `.` or `..` segment is refused before anything
    /// external is observed: `..` asked of a held descriptor names that
    /// directory's *parent*, so a component renamed mid-attempt could send the
    /// walk outside the chain the pre-flight inspected.
    #[test]
    fn a_dot_or_dotdot_segment_in_the_destination_is_refused_unobserved() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let project = project();
        let source = source(&store, project.path());
        let workspace = TempDir::new().expect("a temporary workspace");
        fs::create_dir(workspace.path().join("dir")).expect("the fixture directory");

        for spelled in ["dir/../out", "./out", ".."] {
            let destination = workspace.path().join(spelled);
            let error = publish_safe(
                &source,
                &destination,
                authority(),
                &store,
                &cache(project.path()),
                &registry,
            )
            .unwrap_err();
            assert!(
                matches!(&error, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("segment")),
                "{spelled} is a spelling refusal: {error}"
            );
        }
        assert!(!workspace.path().join("out").exists());

        let file_source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();
        let error = publish_safe_file(
            file_source,
            &workspace.path().join("dir/../out"),
            authority(),
            &store,
            &registry,
        )
        .unwrap_err();
        assert!(matches!(error, PublishFailure::Destination(_)));
        assert!(!workspace.path().join("out").exists());
    }

    /// A destination with no parent has no parent pre-flight to run: the
    /// filesystem root reaches the ordinary pre-state observation directly
    /// and is refused as the directory collision it is, untouched.
    #[test]
    fn a_destination_with_no_parent_skips_the_parent_preflight() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let source = store
            .preserve(DigestDomain::FileContent, b"rootward\n")
            .expect("the fixture value preserves")
            .digest();

        let published =
            publish_safe_file(source, Path::new("/"), authority(), &store, &registry).unwrap();

        assert_eq!(published.outcome().keyword(), "refused_collision");
        assert!(published.outcome().created().is_empty());
        assert_eq!(
            published.record().destination().pre_state(),
            NodeState::Directory
        );
    }

    /// The happy path, and most of the fidelity contract with it: every entry
    /// kind arrives, the executable bit survives, symlinks are the recorded
    /// target bytes rather than what they resolve to, a missing destination
    /// parent is created (§13.1 "may create destination paths that do not
    /// exist"), and the published output aliases nothing (storage §17 case 17).
    #[test]
    fn a_safe_publish_creates_the_whole_tree_with_fidelity_and_no_aliases() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let cache = cache(workspace.path());
        let destination = workspace.path().join("out").join("deep");

        let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect("the attempt completes");

        assert_eq!(outcome.outcome().keyword(), "created");
        assert!(outcome.outcome().collisions().is_empty());
        assert!(outcome.outcome().refusal().is_none());
        let published = contents(&destination);
        assert_eq!(
            published.keys().cloned().collect::<Vec<_>>(),
            [
                "README.md",
                "absolute",
                "dangling",
                "relative",
                "run.sh",
                "src",
                "src/lib.rs",
            ]
            .map(PathBuf::from)
            .to_vec()
        );
        assert_eq!(
            published[Path::new("README.md")],
            (NodeState::File, PUBLISHED_MODE, b"readme\n".to_vec())
        );
        assert_eq!(
            published[Path::new("run.sh")],
            (
                NodeState::File,
                PUBLISHED_EXECUTABLE_MODE,
                b"#!/bin/sh\necho hello\n".to_vec()
            ),
            "the one mode bit the tree records survives publication"
        );
        assert_eq!(published[Path::new("src")].0, NodeState::Directory);
        for (link, target) in [
            ("relative", "README.md"),
            ("absolute", "/etc/hostname"),
            ("dangling", "../nowhere/at/all"),
        ] {
            let (state, _, recorded) = &published[Path::new(link)];
            assert_eq!(*state, NodeState::Symlink);
            assert_eq!(recorded, target.as_bytes(), "{link} publishes verbatim");
        }

        // The created list names the missing parent it had to make and every
        // path beneath it, parents before children, and nothing else.
        assert_eq!(
            outcome.outcome().created(),
            [
                workspace.path().join("out"),
                destination.clone(),
                destination.join("README.md"),
                destination.join("absolute"),
                destination.join("dangling"),
                destination.join("relative"),
                destination.join("run.sh"),
                destination.join("src"),
                destination.join("src/lib.rs"),
            ]
        );

        // §17 case 17: nothing published leads back into engine-authoritative
        // storage, by resolution or by shared inode.
        assert_eq!(
            aliases_beneath(&destination, cache.engine_root()).expect("the walk completes"),
            Vec::new()
        );
        assert_eq!(
            fs::symlink_metadata(destination.join("README.md"))
                .expect("stats")
                .nlink(),
            1,
            "a published file is a private copy, never a link into the cache"
        );

        // The attempt is authoritative and its body is the one preserved.
        assert_eq!(outcome.finalized().len(), 1);
        let registered = registry
            .lookup(outcome.record().id())
            .expect("reads")
            .expect("the attempt is authoritative");
        assert_eq!(
            store.load(&registered.digest()).expect("the body loads"),
            outcome.record().to_canonical_bytes().expect("encodes")
        );
        assert!(verify(&store, &registry).is_clean());
    }

    /// §20 case 16: safe Publish refuses an overwrite collision without
    /// mutating the destination. §20 case 23, in the same fixture: the
    /// immutable source is neither invalidated nor mutated by the failure.
    #[test]
    fn a_collision_refuses_the_attempt_without_mutating_the_destination() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let cache = cache(workspace.path());

        // A destination that already holds a different README, an occupied
        // `src`, and a file where a link belongs.
        let destination = workspace.path().join("out");
        fs::create_dir(&destination).expect("the fixture directory");
        fs::write(destination.join("README.md"), b"mine, not yours\n").expect("written");
        fs::write(
            destination.join("src"),
            b"a file, where a directory is needed\n",
        )
        .expect("written");
        fs::write(destination.join("relative"), b"not a link\n").expect("written");
        let before = contents(&destination);

        let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect("a refusal is an outcome, not a failure");

        assert_eq!(outcome.record().outcome().keyword(), "refused_collision");
        assert_eq!(
            outcome
                .outcome()
                .collisions()
                .iter()
                .map(|collision| (
                    collision.path().to_path_buf(),
                    collision.found(),
                    collision.needed()
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    destination.join("README.md"),
                    NodeState::File,
                    NodeState::File
                ),
                (
                    destination.join("relative"),
                    NodeState::File,
                    NodeState::Symlink
                ),
                (
                    destination.join("src"),
                    NodeState::File,
                    NodeState::Directory
                ),
            ]
        );
        assert!(outcome.outcome().created().is_empty());

        // Nothing was written: not the colliding paths, and not the
        // non-colliding ones either. The refusal is all-or-nothing.
        assert_eq!(contents(&destination), before);
        assert!(!destination.join("run.sh").exists());

        // §20 case 23: the source is exactly what it was.
        assert_eq!(
            store
                .load_tree(&tree)
                .expect("the tree still loads")
                .digest(),
            tree
        );
        assert_eq!(source(&store, root.path()), tree);
        assert!(verify(&store, &registry).is_clean());
    }

    /// §16: publishing does not change source identity. One tree, three
    /// destinations, three distinct attempts naming one source.
    #[test]
    fn one_source_publishes_to_several_destinations_as_distinct_attempts() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let cache = cache(workspace.path());

        // The middle destination is occupied, so one of the three refuses —
        // exactly the P1 success / P2 conflict / P3 success shape §16 draws.
        let blocked = workspace.path().join("b");
        fs::create_dir_all(&blocked).expect("the fixture directory");
        fs::write(blocked.join("README.md"), b"occupied\n").expect("written");

        let outcomes: Vec<_> = ["a", "b", "c"]
            .into_iter()
            .map(|name| {
                publish_safe(
                    &tree,
                    &workspace.path().join(name),
                    authority(),
                    &store,
                    &cache,
                    &registry,
                )
                .expect("each attempt completes")
            })
            .collect();

        assert_eq!(
            outcomes
                .iter()
                .map(|outcome| outcome.outcome().keyword())
                .collect::<Vec<_>>(),
            ["created", "refused_collision", "created"]
        );
        let mut identities: Vec<_> = outcomes
            .iter()
            .map(|outcome| outcome.record().attempt().to_string())
            .collect();
        identities.sort_unstable();
        identities.dedup();
        assert_eq!(
            identities.len(),
            3,
            "each attempt is its own historical fact"
        );

        for outcome in &outcomes {
            assert_eq!(
                outcome.record().source(),
                tree,
                "one immutable source under every attempt"
            );
        }
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::PublishAttempt))
                .expect("reads")
                .len(),
            3
        );
        assert_eq!(
            contents(&workspace.path().join("a")),
            contents(&workspace.path().join("c")),
            "the same tree published twice produces the same destination"
        );
        assert!(verify(&store, &registry).is_clean());
    }

    /// `docs/storage-and-execution-view-semantics.md` §17 case 16: Record and
    /// Publish remain distinguishable in persisted history. A Capture records
    /// no attempt; only an invoked Publish does.
    #[test]
    fn only_an_invoked_publish_creates_a_publish_attempt() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");

        let captured = capture(
            root.path(),
            &config(),
            giwri_grammar::UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert!(
            registry
                .enumerate(Some(RecordKind::PublishAttempt))
                .expect("reads")
                .is_empty(),
            "preserving and recording an immutable state never publishes it"
        );

        let outcome = publish_safe(
            &captured.tree(),
            &workspace.path().join("out"),
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect("the attempt completes");

        assert_eq!(
            identities(&registry, RecordKind::PublishAttempt),
            vec![outcome.record().id()]
        );
        assert_eq!(
            identities(&registry, RecordKind::Capture),
            vec![captured.record().id()],
            "and the Capture is still exactly one Capture"
        );
        assert_eq!(outcome.record().id().kind(), RecordKind::PublishAttempt);
        assert_ne!(outcome.record().id(), captured.record().id());
        assert!(verify(&store, &registry).is_clean());
    }

    /// §13 calls safe Publish appropriate for outputs "intended to coexist with
    /// existing project content", so an existing directory where a directory is
    /// planned is coexistence rather than a collision — and is not claimed as
    /// something this attempt created.
    #[test]
    fn an_existing_directory_is_coexistence_rather_than_a_collision() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        fs::create_dir_all(destination.join("src")).expect("the fixture directories");
        fs::write(destination.join("src/theirs.rs"), b"pre-existing\n").expect("written");

        let outcome = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect("the attempt completes");

        assert_eq!(outcome.outcome().keyword(), "created");
        assert_eq!(
            fs::read(destination.join("src/theirs.rs")).expect("reads"),
            b"pre-existing\n",
            "the coexisting file is untouched"
        );
        assert_eq!(
            fs::read(destination.join("src/lib.rs")).expect("reads"),
            b"pub fn main() {}\n"
        );
        assert!(
            !outcome
                .outcome()
                .created()
                .contains(&destination.join("src")),
            "an attempt never claims to have created what was already there"
        );
        assert_eq!(
            outcome.record().destination().pre_state(),
            NodeState::Directory
        );
        assert_eq!(outcome.record().destination().root(), destination);
    }

    /// §18: an outcome that became uncertain after the attempt began writing is
    /// recorded truthfully rather than resolved into a false success or undone
    /// by a mode that may never delete.
    #[test]
    fn a_refusal_after_the_first_creation_is_a_truthful_partial() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");

        // `src` already exists as a directory, so the pre-flight clears it as
        // coexistence — and then refuses new entries, so the attempt stops
        // after it has already created earlier paths.
        let occupied = destination.join("src");
        fs::create_dir_all(&occupied).expect("the fixture directories");
        fs::write(occupied.join("theirs.rs"), b"pre-existing\n").expect("written");
        fs::set_permissions(&occupied, fs::Permissions::from_mode(0o555)).expect("sealed");

        let outcome = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect("an ambiguous outcome is still an outcome");

        assert_eq!(outcome.outcome().keyword(), "partial");
        assert!(
            outcome.outcome().collisions().is_empty(),
            "the pre-flight cleared every path; what stopped it came later"
        );
        let refusal = outcome.outcome().refusal().expect("a partial was refused");
        let created = outcome.outcome().created();
        assert_eq!(refusal.path(), occupied.join("lib.rs"));
        assert!(!refusal.message().is_empty());
        assert_eq!(
            created,
            [
                destination.join("README.md"),
                destination.join("absolute"),
                destination.join("dangling"),
                destination.join("relative"),
                destination.join("run.sh"),
            ],
            "exactly what this attempt brought into existence, and nothing it did not"
        );

        // Nothing pre-existing was touched, and nothing created was rolled
        // back: a partially published destination is the truthful state.
        assert_eq!(
            fs::read(occupied.join("theirs.rs")).expect("reads"),
            b"pre-existing\n"
        );
        assert!(!occupied.join("lib.rs").exists());
        for path in created {
            assert!(fs::symlink_metadata(path).is_ok(), "a creation was undone");
        }
        assert!(verify(&store, &registry).is_clean());

        fs::set_permissions(&occupied, fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// The anchor decision, pinned as a value rather than as a side effect: a
    /// relative destination is resolved from the working directory and records
    /// exactly the path the caller spelled, and an absolute one is resolved
    /// from `/`, which is the anchor rather than a node the walk creates.
    #[test]
    fn the_anchor_is_the_working_directory_or_the_root_and_evidence_stays_verbatim() {
        let (relative, skipped) = anchor_for(Path::new("out/deep")).expect("the anchor opens");
        assert_eq!(skipped, 0, "a relative destination skips no ancestor");
        // The working-directory anchor is a held descriptor like every other,
        // so it is identified by what it lists rather than by a marker: the
        // entries of `.` at the moment the anchor was opened.
        assert!(format!("{relative:?}").contains("held descriptor"));
        let mut listed = relative
            .entry_names()
            .expect("the working-directory anchor lists")
            .into_iter()
            .collect::<Vec<_>>();
        listed.sort_unstable();
        let mut expected = fs::read_dir(".")
            .expect("the working directory reads")
            .map(|entry| entry.expect("an entry").file_name())
            .collect::<Vec<_>>();
        expected.sort_unstable();
        assert_eq!(listed, expected, "the anchor is the working directory");

        let ancestors = required_directories(Path::new("out/deep"));
        let plan = [
            PlannedEntry {
                path: PathBuf::from("leaf"),
                node: PlannedNode::Directory,
            },
            PlannedEntry {
                path: PathBuf::from("leaf/inner"),
                node: PlannedNode::Symlink {
                    target: ContentDigest::compute(DigestDomain::FileContent, b"t"),
                },
            },
        ];
        let steps = plan_steps(Path::new("out/deep"), &ancestors, &plan);
        assert_eq!(
            steps
                .iter()
                .map(|step| step.recorded.clone())
                .collect::<Vec<_>>(),
            [
                PathBuf::from("out"),
                PathBuf::from("out/deep"),
                PathBuf::from("out/deep/leaf"),
                PathBuf::from("out/deep/leaf/inner"),
            ],
            "every recorded path is the caller's own spelling"
        );
        assert_eq!(
            steps
                .iter()
                .map(|step| step.name.clone())
                .collect::<Vec<_>>(),
            ["out", "deep", "leaf", "inner"],
            "while resolution is one component at a time"
        );
        assert_eq!(
            steps.iter().map(|step| step.parent).collect::<Vec<_>>(),
            [None, Some(0), Some(1), Some(2)]
        );

        let (absolute, skipped) = anchor_for(Path::new("/a/b")).expect("the anchor opens");
        assert_eq!(skipped, 1, "the root ancestor is the anchor, not a step");
        assert!(format!("{absolute:?}").contains("held descriptor"));
        let ancestors = required_directories(Path::new("/a/b"));
        let steps = plan_steps(Path::new("/a/b"), &ancestors, &[]);
        assert_eq!(
            steps
                .iter()
                .map(|step| step.recorded.clone())
                .collect::<Vec<_>>(),
            [PathBuf::from("/a"), PathBuf::from("/a/b")],
            "and `/` names no component to descend"
        );
        assert_eq!(final_component(Path::new("")), None);
        assert_eq!(final_component(Path::new("/")), None);
        assert_eq!(final_component(Path::new("..")), Some("..".into()));
    }

    /// Today's behavior, pinned deliberately: a symbolic link anywhere along the
    /// destination — an ancestor included — is a recorded collision refusal
    /// rather than a path the attempt resolves through. The descriptor walk
    /// keeps it that way, and now keeps it without a window.
    #[test]
    fn a_symlink_ancestor_is_a_recorded_collision_rather_than_a_resolution() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let real = workspace.path().join("real");
        fs::create_dir(&real).expect("the fixture directory");
        let link = workspace.path().join("link");
        std::os::unix::fs::symlink(&real, &link).expect("the fixture link");

        let published = publish_safe(
            &tree,
            &link.join("out"),
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect("the refusal is recorded rather than raised");

        assert_eq!(published.outcome().keyword(), "refused_collision");
        let collisions = published.outcome().collisions();
        assert_eq!(collisions.len(), 1, "reported once, where it actually is");
        assert_eq!(collisions[0].path(), link.as_path());
        assert_eq!(collisions[0].found(), NodeState::Symlink);
        assert_eq!(collisions[0].needed(), NodeState::Directory);
        assert!(
            fs::read_dir(&real)
                .expect("the real directory reads")
                .next()
                .is_none(),
            "and nothing was published through the link"
        );
        assert_eq!(published.finalized().len(), 1);
    }

    /// A value the cache cannot produce stops the attempt at the path it was
    /// bound for, keeping the paths it did create and recording a truthful
    /// partial rather than leaving an empty file there.
    #[test]
    fn an_unproducible_value_refuses_at_the_path_it_was_bound_for() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());

        // The expansion tier cannot write, so every value is unavailable at the
        // moment of placement even though the store holds all of them.
        let sealed = workspace.path().join("sealed");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
        let destination = workspace.path().join("out");

        let published = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(&sealed),
            &registry,
        )
        .expect("the attempt is recorded");

        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
        assert_eq!(published.outcome().keyword(), "partial");
        let refusal = published.outcome().refusal().expect("a partial names one");
        assert_eq!(refusal.path(), destination.join("README.md"));
        assert!(!refusal.message().is_empty());
        assert_eq!(
            published.outcome().created(),
            [destination.as_path()],
            "the directory it did create is claimed, and nothing else is"
        );
        assert!(!destination.join("README.md").exists());
        assert!(verify(&store, &registry).is_clean());
    }

    /// The destination's own pre-state comes out of the same descent that
    /// inspected everything else — including the two edges: an anchor that *is*
    /// the destination, and a destination the walk never reached because
    /// something above it obstructed the descent.
    #[test]
    fn the_destination_pre_state_is_read_out_of_the_descent_that_found_it() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let anchor = Directory::open(workspace.path()).expect("the anchor opens");

        let empty = Descent {
            open: Vec::new(),
            presence: Vec::new(),
            found: Vec::new(),
        };
        assert_eq!(
            destination_state(&anchor, &empty, 0).expect("the anchor answers for itself"),
            NodeState::Directory,
            "a destination that is its own anchor is asked of the anchor"
        );

        let unreached = Descent {
            open: vec![None],
            presence: vec![Presence::Obstructed],
            found: vec![None],
        };
        assert_eq!(
            destination_state(&anchor, &unreached, 1).expect("answers"),
            NodeState::Absent,
            "a name that does not resolve names nothing that could be overwritten"
        );
    }

    /// The pre-flight's answer is never trusted at the moment of writing, and
    /// — now that the walk holds descriptors rather than paths — the races that
    /// matter can actually be staged rather than admitted to be unstageable.
    ///
    /// A directory already descended is *held*. Replacing it afterwards with a
    /// symbolic link pointing anywhere the racer likes cannot redirect what the
    /// walk goes on to create there, because the walk is no longer resolving
    /// that name at all. The assertion is physical: the file lands inside the
    /// directory the walk descended, and the racer's target stays empty.
    #[test]
    fn a_component_replaced_after_it_was_descended_cannot_redirect_creation() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let inside = workspace.path().join("inside");
        let elsewhere = workspace.path().join("elsewhere");
        fs::create_dir(&inside).expect("the fixture directory");
        fs::create_dir(&elsewhere).expect("the racer's target");

        let anchor = Directory::open(workspace.path()).expect("the anchor opens");
        let held = anchor
            .descend(OsStr::new("inside"))
            .expect("the walk descends and holds it");

        // The racer swaps the descended component for a link aimed outside.
        // The directory itself survives under another name, which is what makes
        // the held descriptor's target observable from the test.
        let moved = workspace.path().join("moved");
        fs::rename(&inside, &moved).expect("the racer moves it aside");
        std::os::unix::fs::symlink(&elsewhere, &inside).expect("the racer aims it away");

        let mut created = Vec::new();
        place_file_bytes(
            &held,
            OsStr::new("landed"),
            b"ours\n",
            PUBLISHED_MODE,
            &inside.join("landed"),
            &mut created,
        )
        .expect("the held descriptor still writes where it always pointed");

        assert!(
            !elsewhere.join("landed").exists(),
            "the racer's target received nothing"
        );
        assert_eq!(
            fs::read(moved.join("landed")).expect("reads"),
            b"ours\n",
            "and the bytes are in the directory the walk descended"
        );
        assert_eq!(
            created,
            [inside.join("landed")],
            "while the evidence path stays the one the caller spelled"
        );
    }

    /// A component the racer replaces *before* the walk reaches it — a
    /// to-be-created node, which no descriptor can yet be held for — fails
    /// closed instead. `O_EXCL | O_NOFOLLOW` refuses it, and the attempt keeps
    /// the same truthful partial a collision would have kept.
    #[test]
    fn a_symlink_swapped_in_at_a_to_be_created_node_fails_closed() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let elsewhere = workspace.path().join("elsewhere");
        fs::create_dir(&elsewhere).expect("the racer's target");
        let anchor = Directory::open(workspace.path()).expect("the anchor opens");

        // The pre-flight found `aimed` absent; the racer got there first.
        std::os::unix::fs::symlink(elsewhere.join("captured"), workspace.path().join("aimed"))
            .expect("the racer aims a link at a path it wants written");

        let mut created = Vec::new();
        let refused = place_file_bytes(
            &anchor,
            OsStr::new("aimed"),
            b"ours\n",
            PUBLISHED_MODE,
            &workspace.path().join("aimed"),
            &mut created,
        )
        .expect_err("exclusive, no-follow creation refuses an occupant");
        assert_eq!(refused.path(), workspace.path().join("aimed"));
        assert!(created.is_empty(), "a refused creation created nothing");
        assert!(
            !elsewhere.join("captured").exists(),
            "and wrote nothing through the racer's link"
        );

        // The same refusal for the other two creation primitives.
        assert_eq!(
            anchor
                .create_directory(OsStr::new("aimed"))
                .expect_err("a link is not a directory to coexist with")
                .error()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            anchor
                .create_symlink(OsStr::new("aimed"), b"ours")
                .expect_err("a link creation is exclusive by definition")
                .kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    /// The narrowest window of all: between the exclusive creation of a file
    /// and the application of its mode. A path-based `chmod` there would follow
    /// whatever the name means by then; `fchmod` on the creation descriptor
    /// cannot, so the mode lands on the file that was created and the racer's
    /// file keeps the mode it had.
    #[test]
    fn a_link_swapped_in_after_creation_cannot_receive_the_mode() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let decoy = workspace.path().join("decoy");
        fs::write(&decoy, b"theirs\n").expect("the racer's file");
        fs::set_permissions(&decoy, fs::Permissions::from_mode(0o600)).expect("the racer's mode");
        let anchor = Directory::open(workspace.path()).expect("the anchor opens");

        // Create exclusively, then let the racer replace the name with a link
        // aimed at its own file before the mode would have been applied by
        // name. `create_file` has already applied it to the descriptor.
        let mut created = Vec::new();
        place_file_bytes(
            &anchor,
            OsStr::new("published"),
            b"#!/bin/sh\n",
            PUBLISHED_EXECUTABLE_MODE,
            &workspace.path().join("published"),
            &mut created,
        )
        .expect("created");
        let published = workspace.path().join("published");
        let landed = fs::symlink_metadata(&published)
            .expect("stats")
            .permissions()
            .mode()
            & 0o777;
        fs::remove_file(&published).expect("the racer removes it");
        std::os::unix::fs::symlink(&decoy, &published).expect("the racer aims it away");

        assert_eq!(
            landed, PUBLISHED_EXECUTABLE_MODE,
            "the mode landed at creation"
        );
        assert_eq!(
            fs::symlink_metadata(&decoy)
                .expect("stats")
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "and the racer's file was never chmodded"
        );
    }

    /// Coexistence and refusal, asked of the creation primitives directly.
    #[test]
    fn exclusive_creation_refuses_an_occupant_the_pre_flight_cleared() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let occupied = workspace.path().join("occupied");
        fs::write(&occupied, b"theirs\n").expect("the racer got there first");
        let anchor = Directory::open(workspace.path()).expect("the anchor opens");
        let mut created = Vec::new();

        assert_eq!(
            anchor
                .create_directory(OsStr::new("occupied"))
                .expect_err("a file is not a directory to coexist with")
                .error()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        let file = place_file_bytes(
            &anchor,
            OsStr::new("occupied"),
            b"ours\n",
            PUBLISHED_MODE,
            &occupied,
            &mut created,
        )
        .expect_err("exclusive creation refuses an occupied path");
        assert_eq!(file.path(), occupied);
        assert_eq!(
            anchor
                .create_symlink(OsStr::new("occupied"), b"ours")
                .expect_err("symlink refuses an occupied path")
                .kind(),
            io::ErrorKind::AlreadyExists
        );

        assert!(created.is_empty(), "a refused creation created nothing");
        assert_eq!(
            fs::read(&occupied).expect("reads"),
            b"theirs\n",
            "and never touched what was there"
        );

        // A directory that is genuinely a directory is coexistence, and is not
        // claimed as created.
        fs::create_dir(workspace.path().join("existing")).expect("the fixture directory");
        assert_eq!(
            anchor
                .create_directory(OsStr::new("existing"))
                .expect("an existing directory coexists"),
            Created::AlreadyPresent
        );
    }

    /// A value the cache cannot produce stops the attempt at the path it was
    /// bound for, rather than leaving an empty file there.
    #[test]
    fn an_unproducible_value_refuses_its_own_creation() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let cache = cache(workspace.path());
        let never = ContentDigest::compute(DigestDomain::FileContent, b"never preserved");
        let destination = workspace.path().join("out");

        // A tree naming a value the store never received: the plan proves every
        // leaf available before one path is inspected, so this is refused as a
        // source failure with the destination untouched.
        let record = TreeRecord::new(vec![
            TreeEntry::new("leaf", TreeEntryKind::File, never).expect("a valid entry"),
        ])
        .expect("a valid record");
        let bytes = record.encode();
        let tree = store
            .preserve(DigestDomain::Tree, &bytes)
            .expect("the tree body preserves")
            .digest();
        let refused = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect_err("the leaf value is unavailable");
        assert_eq!(failure(&refused), "source");
        assert!(!destination.exists(), "nothing was created");
        assert!(registry.is_empty(), "no attempt was recorded");
    }

    /// An immutable source that cannot be fully produced is an infrastructure
    /// failure with no external effect at all: no record, and a destination
    /// that was never touched.
    #[test]
    fn an_unproducible_source_refuses_before_the_destination_is_touched() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let destination = workspace.path().join("out");
        let cache = cache(workspace.path());

        let absent = ContentDigest::compute(DigestDomain::Tree, b"never preserved");
        let refused = publish_safe(
            &absent,
            &destination,
            authority(),
            &store,
            &cache,
            &registry,
        )
        .expect_err("the tree itself is unavailable");
        assert_eq!(failure(&refused), "source");
        assert!(std::error::Error::source(&refused).is_some());

        // A tree whose own bytes are present but whose leaf is not fails the
        // same way, and still before anything is created.
        let root = project();
        let tree = source(&store, root.path());
        let entries = store.load_tree(&tree).expect("loads");
        let hollow = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        hollow
            .preserve(DigestDomain::Tree, &entries.encode())
            .expect("only the tree record is preserved");
        let hollow_refusal =
            publish_safe(&tree, &destination, authority(), &hollow, &cache, &registry)
                .expect_err("the tree's leaves are unavailable");
        assert_eq!(failure(&hollow_refusal), "source");
        assert!(
            hollow_refusal
                .to_string()
                .contains("no preserved value is stored")
        );

        assert!(!destination.exists(), "nothing was created");
        assert!(registry.is_empty(), "no attempt was recorded");
    }

    /// A destination that cannot be inspected has no honest pre-flight answer,
    /// so the attempt refuses rather than writing blind.
    #[test]
    fn an_uninspectable_destination_refuses_rather_than_writing_blind() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let sealed = workspace.path().join("sealed");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o000)).expect("sealed");

        let refused = publish_safe(
            &tree,
            &sealed.join("out"),
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect_err("the destination cannot be inspected");
        assert_eq!(failure(&refused), "destination");
        assert!(refused.to_string().contains("out"));
        assert!(std::error::Error::source(&refused).is_none());
        assert!(registry.is_empty(), "no attempt was recorded");

        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
    }

    /// The same refusal reached one level deeper: a planned path beneath an
    /// unsearchable directory cannot be inspected either.
    #[test]
    fn an_uninspectable_planned_path_refuses_the_whole_attempt() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        fs::create_dir_all(destination.join("src")).expect("the fixture directories");
        fs::set_permissions(destination.join("src"), fs::Permissions::from_mode(0o000))
            .expect("sealed");

        let refused = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect_err("a planned path cannot be inspected");
        assert_eq!(failure(&refused), "destination");
        assert!(
            !destination.join("README.md").exists(),
            "nothing was written"
        );

        fs::set_permissions(destination.join("src"), fs::Permissions::from_mode(0o755))
            .expect("restored");
    }

    /// Publish has no authority to remove a socket, a fifo, or a device node,
    /// and no way to coexist with one. It is a collision like any other.
    #[test]
    fn something_that_is_neither_file_nor_directory_is_a_collision() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        fs::create_dir(&destination).expect("the fixture directory");
        let _socket = std::os::unix::net::UnixListener::bind(destination.join("README.md"))
            .expect("the fixture socket");

        let outcome = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect("a refusal is an outcome");

        let collisions = outcome.outcome().collisions();
        assert_eq!(collisions.len(), 1);
        assert!(outcome.outcome().refusal().is_none());
        assert!(outcome.outcome().created().is_empty());
        assert_eq!(collisions[0].found(), NodeState::Other);
        assert_eq!(collisions[0].needed(), NodeState::File);
        assert!(
            collisions[0]
                .to_string()
                .contains("a other is already here and a file is needed")
        );
    }

    /// An attempt whose clock reading has no canonical spelling is refused
    /// before it can be recorded under a time it does not mean. The external
    /// effect already happened, which is exactly why the record must not be
    /// written wrong — and exactly why the refusal has to say the effect
    /// happened rather than reporting a bare encoding error a caller would read
    /// as "nothing was written".
    #[test]
    fn an_unencodable_reading_is_refused_rather_than_recorded_as_something_else() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let impossible = AuthorityContext::new(
            ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            fixture_project(),
        );

        let refused = publish_safe(
            &tree,
            &workspace.path().join("out"),
            impossible,
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect_err("2^63-1 has no exact JCS number");
        assert_eq!(failure(&refused), "unrecorded");
        let (outcome, reason) = refused
            .unrecorded()
            .expect("a post-mutation refusal carries its outcome");
        assert_eq!(failure(reason), "encoding");
        assert!(
            reason.unrecorded().is_none(),
            "the reason is the plain fault"
        );
        assert!(
            std::error::Error::source(reason).is_some(),
            "the plain fault carries its own cause"
        );
        assert!(outcome.mutated(), "the whole tree was created");
        let wrote_the_readme = outcome
            .created()
            .iter()
            .any(|path| path.ends_with("README.md"));
        assert!(
            wrote_the_readme,
            "the unrecorded outcome names what it wrote: {outcome:?}"
        );
        assert!(
            refused
                .to_string()
                .contains(&format!("the reading {} has no exact", i64::MAX))
        );
        assert!(refused.to_string().contains("could not be recorded"));
        assert!(std::error::Error::source(&refused).is_some());
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// Preserve before Record, under interruption: the attempt is admitted only
    /// after its body is durable, so an interrupted Publish leaves reclaimable
    /// residue and never authority naming absent content.
    #[test]
    fn an_interrupted_publish_leaves_residue_rather_than_unsupported_authority() {
        let store = store();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");

        let observer = Arc::new(RecordingDurability::aborting_at_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
        ));
        let interrupted =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));

        let refused = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache(workspace.path()),
            &interrupted,
        )
        .expect_err("the observer stops the admission at its barrier");
        // Not "storage". A storage refusal says the operation did not happen,
        // and this one happened: the destination already holds the whole tree,
        // and a Publish will not delete it. The refusal carries the outcome so
        // the caller can route the uncertainty it actually has, rather than
        // reading "no record" as "no effect".
        assert_eq!(failure(&refused), "unrecorded");
        let (outcome, reason) = refused
            .unrecorded()
            .expect("a post-mutation refusal carries its outcome");
        assert_eq!(failure(reason), "storage");
        assert_eq!(outcome.keyword(), "created");
        assert!(
            std::error::Error::source(&refused).is_some(),
            "the underlying fault is reachable through the wrapper"
        );
        assert!(
            outcome
                .created()
                .iter()
                .any(|path| path.ends_with("README.md")),
            "the established progress facts travel with the refusal"
        );
        assert!(
            observer
                .registry_reached()
                .contains(&RegistryFailPoint::BeforeFinalizationBarrier)
        );

        assert!(interrupted.is_empty(), "no attempt became authoritative");
        assert!(verify(&store, &interrupted).is_clean());
        assert!(
            destination.join("README.md").exists(),
            "the external effect had already happened; only the record did not"
        );
    }

    /// Which of the six ways an attempt can fail to reach an outcome this is,
    /// as one comparable value so a mismatch says what actually happened.
    fn failure(error: &PublishFailure) -> &'static str {
        match error {
            PublishFailure::Source(_) => "source",
            PublishFailure::SourceKind { .. } => "source_kind",
            PublishFailure::Destination(_) => "destination",
            PublishFailure::Encoding(_) => "encoding",
            PublishFailure::Storage(_) => "storage",
            PublishFailure::Unrecorded { .. } => "unrecorded",
            PublishFailure::MissingBase => "missing_base",
        }
    }

    /// The body is pinned for each of the three outcomes: which attempt, which
    /// source, which destination and what stood there, which mode, and what
    /// actually happened.
    #[test]
    fn a_publish_attempt_body_is_pinned_to_exactly_these_bytes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let cache = cache(workspace.path());
        let payload = store
            .preserve(DigestDomain::FileContent, b"only\n")
            .expect("preserved");
        let record =
            TreeRecord::new([
                TreeEntry::new("only.txt", TreeEntryKind::File, payload.digest())
                    .expect("the entry is valid"),
            ])
            .expect("the tree is valid");
        let tree = store
            .preserve_tree(&record, &[payload])
            .expect("preserved")
            .digest();

        let destination = workspace.path().join("out");
        let created = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect("the attempt completes");
        let envelope = concat!(
            r#""authority":{"invocation":{"cause":"direct","interface":"cli"},"#,
            r#""principal":{"assurance":"asserted","principal":{"kind":"unknown"},"#,
            r#""selection_source":"unknown"},"#,
            r#""project":"01920000-0000-7000-8000-000000000001","#,
            r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#
        );
        assert_eq!(
            encoded(created.record()),
            format!(
                concat!(
                    "{{{envelope},",
                    r#""destination":{{"pre_state":"absent","root":"{destination}"}},"#,
                    r#""id":"{id}","mode":"safe","#,
                    r#""outcome":{{"created":["{destination}","{destination}/only.txt"],"kind":"created"}},"#,
                    r#""schema":1,"source":"{tree}"}}"#
                ),
                envelope = envelope,
                destination = destination.display(),
                id = created.record().id(),
                tree = tree,
            )
        );

        // The same tree over the destination it just made: every path collides.
        let refused = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect("a refusal is an outcome");
        assert_eq!(
            encoded(refused.record()),
            format!(
                concat!(
                    "{{{envelope},",
                    r#""destination":{{"pre_state":"directory","root":"{destination}"}},"#,
                    r#""id":"{id}","mode":"safe","#,
                    r#""outcome":{{"collisions":[{{"found":"file","needed":"file","#,
                    r#""path":"{destination}/only.txt"}}],"kind":"refused_collision"}},"#,
                    r#""schema":1,"source":"{tree}"}}"#
                ),
                envelope = envelope,
                destination = destination.display(),
                id = refused.record().id(),
                tree = tree,
            )
        );

        // And a partial, staged by sealing the destination it must write into.
        let partial_root = workspace.path().join("sealed");
        fs::create_dir(&partial_root).expect("the fixture directory");
        fs::set_permissions(&partial_root, fs::Permissions::from_mode(0o555)).expect("sealed");
        let partial = publish_safe(&tree, &partial_root, authority(), &store, &cache, &registry)
            .expect("an ambiguous outcome is still an outcome");
        let body = encoded(partial.record());
        assert!(body.contains(r#""kind":"partial""#), "{body}");
        assert!(body.contains(r#""created":[]"#), "{body}");
        assert!(
            body.contains(&format!(r#""path":"{}/only.txt""#, partial_root.display())),
            "{body}"
        );
        assert!(partial.outcome().created().is_empty());
        assert!(partial.outcome().to_string().starts_with("partial after 0"));
        fs::set_permissions(&partial_root, fs::Permissions::from_mode(0o755)).expect("restored");

        assert_eq!(PublishAttempt::DOMAIN, DigestDomain::PublishAttempt);
        assert_eq!(created.record().mode(), PublicationMode::Safe);
        assert_eq!(created.record().mode().to_string(), "safe");
        assert_eq!(created.record().authority(), &authority());
        assert_eq!(
            created.record().attempt().as_uuid(),
            created.record().id().as_uuid()
        );
        assert!(format!("{:?}", created.record()).contains("PublishAttempt"));
        assert!(format!("{created:?}").contains("PublishOutcome"));
        assert_eq!(created.record().clone(), created.record().to_owned());
        assert_eq!(created.outcome().to_string(), "created 2 path(s)");
        assert_eq!(refused.outcome().to_string(), "refused: 1 collision(s)");
        assert_eq!(NodeState::Absent.to_string(), "absent");
        assert_eq!(NodeState::Symlink.to_string(), "symlink");
        assert_eq!(NodeState::Other.to_string(), "other");
        assert!(verify(&store, &registry).is_clean());
    }

    /// An attempt caused by a boundary Activation carries the Activation and
    /// the run's continuation in the envelope it digests, pinned to exactly
    /// these bytes. The safe-mode pin above is untouched: it encodes a `direct`
    /// cause, and this variant is additive over the cause keyword.
    #[test]
    fn a_boundary_caused_attempt_is_pinned_to_exactly_these_bytes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let workspace = TempDir::new().expect("a temporary workspace");
        let source = store
            .preserve(DigestDomain::FileContent, b"released\n")
            .expect("the fixture value preserves")
            .digest();
        let destination = workspace.path().join("released.txt");
        let continuation = giwri_domain::ExecutionContinuationId::generate();
        let activation = giwri_domain::ActivationId::generate();
        let executor = giwri_domain::ExecutorInstanceId::generate();
        let caused = AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Boundary {
                continuation,
                activation,
            },
            fixture_project(),
        )
        .with_executor(Some(executor));

        let published =
            publish_safe_file(source, &destination, caused.clone(), &store, &registry).unwrap();

        assert_eq!(
            encoded(published.record()),
            format!(
                concat!(
                    r#"{{"authority":{{"executor":"{executor}","#,
                    r#""invocation":{{"activation":"{activation}","cause":"boundary","#,
                    r#""continuation":"{continuation}"}},"#,
                    r#""principal":{{"assurance":"asserted","principal":{{"kind":"unknown"}},"#,
                    r#""selection_source":"unknown"}},"#,
                    r#""project":"01920000-0000-7000-8000-000000000001","#,
                    r#""timestamp":{{"clock":"synchronized","utc_ms":1724700000000}}}},"#,
                    r#""destination":{{"pre_state":"absent","root":"{destination}"}},"#,
                    r#""id":"{id}","mode":"safe","#,
                    r#""outcome":{{"created":["{destination}"],"kind":"created"}},"#,
                    r#""schema":1,"source":"{source}"}}"#
                ),
                executor = executor,
                activation = activation,
                continuation = continuation,
                destination = destination.display(),
                id = published.record().id(),
                source = source,
            )
        );
        assert_eq!(published.record().authority(), &caused);
    }

    /// Every outcome shape survives the round trip through the decoder that
    /// sits beside the encoder — including the authority envelope, which is
    /// read by the one canonical reader rather than a second one here.
    #[test]
    fn every_recorded_attempt_shape_decodes_back_to_the_record_it_was() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let expansion = cache(workspace.path());
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");

        let created = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &expansion,
            &registry,
        )
        .expect("the attempt completes");
        let refused = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &expansion,
            &registry,
        )
        .expect("a refusal is an outcome");

        let sealed = workspace.path().join("sealed");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");
        let partial = publish_safe(
            &tree,
            &sealed,
            authority(),
            &store,
            &cache(&sealed),
            &registry,
        )
        .expect("a partial is an outcome");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");

        for attempt in [created.record(), refused.record(), partial.record()] {
            let shape = attempt.outcome().keyword();
            let bytes = attempt.to_canonical_bytes().expect("encodes");
            assert_eq!(
                &PublishAttempt::decode(&bytes).expect("decodes"),
                attempt,
                "the round trip is lossless for {shape}"
            );
        }

        // A body from another family is refused rather than adopted, and so is
        // a mode this build cannot execute.
        let bytes = created.record().to_canonical_bytes().expect("encodes");
        let text = String::from_utf8(bytes.clone()).expect("UTF-8");
        for (from, to) in [
            (
                created.record().id().to_string(),
                format!("capture:{}", created.record().id().as_uuid()),
            ),
            (
                r#""mode":"safe""#.to_owned(),
                r#""mode":"reckless""#.to_owned(),
            ),
            (
                r#""kind":"created""#.to_owned(),
                r#""kind":"merged""#.to_owned(),
            ),
            (
                r#""pre_state":"absent""#.to_owned(),
                r#""pre_state":"haunted""#.to_owned(),
            ),
        ] {
            let corrupted = text.replace(&from, &to);
            assert_ne!(corrupted, text, "the case rewrites something: {from}");
            assert!(
                PublishAttempt::decode(corrupted.as_bytes()).is_err(),
                "'{to}' is not read generously"
            );
        }
    }

    /// The outcome-to-disposition mapping, row by row over the whole outcome
    /// vocabulary. A refused collision established its failure without
    /// mutating anything; a partial did not, and is therefore ambiguous rather
    /// than failed.
    #[test]
    fn every_safe_publish_outcome_maps_to_exactly_one_disposition() {
        let rows = [
            (
                PublishAttemptOutcome::Created {
                    created: vec![PathBuf::from("out")],
                },
                Disposition::Resolved,
            ),
            (
                PublishAttemptOutcome::Created {
                    created: Vec::new(),
                },
                Disposition::Resolved,
            ),
            (
                PublishAttemptOutcome::RefusedCollision {
                    collisions: vec![Collision {
                        path: PathBuf::from("out"),
                        found: NodeState::File,
                        needed: NodeState::Directory,
                    }],
                },
                Disposition::ExecutionFailed,
            ),
            (
                PublishAttemptOutcome::Partial {
                    created: vec![PathBuf::from("out")],
                    refusal: Refusal {
                        path: PathBuf::from("out/one"),
                        message: "refused".to_owned(),
                    },
                },
                Disposition::PublishAmbiguous,
            ),
            (
                PublishAttemptOutcome::Partial {
                    created: Vec::new(),
                    refusal: Refusal {
                        path: PathBuf::from("out"),
                        message: "refused".to_owned(),
                    },
                },
                Disposition::PublishAmbiguous,
            ),
        ];
        let mut seen: Vec<&'static str> = Vec::new();
        for (outcome, expected) in rows {
            let shape = outcome.keyword();
            assert_eq!(safe_publish_disposition(&outcome), expected, "for {shape}");
            seen.push(shape);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(
            seen,
            ["created", "partial", "refused_collision"],
            "every outcome the vocabulary admits has a row"
        );
    }

    /// Force preserves before it destroys, and the preservation is the whole
    /// destination rather than whatever the project's `[capture]` grant would
    /// have taken (D5): the data-loss law is not a grant, and a grant that
    /// could make somebody's file unrecoverable would not be a boundary at all.
    #[test]
    fn force_preserves_the_whole_destination_before_it_replaces_anything() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"new\n"))]);
        // `target/` and `node_modules/` are the kind of thing a project's
        // Capture grant routinely excludes. Preservation takes them anyway.
        let destination = bench.destination(
            "out",
            &[
                ("kept.txt", Laid::File(b"old\n")),
                ("target/artifact", Laid::File(b"excluded\n")),
                ("node_modules/dep.js", Laid::File(b"also excluded\n")),
            ],
        );

        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        assert_eq!(applied.outcome().keyword(), "applied");

        let preserved = applied
            .record()
            .preserved_pre_state()
            .expect("a displacing attempt records what it displaced");
        let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
        for path in ["kept.txt", "target/artifact", "node_modules/dep.js"] {
            assert!(
                before.contains_key(Path::new(path)),
                "preservation is grant-independent, so it holds {path}: {before:?}"
            );
        }

        // And the preserved tree is the *prior* content, not the new one.
        let restored = TempDir::new().expect("a temporary root");
        publish_safe(
            &preserved,
            &restored.path().join("was"),
            authority(),
            &bench.store,
            &bench.cache(),
            &bench.registry,
        )
        .expect("the pre-state publishes back");
        assert_eq!(
            fs::read(restored.path().join("was/kept.txt")).expect("the restored file"),
            b"old\n"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A preservation that cannot be made refuses the whole attempt with the
    /// destination untouched. A fifo is the case: no tree can represent one, so
    /// the pre-state cannot be made recoverable, so nothing may be displaced.
    #[test]
    fn a_destination_whose_pre_state_cannot_be_preserved_is_refused_unmutated() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"new\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"old\n"))]);
        let fifo = destination.join("pipe");
        posix::unistd::mkfifo(&fifo, posix::sys::stat::Mode::from_bits_truncate(0o644))
            .expect("the fixture fifo");

        let before = state(&destination);
        let refused = bench
            .force(&target, None, &destination)
            .expect_err("an unrepresentable node refuses the transition");
        assert_eq!(failure(&refused), "destination");
        assert!(
            refused.to_string().contains("could not be preserved"),
            "{refused}"
        );
        assert_eq!(state(&destination), before, "nothing was displaced");
        assert!(bench.registry.is_empty(), "no attempt was made");
    }

    /// §14, in both halves. Without a base, force has no recorded statement
    /// that anything *was* managed, so it replaces and creates and deletes
    /// nothing. With one, a managed path the target no longer names may go —
    /// and a destination-only file that was never in the transition survives
    /// either way.
    #[test]
    fn force_deletes_only_managed_paths_and_only_with_a_base() {
        let bench = Bench::new();
        let base = tree_of(
            &bench.store,
            &[
                ("kept.txt", Laid::File(b"base\n")),
                ("retired.txt", Laid::File(b"retired\n")),
            ],
        );
        let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
        let laid = [
            ("kept.txt", Laid::File(b"local\n")),
            ("retired.txt", Laid::File(b"retired\n")),
            ("mine.txt", Laid::File(b"disjoint\n")),
            // An empty destination-only directory: no recorded state names it,
            // so no transition may reach it either.
            ("mine", Laid::Directory),
        ];

        let unbased = bench.destination("unbased", &laid);
        let applied = bench
            .force(&target, None, &unbased)
            .expect("the attempt completes");
        let outcome = applied.outcome();
        assert!(
            outcome.removed().is_empty(),
            "force without a base deletes nothing: {outcome:?}"
        );
        assert_eq!(fs::read(unbased.join("kept.txt")).unwrap(), b"target\n");
        assert!(
            unbased.join("retired.txt").exists(),
            "a managed path with no base survives"
        );
        assert!(
            unbased.join("mine.txt").exists(),
            "a disjoint file survives"
        );

        let based = bench.destination("based", &laid);
        let applied = bench
            .force(&target, Some(&base), &based)
            .expect("the attempt completes");
        assert_eq!(
            applied.outcome().removed(),
            [based.join("retired.txt")],
            "a managed path the target no longer names goes"
        );
        assert_eq!(applied.outcome().replaced(), [based.join("kept.txt")]);
        assert!(!based.join("retired.txt").exists());
        assert!(
            based.join("mine.txt").exists(),
            "a destination-only file outside the managed transition always survives (§14)"
        );
        assert!(
            based.join("mine").is_dir(),
            "directory or file, it is not managed"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The identity a publication reads about itself, substituted.
    ///
    /// Every node these tests create belongs to the process that created them,
    /// so the case the ownership law exists for — a destination somebody else
    /// owns — cannot be staged on a real filesystem here. The publisher is a
    /// reading rather than a syscall, so it is the reading that is moved.
    fn publishing_as(user: u32, group: u32, groups: Vec<u32>) {
        PUBLISHER.with(|slot| {
            *slot.borrow_mut() = Some(Publisher {
                user,
                group,
                groups,
            });
        });
    }

    /// Whatever the destination directory holds beside the paths a target
    /// names, which is where anything left standing by a refusal shows up.
    fn beside(destination: &Path) -> Vec<String> {
        fs::read_dir(destination)
            .expect("the destination lists")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name.contains(".giwri-publish."))
            .collect()
    }

    /// A destination another user owns is refused, and nothing is moved.
    ///
    /// Preservation-first replacement stages a new node and renames it over
    /// the old one, so the node standing at the destination afterwards belongs
    /// to whoever published it. §2.4 gives publication no authority to change
    /// who a destination belongs to, and the only way to honour that is to
    /// refuse before the displacement rather than to hand the path a new
    /// owner and record it as an update.
    #[test]
    fn a_destination_another_user_owns_is_refused_before_it_is_displaced() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let stranger = geteuid().as_raw().wrapping_add(1);
        publishing_as(stranger, getegid().as_raw(), vec![getegid().as_raw()]);

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        let refusal = reported.refusal().expect("a reverted outcome says why");
        assert!(
            refusal.message().contains("belongs to user"),
            "the refusal names the ownership it would have changed: {refusal:?}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "the destination is exactly as it was found"
        );
        let staged = beside(&destination);
        assert!(
            staged.is_empty(),
            "and nothing was staged beside it: {staged:?}"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A directory intended where another user's file stands is refused the
    /// same way: the law is about the node at the destination, not the shape
    /// of its replacement.
    ///
    /// A directory is made in place rather than staged, but the displacement
    /// of what stood there is the same displacement, and a directory created
    /// by the publisher belongs to the publisher just as a staged file does.
    #[test]
    fn a_directory_over_another_users_file_is_refused_before_it_is_displaced() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
        let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
        let stranger = geteuid().as_raw().wrapping_add(1);
        publishing_as(stranger, getegid().as_raw(), vec![getegid().as_raw()]);

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        let refusal = reported.refusal().expect("a reverted outcome says why");
        assert!(
            refusal.message().contains("belongs to user"),
            "the refusal names the ownership it would have changed: {refusal:?}"
        );
        assert_eq!(
            fs::read(destination.join("one")).unwrap(),
            b"before\n",
            "the file is exactly as it was found"
        );
        let staged = beside(&destination);
        assert!(staged.is_empty(), "and nothing was moved aside: {staged:?}");
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A directory replacing a file under a group the publisher belongs to is
    /// given that group, exactly as a staged leaf would be.
    #[test]
    fn a_directory_over_a_file_carries_the_group_the_file_stood_under() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
        let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
        let held = fs::metadata(destination.join("one")).unwrap().gid();
        publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "applied", "{reported:?}");
        assert!(destination.join("one").is_dir(), "a directory stands there");
        assert_eq!(
            fs::metadata(destination.join("one")).unwrap().gid(),
            held,
            "under the group the file stood under before"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A group the host will not put on the new directory reverts the whole
    /// attempt: the directory this attempt made is removed and the file it
    /// displaced is put back.
    #[test]
    fn a_directory_group_restoration_the_host_refuses_reverts_the_whole_attempt() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one", Laid::Directory)]);
        let destination = bench.destination("out", &[("one", Laid::File(b"before\n"))]);
        let held = fs::metadata(destination.join("one")).unwrap().gid();
        publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);
        REFUSED_GROUP.with(|refused| refused.set(true));

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        REFUSED_GROUP.with(|refused| refused.set(false));

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        assert_eq!(
            fs::read(destination.join("one")).unwrap(),
            b"before\n",
            "the file is back where it stood"
        );
        let staged = beside(&destination);
        assert!(staged.is_empty(), "and nothing is left aside: {staged:?}");
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A destination standing under a group the publisher belongs to keeps
    /// that group.
    ///
    /// The replacement is created under the publisher's own group, so a
    /// destination whose group differs would silently change group on every
    /// content update. An owner may hand a node it owns to any group it
    /// belongs to, which preserves rather than exercises authority — and it
    /// happens on the staged node, before the rename, so the destination name
    /// never holds a node under the wrong group at all.
    #[test]
    fn a_destination_group_the_publisher_belongs_to_is_carried_onto_the_replacement() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
        // A publisher whose own group is not the destination's, but which
        // belongs to the destination's.
        publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "applied", "{reported:?}");
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"target\n",
            "the content the caller asked for is what stands there"
        );
        assert_eq!(
            fs::metadata(destination.join("one.txt")).unwrap().gid(),
            held,
            "under the group the destination stood under before"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A destination standing under a group the publisher does not belong to
    /// is refused, and nothing is moved.
    #[test]
    fn a_destination_group_the_publisher_cannot_set_is_refused_before_it_is_displaced() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
        publishing_as(geteuid().as_raw(), held.wrapping_add(1), Vec::new());

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        let refusal = reported.refusal().expect("a reverted outcome says why");
        assert!(
            refusal.message().contains("belongs to group"),
            "the refusal names the group it could not carry: {refusal:?}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "the destination is exactly as it was found"
        );
        let staged = beside(&destination);
        assert!(
            staged.is_empty(),
            "and nothing was staged beside it: {staged:?}"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A group restoration the host refuses stops the attempt, and the
    /// rollback puts back both the staged node and the displaced one.
    ///
    /// The membership answer is taken before anything moves, so this is the
    /// host's refusal rather than the publisher's — a read-only filesystem, or
    /// a group revoked between the answer and the call. It arrives before the
    /// rename either way, so no destination ever holds a node under a group it
    /// was not given.
    #[test]
    fn a_group_restoration_the_host_refuses_reverts_the_whole_attempt() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let held = fs::metadata(destination.join("one.txt")).unwrap().gid();
        publishing_as(geteuid().as_raw(), held.wrapping_add(1), vec![held]);
        REFUSED_GROUP.with(|refused| refused.set(true));

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        REFUSED_GROUP.with(|refused| refused.set(false));

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "the destination is exactly as it was found"
        );
        let staged = beside(&destination);
        assert!(
            staged.is_empty(),
            "and neither the staged node nor the displaced one was left: {staged:?}"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// §2.4's table, row by row, over nodes that already exist. GIWRI owns the
    /// bits its flags speak to and the host owns everything else — so a
    /// narrower host declaration survives, a contradicted flag is corrected on
    /// the governed bits alone, an existing directory is left exactly as found,
    /// and a symbolic link carries no access state to merge at all.
    #[test]
    fn replacement_adjusts_only_the_access_bits_the_flags_govern() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("narrow-x", Laid::Executable(b"x\n")),
                ("narrow-plain", Laid::File(b"plain\n")),
                ("widen-x", Laid::Executable(b"x\n")),
                ("dir/inside", Laid::File(b"inside\n")),
                ("link", Laid::Link("narrow-plain")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("narrow-x", Laid::File(b"old\n")),
                ("narrow-plain", Laid::File(b"old\n")),
                ("widen-x", Laid::File(b"old\n")),
                ("dir/inside", Laid::File(b"old\n")),
                ("link", Laid::File(b"old\n")),
            ],
        );
        for (name, mode) in [
            ("narrow-x", 0o750),
            ("narrow-plain", 0o750),
            ("widen-x", 0o640),
        ] {
            fs::set_permissions(destination.join(name), fs::Permissions::from_mode(mode))
                .expect("the host's own declaration");
        }
        fs::set_permissions(destination.join("dir"), fs::Permissions::from_mode(0o701))
            .expect("the host's own directory mode");
        let owner = fs::metadata(destination.join("narrow-x")).unwrap().uid();

        bench
            .force(&target, None, &destination)
            .expect("the attempt completes");

        let mode_of = |name: &str| {
            fs::symlink_metadata(destination.join(name))
                .expect("the node")
                .permissions()
                .mode()
                & 0o7777
        };
        // Narrower than or equal to what the flag requires: preserved whole.
        assert_eq!(mode_of("narrow-x"), 0o750, "0750 + executable stays 0750");
        // Contradicted: corrected on the governed bits only.
        assert_eq!(
            mode_of("narrow-plain"),
            0o640,
            "0750 + non-executable becomes 0640"
        );
        assert_eq!(
            mode_of("widen-x"),
            0o740,
            "0640 + executable corrects owner-execute and nothing else"
        );
        // A directory records no flag at all, so it is left as found.
        assert_eq!(
            mode_of("dir"),
            0o701,
            "an existing directory is left as found"
        );
        // A symbolic link carries no access state.
        assert_eq!(
            fs::read_link(destination.join("link")).expect("the link"),
            Path::new("narrow-plain")
        );
        // Ownership is never touched.
        assert_eq!(
            fs::metadata(destination.join("narrow-x")).unwrap().uid(),
            owner,
            "the engine has no authority over ownership and never exercises one"
        );
    }

    /// A node this process may not chmod is a recorded refusal rather than a
    /// `chown`, and rather than a silent success over a mode that did not land.
    #[test]
    fn a_node_whose_access_state_cannot_be_read_is_a_refusal_and_never_a_chown() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("sealed/one.txt", Laid::File(b"new\n"))]);
        let destination = bench.destination("out", &[("sealed/one.txt", Laid::File(b"old\n"))]);
        let sealed = destination.join("sealed");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o500)).expect("sealed");

        let outcome = bench.force(&target, None, &destination);
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
        let outcome = outcome.expect("a refusal inside the apply is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(
            reported.keyword(),
            "reverted",
            "an unwritable node stops the apply and the rollback puts everything back: \
             {reported:?}"
        );
        assert_eq!(
            fs::read(sealed.join("one.txt")).expect("the node is still there"),
            b"old\n",
            "the destination holds exactly what it held"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The engine's own storage is never publishable destination state, and the
    /// refusal is before preservation — a preservation walk over a destination
    /// containing the project would read the content store into itself, and
    /// force could then delete the engine out from under the attempt recording
    /// the deletion.
    #[test]
    fn a_destination_that_is_holds_or_lies_in_the_engine_root_is_refused_before_preservation() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"new\n"))]);
        let engine = bench.project().join(".giwri");
        fs::create_dir_all(engine.join("objects")).expect("the fixture engine root");
        // Reached under a name that does not spell the reserved segment: the
        // shared approach refuses the literal `.giwri` spelling outright, so
        // the *containment* law is what a link like this one is left to, and
        // this is the destination that proves it still holds.
        let alias = bench.project().join("alias");
        std::os::unix::fs::symlink(&engine, &alias).expect("the fixture link");

        for (destination, expected) in [
            (
                engine.clone(),
                "destination spells an engine-reserved segment",
            ),
            (
                engine.join("objects"),
                "destination spells an engine-reserved segment",
            ),
            (alias.clone(), "is the project's engine-private root"),
            (
                alias.join("objects"),
                "lies beneath the project's engine-private root",
            ),
            (
                bench.project().to_path_buf(),
                "contains the project's engine-private root",
            ),
        ] {
            let refused = bench
                .force(&target, None, &destination)
                .expect_err("engine state is not a destination");
            assert_eq!(failure(&refused), "destination");
            assert!(refused.to_string().contains(expected), "{refused}");
        }
        assert!(bench.registry.is_empty(), "no attempt was made");
        assert!(
            engine.join("objects").exists(),
            "the engine root is exactly as it was"
        );
    }

    /// A destination that contains a whole *other* project is ordinary content
    /// — except for that project's engine-private storage, which the
    /// operator-anchored walk refuses at every depth rather than reading as
    /// somebody else's files.
    #[test]
    fn a_destination_holding_another_project_never_reads_its_engine_state() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("marker.txt", Laid::File(b"new\n"))]);
        let destination = bench.destination(
            "out",
            &[
                ("marker.txt", Laid::File(b"old\n")),
                ("nested/README.md", Laid::File(b"content\n")),
                ("nested/.giwri/objects/x", Laid::File(b"engine private\n")),
                ("nested/.git/HEAD", Laid::File(b"ref: refs/heads/main\n")),
            ],
        );

        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        let before = projected(
            &bench.store,
            &applied.record().preserved_pre_state().expect("preserved"),
        )
        .expect("the pre-state reads back");
        assert!(before.contains_key(Path::new("nested/README.md")));
        for reserved in ["nested/.giwri", "nested/.git"] {
            assert!(
                before.keys().all(|path| !path.starts_with(reserved)),
                "the operator-anchored walk never enters {reserved}: {before:?}"
            );
        }
        // And nothing beneath them was touched either.
        assert!(destination.join("nested/.giwri/objects/x").exists());
        assert!(destination.join("nested/.git/HEAD").exists());
    }

    /// Three-way resolution, one assertion per row of §1.3, plus the kind
    /// conflict and the structural one. The destination is untouched whenever
    /// anything conflicts, and every operand stays preserved.
    #[test]
    fn merge_resolves_each_row_and_a_conflict_mutates_nothing() {
        let bench = Bench::new();
        let (base, target, laid) = merge_operands(&bench);
        let conflicting = bench.destination("conflicting", &laid);
        let before = state(&conflicting);
        let outcome = bench
            .merge(&target, &base, &conflicting)
            .expect("a conflict is an outcome");
        assert_eq!(outcome.outcome().keyword(), "merge_conflicted");
        assert_eq!(
            outcome
                .outcome()
                .conflicts()
                .iter()
                .map(|conflict| conflict.path().to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            ["both-moved.txt"],
            "only the path both sides moved differently"
        );
        assert_eq!(state(&conflicting), before, "the destination is untouched");
        assert!(
            outcome.record().merged_result().is_none(),
            "a conflict produces no merged tree"
        );
        assert!(
            outcome.record().preserved_pre_state().is_some(),
            "every operand is preserved, the destination's included"
        );

        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The same three operands with the one conflict resolved by hand, so every
    /// resolvable row lands and the destination-only file still stands.
    #[test]
    fn merge_applies_every_resolvable_row_and_leaves_the_disjoint_file_alone() {
        let bench = Bench::new();
        let (base, target, laid) = merge_operands(&bench);
        let resolvable = bench.destination(
            "resolvable",
            &laid
                .iter()
                .copied()
                .map(|(path, laid)| {
                    if path == "both-moved.txt" {
                        (path, Laid::File(b"base\n"))
                    } else {
                        (path, laid)
                    }
                })
                .collect::<Vec<_>>(),
        );
        let applied = bench
            .merge(&target, &base, &resolvable)
            .expect("the attempt completes");
        assert_eq!(applied.outcome().keyword(), "applied");
        let held = |name: &str| fs::read(resolvable.join(name)).ok();
        assert_eq!(held("agreed.txt").as_deref(), Some(&b"same\n"[..]));
        assert_eq!(
            held("target-moved.txt").as_deref(),
            Some(&b"target\n"[..]),
            "changed on the target side alone"
        );
        assert_eq!(
            held("destination-moved.txt").as_deref(),
            Some(&b"destination\n"[..]),
            "changed on the destination side alone"
        );
        assert_eq!(
            held("both-moved.txt").as_deref(),
            Some(&b"target\n"[..]),
            "the destination is back at base, so the target's move lands"
        );
        assert_eq!(
            held("new-from-target.txt").as_deref(),
            Some(&b"target\n"[..])
        );
        assert_eq!(
            held("target-removed.txt"),
            None,
            "removed on the target side alone"
        );
        assert_eq!(
            held("mine.txt").as_deref(),
            Some(&b"disjoint\n"[..]),
            "a destination-only file is absent from both base and target, so it stands"
        );
        assert!(
            applied.record().merged_result().is_some(),
            "a resolution produces R18"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The merged tree `R18` is GIWRI state before the destination is mutated
    /// toward it, and exists whatever becomes of that mutation (§13.2, §16).
    #[test]
    fn the_merged_result_is_immutable_before_the_destination_is_mutated() {
        let bench = Bench::new();
        let base = tree_of(&bench.store, &[("one.txt", Laid::File(b"base\n"))]);
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"base\n"))]);

        // Every rename refused: the apply cannot begin, so anything durable
        // after this was made durable strictly before the mutation.
        let outcome = bench
            .through(
                PublicationMode::Merge,
                &target,
                Some(&base),
                &destination,
                &Scripted::refusing_every_rename(),
            )
            .expect("a stopped apply is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted");
        let cross_device = reported
            .refusal()
            .is_some_and(|refusal| refusal.message().contains("Invalid cross-device link"));
        assert!(
            cross_device,
            "the seam's own refusal is what stopped it: {reported:?}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"base\n",
            "the destination is exactly as it was found"
        );
        let merged = outcome
            .record()
            .merged_result()
            .expect("R18 was recorded before the mutation was attempted");
        let projection = projected(&bench.store, &merged).expect("R18 is durable");
        assert_eq!(
            projection.keys().collect::<Vec<_>>(),
            [Path::new("one.txt")],
            "R18 exists independently of whether the mutation resolved"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// `EXDEV`, as the seam states it.
    const EXDEV: i32 = 18;
    /// `ENOTEMPTY`, likewise.
    const ENOTEMPTY: i32 = 39;

    /// What a scripted seam does to a rename once it has performed it.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum After {
        /// Rewrite what landed, as an outside writer would.
        Rewrite,
        /// Set the execute bit on what landed.
        MakeExecutable,
        /// Put a file back at the name the rename vacated.
        Refill,
        /// Remove what landed, so the very next proof finds nothing.
        Vanish,
    }

    /// A rename/unlink seam that can be told exactly where to fail, whether to
    /// let a concurrent writer take a rollback path back, what to do to a node
    /// once it has landed, and whether to refuse removals.
    ///
    /// None of it is reachable through permissions: every rename a displacing
    /// publication performs is inside one directory on one filesystem, which is
    /// the whole point of staging beside the destination. So the arms that
    /// describe what happens when one of them fails anyway are exercised by
    /// substitution.
    struct Scripted {
        seen: std::cell::Cell<usize>,
        stop_at: Option<usize>,
        after: Option<(usize, After)>,
        errno: i32,
        occupy_on_stop: bool,
        occupy_restores: std::cell::Cell<bool>,
        refuse_removals: std::cell::Cell<bool>,
        /// Refuses only the removal of directories, which is what an unwind of
        /// created destination ancestors is made of — while leaving a
        /// rollback's own removal of the leaves it placed alone.
        refuse_directory_removals: std::cell::Cell<bool>,
        /// Before performing rename `index`, replace whatever displaced
        /// staging node stands in the destination — the settlement window's
        /// concurrent writer.
        tamper_displaced_before: std::cell::Cell<Option<usize>>,
        swap_at: std::cell::Cell<Option<(PathBuf, PathBuf)>>,
        swap_before_displace: std::cell::Cell<Option<usize>>,
        /// Reports every atomic exchange as unavailable, so the fallback half
        /// of the acquire protocol can be driven on a filesystem that has the
        /// operation. A `RENAME_EXCHANGE` a test cannot take away is a fallback
        /// path nothing ever runs.
        without_exchange: bool,
        /// Replaces this attempt's own placeholder just before it is cleared —
        /// the one window the acquire protocol cannot make atomic.
        swap_before_vacating: std::cell::Cell<bool>,
        /// A scripted outside write held over until the destination name it
        /// acts on has actually been freed. A displacement frees that name at
        /// its end rather than at its move, so a writer scripted to put
        /// something back there has to arrive then.
        held_over: std::cell::Cell<Option<After>>,
        /// How many exchanges are left before the operation reports itself
        /// absent — a filesystem that loses its exchange between an acquire and
        /// the restore that relies on it, which is the one way that reliance
        /// can be put to the test.
        exchanges_left: std::cell::Cell<Option<usize>>,
        /// Replaces whatever stands at the *source* of the move numbered here,
        /// immediately before that move runs.
        ///
        /// Named by move number and by the name the move itself addresses, so
        /// there is nothing for it to pick wrongly. Its predecessor searched
        /// the directory for an entry whose spelling looked displaced, which
        /// stopped being a single entry the moment the acquire protocol staged
        /// an already-staged node — and a seam that can select either of two
        /// entries is a race written into the test rather than into the code.
        replaced_before: std::cell::Cell<Option<usize>>,
        /// A directory this attempt created, removed and remade by somebody
        /// else before the next move — a different object standing at the same
        /// name, empty and therefore removable, which is the whole of the
        /// danger a directory with no identity proof was in.
        recreated_at: std::cell::Cell<Option<PathBuf>>,
    }

    impl Scripted {
        fn new() -> Self {
            Self {
                seen: std::cell::Cell::new(0),
                stop_at: None,
                after: None,
                errno: ENOTEMPTY,
                occupy_on_stop: false,
                occupy_restores: std::cell::Cell::new(false),
                refuse_removals: std::cell::Cell::new(false),
                refuse_directory_removals: std::cell::Cell::new(false),
                tamper_displaced_before: std::cell::Cell::new(None),
                swap_at: std::cell::Cell::new(None),
                swap_before_displace: std::cell::Cell::new(None),
                without_exchange: false,
                swap_before_vacating: std::cell::Cell::new(false),
                held_over: std::cell::Cell::new(None),
                recreated_at: std::cell::Cell::new(None),
                replaced_before: std::cell::Cell::new(None),
                exchanges_left: std::cell::Cell::new(None),
            }
        }

        /// Whether the script stops the move numbered `index`, and the
        /// bookkeeping that goes with stopping it.
        fn stops(&self, index: usize) -> bool {
            if self.stop_at != Some(index) {
                return false;
            }
            if self.occupy_on_stop {
                self.occupy_restores.set(true);
            }
            true
        }

        /// Takes this move's turn in the script and runs whatever the script
        /// stages before a move of that number.
        ///
        /// Shared by both primitives that move a name, so a script written in
        /// move numbers means the same thing whichever one the protocol
        /// reaches for.
        fn claim(&self, directory: &Directory, source: &OsStr) -> usize {
            let index = self.seen.get();
            self.seen.set(index + 1);
            if self.replaced_before.get() == Some(index) {
                self.replaced_before.set(None);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.remove(source, false);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.create_file(source, b"a stranger's node\n", 0o644);
            }
            if self.tamper_displaced_before.get() == Some(index) {
                self.tamper_displaced_before.set(None);
                let displaced = directory.entry_names().ok().and_then(|names| {
                    names
                        .into_iter()
                        .find(|name| name.to_string_lossy().contains(".displaced."))
                });
                if let Some(name) = displaced {
                    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                    let _ = directory.remove(&name, false);
                    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                    let _ = directory.create_file(&name, b"a stranger's node\n", 0o644);
                }
            }
            if let Some(path) = self.recreated_at.take() {
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = fs::remove_dir_all(&path);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = fs::create_dir(&path);
            }
            if let Some((path, elsewhere)) = self.swap_at.take() {
                // A component the walk already descended, renamed away and
                // replaced by a link to somewhere else entirely. The directory
                // itself is still there under its new name — and still the one
                // the apply is holding open, which is what the assertions are
                // about.
                let moved = path.with_extension("moved");
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = fs::rename(&path, &moved);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = std::os::unix::fs::symlink(&elsewhere, &path);
            }
            index
        }

        /// The same script on a filesystem with no atomic exchange.
        fn without_exchange(self) -> Self {
            Self {
                without_exchange: true,
                ..self
            }
        }

        fn stopping_at(index: usize) -> Self {
            Self {
                stop_at: Some(index),
                ..Self::new()
            }
        }

        /// A seam that refuses the very first rename, so the apply cannot
        /// begin at all — which is what makes "`R18` is durable before the
        /// destination is mutated" something a test can state rather than
        /// assert about an ordering it cannot see. `EXDEV` is the refusal,
        /// because a cross-device rename is exactly what staging beside the
        /// destination exists to make impossible.
        fn refusing_every_rename() -> Self {
            Self {
                stop_at: Some(0),
                errno: EXDEV,
                ..Self::new()
            }
        }

        fn after(index: usize, what: After) -> Self {
            Self {
                after: Some((index, what)),
                ..Self::new()
            }
        }

        /// Stops at `index` and, from then on, has a concurrent writer take
        /// every rollback path back just before the restore reaches it.
        fn stopping_with_occupied_rollback(index: usize) -> Self {
            Self {
                stop_at: Some(index),
                occupy_on_stop: true,
                ..Self::new()
            }
        }

        fn swapping_before_displace(index: usize) -> Self {
            Self {
                swap_before_displace: std::cell::Cell::new(Some(index)),
                ..Self::new()
            }
        }
    }

    impl Mutations for Scripted {
        fn exchange(
            &self,
            directory: &Directory,
            a: &OsStr,
            b: &OsStr,
        ) -> io::Result<giwri_threshold::anchored_walk::Exchanged> {
            let spent = match self.exchanges_left.get() {
                Some(0) => true,
                Some(left) => {
                    self.exchanges_left.set(Some(left - 1));
                    false
                }
                None => false,
            };
            if self.without_exchange || spent {
                // No bookkeeping: the fallback the caller takes from here does
                // its own move through `rename`, which counts it.
                return Ok(giwri_threshold::anchored_walk::Exchanged::Unsupported);
            }
            // An exchange *is* a move, and every script here is written in
            // moves — so it takes its turn in the same sequence renames do, or
            // a script that stops the third move would stop a different third
            // move depending on which primitive the protocol reached for.
            let index = self.claim(directory, a);
            if self.stops(index) {
                return Err(io::Error::from_raw_os_error(self.errno));
            }
            let done = directory.exchange_within(a, b)?;
            match self.after {
                // A writer that acts on the name being vacated waits until it
                // really is vacated: this attempt's placeholder stands there
                // until the displacement finishes.
                Some((at, After::Refill)) if at == index => {
                    self.held_over.set(Some(After::Refill));
                }
                Some((at, what)) if at == index => outside_writer(directory, a, b, what),
                _ => {}
            }
            Ok(done)
        }

        fn after_displacing(&self, directory: &Directory, name: &OsStr) {
            if let Some(what) = self.held_over.take() {
                outside_writer(directory, name, name, what);
            }
        }

        fn before_vacating(&self, directory: &Directory, name: &OsStr) {
            if self.swap_before_vacating.take() {
                // A directory, so the replacement differs from this attempt's
                // placeholder by kind and not only by inode: an inode the
                // kernel hands straight back within one clock tick would
                // otherwise make the swap invisible now and then.
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.remove(name, false);
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.create_directory(name);
            }
        }

        fn before_displace(&self, directory: &Directory, name: &OsStr) {
            if self.swap_before_displace.get() == Some(self.seen.get()) {
                self.swap_before_displace.set(None);
                outside_writer(directory, name, name, After::Rewrite);
            }
        }

        fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> io::Result<()> {
            let index = self.claim(directory, from);
            if self.stops(index) {
                return Err(io::Error::from_raw_os_error(self.errno));
            }
            if self.occupy_restores.get() {
                // The concurrent writer: the rollback path is taken back
                // between the failure and the restore, and the exclusive
                // rename below is what refuses to write over it.
                #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
                let _ = directory.create_file(to, b"a racer's own file\n", 0o644);
            }
            directory.rename_within(from, to)?;
            match self.after {
                Some((at, what)) if at == index => outside_writer(directory, from, to, what),
                _ => {}
            }
            Ok(())
        }

        fn remove(
            &self,
            directory: &Directory,
            name: &OsStr,
            is_directory: bool,
        ) -> io::Result<()> {
            if self.refuse_removals.get() || (is_directory && self.refuse_directory_removals.get())
            {
                return Err(io::Error::from_raw_os_error(ENOTEMPTY));
            }
            directory.remove(name, is_directory)
        }
    }

    /// What somebody who is not GIWRI does to a node the attempt just placed,
    /// or to the name it just vacated.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    fn outside_writer(directory: &Directory, from: &OsStr, to: &OsStr, what: After) {
        match what {
            After::Rewrite => {
                let _ = directory.remove(to, false);
                let _ = directory.create_file(to, b"tampered with\n", 0o644);
            }
            After::Vanish => {
                let _ = directory.remove(to, false);
            }
            After::MakeExecutable => {
                // This whole function is the outside writer, and an outside
                // writer's own failures are its own business: every assertion
                // that follows describes what the destination holds rather than
                // what this managed to do to it.
                #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
                let (bytes, _) = directory.read_file(to).unwrap_or_default();
                let _ = directory.remove(to, false);
                let _ = directory.create_file(to, &bytes, 0o755);
            }
            After::Refill => {
                let _ = directory.create_file(from, b"put back by somebody else\n", 0o644);
            }
        }
    }

    /// A rollback path a concurrent writer has taken back is never written
    /// over. The attempt terminalizes ambiguous naming it, and the displaced
    /// node stays intact beside it under its staging name.
    #[test]
    fn a_rollback_path_taken_back_by_a_racer_is_named_rather_than_overwritten() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a.txt", Laid::File(b"target\n")),
                ("b.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("a.txt", Laid::File(b"before\n")),
                ("b.txt", Laid::File(b"before\n")),
            ],
        );

        // Renames 0 and 1 replace `a.txt`; rename 2 displaces `b.txt` and is
        // where the apply stops.
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::stopping_with_occupied_rollback(2),
            )
            .expect("an unestablishable rollback is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous");
        assert_eq!(
            reported.displaced(),
            [destination.join("a.txt")],
            "the path whose prior node could not be put back is named"
        );
        let seams_own = reported
            .refusal()
            .is_some_and(|refusal| refusal.message().contains("Directory not empty"));
        assert!(
            seams_own,
            "the refusal that stopped it is the seam's own: {reported:?}"
        );
        assert!(
            reported.created().is_empty()
                && reported.replaced().is_empty()
                && reported.removed().is_empty(),
            "a rolled-back attempt claims no progress"
        );

        // The displaced node is intact beside its path, and nothing removed it.
        let held = contents(&destination);
        let displaced: Vec<_> = held
            .iter()
            .filter(|(path, _)| path.to_string_lossy().contains(".giwri-publish."))
            .collect();
        assert_eq!(
            displaced.len(),
            1,
            "exactly one node stayed aside: {held:?}"
        );
        assert_eq!(displaced[0].1.2, b"before\n", "and it holds what it held");
        assert_eq!(
            safe_publish_disposition(outcome.outcome()),
            Disposition::PublishAmbiguous
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The managed projection is re-observed after the apply, so a node
    /// something else changed between the rename and the verification is caught
    /// rather than reported as published (§15 property 5).
    #[test]
    fn a_node_changed_after_it_landed_is_caught_by_the_post_apply_verification() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"intended\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

        // Rename 0 displaces, rename 1 places — and the tamper follows it.
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::after(1, After::Rewrite),
            )
            .expect("a failed verification is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous");
        let named = reported.refusal().is_some_and(|refusal| {
            refusal.path() == destination.join("one.txt")
                && refusal.message().contains("is there and a file holding")
        });
        assert!(
            named,
            "the verification names the path and what disagreed: {reported:?}"
        );
        assert!(
            reported.displaced().is_empty(),
            "the apply established; it is the projection that does not hold"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A component swapped for a symbolic link after the apply descended it
    /// cannot redirect anything: every write goes through the held descriptor,
    /// so what the link names is untouched and the node that was descended is
    /// the node that receives the transition.
    #[test]
    fn a_component_swapped_after_descent_cannot_redirect_a_replacement() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("dir/one.txt", Laid::File(b"target\n")),
                ("dir/two.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("dir/one.txt", Laid::File(b"before\n")),
                ("dir/two.txt", Laid::File(b"before\n")),
            ],
        );
        let outside = bench.workspace.path().join("elsewhere");
        fs::create_dir(&outside).expect("the outside directory");
        fs::write(outside.join("one.txt"), b"untouched\n").expect("the outside file");

        let scripted = Scripted::new();
        scripted
            .swap_at
            .set(Some((destination.join("dir"), outside.clone())));
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("the attempt completes");

        // Two statements, and both matter. The apply wrote through the
        // descriptor it was holding, so the link's target received nothing;
        // and the verification then re-observed the managed projection and
        // found that `dir` is no longer the directory that was published into,
        // which is exactly what §15's fifth property is for.
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous");
        let named = reported.refusal().is_some_and(|refusal| {
            refusal.path() == destination.join("dir")
                && refusal.message().contains("a symbolic link holding")
                && refusal.message().contains("a directory was intended")
        });
        assert!(named, "the verification names what it found: {reported:?}");
        assert!(
            fs::symlink_metadata(destination.join("dir"))
                .expect("the swapped node")
                .is_symlink(),
            "the swap really happened"
        );
        assert_eq!(
            fs::read(outside.join("one.txt")).unwrap(),
            b"untouched\n",
            "and the link's target received nothing at all"
        );
        assert!(
            !outside.join("two.txt").exists(),
            "nothing was written through the link"
        );
        assert_eq!(
            fs::read(destination.join("dir.moved/two.txt")).unwrap(),
            b"target\n",
            "the transition landed in the directory the apply was holding open"
        );
    }

    /// The destination is acquired from the parent the pre-flight is already
    /// holding, so a concurrent swap of its own name for a symbolic link is
    /// refused rather than followed.
    ///
    /// This is the window the transition used to leave open: it inspected the
    /// destination through the descent and then, after preserving and creating,
    /// reopened the *pathname* to get the directory to mutate. A rename and a
    /// link in between made those two different directories, and the second one
    /// is the one that got the transition. Nothing here resolves the name a
    /// second time, so the swap can only be refused.
    #[test]
    fn a_destination_swapped_for_a_link_after_the_preflight_is_refused_not_followed() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let destination = workspace.path().join("out");
        fs::create_dir(&destination).expect("the fixture destination");
        let elsewhere = workspace.path().join("elsewhere");
        fs::create_dir(&elsewhere).expect("the fixture directory");
        fs::write(elsewhere.join("theirs.txt"), b"untouched\n").expect("the fixture file");

        let Approach {
            anchor,
            steps,
            chain,
        } = approach(&destination, &[]).expect("the chain resolves");
        let (mut descent, collisions) =
            preflight(&anchor, &steps).expect("the pre-flight completes");
        assert!(
            collisions.is_empty(),
            "an empty directory collides with nothing"
        );

        // The swap, exactly where the old reopening would have met it.
        fs::rename(&destination, workspace.path().join("moved")).expect("the swap moves it");
        std::os::unix::fs::symlink(&elsewhere, &destination).expect("the swap links it");

        let refused = acquire(
            &anchor,
            &steps,
            &mut descent.open,
            chain.checked_sub(1),
            &destination,
        )
        .expect_err("a link is not the directory the pre-flight inspected");
        assert_eq!(failure(&refused), "destination");
        assert_eq!(
            fs::read_dir(&elsewhere).expect("reads").count(),
            1,
            "nothing was resolved through the link"
        );
    }

    /// And the same law once the transition is running: the destination root
    /// swapped for a link to somewhere else cannot redirect a single write,
    /// because every one of them goes through the descriptor the descent
    /// acquired rather than through the name.
    #[test]
    fn a_destination_root_swapped_mid_apply_cannot_redirect_the_transition() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("one.txt", Laid::File(b"target\n")),
                ("two.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("one.txt", Laid::File(b"before\n")),
                ("two.txt", Laid::File(b"before\n")),
            ],
        );
        let outside = bench.workspace.path().join("elsewhere");
        fs::create_dir(&outside).expect("the outside directory");

        let scripted = Scripted::new();
        scripted
            .swap_at
            .set(Some((destination.clone(), outside.clone())));
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("the attempt completes");

        assert!(
            fs::symlink_metadata(&destination)
                .expect("the swapped node")
                .is_symlink(),
            "the swap really happened"
        );
        assert_eq!(
            fs::read_dir(&outside).expect("reads").count(),
            0,
            "the link's target received nothing at all"
        );
        assert_eq!(outcome.outcome().keyword(), "applied");
        assert_eq!(
            fs::read(bench.workspace.path().join("out.moved/one.txt")).unwrap(),
            b"target\n",
            "the transition landed in the directory the descent was holding open"
        );
    }

    /// A directory the intended state turns into a leaf is emptied of what the
    /// transition removes before the leaf replaces it.
    ///
    /// Both displacing modes can ask for this, and both used to fail it: the
    /// intended state is keyed by path, so the leaf was placed at `a` first and
    /// the removal of `a/inner` then had to descend through a file. The kernel
    /// answers that with ENOTDIR, and a perfectly valid transition rolled back.
    #[test]
    fn a_directory_that_becomes_a_leaf_is_emptied_before_it_is_replaced() {
        for leaf in [Laid::File(b"a leaf now\n"), Laid::Link("elsewhere")] {
            let bench = Bench::new();
            let base = tree_of(&bench.store, &[("a/inner.txt", Laid::File(b"before\n"))]);
            let target = tree_of(&bench.store, &[("a", leaf)]);

            for (mode, applied) in [
                (
                    PublicationMode::Force,
                    bench.destination("forced", &[("a/inner.txt", Laid::File(b"before\n"))]),
                ),
                (
                    PublicationMode::Merge,
                    bench.destination("merged", &[("a/inner.txt", Laid::File(b"before\n"))]),
                ),
            ] {
                let outcome = bench
                    .through(mode, &target, Some(&base), &applied, &HostMutations)
                    .expect("the attempt completes");
                let reported = outcome.outcome();
                assert_eq!(
                    reported.keyword(),
                    "applied",
                    "{mode} of a directory into a leaf: {reported:?}"
                );
                let held: Vec<(String, NodeState)> = state(&applied)
                    .into_iter()
                    .map(|(path, (kind, _, _))| (path, kind))
                    .collect();
                assert_eq!(
                    held,
                    [(
                        "a".to_owned(),
                        match leaf {
                            Laid::Link(_) => NodeState::Symlink,
                            _ => NodeState::File,
                        }
                    )],
                    "{mode} left the destination holding exactly the leaf and nothing beneath it"
                );
                assert!(verify(&bench.store, &bench.registry).is_clean());
            }
        }
    }

    /// Staging left under a *child* of the destination is reported at the path
    /// it actually stands at.
    ///
    /// Staging is always beside the node it replaces, so a settlement refused
    /// deep in a tree strands its occupant deep in that tree. Listing only the
    /// destination's immediate names made whether an operator was told about
    /// stranded state a function of how far down it happened to be.
    #[test]
    fn nested_staging_residue_is_reported_at_the_path_it_stands_at() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("deep/one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination(
            "out",
            &[
                ("deep/one.txt", Laid::File(b"before\n")),
                (
                    "deep/.giwri-publish.1.0.displaced.stranded",
                    Laid::File(b"left behind\n"),
                ),
            ],
        );

        let outcome = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "applied", "{reported:?}");
        assert!(
            reported
                .residue()
                .contains(&destination.join("deep/.giwri-publish.1.0.displaced.stranded")),
            "the nested occupant is named where it stands"
        );
        assert!(
            destination
                .join("deep/.giwri-publish.1.0.displaced.stranded")
                .exists(),
            "and it is reported rather than removed"
        );
    }

    /// A settlement removal the host refuses leaves a node under a staging name,
    /// and the outcome says so.
    ///
    /// The intended state is established either way, which is why this is not a
    /// failure of the transition. But it is not silence either: the staging node
    /// is this attempt's own, and an applied outcome that named no residue would
    /// leave the operator unable to find the one occupant GIWRI is answerable
    /// for.
    #[test]
    fn a_settlement_removal_the_host_refuses_is_reported_as_this_attempts_residue() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

        // Renames 0 and 1 displace and place `one.txt`; every removal after
        // that — which is settlement's whole work — is refused.
        let scripted = Scripted::new();
        scripted.refuse_removals.set(true);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("the attempt completes");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "applied", "{reported:?}");
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"target\n",
            "everything the caller asked for is true at the destination"
        );
        let stranded = reported
            .residue()
            .iter()
            .filter(|path| path.to_string_lossy().contains(".displaced."))
            .count();
        assert_eq!(
            stranded, 1,
            "the staging this settlement could not clear is named"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A settlement that produces both answers at once reports both.
    ///
    /// Settlement can refuse a displaced node for two unrelated reasons in one
    /// pass: one node was replaced under it, which is unresolved, and another's
    /// removal was refused by the host, which is residue standing under a
    /// staging name. The unresolved answer is what stops the attempt, and an
    /// ambiguous outcome that carried only that would drop the staging path
    /// altogether — leaving the operator a refusal to read and no name for the
    /// occupant GIWRI is answerable for.
    #[test]
    fn a_settlement_that_refuses_one_node_and_strands_another_reports_both() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("one.txt", Laid::File(b"target one\n")),
                ("two.txt", Laid::File(b"target two\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("one.txt", Laid::File(b"before one\n")),
                ("two.txt", Laid::File(b"before two\n")),
            ],
        );

        // Moves 0-3 displace and place the two leaves. Settlement then takes
        // each displaced node aside in turn: move 4 is `two.txt`'s, whose
        // removal the script refuses, and move 6 is `one.txt`'s, whose staging
        // node a stranger replaces just before it is taken.
        let scripted = Scripted::new();
        scripted.refuse_removals.set(true);
        scripted.replaced_before.set(Some(6));

        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("the attempt completes");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let refusal = reported.refusal().expect("an ambiguous outcome says why");
        assert!(
            refusal.message().contains("replaced after it was proved"),
            "the substituted node is what stopped it: {refusal:?}"
        );
        let stranded: Vec<_> = reported
            .displaced()
            .iter()
            .filter(|path| path.to_string_lossy().contains(".displaced."))
            .collect();
        let displaced = reported.displaced();
        assert_eq!(
            stranded.len(),
            1,
            "and the staging this settlement could not clear is named beside it: {displaced:?}"
        );
        assert!(
            stranded[0].exists(),
            "the named occupant really stands where it is reported"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A node this attempt placed, chmod-ed by somebody else before the
    /// rollback reaches it, is that somebody's node now.
    ///
    /// The ownership proof is the value *and* the access state §2.4 gives GIWRI
    /// authority over. Proving by content alone would have this rollback delete
    /// a file whose bytes happen to match and whose mode nobody here chose.
    #[test]
    fn a_placed_node_whose_mode_changed_is_left_rather_than_removed() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a.txt", Laid::File(b"target\n")),
                ("b.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);

        // Rename 0 displaces `a.txt` and rename 1 places this attempt's own
        // node there — which a racer then makes executable. Rename 2, for
        // `b.txt`, is where the apply stops and the rollback begins.
        let scripted = Scripted {
            stop_at: Some(2),
            after: Some((1, After::MakeExecutable)),
            ..Scripted::new()
        };
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unestablishable rollback is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        assert!(
            reported
                .unresolved()
                .iter()
                .any(|refusal| { refusal.message().contains("replaced before rollback") }),
            "the rollback names the node it would not remove: {reported:?}"
        );
        assert_eq!(
            fs::metadata(destination.join("a.txt"))
                .expect("reads")
                .permissions()
                .mode()
                & 0o777,
            0o755,
            "and the racer's node is still standing exactly as they left it"
        );
    }

    /// Ancestors created to reach an absent destination are removed again when
    /// the apply rolls back.
    ///
    /// "Reverted" says the destination is exactly as the attempt found it, and
    /// it was found not existing at all. Empty directories standing where there
    /// were none is the same false claim of restoration this module refuses
    /// everywhere else.
    #[test]
    fn ancestors_created_to_reach_an_absent_destination_are_unwound_on_a_rollback() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.workspace.path().join("absent/deep/out");

        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::refusing_every_rename(),
            )
            .expect("a rolled-back attempt is still an outcome");
        assert_eq!(outcome.outcome().keyword(), "reverted");
        assert!(
            !bench.workspace.path().join("absent").exists(),
            "the chain this attempt created to reach a destination it never wrote to is gone"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// An ancestor this attempt created and cannot remove again makes the
    /// "nothing happened" claim false, and the outcome says so instead.
    ///
    /// Reverted means the destination is exactly as it was found. Where the
    /// unwind is refused it is not, so the honest reading is the ambiguous one
    /// — with the directories named, so an operator knows which are the
    /// attempt's rather than theirs.
    #[test]
    fn an_ancestor_that_cannot_be_unwound_is_named_rather_than_claimed_restored() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.workspace.path().join("absent/deep/out");

        // The first rename is refused, so the apply rolls back — and every
        // removal, the unwind's included, is refused too.
        let scripted = Scripted::refusing_every_rename();
        scripted.refuse_directory_removals.set(true);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unestablishable unwind is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let named = reported
            .refusal()
            .is_some_and(|refusal| refusal.message().contains("could not remove it again"));
        assert!(
            named,
            "the unwind names what it could not clear: {reported:?}"
        );
        assert!(
            destination.exists(),
            "and the directories it could not remove are still there"
        );
    }

    /// Staging-shaped occupants are never ownership proof. They remain for an
    /// operator to inspect, regardless of whether a name happens to contain a
    /// dead process id.
    #[test]
    fn staging_shaped_residue_is_reported_and_never_removed() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let mut dead = std::process::Command::new("true")
            .spawn()
            .expect("the fixture process");
        let gone = dead.id();
        dead.wait().expect("it exits");
        let live = std::process::id();

        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let abandoned = format!(".giwri-publish.{gone}.0.displaced.one.txt");
        let running = format!(".giwri-publish.{live}.0.displaced.one.txt");
        let unowned = ".giwri-publish.not-a-process.displaced.one.txt";
        for name in [abandoned.as_str(), running.as_str(), unowned] {
            fs::write(destination.join(name), b"residue\n").expect("the fixture residue");
        }

        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        let swept: Vec<_> = applied
            .outcome()
            .collisions()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(swept.is_empty(), "a sweep is not a collision");
        let mut reported: Vec<_> = applied
            .outcome()
            .residue()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        reported.sort_unstable();
        let mut expected = vec![abandoned.clone(), running.clone(), unowned.to_owned()];
        expected.sort_unstable();
        assert_eq!(
            reported, expected,
            "every staging-shaped occupant is reported, and none is removed"
        );
        for name in [&abandoned, &running, &unowned.to_owned()] {
            assert!(
                destination.join(name).exists(),
                "the unproven occupant remains: {name}"
            );
        }
    }

    /// Force with a base is convergent — applying it twice reaches the same
    /// destination — and publishing the preserved pre-state back restores the
    /// destination's content and executable bits. Trees record no more than
    /// that, so the claim is scoped to exactly what a tree can say.
    #[test]
    fn force_converges_and_the_preserved_pre_state_restores_content_and_execute_bits() {
        let bench = Bench::new();
        let base = tree_of(
            &bench.store,
            &[
                ("kept.sh", Laid::Executable(b"#!/bin/sh\nold\n")),
                ("retired.txt", Laid::File(b"retired\n")),
            ],
        );
        let target = tree_of(
            &bench.store,
            &[("kept.sh", Laid::Executable(b"#!/bin/sh\nnew\n"))],
        );
        let destination = bench.destination(
            "out",
            &[
                ("kept.sh", Laid::Executable(b"#!/bin/sh\nold\n")),
                ("retired.txt", Laid::File(b"retired\n")),
            ],
        );

        let first = bench
            .force(&target, Some(&base), &destination)
            .expect("the attempt completes");
        let pre_state = first
            .record()
            .preserved_pre_state()
            .expect("the prior state is recorded");
        let after = state(&destination);

        let again = bench
            .force(&target, Some(&base), &destination)
            .expect("the attempt completes");
        let repeated = again.outcome();
        assert_eq!(repeated.keyword(), "applied");
        assert_eq!(
            state(&destination),
            after,
            "force with a base converges: applying it twice reaches one state"
        );
        assert!(
            repeated.replaced().is_empty() && repeated.removed().is_empty(),
            "and the second application has nothing left to do: {repeated:?}"
        );

        // The forced choice, undone.
        let restored = bench
            .force(&pre_state, Some(&target), &destination)
            .expect("the attempt completes");
        assert_eq!(restored.outcome().keyword(), "applied");
        assert_eq!(
            fs::read(destination.join("kept.sh")).unwrap(),
            b"#!/bin/sh\nold\n"
        );
        assert_eq!(
            fs::read(destination.join("retired.txt")).unwrap(),
            b"retired\n",
            "and the deleted managed path is back"
        );
        assert!(
            fs::metadata(destination.join("kept.sh")).unwrap().mode() & 0o100 != 0,
            "the executable bit a tree records is restored with the content"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The two displacing modes' recorded bodies, pinned. The safe-mode pins
    /// above are untouched: both new members are optional and a mode that has
    /// nothing to say with them writes neither, so an existing body cannot move.
    #[test]
    fn a_displacing_attempt_body_is_pinned_to_exactly_these_bytes() {
        let bench = Bench::new();
        let base = tree_of(&bench.store, &[("only.txt", Laid::File(b"base\n"))]);
        let target = tree_of(&bench.store, &[("only.txt", Laid::File(b"target\n"))]);
        let envelope = concat!(
            r#""authority":{"invocation":{"cause":"direct","interface":"cli"},"#,
            r#""principal":{"assurance":"asserted","principal":{"kind":"unknown"},"#,
            r#""selection_source":"unknown"},"#,
            r#""project":"01920000-0000-7000-8000-000000000001","#,
            r#""timestamp":{"clock":"synchronized","utc_ms":1724700000000}}"#
        );

        let forced = bench.destination("forced", &[("only.txt", Laid::File(b"local\n"))]);
        let applied = bench
            .force(&target, None, &forced)
            .expect("the attempt completes");
        assert_eq!(
            encoded(applied.record()),
            format!(
                concat!(
                    "{{{envelope},",
                    r#""destination":{{"pre_state":"directory","root":"{forced}"}},"#,
                    r#""id":"{id}","mode":"force","#,
                    r#""outcome":{{"created":[],"kind":"applied","removed":[],"#,
                    r#""replaced":["{forced}/only.txt"],"residue":[]}},"#,
                    r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
                ),
                envelope = envelope,
                forced = forced.display(),
                id = applied.record().id(),
                preserved = applied.record().preserved_pre_state().expect("preserved"),
                target = target,
            )
        );

        let conflicting = bench.destination("conflicting", &[("only.txt", Laid::File(b"local\n"))]);
        let conflicted = bench
            .merge(&target, &base, &conflicting)
            .expect("a conflict is an outcome");
        assert_eq!(
            encoded(conflicted.record()),
            format!(
                concat!(
                    "{{{envelope},",
                    r#""destination":{{"pre_state":"directory","root":"{conflicting}"}},"#,
                    r#""id":"{id}","mode":"merge","#,
                    r#""outcome":{{"conflicts":[{{"base":"file","destination":"file","#,
                    r#""path":"only.txt","target":"file"}}],"kind":"merge_conflicted"}},"#,
                    r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
                ),
                envelope = envelope,
                conflicting = conflicting.display(),
                id = conflicted.record().id(),
                preserved = conflicted
                    .record()
                    .preserved_pre_state()
                    .expect("preserved"),
                target = target,
            )
        );

        let resolvable = bench.destination("resolvable", &[("only.txt", Laid::File(b"base\n"))]);
        let merged = bench
            .merge(&target, &base, &resolvable)
            .expect("the attempt completes");
        assert_eq!(
            encoded(merged.record()),
            format!(
                concat!(
                    "{{{envelope},",
                    r#""destination":{{"pre_state":"directory","root":"{resolvable}"}},"#,
                    r#""id":"{id}","merged_result":"{merged_tree}","mode":"merge","#,
                    r#""outcome":{{"created":[],"kind":"applied","removed":[],"#,
                    r#""replaced":["{resolvable}/only.txt"],"residue":[]}},"#,
                    r#""preserved_pre_state":"{preserved}","schema":1,"source":"{target}"}}"#
                ),
                envelope = envelope,
                resolvable = resolvable.display(),
                id = merged.record().id(),
                merged_tree = merged.record().merged_result().expect("R18"),
                preserved = merged.record().preserved_pre_state().expect("preserved"),
                target = target,
            )
        );

        assert_eq!(applied.record().mode(), PublicationMode::Force);
        assert_eq!(merged.record().mode(), PublicationMode::Merge);
        assert_eq!(PublicationMode::Force.to_string(), "force");
        assert_eq!(PublicationMode::Merge.to_string(), "merge");
        assert!(PublicationMode::Force.displaces() && PublicationMode::Merge.displaces());
        assert!(!PublicationMode::Safe.displaces());
        assert_eq!(PublicationMode::of_keyword("reckless"), None);
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// Every path-bearing member of a recorded attempt gets its bytes back.
    ///
    /// A destination is external mutable state and a Unix name in it is a byte
    /// string, so the durable evidence of which paths a crossing touched has to
    /// be reversible or it is not evidence. This exercises every member that
    /// names one: the destination root, a collision, a refusal, a merge
    /// conflict, and the four path lists an applied transition carries — with a
    /// name no encoding can read as text, so a lossy spelling anywhere among
    /// them fails here rather than in somebody's recovery.
    #[test]
    fn every_recorded_path_member_gets_its_bytes_back() {
        let raw = |suffix: &[u8]| {
            let mut bytes = b"out/\xff\xfe".to_vec();
            bytes.extend_from_slice(suffix);
            PathBuf::from(std::ffi::OsString::from_vec(bytes))
        };
        let refusal = || Refusal {
            path: raw(b"refused"),
            message: "refused".to_owned(),
        };
        for outcome in [
            PublishAttemptOutcome::RefusedCollision {
                collisions: vec![Collision {
                    path: raw(b"collided"),
                    found: NodeState::File,
                    needed: NodeState::Directory,
                }],
            },
            PublishAttemptOutcome::Partial {
                created: vec![raw(b"created")],
                refusal: refusal(),
            },
            PublishAttemptOutcome::MergeConflicted {
                conflicts: vec![MergeConflict::restored(
                    raw(b"conflicted"),
                    NodeState::File,
                    NodeState::Directory,
                    NodeState::Symlink,
                )],
            },
            PublishAttemptOutcome::Applied {
                created: vec![raw(b"created")],
                replaced: vec![raw(b"replaced")],
                removed: vec![raw(b"removed")],
                residue: vec![raw(b"residue")],
            },
            PublishAttemptOutcome::Ambiguous {
                refusal: refusal(),
                unresolved: vec![refusal()],
                displaced: vec![raw(b"displaced")],
            },
        ] {
            let shape = outcome.keyword();
            let record = PublishAttempt {
                attempt: PublishAttemptId::generate(),
                source: ContentDigest::compute(DigestDomain::Tree, b"source"),
                destination: DestinationEvidence {
                    root: raw(b""),
                    pre_state: NodeState::Directory,
                },
                mode: PublicationMode::Force,
                outcome,
                authority: authority(),
                preserved_pre_state: None,
                merged_result: None,
            };
            let bytes = record.to_canonical_bytes().expect("encodes");
            assert_eq!(
                PublishAttempt::decode(&bytes).expect("decodes"),
                record,
                "the round trip is byte-exact for {shape}"
            );
        }
    }

    /// Every displacing outcome shape survives the round trip, and every one of
    /// them maps to exactly one disposition. The mapping is exhaustive over the
    /// whole vocabulary, which is what makes a future variant fail to compile
    /// rather than inherit a meaning written for something else.
    #[test]
    fn every_displacing_outcome_round_trips_and_maps_to_one_disposition() {
        let refusal = || Refusal {
            path: PathBuf::from("out/one"),
            message: "refused".to_owned(),
        };
        let rows = [
            (
                PublishAttemptOutcome::Applied {
                    created: vec![PathBuf::from("out/new")],
                    replaced: vec![PathBuf::from("out/old")],
                    removed: vec![PathBuf::from("out/gone")],
                    residue: vec![PathBuf::from("out/.giwri-publish.1.0.displaced.x")],
                },
                Disposition::ContractFailed,
                true,
            ),
            (
                PublishAttemptOutcome::Applied {
                    created: Vec::new(),
                    replaced: Vec::new(),
                    removed: Vec::new(),
                    residue: Vec::new(),
                },
                Disposition::ContractFailed,
                false,
            ),
            // Residue alone is somebody else's leftover, reported and untouched:
            // an apply carrying nothing else mutated nothing.
            (
                PublishAttemptOutcome::Applied {
                    created: Vec::new(),
                    replaced: Vec::new(),
                    removed: Vec::new(),
                    residue: vec![PathBuf::from("out/.giwri-publish.1.0.displaced.x")],
                },
                Disposition::ContractFailed,
                false,
            ),
            (
                PublishAttemptOutcome::MergeConflicted {
                    conflicts: vec![MergeConflict::restored(
                        PathBuf::from("one.txt"),
                        NodeState::File,
                        NodeState::Directory,
                        NodeState::Symlink,
                    )],
                },
                Disposition::ContractFailed,
                false,
            ),
            (
                PublishAttemptOutcome::Reverted { refusal: refusal() },
                Disposition::ContractFailed,
                false,
            ),
            (
                PublishAttemptOutcome::Ambiguous {
                    refusal: refusal(),
                    unresolved: vec![refusal()],
                    displaced: vec![PathBuf::from("out/held")],
                },
                Disposition::PublishAmbiguous,
                true,
            ),
        ];

        let mut seen: Vec<&'static str> = Vec::new();
        for (outcome, expected, mutated) in rows {
            let shape = outcome.keyword();
            assert_eq!(safe_publish_disposition(&outcome), expected, "for {shape}");
            assert_eq!(outcome.mutated(), mutated, "for {shape}");
            let record = PublishAttempt {
                attempt: PublishAttemptId::generate(),
                source: ContentDigest::compute(DigestDomain::Tree, b"source"),
                destination: DestinationEvidence {
                    root: PathBuf::from("out"),
                    pre_state: NodeState::Directory,
                },
                mode: PublicationMode::Force,
                outcome,
                authority: authority(),
                preserved_pre_state: Some(ContentDigest::compute(DigestDomain::Tree, b"before")),
                merged_result: Some(ContentDigest::compute(DigestDomain::Tree, b"merged")),
            };
            let bytes = record.to_canonical_bytes().expect("encodes");
            assert_eq!(
                PublishAttempt::decode(&bytes).expect("decodes"),
                record,
                "the round trip is lossless for {shape}"
            );
            assert!(!record.outcome().to_string().is_empty());
            seen.push(shape);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(
            seen,
            ["ambiguous", "applied", "merge_conflicted", "reverted"],
            "every displacing outcome the vocabulary admits has a row"
        );
    }

    /// A recorded member that names something no build admits is refused
    /// rather than read generously — the two optional digests included.
    #[test]
    fn a_displacing_body_naming_something_unadmitted_is_refused() {
        let refusal = || Refusal {
            path: PathBuf::from("out/one"),
            message: "refused".to_owned(),
        };

        let record = PublishAttempt {
            attempt: PublishAttemptId::generate(),
            source: ContentDigest::compute(DigestDomain::Tree, b"source"),
            destination: DestinationEvidence {
                root: PathBuf::from("out"),
                pre_state: NodeState::Directory,
            },
            mode: PublicationMode::Merge,
            outcome: PublishAttemptOutcome::Reverted { refusal: refusal() },
            authority: authority(),
            preserved_pre_state: Some(ContentDigest::compute(DigestDomain::Tree, b"before")),
            merged_result: None,
        };
        let text = String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8");
        for (from, to) in [
            (r#""kind":"reverted""#, r#""kind":"undone""#),
            (r#""mode":"merge""#, r#""mode":"reckless""#),
        ] {
            let corrupted = text.replace(from, to);
            assert_ne!(corrupted, text, "the case rewrites something: {from}");
            assert!(
                PublishAttempt::decode(corrupted.as_bytes()).is_err(),
                "{to}"
            );
        }
        let unreadable = text.replace(
            &format!(
                r#""preserved_pre_state":"{}""#,
                record.preserved_pre_state().unwrap()
            ),
            r#""preserved_pre_state":"not-a-digest""#,
        );
        assert!(PublishAttempt::decode(unreadable.as_bytes()).is_err());
    }

    /// A displacing publication builds the directories the target needs,
    /// replaces a node of the wrong kind with one, and gives a file the tree
    /// records as executable the executable mode.
    #[test]
    fn a_displacing_publication_makes_the_directories_the_target_needs() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("fresh/inner/run.sh", Laid::Executable(b"#!/bin/sh\n")),
                ("fresh/inner/plain.txt", Laid::File(b"plain\n")),
                ("was-a-file/inside.txt", Laid::File(b"inside\n")),
                ("link", Laid::Link("fresh/inner/plain.txt")),
            ],
        );
        let destination =
            bench.destination("out", &[("was-a-file", Laid::File(b"a file stood here\n"))]);

        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        let outcome = applied.outcome();
        assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
        assert_eq!(
            outcome.replaced(),
            [destination.join("was-a-file")],
            "the node of the wrong kind was replaced, not coexisted with"
        );

        let mode_of = |name: &str| {
            fs::symlink_metadata(destination.join(name))
                .expect("the node")
                .permissions()
                .mode()
                & 0o7777
        };
        assert!(destination.join("fresh/inner").is_dir());
        assert_eq!(
            mode_of("fresh/inner/run.sh"),
            0o755,
            "a fresh node the tree records as executable is created executable"
        );
        assert_eq!(mode_of("fresh/inner/plain.txt"), 0o644);
        assert!(destination.join("was-a-file").is_dir());
        assert_eq!(
            fs::read(destination.join("was-a-file/inside.txt")).unwrap(),
            b"inside\n"
        );
        assert_eq!(
            fs::read_link(destination.join("link")).unwrap(),
            Path::new("fresh/inner/plain.txt")
        );
        // And the file that used to stand there is recoverable.
        let preserved = applied.record().preserved_pre_state().expect("preserved");
        let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
        assert!(before.contains_key(Path::new("was-a-file")));
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A managed directory the target no longer names goes, and everything
    /// beneath it goes with it — after the whole apply established, and never
    /// before the pre-state was preserved.
    #[test]
    fn a_managed_directory_the_target_no_longer_names_is_removed_whole() {
        let bench = Bench::new();
        let base = tree_of(
            &bench.store,
            &[
                ("kept.txt", Laid::File(b"base\n")),
                ("gone/one.txt", Laid::File(b"base\n")),
                ("gone/deeper/two.txt", Laid::File(b"base\n")),
            ],
        );
        let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination(
            "out",
            &[
                ("kept.txt", Laid::File(b"base\n")),
                ("gone/one.txt", Laid::File(b"base\n")),
                ("gone/deeper/two.txt", Laid::File(b"base\n")),
            ],
        );

        let applied = bench
            .force(&target, Some(&base), &destination)
            .expect("the attempt completes");
        let outcome = applied.outcome();
        assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
        let removed: Vec<_> = outcome
            .removed()
            .iter()
            .map(|path| {
                path.strip_prefix(&destination)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            removed,
            ["gone/one.txt", "gone/deeper/two.txt", "gone/deeper", "gone"],
            "children before parents, so nothing is removed out from under something"
        );
        assert!(!destination.join("gone").exists());
        // And it is all still there, immutable, under the recorded pre-state.
        let preserved = applied.record().preserved_pre_state().expect("preserved");
        let before = projected(&bench.store, &preserved).expect("the pre-state reads back");
        assert!(before.contains_key(Path::new("gone/deeper/two.txt")));
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A merged result holds every entry kind the tree vocabulary admits, so
    /// `R18` is built from the whole shape rather than a flat list of files.
    #[test]
    fn a_merged_result_carries_directories_links_and_executable_files() {
        let bench = Bench::new();
        let shape = |run: &'static [u8]| {
            vec![
                ("dir/run.sh", Laid::Executable(run)),
                ("dir/plain.txt", Laid::File(b"plain\n")),
                ("link", Laid::Link("dir/plain.txt")),
            ]
        };
        let base = tree_of(&bench.store, &shape(b"#!/bin/sh\nbase\n"));
        let target = tree_of(&bench.store, &shape(b"#!/bin/sh\ntarget\n"));
        let destination = bench.destination("out", &shape(b"#!/bin/sh\nbase\n"));

        let merged = bench
            .merge(&target, &base, &destination)
            .expect("the attempt completes");
        let outcome = merged.outcome();
        assert_eq!(outcome.keyword(), "applied", "{outcome:?}");
        let result = merged.record().merged_result().expect("R18");
        let projection = projected(&bench.store, &result).expect("R18 is durable");
        let mut kinds: Vec<_> = projection
            .iter()
            .map(|(path, node)| (path.to_string_lossy().into_owned(), node.needed().keyword()))
            .collect();
        kinds.sort_unstable();
        assert_eq!(
            kinds,
            [
                ("dir".to_owned(), "directory"),
                ("dir/plain.txt".to_owned(), "file"),
                ("dir/run.sh".to_owned(), "file"),
                ("link".to_owned(), "symlink"),
            ]
        );
        assert_eq!(
            fs::read(destination.join("dir/run.sh")).unwrap(),
            b"#!/bin/sh\ntarget\n"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// The post-apply verification asks about removals too, and about the one
    /// mode bit a tree records — so a path somebody put back after it was
    /// removed, and a node somebody made executable after it landed, are both
    /// caught rather than reported as published.
    #[test]
    fn the_verification_asks_about_removals_and_about_the_recorded_mode_bit() {
        let bench = Bench::new();
        let base = tree_of(
            &bench.store,
            &[
                ("kept.txt", Laid::File(b"base\n")),
                ("gone.txt", Laid::File(b"base\n")),
            ],
        );
        let target = tree_of(&bench.store, &[("kept.txt", Laid::File(b"target\n"))]);
        let laid = [
            ("kept.txt", Laid::File(&b"base\n"[..])),
            ("gone.txt", Laid::File(b"base\n")),
        ];

        // Renames 0 and 1 replace `kept.txt`; rename 2 renames `gone.txt`
        // aside, and somebody puts a file back at the name it vacated.
        let refilled = bench.destination("refilled", &laid);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                Some(&base),
                &refilled,
                &Scripted::after(2, After::Refill),
            )
            .expect("a failed verification is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let refusal = reported.refusal().expect("the verification named one");
        assert_eq!(refusal.path(), refilled.join("gone.txt"));
        assert!(
            refusal
                .message()
                .contains("it was to be removed and a file is there"),
            "{refusal}"
        );

        // And the same for the executable bit, made after the node landed.
        let flipped = bench.destination("flipped", &laid);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                Some(&base),
                &flipped,
                &Scripted::after(1, After::MakeExecutable),
            )
            .expect("a failed verification is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let refusal = reported.refusal().expect("the verification named one");
        assert!(
            refusal.message().contains("an executable file holding")
                && refusal.message().contains("and a file holding"),
            "the disagreement names the one mode bit a tree records: {refusal}"
        );
        assert!(verify(&bench.store, &bench.registry).is_clean());
    }

    /// A rollback that cannot remove what the attempt placed is as
    /// unestablishable as one that cannot put back what it displaced, and says
    /// so at the path it could not clear.
    #[test]
    fn a_rollback_that_cannot_remove_what_it_placed_is_unestablishable() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a.txt", Laid::File(b"target\n")),
                ("made/b.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);

        // `a.txt` is replaced (renames 0 and 1); `made/b.txt`'s own rename is where
        // the apply stops — and every removal the rollback then attempts is
        // refused, so what the attempt already placed cannot be taken back.
        let scripted = Scripted::stopping_at(2);
        scripted.refuse_removals.set(true);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unestablishable rollback is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        let named = reported.unresolved().iter().any(|refusal| {
            refusal
                .message()
                .contains("placed it and could not remove it")
        });
        assert!(
            named,
            "the rollback names what it could not clear: {reported:?}"
        );
    }

    /// A displaced symbolic link is proved at settlement by its own target
    /// bytes, exactly as a displaced file is proved by its content.
    #[test]
    fn a_displaced_symlink_settles_through_its_target_bytes() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("swap", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("swap", Laid::Link("old-target"))]);
        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        assert_eq!(applied.outcome().keyword(), "applied");
        assert_eq!(fs::read(destination.join("swap")).unwrap(), b"target\n");
        assert!(
            contents(&destination)
                .keys()
                .all(|path| !path.to_string_lossy().contains(".giwri-publish.")),
            "the displaced link was proved and settled away"
        );
    }

    /// Force to a destination that does not exist preserves absence itself:
    /// there is no pre-state tree to record, the evidence says `absent`, and
    /// the transition simply creates the root it was aimed at.
    #[test]
    fn force_to_an_absent_destination_preserves_absence_itself() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.workspace.path().join("fresh");
        let applied = bench
            .force(&target, None, &destination)
            .expect("the attempt completes");
        assert_eq!(applied.outcome().keyword(), "applied");
        assert_eq!(applied.record().preserved_pre_state(), None);
        assert_eq!(fs::read(destination.join("one.txt")).unwrap(), b"target\n");
    }

    /// A displaced node that vanishes between its move and its proof is a
    /// refusal naming the disappearance — and an *ambiguous* one, because the
    /// move happened.
    ///
    /// The move is written into the ledger the instant it completes, before
    /// anything is read back, and that is the whole of the difference. A
    /// verification failure used to leave the completed move unrecorded, so the
    /// rollback had nothing to restore, found nothing wrong, and the attempt
    /// reported `reverted` — whose contract is that the destination is exactly
    /// as it was found. It was not: the node the attempt moved aside is gone
    /// from its path. Recording first means the rollback tries the restore,
    /// cannot make it, and says so.
    #[test]
    fn a_displaced_node_that_vanishes_before_proof_is_a_named_refusal() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::after(0, After::Vanish),
            )
            .expect("a reverted attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        assert!(
            reported
                .refusal()
                .is_some_and(|refusal| refusal.message().contains("No such file or directory")),
            "{reported:?}"
        );
        assert_eq!(
            reported.displaced(),
            [destination.join("a.txt")],
            "the path whose displacement could not be undone is named: {reported:?}"
        );
        assert!(
            destination.join("a.txt").symlink_metadata().is_err(),
            "what the vanisher removed stays removed by the vanisher"
        );
        assert!(
            contents(&destination).is_empty(),
            "and nothing of this attempt's own is left standing beside it"
        );
    }

    /// A displaced node's staging occupant is proved before settlement removes
    /// it: one replaced there after the displacement is left in place and
    /// named, while the destination itself still reaches the intended state.
    #[test]
    fn a_displaced_node_replaced_before_settlement_is_left_in_place() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let scripted = Scripted::new();
        scripted.tamper_displaced_before.set(Some(1));
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unsettleable attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        assert!(
            reported.refusal().is_some_and(|refusal| refusal
                .message()
                .contains("replaced before settlement; it was left in place")),
            "{reported:?}"
        );
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"target\n",
            "the destination reached the intended state regardless"
        );
        let held = contents(&destination);
        assert!(
            held.iter().any(
                |(path, entry)| path.to_string_lossy().contains(".displaced.")
                    && entry.2 == b"a stranger's node\n"
            ),
            "the stranger's node stands where it was written: {held:?}"
        );
    }

    /// A rolled-back placed symbolic link is proved by its own target bytes:
    /// the link the attempt placed is removed, and what was displaced comes
    /// back exactly.
    #[test]
    fn a_placed_symlink_rolls_back_through_its_target_bytes() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a-link", Laid::Link("elsewhere")),
                ("z.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination("out", &[("z.txt", Laid::File(b"before\n"))]);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::stopping_at(2),
            )
            .expect("a reverted attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        assert!(
            destination.join("a-link").symlink_metadata().is_err(),
            "the placed link was proved and removed"
        );
        assert_eq!(fs::read(destination.join("z.txt")).unwrap(), b"before\n");
    }

    /// A directory this attempt created and somebody else replaced is left
    /// standing, and the rollback says it could not establish the prior state.
    ///
    /// A directory carries no content witness, so its rollback used to prove
    /// nothing at all: the non-recursive remove was taken as its own proof, on
    /// the reasoning that anything a stranger put inside would refuse it. An
    /// *empty* replacement refuses nothing, so the rollback deleted a directory
    /// this attempt never made — permissions, ownership and all — and reported
    /// an exact restoration. The identity read at creation is what a directory
    /// can be held to instead.
    #[test]
    fn a_placed_directory_replaced_before_rollback_is_left_standing() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("made/b.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("keep.txt", Laid::File(b"before\n"))]);
        let scripted = Scripted::stopping_at(0);
        scripted.recreated_at.set(Some(destination.join("made")));

        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an unestablished attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
        assert!(
            reported.unresolved().iter().any(|refusal| refusal
                .message()
                .contains("placed was replaced before rollback; it was left in place")),
            "{reported:?}"
        );
        assert!(
            destination.join("made").is_dir(),
            "the stranger's directory is still there"
        );
    }

    /// The projection preserved before mutation is the only occupant GIWRI may
    /// displace. A replacement at the seam remains untouched and makes the
    /// attempt ambiguous rather than reclassifying another writer's node.
    #[test]
    fn a_preserved_occupant_replaced_before_displacement_is_left_in_place() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::swapping_before_displace(0),
            )
            .expect("an ambiguous attempt is recorded");
        assert_eq!(outcome.outcome().keyword(), "ambiguous");
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"tampered with\n"
        );
        assert!(
            outcome
                .outcome()
                .refusal()
                .unwrap()
                .message()
                .contains("preserved occupant")
        );
    }

    /// The occupant proved is the occupant moved, because the proof happens
    /// after the move and under a name nothing else is racing for.
    ///
    /// A replacement swapped in at the seam is taken aside, found not to be
    /// what the transition planned against, and put back exactly where it was —
    /// so the racer's file is at its own path, under its own name, with the
    /// staging names the attempt minted all cleared away. The old shape read
    /// the name and then renamed the name, which moved the replacement aside
    /// and recorded it as this attempt's displaced node.
    #[test]
    fn a_replacement_taken_by_the_acquire_is_put_back_under_its_own_name() {
        for (shape, ops) in [
            ("exchanged", Scripted::swapping_before_displace(0)),
            (
                "no exchange available",
                Scripted::swapping_before_displace(0).without_exchange(),
            ),
        ] {
            let bench = Bench::new();
            let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
            let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
            let outcome = bench
                .through(PublicationMode::Force, &target, None, &destination, &ops)
                .expect("an ambiguous attempt is recorded");
            assert_eq!(outcome.outcome().keyword(), "ambiguous", "{shape}");
            assert_eq!(
                fs::read(destination.join("a.txt")).unwrap(),
                b"tampered with\n",
                "{shape}: the racer's own file is back at the racer's own name"
            );
            let held = contents(&destination);
            assert!(
                !held
                    .iter()
                    .any(|(path, _)| path.to_string_lossy().contains(".giwri-publish.")),
                "{shape}: no staging name of this attempt's is left standing: {held:?}"
            );
        }
    }

    /// A restore that cannot be made says so, and the entry it could not put
    /// back is named rather than quietly abandoned.
    ///
    /// Three refusals stacked on one attempt, because they stack in reality:
    /// the occupant is replaced before the displacement, the atomic exchange
    /// the restore relies on is gone by the time the restore needs it, and the
    /// placeholder the protocol would otherwise clear has been replaced too. A
    /// degraded protocol may report less certainty than a whole one; what it
    /// may never do is report more, so every one of the three ends up in the
    /// refusal an operator reads.
    #[test]
    fn a_restore_the_filesystem_can_no_longer_make_is_named_in_the_refusal() {
        for swaps_the_placeholder in [false, true] {
            let bench = Bench::new();
            let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
            let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
            let scripted = Scripted::swapping_before_displace(0);
            // The acquire gets its exchange; the restore that follows does not.
            scripted.exchanges_left.set(Some(1));
            scripted.swap_before_vacating.set(swaps_the_placeholder);

            let outcome = bench
                .through(
                    PublicationMode::Force,
                    &target,
                    None,
                    &destination,
                    &scripted,
                )
                .expect("an ambiguous attempt is still an outcome");
            let reported = outcome.outcome();
            assert_eq!(reported.keyword(), "ambiguous", "{reported:?}");
            let refusal = reported.refusal().expect("the displacement named one");
            assert!(
                refusal
                    .message()
                    .contains("preserved occupant was replaced"),
                "{refusal}"
            );
            assert!(
                refusal.message().contains("could not be put back"),
                "the restore that could not be made is named: {refusal}"
            );
            assert_eq!(
                refusal
                    .message()
                    .contains("still holds this attempt's placeholder"),
                swaps_the_placeholder,
                "the name is reported as holding the placeholder exactly when it does: {refusal}"
            );
        }
    }

    /// A staged node that disappears from under the settlement's own hands is
    /// not proved, and nothing is removed on its behalf.
    #[test]
    fn a_staged_node_that_vanishes_during_settlement_is_not_proved() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        // Move 0 displaces, move 1 places, move 2 is settlement acquiring the
        // staged node — and the vanisher takes it out of the private name the
        // acquire put it under.
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::after(2, After::Vanish),
            )
            .expect("an unsettleable attempt is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "applied", "{reported:?}");
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"target\n",
            "the destination still reached the intended state"
        );
    }

    /// The fallback protocol establishes the same transition as the exchange
    /// one, and leaves nothing of its own behind.
    ///
    /// Where a host has no atomic exchange, every acquire is a plain no-replace
    /// move aside and every restore is the move back. That is a weaker
    /// protocol — a restore can be refused by a name a racer has retaken, which
    /// the exchange path cannot be — but it is not a *different* transition,
    /// and a destination published to on such a filesystem holds exactly what
    /// one published to on any other holds.
    #[test]
    fn a_host_without_an_atomic_exchange_reaches_the_same_destination() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a.txt", Laid::File(b"target\n")),
                ("made/b.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("a.txt", Laid::File(&b"before\n"[..])),
                ("kept.txt", Laid::File(b"kept\n")),
            ],
        );
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &Scripted::new().without_exchange(),
            )
            .expect("the fallback publishes");
        assert_eq!(outcome.outcome().keyword(), "applied");
        assert_eq!(fs::read(destination.join("a.txt")).unwrap(), b"target\n");
        assert_eq!(
            fs::read(destination.join("made/b.txt")).unwrap(),
            b"target\n"
        );
        assert_eq!(
            fs::read(destination.join("kept.txt")).unwrap(),
            b"kept\n",
            "an unmanaged path is untouched by either protocol"
        );
        let residue: Vec<_> = contents(&destination)
            .into_keys()
            .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
            .collect();
        assert!(
            residue.is_empty(),
            "the fallback cleared its own staging: {residue:?}"
        );
    }

    /// Settlement's proof and its removal address different names, so a
    /// replacement made between them is not the thing that gets unlinked.
    ///
    /// The proof clears the staged node, the racer swaps its own in, and the
    /// removal — which now addresses the private name the settlement acquired
    /// the entry under — finds the racer's node there instead. It is put back
    /// and reported, and the racer's bytes are still on disk.
    #[test]
    fn a_replacement_made_after_settlements_proof_is_not_the_node_it_removes() {
        for without_exchange in [false, true] {
            let bench = Bench::new();
            let target = tree_of(&bench.store, &[("a.txt", Laid::File(b"target\n"))]);
            let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
            let mut scripted = Scripted::new();
            if without_exchange {
                scripted = scripted.without_exchange();
            }
            // Three moves, and the same three whichever protocol is running:
            // move 0 displaces `a.txt`, move 1 places the incoming file, and
            // move 2 is settlement taking the staged node aside so it can be
            // proved somewhere nothing is racing for it. The racer arrives
            // immediately before that third move — which is after settlement's
            // proof has already cleared the staged node and before anything is
            // removed, the exact window the protocol exists to close.
            scripted.replaced_before.set(Some(2));

            let outcome = bench
                .through(
                    PublicationMode::Force,
                    &target,
                    None,
                    &destination,
                    &scripted,
                )
                .expect("an unsettleable attempt is still an outcome");
            let reported = outcome.outcome();
            assert_eq!(
                reported.keyword(),
                "ambiguous",
                "{without_exchange}: {reported:?}"
            );
            assert!(
                reported.refusal().is_some_and(|refusal| refusal
                    .message()
                    .contains("replaced after it was proved and before it could be removed")),
                "the refusal is the post-proof one, not the proof's own: \
                 {without_exchange}: {reported:?}"
            );
            assert_eq!(
                fs::read(destination.join("a.txt")).unwrap(),
                b"target\n",
                "{without_exchange}: the destination still reached the intended state"
            );
            let held = contents(&destination);
            let stranger: Vec<_> = held
                .iter()
                .filter(|(_, entry)| entry.2 == b"a stranger's node\n")
                .map(|(path, _)| path.clone())
                .collect();
            assert_eq!(
                stranger.len(),
                1,
                "{without_exchange}: the stranger's node stands, and exactly once: {held:?}"
            );
            assert!(
                stranger[0].to_string_lossy().contains(".displaced."),
                "{without_exchange}: back under the name it was swapped into: {stranger:?}"
            );
        }
    }

    /// Rollback removes only the inode it placed. A concurrent replacement is
    /// left exactly where it landed and makes the incomplete attempt ambiguous.
    #[test]
    fn a_placed_node_replaced_before_rollback_is_left_in_place() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("a.txt", Laid::File(b"target\n")),
                ("made/b.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination("out", &[("a.txt", Laid::File(b"before\n"))]);
        let scripted = Scripted {
            after: Some((1, After::Rewrite)),
            stop_at: Some(2),
            ..Scripted::new()
        };
        let outcome = bench
            .through(
                PublicationMode::Force,
                &target,
                None,
                &destination,
                &scripted,
            )
            .expect("an ambiguous attempt is recorded");
        assert_eq!(outcome.outcome().keyword(), "ambiguous");
        assert_eq!(
            fs::read(destination.join("a.txt")).unwrap(),
            b"tampered with\n"
        );
        assert!(
            outcome
                .outcome()
                .unresolved()
                .iter()
                .any(|refusal| refusal.message().contains("replaced before rollback"))
        );
    }

    /// A destination path something else already occupies is a refusal before
    /// anything is preserved: a displacing Publish reaches a directory, and a
    /// file is not one.
    #[test]
    fn a_destination_that_is_not_a_directory_is_refused_before_preservation() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let occupied = bench.workspace.path().join("occupied");
        fs::write(&occupied, b"a file stands here\n").expect("the fixture file");

        let refused = bench
            .force(&target, None, &occupied)
            .expect_err("a file is not a destination directory");
        assert_eq!(failure(&refused), "destination");
        assert!(
            refused
                .to_string()
                .contains("a file is here and a displacing Publish needs a directory"),
            "{refused}"
        );
        assert_eq!(
            fs::read(&occupied).unwrap(),
            b"a file stands here\n",
            "and it is untouched"
        );
        assert!(bench.registry.is_empty(), "no attempt was made");
    }

    /// A merge with no common base is refused before anything is resolved: the
    /// ancestor is never inferred, because a merge run against a guessed one is
    /// a merge nobody authorized.
    #[test]
    fn a_merge_with_no_base_is_refused_before_anything_is_resolved() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);

        let refused = publish_merge(
            bench.displacement(&target, None, &destination),
            authority(),
            &bench.store,
            &bench.cache(),
            &bench.registry,
        )
        .expect_err("the common state is never inferred");
        assert_eq!(failure(&refused), "missing_base");
        assert!(refused.to_string().contains("never inferred"), "{refused}");
        assert!(std::error::Error::source(&refused).is_none());
        assert!(
            refused.unrecorded().is_none(),
            "a refusal before the destination was touched reports no external effect: {refused}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "and the destination is untouched"
        );
        assert!(bench.registry.is_empty(), "no attempt was made");
    }

    /// A relative destination is resolved from the process working directory,
    /// exactly as the operating system resolves one — for the containment
    /// question as much as for the walk.
    #[test]
    fn a_relative_destination_is_resolved_from_the_working_directory() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let named = bench.destination("relative-out", &[("one.txt", Laid::File(b"before\n"))]);
        let relative = named
            .strip_prefix(std::env::current_dir().expect("a working directory"))
            .map(Path::to_path_buf);

        // The test process's working directory is the crate root, which is not
        // an ancestor of a temporary workspace — so the relative spelling is
        // exercised through the containment question, which is where a
        // destination spelling first has to mean something.
        assert!(
            relative.is_err(),
            "a temporary root is not beneath the crate"
        );
        refuse_engine_root(
            Path::new("relative-out"),
            &bench.project().join(ENGINE_STATE_DIRECTORY),
        )
        .expect("an ordinary relative destination is not engine state");

        let applied = bench
            .force(&target, None, &named)
            .expect("the attempt completes");
        assert_eq!(applied.outcome().keyword(), "applied");
    }

    /// A value the expansion tier cannot produce stops the apply where it is
    /// and the rollback puts the destination back. Nothing partial is claimed
    /// and nothing is left behind.
    #[test]
    fn a_value_the_expansion_cannot_produce_stops_the_apply_and_rolls_it_back() {
        let bench = Bench::new();
        let target = tree_of(&bench.store, &[("one.txt", Laid::File(b"target\n"))]);
        let destination = bench.destination("out", &[("one.txt", Laid::File(b"before\n"))]);
        let sealed = bench.workspace.path().join("sealed");
        fs::create_dir(&sealed).expect("the fixture directory");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

        let outcome = publish_force(
            bench.displacement(&target, None, &destination),
            authority(),
            &bench.store,
            &MaterializationCache::under(&sealed),
            &bench.registry,
        );
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
        let outcome = outcome.expect("a stopped apply is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        let named = reported
            .refusal()
            .is_some_and(|refusal| refusal.path() == destination.join("one.txt"));
        assert!(
            named,
            "the refusal names the path it was bound for: {reported:?}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "the destination holds exactly what it held"
        );
        let residue: Vec<_> = contents(&destination)
            .into_keys()
            .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
            .collect();
        assert!(
            residue.is_empty(),
            "and nothing was left beside it: {residue:?}"
        );
    }

    /// A node the attempt cannot even create beside its destination stops the
    /// apply where it is. Nothing is displaced, because the staged node is
    /// built before anything moves aside, and the rollback removes what the
    /// attempt had already brought into being.
    #[test]
    fn a_staged_node_the_host_refuses_to_create_stops_the_apply() {
        let bench = Bench::new();
        let target = tree_of(
            &bench.store,
            &[
                ("one.txt", Laid::File(b"target\n")),
                ("sealed/new.txt", Laid::File(b"target\n")),
            ],
        );
        let destination = bench.destination(
            "out",
            &[
                ("one.txt", Laid::File(b"before\n")),
                ("sealed", Laid::Directory),
            ],
        );
        let sealed = destination.join("sealed");
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).expect("sealed");

        let outcome = bench.force(&target, None, &destination);
        fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).expect("restored");
        let outcome = outcome.expect("a refused creation is still an outcome");
        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "reverted", "{reported:?}");
        let named = reported
            .refusal()
            .is_some_and(|refusal| refusal.path() == sealed.join("new.txt"));
        assert!(
            named,
            "the refusal names the node it could not build: {reported:?}"
        );
        assert_eq!(
            fs::read(destination.join("one.txt")).unwrap(),
            b"before\n",
            "the replacement that had already landed was put back"
        );
        let residue: Vec<_> = contents(&destination)
            .into_keys()
            .filter(|path| path.to_string_lossy().contains(".giwri-publish."))
            .collect();
        assert!(
            residue.is_empty(),
            "and nothing was left beside it: {residue:?}"
        );
    }

    /// Every accessor answers for every outcome the vocabulary admits, and
    /// answers emptily for the ones that have nothing to say — so a caller
    /// reading a `created` list off a refusal reads an absence rather than
    /// somebody else's paths.
    #[test]
    fn every_outcome_answers_every_question_and_invents_nothing() {
        let refusal = || Refusal {
            path: PathBuf::from("out/one"),
            message: "refused".to_owned(),
        };
        let one = |name: &str| vec![PathBuf::from(name)];
        let shapes = [
            PublishAttemptOutcome::Created {
                created: one("out/a"),
            },
            PublishAttemptOutcome::RefusedCollision {
                collisions: vec![Collision {
                    path: PathBuf::from("out/a"),
                    found: NodeState::File,
                    needed: NodeState::Directory,
                }],
            },
            PublishAttemptOutcome::Partial {
                created: one("out/a"),
                refusal: refusal(),
            },
            PublishAttemptOutcome::Applied {
                created: one("out/a"),
                replaced: one("out/b"),
                removed: one("out/c"),
                residue: one("out/d"),
            },
            PublishAttemptOutcome::MergeConflicted {
                conflicts: vec![MergeConflict::restored(
                    PathBuf::from("a"),
                    NodeState::File,
                    NodeState::File,
                    NodeState::File,
                )],
            },
            PublishAttemptOutcome::Reverted { refusal: refusal() },
            PublishAttemptOutcome::Ambiguous {
                refusal: refusal(),
                unresolved: vec![refusal()],
                displaced: one("out/e"),
            },
        ];
        // One answer per outcome per question: how many paths (or conflicts,
        // or refusals) it names. Everything else is empty, which is the claim.
        let expected = [
            [1, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 1, 0, 0],
            [1, 0, 0, 0, 0, 0, 0],
            [1, 1, 1, 1, 0, 0, 0],
            [0, 0, 0, 0, 0, 1, 0],
            [0, 0, 0, 0, 0, 0, 0],
            [0, 0, 0, 0, 0, 0, 1],
        ];
        for (outcome, expected) in shapes.iter().zip(expected) {
            let shape = outcome.keyword();
            let asked = [
                outcome.created().len(),
                outcome.replaced().len(),
                outcome.removed().len(),
                outcome.residue().len(),
                outcome.collisions().len(),
                outcome.conflicts().len(),
                outcome.displaced().len(),
            ];
            assert_eq!(asked, expected, "for {shape}");
            assert_eq!(
                outcome.unresolved().len(),
                usize::from(shape == "ambiguous"),
                "for {shape}"
            );
        }
    }

    /// A directory this attempt brought into existence is progress it keeps
    /// accounting for after something else stops the attempt.
    ///
    /// `place_all` pushes a directory into `created` the moment
    /// `create_directory` reports it fresh, before anything beneath it is
    /// placed, so any honest refusal at the next step produces the shape this
    /// asserts. Reporting it as a plain failure with no established path would
    /// tell a recovery the destination was untouched, and the recovery would
    /// then collide with the very directory this attempt made.
    ///
    /// The refusal is real filesystem state rather than an injected one. The
    /// walk's own tamper seams are `#[cfg(test)]` and reach only inside the
    /// crate that holds them, so a test that raced through one would stop
    /// racing the moment the walk moved — silently, and still passing. What
    /// stops this attempt instead is the materialization cache: the directory
    /// the bytes of `src/lib.rs` have to expand into is already occupied by an
    /// ordinary file, so that one value cannot be produced while every other
    /// entry of the tree places normally.
    ///
    /// **This couples to the cache's `expanded/<physical identity>` layout**,
    /// which the hook version did not. A change to that layout is a change to
    /// this test, and the coupling is stated here rather than discovered from
    /// a failure.
    ///
    /// One thing the hook did cover is not covered here, deliberately: the
    /// `NodeCreation::Incomplete` accounting arm. `DEFERRED.md` records why,
    /// and what the honest route to it would cost.
    #[test]
    fn a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        let cache = cache(workspace.path());

        let value = store
            .preserve(DigestDomain::FileContent, b"pub fn main() {}\n")
            .expect("the fixture value preserves")
            .digest();
        let blocked = cache
            .root()
            .join("expanded")
            .join(giwri_store::physical_identity(&value).as_str());
        fs::create_dir_all(blocked.parent().expect("the expanded directory"))
            .expect("the cache directories");
        fs::write(&blocked, b"not a directory\n").expect("the blockade");

        let outcome = publish_safe(&tree, &destination, authority(), &store, &cache, &registry)
            .expect("a partial attempt is still a recorded outcome");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "partial", "{reported:?}");
        assert!(
            reported.created().contains(&destination.join("src")),
            "the directory this attempt brought about is established: {reported:?}"
        );
        assert!(
            destination.join("src").is_dir(),
            "and it really is there, which is why saying so matters"
        );
        let refusal = reported.refusal().expect("a partial names its refusal");
        assert_eq!(refusal.path(), destination.join("src").join("lib.rs"));
        assert!(
            !destination.join("src").join("lib.rs").exists(),
            "nothing was placed in it, which is what a partial says"
        );
    }

    /// An attempt that reached a definite outcome without touching anything and
    /// then could not be recorded is an ordinary failure, not an unrecorded
    /// external effect: there is no effect to be uncertain about.
    #[test]
    fn a_refusal_that_wrote_nothing_and_cannot_be_recorded_is_an_ordinary_failure() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        fs::write(&destination, b"a file stands here\n").expect("the fixture file");
        let impossible = AuthorityContext::new(
            ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            fixture_project(),
        );

        let refused = publish_safe(
            &tree,
            &destination,
            impossible,
            &store,
            &cache(workspace.path()),
            &registry,
        )
        .expect_err("2^63-1 has no exact JCS number");
        assert_eq!(
            failure(&refused),
            "encoding",
            "the collision was established before anything was written, so nothing is ambiguous"
        );
        assert!(std::error::Error::source(&refused).is_some());
        assert_eq!(
            fs::read(&destination).unwrap(),
            b"a file stands here\n",
            "and the destination is exactly as it was"
        );
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// The three operands of the three-way table: one path per resolution row,
    /// plus a destination-only file that is in neither recorded state.
    fn merge_operands(bench: &Bench) -> (ContentDigest, ContentDigest, Vec<(&'static str, Laid)>) {
        let base = tree_of(
            &bench.store,
            &[
                ("agreed.txt", Laid::File(b"same\n")),
                ("target-moved.txt", Laid::File(b"base\n")),
                ("destination-moved.txt", Laid::File(b"base\n")),
                ("both-moved.txt", Laid::File(b"base\n")),
                ("target-removed.txt", Laid::File(b"base\n")),
            ],
        );
        let target = tree_of(
            &bench.store,
            &[
                ("agreed.txt", Laid::File(b"same\n")),
                ("target-moved.txt", Laid::File(b"target\n")),
                ("destination-moved.txt", Laid::File(b"base\n")),
                ("both-moved.txt", Laid::File(b"target\n")),
                ("new-from-target.txt", Laid::File(b"target\n")),
            ],
        );
        let laid = vec![
            ("agreed.txt", Laid::File(&b"same\n"[..])),
            ("target-moved.txt", Laid::File(b"base\n")),
            ("destination-moved.txt", Laid::File(b"destination\n")),
            ("both-moved.txt", Laid::File(b"destination\n")),
            ("target-removed.txt", Laid::File(b"base\n")),
            ("mine.txt", Laid::File(b"disjoint\n")),
        ];
        (base, target, laid)
    }

    /// A temporary directory holding exactly `entries`, each a relative path
    /// and the bytes (or link target) it holds — the readable way to say what
    /// one operand of a three-way resolution is.
    fn laid_out(entries: &[(&str, Laid)]) -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        lay_out(root.path(), entries);
        root
    }

    /// What one fixture path holds.
    #[derive(Clone, Copy)]
    enum Laid {
        File(&'static [u8]),
        Executable(&'static [u8]),
        Link(&'static str),
        Directory,
    }

    fn lay_out(root: &Path, entries: &[(&str, Laid)]) {
        for (path, laid) in entries {
            let at = root.join(path);
            if let Some(parent) = at.parent() {
                fs::create_dir_all(parent).expect("the fixture parents");
            }
            match laid {
                Laid::Directory => fs::create_dir_all(&at).expect("the fixture directory"),
                Laid::Link(target) => {
                    std::os::unix::fs::symlink(target, &at).expect("the fixture link");
                }
                Laid::File(bytes) => fs::write(&at, bytes).expect("the fixture file"),
                Laid::Executable(bytes) => {
                    fs::write(&at, bytes).expect("the fixture file");
                    fs::set_permissions(&at, fs::Permissions::from_mode(0o755))
                        .expect("the fixture is executable");
                }
            }
        }
    }

    /// The immutable tree one laid-out fixture preserves as.
    fn tree_of(store: &Store, entries: &[(&str, Laid)]) -> ContentDigest {
        let root = laid_out(entries);
        source(store, root.path())
    }

    /// Every path beneath `root`, relative, with what it holds and its access
    /// bits — the comparable form of "the destination holds exactly this".
    fn state(root: &Path) -> BTreeMap<String, (NodeState, u32, Vec<u8>)> {
        contents(root)
            .into_iter()
            .map(|(path, held)| (path.to_string_lossy().into_owned(), held))
            .collect()
    }

    /// A destination and the project whose engine root the containment refusal
    /// is asked about, ready for a displacing publication.
    struct Bench {
        store: Store,
        registry: MemoryRecordRegistry,
        workspace: TempDir,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                store: store(),
                registry: MemoryRecordRegistry::new(),
                workspace: TempDir::new().expect("a temporary workspace"),
            }
        }

        fn project(&self) -> &Path {
            self.workspace.path()
        }

        fn cache(&self) -> MaterializationCache {
            cache(self.workspace.path())
        }

        /// A destination directory laid out exactly as `entries` says.
        fn destination(&self, name: &str, entries: &[(&str, Laid)]) -> PathBuf {
            let at = self.workspace.path().join(name);
            fs::create_dir_all(&at).expect("the destination directory");
            lay_out(&at, entries);
            at
        }

        /// The four operands a displacing publication reads as one statement.
        fn displacement<'a>(
            &'a self,
            target: &'a ContentDigest,
            base: Option<&'a ContentDigest>,
            destination: &'a Path,
        ) -> Displacement<'a> {
            Displacement {
                source_tree: target,
                base,
                destination,
                project_root: self.project(),
            }
        }

        fn force(
            &self,
            target: &ContentDigest,
            base: Option<&ContentDigest>,
            destination: &Path,
        ) -> Result<PublishOutcome, PublishFailure> {
            publish_force(
                self.displacement(target, base, destination),
                authority(),
                &self.store,
                &self.cache(),
                &self.registry,
            )
        }

        fn merge(
            &self,
            target: &ContentDigest,
            base: &ContentDigest,
            destination: &Path,
        ) -> Result<PublishOutcome, PublishFailure> {
            publish_merge(
                self.displacement(target, Some(base), destination),
                authority(),
                &self.store,
                &self.cache(),
                &self.registry,
            )
        }

        /// A displacing publication through a substituted rename/unlink seam.
        fn through(
            &self,
            mode: PublicationMode,
            target: &ContentDigest,
            base: Option<&ContentDigest>,
            destination: &Path,
            ops: &dyn Mutations,
        ) -> Result<PublishOutcome, PublishFailure> {
            displacing(
                Displacing {
                    mode,
                    displacement: self.displacement(target, base, destination),
                },
                authority(),
                &self.store,
                &self.cache(),
                &self.registry,
                ops,
            )
        }
    }

    /// Every admitted identity of one record family.
    fn identities(registry: &MemoryRecordRegistry, kind: RecordKind) -> Vec<RecordId> {
        registry
            .enumerate(Some(kind))
            .expect("reads")
            .iter()
            .map(giwri_store::RegisteredRecord::id)
            .collect()
    }

    fn encoded(record: &PublishAttempt) -> String {
        String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8")
    }

    #[test]
    fn a_relative_destination_names_only_real_directories() {
        assert_eq!(
            required_directories(Path::new("out/deep")),
            [PathBuf::from("out"), PathBuf::from("out/deep")],
            "the empty tail of a relative path's ancestors names nothing"
        );
        assert_eq!(
            required_directories(Path::new("/a/b")),
            [
                PathBuf::from("/"),
                PathBuf::from("/a"),
                PathBuf::from("/a/b")
            ]
        );
    }

    #[test]
    fn a_storage_failure_carries_the_stores_own_error() {
        let error = StoreError::new("somewhere", StoreErrorKind::MissingContent);
        let wrapped = PublishFailure::from(error.clone());
        assert_eq!(wrapped.to_string(), error.to_string());
        assert!(std::error::Error::source(&wrapped).is_some());
        assert!(format!("{wrapped:?}").contains("Storage"));
    }

    /// The engine-reserved names are invalid destinations whatever stands at
    /// them: §5 of the boundary semantics states that outright, and §5.1 fixes
    /// the depth the refusal applies at. A standalone destination is the
    /// operator-anchored reading — its anchor is the filesystem root or the
    /// working directory, never a project root — so a reserved name anywhere
    /// along it is somebody's engine-private or repository state, and the
    /// refusal is a spelling question answered before the destination is
    /// inspected at all.
    #[test]
    fn an_engine_reserved_destination_segment_is_refused_unobserved() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let project = project();
        let source = source(&store, project.path());
        let file_source = store
            .preserve(DigestDomain::FileContent, b"bytes\n")
            .expect("the fixture value preserves")
            .digest();
        let workspace = TempDir::new().expect("a temporary workspace");
        // One reserved root really is there and one is not: neither the
        // traversable one nor the absent one is authority to publish beneath.
        fs::create_dir_all(workspace.path().join(".git/hooks")).expect("the fixture reserved root");

        for spelled in [
            ".git/hooks/out",
            ".giwri/cache/out",
            "dist/.giwri/out",
            "dist/.git",
        ] {
            let destination = workspace.path().join(spelled);
            let refused = publish_safe(
                &source,
                &destination,
                authority(),
                &store,
                &cache(project.path()),
                &registry,
            )
            .unwrap_err();
            assert!(
                matches!(&refused, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("engine-reserved")),
                "{spelled} is a reserved-destination refusal: {refused}"
            );
            let refused =
                publish_safe_file(file_source, &destination, authority(), &store, &registry)
                    .unwrap_err();
            assert!(
                matches!(&refused, PublishFailure::Destination(refusal)
                    if refusal.path() == destination.as_path()
                        && refusal.message().contains("engine-reserved")),
                "{spelled} is refused for a bare file too: {refused}"
            );
        }

        assert!(
            !workspace.path().join(".git/hooks/out").exists(),
            "nothing was created beneath the reserved root that was there"
        );
        assert!(
            !workspace.path().join(".giwri").exists(),
            "and the absent reserved root was never brought into existence"
        );
        assert!(
            !workspace.path().join("dist").exists(),
            "nor any ancestor of a reserved destination"
        );
        assert!(registry.is_empty(), "a spelling refusal records no attempt");

        // A name that merely spells a reserved one inside it is ordinary
        // content: the vocabulary is whole segments, not substrings.
        fs::create_dir_all(workspace.path().join("gitlike/.github")).expect("the fixture parent");
        for spelled in [".gitignore", ".giwri-notes", "gitlike/.github/out"] {
            let destination = workspace.path().join(spelled);
            let published =
                publish_safe_file(file_source, &destination, authority(), &store, &registry)
                    .expect("an ordinary destination publishes");
            assert_eq!(published.outcome().keyword(), "created", "{spelled}");
            assert_eq!(fs::read(&destination).expect("the file reads"), b"bytes\n");
        }
    }
}

/// The unwind's proof that a created ancestor is still the one it created.
///
/// These drive [`Ancestry::unwind`] directly rather than through a whole
/// publication, because what is being pinned is a race: the state the unwind
/// has to distinguish is one no ordinary Publish can be persuaded to produce,
/// since producing it means another process acting between two syscalls of
/// this one.
#[cfg(test)]
mod unwinding {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// One created ancestor, held open exactly as the descent holds it.
    fn ancestry(root: &TempDir, name: &str) -> Ancestry {
        let anchor = Directory::open(root.path()).expect("the anchor opens");
        anchor
            .create_directory(OsStr::new(name))
            .expect("the ancestor is created");
        let made = anchor.descend(OsStr::new(name)).expect("and held open");
        Ancestry {
            anchor,
            steps: vec![Step {
                recorded: PathBuf::from(name),
                name: OsString::from(name),
                parent: None,
                node: PlannedNode::Directory,
            }],
            open: vec![Some(made)],
            created: vec![0],
            deepest: Some(0),
        }
    }

    /// Undisturbed, the ancestor this attempt made goes away again.
    #[test]
    fn a_created_ancestor_is_removed() {
        let root = TempDir::new().expect("a temporary root");
        let ancestry = ancestry(&root, "made");

        assert!(
            ancestry.unwind(&HostMutations).is_empty(),
            "nothing was refused"
        );
        assert!(
            !root.path().join("made").exists(),
            "and the directory this attempt created is gone"
        );
    }

    /// A replacement standing under the name is left exactly where it is.
    #[test]
    fn a_replaced_ancestor_is_left_standing_and_reported() {
        let root = TempDir::new().expect("a temporary root");
        let ancestry = ancestry(&root, "made");
        // A directory that existed alongside the one this attempt created, so
        // the two are two objects however the allocator would have reused an
        // inode freed between a removal and a creation.
        fs::create_dir(root.path().join("theirs")).expect("the racer's own directory");
        fs::rename(root.path().join("made"), root.path().join("taken")).expect("the racer moves");
        fs::rename(root.path().join("theirs"), root.path().join("made")).expect("and replaces");

        let refused = ancestry.unwind(&HostMutations);

        assert_eq!(refused.len(), 1, "the one ancestor was refused");
        assert_eq!(refused[0].path, PathBuf::from("made"));
        let message = &refused[0].message;
        assert!(
            message.contains("a concurrent writer replaced it"),
            "and the refusal says why: {message}"
        );
        assert!(
            root.path().join("made").is_dir(),
            "the replacement is still standing rather than deleted as this attempt's own"
        );
    }

    /// A name something else already emptied is reported, not re-removed.
    #[test]
    fn an_ancestor_already_gone_is_reported() {
        let root = TempDir::new().expect("a temporary root");
        let ancestry = ancestry(&root, "made");
        fs::remove_dir(root.path().join("made")).expect("the racer removes it first");

        let refused = ancestry.unwind(&HostMutations);

        assert_eq!(refused.len(), 1);
        let message = &refused[0].message;
        assert!(
            message.contains("already removed it"),
            "the refusal says the name holds nothing: {message}"
        );
    }
}
