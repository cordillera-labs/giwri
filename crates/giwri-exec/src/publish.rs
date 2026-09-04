//! Publish: the ordinary egress from immutable GIWRI state to an external
//! mutable filesystem, in the one mode that can never destroy anything.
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
//! value; together they are the whole of this module.
//! `--merge` (§13.2) and `--force` (§13.3) are the two modes that displace
//! existing destination state, and displacement is exactly the machinery §15
//! surrounds with preservation-first obligations. Neither is implemented here,
//! and [`PublicationMode`] names only the mode that exists, so nothing in this
//! slice can accidentally publish through a path that has not been built.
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

use crate::anchored_walk::{Created, Directory, FileCreation, NodeState, ReservedNamePolicy};
use crate::materialization_cache::{CacheError, MaterializationCache};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, member, parsed, path_array, paths, record_identity,
};
use giwri_core::{
    AuthorityContext, ContentDigest, DigestDomain, PublishAttemptId, RecordId, RecordKind,
    TreeEntryKind,
};
use giwri_definition::{
    AuthorityEnvelopeError, CanonicalJson, Disposition, authority_envelope, read_authority_envelope,
};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind,
};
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
/// The architecture freezes three (§13); this slice implements one. The
/// enumeration names only what exists, so merge and force arrive as new
/// variants with their preservation machinery rather than as a spelling this
/// module already accepts and quietly mishandles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationMode {
    /// Create-only. Creates what is absent, refuses every collision, and
    /// overwrites and deletes nothing.
    Safe,
}

impl PublicationMode {
    /// The stable keyword this mode records as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Safe => "safe",
        }
    }
}

impl fmt::Display for PublicationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The destination state one recorded keyword names.
///
/// The inverse of [`NodeState::keyword`], and the only one: every recorded
/// member that spells a node state reads it back through here rather than
/// restating the vocabulary.
fn node_state_of(keyword: &str) -> Option<NodeState> {
    [
        NodeState::Absent,
        NodeState::Directory,
        NodeState::File,
        NodeState::Symlink,
        NodeState::Other,
    ]
    .into_iter()
    .find(|state| state.keyword() == keyword)
}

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
            member("path", CanonicalJson::string(self.path.to_string_lossy())),
        ])
    }

    /// The collision one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            path: PathBuf::from(reader.text("path")?),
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
            member("path", CanonicalJson::string(self.path.to_string_lossy())),
        ])
    }

    /// The refusal one recorded object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            path: PathBuf::from(reader.text("path")?),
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
trait Refused<T> {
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
        }
    }

    /// Every destination path this attempt brought into existence.
    #[must_use]
    pub fn created(&self) -> &[PathBuf] {
        match self {
            Self::Created { created } | Self::Partial { created, .. } => created,
            Self::RefusedCollision { .. } => &[],
        }
    }

    /// Every destination path that was in the way. Empty unless the attempt
    /// was refused, since a collision anywhere refuses it everywhere.
    #[must_use]
    pub fn collisions(&self) -> &[Collision] {
        match self {
            Self::RefusedCollision { collisions } => collisions,
            Self::Created { .. } | Self::Partial { .. } => &[],
        }
    }

    /// What stopped the attempt, when something did after it began writing.
    #[must_use]
    pub const fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Partial { refusal, .. } => Some(refusal),
            Self::Created { .. } | Self::RefusedCollision { .. } => None,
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
        }
    }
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
            member("root", CanonicalJson::string(self.root.to_string_lossy())),
        ])
    }

    /// The evidence one recorded `destination` object states.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            root: PathBuf::from(reader.text("root")?),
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
        Ok(body(vec![
            member("authority", authority_envelope(&self.authority)?),
            member("destination", self.destination.to_canonical_value()),
            member("id", CanonicalJson::string(self.id().to_string())),
            member("mode", CanonicalJson::string(self.mode.keyword())),
            member("outcome", self.outcome.to_canonical_value()),
            member("source", CanonicalJson::string(self.source.to_string())),
        ]))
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
                mode: reader.named("mode", |mode| {
                    (mode == PublicationMode::Safe.keyword()).then_some(PublicationMode::Safe)
                })?,
                outcome: reader.object("outcome", PublishAttemptOutcome::decode)?,
                authority: read_authority_envelope(reader, "authority")?,
            })
        })
    }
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
        PublishAttemptOutcome::Partial { .. } => Disposition::PublishAmbiguous,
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

