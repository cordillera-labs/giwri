//! Operator-invoked reclamation of provider cache residency: which
//! engine-held realization *content* is structurally safe to stop holding, and
//! the release itself.
//!
//! Two providers hold content beyond the Waking that used it, in two shapes,
//! for two different reasons:
//!
//! ```text
//! <project>/.giwri/runtime/nix-held-roots/<resolution id>   -> /nix/store/<output>
//! <project>/.giwri/runtime/roots/<flattened manifest>       (a materialized tree)
//! ```
//!
//! The first is a garbage-collection root into a store this engine does not
//! own: releasing it frees nothing by itself and merely stops asking the host
//! to keep the output. The second is a tree this engine wrote and can delete.
//! Neither is a durable record, and nothing here reads, rewrites, or removes
//! one — history is untouched on every path through this module.
//!
//! # What may be released, and why that is a decision rather than a deduction
//!
//! `docs/retention-residency-and-archive-semantics.md` §7.3 left reclaiming
//! complete provider cache entries open. The owner settled it on 2026-09-03:
//! reconstructibility is **reference-level**. A durable result keeps the
//! authored reference and the provider-native identity, and under ordinary
//! circumstances those re-realize the same environment; bit-identical
//! re-realization is not a release precondition, and holding content forever
//! is not the default. What survives of the original stance is exact and is
//! enforced here:
//!
//! > Release is never silent, never automatic, and never able to unpin content
//! > a live Waking depends on; history's records never change.
//!
//! So there is no timer, no daemon, and no configuration key. An operator
//! names a threshold and asks, in as many words.
//!
//! # Evidence counts permissively toward holding and strictly toward releasing
//!
//! Any readable evidence protects content — a rival result's Wakings and an
//! unauthorized result's Wakings included. Only cleanly decoded evidence ages
//! an entry toward release. An undecodable record or a cache entry no record
//! explains holds its content, loudly, and says which record or entry did it.
//!
//! Operation-level result rivalry, which
//! [`crate::runtime_resolution::provider_operations`] refuses, is simply not a
//! difficulty here. Parallel results carry unique identities and pin their own
//! references; nothing needs reconciling. Eligibility computes over the
//! **union** of all claimant results and their Wakings, through
//! [`crate::runtime_resolution::survey_provider_operations`].
//!
//! # The three questions asked of one held entry
//!
//! 1. **Not live.** No Waking naming any claimant result of the entry's
//!    operation lacks a `WakingResult`, asked through
//!    [`crate::instance_recovery::unreported_wakings`] — the same predicate the
//!    frontier asks, so the two can never disagree about whether a payload
//!    might still be running. The window between a durable `RuntimeResolution`
//!    and the first Waking, where no Waking exists to be unreported, is
//!    protected by question 2 instead: an operation with no Waking ages by its
//!    own `authorized_at`, and where not even a result claims it yet — the
//!    window a realization of any duration sits in — by the newer of that and
//!    the stamp the filesystem put on the entry the provider wrote.
//! 2. **Idle.** The newest `authorized_at` across every Waking naming any
//!    claimant result — or, when no Waking ever did, the operation's own,
//!    taken together with the entry's own filesystem stamp for as long as no
//!    result claims the operation — is older than the operator's threshold.
//!    Arithmetic saturates; a reading from the future or at the representable
//!    extremes is unusable and holds.
//!    Clock quality is reported per entry and **gates nothing**: every
//!    production stamp today is [`ClockQuality::Unknown`], so gating on it
//!    would make this verb a permanent no-op.
//! 3. **Evidence readable**, per the rule above.
//!
//! # Grouping, and why `readlink` is the authority for Nix
//!
//! Several operations may realize one store output, and each holds its own
//! link. Releasing one of them frees nothing, so the unit is the **output**:
//! every link naming it must be individually eligible, and a release removes
//! them together.
//!
//! The grouping key is the link's own target, not the recorded identity. Only
//! `readlink` answers for the two states a record cannot see — a link whose
//! operation failed *after* `nix build` wrote it, and a link whose output the
//! host has already collected. The recorded identity, where there is one,
//! corroborates; a disagreement, or an entry that is not a symlink at all, is
//! held and reported rather than guessed at.
//!
//! OCI groups by the materialized root directory, and the comparison flattens
//! the recorded identity rather than un-flattening the directory name: the
//! flattening has no safe inverse, and inventing one would let a crafted name
//! be read as a digest.
//!
//! # Why the destructive part happens outside the registry handle
//!
//! redb offers no read-only open, so both forms take the project's one
//! exclusive registry handle. Under it, `apply` recomputes eligibility from
//! scratch — any earlier plan output is advisory — and then *renames* each
//! releasable entry to an engine-private `releasing.<pid>.<sequence>` name,
//! which is O(1) per entry. The handle is dropped, and only then are the
//! renamed entries deleted, so a multi-gigabyte removal never sits under a
//! project-wide lock.
//!
//! Every failure leaves convergent state. A rename or removal that is refused
//! leaves the entry for the next invocation to re-encounter; a link group only
//! partly released frees nothing, and the report says so per group rather than
//! claiming a release that did not happen.
//!
//! # What this deliberately does not do
//!
//! It does not touch `blobs/`, release any durable record, sweep the
//! provider's own `.partial.` residue (that sweep is
//! [`crate::hermetic_blob_cache::BlobCache::open`]'s, and the plan form must
//! not trigger it by constructing one), or remove an entry no record explains.
//! Undecodable evidence and recordless entries are reported and held; handling
//! them is `DEFERRED.md`'s, not this module's.

use crate::capture::ProjectAnchor;
use crate::engine_private_location::EnginePrivateLocation;
use crate::exec_records::{Waking, WakingResultFacts};
use crate::hermetic_blob_cache::{ROOTS, flattened_name, is_dead_residue, is_partial};
use crate::hermetic_provider::{HELD_ROOTS, NIX_REALIZATION_CLASS, REALIZATION_CLASS};
use crate::instance_recovery::{RecoveryFailure, tolerantly_recorded_family, unreported_wakings};
use crate::name_acquisition::{HostMutations, Mutations, acquire, release, vacate};
use crate::runtime_realization::{RealizationFacts, RealizationIdentity};
use crate::runtime_resolution::{ProviderSurvey, SurveyedResult, survey_provider_operations};
use giwri_definition::{OciImmutability, OciReference};
use giwri_domain::{ClockQuality, EnginePrivateRoot, ObservationTimestamp, RecordId, RecordKind};
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry};
use giwri_threshold::anchored_walk::{AnchoredDirectory, Directory, NodeIdentity, NodeState};
use posix::fcntl::Flock;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Where both provider adapters keep their engine-private storage, beneath the
/// engine-private root.
pub(crate) const RUNTIME_DIRECTORY: &str = "runtime";

/// Milliseconds in one day, which is the only unit an operator states a
/// threshold in.
const MILLISECONDS_PER_DAY: i64 = 86_400_000;

/// The prefix an entry wears between being decided releasable and being gone.
///
/// Deliberately not a name any adapter writes or reads: an entry wearing it is
/// no longer held by anything, and the next invocation removes it whether or
/// not this one survived to.
const RELEASING: &str = "releasing.";

/// The per-process counter that makes every staged name unique.
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// The provider whose residency one entry belongs to.
pub const NIX_PROVIDER: &str = "nix";

/// The provider whose residency one entry belongs to.
pub const OCI_PROVIDER: &str = "oci";

/// A Waking naming a claimant result has no terminal fact: the payload may
/// still be running against this content.
pub const WAKING_UNREPORTED: &str = "waking_unreported";

/// The newest evidence is younger than the operator's threshold.
pub const NOT_IDLE: &str = "not_idle";

/// An unfinished transfer another process is still writing.
pub const IN_FLIGHT_WORKSPACE: &str = "in_flight_workspace";

/// A record this build could not read stands between the scan and an answer.
pub const EVIDENCE_UNDECODABLE: &str = "evidence_undecodable";

/// No durable record explains this entry.
pub const NO_RECORD: &str = "no_record";

/// The link's target and the recorded realization identity disagree.
pub const IDENTITY_DISAGREEMENT: &str = "identity_disagreement";

/// A held-root entry that is not a symlink, or a materialized root that is not
/// a directory.
pub const UNEXPECTED_ENTRY: &str = "unexpected_entry";

/// A timestamp too extreme, or too far in the future, to measure an age from.
pub const TIMESTAMP_UNUSABLE: &str = "timestamp_unusable";

/// Part of an output's link group could not be released, so the group frees
/// nothing and every link in it stays.
pub const GROUP_INCOMPLETE: &str = "group_incomplete";

/// The filesystem refused to move a moved-aside link of an incomplete group
/// back to the name it held under; the next invocation clears it.
pub const RESTORE_REFUSED: &str = "restore_refused";

/// The filesystem refused to remove a staged entry; the next invocation
/// retries it.
pub const REMOVAL_REFUSED: &str = "removal_refused";

/// The entry standing at an assessed name is no longer the object that was
/// assessed. Nothing of it is moved aside or removed, and the next invocation
/// assesses whatever is there now on its own evidence.
pub const ENTRY_REPLACED: &str = "entry_replaced";

/// Where the two provider adapters keep engine-private realization content for
/// the project rooted at `project_root`.
///
/// Stated once, here, because the completeness of a reclamation scan depends
/// on this directory sitting beside the one per-project registry that explains
/// it: a scan that read some other project's cache would hold or release
/// against the wrong history.
///
/// The answer is a *split* rather than a joined pathname, because the two
/// halves carry different authority: `project_root` is the operator's own claim
/// and is resolved the ordinary way, while `.giwri/runtime` is composed here out
/// of this crate's constants and may not pass through a symbolic link at any
/// component. See [`EnginePrivateLocation`].
#[must_use]
pub fn provider_cache_root(project_root: &Path) -> EnginePrivateLocation {
    EnginePrivateLocation::beneath(
        project_root,
        Path::new(EnginePrivateRoot::giwri_state().location().as_str()).join(RUNTIME_DIRECTORY),
    )
}

/// The same location, beneath the project this invocation is *holding*.
///
/// Reclamation renames and then recursively removes what it finds beneath this
/// anchor. Every descriptor guard below it contains that operation within
/// whatever directory the anchor opened — which is worth nothing if the anchor
/// opened the wrong directory, and a pathname resolved again after the project
/// was established is exactly how it comes to. See
/// [`ProjectAnchor::descriptor_path`].
#[must_use]
pub fn provider_cache_root_anchored(anchored: &ProjectAnchor) -> EnginePrivateLocation {
    provider_cache_root(&anchored.descriptor_path())
}

/// The same location, beneath an engine-private root the caller already holds.
pub(crate) fn provider_cache_beneath(engine_root: &Path) -> EnginePrivateLocation {
    EnginePrivateLocation::beneath(engine_root, RUNTIME_DIRECTORY)
}

/// How long an entry's newest evidence must be, before an operator is willing
/// to stop holding its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleThreshold {
    days: u32,
}

impl IdleThreshold {
    /// The threshold an operator who states none is asking for.
    pub const DEFAULT_DAYS: u32 = 7;

    /// The threshold of `days`.
    ///
    /// # Errors
    ///
    /// Returns [`ReclamationRefusal::IdleThresholdZero`] for `0`. Zero days is
    /// "release everything the moment it exists", which is the automatic
    /// behaviour this whole surface exists not to have; an operator who means
    /// it has to mean it about a real interval.
    pub const fn of_days(days: u32) -> Result<Self, ReclamationRefusal> {
        if days == 0 {
            return Err(ReclamationRefusal::IdleThresholdZero);
        }
        Ok(Self { days })
    }

    /// The threshold an operator who states none is asking for.
    #[must_use]
    pub const fn default_threshold() -> Self {
        Self {
            days: Self::DEFAULT_DAYS,
        }
    }

    /// How many days it is.
    #[must_use]
    pub const fn days(self) -> u32 {
        self.days
    }

    /// The same interval in milliseconds, which is what a timestamp is in.
    const fn milliseconds(self) -> i64 {
        (self.days as i64).saturating_mul(MILLISECONDS_PER_DAY)
    }
}

/// What an operator asked for that this surface will not do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReclamationRefusal {
    /// `--idle-days 0`.
    IdleThresholdZero,
}

impl ReclamationRefusal {
    /// The stable code this refusal is reported under.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::IdleThresholdZero => "reclaim_idle_threshold_refused",
        }
    }
}

impl fmt::Display for ReclamationRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IdleThresholdZero => f.write_str(
                "an idle threshold of zero days would release content the moment it stopped \
                 being used, which is the automatic reclamation this surface exists not to \
                 perform; state the interval you mean",
            ),
        }
    }
}

/// Which of the two forms produced a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReclamationForm {
    /// Computed and reported; nothing on disk changed.
    Plan,
    /// Recomputed and acted on.
    Apply,
}

impl ReclamationForm {
    /// The stable keyword this form is reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Apply => "apply",
        }
    }
}

/// Where one entry stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// A plan's verdict: this entry could be released.
    Releasable,
    /// A plan's verdict: this entry stays, for the stated reasons.
    Held,
    /// An apply's outcome: this entry is gone.
    Released,
    /// An apply's outcome: this entry stays, for the stated reasons.
    Retained,
}

impl Disposition {
    /// The stable keyword this disposition is reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Releasable => "releasable",
            Self::Held => "held",
            Self::Released => "released",
            Self::Retained => "retained",
        }
    }
}

/// How exactly the authored reference re-obtains what an entry holds.
///
/// Annotation, never a gate. The owner's decision is that reference-level
/// reconstructibility is sufficient for release; an operator who wants to know
/// which entries are stronger than that gets told, and nothing behaves
/// differently either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reconstruction {
    /// The authored reference pins an exact digest, so re-realization obtains
    /// the identical content or truthfully refuses.
    DigestPinned,
    /// The authored reference names content that may since have moved. Under
    /// ordinary circumstances it re-realizes the same environment; nothing
    /// here promises it must.
    Reference,
}

impl Reconstruction {
    /// The stable keyword this class is reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::DigestPinned => "digest-pinned",
            Self::Reference => "reference",
        }
    }
}

/// One stated reason an entry is not being released.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoldReason {
    code: &'static str,
    detail: String,
}

impl HoldReason {
    /// The reason `code`, explained by `detail`.
    #[must_use]
    pub fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// The stable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// What it says, for a person.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for HoldReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

/// One unit of provider residency, and what is to become of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReclamationEntry {
    provider: &'static str,
    key: String,
    holds: Vec<String>,
    disposition: Disposition,
    reasons: Vec<HoldReason>,
    reconstruction: Reconstruction,
    clock: ClockQuality,
    idle_ms: Option<i64>,
}

