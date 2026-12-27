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
    Apply, Halted, MergeConflict, Projection, Transition, Unmanaged, is_project_root,
    preserve_destination, preserve_projection, projected, refuse_engine_root, residue, three_way,
    unmanaged,
};
use giwri_domain::AuthorityEnvelopeError;
use giwri_domain::ENGINE_STATE_DIRECTORY;
use giwri_domain::{
    AuthorityContext, ContentDigest, DigestDomain, PublishAttemptId, TreeEntryKind,
};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
    StoreErrorKind,
};
use giwri_threshold::anchored_walk::{Created, Directory, NodeCreation, NodeState};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

mod destination_approach;
mod records;
use destination_approach::{
    Approach, Descent, Presence, Step, approach, descriptor, destination_state, preflight,
};
pub use records::{
    Collision, DestinationEvidence, PublicationMode, PublishAttempt, PublishAttemptOutcome, Refusal,
};

/// The mode a published ordinary file carries.
const PUBLISHED_MODE: u32 = 0o644;
/// The mode a published file carries when the tree recorded its execute bit.
const PUBLISHED_EXECUTABLE_MODE: u32 = 0o755;

/// The one translation from a failed creation to a located refusal, so a
/// stopped attempt reports where it stopped without each call site restating
/// how to say so.
pub(crate) trait Refused<T> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal>;
}

impl<T> Refused<T> for io::Result<T> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|error| Refusal::at(path.to_path_buf(), error.to_string()))
    }
}

impl<T> Refused<T> for Result<T, NodeCreation> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|refusal| Refusal::at(path.to_path_buf(), refusal.error().to_string()))
    }
}