/// Why a Publish attempt never reached an outcome.
///
/// Each of these is refused before the destination is touched, so a failure
/// here is a destination in exactly the state the caller left it — and no
/// attempt record, because no attempt was made.
#[derive(Debug)]
pub enum PublishFailure {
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
    /// The destination was already changed, and the attempt describing that
    /// change could not be made durable.
    ///
    /// `docs/boundary-summon-semantics.md` §6 is emphatic that a Publish never
    /// rolls back: undoing would mean deleting, and safe Publish may never
    /// delete. So a persistence failure *after* the destination has been
    /// touched is categorically different from one before it — the external
    /// effect stands, and the only untrue thing left to do would be to report a
    /// plain failure and discard the outcome that actually happened.
    ///
    /// The outcome travels with the refusal precisely so it is not discarded: it
    /// names every path the attempt brought into existence, which are the §6
    /// progress facts an operator routes diagnosis on. A caller that finds
    /// established paths here is looking at an uncertain external effect with no
    /// durable record of it, which is what `publish_ambiguous` exists to say.
    Unrecorded {
        /// What the attempt actually did at the destination.
        outcome: PublishAttemptOutcome,
        /// Why it could not be made durable, in the ordinary taxonomy.
        reason: Box<PublishFailure>,
    },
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
            Self::Unrecorded { outcome, reason } => write!(
                f,
                "the destination was already {} and the attempt describing it could not be \
                 recorded: {reason}",
                match outcome.created() {
                    [] => "inspected".to_owned(),
                    created => format!("changed at {} path(s)", created.len()),
                }
            ),
        }
    }
}

impl std::error::Error for PublishFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Source(error) | Self::Storage(error) => Some(error),
            Self::Destination(_) | Self::SourceKind { .. } => None,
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
enum PlannedNode {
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
    const fn needed(&self) -> NodeState {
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

    refuse_unpublishable_spelling(destination)?;
    let ancestors = required_directories(destination);
    let (anchor, anchored) = anchor_for(destination)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    let chain = &ancestors[anchored.min(ancestors.len())..];
    let steps = plan_steps(destination, chain, &plan);
    let (descent, collisions) = preflight(&anchor, &steps)?;

    // The pre-state is read out of the same descent that inspected everything
    // else, so the recorded evidence describes what the attempt found rather
    // than a second, later look at the same name.
    let pre_state = destination_state(&anchor, &descent, chain.len())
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
    // says it is. Safe Publish never rolls back, so none of them can be reported
    // as a plain failure without discarding an external effect that already
    // happened and that nothing is going to undo. The outcome is carried out
    // with the refusal instead — every path it established included — so the
    // caller can say what is true: the effect stands and the record of it does
    // not.
    //
    // The wrapping is done once, here, rather than at each fallible step, so
    // there is no step whose refusal can be added later and quietly escape as a
    // plain failure.
    match admit_attempt(&record, content, registry) {
        Ok(finalized) => Ok(PublishOutcome { record, finalized }),
        Err(reason) => Err(PublishFailure::Unrecorded {
            outcome: record.outcome,
            reason: Box::new(reason),
        }),
    }
}

/// Preserves one attempt's body and admits its identity, in that order.
///
/// Split out from [`record_attempt`] so the persistence sequence is one
/// expression whose every refusal has the same meaning to its caller: the
/// destination has already been changed and this record did not happen.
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
    refuse_unpublishable_spelling(destination)?;
    let ancestors = required_directories(destination);
    let (anchor, anchored) = anchor_for(destination)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    let chain = &ancestors[anchored.min(ancestors.len())..];
    let (parents, leaf) = chain.split_at(chain.len().saturating_sub(1));
    let steps = plan_steps(destination, chain, &[]);