impl ReclamationEntry {
    /// Which provider holds it.
    #[must_use]
    pub const fn provider(&self) -> &'static str {
        self.provider
    }

    /// What the entry is *about*: the store output several links may name, or
    /// the materialized root directory.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The cache entries that go together, by name beneath their directory.
    #[must_use]
    pub fn holds(&self) -> &[String] {
        &self.holds
    }

    /// Where it stands.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// Why it is not being released, when it is not.
    #[must_use]
    pub fn reasons(&self) -> &[HoldReason] {
        &self.reasons
    }

    /// How exactly the authored reference re-obtains it.
    #[must_use]
    pub const fn reconstruction(&self) -> Reconstruction {
        self.reconstruction
    }

    /// What the clock that stamped its newest evidence said about itself.
    ///
    /// Reported, never consulted.
    #[must_use]
    pub const fn clock(&self) -> ClockQuality {
        self.clock
    }

    /// The stable keyword that clock quality is named by — the same spelling
    /// a durable record uses, never a second one.
    #[must_use]
    pub fn clock_keyword(&self) -> &'static str {
        crate::record_encoding::clock_keyword(ObservationTimestamp::new(0, self.clock))
    }

    /// How long since its newest evidence, when that could be measured.
    #[must_use]
    pub const fn idle_ms(&self) -> Option<i64> {
        self.idle_ms
    }

    /// Whether this entry names `code` among its reasons.
    #[must_use]
    pub fn held_for(&self, code: &str) -> bool {
        self.reasons.iter().any(|reason| reason.code == code)
    }
}

/// What one invocation found, and did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReclamationReport {
    form: ReclamationForm,
    idle_days: u32,
    entries: Vec<ReclamationEntry>,
}

impl ReclamationReport {
    /// Which form produced it.
    #[must_use]
    pub const fn form(&self) -> ReclamationForm {
        self.form
    }

    /// The threshold it was computed against.
    #[must_use]
    pub const fn idle_days(&self) -> u32 {
        self.idle_days
    }

    /// Every entry, in provider then key order.
    #[must_use]
    pub fn entries(&self) -> &[ReclamationEntry] {
        &self.entries
    }

    /// How many entries stand at `disposition`.
    #[must_use]
    pub fn counted(&self, disposition: Disposition) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.disposition == disposition)
            .count()
    }

    /// The entry whose key is `key`, for a caller that knows what it is
    /// looking for.
    #[must_use]
    pub fn entry(&self, key: &str) -> Option<&ReclamationEntry> {
        self.entries.iter().find(|entry| entry.key == key)
    }
}

/// Why a reclamation invocation could not produce a report at all.
#[derive(Debug)]
pub enum ReclamationError {
    /// Storage could not answer, so what is held is unknown rather than
    /// releasable.
    Unreadable(RecoveryFailure),
    /// The exclusive hold that serializes this work against provider writes
    /// could not be established, so nothing was assessed and nothing was
    /// staged.
    Unsynchronized(io::Error),
}

impl fmt::Display for ReclamationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(failure) => write!(
                f,
                "the recorded history that explains this cache could not be read, so nothing \
                 may be released: {failure}"
            ),
            Self::Unsynchronized(error) => write!(
                f,
                "the exclusive hold that keeps this reclamation from overlapping a provider \
                 write could not be taken, so nothing was assessed and nothing was staged: \
                 {error}"
            ),
        }
    }
}

impl std::error::Error for ReclamationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable(failure) => Some(failure),
            Self::Unsynchronized(error) => Some(error),
        }
    }
}

impl From<RecoveryFailure> for ReclamationError {
    fn from(value: RecoveryFailure) -> Self {
        Self::Unreadable(value)
    }
}

/// What an apply decided, staged out of the way and waiting to be deleted.
///
/// The split is the whole point: everything up to and including the renames
/// happened under the project's exclusive registry handle, and
/// [`Self::remove`] is what happens after the caller has dropped it.
#[derive(Debug)]
pub struct StagedReclamation {
    report: ReclamationReport,
    staged: Vec<StagedRemoval>,
    /// The exclusive hold taken before the assessment, carried here so it
    /// outlives the registry handle the caller drops before
    /// [`Self::remove`] — see [`RECLAMATION_LOCK`]. Absent only where the cache
    /// could not be opened at all, which is also the case where nothing was
    /// staged.
    #[expect(
        dead_code,
        reason = "the hold is the value; dropping it at the end of the removal is its whole use"
    )]
    held: Option<Flock<File>>,
}

/// One renamed entry, and the report entry that will say what became of it.
#[derive(Debug)]
struct StagedRemoval {
    /// The report entry a failed removal downgrades, absent for an entry an
    /// earlier invocation staged and this one merely finishes.
    entry: Option<usize>,
    entry_name: HeldEntry,
}

impl StagedReclamation {
    /// What was decided, before anything was deleted.
    #[must_use]
    pub const fn decided(&self) -> &ReclamationReport {
        &self.report
    }

    /// Deletes every staged entry and states what became of each.
    ///
    /// Called with the registry handle already dropped. A removal the
    /// filesystem refuses is reported rather than retried here: the entry
    /// keeps its engine-private name, holds nothing, and the next invocation
    /// removes it.
    #[must_use]
    pub fn remove(self) -> ReclamationReport {
        self.removing(&HostMutations)
    }

    /// The same removal over a stated seam, which is how the tests reach the
    /// refusals no permission they can set would provoke.
    fn removing(mut self, ops: &dyn Mutations) -> ReclamationReport {
        for removal in &self.staged {
            let removed = removal.entry_name.remove(ops);
            if let (Err(error), Some(entry)) = (
                removed,
                removal
                    .entry
                    .and_then(|index| self.report.entries.get_mut(index)),
            ) {
                {
                    entry.disposition = Disposition::Retained;
                    entry.reasons.push(HoldReason::new(
                        REMOVAL_REFUSED,
                        format!(
                            "{} could not be removed: {error}",
                            removal.entry_name.display()
                        ),
                    ));
                }
            }
        }
        self.report
    }
}

/// Reports which provider cache residency beneath `cache_root` is structurally
/// safe to release, without changing anything.
///
/// The caller holds the project's exclusive registry handle. Nothing here
/// writes, creates a directory, or constructs a
/// [`crate::hermetic_blob_cache::BlobCache`] — whose opening sweep is
/// destructive, and whose residue this form must leave exactly as it found it.
///
/// # Errors
///
/// Returns [`ReclamationError::Unreadable`] when storage could not answer.
pub fn plan_reclamation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    cache_root: &EnginePrivateLocation,
    threshold: IdleThreshold,
    now: ObservationTimestamp,
) -> Result<ReclamationReport, ReclamationError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let (assessed, _) = assess_cache(content, registry, cache_root, threshold, now)?;
    Ok(ReclamationReport {
        form: ReclamationForm::Plan,
        idle_days: threshold.days(),
        entries: assessed.into_iter().map(Assessed::planned).collect(),
    })
}

/// The exclusive hold a staging reclamation owns from the assessment through
/// the removal, or nothing at all where there is no cache to hold.
///
/// # Why a refused lock is a refusal and not a shrug
///
/// Everything between reading what stands in the cache and deleting it is one
/// stretch no other GIWRI process may write into, and this lock is the only
/// thing that makes that true. Provider writes take the same lock in shared
/// mode through [`hold_for_provider_write`], so a writer that holds it and a
/// reclamation that could not get it are not two processes being careful — they
/// are the exact race the protocol exists to prevent, with one side unaware.
///
/// The earlier shape discarded both failures with `ok()` and carried an
/// `Option` forward, and nothing downstream consulted it: [`stage`] renamed
/// every releasable entry and [`StagedReclamation::remove`] deleted them
/// afterwards whether the hold was `Some` or `None`. So the one condition under
/// which the work is unsafe was the one condition that changed nothing about
/// whether it ran. A refusal to open or lock the entry is an actionable fault —
/// a lock name that is a directory or a symbolic link, a filesystem that
/// refuses the open, a wait interrupted — and hiding it also hid the fault.
///
/// The cache that will not open is the one case that legitimately proceeds
/// without a hold, and it proceeds to stage nothing. A lock refused on a cache
/// that *did* open is the case that stops the operation, and the two are kept
/// apart deliberately: the first is an answer about the cache and the second is
/// the absence of the only guarantee the work needs.
fn exclusive_hold(
    cache_root: &EnginePrivateLocation,
) -> Result<Option<Flock<File>>, ReclamationError> {
    // A cache root that will not open is the case that legitimately proceeds
    // without a hold, and it proceeds to do nothing: `assess_cache` opens the
    // same location by the same anchored rules a moment later and answers with
    // an empty assessment when it cannot, so a staging that reaches here with
    // no hold has nothing to stage and stages nothing. That covers both the
    // project that has never run a provider and the engine-private path
    // somebody substituted a link at — the second refuses to be followed, which
    // is the anchoring doing its job rather than a synchronization failure.
    let Ok(cache) = cache_root.create() else {
        return Ok(None);
    };
    // The lock is a different matter. The cache opened, so there is something
    // to assess and something a provider could be writing into it, and the one
    // thing that would have kept the two apart was refused.
    cache
        .lock(OsStr::new(RECLAMATION_LOCK), true)
        .map(Some)
        .map_err(ReclamationError::Unsynchronized)
}

/// Recomputes eligibility from scratch and renames every releasable entry out
/// of the adapters' way, ready to be deleted once the caller has dropped the
/// registry handle.
///
/// Any earlier plan output is advisory and is not consulted: a Waking
/// authorized between the two invocations keeps its content.
///
/// # Errors
///
/// Returns [`ReclamationError::Unreadable`] when storage could not answer, and
/// [`ReclamationError::Unsynchronized`] when the exclusive hold this work is
/// only safe beneath could not be taken — see [`exclusive_hold`].
pub fn stage_reclamation<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    cache_root: &EnginePrivateLocation,
    threshold: IdleThreshold,
    now: ObservationTimestamp,
) -> Result<StagedReclamation, ReclamationError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let held = exclusive_hold(cache_root)?;
    let (assessed, abandoned) = assess_cache(content, registry, cache_root, threshold, now)?;
    Ok(stage(assessed, abandoned, threshold, held, &HostMutations))
}