impl<T> Refused<T> for Result<T, CacheError> {
    fn refused_at(self, path: &Path) -> Result<T, Refusal> {
        self.map_err(|error| Refusal::at(path.to_path_buf(), error.to_string()))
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
        self.record.outcome()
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

    let record = PublishAttempt::new(
        PublishAttemptId::generate(),
        *source_tree,
        DestinationEvidence::new(destination.to_path_buf(), pre_state),
        PublicationMode::Safe,
        outcome,
        authority,
    );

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
        Err(reason) if record.outcome().mutated() => Err(PublishFailure::Unrecorded {
            outcome: Box::new(record.into_outcome()),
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
            return Err(PublishFailure::Destination(Refusal::at(
                ancestor.clone(),
                if found == NodeState::Absent {
                    "destination parent does not exist; create the directory, then publish again"
                        .to_owned()
                } else {
                    "destination parent is not a directory".to_owned()
                },
            )));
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
            collisions: vec![Collision::new(
                destination.to_path_buf(),
                pre_state,
                NodeState::File,
            )],
        }
    };

    record_attempt(
        PublishAttempt::new(
            PublishAttemptId::generate(),
            source,
            DestinationEvidence::new(destination.to_path_buf(), pre_state),
            PublicationMode::Safe,
            outcome,
            authority,
        ),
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
        unmanaged,
    } = reach(
        source_tree,
        base,
        destination,
        project_root,
        mode,
        content,
        cache,
    )?;

    let root = ancestry.destination();

    // 4. Resolve, purely. A conflict mutates nothing.
    let (transition, merged_result) =
        match resolve(mode, &target, based.as_ref(), &current, &unmanaged, content)? {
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
    let residue = sweep(root, destination, &current);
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
    unmanaged: &Unmanaged,
    content: &ContentStore<P>,
) -> Result<Resolution, PublishFailure> {
    match mode {
        PublicationMode::Safe | PublicationMode::Force => Ok(Resolution::Applicable(
            Transition::forced(target, based, current, unmanaged),
            None,
        )),
        PublicationMode::Merge => {
            let empty = Projection::new();
            let resolved = match three_way(based.unwrap_or(&empty), target, current, unmanaged) {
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
    /// What stands beside it that the projection does not describe.
    unmanaged: Unmanaged,
}

/// Resolves the operands, refuses a destination that is engine state, reaches
/// the destination, and preserves what is there — in that order, because each
/// step's refusal has to arrive before the next step's reading.
fn reach<P: PhysicalObjectStore>(
    source_tree: &ContentDigest,
    base: Option<&ContentDigest>,
    destination: &Path,
    project_root: &Path,
    mode: PublicationMode,
    content: &ContentStore<P>,
    cache: &MaterializationCache,
) -> Result<Reached, PublishFailure> {
    // 1. The operands, proven available, before anything external is touched.
    let target = projected(content, source_tree)?;
    let based = base.map(|base| projected(content, base)).transpose()?;

    // 2. The engine's own storage is not publishable destination state, and the
    //    refusal is *here* — before preservation, because a preservation walk
    //    over a destination containing the project would read the content store
    //    into itself before anything got around to refusing. A merge into the
    //    project's own root is the exception, because it reads and changes the
    //    paths its operands name and nothing else (§13.2, §14).
    let Approach {
        anchor,
        steps,
        chain,
    } = approach(destination, &[])?;
    let managed: Option<BTreeSet<PathBuf>> =
        (mode == PublicationMode::Merge && is_project_root(destination, project_root)).then(|| {
            let named = based.iter().chain([&target]);
            named.flat_map(Projection::keys).cloned().collect()
        });
    if managed.is_none() {
        refuse_engine_root(destination, &project_root.join(ENGINE_STATE_DIRECTORY))
            .map_err(PublishFailure::Destination)?;
    }

    // The ancestor chain is reached create-only, exactly as safe Publish
    // reaches it: creating a missing parent displaces nothing, so it owes no
    // preservation and needs no separate walk.
    let (mut descent, collisions) = preflight(&anchor, &steps)?;
    let pre_state = destination_state(&anchor, &descent, chain)
        .refused_at(destination)
        .map_err(PublishFailure::Destination)?;
    if let Some(collision) = collisions.first() {
        return Err(PublishFailure::Destination(Refusal::at(
            collision.path().to_path_buf(),
            format!(
                "a {} is here and a displacing Publish needs a directory",
                collision.found()
            ),
        )));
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
    let mut preserved = None;
    let mut current = Projection::new();
    let mut beside = Unmanaged::new();
    if pre_state != NodeState::Absent {
        let root = held(&anchor, &descent.open, deepest);
        let digest = preserve_destination(content, root, destination, managed.as_ref())
            .map_err(|error| {
                PublishFailure::Destination(Refusal::at(
                    destination.to_path_buf(),
                    format!(
                        "its current state could not be preserved, so nothing was displaced: {error}"
                    ),
                ))
            })?
            .digest();
        current = projected(content, &digest)?;
        beside = unmanaged(root, &current)
            .refused_at(destination)
            .map_err(PublishFailure::Destination)?;
        preserved = Some(digest);
    }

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
        unmanaged: beside,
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
fn sweep(root: &Directory, destination: &Path, current: &Projection) -> Vec<PathBuf> {
    let mut reported = Vec::new();
    // Deliberately a fallback rather than a propagation, and reachable only if
    // it were not: the destination has already been listed in full by the
    // preservation that ran before this, so a directory this cannot enumerate
    // is a directory the attempt was already refused at. What a fallback would
    // mean here is "no residue was found", which sweeps nothing and reports
    // nothing — and leaving residue alone is this function's own safe answer,
    // the one it gives for every node whose owner may still be running.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    for name in residue(root, current).unwrap_or_default() {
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
        PublishAttempt::new(
            PublishAttemptId::generate(),
            recorded.source,
            DestinationEvidence::new(recorded.destination.to_path_buf(), recorded.pre_state),
            recorded.mode,
            recorded.outcome,
            authority,
        )
        .with_displacing_state(recorded.preserved, recorded.merged),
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
    placed.map_err(|refusal| Refusal::at(recorded.to_path_buf(), refusal.error().to_string()))
}

#[cfg(test)]
#[path = "publish/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "publish/unwinding.rs"]
mod unwinding;