    let mut open: Vec<Option<Directory>> = steps.iter().map(|_| None).collect();
    for (index, ancestor) in parents.iter().enumerate() {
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
    let (parent, name) = match leaf.first() {
        Some(destination_path) => {
            let index = steps.len() - 1;
            let parent = descriptor(
                &anchor,
                &steps,
                &mut open,
                steps[index].parent,
                destination_path,
            )
            .map_err(PublishFailure::Destination)?;
            (parent, Some(steps[index].name.clone()))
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
/// The names are [`giwri_definition::ENGINE_RESERVED_CAPTURE_SEGMENTS`] — the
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
    descent: Descent,
) -> PublishAttemptOutcome {
    let mut created = Vec::new();
    match place_all(content, cache, anchor, steps, descent, &mut created) {
        Ok(()) => PublishAttemptOutcome::Created { created },
        Err(refusal) => PublishAttemptOutcome::Partial { created, refusal },
    }
}

fn place_all<P: PhysicalObjectStore>(
    content: &ContentStore<P>,
    cache: &MaterializationCache,
    anchor: &Directory,
    steps: &[Step],
    descent: Descent,
    created: &mut Vec<PathBuf>,
) -> Result<(), Refusal> {
    let Descent {
        mut open,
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
        let parent = descriptor(anchor, steps, &mut open, step.parent, &step.recorded)?;
        match &step.node {
            PlannedNode::Directory => {
                if parent
                    .create_directory(&step.name)
                    .refused_at(&step.recorded)?
                    == Created::Fresh
                {
                    created.push(step.recorded.clone());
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
    if placed.as_ref().err().is_none_or(FileCreation::created) {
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
    use crate::capture::capture;
    use crate::capture_walk::{CaptureBoundary, preserve_root};
    use crate::execution_view::aliases_beneath;
    use giwri_core::{
        ClockQuality, Interface, InvocationCause, ObservationTimestamp, PrincipalCandidates,
        TreeEntry, TreeRecord,
    };
    use giwri_definition::ProjectConfig;
    use giwri_store::AssumedDurable;
    use giwri_store::{
        DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry, RecordingDurability,
        RegistryFailPoint, verify,
    };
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
        )
    }

    fn config() -> ProjectConfig {
        ProjectConfig::parse("giwri_schema = \"0.3.0\"\n[project]\nname = \"p\"\n")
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

    /// Preserves the fixture project as an immutable tree.
    fn source(store: &Store, root: &Path) -> ContentDigest {
        let config = config();
        preserve_root(store, root, CaptureBoundary::new(&config.capture))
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

        let captured = capture(root.path(), &config(), authority(), &store, &registry)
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
    /// written wrong — and exactly why the refusal has to carry the effect out
    /// with it rather than reporting a bare encoding fault that reads as
    /// "nothing happened".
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
        let (outcome, reason) =
            unrecorded(&refused).expect("a post-mutation refusal carries its outcome");
        assert_eq!(failure(reason), "encoding");
        assert!(
            unrecorded(reason).is_none(),
            "the reason is the plain fault"
        );
        assert!(
            std::error::Error::source(reason).is_some(),
            "the plain fault carries its own cause"
        );
        assert!(
            !outcome.created().is_empty(),
            "the destination was created and the refusal must say so"
        );
        assert!(
            workspace.path().join("out/README.md").exists(),
            "the external effect had already happened; only the record did not"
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
        // and this one happened: `README.md` is at the destination below, and
        // safe Publish will not delete it. The refusal carries the outcome so
        // the caller can route the uncertainty it actually has.
        assert_eq!(failure(&refused), "unrecorded");
        let (outcome, reason) =
            unrecorded(&refused).expect("a post-mutation refusal carries its outcome");
        assert_eq!(failure(reason), "storage");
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

    /// The outcome and the underlying refusal an unrecorded attempt carries, or
    /// `None` for a refusal that reached the destination's state unchanged.
    ///
    /// Asked as a question rather than destructured at each site, so a test that
    /// expects one kind of refusal and gets another says so instead of failing
    /// an irrefutable pattern.
    fn unrecorded(error: &PublishFailure) -> Option<(&PublishAttemptOutcome, &PublishFailure)> {
        match error {
            PublishFailure::Unrecorded { outcome, reason } => Some((outcome, reason)),
            PublishFailure::Source(_)
            | PublishFailure::SourceKind { .. }
            | PublishFailure::Destination(_)
            | PublishFailure::Encoding(_)
            | PublishFailure::Storage(_) => None,
        }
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
        let continuation = giwri_core::ExecutionContinuationId::generate();
        let activation = giwri_core::ActivationId::generate();
        let executor = giwri_core::ExecutorInstanceId::generate();
        let caused = AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Boundary {
                continuation,
                activation,
            },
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
                r#""mode":"force""#.to_owned(),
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