/// The staging itself, over an already-assessed cache.
///
/// `ops` is the seam every move and unlink of the staging goes through. It is a
/// parameter because the invariant this function protects most loudly — a group
/// frees nothing until it frees everything — is reachable only when one sibling
/// of a group moves and another does not, and every link of one group shares a
/// directory, so no permission this test suite can set refuses one move without
/// refusing them all. The production caller passes
/// [`crate::name_acquisition::HostMutations`] and nothing else does.
/// Takes every link of one group aside, and says which refusal — if any —
/// stopped it.
///
/// Answers the first refusal and everything that did move, because the group is
/// the unit: a group frees nothing until it frees everything, so what moved
/// under a refusal is what the caller has to move back.
fn take_the_group<'a>(
    paths: &'a [HeldEntry],
    ops: &dyn Mutations,
) -> (Option<HoldReason>, Vec<(&'a HeldEntry, OsString)>) {
    let mut refused: Option<HoldReason> = None;
    let mut renamed: Vec<(&HeldEntry, OsString)> = Vec::with_capacity(paths.len());
    for path in paths {
        // The name is minted once and used twice: renaming to one name and
        // then deleting another would leave every release half-done.
        let staging = staging_beside();
        // The identity is confirmed here rather than at assessment time only,
        // because the whole window this closes opens after the assessment: a
        // name decided releasable and then replaced would otherwise be renamed
        // into the staging name and recursively removed as though the decision
        // had been about the replacement. The confirmation alone does not close
        // it — the take does, by re-proving under a name nothing is racing for
        // — and this reading is what gives that proof something to compare to.
        let moved = path
            .confirm_identity()
            .map_err(|error| replaced(path, &format!(": {error}")))
            .and_then(|assessed| match path.take(assessed, &staging, ops) {
                // Taken and proved under the staging name: the entry that
                // moved is the entry the decision was about.
                Ok(true) => Ok(()),
                // Taken, not ours, and put back exactly where it was found.
                Ok(false) => Err(replaced(path, "")),
                Err(error) => Err(HoldReason::new(
                    GROUP_INCOMPLETE,
                    format!(
                        "{} could not be moved aside, so nothing this entry holds is released \
                         and the next invocation retries it: {error}",
                        path.display()
                    ),
                )),
            });
        match moved {
            Ok(()) => renamed.push((path, staging)),
            Err(reason) => {
                refused.get_or_insert(reason);
            }
        }
    }
    (refused, renamed)
}

/// The one wording for an entry that is no longer what was assessed, `said`
/// carrying whatever the operating system added.
fn replaced(path: &HeldEntry, said: &str) -> HoldReason {
    HoldReason::new(
        ENTRY_REPLACED,
        format!(
            "{} is no longer the entry that was assessed, so nothing this entry holds is \
             released and the next invocation assesses what stands there now{said}",
            path.display()
        ),
    )
}

fn stage(
    assessed: Vec<Assessed>,
    abandoned: Vec<HeldEntry>,
    threshold: IdleThreshold,
    held: Option<Flock<File>>,
    ops: &dyn Mutations,
) -> StagedReclamation {
    // An entry an earlier invocation renamed and could not delete holds
    // nothing and explains nothing. It goes, whoever staged it.
    let mut staged: Vec<StagedRemoval> = abandoned
        .into_iter()
        .map(|entry_name| StagedRemoval {
            entry: None,
            entry_name,
        })
        .collect();
    let mut entries = Vec::with_capacity(assessed.len());

    for assessment in assessed {
        let index = entries.len();
        let Assessed { mut entry, paths } = assessment;
        if entry.disposition == Disposition::Held {
            entry.disposition = Disposition::Retained;
            entries.push(entry);
            continue;
        }

        let (refused, renamed) = take_the_group(&paths, ops);

        if let Some(reason) = refused {
            // The group frees nothing, so nothing of it is removed and nothing
            // of it stays moved aside: a sibling that did move is moved back,
            // under the name whose target the host still honours as a hold.
            // Leaving it renamed would unpin exactly the content the report is
            // about to say was not released, and the next invocation would
            // delete it as residue.
            entry.disposition = Disposition::Retained;
            entry.reasons.push(reason);
            for (path, staging) in renamed {
                let restored = path
                    .directory
                    .proven()
                    .and_then(|held| ops.rename(held, &staging, &path.name));
                if let Err(error) = restored {
                    entry.reasons.push(HoldReason::new(
                        RESTORE_REFUSED,
                        format!(
                            "{} was moved aside and could not be moved back from {}, so this \
                             link pins nothing until the next invocation clears it: {error}",
                            path.display(),
                            staging.to_string_lossy()
                        ),
                    ));
                }
            }
        } else {
            entry.disposition = Disposition::Released;
            // Observed afresh under the staging name: a rename moves the
            // node's own change time, so the identity assessed under the old
            // name would refuse the very entry this staging just created.
            staged.extend(renamed.into_iter().map(|(entry, name)| StagedRemoval {
                entry: Some(index),
                entry_name: HeldEntry::observed(&entry.directory, name),
            }));
        }
        entries.push(entry);
    }

    StagedReclamation {
        report: ReclamationReport {
            form: ReclamationForm::Apply,
            idle_days: threshold.days(),
            entries,
        },
        staged,
        held,
    }
}

/// The name of the lock that serializes GIWRI's own writers with GIWRI's own
/// reclamation, beside the two provider directories rather than inside either.
///
/// # What this lock is, and what it is not
///
/// It is an advisory `flock` between cooperating GIWRI processes, and that is
/// the whole of its claim. Reclamation takes it exclusively for the entire
/// staging *and* removal — including the stretch after the project's registry
/// handle is deliberately dropped, which is precisely the stretch the handle
/// stopped covering — and every provider write beneath the cache takes it
/// shared, so many realizations proceed together and none of them proceeds
/// while an eligible entry is being moved aside and deleted.
///
/// It is not a defence against an adversary. `docs/execution-sandbox-isolation.md`
/// states the threat model, and a same-user actor is outside it: such an actor
/// need not ask for the lock, and nothing here pretends otherwise. What is
/// closed is the ordinary race this engine can actually create — its own
/// concurrent invocations — which is the race the identity proofs alone could
/// only detect after the fact.
pub(crate) const RECLAMATION_LOCK: &str = ".giwri-reclamation.lock";

/// The shared hold a provider takes while it writes beneath the cache.
///
/// # Errors
///
/// Returns the operating system's refusal of the anchored open or of the lock.
pub(crate) fn hold_for_provider_write(
    cache_root: &EnginePrivateLocation,
) -> std::io::Result<Flock<File>> {
    cache_root
        .create()?
        .lock(OsStr::new(RECLAMATION_LOCK), false)
}

/// Whether the object now under `staging` is the one that was assessed.
///
/// Compared without the change time, and only here: the caller's own acquire
/// has just renamed the object, and a rename moves the change time by
/// definition — requiring it to match would be requiring the caller not to have
/// done what it just did. The change time still does its full work in
/// [`HeldEntry::confirm_identity`]'s reading taken before the move, which this
/// one stands beside rather than replaces. `assessed` comes from that reading,
/// so there is no case here where nothing was assessed at all.
fn moved_is(held: &Directory, staging: &OsStr, assessed: NodeIdentity) -> bool {
    held.entry_identity(staging)
        .ok()
        .flatten()
        .is_some_and(|moved| moved.same_object(&assessed))
}

/// The engine-private name one entry wears between being decided releasable and
/// being gone. No adapter writes or reads it, and no two writes anywhere share
/// one.
fn staging_beside() -> OsString {
    OsString::from(format!(
        "{RELEASING}{}.{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ))
}

/// One assessed unit of residency: what the report will say, and what would
/// have to be renamed to make it true.
struct Assessed {
    entry: ReclamationEntry,
    paths: Vec<HeldEntry>,
}

/// One entry beneath a directory whose ancestry remains held and verified,
/// together with the kernel identity it was observed with.
///
/// The identity is what makes the name safe to act on later. Anchoring proves
/// that every component *above* this entry is still the directory the walk
/// descended; it proves nothing whatever about the entry itself, which a
/// concurrent writer may unlink and recreate between the moment reclamation
/// decided this name was releasable and the moment it renames or removes it.
/// Carrying the assessed identity closes that window: the object at the name
/// must still be the object the decision was about, or the decision does not
/// apply to it.
#[derive(Debug, Clone)]
struct HeldEntry {
    directory: Arc<AnchoredDirectory>,
    name: OsString,
    /// What stood at `name` when it was observed, absent when it could not be
    /// observed at all. Absence is a refusal rather than a permission: an
    /// entry whose identity was never established can never be shown to be
    /// unchanged, so nothing destructive may run against it.
    identity: Option<NodeIdentity>,
}

impl HeldEntry {
    /// The entry standing at `name` beneath `directory`, identity and all.
    fn observed(directory: &Arc<AnchoredDirectory>, name: OsString) -> Self {
        let identity = directory.entry_identity(&name).ok().flatten();
        Self {
            directory: Arc::clone(directory),
            name,
            identity,
        }
    }

    /// Refuses unless the name still holds the object that was assessed.
    ///
    /// The strength of the question is the node's own — a directory need only
    /// still be the same object, because its own change time moves whenever
    /// anything is added to or taken out of it, while a symbolic link or a
    /// file must still carry the change time it was seen with. That rule lives
    /// in [`NodeIdentity::still_the_same`] rather than here, so that the
    /// reclamation guard and the walk's own pre-removal guard cannot drift
    /// apart.
    fn confirm_identity(&self) -> std::io::Result<NodeIdentity> {
        let Some(assessed) = self.identity else {
            return Err(std::io::Error::other(
                "this entry was never observed, so nothing proves what stands here now",
            ));
        };
        if !self
            .directory
            .entry_identity(&self.name)?
            .is_some_and(|current| current.still_the_same(&assessed))
        {
            return Err(std::io::Error::other(
                "this entry is no longer the object that was assessed",
            ));
        }
        Ok(assessed)
    }

    /// Takes this entry under `staging`, proving through the acquired name
    /// that what moved is the object that was assessed.
    ///
    /// The confirmation and the move used to be two operations addressing the
    /// same name, and a name is what a concurrent writer controls: a
    /// replacement swapped in between them would have been renamed into the
    /// staging name and recursively removed as though the decision had been
    /// about it. The exchange takes the name atomically and the proof is then
    /// taken under a name nothing else is racing for — see
    /// [`crate::name_acquisition`].
    ///
    /// Answers `Ok(false)` when what stood there was not the assessed object
    /// and has been put back exactly where it was found.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal of the acquisition, of the proof,
    /// or of putting a stranger back.
    fn take(
        &self,
        assessed: NodeIdentity,
        staging: &OsStr,
        ops: &dyn Mutations,
    ) -> std::io::Result<bool> {
        let held = self.directory.proven()?;
        let acquired = acquire(held, &self.name, staging, ops)?;
        if !moved_is(held, staging, assessed) {
            release(held, &self.name, staging, acquired, ops)?;
            return Ok(false);
        }
        vacate(held, &self.name, acquired, ops)?;
        Ok(true)
    }

    /// Removes this entry, proving it under a private name first.
    ///
    /// The staging name an earlier stage minted is engine-private, but it is
    /// still a name, and the removal is still recursive. Acquiring first means
    /// the unlink addresses a name only this invocation knows, so a node that
    /// appeared at the staging name after the proof cannot be deleted on the
    /// strength of it.
    fn remove(&self, ops: &dyn Mutations) -> std::io::Result<()> {
        let assessed = self.confirm_identity()?;
        let held = self.directory.proven()?;
        let private = staging_beside();
        let acquired = acquire(held, &self.name, &private, ops)?;
        // One outcome, two ways to fail it, and one way back: whatever this
        // attempt took and did not remove goes back exactly where it was found,
        // whether it turned out not to be ours or the removal itself was
        // refused. Reporting the refusal from a name only this process knows
        // would leave residue nothing else can even name.
        let removed = if moved_is(held, &private, assessed) {
            self.directory.remove_tree(&private)
        } else {
            Err(std::io::Error::other(
                "this entry is no longer the object that was assessed",
            ))
        };
        if removed.is_err() {
            release(held, &self.name, &private, acquired, ops)?;
            return removed;
        }
        vacate(held, &self.name, acquired, ops)
    }

    fn display(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }
}

impl Assessed {
    fn planned(self) -> ReclamationEntry {
        self.entry
    }
}

/// Everything both sweeps read of the recorded history, read once.
///
/// Read once, and indexed once. Every question the two sweeps ask of this is
/// asked per cache entry, so each is answered from a map built while the
/// history was being read rather than by walking it again: the sweeps then
/// cost the entries plus the history rather than their product, which is what
/// the plan's "O(all history) per invocation" was always meant to mean.
struct Evidence {
    survey: ProviderSurvey,
    wakings: Vec<Waking>,
    /// The identities of the Wakings no terminal fact reports.
    unreported: HashSet<RecordId>,
    /// Every body in any of the four families that would not decode.
    undecodable: Vec<RecordId>,
    /// Where the Wakings naming each result sit in `wakings`.
    claimant_wakings: HashMap<RecordId, Vec<usize>>,
    /// Where the results whose recorded realization flattens to each
    /// materialization name sit in the survey's results.
    materializing: HashMap<String, Vec<usize>>,
}

/// What the recorded history says about one operation's content.
struct Assessment<'a> {
    reasons: Vec<HoldReason>,
    clock: ClockQuality,
    idle_ms: Option<i64>,
    /// Every result claiming the operation, found once here so the
    /// corroborating identity check does not go looking for them again.
    claimants: Vec<&'a SurveyedResult>,
}

impl Evidence {
    fn read<P, R>(content: &ContentStore<P>, registry: &R) -> Result<Self, ReclamationError>
    where
        P: PhysicalObjectStore,
        R: RecordRegistry,
    {
        let survey = survey_provider_operations(content, registry)?;
        let wakings =
            tolerantly_recorded_family(content, registry, RecordKind::Waking, Waking::decode)?;
        let results = tolerantly_recorded_family(
            content,
            registry,
            RecordKind::WakingResult,
            WakingResultFacts::decode,
        )?;

        let mut undecodable = survey.undecodable().to_vec();
        undecodable.extend_from_slice(wakings.undecodable());
        undecodable.extend_from_slice(results.undecodable());

        let unreported: HashSet<RecordId> =
            unreported_wakings(wakings.decoded(), results.decoded())
                .into_iter()
                .map(Waking::id)
                .collect();
        let wakings = wakings.decoded().to_vec();

        let mut claimant_wakings: HashMap<RecordId, Vec<usize>> = HashMap::new();
        for (at, waking) in wakings.iter().enumerate() {
            claimant_wakings
                .entry(waking.runtime_resolution_result())
                .or_default()
                .push(at);
        }
        // The OCI sweep compares flattened identities, so the flattening is
        // done once per record here instead of once per record per
        // materialization. The class gate and the strong-identity requirement
        // are the sweep's own, moved rather than restated: a weak identity
        // names no manifest and so indexes under nothing.
        let mut materializing: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, result) in survey.results().iter().enumerate() {
            if let Some(RealizationIdentity::Strong(recorded)) = result
                .realization()
                .filter(|facts| facts.class().as_str() == REALIZATION_CLASS)
                .map(RealizationFacts::identity)
            {
                materializing
                    .entry(flattened_name(recorded.as_str()))
                    .or_default()
                    .push(at);
            }
        }

        Ok(Self {
            survey,
            wakings,
            unreported,
            undecodable,
            claimant_wakings,
            materializing,
        })
    }

    /// The one reason that holds *everything*, when this build could not read
    /// part of the history that explains the cache.
    ///
    /// Deliberately not narrowed to the entries a particular unreadable record
    /// might have explained: what a body would have said is exactly what could
    /// not be read, so which content it protects is unknowable. Holding
    /// everything is the only answer that cannot release something a live
    /// Waking depends on, and the report names the records so an operator can
    /// see why the verb has gone quiet rather than wondering.
    fn unreadable(&self) -> Option<HoldReason> {
        if self.undecodable.is_empty() {
            return None;
        }
        let named: Vec<String> = self.undecodable.iter().map(ToString::to_string).collect();
        Some(HoldReason::new(
            EVIDENCE_UNDECODABLE,
            format!(
                "this build could not read {}, so what it explains cannot be ruled out: {}",
                if named.len() == 1 {
                    "one recorded body".to_owned()
                } else {
                    format!("{} recorded bodies", named.len())
                },
                named.join(", ")
            ),
        ))
    }

    /// Every result claiming `resolution`, rivals included.
    fn claimants(&self, resolution: RecordId) -> Vec<&SurveyedResult> {
        self.survey.claimants(resolution).collect()
    }

    /// Every Waking naming any of `claimants`, in the order the history was
    /// read.
    ///
    /// The read order is restored deliberately: which unreported attempt a
    /// hold reason names, and which of several equal stamps dates an entry,
    /// are what an operator sees, and an index that answered in hash order
    /// would make them arbitrary.
    fn naming(&self, claimants: &[&SurveyedResult]) -> Vec<&Waking> {
        let mut found: Vec<usize> = claimants
            .iter()
            .filter_map(|result| self.claimant_wakings.get(&result.id()))
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .filter_map(|at| self.wakings.get(at))
            .collect()
    }

    /// Every recorded result whose realization flattens to the materialization
    /// named `name`, in the order the history was read.
    fn materializing(&self, name: &str) -> Vec<&SurveyedResult> {
        let found: &[usize] = self.materializing.get(name).map_or(&[], Vec::as_slice);
        found
            .iter()
            .filter_map(|at| self.survey.results().get(*at))
            .collect()
    }

    /// Whether anything is still standing on what `resolution` realized, and
    /// how long since anything was.
    fn assess(
        &self,
        resolution: RecordId,
        threshold: IdleThreshold,
        now: ObservationTimestamp,
        witness: Option<ObservationTimestamp>,
    ) -> Assessment<'_> {
        // Found before the authorization is looked for, because an entry no
        // operation explains may still have unauthorized results claiming it,
        // and the corroborating identity check reads them from here.
        let claimants = self.claimants(resolution);
        let Some(operation) = self.survey.operation(resolution) else {
            // Evidence may well exist — an unauthorized result's Wakings are
            // still evidence — but none of it can age this entry, because the
            // authorization that would date it is not here. It holds, and it
            // keeps holding.
            return Assessment {
                reasons: vec![HoldReason::new(
                    NO_RECORD,
                    format!(
                        "no durable RuntimeResolution {resolution} explains this entry, so \
                         nothing dates it and nothing releases it"
                    ),
                )],
                clock: ClockQuality::Unknown,
                idle_ms: None,
                claimants,
            };
        };

        let naming = self.naming(&claimants);

        let mut reasons = Vec::new();
        if let Some(live) = naming
            .iter()
            .find(|waking| self.unreported.contains(&waking.id()))
        {
            reasons.push(HoldReason::new(
                WAKING_UNREPORTED,
                format!(
                    "{} has no terminal fact, so a payload may still be running against this \
                     content",
                    live.waking()
                ),
            ));
        }

        // The newest evidence that anything was still using this realization —
        // or, where nothing ever was, the authorization itself, which is what
        // protects the window before the first Waking exists.
        let recorded = naming
            .iter()
            .map(|waking| waking.authorized_at())
            .max_by_key(|observed| observed.utc_ms())
            .unwrap_or_else(|| operation.authorized_at());

        // Nothing bounds how long a realization takes, and the admission is
        // stamped before it starts, so an operation whose `nix build` has run
        // longer than the operator's threshold would age by a reading taken
        // before the content it is about to depend on existed. Until a result
        // is durable, the only witness that the realization is still happening
        // is the entry the provider has already written, and the newer of the
        // two dates the entry: a link a slow build has just written is fresh
        // however old its admission, and an operation abandoned before it
        // recorded anything still ages, because the stamp it left stopped
        // moving with it. Once a result claims the operation the durable
        // records are the whole evidence again, so nothing a host does to a
        // cache entry's timestamps can revive or prolong a hold. Timestamps
        // are advisory selection input here as everywhere in this module.
        let newest = match witness {
            Some(written) if claimants.is_empty() && written.utc_ms() > recorded.utc_ms() => {
                written
            }
            _ => recorded,
        };

        let idle_ms = idle_since(now, newest);
        match idle_ms {
            None => reasons.push(HoldReason::new(
                TIMESTAMP_UNUSABLE,
                format!(
                    "the newest evidence is stamped {}, which measures no age against {}",
                    newest.utc_ms(),
                    now.utc_ms()
                ),
            )),
            Some(elapsed) if elapsed < threshold.milliseconds() => {
                reasons.push(HoldReason::new(
                    NOT_IDLE,
                    format!(
                        "the newest evidence is {} day(s) old, inside the {} day(s) asked for",
                        elapsed / MILLISECONDS_PER_DAY,
                        threshold.days()
                    ),
                ));
            }
            Some(_) => {}
        }

        Assessment {
            reasons,
            clock: newest.clock(),
            idle_ms,
            claimants,
        }
    }
}

