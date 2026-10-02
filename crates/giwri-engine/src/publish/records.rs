//! Durable Publish record vocabulary and canonical codecs.

use crate::publish_mutation::MergeConflict;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, member, parsed, path_array, path_member, path_value,
    paths, record_identity,
};
use giwri_domain::{
    AuthorityContext, AuthorityEnvelopeError, CanonicalJson, ContentDigest, DigestDomain,
    PublishAttemptId, RecordId, RecordKind, authority_envelope, read_authority_envelope,
};
use giwri_threshold::anchored_walk::NodeState;
use std::fmt;
use std::path::{Path, PathBuf};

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
    /// Build the durable description of an occupied destination path.
    pub(super) fn new(path: PathBuf, found: NodeState, needed: NodeState) -> Self {
        Self {
            path,
            found,
            needed,
        }
    }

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
    /// Evidence captured by the publish traversal before writing.
    pub(super) fn new(root: PathBuf, pre_state: NodeState) -> Self {
        Self { root, pre_state }
    }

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

    /// Construct the stable record shape for an observed publish attempt.
    pub(super) fn new(
        attempt: PublishAttemptId,
        source: ContentDigest,
        destination: DestinationEvidence,
        mode: PublicationMode,
        outcome: PublishAttemptOutcome,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            attempt,
            source,
            destination,
            mode,
            outcome,
            authority,
            preserved_pre_state: None,
            merged_result: None,
        }
    }

    /// Attach the durable displacement identities used by Merge and Force.
    pub(super) fn with_displacing_state(
        mut self,
        preserved_pre_state: Option<ContentDigest>,
        merged_result: Option<ContentDigest>,
    ) -> Self {
        self.preserved_pre_state = preserved_pre_state;
        self.merged_result = merged_result;
        self
    }

    /// Move the outcome out when persistence fails after an external mutation.
    pub(super) fn into_outcome(self) -> PublishAttemptOutcome {
        self.outcome
    }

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