/// How long since `evidence`, measured by `now`, when that is a measurement at
/// all.
///
/// Arithmetic saturates rather than wrapping, and a reading at either
/// representable extreme or ahead of the present measures nothing: an absurd
/// stamp must hold content rather than age it instantly.
fn idle_since(now: ObservationTimestamp, evidence: ObservationTimestamp) -> Option<i64> {
    let (present, seen) = (now.utc_ms(), evidence.utc_ms());
    if present == i64::MIN
        || present == i64::MAX
        || seen == i64::MIN
        || seen == i64::MAX
        || seen > present
    {
        return None;
    }
    Some(present.saturating_sub(seen))
}

/// Every entry of both sweeps, and the abandoned staging names an earlier
/// invocation left behind.
fn assess_cache<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    cache_root: &EnginePrivateLocation,
    threshold: IdleThreshold,
    now: ObservationTimestamp,
) -> Result<(Vec<Assessed>, Vec<HeldEntry>), ReclamationError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let evidence = Evidence::read(content, registry)?;
    let unreadable = evidence.unreadable();
    let mut abandoned: Vec<HeldEntry> = Vec::new();
    // The engine-private destructive anchor, not the caller-named kind: this
    // path is composed from GIWRI's own storage layout, and what stands at the
    // end of it must be the directory GIWRI put there rather than whatever a
    // symbolic link substituted for it. Every guard below this line contains
    // the renames and the recursive removals *within* the anchor, which is no
    // protection at all if the anchor itself was chosen by somebody else — and
    // "the end of it" is every component of the remainder, not merely the last:
    // a link standing at `.giwri` redirects `runtime` and everything under it
    // before the last component is ever reached.
    let Ok(cache) = cache_root.open() else {
        return Ok((Vec::new(), abandoned));
    };
    let held = cache.descend(OsStr::new(HELD_ROOTS)).ok().map(Arc::new);
    let roots = cache.descend(OsStr::new(ROOTS)).ok().map(Arc::new);
    let mut assessed = held.map_or_else(Vec::new, |directory| {
        assess_held_roots(&directory, &evidence, threshold, now, &mut abandoned)
    });
    if let Some(directory) = roots {
        assessed.extend(assess_materializations(
            &directory,
            &evidence,
            threshold,
            now,
            &mut abandoned,
        ));
    }

    if let Some(reason) = unreadable {
        for entry in &mut assessed {
            entry.entry.disposition = Disposition::Held;
            entry.entry.reasons.push(reason.clone());
        }
    }
    Ok((assessed, abandoned))
}

/// Every ordinary entry of one sweep directory, in name order, with the
/// abandoned staging names taken out of the way.
///
/// A directory that does not exist is not an error and is not created: a
/// project that never realized anything holds nothing, and saying so must not
/// bring an engine-private tree into being.
fn sweep(
    directory: &Arc<AnchoredDirectory>,
    abandoned: &mut Vec<HeldEntry>,
) -> Vec<(String, HeldEntry)> {
    // A listing failure sweeps nothing. The held descriptor was readable when
    // it was opened and a descriptor's readability does not lapse, so this is
    // a defensive arm rather than a reachable state — and an empty sweep is
    // its safe answer either way.
    #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    let entries = directory.entry_names().unwrap_or_default();
    let mut found: Vec<(String, HeldEntry)> = Vec::new();
    for entry in entries {
        let name = entry.to_string_lossy().into_owned();
        let held = HeldEntry::observed(directory, entry);
        if name.starts_with(RELEASING) {
            abandoned.push(held);
        } else {
            found.push((name, held));
        }
    }
    found.sort_by(|one, other| one.0.cmp(&other.0));
    found
}

/// Whether `name` is an unfinished transfer, and what to do about it.
///
/// The predicate is the blob cache's own, not a second spelling of it. A
/// transfer another process is still writing is live workspace and is
/// reported as held; one whose writer is gone is the provider's own residue,
/// which its opening sweep owns and this verb never touches.
fn in_flight(name: &str) -> Option<bool> {
    is_partial(name).then(|| !is_dead_residue(name))
}

/// When the provider wrote `path`, as the filesystem recorded it.
///
/// Read with `symlink_metadata`, so a held root's own stamp is read rather
/// than its target's, and a dangling link still answers. A filesystem that
/// will not say, or says something no wall-clock reading represents, simply
/// witnesses nothing: this is corroboration for one window, never the only
/// thing standing between content and release.
fn written_at(entry: &HeldEntry) -> Option<ObservationTimestamp> {
    entry
        .directory
        .modified_unix_millis(&entry.name)
        .ok()
        .map(|utc_ms| ObservationTimestamp::new(utc_ms, ClockQuality::Unknown))
}

/// One entry that stands alone: it groups with nothing, and holds for a reason
/// the recorded history had no part in.
fn standalone(provider: &'static str, name: &str, reason: HoldReason) -> Assessed {
    Assessed {
        entry: ReclamationEntry {
            provider,
            key: name.to_owned(),
            holds: vec![name.to_owned()],
            disposition: Disposition::Held,
            reasons: vec![reason],
            reconstruction: Reconstruction::Reference,
            clock: ClockQuality::Unknown,
            idle_ms: None,
        },
        paths: Vec::new(),
    }
}

/// One link's contribution to the output it names.
struct HeldLink {
    name: String,
    path: HeldEntry,
    reasons: Vec<HoldReason>,
    clock: ClockQuality,
    idle_ms: Option<i64>,
}

/// The Nix sweep: every engine-held root, grouped by the store output it
/// actually names.
fn assess_held_roots(
    directory: &Arc<AnchoredDirectory>,
    evidence: &Evidence,
    threshold: IdleThreshold,
    now: ObservationTimestamp,
    abandoned: &mut Vec<HeldEntry>,
) -> Vec<Assessed> {
    let mut grouped: BTreeMap<String, Vec<HeldLink>> = BTreeMap::new();
    let mut standalones = Vec::new();

    for (name, path) in sweep(directory, abandoned) {
        if let Some(live) = in_flight(&name) {
            if live {
                standalones.push(standalone(
                    NIX_PROVIDER,
                    &name,
                    HoldReason::new(
                        IN_FLIGHT_WORKSPACE,
                        "another process is still writing this entry",
                    ),
                ));
            }
            continue;
        }

        // `readlink` is the authority, because it answers for the two states a
        // record cannot see: an operation that failed after `nix build` wrote
        // the link, and an output the host has already collected.
        let Ok(target) = path.directory.read_symlink(&path.name) else {
            standalones.push(standalone(
                NIX_PROVIDER,
                &name,
                HoldReason::new(
                    UNEXPECTED_ENTRY,
                    "this is not a symlink, so it is not a garbage-collection root this \
                     engine wrote",
                ),
            ));
            continue;
        };
        let named = target.display().to_string();

        let (mut reasons, clock, idle_ms) = match name.parse::<RecordId>() {
            Ok(resolution) => {
                let assessed = evidence.assess(resolution, threshold, now, written_at(&path));
                let mut reasons = assessed.reasons;
                reasons.extend(disagreement(&assessed.claimants, &named));
                (reasons, assessed.clock, assessed.idle_ms)
            }
            Err(_) => (
                vec![HoldReason::new(
                    NO_RECORD,
                    format!("'{name}' is no record identity, so nothing explains this entry"),
                )],
                ClockQuality::Unknown,
                None,
            ),
        };
        // Consecutive-only deduplication is enough *here* and nowhere else in
        // this file: one link's reasons come from two sources that cannot
        // produce an equal pair — an assessment states each of its codes at
        // most once, and `disagreement` states a code neither of them does. The
        // merges that fold several links or holders together use the
        // containment test instead, because there equal reasons genuinely
        // arrive apart.
        reasons.dedup();
        grouped.entry(named).or_default().push(HeldLink {
            name,
            path,
            reasons,
            clock,
            idle_ms,
        });
    }

    let mut assessed: Vec<Assessed> = grouped
        .into_iter()
        .map(|(output, links)| grouped_output(&output, links))
        .collect();
    assessed.extend(standalones);
    assessed.sort_by(|one, other| one.entry.key.cmp(&other.entry.key));
    assessed
}

/// What the recorded realization identity says about a link naming `target`,
/// when it says anything.
///
/// Corroboration only. The record never overrules `readlink`, and a
/// disagreement is never resolved in either direction.
///
/// The claimants are handed in rather than looked up, because the assessment
/// that precedes every call has just found them: finding them twice for one
/// link is how a per-entry lookup becomes a per-entry pair of lookups.
fn disagreement(claimants: &[&SurveyedResult], target: &str) -> Option<HoldReason> {
    claimants
        .iter()
        .filter_map(|result| result.realization())
        .filter(|facts| facts.class().as_str() == NIX_REALIZATION_CLASS)
        .find_map(|facts| match facts.identity() {
            RealizationIdentity::Strong(recorded) if recorded.as_str() != target => {
                Some(HoldReason::new(
                    IDENTITY_DISAGREEMENT,
                    format!(
                        "the link names {target} and the recorded realization identity is {}",
                        recorded.as_str()
                    ),
                ))
            }
            RealizationIdentity::Strong(_) | RealizationIdentity::Weak => None,
        })
}

/// One store output and every link pinning it, as one entry.
///
/// Releasing part of the group would free nothing, so the group's verdict is
/// the strictest of its links' and its age is its youngest evidence.
fn grouped_output(output: &str, links: Vec<HeldLink>) -> Assessed {
    let mut reasons: Vec<HoldReason> = Vec::new();
    for link in &links {
        for reason in &link.reasons {
            if !reasons.contains(reason) {
                reasons.push(reason.clone());
            }
        }
    }
    let idle_ms = links.iter().try_fold(i64::MAX, |least, link| {
        link.idle_ms.map(|idle| least.min(idle))
    });
    let clock = links
        .iter()
        .filter(|link| link.idle_ms == idle_ms)
        .map(|link| link.clock)
        .next()
        .unwrap_or_default();

    Assessed {
        entry: ReclamationEntry {
            provider: NIX_PROVIDER,
            key: output.to_owned(),
            holds: links.iter().map(|link| link.name.clone()).collect(),
            disposition: if reasons.is_empty() {
                Disposition::Releasable
            } else {
                Disposition::Held
            },
            reasons,
            // A Nix installable names what to build, never bytes: even a
            // locked one is a reference, and N0 measured that it re-realizes
            // to the same output rather than promising to.
            reconstruction: Reconstruction::Reference,
            clock,
            idle_ms,
        },
        paths: links.into_iter().map(|link| link.path).collect(),
    }
}

/// The OCI sweep: every materialized root filesystem, and the recorded results
/// that hold it.
fn assess_materializations(
    directory: &Arc<AnchoredDirectory>,
    evidence: &Evidence,
    threshold: IdleThreshold,
    now: ObservationTimestamp,
    abandoned: &mut Vec<HeldEntry>,
) -> Vec<Assessed> {
    let mut assessed = Vec::new();
    for (name, path) in sweep(directory, abandoned) {
        if let Some(live) = in_flight(&name) {
            if live {
                assessed.push(standalone(
                    OCI_PROVIDER,
                    &name,
                    HoldReason::new(
                        IN_FLIGHT_WORKSPACE,
                        "another process is still writing this materialization",
                    ),
                ));
            }
            continue;
        }
        if !path
            .directory
            .inspect(&path.name)
            .is_ok_and(|entry| entry == NodeState::Directory)
        {
            assessed.push(standalone(
                OCI_PROVIDER,
                &name,
                HoldReason::new(
                    UNEXPECTED_ENTRY,
                    "this is not a directory, so it is not a materialization this engine wrote",
                ),
            ));
            continue;
        }

        // The comparison flattens the recorded identity; the directory name is
        // never un-flattened. The class gate is what keeps one ecosystem's
        // identities out of the other's comparison entirely. Both are applied
        // once, when the evidence was read, and answered here by name.
        let holders: Vec<&SurveyedResult> = evidence.materializing(&name);

        if holders.is_empty() {
            assessed.push(standalone(
                OCI_PROVIDER,
                &name,
                HoldReason::new(
                    NO_RECORD,
                    "no recorded realization of this manifest explains this materialization",
                ),
            ));
            continue;
        }

        let mut reasons: Vec<HoldReason> = Vec::new();
        let mut idle_ms = Some(i64::MAX);
        let mut clock = ClockQuality::Unknown;
        for holder in &holders {
            // No witness: a materialization no durable result explains is
            // already held as recordless, so the window a witness would close
            // cannot be reached here — the holders that got this far are
            // exactly the durable results the records do explain.
            let held = evidence.assess(holder.resolution(), threshold, now, None);
            for reason in held.reasons {
                if !reasons.contains(&reason) {
                    reasons.push(reason);
                }
            }
            match (idle_ms, held.idle_ms) {
                (Some(least), Some(idle)) if idle < least => {
                    idle_ms = Some(idle);
                    clock = held.clock;
                }
                (Some(_), None) => idle_ms = None,
                _ => {}
            }
        }

        assessed.push(Assessed {
            entry: ReclamationEntry {
                provider: OCI_PROVIDER,
                key: name.clone(),
                holds: vec![name],
                disposition: if reasons.is_empty() {
                    Disposition::Releasable
                } else {
                    Disposition::Held
                },
                reasons,
                reconstruction: reconstruction_of(&holders),
                clock,
                idle_ms: idle_ms.filter(|idle| *idle != i64::MAX),
            },
            paths: vec![path],
        });
    }
    assessed
}

/// How exactly the authored references of `holders` re-obtain what they hold.
///
/// Annotation, never a gate: a digest-pinned reference re-obtains the
/// identical content or refuses, and a tag may since have moved. One holder
/// resolved through a tag is enough to make the weaker claim the honest one.
///
/// The recorded source is parsed by the one parser that defines what an OCI
/// reference is, and the answer is that parser's own
/// [`OciImmutability`] verdict rather than a substring hunt for `@sha256:` —
/// a second spelling of the rule is a way for the two to disagree, and text
/// carrying the digest separator somewhere other than the pin point would be
/// annotated as pinned when it is not. A source this parser does not accept
/// makes the weaker claim, which is the honest one for a reference nothing
/// here can read.
fn reconstruction_of(holders: &[&SurveyedResult]) -> Reconstruction {
    let pinned = holders.iter().all(|holder| {
        holder.realization().is_some_and(|facts| {
            facts
                .provenance()
                .get(&SOURCE_FACT.with(Clone::clone))
                .and_then(|source| OciReference::parse(source.as_str()).ok())
                .is_some_and(|reference| reference.immutability() == OciImmutability::Immutable)
        })
    });
    if pinned {
        Reconstruction::DigestPinned
    } else {
        Reconstruction::Reference
    }
}

thread_local! {
    /// The provenance fact both adapters record the authored reference under.
    static SOURCE_FACT: giwri_definition::Name =
        giwri_definition::Name::new("source").expect("a canonical fact name");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activation::ReuseOutcome;
    use crate::exec_records::{EnvelopeSummary, ObtainedRuntimeReference, WakingResult};
    use crate::hermetic_blob_cache::BLOBS;
    use crate::process_environment::EffectiveEnvironment;
    use crate::runtime_fixture::{WholeTreeRuntime, any_effective_runtime, any_plan, refusal};
    use crate::runtime_realization::RealizationFacts;
    use crate::runtime_resolution::{
        ResolutionRequest, RuntimeResolution, RuntimeResolutionResult,
    };
    use crate::terminal::{AttemptOutcome, TerminalClassification};
    use giwri_domain::{
        DigestDomain, ExecutionContinuationId, ExecutorInstanceId, ObservationDuration, WakingId,
    };
    use giwri_sandbox::{NetworkAuthority, SandboxKind, TerminalOutcome};
    use giwri_store::{AssumedDurable, MemoryObjectStore, MemoryRecordRegistry, RecordTransaction};
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Duration;

    /// The instant every specimen measures ages against.
    const NOW_MS: i64 = 1_800_000_000_000;

    /// A wall-clock reading `days` before [`NOW_MS`].
    fn days_ago(days: i64) -> i64 {
        NOW_MS - days * MILLISECONDS_PER_DAY
    }

    fn now() -> ObservationTimestamp {
        ObservationTimestamp::new(NOW_MS, ClockQuality::Unknown)
    }

    fn at(utc_ms: i64) -> ObservationTimestamp {
        ObservationTimestamp::new(utc_ms, ClockQuality::Unknown)
    }

    fn week() -> IdleThreshold {
        IdleThreshold::of_days(IdleThreshold::DEFAULT_DAYS).expect("seven days is a threshold")
    }

    /// One project root with an engine-private cache beside a real registry.
    struct Project {
        root: tempfile::TempDir,
        content: ContentStore<AssumedDurable<MemoryObjectStore>>,
        registry: MemoryRecordRegistry,
    }

    impl Project {
        fn new() -> Self {
            let project = Self {
                root: tempfile::tempdir().expect("a temporary project"),
                content: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
                registry: MemoryRecordRegistry::new(),
            };
            std::fs::create_dir_all(project.nix()).expect("a writable cache");
            std::fs::create_dir_all(project.oci()).expect("a writable cache");
            project
        }

        fn cache(&self) -> EnginePrivateLocation {
            provider_cache_root(self.root.path())
        }

        fn nix(&self) -> std::path::PathBuf {
            self.cache().path().join(HELD_ROOTS)
        }

        fn oci(&self) -> std::path::PathBuf {
            self.cache().path().join(ROOTS)
        }

        /// A store this project's links may point into. Not a real Nix store —
        /// what the sweep reads is the link's own target text, and whether the
        /// target exists is the only thing existence changes.
        fn output(&self, named: &str) -> std::path::PathBuf {
            let output = self.root.path().join("store").join(named);
            std::fs::create_dir_all(&output).expect("a writable store");
            output
        }

        fn admit(&self, id: RecordId, domain: DigestDomain, bytes: &[u8]) {
            let preserved = self
                .content
                .preserve(domain, bytes)
                .expect("a writable store");
            let mut transaction = self.registry.begin().expect("an open registry");
            transaction.admit(id, preserved).expect("a fresh identity");
            transaction.finalize().expect("the admission is durable");
        }

        /// One durable `RuntimeResolution`, authorized at `authorized_at`.
        fn resolution(&self, authorized_at: i64) -> RecordId {
            let request = ResolutionRequest::new(
                any_effective_runtime(),
                ExecutionContinuationId::generate(),
                ExecutorInstanceId::generate(),
            );
            let resolution = RuntimeResolution::new(
                RecordId::generate(RecordKind::RuntimeResolution),
                &request,
                crate::runtime_fixture::name("nix"),
                at(authorized_at),
            );
            self.admit(
                resolution.id(),
                RuntimeResolution::DOMAIN,
                &resolution.to_canonical_bytes(),
            );
            resolution.id()
        }

        /// One durable successful result claiming `resolution`.
        fn resolved(
            &self,
            resolution: RecordId,
            class: &str,
            identity: &str,
            source: &str,
        ) -> RecordId {
            let realization = WholeTreeRuntime::exactly(identity, "/held").stated_by(class, source);
            let result = RuntimeResolutionResult::resolved(
                RecordId::generate(RecordKind::RuntimeResolutionResult),
                resolution,
                RealizationFacts::of(&realization),
                at(days_ago(400)),
            );
            self.admit(
                result.id(),
                RuntimeResolutionResult::DOMAIN,
                &result.to_canonical_bytes(),
            );
            result.id()
        }

        /// One durable Nix result whose identity is the store output `output`.
        fn realized(&self, resolution: RecordId, output: &Path) -> RecordId {
            self.resolved(
                resolution,
                NIX_REALIZATION_CLASS,
                &output.display().to_string(),
                "github:owner/repo#package",
            )
        }

        /// One durable Waking naming `result`, authorized at `authorized_at`.
        fn waking(&self, result: RecordId, authorized_at: i64) -> Waking {
            let plan = any_plan();
            let waking = Waking::new(
                plan.mint_record(RecordKind::Waking),
                WakingId::generate(),
                &plan,
                ReuseOutcome::Miss,
                None,
                &ObtainedRuntimeReference::new(result, &EffectiveEnvironment::default()),
                EnvelopeSummary::new(
                    Vec::new(),
                    NetworkAuthority::Denied,
                    crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                        Duration::from_secs(900),
                    ),
                ),
                SandboxKind::Unsandboxed,
                ExecutorInstanceId::generate(),
                at(authorized_at),
            );
            self.admit(waking.id(), Waking::DOMAIN, &waking.to_canonical_bytes());
            waking
        }

        /// The terminal fact of `waking`, so it is no longer possibly live.
        fn reported(&self, waking: &Waking) {
            let result = WakingResult::new(
                RecordId::generate(RecordKind::WakingResult),
                waking.waking(),
                waking.activation(),
                TerminalClassification::resolved(),
                AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
                Vec::new(),
                crate::StdioFacts::undrained(),
                crate::exec_records::EvidenceRetention::Always,
                Vec::new(),
                crate::exec_records::CleanupOutcome::Removed,
                crate::secret_resolution::SecretDeliveryProvenance::default(),
                at(days_ago(30)),
                ObservationDuration::from_millis(1),
            );
            self.admit(
                result.id(),
                WakingResult::DOMAIN,
                &result.to_canonical_bytes(),
            );
        }

        /// The engine-held root `resolution` writes, pointing at `target`,
        /// written in this specimen's present.
        fn link(&self, resolution: RecordId, target: &Path) {
            self.link_at(resolution, target, NOW_MS);
        }

        /// The same link, written at `utc_ms`.
        ///
        /// The stamp is set deliberately rather than left to the host clock,
        /// because a real clock and this specimen's [`NOW_MS`] are years
        /// apart: an entry the fixture wrote "just now" would otherwise
        /// witness an age no test intended.
        fn link_at(&self, resolution: RecordId, target: &Path, utc_ms: i64) {
            let link = self.nix().join(resolution.to_string());
            std::os::unix::fs::symlink(target, &link).expect("a writable cache");
            let stamp = posix::sys::time::TimeSpec::new(utc_ms / 1_000, utc_ms % 1_000 * 1_000_000);
            posix::sys::stat::utimensat(
                posix::fcntl::AT_FDCWD,
                &link,
                &stamp,
                &stamp,
                posix::sys::stat::UtimensatFlags::NoFollowSymlink,
            )
            .expect("a settable stamp");
        }

        fn plan(&self, threshold: IdleThreshold) -> ReclamationReport {
            plan_reclamation(
                &self.content,
                &self.registry,
                &self.cache(),
                threshold,
                now(),
            )
            .expect("the history reads")
        }

        fn apply(&self, threshold: IdleThreshold) -> ReclamationReport {
            stage_reclamation(
                &self.content,
                &self.registry,
                &self.cache(),
                threshold,
                now(),
            )
            .expect("the history reads")
            .remove()
        }
    }

    /// One operation, resolved and idle, with its Waking reported: the
    /// ordinary releasable shape every specimen below varies from.
    fn settled(project: &Project, output: &Path, waking_days: i64) -> RecordId {
        let resolution = project.resolution(days_ago(waking_days + 1));
        let result = project.realized(resolution, output);
        let waking = project.waking(result, days_ago(waking_days));
        project.reported(&waking);
        project.link(resolution, output);
        resolution
    }

    /// A seam that performs the ordinary operation except at the nth call of
    /// one of them, which it refuses.
    ///
    /// The invariant these specimens are about — a group frees nothing until it
    /// frees everything, and a group only partly moved is moved back — is
    /// reachable only when one sibling of a group moves and another does not.
    /// Every link of one group shares a directory and a filesystem, so no
    /// permission this suite can set refuses one move without refusing them
    /// all; the seam is how the refusal is reached at all.
    struct RefusingAt {
        /// Which acquisition to refuse, counting from one.
        exchange: u32,
        /// Whether every restoring rename is refused as well, which is how the
        /// specimen about a restoration the filesystem also refuses is reached.
        every_rename: bool,
        seen: std::cell::Cell<u32>,
    }

    impl RefusingAt {
        fn exchange_number(exchange: u32) -> Self {
            Self {
                exchange,
                every_rename: false,
                seen: std::cell::Cell::new(0),
            }
        }

        fn exchange_number_and_every_restore(exchange: u32) -> Self {
            Self {
                exchange,
                every_rename: true,
                seen: std::cell::Cell::new(0),
            }
        }
    }

    impl Mutations for RefusingAt {
        fn rename(&self, directory: &Directory, from: &OsStr, to: &OsStr) -> std::io::Result<()> {
            if self.every_rename {
                return Err(std::io::Error::other("this link is not moving"));
            }
            directory.rename_within(from, to)
        }

        fn exchange(
            &self,
            directory: &Directory,
            a: &OsStr,
            b: &OsStr,
        ) -> std::io::Result<giwri_threshold::anchored_walk::Exchanged> {
            self.seen.set(self.seen.get() + 1);
            if self.seen.get() == self.exchange {
                return Err(std::io::Error::other("this link is not moving"));
            }
            directory.exchange_within(a, b)
        }
    }

    /// A seam that performs every operation and, once the first acquisition has
    /// completed, swaps the sweep parent for a link — the one shape that proves
    /// the chain is re-verified between staging and removal.
    struct SwappingTheParentAfterStaging<'a> {
        project: &'a Project,
        displaced: std::path::PathBuf,
        elsewhere: std::path::PathBuf,
        swapped: std::cell::Cell<bool>,
    }

    impl Mutations for SwappingTheParentAfterStaging<'_> {
        fn exchange(
            &self,
            directory: &Directory,
            a: &OsStr,
            b: &OsStr,
        ) -> std::io::Result<giwri_threshold::anchored_walk::Exchanged> {
            let exchanged = directory.exchange_within(a, b)?;
            if !self.swapped.replace(true) {
                std::fs::rename(self.project.nix(), &self.displaced).expect("a writable cache");
                std::os::unix::fs::symlink(&self.elsewhere, self.project.nix())
                    .expect("a writable cache");
            }
            Ok(exchanged)
        }
    }

    /// The whole of `apply` — staging and removal both — over one stated seam.
    ///
    /// Both halves, because the window the acquisition closes opens twice: once
    /// when an assessed entry is moved aside, and once when what was moved
    /// aside is deleted. A seam that saw only the first could not reach the
    /// second at all.
    fn staged_and_removed(project: &Project, ops: &dyn Mutations) -> ReclamationReport {
        staged_with(project, ops).removing(ops)
    }

    /// The staging `apply` performs, over a stated seam.
    fn staged_with(project: &Project, ops: &dyn Mutations) -> StagedReclamation {
        let (assessed, abandoned) = assess_cache(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");
        stage(assessed, abandoned, week(), None, ops)
    }

    // ---- Nix -------------------------------------------------------------

    /// A store output several operations realized is pinned by one link each,
    /// and releasing any one of them frees nothing — so the unit is the
    /// output, and one fresh link holds the whole group.
    #[test]
    fn an_output_several_links_pin_is_held_while_any_of_them_is_fresh() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        settled(&project, &output, 1);

        let report = project.plan(week());

        let entry = report
            .entry(&output.display().to_string())
            .expect("the output is one entry");
        assert_eq!(entry.holds().len(), 2, "both links group under one output");
        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NOT_IDLE), "{:?}", entry.reasons());
    }

    /// The same output, with every link individually eligible.
    #[test]
    fn an_output_is_releasable_only_when_every_link_that_pins_it_is() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        settled(&project, &output, 60);

        let report = project.plan(week());

        let entry = report
            .entry(&output.display().to_string())
            .expect("the output is one entry");
        assert_eq!(entry.disposition(), Disposition::Releasable);
        assert!(entry.reasons().is_empty(), "{:?}", entry.reasons());
        assert_eq!(entry.reconstruction(), Reconstruction::Reference);
        assert_eq!(entry.clock(), ClockQuality::Unknown);
    }

    /// Apply removes the whole group, and no durable record moves.
    #[test]
    fn apply_removes_an_outputs_whole_link_group_together_and_touches_no_record() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        settled(&project, &output, 60);
        let before = project
            .registry
            .enumerate(None)
            .expect("an open registry")
            .len();

        let report = project.apply(week());

        assert_eq!(report.counted(Disposition::Released), 1);
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            0,
            "every link naming the released output is gone"
        );
        assert_eq!(
            project
                .registry
                .enumerate(None)
                .expect("an open registry")
                .len(),
            before,
            "reclamation releases content and never a record"
        );
    }

    /// Two results claim one operation. Neither is refused, and either one's
    /// fresh Waking holds the link: eligibility is the union.
    #[test]
    fn rival_results_for_one_operation_hold_by_union_and_release_by_union() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(91));
        let first = project.realized(resolution, &output);
        let second = project.realized(resolution, &output);
        project.reported(&project.waking(first, days_ago(90)));
        let rival = project.waking(second, days_ago(1));
        project.reported(&rival);
        project.link(resolution, &output);

        let held = project.plan(week());
        assert_eq!(
            held.entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Held,
            "the rival result's fresh Waking holds the link"
        );

        let idle = Project::new();
        let output = idle.output("aaa-env");
        let resolution = idle.resolution(days_ago(91));
        let first = idle.realized(resolution, &output);
        let second = idle.realized(resolution, &output);
        idle.reported(&idle.waking(first, days_ago(90)));
        idle.reported(&idle.waking(second, days_ago(80)));
        idle.link(resolution, &output);

        assert_eq!(
            idle.plan(week())
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Releasable,
            "with every rival's evidence idle the link releases"
        );
    }

    /// A result whose authorizing operation this history does not hold is
    /// evidence that something realized content, and no evidence at all about
    /// when it stopped mattering. It holds, permanently, and says so.
    #[test]
    fn an_unauthorized_results_wakings_hold_the_link_and_never_age_it() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let unrecorded = RecordId::generate(RecordKind::RuntimeResolution);
        let result = project.realized(unrecorded, &output);
        project.reported(&project.waking(result, days_ago(400)));
        project.link(unrecorded, &output);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NO_RECORD), "{:?}", entry.reasons());
        assert_eq!(entry.idle_ms(), None, "unauthorized evidence never ages");
    }

    /// The one rule reclamation may never get wrong.
    #[test]
    fn a_waking_with_no_result_holds_its_content_however_old_it_is() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(4_000));
        let result = project.realized(resolution, &output);
        project.waking(result, days_ago(3_999));
        project.link(resolution, &output);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(WAKING_UNREPORTED), "{:?}", entry.reasons());
    }

    /// Between a durable `RuntimeResolution` and the Waking it authorizes
    /// there are no Wakings to be unreported, so nothing about liveness
    /// protects the link. The operation's own freshness does.
    #[test]
    fn the_window_between_a_durable_resolution_and_its_first_waking_is_protected_by_its_own_timestamp()
     {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(NOW_MS);
        project.realized(resolution, &output);
        project.link(resolution, &output);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NOT_IDLE), "{:?}", entry.reasons());
    }

    /// Nothing bounds how long `realize()` takes, and the admission is
    /// stamped before it starts. An operation admitted long ago whose
    /// realization has only just written its root — no result, no Waking — is
    /// inside the window, and the entry the provider wrote says so.
    #[test]
    fn a_realization_that_outran_the_threshold_holds_the_root_it_has_just_written() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(90));
        project.link(resolution, &output);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(
            entry.disposition(),
            Disposition::Held,
            "a root a long realization has just written is not idle content"
        );
        assert!(entry.held_for(NOT_IDLE), "{:?}", entry.reasons());
    }

    /// The same shape, abandoned rather than running: the operation recorded
    /// no result and the root it left stopped moving with it, so it ages by
    /// the newest thing that ever spoke for it and releases.
    #[test]
    fn a_resolution_abandoned_before_it_recorded_a_result_still_ages_to_release() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(90));
        project.link_at(resolution, &output, days_ago(90));

        assert_eq!(
            project
                .plan(week())
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Releasable
        );
    }

    /// An operation that never authorized one ages by its own timestamp.
    #[test]
    fn an_operation_that_never_authorized_a_waking_ages_by_its_own_timestamp() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(90));
        project.realized(resolution, &output);
        project.link(resolution, &output);

        assert_eq!(
            project
                .plan(week())
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Releasable
        );
    }

    /// The host already collected the output. The link explains nothing and
    /// holds nothing, and goes once its operation's evidence is idle.
    #[test]
    fn a_dangling_link_is_releasable_residue_once_its_evidence_is_idle() {
        let project = Project::new();
        let collected = project.root.path().join("store").join("gone-env");
        let resolution = project.resolution(days_ago(91));
        let result = project.realized(resolution, &collected);
        project.reported(&project.waking(result, days_ago(90)));
        project.link(resolution, &collected);

        let report = project.plan(week());

        assert_eq!(
            report
                .entry(&collected.display().to_string())
                .expect("a dangling link is still one entry")
                .disposition(),
            Disposition::Releasable
        );
    }

    /// `readlink` is the grouping authority, and the record corroborates. A
    /// disagreement is never resolved in either direction.
    #[test]
    fn a_link_whose_target_disagrees_with_the_recorded_identity_is_held_and_reported() {
        let project = Project::new();
        let recorded = project.output("aaa-env");
        let actual = project.output("bbb-env");
        let resolution = project.resolution(days_ago(91));
        let result = project.realized(resolution, &recorded);
        project.reported(&project.waking(result, days_ago(90)));
        project.link(resolution, &actual);

        let entry = project
            .plan(week())
            .entry(&actual.display().to_string())
            .expect("the link groups by what it actually names")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(IDENTITY_DISAGREEMENT), "{entry:?}");
    }

    /// A held-root entry that is not a symlink is not something this engine
    /// wrote, and is not something it removes.
    #[test]
    fn an_entry_that_is_not_a_symlink_is_held_and_reported() {
        let project = Project::new();
        std::fs::write(project.nix().join("stray"), b"not a root").expect("a writable cache");
        // Beside a perfectly ordinary one, so this is a report of several
        // entries rather than of this one alone.
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        let report = project.plan(week());
        let entry = report
            .entry("stray")
            .expect("the stray entry is reported")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(UNEXPECTED_ENTRY), "{:?}", entry.reasons());
        assert!(project.nix().join("stray").exists());

        let keys: Vec<&str> = report.entries().iter().map(ReclamationEntry::key).collect();
        assert_eq!(
            keys,
            vec![output.display().to_string().as_str(), "stray"],
            "entries are reported in one stated order"
        );
    }

    /// A record this build cannot read is evidence it cannot rule out.
    #[test]
    fn an_undecodable_record_holds_every_entry_and_names_itself() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        let broken = RecordId::generate(RecordKind::RuntimeResolution);
        project.admit(broken, RuntimeResolution::DOMAIN, b"{\"schema\":1}");

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(EVIDENCE_UNDECODABLE), "{entry:?}");
        assert!(
            entry
                .reasons()
                .iter()
                .any(|reason| reason.detail().contains(&broken.to_string())),
            "the report names the record that stopped it: {entry:?}"
        );
    }

    /// A timestamp from the future measures no age at all.
    #[test]
    fn an_absurd_timestamp_holds_rather_than_ages() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(i64::MAX);
        project.realized(resolution, &output);
        project.link(resolution, &output);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(TIMESTAMP_UNUSABLE), "{:?}", entry.reasons());
        assert_eq!(entry.idle_ms(), None);
    }

    /// A link whose name is no record identity at all.
    #[test]
    fn a_link_no_record_explains_is_held_and_reported() {
        let project = Project::new();
        let output = project.output("aaa-env");
        std::os::unix::fs::symlink(&output, project.nix().join("aaa-env-doc"))
            .expect("a writable cache");

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("it still groups by what it names")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NO_RECORD), "{:?}", entry.reasons());
    }

    /// A plan's verdict is advisory. Apply asks again, under the handle.
    #[test]
    fn apply_recomputes_so_a_waking_authorized_after_the_plan_keeps_its_content() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(91));
        let result = project.realized(resolution, &output);
        project.reported(&project.waking(result, days_ago(90)));
        project.link(resolution, &output);

        assert_eq!(
            project
                .plan(week())
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Releasable
        );

        project.waking(result, NOW_MS);

        let entry = project
            .apply(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(WAKING_UNREPORTED), "{:?}", entry.reasons());
        assert!(
            project.nix().join(resolution.to_string()).exists(),
            "the content the new Waking may be running against is still held"
        );
    }

    /// A refused removal leaves the entry staged rather than claimed released,
    /// and the next invocation finishes the job.
    #[test]
    fn a_removal_the_filesystem_refuses_leaves_convergent_state() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        let sealed = std::fs::Permissions::from_mode(0o500);
        let open = std::fs::metadata(project.nix())
            .expect("a readable cache")
            .permissions();
        std::fs::set_permissions(project.nix(), sealed).expect("a settable mode");
        let refused = project.apply(week());
        std::fs::set_permissions(project.nix(), open).expect("a settable mode");

        let entry = refused
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(
            entry.held_for(GROUP_INCOMPLETE) || entry.held_for(REMOVAL_REFUSED),
            "{entry:?}"
        );

        project.apply(week());
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            0,
            "the next invocation converges on the release the first could not finish"
        );
    }

    /// A group frees nothing until it frees everything. When one link of an
    /// output's group cannot be moved aside, the sibling that did move is
    /// moved back to the name the host honours, no link of the group is
    /// removed, and the report says the group released nothing.
    #[test]
    fn a_group_one_rename_refuses_releases_no_link_of_itself() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        settled(&project, &output, 60);

        let report = staged_and_removed(&project, &RefusingAt::exchange_number(2));

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(GROUP_INCOMPLETE), "{:?}", entry.reasons());
        assert!(!entry.held_for(RESTORE_REFUSED), "{:?}", entry.reasons());
        for held in entry.holds() {
            assert!(
                std::fs::symlink_metadata(project.nix().join(held)).is_ok(),
                "{held} still pins what the report says was not released"
            );
        }

        project.apply(week());
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            0,
            "the next invocation converges on the release the first could not finish"
        );
    }

    /// A restoration the filesystem also refuses is stated rather than
    /// hidden: the moved-aside link pins nothing until the next invocation
    /// clears it as residue, and the report says exactly that.
    #[test]
    fn a_restoration_the_filesystem_refuses_is_reported_and_converges() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        settled(&project, &output, 60);

        // The first sibling is taken; the second's exchange is refused, so the
        // group is restored — and the restoring rename of the first is refused
        // too, which is the state this specimen is about.
        let report =
            staged_and_removed(&project, &RefusingAt::exchange_number_and_every_restore(2));

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(GROUP_INCOMPLETE), "{:?}", entry.reasons());
        assert!(entry.held_for(RESTORE_REFUSED), "{:?}", entry.reasons());
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            2,
            "the moved-aside link was removed by nothing"
        );

        project.apply(week());
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            0,
            "the next invocation clears the residue and finishes the release"
        );
    }

    /// Applying to an already-released cache is not an error and reports
    /// nothing left to do.
    #[test]
    fn applying_twice_changes_nothing_the_second_time() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        assert_eq!(project.apply(week()).counted(Disposition::Released), 1);
        let again = project.apply(week());
        assert_eq!(again.counted(Disposition::Released), 0);
        assert!(again.entries().is_empty());
    }

    /// The Nix sweep reads and writes one directory.
    #[test]
    fn the_nix_sweep_reaches_nothing_outside_its_own_directory() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        let neighbour = project.cache().join("not-a-root-directory").path();
        std::fs::create_dir_all(&neighbour).expect("a writable cache");
        std::fs::write(neighbour.join("kept"), b"kept").expect("a writable cache");

        project.apply(week());

        assert!(neighbour.join("kept").exists());
        assert!(
            output.exists(),
            "the store this engine does not own is not swept"
        );
    }

    /// Zero days is the automatic behaviour this surface exists not to have.
    #[test]
    fn an_idle_threshold_of_zero_days_is_refused() {
        let refused = IdleThreshold::of_days(0).expect_err("zero days is refused");
        assert_eq!(refused.code(), "reclaim_idle_threshold_refused");
        assert!(refused.to_string().contains("zero days"));
        assert_eq!(IdleThreshold::default_threshold().days(), 7);
        assert!(IdleThreshold::of_days(1).is_ok());
    }

    /// Two continuations in one project, pinning one output, are one group.
    #[test]
    fn two_graph_instances_in_one_project_pinning_one_output_are_both_seen() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let first = settled(&project, &output, 90);
        let second = settled(&project, &output, 1);

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert!(entry.holds().contains(&first.to_string()));
        assert!(entry.holds().contains(&second.to_string()));
        assert_eq!(entry.disposition(), Disposition::Held);
    }

    // ---- OCI -------------------------------------------------------------

    /// The materialized tree one manifest names, and a way to record a holder
    /// of it.
    fn materialized(project: &Project, manifest: &str) -> std::path::PathBuf {
        let root = project.oci().join(flattened_name(manifest));
        std::fs::create_dir_all(root.join("bin")).expect("a writable cache");
        root
    }

    fn oci_holder(project: &Project, manifest: &str, source: &str, waking_days: i64) -> RecordId {
        let resolution = project.resolution(days_ago(waking_days + 1));
        let result = project.resolved(resolution, REALIZATION_CLASS, manifest, source);
        let waking = project.waking(result, days_ago(waking_days));
        project.reported(&waking);
        result
    }

    const MANIFEST: &str =
        "sha256:1111111111111111111111111111111111111111111111111111111111111111";

    #[test]
    fn a_materialized_root_several_results_share_is_held_while_any_holder_is_fresh() {
        let project = Project::new();
        let root = materialized(&project, MANIFEST);
        oci_holder(&project, MANIFEST, "example.test/base:3", 90);
        oci_holder(&project, MANIFEST, "example.test/base:3", 1);

        let entry = project
            .plan(week())
            .entry(&flattened_name(MANIFEST))
            .expect("one entry")
            .clone();

        assert_eq!(entry.provider(), OCI_PROVIDER);
        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(root.exists());
    }

    #[test]
    fn a_materialized_root_is_released_when_every_holder_is_idle_and_blobs_are_untouched() {
        let project = Project::new();
        let root = materialized(&project, MANIFEST);
        oci_holder(&project, MANIFEST, "example.test/base:3", 90);
        oci_holder(&project, MANIFEST, "example.test/base:3", 60);
        let blobs = project.cache().join(BLOBS).path();
        std::fs::create_dir_all(&blobs).expect("a writable cache");
        std::fs::write(blobs.join("sha256-0f"), b"layer").expect("a writable cache");

        let report = project.apply(week());

        assert_eq!(report.counted(Disposition::Released), 1, "{report:?}");
        assert!(!root.exists(), "the materialized tree is gone");
        assert!(
            blobs.join("sha256-0f").exists(),
            "release leaves the layer blobs entirely alone"
        );
    }

    /// A Nix output path is not a manifest digest, and the class gate is what
    /// keeps the two ecosystems' identities out of each other's comparisons.
    #[test]
    fn a_nix_identity_is_never_compared_against_a_materialized_root_name() {
        let project = Project::new();
        let confusable = flattened_name(MANIFEST);
        std::fs::create_dir_all(project.oci().join(&confusable)).expect("a writable cache");
        let resolution = project.resolution(days_ago(91));
        let result = project.resolved(
            resolution,
            NIX_REALIZATION_CLASS,
            MANIFEST,
            "github:owner/repo#package",
        );
        project.reported(&project.waking(result, days_ago(90)));

        let entry = project
            .plan(week())
            .entry(&confusable)
            .expect("one entry")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NO_RECORD), "{:?}", entry.reasons());
    }

    /// An unfinished transfer another process is still writing is live
    /// workspace, decided by the cache's own residue predicate.
    #[test]
    fn an_unfinished_transfer_another_process_is_writing_is_live_workspace() {
        let project = Project::new();
        let live = format!(
            "{}.partial.{}.0",
            flattened_name(MANIFEST),
            std::process::id()
        );
        std::fs::create_dir_all(project.oci().join(&live)).expect("a writable cache");

        let entry = project
            .plan(week())
            .entry(&live)
            .expect("the in-flight entry is reported")
            .clone();

        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(IN_FLIGHT_WORKSPACE), "{:?}", entry.reasons());
    }

    /// The plan form must not construct a `BlobCache`, whose opening sweep
    /// deletes residue. Nothing observable changes on disk.
    #[test]
    fn planning_performs_no_destructive_residue_sweep() {
        let project = Project::new();
        let abandoned = format!("{}.partial.999999999.0", flattened_name(MANIFEST));
        std::fs::create_dir_all(project.oci().join(&abandoned)).expect("a writable cache");

        project.plan(week());

        assert!(
            project.oci().join(&abandoned).exists(),
            "planning left the provider's own residue exactly as it found it"
        );
    }

    /// The annotation both spellings of an OCI reference earn.
    #[test]
    fn the_reconstruction_class_names_a_digest_pinned_reference_as_such() {
        let project = Project::new();
        materialized(&project, MANIFEST);
        oci_holder(
            &project,
            MANIFEST,
            &format!("example.test/base@{MANIFEST}"),
            90,
        );

        assert_eq!(
            project
                .plan(week())
                .entry(&flattened_name(MANIFEST))
                .expect("one entry")
                .reconstruction(),
            Reconstruction::DigestPinned
        );

        let tagged = Project::new();
        materialized(&tagged, MANIFEST);
        oci_holder(&tagged, MANIFEST, "example.test/base:3", 90);

        assert_eq!(
            tagged
                .plan(week())
                .entry(&flattened_name(MANIFEST))
                .expect("one entry")
                .reconstruction(),
            Reconstruction::Reference
        );

        // The reference is parsed, never scanned for a separator: text
        // carrying `@sha256:` that no reference parser accepts pins nothing,
        // and the weaker claim is the honest one.
        let unparsed = Project::new();
        materialized(&unparsed, MANIFEST);
        oci_holder(
            &unparsed,
            MANIFEST,
            "example.test/base@sha256:not-a-digest",
            90,
        );

        assert_eq!(
            unparsed
                .plan(week())
                .entry(&flattened_name(MANIFEST))
                .expect("one entry")
                .reconstruction(),
            Reconstruction::Reference
        );
    }

    /// The OCI sweep reads and writes one directory.
    #[test]
    fn the_oci_sweep_reaches_nothing_outside_its_own_directory() {
        let project = Project::new();
        materialized(&project, MANIFEST);
        oci_holder(&project, MANIFEST, "example.test/base:3", 90);
        let blobs = project.cache().join(BLOBS).path();
        std::fs::create_dir_all(&blobs).expect("a writable cache");
        std::fs::write(blobs.join("sha256-0f"), b"layer").expect("a writable cache");

        project.apply(week());

        assert!(blobs.join("sha256-0f").exists());
    }

    /// A failed operation realized nothing, so its link corroborates against
    /// nothing and ages on the ordinary evidence.
    #[test]
    fn a_failed_operations_link_corroborates_against_nothing_and_still_ages() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = project.resolution(days_ago(90));
        let failed = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution,
            refusal("nix_installable_unrealized"),
            at(days_ago(90)),
        );
        project.admit(
            failed.id(),
            RuntimeResolutionResult::DOMAIN,
            &failed.to_canonical_bytes(),
        );
        project.link(resolution, &output);

        assert_eq!(
            project
                .plan(week())
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Releasable
        );
    }

    /// A cache root that never came into being is an empty report, and no
    /// directory is created to produce it.
    #[test]
    fn a_cache_that_does_not_exist_yet_reports_nothing_and_creates_nothing() {
        let root = tempfile::tempdir().expect("a temporary project");
        let content = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();

        let report = plan_reclamation(
            &content,
            &registry,
            &provider_cache_root(root.path()),
            week(),
            now(),
        )
        .expect("the history reads");

        assert!(report.entries().is_empty());
        assert_eq!(report.form(), ReclamationForm::Plan);
        assert_eq!(report.idle_days(), 7);
        assert!(!provider_cache_root(root.path()).path().exists());
    }

    /// A plan's own report is available before anything is deleted, which is
    /// what lets a caller say what it is about to do.
    #[test]
    fn a_staged_reclamation_states_its_decision_before_removing_anything() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        let staged = stage_reclamation(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");

        assert_eq!(staged.decided().counted(Disposition::Released), 1);
        assert_eq!(staged.decided().form(), ReclamationForm::Apply);
        assert!(
            !project.nix().join(output.file_name().unwrap()).exists(),
            "nothing named by an adapter is left where the adapter looks"
        );
        assert_eq!(staged.remove().counted(Disposition::Released), 1);
    }

    /// A hold that cannot be taken stops the operation, rather than being
    /// carried forward as an absence nothing consults.
    ///
    /// The lock name is made a directory, which is a refusal of the *open*
    /// rather than of the wait — the wait itself is blocking and an ordinary
    /// contender would simply queue behind it. What matters is that the cache
    /// beside it is perfectly readable and holds a releasable entry, so the
    /// assessment and the staging would both have succeeded and would both
    /// have run with no exclusion at all.
    #[test]
    fn a_refused_hold_stages_nothing() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        let cache = project.cache();
        std::fs::create_dir_all(cache.path().join(RECLAMATION_LOCK))
            .expect("something that is not a lock file stands at the lock name");

        let refused = stage_reclamation(&project.content, &project.registry, &cache, week(), now())
            .expect_err("the hold could not be taken");

        assert!(
            matches!(refused, ReclamationError::Unsynchronized(_)),
            "and it is reported as the synchronization failure it is: {refused}"
        );
        assert!(
            refused.to_string().contains("nothing was staged"),
            "the refusal says what did not happen: {refused}"
        );
        assert!(
            std::error::Error::source(&refused).is_some(),
            "and it carries the operating system's own refusal beneath it"
        );
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("the held-roots directory lists")
                .count(),
            1,
            "the entry an unheld reclamation would have renamed away is untouched"
        );
    }

    /// The descriptor chain is checked again after staging: exchanging the
    /// sweep parent for a link cannot redirect delayed deletion outside the
    /// cache, and is reported as a refused removal instead.
    #[test]
    fn a_parent_swap_between_staging_and_removal_is_refused_without_touching_its_target() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        let outside = tempfile::tempdir().expect("an external directory");
        let sentinel = outside.path().join("must-survive");
        std::fs::write(&sentinel, b"outside the cache").expect("a sentinel");
        let displaced = project.root.path().join("displaced-held-roots");

        let staged = staged_with(
            &project,
            &SwappingTheParentAfterStaging {
                project: &project,
                displaced: displaced.clone(),
                elsewhere: outside.path().to_path_buf(),
                swapped: std::cell::Cell::new(false),
            },
        );
        assert_eq!(staged.decided().counted(Disposition::Released), 1);

        let report = staged.remove();
        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(REMOVAL_REFUSED), "{entry:?}");
        assert!(
            sentinel.exists(),
            "the external directory was never traversed"
        );
        assert!(
            std::fs::read_dir(&displaced)
                .expect("the original held directory remains")
                .next()
                .is_some(),
            "the staged entry remains in the detached original directory"
        );
    }

    /// Storage that cannot answer is not an empty cache, and says so.
    #[test]
    fn a_history_that_cannot_be_read_is_a_refusal_rather_than_an_empty_report() {
        let error = ReclamationError::from(RecoveryFailure::Integrity(
            giwri_store::IntegrityFailureKind::PartiallyVisibleGroup,
        ));
        assert!(error.to_string().contains("nothing may be released"));
        assert!(std::error::Error::source(&error).is_some());
        assert!(format!("{error:?}").contains("Unreadable"));
    }

    /// A removal the filesystem refuses *after* the rename succeeded leaves
    /// the entry staged under its engine-private name, reported as retained,
    /// for the next invocation to finish.
    #[test]
    fn a_removal_refused_after_staging_is_reported_and_left_for_the_next_invocation() {
        let project = Project::new();
        materialized(&project, MANIFEST);
        oci_holder(&project, MANIFEST, "example.test/base:3", 90);

        let staged = stage_reclamation(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");
        assert_eq!(staged.decided().counted(Disposition::Released), 1);

        let open = std::fs::metadata(project.oci())
            .expect("a readable cache")
            .permissions();
        std::fs::set_permissions(project.oci(), std::fs::Permissions::from_mode(0o500))
            .expect("a settable mode");
        let report = staged.remove();
        std::fs::set_permissions(project.oci(), open).expect("a settable mode");

        let entry = report
            .entry(&flattened_name(MANIFEST))
            .expect("one entry")
            .clone();
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(REMOVAL_REFUSED), "{entry:?}");

        project.apply(week());
        assert_eq!(
            std::fs::read_dir(project.oci())
                .expect("a readable cache")
                .count(),
            0,
            "the next invocation removes what the first staged and could not"
        );
    }

    /// Every family the scan reads is one it may fail to read, and a family
    /// storage cannot answer for stops the whole invocation rather than
    /// reading as an empty cache.
    #[test]
    fn a_family_the_store_cannot_answer_for_stops_the_whole_scan() {
        for (family, domain) in [
            (RecordKind::RuntimeResolution, RuntimeResolution::DOMAIN),
            (
                RecordKind::RuntimeResolutionResult,
                RuntimeResolutionResult::DOMAIN,
            ),
            (RecordKind::Waking, Waking::DOMAIN),
            (RecordKind::WakingResult, WakingResult::DOMAIN),
        ] {
            let objects = tempfile::tempdir().expect("a temporary store");
            let content = ContentStore::new(
                giwri_store::LocalObjectStore::create(objects.path()).expect("a writable store"),
            );
            let registry = MemoryRecordRegistry::new();
            let preserved = content
                .preserve(domain, b"{\"schema\":1}")
                .expect("an available store");
            let mut transaction = registry.begin().expect("an open registry");
            transaction
                .admit(RecordId::generate(family), preserved)
                .expect("a fresh identity");
            transaction.finalize().expect("the admission is durable");

            // The body is gone from under the registry that still names it.
            std::fs::remove_dir_all(
                objects.path().join(
                    giwri_domain::EnginePrivateRoot::giwri_state()
                        .location()
                        .as_str(),
                ),
            )
            .expect("the store is ours");

            let refused = plan_reclamation(
                &content,
                &registry,
                &EnginePrivateLocation::named(""),
                week(),
                now(),
            )
            .expect_err("the family cannot be read");
            assert!(
                matches!(refused, ReclamationError::Unreadable(_)),
                "{family:?}: {refused}"
            );
        }
    }

    /// Several unreadable bodies are counted rather than listed as one.
    #[test]
    fn several_unreadable_bodies_are_counted_in_the_report() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        for _ in 0..2 {
            project.admit(
                RecordId::generate(RecordKind::RuntimeResolution),
                RuntimeResolution::DOMAIN,
                b"{\"schema\":1}",
            );
        }

        let entry = project
            .plan(week())
            .entry(&output.display().to_string())
            .expect("one entry")
            .clone();

        assert!(
            entry
                .reasons()
                .iter()
                .any(|reason| reason.detail().contains("2 recorded bodies")),
            "{entry:?}"
        );
    }

    /// An entry an earlier invocation renamed and could not delete holds
    /// nothing and explains nothing; it goes, whoever staged it.
    #[test]
    fn an_entry_an_earlier_invocation_staged_is_finished_by_this_one() {
        let project = Project::new();
        let abandoned = project.nix().join("releasing.1.0");
        std::os::unix::fs::symlink(project.output("aaa-env"), &abandoned)
            .expect("a writable cache");

        let report = project.plan(week());
        assert!(
            report.entries().is_empty(),
            "a staged entry is not residency anybody holds: {report:?}"
        );
        assert!(abandoned.exists(), "and planning removes nothing");

        project.apply(week());
        assert!(!abandoned.exists());
    }

    /// The residue predicate governs both sweeps, not only the one whose
    /// adapter spells it.
    #[test]
    fn an_unfinished_transfer_beneath_the_held_roots_is_live_workspace_too() {
        let project = Project::new();
        let live = format!("aaa.partial.{}.0", std::process::id());
        std::fs::write(project.nix().join(&live), b"in flight").expect("a writable cache");
        let dead = "bbb.partial.999999999.0";
        std::fs::write(project.nix().join(dead), b"residue").expect("a writable cache");

        let report = project.plan(week());

        let entry = report.entry(&live).expect("the in-flight entry").clone();
        assert_eq!(entry.provider(), NIX_PROVIDER);
        assert!(entry.held_for(IN_FLIGHT_WORKSPACE), "{entry:?}");
        assert_eq!(
            report.entry(dead),
            None,
            "abandoned residue belongs to the provider's own sweep"
        );
        assert!(project.nix().join(dead).exists());
    }

    /// A `roots/` entry that is not a directory is not a materialization this
    /// engine wrote.
    #[test]
    fn an_entry_beneath_the_materializations_that_is_not_a_directory_is_held() {
        let project = Project::new();
        std::fs::write(project.oci().join("stray"), b"not a tree").expect("a writable cache");

        let entry = project
            .plan(week())
            .entry("stray")
            .expect("the stray entry is reported")
            .clone();

        assert_eq!(entry.provider(), OCI_PROVIDER);
        assert!(entry.held_for(UNEXPECTED_ENTRY), "{entry:?}");
        assert!(project.oci().join("stray").exists());
    }

    /// Several results hold one materialization. The group's age is its
    /// youngest evidence, and a holder nothing can date makes the whole group
    /// undatable.
    #[test]
    fn a_materialization_several_results_hold_takes_its_age_from_the_youngest() {
        let dated = Project::new();
        materialized(&dated, MANIFEST);
        oci_holder(&dated, MANIFEST, "example.test/base:3", 90);
        oci_holder(&dated, MANIFEST, "example.test/base:3", 60);
        // Older than the youngest already seen: a holder never ages a group
        // backwards.
        oci_holder(&dated, MANIFEST, "example.test/base:3", 80);

        let entry = dated
            .plan(week())
            .entry(&flattened_name(MANIFEST))
            .expect("one entry")
            .clone();
        assert_eq!(entry.disposition(), Disposition::Releasable);
        assert_eq!(entry.idle_ms(), Some(60 * MILLISECONDS_PER_DAY));

        let undatable = Project::new();
        materialized(&undatable, MANIFEST);
        oci_holder(&undatable, MANIFEST, "example.test/base:3", 90);
        let unrecorded = RecordId::generate(RecordKind::RuntimeResolution);
        undatable.resolved(
            unrecorded,
            REALIZATION_CLASS,
            MANIFEST,
            "example.test/base:3",
        );
        // And a datable holder behind an undatable one does not restore an
        // age the group has already lost.
        oci_holder(&undatable, MANIFEST, "example.test/base:3", 70);

        let entry = undatable
            .plan(week())
            .entry(&flattened_name(MANIFEST))
            .expect("one entry")
            .clone();
        assert_eq!(entry.disposition(), Disposition::Held);
        assert!(entry.held_for(NO_RECORD), "{entry:?}");
        assert_eq!(entry.idle_ms(), None);
    }

    /// The reported vocabulary is stable, and every value prints.
    #[test]
    fn the_reported_vocabulary_is_stable() {
        assert_eq!(ReclamationForm::Plan.keyword(), "plan");
        assert_eq!(ReclamationForm::Apply.keyword(), "apply");
        assert_eq!(Disposition::Releasable.keyword(), "releasable");
        assert_eq!(Disposition::Held.keyword(), "held");
        assert_eq!(Disposition::Released.keyword(), "released");
        assert_eq!(Disposition::Retained.keyword(), "retained");
        assert_eq!(Reconstruction::Reference.keyword(), "reference");
        assert_eq!(Reconstruction::DigestPinned.keyword(), "digest-pinned");
        let reason = HoldReason::new(NOT_IDLE, "seen yesterday");
        assert_eq!(reason.code(), NOT_IDLE);
        assert_eq!(reason.detail(), "seen yesterday");
        assert_eq!(reason.to_string(), "not_idle: seen yesterday");
        assert!(format!("{:?}", week()).contains("IdleThreshold"));
        assert_eq!(
            ReclamationEntry {
                provider: NIX_PROVIDER,
                key: String::new(),
                holds: Vec::new(),
                disposition: Disposition::Held,
                reasons: Vec::new(),
                reconstruction: Reconstruction::Reference,
                clock: ClockQuality::Synchronized,
                idle_ms: None,
            }
            .clock_keyword(),
            "synchronized"
        );
    }

    /// The engine-private cache root is anchored through a no-follow descent
    /// of its final component, so a symbolic link standing where the engine's
    /// own directory should be anchors nothing: reclamation reads no entries,
    /// renames nothing, and the directory the link chose is untouched.
    #[test]
    fn a_cache_root_a_symlink_stands_at_reclaims_nothing() {
        let project = Project::new();
        let victim = project.root.path().join("victim");
        std::fs::create_dir_all(victim.join(HELD_ROOTS)).expect("a writable victim");
        std::fs::create_dir_all(victim.join(ROOTS)).expect("a writable victim");
        // The one shape reclamation removes with no recorded history behind
        // it: a staging name an earlier invocation is presumed to have left.
        let bait = victim.join(HELD_ROOTS).join("releasing.1.0");
        std::fs::write(&bait, b"somebody else's data").expect("a writable victim");

        std::fs::remove_dir_all(project.cache().path()).expect("a removable cache");
        std::os::unix::fs::symlink(&victim, project.cache().path()).expect("a writable project");

        let planned = project.plan(week());
        assert!(
            planned.entries().is_empty(),
            "a link is not the engine's own cache: {planned:?}"
        );
        let applied = project.apply(week());
        assert!(applied.entries().is_empty(), "{applied:?}");
        assert!(
            bait.exists(),
            "the directory the link chose is not the directory reclamation may empty"
        );
    }

    /// The case the final-component test cannot reach, and the one the earlier
    /// anchor followed without a word: a link standing at the project's
    /// *engine-state* directory redirects the whole of `.giwri/runtime` before
    /// the last component is ever resolved, and every rename and recursive
    /// removal below it then runs inside a directory somebody else chose.
    #[test]
    fn a_symlinked_engine_state_parent_reclaims_nothing() {
        let project = Project::new();
        let victim = project.root.path().join("victim");
        let redirected = victim.join(RUNTIME_DIRECTORY);
        std::fs::create_dir_all(redirected.join(HELD_ROOTS)).expect("a writable victim");
        std::fs::create_dir_all(redirected.join(ROOTS)).expect("a writable victim");
        let bait = redirected.join(HELD_ROOTS).join("releasing.1.0");
        std::fs::write(&bait, b"somebody else's data").expect("a writable victim");

        let engine_state = project
            .root
            .path()
            .join(EnginePrivateRoot::giwri_state().location().as_str());
        std::fs::remove_dir_all(&engine_state).expect("a removable engine state");
        std::os::unix::fs::symlink(&victim, &engine_state).expect("a writable project");

        let planned = project.plan(week());
        assert!(
            planned.entries().is_empty(),
            "a link at the engine-state parent is not the engine's own cache: {planned:?}"
        );
        let applied = project.apply(week());
        assert!(applied.entries().is_empty(), "{applied:?}");
        assert!(
            bait.exists(),
            "the directory the link chose is not the directory reclamation may empty"
        );
    }

    /// The window this closes opens *after* the assessment: a name decided
    /// releasable and then replaced would otherwise be renamed into the
    /// staging name and recursively removed as though the decision had been
    /// about the replacement. The entry is retained and the report says why.
    #[test]
    fn a_leaf_replaced_between_assessment_and_staging_is_retained_and_reported() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = settled(&project, &output, 90);

        let (assessed, abandoned) = assess_cache(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");

        // The replacement: the same name, the same kind, a different object.
        let name = project.nix().join(resolution.to_string());
        std::fs::remove_file(&name).expect("a writable cache");
        std::os::unix::fs::symlink(project.output("bbb-env"), &name).expect("a writable cache");

        let report = stage(assessed, abandoned, week(), None, &HostMutations).remove();

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(ENTRY_REPLACED), "{entry:?}");
        assert!(
            std::fs::symlink_metadata(&name).is_ok(),
            "the replacement is somebody else's and stays"
        );
    }

    /// A seam that replaces the contested name in the instant *between* the
    /// identity confirmation and the move — the window a confirm-then-rename
    /// staging left open, and the one the acquisition closes.
    ///
    /// The replacement is staged inside `exchange`, immediately before the
    /// kernel operation that takes the name, which is as close to the race as a
    /// single-threaded specimen can get and closer than any real writer would
    /// manage.
    struct ReplacingBeforeTheExchange {
        /// Which acquisition to race, counting from one. The staging of one
        /// entry is the first; its removal is the second.
        at: u32,
        seen: std::cell::Cell<u32>,
    }

    impl ReplacingBeforeTheExchange {
        fn acquisition(at: u32) -> Self {
            Self {
                at,
                seen: std::cell::Cell::new(0),
            }
        }
    }

    impl Mutations for ReplacingBeforeTheExchange {
        fn exchange(
            &self,
            directory: &Directory,
            a: &OsStr,
            b: &OsStr,
        ) -> std::io::Result<giwri_threshold::anchored_walk::Exchanged> {
            self.seen.set(self.seen.get() + 1);
            if self.seen.get() == self.at {
                // Through the held directory rather than by pathname, so the
                // racer needs to know nothing about where the cache is — only
                // that this is the name the protocol is about to take.
                directory.remove(a, false).expect("a writable cache");
                directory
                    .create_file(a, b"somebody else's data", 0o600)
                    .expect("a writable cache");
            }
            directory.exchange_within(a, b)
        }
    }

    /// The window the acquisition closes, and the one the identity confirmation
    /// alone could not: a replacement swapped in *after* the confirmation
    /// returned and before the move.
    ///
    /// Confirm-then-rename would have moved that replacement into the staging
    /// name and deleted it, on the strength of a proof about the object it
    /// displaced. Taking the name atomically and re-proving what moved under a
    /// name nothing else is racing for refuses instead, and puts the stranger
    /// back exactly where it was found.
    #[test]
    fn a_leaf_replaced_after_the_confirmation_is_put_back_and_reported() {
        let project = Project::new();
        let output = project.output("aaa-env");
        let resolution = settled(&project, &output, 90);
        let name = project.nix().join(resolution.to_string());

        let report = staged_and_removed(&project, &ReplacingBeforeTheExchange::acquisition(1));

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Retained);
        assert!(entry.held_for(ENTRY_REPLACED), "{entry:?}");
        assert_eq!(
            std::fs::read(&name).expect("the replacement is still standing"),
            b"somebody else's data",
            "the replacement is somebody else's and is exactly where it was found"
        );
    }

    /// The same window, one stage later: an entry proved and moved aside, and
    /// then replaced under its staging name before the removal takes it.
    ///
    /// The staging name is engine-private and minted per process, so nothing
    /// ordinary writes it — but the removal is recursive, and a recursive
    /// unlink is not something to run on the strength of a proof about an
    /// object that is no longer there. It is taken and re-proved the same way,
    /// so the replacement survives and the report says the entry was retained.
    #[test]
    fn a_staged_entry_replaced_before_its_removal_is_put_back_and_reported() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        let report = staged_and_removed(&project, &ReplacingBeforeTheExchange::acquisition(2));

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(
            entry.disposition(),
            Disposition::Retained,
            "a removal that could not be proved downgrades the release: {entry:?}"
        );
        assert!(entry.held_for(REMOVAL_REFUSED), "{entry:?}");
        let standing: Vec<_> = std::fs::read_dir(project.nix())
            .expect("a readable cache")
            .flatten()
            .map(|entry| std::fs::read(entry.path()).expect("a readable cache"))
            .collect();
        assert_eq!(
            standing,
            vec![b"somebody else's data".to_vec()],
            "the replacement is somebody else's and was neither moved nor deleted"
        );
    }

    /// A seam standing in for a filesystem with no atomic exchange, which is
    /// what the protocol's fallback exists for and what no filesystem this
    /// suite can mount would give it.
    struct WithoutAnExchange;

    impl Mutations for WithoutAnExchange {
        fn exchange(
            &self,
            _directory: &Directory,
            _a: &OsStr,
            _b: &OsStr,
        ) -> std::io::Result<giwri_threshold::anchored_walk::Exchanged> {
            Ok(giwri_threshold::anchored_walk::Exchanged::Unsupported)
        }
    }

    /// A filesystem with no `RENAME_EXCHANGE` still releases: the protocol
    /// falls back to a no-replace rename aside, which is equally atomic in the
    /// move, and the entry is proved under the staging name exactly as it would
    /// have been.
    #[test]
    fn a_filesystem_without_an_exchange_still_releases_through_the_fallback() {
        let project = Project::new();
        let output = project.output("aaa-env");
        settled(&project, &output, 90);

        let report = staged_and_removed(&project, &WithoutAnExchange);

        let entry = report
            .entry(&output.display().to_string())
            .expect("one entry");
        assert_eq!(entry.disposition(), Disposition::Released, "{entry:?}");
        assert_eq!(
            std::fs::read_dir(project.nix())
                .expect("a readable cache")
                .count(),
            0,
            "the link is gone, however the name was taken"
        );
    }

    /// The lock stands beside the two provider directories, excludes a second
    /// reclamation, and admits a second provider write.
    ///
    /// Every hold is taken non-blocking here, because a specimen that waited on
    /// a lock it also holds would not fail — it would hang.
    #[test]
    fn the_reclamation_lock_excludes_reclamation_and_admits_provider_writes() {
        use posix::fcntl::FlockArg;

        let project = Project::new();
        let lock_file = project.cache().path().join(RECLAMATION_LOCK);

        let taken = |argument| {
            Flock::lock(
                std::fs::File::open(&lock_file).expect("the lock file stands"),
                argument,
            )
            .is_ok()
        };

        // A provider write is holding it shared.
        let shared = hold_for_provider_write(&project.cache()).expect("a provider hold");
        assert!(lock_file.exists(), "the lock stands beside the sweeps");
        assert!(
            taken(FlockArg::LockSharedNonblock),
            "a second provider write proceeds beside the first"
        );
        assert!(
            !taken(FlockArg::LockExclusiveNonblock),
            "a reclamation does not stage while a provider is writing"
        );
        drop(shared);

        // Reclamation is holding it exclusively, from the assessment through
        // the removal — including after the registry handle is dropped.
        let staged = stage_reclamation(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");
        assert!(
            !taken(FlockArg::LockSharedNonblock),
            "no provider writes while an entry is being moved aside and deleted"
        );
        drop(staged.remove());
        assert!(
            taken(FlockArg::LockExclusiveNonblock),
            "and the hold is released with the staging it covered"
        );
    }

    /// The same protection where there is no report entry to downgrade: an
    /// abandoned staging name replaced after it was assessed is not removed
    /// either, because the removal was decided about an object that is gone.
    #[test]
    fn an_abandoned_staging_name_replaced_after_assessment_is_not_removed() {
        let project = Project::new();
        // A releasable entry beside it, so this specimen exercises the move
        // aside as well as the refusal: the two are decided independently and
        // one refusing must not stop the other.
        let output = project.output("aaa-env");
        settled(&project, &output, 90);
        let abandoned_name = project.nix().join("releasing.1.0");
        std::os::unix::fs::symlink(project.output("aaa-env"), &abandoned_name)
            .expect("a writable cache");

        let (assessed, abandoned) = assess_cache(
            &project.content,
            &project.registry,
            &project.cache(),
            week(),
            now(),
        )
        .expect("the history reads");

        std::fs::remove_file(&abandoned_name).expect("a writable cache");
        std::fs::write(&abandoned_name, b"somebody else's data").expect("a writable cache");

        let report = stage(assessed, abandoned, week(), None, &HostMutations).remove();

        assert_eq!(
            report
                .entry(&output.display().to_string())
                .expect("one entry")
                .disposition(),
            Disposition::Released,
            "a staged entry is not residency anybody holds, so it stops nothing: {report:?}"
        );
        assert!(
            abandoned_name.exists(),
            "what stands at the name now was never assessed and is not this operation's to remove"
        );
    }

    /// An entry whose identity could never be read at all is refused rather
    /// than removed: absence of proof is not proof of sameness, and nothing
    /// destructive may run on a name nothing describes.
    #[test]
    fn an_entry_that_was_never_observed_is_never_removed() {
        let project = Project::new();
        let stray = project.nix().join("stray");
        std::fs::write(&stray, b"unassessed").expect("a writable cache");
        let cache = project.cache().open().expect("the cache anchors");
        let directory = Arc::new(
            cache
                .descend(OsStr::new(HELD_ROOTS))
                .expect("the held roots descend"),
        );

        let entry = HeldEntry {
            directory,
            name: OsString::from("stray"),
            identity: None,
        };

        let refused = entry
            .remove(&HostMutations)
            .expect_err("nothing describes this name");
        assert!(refused.to_string().contains("never observed"), "{refused}");
        assert!(stray.exists());
    }
}
