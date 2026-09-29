//! Reconstructing the execution frontier of a reopened project, from recorded
//! facts and nothing else.
//!
//! `docs/control-execution-semantics.md` states the obligation:
//!
//! > Resume must not depend on retaining one live scheduler continuation.
//! > Restarting reconstructs unresolved work from the exact recorded frontier.
//!
//! and then gives the whole inferred-state table, which this module implements
//! literally — one arm of [`FrontierState`] per row, decided from admitted
//! records alone:
//!
//! ```text
//! Activation exists, no Waking, no terminal disposition
//!     -> no physical attempt is authorized yet
//!
//! Activation input-conflict fact + input_conflicted terminal disposition
//!     -> immutable inputs contradicted before execution; no Waking is expected
//!
//! Waking exists, no WakingResult
//!     -> attempt may have executed; outcome is incomplete/ambiguous
//!
//! WakingResult exists, Activation unresolved
//!     -> terminal attempt observed; another Waking may still be allowed
//!
//! ActivationResolution exists
//!     -> Activation resolved for downstream semantic dataflow
//!
//! terminal disposition exists without ActivationResolution
//!     -> Activation is terminal without a semantic result value
//! ```
//!
//! # Nothing is inferred from absence except the row that says so
//!
//! The third row is the one that costs something. A recorded Waking with no
//! `WakingResult` is *potentially executed*, and the engine may not decide
//! otherwise:
//!
//! > Recovery must never infer from absence of a later process-start/exit
//! > observation that the process definitely did not run.
//!
//! So that row does not become a failure, a timeout, or a never-started
//! attempt. It becomes a [`ReplayDecision`] under the effective
//! `ambiguous_retry` policy the Waking itself recorded, and [`crate::ambiguous`]
//! owns what that decides. Reconstruction writes nothing at all: it is a read
//! of durable state, so there is no moment at which it could invent a fact to
//! make the frontier tidier.
//!
//! The second row costs the opposite thing. An `input_conflicted` Activation is
//! *already terminal* and "must not be converted into an incomplete or
//! retryable Waking state on resume", so it is matched before any attempt
//! reasoning is reached.
//!
//! # Verification is the ordinary verifier
//!
//! Before any of that, the reopened state is walked by
//! [`giwri_store::verify`] and classified by [`RecoveryState`] — the ordinary
//! trusted verifier and the ordinary recovery classifier, composed here rather
//! than reimplemented. Record bodies are then read through
//! [`giwri_store::ContentStore::load`], the same trusted read every ordinary
//! lookup uses, which verifies the bytes against the identity that named them;
//! and each body is turned back into a value by the decoder that sits beside
//! its own encoder. This module owns no digest, no key-matching rule, and no
//! record decoder of its own.
//!
//! # Fail closed
//!
//! `docs/crash-and-power-loss-durability-contract.md` §9 lists the invalid
//! recovered states, and every one of them ends here as a
//! [`RecoveryFailure`] rather than as a frontier:
//!
//! ```text
//! admission names a record body the CAS cannot provide  -> Integrity
//! one RecordId admitted to two different body digests   -> Integrity
//! only part of an atomic record group is visible        -> Integrity
//! an acknowledged value no longer verifies              -> Integrity
//! user code could execute before its Waking was durable -> UnauthorizedExecution
//! ```
//!
//! The last is this layer's own, because only this layer knows what a
//! `WakingResult` implies: it is the terminal fact of a *physical attempt*, so
//! one whose Waking is not authoritative is evidence that a process was
//! observed under authority that is not there. That is §9's "user code could
//! execute before its required Waking became durably authoritative", and it is
//! refused rather than explained away.
//!
//! > **Invalid states are storage/integrity failures. GIWRI must fail closed
//! > rather than infer a convenient historical interpretation.**
//!
//! Truthful partial completion is the opposite case and is never touched. A
//! `WakingResult` recorded without the `ActivationResolution` that would have
//! settled its Activation is the recorded state meaning *another attempt may
//! still be allowed*; recovery reports it and rolls nothing back.
//!
//! # Resume is decentralized
//!
//! [`ExecutionFrontier::resume`] mints a fresh [`ExecutionContinuationId`]
//! every time it is called, and nothing here takes a lock, claims a frontier,
//! or refuses a second caller:
//!
//! > GIWRI does not use distributed locks to prevent independent replicas from
//! > resuming the same previously recorded frontier. Concurrent independent
//! > resumes create sibling `ExecutionContinuation`s.
//!
//! > **GIWRI coordinates within a continuation and reconciles between
//! > continuations.**

use crate::ambiguous::{AmbiguousWaking, ReplayDecision};
use crate::boundary_failure::BoundaryFailure;
use crate::capture::CaptureRecord;
use crate::exec_records::{ActivationResolutionFacts, Waking, WakingResultFacts, misadmitted};
use crate::input_conflict::{InputConflictFacts, TerminalDisposition};
use crate::input_resolution::ResolvedInputSet;
use crate::provenance::{
    ActivationRecord, ExecutionContinuationRecord, GraphInstanceRecord, is_execution_segment_family,
};
use crate::publish::PublishAttempt;
use crate::record_encoding::RecordDecodeError;
use crate::reuse_decision::ReuseDecision;
use crate::runtime_resolution::{RuntimeResolution, RuntimeResolutionResult};
use crate::stdio_fragment::StdioFragment;
use giwri_domain::{
    ActivationId, ContentDigest, ExecutionContinuationId, RecordId, RecordKind, WakingId,
};
use giwri_grammar::Disposition;
use giwri_store::{
    ContentStore, EnumeratesContent, IntegrityFailureKind, PhysicalObjectStore, Promised,
    RecordRegistry, RecordTransaction, RecoveryState, RegisteredRecord, RegistryCapabilities,
    StoreError, StoreErrorKind, StoreResult, verify,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

/// Why a reopened project's frontier could not be reconstructed.
///
/// None of these is a workflow outcome, and none is repairable here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryFailure {
    /// The durable state is one the durability contract calls invalid.
    Integrity(IntegrityFailureKind),
    /// An admitted record body could not be read back into the value its
    /// family states.
    Undecodable {
        /// The record whose body would not decode.
        record: RecordId,
        /// What the family's own decoder refused.
        cause: RecordDecodeError,
    },
    /// A terminal attempt fact exists whose Waking is not authoritative: user
    /// code was observed under authority the recovered state does not hold.
    UnauthorizedExecution {
        /// The attempt the result names.
        waking: giwri_domain::WakingId,
        /// The terminal fact that names it.
        result: RecordId,
    },
    /// Storage could not answer, so the recovered state is unknown rather than
    /// valid.
    Storage(StoreError),
    /// The selected continuation does not name a complete, valid, unambiguous
    /// branch that this build can safely reconstruct.
    InvalidBranch {
        /// The concrete lineage or ownership defect, including the record when
        /// one made the defect observable.
        detail: String,
    },
}

impl fmt::Display for RecoveryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integrity(kind) => write!(f, "integrity failure: {kind}"),
            Self::Undecodable { record, cause } => {
                write!(f, "the body of {record} could not be read: {cause}")
            }
            Self::UnauthorizedExecution { waking, result } => write!(
                f,
                "{result} is the terminal fact of {waking}, which is not authoritative: user \
                 code could have executed before its Waking was durable"
            ),
            Self::Storage(error) => error.fmt(f),
            Self::InvalidBranch { detail } => {
                write!(f, "selected execution branch is invalid: {detail}")
            }
        }
    }
}

impl std::error::Error for RecoveryFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Undecodable { cause, .. } => Some(cause),
            Self::Storage(error) => Some(error),
            Self::Integrity(_)
            | Self::UnauthorizedExecution { .. }
            | Self::InvalidBranch { .. } => None,
        }
    }
}

impl From<StoreError> for RecoveryFailure {
    fn from(value: StoreError) -> Self {
        Self::Storage(value)
    }
}

/// Where one Activation stood when the durable state was last written.
///
/// One arm per row of the inferred-state table, and no arm for anything the
/// table does not name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrontierState {
    /// No Waking and no terminal disposition: no physical attempt is
    /// authorized yet.
    NoAttemptAuthorized,
    /// The immutable inputs contradicted before execution. Terminal, with no
    /// Waking expected and nothing to retry.
    InputConflicted {
        /// The durable conflict evidence that decided it.
        conflict: RecordId,
    },
    /// A Waking exists and never reported. The attempt may have executed, and
    /// the effective policy it recorded decides whether another may follow.
    Ambiguous(ReplayDecision),
    /// A terminal attempt was observed and left the Activation unresolved, so
    /// another Waking may still be allowed.
    AttemptObserved {
        /// The attempt that reported.
        waking: giwri_domain::WakingId,
        /// What it was classified as.
        disposition: Disposition,
    },
    /// The Activation is resolved for downstream semantic dataflow.
    Resolved {
        /// The attempt whose values resolved it.
        basis: giwri_domain::WakingId,
    },
    /// The Activation is resolved by exact substitution: no attempt was made,
    /// and its values are the values a prior resolution already stated.
    ///
    /// Its own row rather than a widening of [`FrontierState::Resolved`], for
    /// exactly the reason [`FrontierState::BoundaryResolved`] is its own: that
    /// row's `basis` is a non-optional attempt identity, and a substituted
    /// Activation has none. Naming the source instead keeps `Resolved`
    /// meaning what it has always meant.
    SubstitutionResolved {
        /// The prior resolution its values were substituted from.
        source: RecordId,
    },
    /// The Activation is terminal without a semantic result value.
    TerminalWithoutValue {
        /// The terminal disposition it reached.
        disposition: Disposition,
    },
    /// An engine-side boundary Activation completed its filesystem crossing
    /// and is resolved for downstream semantic dataflow.
    ///
    /// A boundary Capture has no Waking and mints no `ActivationResolution`:
    /// the durably recorded observation *is* the operation, so the observation
    /// is what says the Activation resolved. This row is cause-neutral — it
    /// names the observation rather than a basis attempt — which is what keeps
    /// [`FrontierState::Resolved`]'s non-optional `basis` untouched.
    BoundaryResolved {
        /// The recorded observation that completed it.
        observation: RecordId,
    },
}

impl FrontierState {
    /// The stable name of this row, for diagnostics that group by state.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::NoAttemptAuthorized => "no_attempt_authorized",
            Self::InputConflicted { .. } => "input_conflicted",
            Self::Ambiguous(_) => "ambiguous",
            Self::AttemptObserved { .. } => "attempt_observed",
            Self::Resolved { .. } => "resolved",
            Self::SubstitutionResolved { .. } => "substitution_resolved",
            Self::TerminalWithoutValue { .. } => "terminal_without_value",
            Self::BoundaryResolved { .. } => "boundary_resolved",
        }
    }

    /// Whether the Activation has reached a semantic fate nothing may reopen.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::InputConflicted { .. }
                | Self::Resolved { .. }
                | Self::SubstitutionResolved { .. }
                | Self::TerminalWithoutValue { .. }
                | Self::BoundaryResolved { .. }
        )
    }

    /// The ambiguity governing this Activation, when a Waking never reported.
    #[must_use]
    pub const fn ambiguity(&self) -> Option<&ReplayDecision> {
        match self {
            Self::Ambiguous(decision) => Some(decision),
            _ => None,
        }
    }

    /// Whether an ordinary attempt may be created for this Activation now.
    ///
    /// An ambiguous attempt answers this with its recorded policy rather than
    /// with the state: `unsafe` leaves the Activation unresolved *and*
    /// unattemptable until somebody decides otherwise.
    #[must_use]
    pub const fn authorizes_attempt(&self) -> bool {
        match self {
            Self::NoAttemptAuthorized | Self::AttemptObserved { .. } => true,
            Self::Ambiguous(decision) => decision.replays(),
            Self::InputConflicted { .. }
            | Self::Resolved { .. }
            | Self::SubstitutionResolved { .. }
            | Self::TerminalWithoutValue { .. }
            | Self::BoundaryResolved { .. } => false,
        }
    }
}

impl fmt::Display for FrontierState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAttemptAuthorized => f.write_str("no physical attempt is authorized yet"),
            Self::InputConflicted { conflict } => write!(
                f,
                "immutable inputs contradicted before execution, witnessed by {conflict}"
            ),
            Self::Ambiguous(decision) => decision.fmt(f),
            Self::AttemptObserved {
                waking,
                disposition,
            } => write!(
                f,
                "{waking} ended '{}' and left the Activation unresolved",
                disposition.key()
            ),
            Self::Resolved { basis } => write!(f, "resolved by {basis}"),
            Self::SubstitutionResolved { source } => {
                write!(f, "resolved by exact substitution from {source}")
            }
            Self::TerminalWithoutValue { disposition } => write!(
                f,
                "terminal as '{}' without a semantic result value",
                disposition.key()
            ),
            Self::BoundaryResolved { observation } => {
                write!(f, "resolved by the boundary observation {observation}")
            }
        }
    }
}

/// One Activation, and where the recorded facts leave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationFrontier {
    activation: ActivationId,
    state: FrontierState,
}

impl ActivationFrontier {
    /// The Activation this describes.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// Where it stands.
    #[must_use]
    pub const fn state(&self) -> &FrontierState {
        &self.state
    }
}

impl fmt::Display for ActivationFrontier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.activation, self.state)
    }
}

/// Every Activation the recorded facts mention, and where each stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionFrontier {
    activations: Vec<ActivationFrontier>,
}

impl ExecutionFrontier {
    /// Every Activation with recorded history, in Activation-identity order.
    #[must_use]
    pub fn activations(&self) -> &[ActivationFrontier] {
        &self.activations
    }

    /// Where one Activation stands.
    ///
    /// An Activation no record mentions is the table's first row: nothing was
    /// authorized, so there is nothing that could have run. That is an answer
    /// rather than an absence, which is why this is total.
    #[must_use]
    pub fn of(&self, activation: ActivationId) -> &FrontierState {
        self.activations
            .iter()
            .find(|frontier| frontier.activation == activation)
            .map_or(&FrontierState::NoAttemptAuthorized, |frontier| {
                &frontier.state
            })
    }

    /// The Activations that have not reached a semantic fate.
    pub fn unresolved(&self) -> impl Iterator<Item = &ActivationFrontier> {
        self.activations
            .iter()
            .filter(|frontier| !frontier.state.is_terminal())
    }

    /// The Activations an ambiguous attempt has left blocked pending explicit
    /// reconciliation.
    ///
    /// These are exactly the `unsafe` refusals: unresolved, unattemptable, and
    /// carrying the recorded provenance of the refusal.
    pub fn blocked(&self) -> impl Iterator<Item = &ActivationFrontier> {
        self.activations.iter().filter(|frontier| {
            frontier
                .state
                .ambiguity()
                .is_some_and(|decision| !decision.replays())
        })
    }

    /// Begins a continuation that resumes this frontier.
    ///
    /// Every call mints a new identity and takes nothing: two callers resuming
    /// the same recorded frontier produce siblings, and neither is unauthorized
    /// by the other. Their divergence, if they diverge, is reconciliation —
    /// not something this layer prevents.
    #[must_use]
    pub fn resume(&self) -> ResumedContinuation {
        ResumedContinuation {
            continuation: ExecutionContinuationId::generate(),
            activations: self
                .unresolved()
                .map(|frontier| frontier.activation)
                .collect(),
        }
    }
}

impl fmt::Display for ExecutionFrontier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for frontier in &self.activations {
            writeln!(f, "{frontier}")?;
        }
        Ok(())
    }
}

/// One continuation begun over a recorded frontier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumedContinuation {
    continuation: ExecutionContinuationId,
    activations: Vec<ActivationId>,
}

impl ResumedContinuation {
    /// This continuation's own identity, distinct from every sibling's.
    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// The Activations it resumes.
    #[must_use]
    pub fn activations(&self) -> &[ActivationId] {
        &self.activations
    }
}

/// One continuation's exact direct execution segment within a selected branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinuationSegment {
    continuation: ExecutionContinuationId,
    records: Vec<RecordId>,
}

impl ContinuationSegment {
    /// The continuation that owns these records.
    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// This segment's exact admitted record identities, in canonical order.
    #[must_use]
    pub fn record_ids(&self) -> &[RecordId] {
        &self.records
    }
}

/// A verified, branch-scoped view of one selected continuation lineage.
///
/// `selected_records` is the immutable union of owner-validated segment
/// members. A consumer that needs a typed record may load its digest from this
/// slice without enumerating the mutable project registry again. The final
/// segment is the selected leaf's current direct-owner view at reconstruction's
/// single registry snapshot; every ancestor segment comes from its immediate
/// child's immutable cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRecovery {
    graph_instance: RecordId,
    graph_instance_record: GraphInstanceRecord,
    root_continuation_record: ExecutionContinuationRecord,
    admission_capture_record: CaptureRecord,
    continuation: ExecutionContinuationId,
    segments: Vec<ContinuationSegment>,
    selected_records: Vec<RegisteredRecord>,
    activation_records: Vec<ActivationRecord>,
    frontier: ExecutionFrontier,
}

struct BranchPins {
    graph_instance: RecordId,
    graph: GraphInstanceRecord,
    root: ExecutionContinuationRecord,
    admission_capture: CaptureRecord,
}

impl BranchRecovery {
    /// The exact `GraphInstance` selected for recovery.
    #[must_use]
    pub const fn graph_instance(&self) -> RecordId {
        self.graph_instance
    }

    /// The verified `GraphInstance` pins needed to reopen the original execution.
    #[must_use]
    pub const fn graph_instance_record(&self) -> &GraphInstanceRecord {
        &self.graph_instance_record
    }

    /// The unique verified root continuation for this `GraphInstance`.
    #[must_use]
    pub const fn root_continuation_record(&self) -> &ExecutionContinuationRecord {
        &self.root_continuation_record
    }

    /// The verified instance-admission Capture, including its recorded
    /// include/exclude/reserved grant evidence.
    #[must_use]
    pub const fn admission_capture_record(&self) -> &CaptureRecord {
        &self.admission_capture_record
    }

    /// The selected leaf continuation.
    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// The selected root-to-leaf lineage, with each immutable direct segment.
    #[must_use]
    pub fn segments(&self) -> &[ContinuationSegment] {
        &self.segments
    }

    /// The exact selected-lineage admissions, in canonical record-identity
    /// order, including every Activation origin and typed execution family.
    #[must_use]
    pub fn selected_records(&self) -> &[RegisteredRecord] {
        &self.selected_records
    }

    /// Whether a record belongs to this selected lineage's composed history.
    #[must_use]
    pub fn contains(&self, record: RecordId) -> bool {
        self.selected_records
            .iter()
            .any(|registered| registered.id() == record)
    }

    /// Activation origins in this selected branch, including Activations
    /// admitted before their first Waking.
    #[must_use]
    pub fn activation_records(&self) -> &[ActivationRecord] {
        &self.activation_records
    }

    /// The selected branch's composed Activation lifecycle projection.
    #[must_use]
    pub const fn frontier(&self) -> &ExecutionFrontier {
        &self.frontier
    }
}

/// The trusted reads frontier reconstruction composes, with the backends
/// erased.
///
/// Erased for the same reason [`giwri_store::verify`]'s walk is: the walk has
/// one body, so an arm nothing exercises is visibly unexercised rather than
/// hidden behind a second copy that did reach it. Neither method adds an
/// invariant — each forwards to the ordinary primitive of the same name.
trait RecordedHistory {
    /// Every admission of one record family, completely.
    fn admissions(&self, kind: RecordKind) -> StoreResult<Vec<RegisteredRecord>>;

    /// One record body, through the read that verifies it.
    fn body(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>>;
}

/// One project's durable state, as the two primitives above.
struct Durable<'engine, P: PhysicalObjectStore, R: RecordRegistry> {
    content: &'engine ContentStore<P>,
    registry: &'engine R,
}

impl<P: PhysicalObjectStore, R: RecordRegistry> RecordedHistory for Durable<'_, P, R> {
    fn admissions(&self, kind: RecordKind) -> StoreResult<Vec<RegisteredRecord>> {
        self.registry.enumerate(Some(kind))
    }

    fn body(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>> {
        self.content.load(digest)
    }
}

/// A selected lineage's immutable admission subset, decoded by the same
/// frontier implementation as project-wide recovery.
struct SelectedHistory<'history, 'engine, P: PhysicalObjectStore> {
    content: &'engine ContentStore<P>,
    admissions: &'history [RegisteredRecord],
}

impl<P: PhysicalObjectStore> RecordedHistory for SelectedHistory<'_, '_, P> {
    fn admissions(&self, kind: RecordKind) -> StoreResult<Vec<RegisteredRecord>> {
        Ok(self
            .admissions
            .iter()
            .copied()
            .filter(|registered| registered.kind() == kind)
            .collect())
    }

    fn body(&self, digest: &ContentDigest) -> StoreResult<Vec<u8>> {
        self.content.load(digest)
    }
}

/// Read-only authority adapter over one already enumerated registry vector.
///
/// Exhaustive verification and promised-state classification are intentionally
/// run against this adapter for branch recovery: they keep their ordinary
/// trusted behavior, while every registry read observes the exact same
/// `enumerate(None)` result that supplied the continuation cuts.
struct RegistrySnapshot {
    admissions: Vec<RegisteredRecord>,
}

impl RecordRegistry for RegistrySnapshot {
    type Transaction<'registry>
        = SnapshotTransaction
    where
        Self: 'registry;

    fn lookup(&self, id: RecordId) -> StoreResult<Option<RegisteredRecord>> {
        Ok(self
            .admissions
            .iter()
            .copied()
            .find(|registered| registered.id() == id))
    }

    fn enumerate(&self, kind: Option<RecordKind>) -> StoreResult<Vec<RegisteredRecord>> {
        Ok(self
            .admissions
            .iter()
            .copied()
            .filter(|registered| kind.is_none_or(|kind| registered.kind() == kind))
            .collect())
    }

    fn begin(&self) -> StoreResult<Self::Transaction<'_>> {
        Err(snapshot_is_read_only())
    }

    fn capabilities(&self) -> RegistryCapabilities {
        RegistryCapabilities::none()
    }
}

/// A transaction type that can never be opened from [`RegistrySnapshot`].
struct SnapshotTransaction;

impl RecordTransaction for SnapshotTransaction {
    fn admit(&mut self, _id: RecordId, _body: giwri_store::Preserved) -> StoreResult<()> {
        Err(snapshot_is_read_only())
    }

    fn finalize(self) -> StoreResult<giwri_store::Finalized> {
        Err(snapshot_is_read_only())
    }
}

fn snapshot_is_read_only() -> StoreError {
    StoreError::new(
        "branch-recovery-snapshot",
        StoreErrorKind::UnwritableRecordRegistry("the branch snapshot is read-only".to_owned()),
    )
}

/// Reconstructs the execution frontier of a reopened project.
///
/// `promised` is what an interrupted operation had acknowledged before it was
/// interrupted, and is [`Promised::nothing`] for an ordinary restart that
/// remembers nothing.
///
/// # Errors
///
/// Returns [`RecoveryFailure`] for every state §9 calls invalid, and for a
/// record body that will not decode. A caller receiving one must not resume:
/// the recovered history is not one this build may act on.
pub fn reconstruct<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    promised: &Promised,
) -> Result<ExecutionFrontier, RecoveryFailure>
where
    P: PhysicalObjectStore + EnumeratesContent,
    R: RecordRegistry,
{
    let report = verify(content, registry);
    let state = RecoveryState::of(&report, content, registry, promised)?;
    frontier(state, &Durable { content, registry })
}

/// Reconstructs the ordinary project-wide frontier from a caller-held
/// immutable registry snapshot. This keeps related inspection projections on
/// one admission view instead of allowing sibling facts admitted midway
/// through a read to appear inconsistently.
///
/// # Errors
///
/// Returns [`RecoveryFailure`] when the snapshot is malformed or contains an
/// undecodable fact required by the ordinary project-wide frontier.
pub fn reconstruct_from_snapshot<P>(
    content: &ContentStore<P>,
    admissions: &[RegisteredRecord],
    promised: &Promised,
) -> Result<ExecutionFrontier, RecoveryFailure>
where
    P: PhysicalObjectStore + EnumeratesContent,
{
    validate_snapshot_order(admissions)?;
    let snapshot = RegistrySnapshot {
        admissions: admissions.to_vec(),
    };
    let report = verify(content, &snapshot);
    let state = RecoveryState::of(&report, content, &snapshot, promised)?;
    frontier(
        state,
        &Durable {
            content,
            registry: &snapshot,
        },
    )
}

/// Reconstructs one explicitly selected leaf continuation, using one immutable
/// project-registry snapshot for verification, branch validation, and recovery.
///
/// Ancestor segments come only from their immediate child's recorded frontier.
/// The selected leaf's current direct-owner records come from the same snapshot
/// used to validate those cuts. Records admitted after an ancestor's cut and
/// facts owned by a sibling are therefore not added to the selected branch.
/// An empty direct segment is preserved as empty; whether the composed branch
/// has work is determined from the returned frontier, not from segment size.
///
/// # Errors
///
/// Returns [`RecoveryFailure`] when the ordinary store verification fails, the
/// selected GraphInstance/continuation is absent or malformed, the lineage is
/// ambiguous or non-leaf, a cut member is missing or owned by another
/// continuation, or any required owner cannot be established without guessing.
pub fn reconstruct_branch<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    continuation: ExecutionContinuationId,
    promised: &Promised,
) -> Result<BranchRecovery, RecoveryFailure>
where
    P: PhysicalObjectStore + EnumeratesContent,
    R: RecordRegistry,
{
    let snapshot_records = registry.enumerate(None)?;
    reconstruct_branch_from_snapshot(content, &snapshot_records, continuation, promised)
}

/// Reconstructs every leaf branch of one `GraphInstance` from one immutable
/// registry snapshot. This is the inspection counterpart to
/// [`reconstruct_branch`]: it validates the whole continuation tree, then
/// returns each leaf's own projection without merging sibling outcomes.
///
/// # Errors
///
/// Returns [`RecoveryFailure`] when the snapshot is malformed, the `GraphInstance`
/// has no unique rooted continuation tree, any descendant is disconnected,
/// cyclic, or cross-instance, or any leaf branch cannot be reconstructed.
pub fn reconstruct_branches_from_snapshot<P>(
    content: &ContentStore<P>,
    snapshot_records: &[RegisteredRecord],
    graph_instance: RecordId,
    promised: &Promised,
) -> Result<Vec<BranchRecovery>, RecoveryFailure>
where
    P: PhysicalObjectStore + EnumeratesContent,
{
    let leaves = leaf_continuations_from_snapshot(content, snapshot_records, graph_instance)?;
    leaves
        .into_iter()
        .map(|leaf| {
            reconstruct_branch_from_snapshot(
                content,
                snapshot_records,
                execution_continuation_id(leaf),
                promised,
            )
        })
        .collect()
}

fn leaf_continuations_from_snapshot<P>(
    content: &ContentStore<P>,
    snapshot_records: &[RegisteredRecord],
    graph_instance: RecordId,
) -> Result<Vec<RecordId>, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    if graph_instance.kind() != RecordKind::GraphInstance {
        return Err(invalid_branch(format!(
            "expected a GraphInstance identity, found {graph_instance}"
        )));
    }
    let continuations = continuations_from_snapshot(content, snapshot_records)?;
    let members: HashMap<RecordId, &ExecutionContinuationRecord> = continuations
        .iter()
        .filter(|(_, continuation)| continuation.graph_instance() == graph_instance)
        .map(|(id, continuation)| (*id, continuation))
        .collect();
    if members.is_empty() {
        return Err(invalid_branch(format!(
            "GraphInstance {graph_instance} has no admitted continuation tree"
        )));
    }
    let roots: Vec<RecordId> = members
        .iter()
        .filter(|(_, continuation)| continuation.parent().is_none())
        .map(|(id, _)| *id)
        .collect();
    let [root] = roots.as_slice() else {
        return Err(invalid_branch(format!(
            "GraphInstance {graph_instance} must have exactly one root continuation, found {}",
            roots.len()
        )));
    };
    let children = continuation_children(graph_instance, &continuations, &members)?;
    validate_rooted_tree(*root, members.len(), &children)?;

    let mut leaves: Vec<RecordId> = members
        .keys()
        .filter(|id| children.get(id).is_none_or(Vec::is_empty))
        .copied()
        .collect();
    leaves.sort_by_key(ToString::to_string);
    Ok(leaves)
}

fn continuation_children(
    graph_instance: RecordId,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    members: &HashMap<RecordId, &ExecutionContinuationRecord>,
) -> Result<HashMap<RecordId, Vec<RecordId>>, RecoveryFailure> {
    let mut children: HashMap<RecordId, Vec<RecordId>> = HashMap::new();
    for continuation in continuations.values() {
        if let Some(parent) = continuation.parent()
            && members.contains_key(&parent)
            && continuation.graph_instance() != graph_instance
        {
            return Err(invalid_branch(format!(
                "continuation {} names a parent in GraphInstance {graph_instance} but belongs to foreign GraphInstance {}",
                continuation.id(),
                continuation.graph_instance()
            )));
        }
    }
    for (id, continuation) in members {
        if let Some(parent) = continuation.parent() {
            // `members` is filtered by this GraphInstance; membership proves
            // the parent belongs to this same graph. A missing parent remains
            // a reachable malformed-history refusal.
            if !members.contains_key(&parent) {
                return Err(invalid_branch(format!(
                    "continuation {id} names missing or foreign parent {parent}"
                )));
            }
            children.entry(parent).or_default().push(*id);
        }
    }
    Ok(children)
}

fn validate_rooted_tree(
    root: RecordId,
    member_count: usize,
    children: &HashMap<RecordId, Vec<RecordId>>,
) -> Result<(), RecoveryFailure> {
    // Every child has exactly one parent. With exactly one root and no missing
    // parents, any cycle is necessarily disconnected from that root, so the
    // final member-count check is the cycle refusal as well.
    let mut visited = HashSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(descendants) = children.get(&id) {
            stack.extend(descendants.iter().copied());
        }
    }
    if visited.len() != member_count {
        // A disconnected member cannot be another root (the caller already
        // established a unique root); every other member is a child key.
        let disconnected = children
            .keys()
            .find(|id| !visited.contains(id))
            .expect("a disconnected non-root continuation has a parent entry");
        return Err(invalid_branch(format!(
            "continuation {disconnected} is disconnected from root {root}"
        )));
    }
    Ok(())
}

fn continuations_from_snapshot<P>(
    content: &ContentStore<P>,
    snapshot_records: &[RegisteredRecord],
) -> Result<HashMap<RecordId, ExecutionContinuationRecord>, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    validate_snapshot_order(snapshot_records)?;
    let mut continuations = HashMap::new();
    for registered in snapshot_records
        .iter()
        .copied()
        .filter(|registered| registered.kind() == RecordKind::ExecutionContinuation)
    {
        let decoded = decode_admitted(content, registered, ExecutionContinuationRecord::decode)?;
        require_body_identity(registered.id(), decoded.id())?;
        // Snapshot ordering already proves unique admission IDs, and the body
        // identity check makes the decoded map key that same unique ID.
        continuations.insert(decoded.id(), decoded);
    }
    Ok(continuations)
}

fn reconstruct_branch_from_snapshot<P>(
    content: &ContentStore<P>,
    snapshot_records: &[RegisteredRecord],
    continuation: ExecutionContinuationId,
    promised: &Promised,
) -> Result<BranchRecovery, RecoveryFailure>
where
    P: PhysicalObjectStore + EnumeratesContent,
{
    let selected_continuation = continuation_record_id(continuation);
    let continuations = continuations_from_snapshot(content, snapshot_records)?;
    let snapshot = RegistrySnapshot {
        admissions: snapshot_records.to_vec(),
    };
    let report = verify(content, &snapshot);
    let state = RecoveryState::of(&report, content, &snapshot, promised)?;

    let admission_by_id: HashMap<RecordId, RegisteredRecord> = snapshot_records
        .iter()
        .copied()
        .map(|registered| (registered.id(), registered))
        .collect();
    let pins = read_branch_pins(
        content,
        selected_continuation,
        &continuations,
        &admission_by_id,
    )?;
    let lineage = continuation_ancestry(
        pins.graph_instance,
        pins.root.id(),
        selected_continuation,
        &continuations,
    )?;
    let ownership = BranchOwnership::read(content, snapshot_records)?;
    let segments = compose_segments(
        &lineage,
        &continuations,
        snapshot_records,
        &admission_by_id,
        &ownership,
    )?;

    let member_ids: HashSet<RecordId> = segments
        .iter()
        .flat_map(|segment| segment.records.iter().copied())
        .collect();
    let selected_records: Vec<RegisteredRecord> = snapshot_records
        .iter()
        .copied()
        .filter(|registered| member_ids.contains(&registered.id()))
        .collect();
    let activation_records: Vec<ActivationRecord> = selected_records
        .iter()
        .copied()
        .filter(|registered| registered.kind() == RecordKind::Activation)
        .map(|registered| decode_admitted(content, registered, ActivationRecord::decode))
        .collect::<Result<_, _>>()?;

    let branch_history = SelectedHistory {
        content,
        admissions: &selected_records,
    };
    let branch_frontier = frontier(state, &branch_history)?;

    Ok(BranchRecovery {
        graph_instance: pins.graph_instance,
        graph_instance_record: pins.graph,
        root_continuation_record: pins.root,
        admission_capture_record: pins.admission_capture,
        continuation,
        segments,
        selected_records,
        activation_records,
        frontier: branch_frontier,
    })
}

fn read_branch_pins<P>(
    content: &ContentStore<P>,
    selected_continuation: RecordId,
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    admission_by_id: &HashMap<RecordId, RegisteredRecord>,
) -> Result<BranchPins, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    let selected = continuations.get(&selected_continuation).ok_or_else(|| {
        invalid_branch(format!(
            "continuation {selected_continuation} is not admitted"
        ))
    })?;
    // The continuation decoder requires its graph_instance reference to have
    // the GraphInstance record kind.
    let graph_instance = selected.graph_instance();
    let graph_admission = admission_by_id
        .get(&graph_instance)
        .copied()
        .ok_or_else(|| invalid_branch(format!("GraphInstance {graph_instance} is not admitted")))?;
    let graph = decode_admitted(content, graph_admission, GraphInstanceRecord::decode)?;
    require_body_identity(graph_instance, graph.id())?;
    let capture_admission = admission_by_id
        .get(&graph.admission_capture())
        .copied()
        .ok_or_else(|| {
            invalid_branch(format!(
                "GraphInstance {graph_instance} admission Capture {} is not admitted",
                graph.admission_capture()
            ))
        })?;
    let admission_capture = decode_admitted(content, capture_admission, CaptureRecord::decode)?;
    if admission_capture.id() != graph.admission_capture()
        || admission_capture.tree() != graph.admission_tree()
    {
        return Err(invalid_branch(format!(
            "GraphInstance {graph_instance} disagrees with its admission Capture identity or tree"
        )));
    }

    let roots: Vec<ExecutionContinuationRecord> = continuations
        .values()
        .filter(|record| record.graph_instance() == graph_instance && record.parent().is_none())
        .cloned()
        .collect();
    let [root] = roots.as_slice() else {
        return Err(invalid_branch(format!(
            "GraphInstance {graph_instance} must have exactly one root continuation, found {}",
            roots.len()
        )));
    };
    ensure_leaf(continuations, graph_instance, selected_continuation)?;
    Ok(BranchPins {
        graph_instance,
        graph,
        root: root.clone(),
        admission_capture,
    })
}

fn ensure_leaf(
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    graph_instance: RecordId,
    selected_continuation: RecordId,
) -> Result<(), RecoveryFailure> {
    let children: Vec<&ExecutionContinuationRecord> = continuations
        .values()
        .filter(|record| record.parent() == Some(selected_continuation))
        .collect();
    if let Some(child) = children
        .iter()
        .find(|child| child.graph_instance() != graph_instance)
    {
        return Err(invalid_branch(format!(
            "continuation {} names selected continuation {selected_continuation} as parent but belongs to foreign GraphInstance {}",
            child.id(),
            child.graph_instance()
        )));
    }
    if !children.is_empty() {
        return Err(invalid_branch(format!(
            "continuation {selected_continuation} is not a leaf; select one of its {} child continuation(s)",
            children.len()
        )));
    }
    Ok(())
}

fn invalid_branch(detail: impl Into<String>) -> RecoveryFailure {
    RecoveryFailure::InvalidBranch {
        detail: detail.into(),
    }
}

fn continuation_record_id(continuation: ExecutionContinuationId) -> RecordId {
    RecordId::new(RecordKind::ExecutionContinuation, continuation.as_uuid())
        .expect("ExecutionContinuationId is a valid typed record identity")
}

fn validate_snapshot_order(records: &[RegisteredRecord]) -> Result<(), RecoveryFailure> {
    let mut previous: Option<String> = None;
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        let key = record.key();
        if !seen.insert(record.id()) {
            return Err(invalid_branch(format!(
                "registry snapshot repeats admission {}",
                record.id()
            )));
        }
        if previous.as_ref().is_some_and(|previous| previous >= &key) {
            return Err(invalid_branch(format!(
                "registry snapshot is not in strict record-identity order at {}",
                record.id()
            )));
        }
        previous = Some(key);
    }
    Ok(())
}

fn continuation_ancestry(
    graph_instance: RecordId,
    root: RecordId,
    selected: RecordId,
    records: &HashMap<RecordId, ExecutionContinuationRecord>,
) -> Result<Vec<RecordId>, RecoveryFailure> {
    let mut reverse = Vec::new();
    let mut seen = HashSet::new();
    let mut current = selected;
    loop {
        if !seen.insert(current) {
            return Err(invalid_branch(format!(
                "continuation ancestry contains a cycle at {current}"
            )));
        }
        // The selected ID was looked up by `read_branch_pins`; every later
        // current ID came from the parent-membership check below.
        let record = records
            .get(&current)
            .expect("selected continuation and validated parents are admitted");
        if record.graph_instance() != graph_instance {
            return Err(invalid_branch(format!(
                "continuation {current} crosses into GraphInstance {}",
                record.graph_instance()
            )));
        }
        reverse.push(current);
        if current == root {
            // `read_branch_pins` chooses the root from records with no parent.
            break;
        }
        // There is exactly one same-graph root. Reaching a parentless record
        // before it would contradict the root-count validation.
        let parent = record
            .parent()
            .expect("only the unique root continuation is parentless");
        if !records.contains_key(&parent) {
            return Err(invalid_branch(format!(
                "continuation {current} names missing parent {parent}"
            )));
        }
        current = parent;
    }
    reverse.reverse();
    Ok(reverse)
}

fn decode_admitted<P, T>(
    content: &ContentStore<P>,
    registered: RegisteredRecord,
    decode: impl FnOnce(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<T, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    let bytes = content
        .load(&registered.digest())
        .map_err(RecoveryFailure::Storage)?;
    decode(&bytes).map_err(|cause| RecoveryFailure::Undecodable {
        record: registered.id(),
        cause,
    })
}

#[derive(Debug, Clone, Copy)]
struct OwnerFact {
    owner: Option<RecordId>,
    activation: Option<ActivationId>,
    /// These four root-era families predate the direct owner member. Their
    /// owner can be inferred only when the immutable segment is the root
    /// segment and the Activation origin itself names that root.
    legacy_root_owner: bool,
    joined_record: Option<RecordId>,
    other_joined_record: Option<RecordId>,
}

#[derive(Debug, Default)]
struct BranchOwnership {
    records: HashMap<RecordId, OwnerFact>,
    activation_owner: HashMap<ActivationId, RecordId>,
    activation_records: HashMap<ActivationId, ActivationRecord>,
    waking_record: HashMap<WakingId, (RecordId, RecordId, ActivationId)>,
    runtime_owner: HashMap<RecordId, RecordId>,
}

impl BranchOwnership {
    #[expect(
        clippy::too_many_lines,
        reason = "ownership recovery first builds the Activation, Waking, and runtime join maps, then classifies every dependent family; keeping that ordered closed-family audit here makes missing or contradictory joins visible"
    )]
    fn read<P: PhysicalObjectStore>(
        content: &ContentStore<P>,
        admissions: &[RegisteredRecord],
    ) -> Result<Self, RecoveryFailure> {
        let mut ownership = Self::default();
        let by_id: HashMap<RecordId, RegisteredRecord> = admissions
            .iter()
            .copied()
            .map(|registered| (registered.id(), registered))
            .collect();

        for registered in admissions
            .iter()
            .copied()
            .filter(|registered| registered.kind() == RecordKind::Activation)
        {
            let activation = decode_admitted(content, registered, ActivationRecord::decode)?;
            require_body_identity(registered.id(), activation.id())?;
            let owner = activation.continuation();
            if ownership
                .activation_owner
                .insert(activation.activation_id(), owner)
                .is_some()
            {
                return Err(invalid_branch(format!(
                    "Activation {} has more than one origin record",
                    activation.activation_id()
                )));
            }
            ownership
                .activation_records
                .insert(activation.activation_id(), activation.clone());
            ownership.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: Some(activation.activation_id()),
                    legacy_root_owner: false,
                    joined_record: None,
                    other_joined_record: None,
                },
            )?;
        }

        for registered in admissions
            .iter()
            .copied()
            .filter(|registered| registered.kind() == RecordKind::Waking)
        {
            let waking = decode_admitted(content, registered, Waking::decode)?;
            require_body_identity(registered.id(), waking.id())?;
            let owner = continuation_record_id(waking.continuation());
            if ownership
                .waking_record
                .insert(
                    waking.waking(),
                    (registered.id(), owner, waking.activation()),
                )
                .is_some()
            {
                return Err(invalid_branch(format!(
                    "Waking identity {} has more than one admission",
                    waking.waking()
                )));
            }
            ownership.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: Some(waking.activation()),
                    legacy_root_owner: false,
                    joined_record: Some(waking.resolved_input_set()),
                    other_joined_record: Some(waking.runtime_resolution_result()),
                },
            )?;
        }

        for registered in admissions
            .iter()
            .copied()
            .filter(|registered| registered.kind() == RecordKind::RuntimeResolution)
        {
            let resolution = decode_admitted(content, registered, RuntimeResolution::decode)?;
            require_body_identity(registered.id(), resolution.id())?;
            let owner = continuation_record_id(resolution.continuation());
            ownership.runtime_owner.insert(registered.id(), owner);
            ownership.insert(
                registered.id(),
                OwnerFact {
                    owner: Some(owner),
                    activation: None,
                    legacy_root_owner: false,
                    joined_record: None,
                    other_joined_record: None,
                },
            )?;
        }

        for registered in admissions
            .iter()
            .copied()
            .filter(|registered| is_execution_segment_family(registered.kind()))
        {
            if ownership.records.contains_key(&registered.id()) {
                continue;
            }
            let fact = match registered.kind() {
                RecordKind::Activation | RecordKind::Waking | RecordKind::RuntimeResolution => {
                    continue;
                }
                RecordKind::ResolvedInputSet => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        ResolvedInputSet::decode,
                        ResolvedInputSet::id,
                    )?;
                    OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::InputConflict => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        InputConflictFacts::decode,
                        InputConflictFacts::id,
                    )?;
                    OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::ReuseDecision => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        ReuseDecision::decode,
                        ReuseDecision::id,
                    )?;
                    OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::ActivationResolution => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        ActivationResolutionFacts::decode,
                        ActivationResolutionFacts::id,
                    )?;
                    let joined_record = if let Some(waking) = value.basis().waking() {
                        Some(
                            ownership
                                .waking_record
                                .get(&waking)
                                .map(|(id, _, _)| *id)
                                .ok_or_else(|| {
                                    invalid_branch(format!(
                                        "ActivationResolution {} names missing basis Waking {waking}",
                                        registered.id()
                                    ))
                                })?,
                        )
                    } else {
                        None
                    };
                    OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record,
                        other_joined_record: None,
                    }
                }
                RecordKind::TerminalDisposition => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        TerminalDisposition::decode,
                        TerminalDisposition::id,
                    )?;
                    OwnerFact {
                        owner: value.continuation().map(continuation_record_id),
                        activation: Some(value.activation()),
                        legacy_root_owner: true,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::WakingResult => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        WakingResultFacts::validated,
                        WakingResultFacts::id,
                    )?;
                    let joined = ownership.waking_record.get(&value.waking()).copied();
                    if let Some((_, _, activation)) = joined
                        && activation != value.activation()
                    {
                        return Err(invalid_branch(format!(
                            "WakingResult {} names Activation {}, but Waking {} names {}",
                            registered.id(),
                            value.activation(),
                            value.waking(),
                            activation
                        )));
                    }
                    OwnerFact {
                        owner: joined.map(|(_, owner, _)| owner),
                        activation: Some(value.activation()),
                        legacy_root_owner: false,
                        joined_record: joined.map(|(id, _, _)| id),
                        other_joined_record: None,
                    }
                }
                RecordKind::RuntimeResolutionResult => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        RuntimeResolutionResult::decode,
                        RuntimeResolutionResult::id,
                    )?;
                    OwnerFact {
                        owner: ownership.runtime_owner.get(&value.resolution()).copied(),
                        activation: None,
                        legacy_root_owner: false,
                        joined_record: Some(value.resolution()),
                        other_joined_record: None,
                    }
                }
                RecordKind::Capture => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        CaptureRecord::decode,
                        CaptureRecord::id,
                    )?;
                    boundary_owner_fact(value.authority())
                }
                RecordKind::PublishAttempt => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        PublishAttempt::decode,
                        PublishAttempt::id,
                    )?;
                    boundary_owner_fact(value.authority())
                }
                RecordKind::BoundaryFailure => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        BoundaryFailure::decode,
                        BoundaryFailure::id,
                    )?;
                    let (owner, _) = boundary_authority(value.authority());
                    OwnerFact {
                        owner,
                        activation: Some(value.activation()),
                        legacy_root_owner: false,
                        joined_record: None,
                        other_joined_record: None,
                    }
                }
                RecordKind::StdioFragment => {
                    let value = decode_admitted_identity(
                        content,
                        registered,
                        StdioFragment::decode,
                        StdioFragment::id,
                    )?;
                    let joined = ownership.waking_record.get(&value.waking()).copied();
                    OwnerFact {
                        owner: joined.map(|(_, owner, _)| owner),
                        activation: joined.map(|(_, _, activation)| activation),
                        legacy_root_owner: false,
                        joined_record: joined.map(|(id, _, _)| id),
                        other_joined_record: None,
                    }
                }
                _ => {
                    return Err(invalid_branch(format!(
                        "unsupported execution segment family {}",
                        registered.kind()
                    )));
                }
            };
            ownership.insert(registered.id(), fact)?;
        }

        // Every join, including both Waking links, is checked against the
        // unique snapshot before any branch cut is projected.
        for (id, fact) in &ownership.records {
            for joined in [fact.joined_record, fact.other_joined_record]
                .into_iter()
                .flatten()
            {
                if !by_id.contains_key(&joined) {
                    return Err(invalid_branch(format!(
                        "execution record {id} joins missing record {joined}"
                    )));
                }
            }
        }

        Ok(ownership)
    }

    fn insert(&mut self, id: RecordId, fact: OwnerFact) -> Result<(), RecoveryFailure> {
        if self.records.insert(id, fact).is_some() {
            return Err(invalid_branch(format!(
                "execution record {id} has more than one ownership derivation"
            )));
        }
        Ok(())
    }
}

fn require_body_identity(expected: RecordId, stated: RecordId) -> Result<(), RecoveryFailure> {
    if expected == stated {
        Ok(())
    } else {
        Err(invalid_branch(format!(
            "admission {expected} contains a body stating identity {stated}"
        )))
    }
}

fn decode_admitted_identity<P, T>(
    content: &ContentStore<P>,
    registered: RegisteredRecord,
    decode: impl FnOnce(&[u8]) -> Result<T, RecordDecodeError>,
    identity: impl FnOnce(&T) -> RecordId,
) -> Result<T, RecoveryFailure>
where
    P: PhysicalObjectStore,
{
    let value = decode_admitted(content, registered, decode)?;
    require_body_identity(registered.id(), identity(&value))?;
    Ok(value)
}

fn boundary_authority(
    authority: &giwri_domain::AuthorityContext,
) -> (Option<RecordId>, Option<ActivationId>) {
    match authority.invocation() {
        giwri_domain::InvocationCause::Boundary {
            continuation,
            activation,
        } => (
            Some(continuation_record_id(*continuation)),
            Some(*activation),
        ),
        giwri_domain::InvocationCause::Direct { .. }
        | giwri_domain::InvocationCause::InstanceAdmission { .. }
        | giwri_domain::InvocationCause::Workflow { .. } => (None, None),
    }
}

fn boundary_owner_fact(authority: &giwri_domain::AuthorityContext) -> OwnerFact {
    let (owner, activation) = boundary_authority(authority);
    OwnerFact {
        owner,
        activation,
        legacy_root_owner: false,
        joined_record: None,
        other_joined_record: None,
    }
}

struct SegmentContext<'a> {
    root: RecordId,
    leaf: RecordId,
    lineage_members: HashSet<RecordId>,
    admission_by_id: &'a HashMap<RecordId, RegisteredRecord>,
    ownership: &'a BranchOwnership,
}

fn compose_segments(
    lineage: &[RecordId],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    snapshot: &[RegisteredRecord],
    admission_by_id: &HashMap<RecordId, RegisteredRecord>,
    ownership: &BranchOwnership,
) -> Result<Vec<ContinuationSegment>, RecoveryFailure> {
    // `continuation_ancestry` always returns root-to-selected, inclusive; the
    // selected ID and unique root were both validated before it was called.
    let root = *lineage
        .first()
        .expect("a selected continuation ancestry contains its root");
    let leaf = *lineage
        .last()
        .expect("a selected continuation ancestry contains its selected leaf");
    let context = SegmentContext {
        root,
        leaf,
        lineage_members: lineage.iter().copied().collect(),
        admission_by_id,
        ownership,
    };
    let (mut segments, inherited) = ancestor_segments(lineage, continuations, &context)?;
    let leaf_records = leaf_direct_segment(snapshot, lineage.len(), &inherited, &context)?;
    segments.push(ContinuationSegment {
        continuation: execution_continuation_id(context.leaf),
        records: leaf_records,
    });
    let selected = validate_selected_members(&segments, &context)?;
    validate_selected_activation_origins(&selected, ownership)?;
    Ok(segments)
}

fn ancestor_segments(
    lineage: &[RecordId],
    continuations: &HashMap<RecordId, ExecutionContinuationRecord>,
    context: &SegmentContext<'_>,
) -> Result<(Vec<ContinuationSegment>, HashSet<RecordId>), RecoveryFailure> {
    let mut segments = Vec::with_capacity(lineage.len());
    let mut inherited = HashSet::new();
    for pair in lineage.windows(2) {
        let parent = pair[0];
        let child = pair[1];
        // Every lineage ID was read from this map by `continuation_ancestry`.
        let child_record = continuations
            .get(&child)
            .expect("each selected lineage member is an admitted continuation");
        // Decoding enforces that parent and frontier are either both present
        // (child) or both absent (root); this window's child is non-root.
        let cut = child_record
            .frontier()
            .expect("a decoded child continuation has a frontier cut");
        validate_direct_segment(
            parent,
            context.root,
            cut,
            &context.lineage_members,
            context.admission_by_id,
            context.ownership,
        )?;
        inherited.extend(cut.iter().copied());
        segments.push(ContinuationSegment {
            continuation: execution_continuation_id(parent),
            records: cut.to_vec(),
        });
    }
    Ok((segments, inherited))
}

fn leaf_direct_segment(
    snapshot: &[RegisteredRecord],
    lineage_len: usize,
    inherited: &HashSet<RecordId>,
    context: &SegmentContext<'_>,
) -> Result<Vec<RecordId>, RecoveryFailure> {
    let mut records = Vec::new();
    for registered in snapshot
        .iter()
        .filter(|registered| is_execution_segment_family(registered.kind()))
    {
        if inherited.contains(&registered.id()) {
            continue;
        }
        // `BranchOwnership::read` classifies every admitted record in this
        // same closed execution-segment family before this projection begins.
        let fact = context
            .ownership
            .records
            .get(&registered.id())
            .copied()
            .expect("every admitted execution-segment record has an owner fact");
        if fact.owner == Some(context.leaf) {
            validate_activation_reference(
                registered.id(),
                fact,
                &context.lineage_members,
                context.ownership,
            )?;
            records.push(registered.id());
            continue;
        }
        validate_legacy_root_member(registered.id(), fact, lineage_len, context, &mut records)?;
    }
    records.sort_by_key(ToString::to_string);
    records.dedup();
    validate_direct_segment(
        context.leaf,
        context.root,
        &records,
        &context.lineage_members,
        context.admission_by_id,
        context.ownership,
    )?;
    Ok(records)
}

fn validate_legacy_root_member(
    record: RecordId,
    fact: OwnerFact,
    lineage_len: usize,
    context: &SegmentContext<'_>,
    records: &mut Vec<RecordId>,
) -> Result<(), RecoveryFailure> {
    if fact.owner.is_some() {
        return Ok(());
    }
    let activation_owner = fact
        .activation
        .and_then(|activation| context.ownership.activation_owner.get(&activation).copied());
    if fact.legacy_root_owner
        && context.leaf == context.root
        && lineage_len == 1
        && activation_owner == Some(context.root)
    {
        validate_activation_reference(record, fact, &context.lineage_members, context.ownership)?;
        records.push(record);
    } else if activation_owner.is_some_and(|owner| context.lineage_members.contains(&owner)) {
        return Err(invalid_branch(format!(
            "admission {record} relates to a selected Activation but has no direct continuation owner and is absent from the frozen ancestor cuts"
        )));
    }
    Ok(())
}

fn validate_selected_members(
    segments: &[ContinuationSegment],
    context: &SegmentContext<'_>,
) -> Result<HashSet<RecordId>, RecoveryFailure> {
    // Typed joins are checked over the fully composed branch, not against the
    // mutable project union. A sibling's Waking/result pair cannot satisfy a
    // missing branch-local fact.
    let selected: HashSet<RecordId> = segments
        .iter()
        .flat_map(|segment| segment.records.iter().copied())
        .collect();
    for id in &selected {
        // Segment construction admits only decoded cut members or facts whose
        // ownership was established from the complete snapshot.
        let fact = context
            .ownership
            .records
            .get(id)
            .expect("every selected segment member has an owner fact");
        validate_activation_reference(*id, *fact, &context.lineage_members, context.ownership)?;
        for joined in [fact.joined_record, fact.other_joined_record]
            .into_iter()
            .flatten()
        {
            if !selected.contains(&joined) {
                return Err(invalid_branch(format!(
                    "selected segment member {id} requires joined record {joined}, which is outside the selected lineage cuts"
                )));
            }
        }
    }
    Ok(selected)
}

fn validate_selected_activation_origins(
    selected: &HashSet<RecordId>,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    let activations: HashSet<ActivationId> = selected
        .iter()
        .filter_map(|id| {
            (id.kind() == RecordKind::Activation)
                .then(|| ownership.records.get(id).and_then(|fact| fact.activation))
                .flatten()
        })
        .collect();
    for activation in &activations {
        // An Activation owner fact is inserted together with its decoded
        // origin in `BranchOwnership::read` under this exact typed ID.
        let origin = ownership
            .activation_records
            .get(activation)
            .expect("every selected Activation has a decoded origin record");
        let crate::ActivationOrigin::IncomingEdges(edges) = origin.origin() else {
            continue;
        };
        for source in edges
            .iter()
            .filter_map(crate::ActivationEdgeOrigin::source_activation)
        {
            if !activations.contains(&source) {
                return Err(invalid_branch(format!(
                    "Activation {} has predecessor Activation {source} outside the selected segments",
                    origin.id()
                )));
            }
        }
        if edges
            .iter()
            .any(|edge| edge.producer_kind() == giwri_ritual::ProducerKind::Gather)
        {
            return Err(invalid_branch(format!(
                "Activation {} depends on unsupported Gather state",
                origin.id()
            )));
        }
    }
    Ok(())
}

fn validate_direct_segment(
    expected_owner: RecordId,
    root: RecordId,
    ids: &[RecordId],
    lineage: &HashSet<RecordId>,
    admission_by_id: &HashMap<RecordId, RegisteredRecord>,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    for id in ids {
        // Frontier decoding and leaf-segment enumeration both use the closed
        // execution-segment family predicate before calling this validator.
        if !admission_by_id.contains_key(id) {
            return Err(invalid_branch(format!(
                "frontier cut for {expected_owner} names missing admission {id}"
            )));
        }
        let fact = ownership
            .records
            .get(id)
            .expect("every admitted execution-segment family has an owner fact");
        let effective_owner = match fact.owner {
            Some(owner) => owner,
            None if expected_owner == root
                && fact.legacy_root_owner
                && fact.activation.is_some_and(|activation| {
                    ownership.activation_owner.get(&activation) == Some(&root)
                }) =>
            {
                root
            }
            None => {
                return Err(invalid_branch(format!(
                    "frontier member {id} has no direct continuation owner; safe root-only inference does not apply"
                )));
            }
        };
        if effective_owner != expected_owner {
            return Err(invalid_branch(format!(
                "frontier member {id} is owned by {effective_owner}, not expected continuation {expected_owner}"
            )));
        }
        validate_activation_reference(*id, *fact, lineage, ownership)?;
    }
    // Both IDs originate in decoded typed continuation/GraphInstance records.
    Ok(())
}

fn validate_activation_reference(
    record: RecordId,
    fact: OwnerFact,
    lineage: &HashSet<RecordId>,
    ownership: &BranchOwnership,
) -> Result<(), RecoveryFailure> {
    if let Some(activation) = fact.activation {
        let Some(owner) = ownership.activation_owner.get(&activation) else {
            return Err(invalid_branch(format!(
                "execution record {record} refers to Activation {activation}, but no Activation origin is admitted"
            )));
        };
        if !lineage.contains(owner) {
            return Err(invalid_branch(format!(
                "execution record {record} refers to Activation {activation} created by foreign continuation {owner}"
            )));
        }
    }
    Ok(())
}

fn execution_continuation_id(record: RecordId) -> ExecutionContinuationId {
    ExecutionContinuationId::from_uuid(record.as_uuid())
        .expect("validated ExecutionContinuation record identity contains UUIDv7")
}

/// Every admitted record of one family, decoded by the decoder that sits
/// beside its own encoder.
///
/// This is the same read [`reconstruct`] is built out of, offered to a caller
/// that wants one family rather than a whole frontier — the surface that
/// explains one recorded fact, for instance. It composes the identical
/// primitives: [`RecordRegistry::enumerate`] for the admissions and
/// [`ContentStore::load`] for each body, which verifies the bytes against the
/// identity that named them. There is no second traversal, no second decode
/// table, and no read here that ordinary engine operations do not already
/// make.
///
/// # Errors
///
/// Returns [`RecoveryFailure::Storage`] when the store could not answer, and
/// [`RecoveryFailure::Undecodable`] naming the record whose body this build
/// could not read.
pub fn recorded_family<P, R, T>(
    content: &ContentStore<P>,
    registry: &R,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<Vec<T>, RecoveryFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    family(&Durable { content, registry }, kind, decode)
}

/// Everything the frontier is decided from, read once.
struct Recorded {
    activations: Vec<ActivationRecord>,
    wakings: Vec<Waking>,
    results: Vec<WakingResultFacts>,
    resolutions: Vec<ActivationResolutionFacts>,
    dispositions: Vec<TerminalDisposition>,
    conflicts: Vec<InputConflictFacts>,
    /// Every recorded Capture observation, of which only the boundary-caused
    /// ones name an Activation. A standalone or admission Capture is an
    /// ordinary observation of the same family and belongs to no Activation at
    /// all, which is exactly what its cause says.
    captures: Vec<CaptureRecord>,
}

/// Reads one record family and decodes every body through the decoder that
/// sits beside its encoder.
fn family<T>(
    history: &dyn RecordedHistory,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<Vec<T>, RecoveryFailure> {
    Ok(admitted(history, kind, decode)?
        .into_iter()
        .map(|(_, value)| value)
        .collect())
}

/// Reads one record family, keeping the identity each body was admitted under
/// beside the decoded value.
fn admitted<T>(
    history: &dyn RecordedHistory,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<Vec<(RecordId, T)>, RecoveryFailure> {
    let mut decoded = Vec::new();
    for (id, body) in read_family(history, kind, decode)? {
        decoded.push((
            id,
            body.map_err(|cause| RecoveryFailure::Undecodable { record: id, cause })?,
        ));
    }
    Ok(decoded)
}

/// One record family as it was read: each admitted identity, beside whatever
/// its own family decoder made of its verified body.
type ReadFamily<T> = Vec<(RecordId, Result<T, RecordDecodeError>)>;

/// One record family, read through the ordinary trusted reads and decoded
/// without deciding what an undecodable body means.
///
/// Storage failing to answer is still a failure — the family was not read at
/// all, and no caller may pretend it was. What is handed back per record is
/// what its own family decoder made of its verified body, so the two callers
/// above can disagree about the *consequence* of a body that would not decode
/// while sharing the enumeration, the body read, and the decode table.
fn read_family<T>(
    history: &dyn RecordedHistory,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<ReadFamily<T>, RecoveryFailure> {
    let mut read = Vec::new();
    for admission in history.admissions(kind)? {
        let bytes = history.body(&admission.digest())?;
        read.push((admission.id(), decode(&bytes)));
    }
    Ok(read)
}

/// One record family, read tolerantly: every body that decoded, and the
/// identity of every body that did not.
///
/// The frontier fails closed on an undecodable record because an unreadable
/// history is not one to act on. A reclamation scan must reach the opposite
/// conclusion from the same fact — an unreadable record is evidence it cannot
/// rule out, so it *holds* content rather than failing the whole invocation —
/// and it must reach it from the same reads, not from a second traversal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TolerantFamily<T> {
    decoded: Vec<T>,
    undecodable: Vec<RecordId>,
}

impl<T> TolerantFamily<T> {
    /// Every body of this family that decoded.
    #[must_use]
    pub fn decoded(&self) -> &[T] {
        &self.decoded
    }

    /// The identity of every body that did not, in enumeration order.
    #[must_use]
    pub fn undecodable(&self) -> &[RecordId] {
        &self.undecodable
    }
}

/// Reads one record family, keeping what decoded and naming what did not.
///
/// # Errors
///
/// Returns [`RecoveryFailure::Storage`] when the store could not answer. A
/// body that would not decode is *not* an error here: it is named in
/// [`TolerantFamily::undecodable`] for the caller to hold content on.
pub fn tolerantly_recorded_family<P, R, T>(
    content: &ContentStore<P>,
    registry: &R,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
) -> Result<TolerantFamily<T>, RecoveryFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut family = TolerantFamily {
        decoded: Vec::new(),
        undecodable: Vec::new(),
    };
    for (id, body) in read_family(&Durable { content, registry }, kind, decode)? {
        match body {
            Ok(value) => family.decoded.push(value),
            Err(_) => family.undecodable.push(id),
        }
    }
    Ok(family)
}

/// Reads one record family and refuses an admission whose body states a
/// different identity than the one it was admitted under.
///
/// The recording boundary admits every body under the identity the body
/// itself states, so a mismatch is corrupted or forged history — an integrity
/// fault the frontier fails closed on, never an entry to read past. Without
/// this, a body admitted under a foreign identity would still authorize the
/// attempt its members name.
fn identified<T>(
    history: &dyn RecordedHistory,
    kind: RecordKind,
    decode: impl Fn(&[u8]) -> Result<T, RecordDecodeError>,
    identity: impl Fn(&T) -> RecordId,
) -> Result<Vec<T>, RecoveryFailure> {
    admitted(history, kind, decode)?
        .into_iter()
        .map(|(key, value)| {
            let stated = identity(&value);
            if stated == key {
                Ok(value)
            } else {
                Err(RecoveryFailure::Storage(misadmitted(key, stated)))
            }
        })
        .collect()
}

/// The one body of reconstruction, over erased backends.
fn frontier(
    state: RecoveryState,
    history: &dyn RecordedHistory,
) -> Result<ExecutionFrontier, RecoveryFailure> {
    if let RecoveryState::IntegrityFailure(kind) = state {
        return Err(RecoveryFailure::Integrity(kind));
    }

    let recorded = Recorded {
        activations: identified(
            history,
            RecordKind::Activation,
            ActivationRecord::decode,
            ActivationRecord::id,
        )?,
        wakings: identified(history, RecordKind::Waking, Waking::decode, Waking::id)?,
        // Validated rather than projected. Every other family here decodes
        // whole because its decoder is the whole of it; `WakingResultFacts` is
        // a projection by design, and recovery is the one caller that may not
        // accept a body it has only partly read. See
        // [`WakingResultFacts::validated`].
        results: identified(
            history,
            RecordKind::WakingResult,
            WakingResultFacts::validated,
            WakingResultFacts::id,
        )?,
        resolutions: identified(
            history,
            RecordKind::ActivationResolution,
            ActivationResolutionFacts::decode,
            ActivationResolutionFacts::id,
        )?,
        dispositions: identified(
            history,
            RecordKind::TerminalDisposition,
            TerminalDisposition::decode,
            TerminalDisposition::id,
        )?,
        conflicts: identified(
            history,
            RecordKind::InputConflict,
            InputConflictFacts::decode,
            InputConflictFacts::id,
        )?,
        captures: identified(
            history,
            RecordKind::Capture,
            CaptureRecord::decode,
            CaptureRecord::id,
        )?,
    };

    authorized(&recorded)?;

    // A set, so listing is deterministic. The order is presentation only: it
    // is identity order, and the UUIDv7 law forbids reading any causal or
    // temporal ordering out of an identity.
    let mut activations: BTreeSet<ActivationId> = BTreeSet::new();
    activations.extend(
        recorded
            .activations
            .iter()
            .map(ActivationRecord::activation_id),
    );
    activations.extend(recorded.wakings.iter().map(Waking::activation));
    activations.extend(recorded.results.iter().map(WakingResultFacts::activation));
    activations.extend(
        recorded
            .resolutions
            .iter()
            .map(ActivationResolutionFacts::activation),
    );
    activations.extend(
        recorded
            .dispositions
            .iter()
            .map(TerminalDisposition::activation),
    );
    activations.extend(
        recorded
            .conflicts
            .iter()
            .map(InputConflictFacts::activation),
    );
    activations.extend(recorded.captures.iter().filter_map(boundary_activation));

    let mut frontiers = Vec::with_capacity(activations.len());
    for activation in activations {
        let state = row(activation, &recorded)?;
        frontiers.push(ActivationFrontier { activation, state });
    }
    Ok(ExecutionFrontier {
        activations: frontiers,
    })
}

/// Refuses a terminal attempt fact whose Waking is not authoritative.
///
/// A `WakingResult` exists only because a physical attempt was observed, and
/// only a durable Waking authorizes one. A result without its Waking is
/// therefore §9's "user code could execute before its required Waking became
/// durably authoritative", whichever way the durable state came to be missing
/// it.
fn authorized(recorded: &Recorded) -> Result<(), RecoveryFailure> {
    for result in &recorded.results {
        if !recorded
            .wakings
            .iter()
            .any(|waking| waking.waking() == result.waking())
        {
            return Err(RecoveryFailure::UnauthorizedExecution {
                waking: result.waking(),
                result: result.id(),
            });
        }
    }
    Ok(())
}

/// Every authorized attempt among `wakings` that no terminal fact in
/// `results` reports.
///
/// The one spelling of "this Waking never reported", shared by the two callers
/// that must agree about it. The frontier asks it to find the ambiguous
/// attempt of one Activation; `crate::runtime_cache_reclamation` asks it to
/// find out whether a provider realization might still be under a live
/// payload. Two equivalent spellings of this predicate would be two chances to
/// disagree about whether content a running Waking depends on may be released,
/// which is the one mistake reclamation must never make.
///
/// Neither caller may narrow it: an absent terminal fact is "may still be
/// running", whatever the attempt's age, disposition, or Activation.
///
/// The reported attempts are gathered into a set once rather than re-scanned
/// per Waking, so one call costs the sum of the two families rather than their
/// product. Reclamation asks this of a whole project's history, and the answer
/// must not get quadratically slower as that history grows.
#[must_use]
pub fn unreported_wakings<'a>(
    wakings: &'a [Waking],
    results: &[WakingResultFacts],
) -> Vec<&'a Waking> {
    let reported: HashSet<WakingId> = results.iter().map(WakingResultFacts::waking).collect();
    wakings
        .iter()
        .filter(|waking| !reported.contains(&waking.waking()))
        .collect()
}

/// The Activation one Capture observation was caused by, when a boundary
/// Activation caused it at all.
///
/// The cause is where the association lives — no second record family names
/// it — so this is the whole of "which Activation does this observation
/// belong to". A `direct` cause is a standalone or admission Capture and
/// belongs to none.
fn boundary_activation(record: &CaptureRecord) -> Option<ActivationId> {
    match record.authority().invocation() {
        giwri_domain::InvocationCause::Boundary { activation, .. } => Some(*activation),
        giwri_domain::InvocationCause::Direct { .. }
        | giwri_domain::InvocationCause::InstanceAdmission { .. }
        | giwri_domain::InvocationCause::Workflow { .. } => None,
    }
}

/// The row of the inferred-state table one Activation's recorded facts are on.
///
/// The order of the questions is the semantics. Input conflict is asked first
/// because an `input_conflicted` Activation "must not be converted into an
/// incomplete or retryable Waking state on resume", and asking about attempts
/// first would be doing exactly that. A semantic fate is asked next, because a
/// settled Activation is settled whatever its attempts did. Only then are the
/// attempt rows reached, ambiguity before observation, because a Waking that
/// never reported is the state nothing may be inferred from.
fn row(activation: ActivationId, recorded: &Recorded) -> Result<FrontierState, RecoveryFailure> {
    let conflict = recorded
        .conflicts
        .iter()
        .find(|conflict| conflict.activation() == activation);
    let conflicted = recorded.dispositions.iter().any(|disposition| {
        disposition.activation() == activation
            && disposition.disposition() == Disposition::InputConflicted
    });
    match (conflict, conflicted) {
        (Some(conflict), true) => {
            return Ok(FrontierState::InputConflicted {
                conflict: conflict.id(),
            });
        }
        // The conflict evidence and its disposition are admitted in one
        // transaction, so exactly one of them surviving is a partially visible
        // atomic group — the store's own invalid state, reported with the
        // store's own name for it.
        (Some(_), false) | (None, true) => {
            return Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::PartiallyVisibleGroup,
            ));
        }
        (None, false) => {}
    }

    if let Some(resolution) = recorded
        .resolutions
        .iter()
        .find(|resolution| resolution.activation() == activation)
    {
        return Ok(match resolution.basis() {
            crate::Basis::Waking(basis) => FrontierState::Resolved { basis },
            crate::Basis::Substitution(source) => FrontierState::SubstitutionResolved { source },
        });
    }
    // A boundary Capture's own observation is its resolution fact: the
    // operation *is* the durable recording, so an Activation with one has
    // completed and must not be re-executed. It is asked before the terminal
    // dispositions because a resolved boundary Capture records no disposition
    // at all — reaching that question would answer "not terminal" about an
    // Activation that is.
    if let Some(observation) = recorded
        .captures
        .iter()
        .find(|record| boundary_activation(record) == Some(activation))
    {
        return Ok(FrontierState::BoundaryResolved {
            observation: observation.id(),
        });
    }
    if let Some(disposition) = recorded
        .dispositions
        .iter()
        .find(|disposition| disposition.activation() == activation)
    {
        return Ok(FrontierState::TerminalWithoutValue {
            disposition: disposition.disposition(),
        });
    }

    // The latest attempt that never reported, by the attempt ordinal the
    // Waking recorded: attempt order is a recorded coordinate, never an
    // insertion order or a clock reading.
    let ambiguous = unreported_wakings(&recorded.wakings, &recorded.results)
        .into_iter()
        .filter(|waking| waking.activation() == activation)
        .max_by_key(|waking| waking.coordinates().ordinal());
    if let Some(waking) = ambiguous {
        return Ok(FrontierState::Ambiguous(ReplayDecision::of(
            AmbiguousWaking::of_record(waking),
        )));
    }

    let observed = recorded
        .results
        .iter()
        .filter(|result| result.activation() == activation)
        .max_by_key(|result| {
            recorded
                .wakings
                .iter()
                .find(|waking| waking.waking() == result.waking())
                .map_or(0, |waking| waking.coordinates().ordinal())
        });
    Ok(
        observed.map_or(FrontierState::NoAttemptAuthorized, |result| {
            FrontierState::AttemptObserved {
                waking: result.waking(),
                disposition: result.disposition(),
            }
        }),
    )
}

/// The tests drive the real executor against the landed durable adapters, so
/// the state each case classifies is the state an interruption actually left on
/// disk — and every case reopens the project rather than reading anything the
/// executor still held.
///
/// Linux-gated for the same reason [`crate::waking`] is: the module under test
/// is portable, but the one place a GIWRI process comes into being is not.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::activation::{ActivationPlan, AttemptCoordinates};
    use crate::attribution_fixture::fixture_project;
    use crate::dataflow_fixture as fixture;
    use crate::exec_records::{
        ActivationResolution, CleanupOutcome, EvidenceRetention, WakingAdmissions, WakingResult,
        record_terminal,
    };
    use crate::execution_specimen::{Project, ambiguously, name, runtime_of, shell, summon};
    use crate::input_conflict::record_input_conflict;

    use crate::reuse_decision::{ReuseAnswer, ReuseDecision};
    use crate::reuse_key::ReuseKey;
    use crate::terminal::{AttemptAuthority, AttemptOutcome, TerminalClassification};
    use crate::view_assembly::{BoundScope, ViewSpec};
    use crate::waking::ExecutionFailure;
    use giwri_domain::{
        CanonicalJson, CaptureObservationId, ClockQuality, DigestDomain, ExecutorInstanceId,
        Interface, InvocationCause, ObservationDuration, ObservationTimestamp, PrincipalCandidates,
        WakingId,
    };
    use giwri_grammar::{AmbiguousRetry, BindingKind, ViewPath};
    use giwri_sandbox::TerminalOutcome;
    use giwri_store::{
        AssumedDurable, ContentStore, DurabilityPoint, FailPoint, MemoryObjectStore,
        MemoryRecordRegistry, RegistryFailPoint, physical_identity,
    };

    /// A genuine, real-process observation failure through this module's
    /// own `Executor<Unsandboxed>` instantiation: the payload really exits
    /// `0` and really leaves an eligible harvest candidate unreadable, so
    /// `finish` really returns the private `ObservationFailure` conversion
    /// path that `Executor::execute`'s own closure boxes into
    /// `ExecutionFailure::Unobserved` — not a registry interruption
    /// synthesizing the same outcome, which is all `ambiguously` above ever
    /// drives.
    #[test]
    fn a_real_unreadable_harvest_candidate_is_unobserved_not_invented() {
        let project = Project::new();
        let plan = shell(
            "printf x > dist/report.txt && chmod 000 dist/report.txt",
            "",
        );

        let failure = project
            .run(&plan)
            .expect_err("the harvest candidate could not be read back");

        assert!(matches!(failure, ExecutionFailure::Unobserved { .. }));
        assert!(failure.may_have_executed());
        let waking = failure
            .ambiguous_waking()
            .expect("the process really ran under an authoritative Waking");

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        assert!(
            !state.is_terminal(),
            "a permission-denied read invents no terminal outcome: {state}"
        );
        assert_eq!(
            state
                .ambiguity()
                .map(|decision| decision.ambiguous().waking()),
            Some(waking),
            "recovery reaches the same ambiguity the executor itself reported"
        );
    }

    /// A staging failure through this module's own `Executor<Unsandboxed>`
    /// instantiation: `shell`'s fixtures only ever declare a `create` scope
    /// that always assembles, so nothing else here ever reaches
    /// `Executor::execute`'s staging-failure closure for this exact
    /// instantiation.
    #[test]
    fn a_staging_failure_through_this_instantiation_produces_no_waking() {
        let project = Project::new();
        // A `read` scope with no resolved value cannot be assembled.
        let plan = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon("command = [\"/bin/true\"]\n"),
            &runtime_of("command = [\"/bin/true\"]\n"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                BindingKind::Read,
                ViewPath::new("/input").expect("an absolute view path"),
            )]),
        );

        let failure = project.run(&plan).expect_err("the view is unassemblable");

        assert!(matches!(failure, ExecutionFailure::Staging(_)));
        assert!(!failure.may_have_executed());
        let frontier = project.frontier();
        assert_eq!(
            frontier.of(plan.activation()),
            &FrontierState::NoAttemptAuthorized,
            "a staging failure is not a half-created Waking"
        );
    }

    // ------------------------------------------------------------------
    // The inferred-state table, one test per row.
    // ------------------------------------------------------------------

    /// Row one. An Activation nothing recorded anything about has authorized no
    /// attempt — asserted while the store does hold history, so the answer is a
    /// classification rather than a vacuous absence.
    #[test]
    fn an_activation_with_no_waking_and_no_disposition_has_authorized_no_attempt() {
        let project = Project::new();
        let ran = shell("exit 0", "");
        project.run(&ran).expect("the attempt completed");

        let frontier = project.frontier();
        assert_eq!(
            frontier.activations().len(),
            1,
            "the executed Activation is on the frontier: {frontier}"
        );

        let never_attempted = ActivationId::generate();
        let state = frontier.of(never_attempted);
        assert_eq!(state, &FrontierState::NoAttemptAuthorized);
        assert_eq!(state.keyword(), "no_attempt_authorized");
        assert!(state.authorizes_attempt());
        assert!(!state.is_terminal());
        assert_eq!(state.ambiguity(), None);
        assert!(
            state
                .to_string()
                .contains("no physical attempt is authorized yet")
        );
    }

    /// A boundary Capture Activation that completed is resolved, and resume
    /// must not observe the mutable project a second time on its behalf.
    ///
    /// There is no `ActivationResolution` to read: the durably recorded
    /// observation *is* the operation, so the observation is the resolution
    /// fact. It is found through the record's own cause, which is where the
    /// association lives — no second record family names it.
    #[test]
    fn a_completed_boundary_capture_is_resolved_by_its_own_observation() {
        let project = Project::new();
        let activation = ActivationId::generate();
        let root = project.scratch().join("observed");
        let observation = project.with(|open| {
            std::fs::create_dir_all(root.join("inner")).expect("the fixture directory");
            std::fs::write(root.join("inner/note.txt"), b"note\n").expect("written");
            let config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_grammar::UnmappedPolicy::Warn,
                giwri_domain::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_domain::PrincipalCandidates::none().select(),
                    giwri_domain::InvocationCause::Boundary {
                        continuation: ExecutionContinuationId::generate(),
                        activation,
                    },
                    fixture_project(),
                )
                .with_executor(Some(ExecutorInstanceId::generate())),
                open.content(),
                open.registry(),
            )
            .expect("the observation is recorded")
            .record()
            .id()
        });

        let frontier = project.frontier();
        let state = frontier.of(activation);
        assert_eq!(
            state,
            &FrontierState::BoundaryResolved { observation },
            "the recorded observation is the Activation's resolution fact"
        );
        assert_eq!(state.keyword(), "boundary_resolved");
        assert!(state.is_terminal());
        assert!(
            !state.authorizes_attempt(),
            "a boundary Activation has no physical attempt to authorize"
        );
        assert_eq!(state.ambiguity(), None);
        assert!(state.to_string().contains("boundary observation"));
        assert_eq!(
            frontier.unresolved().count(),
            0,
            "and it is not work a resume would re-observe"
        );

        // An Activation with no observation of its own is not resolved by
        // somebody else's, and is still work.
        assert_eq!(
            frontier.of(ActivationId::generate()),
            &FrontierState::NoAttemptAuthorized
        );
    }

    /// An ordinary Capture — standalone, or the instance-admission one — is an
    /// observation of the same family that belongs to no Activation at all, so
    /// it puts no row on the frontier.
    #[test]
    fn a_capture_with_no_boundary_cause_belongs_to_no_activation() {
        let project = Project::new();
        let root = project.scratch().join("observed");
        project.with(|open| {
            std::fs::create_dir_all(&root).expect("the fixture directory");
            std::fs::write(root.join("note.txt"), b"note\n").expect("written");
            let config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"inner\", \"note.txt\", \"observed\"]\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_grammar::UnmappedPolicy::Warn,
                giwri_domain::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_domain::PrincipalCandidates::none().select(),
                    giwri_domain::InvocationCause::Direct {
                        interface: giwri_domain::Interface::Cli,
                    },
                    fixture_project(),
                ),
                open.content(),
                open.registry(),
            )
            .expect("the observation is recorded");
        });

        assert_eq!(
            project.frontier().activations(),
            &[],
            "a direct Capture names no Activation, so it puts no row on the frontier"
        );
    }

    /// A boundary Activation that did not resolve is terminal without a
    /// semantic result value — the same row an ordinary Waking-free terminal
    /// reaches, because that is exactly what it is. `publish_ambiguous`
    /// included: the destination may have moved, and nothing may reopen the
    /// Activation to try again.
    #[test]
    fn every_unresolved_boundary_terminal_round_trips_without_a_waking() {
        for disposition in [Disposition::ExecutionFailed, Disposition::PublishAmbiguous] {
            let project = Project::new();
            let activation = ActivationId::generate();
            project.with(|open| {
                let terminal = TerminalDisposition::new(
                    RecordId::generate(RecordKind::TerminalDisposition),
                    activation,
                    disposition,
                );
                crate::boundary_failure::record_boundary_terminal(
                    open.content(),
                    open.registry(),
                    None,
                    &terminal,
                )
                .expect("the disposition finalizes");
            });

            let frontier = project.frontier();
            let state = frontier.of(activation);
            assert_eq!(state, &FrontierState::TerminalWithoutValue { disposition });
            assert!(state.is_terminal());
            assert!(
                !state.authorizes_attempt(),
                "no Waking stood behind it, so there is no attempt to repeat"
            );
            assert!(state.to_string().contains(disposition.key()));
            assert_eq!(frontier.unresolved().count(), 0);
        }
    }

    /// Row two. A conflict fact and its `input_conflicted` disposition make the
    /// Activation terminal with no Waking anywhere, and resume must not convert
    /// it into an incomplete or retryable one.
    #[test]
    fn an_input_conflicted_activation_survives_resume_without_becoming_retryable() {
        let project = Project::new();
        let activation = project.with(|open| {
            let conflict = fixture::simple_conflict(open.content());
            let disposition = conflict.disposition();
            record_input_conflict(open.content(), open.registry(), &conflict, &disposition)
                .expect("the conflict group finalizes");
            conflict.activation()
        });

        let frontier = project.frontier();
        let state = frontier.of(activation);
        assert!(
            matches!(state, FrontierState::InputConflicted { .. }),
            "the contradiction is terminal, not an incomplete attempt: {state}"
        );
        assert_eq!(state.keyword(), "input_conflicted");
        assert!(state.is_terminal());
        assert!(
            !state.authorizes_attempt(),
            "an Activation with no Waking has no physical attempt to repeat"
        );
        assert_eq!(state.ambiguity(), None);
        assert!(state.to_string().contains("contradicted before execution"));
        assert_eq!(
            frontier.unresolved().count(),
            0,
            "and it is not work a resume would pick up"
        );
        assert_eq!(
            frontier.resume().activations(),
            &[],
            "so no continuation resumes it"
        );
        assert_eq!(
            project.frontier(),
            frontier,
            "reconstruction is a read: asking twice changes nothing"
        );
    }

    /// Row three. A Waking whose terminal group never finalized is ambiguous,
    /// and stays that way.
    #[test]
    fn a_waking_with_no_result_is_ambiguous_rather_than_failed() {
        let project = Project::new();
        let plan = shell("exit 0", "");
        let waking = ambiguously(&project, &plan);

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        let decision = state.ambiguity().expect("the attempt never reported");
        assert_eq!(decision.ambiguous().waking(), waking);
        assert_eq!(state.keyword(), "ambiguous");
        assert!(!state.is_terminal(), "unknown is not failed");
        assert_eq!(
            state.to_string(),
            decision.to_string(),
            "the row states the decision, which is what an operator has to act on"
        );
        assert!(state.to_string().contains("may have executed"));
        assert_eq!(frontier.unresolved().count(), 1);
        assert_eq!(
            frontier.activations()[0].state(),
            state,
            "and the listed frontier carries the same row"
        );
    }

    /// Row four. A terminal result that does not settle its Activation records
    /// alone, and the Activation is left open to another attempt on purpose.
    #[test]
    fn a_result_that_leaves_the_activation_unresolved_is_a_terminal_attempt_observed() {
        let project = Project::new();
        let plan = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
        let attempt = project.run(&plan).expect("the attempt completed");
        assert!(
            attempt.left_activation_unresolved(),
            "the precondition: this attempt recorded its result alone"
        );

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        assert_eq!(
            state,
            &FrontierState::AttemptObserved {
                waking: attempt.waking().waking(),
                disposition: Disposition::ExecutionFailed,
            }
        );
        assert_eq!(state.keyword(), "attempt_observed");
        assert!(!state.is_terminal());
        assert!(
            state.authorizes_attempt(),
            "a known outcome is ordinary retry policy's to decide, and nothing blocks it here"
        );
        assert!(state.to_string().contains("execution_failed"));
        assert_eq!(frontier.unresolved().count(), 1);
    }

    /// Row five. A satisfied attempt resolves its Activation for downstream
    /// dataflow.
    #[test]
    fn an_activation_resolution_is_resolved_for_downstream_dataflow() {
        let project = Project::new();
        let plan = shell("exit 0", "");
        let attempt = project.run(&plan).expect("the attempt completed");
        assert_eq!(attempt.disposition(), Disposition::Resolved);

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        assert_eq!(
            state,
            &FrontierState::Resolved {
                basis: attempt.waking().waking()
            }
        );
        assert_eq!(state.keyword(), "resolved");
        assert!(state.is_terminal());
        assert!(!state.authorizes_attempt());
        assert!(state.to_string().contains("resolved by"));
        assert_eq!(frontier.unresolved().count(), 0);
    }

    /// Row five's sibling. An Activation resolved by exact substitution is
    /// resolved for downstream dataflow with no attempt behind it at all — its
    /// own row, because `Resolved`'s `basis` is a non-optional attempt
    /// identity and a substituted Activation has none.
    ///
    /// `is_terminal` is a non-exhaustive `matches!`, so it would silently
    /// answer `false` for this row and make every substituted Activation look
    /// unresolved to the scheduler. It is asserted here rather than trusted.
    #[test]
    fn a_substituted_activation_is_resolved_without_any_attempt() {
        let project = Project::new();
        let plan = shell("exit 0", "");
        let attempt = project.run(&plan).expect("the source attempt completed");
        let source = attempt
            .fate()
            .and_then(crate::exec_records::ActivationFate::resolution)
            .expect("the source resolved")
            .clone();

        // The substituted Activation is a second one: its values are the
        // source's, and its identity is its own.
        let substituted = ActivationPlan::of_summon(
            ActivationId::generate(),
            plan.continuation(),
            plan.summon().clone(),
            &crate::runtime_fixture::shared_graph().ritual().summons
                [&crate::runtime_fixture::name("only")],
            crate::runtime_fixture::shared_graph()
                .runtime(&crate::runtime_fixture::name("only"))
                .expect("one Runtime"),
            None,
            plan.resolved_inputs(),
            crate::view_assembly::ViewSpec::new([]),
        );
        let resolution = crate::exec_records::ActivationResolution::of_substitution(
            RecordId::generate(RecordKind::ActivationResolution),
            substituted.activation(),
            source.id(),
            source.slots().to_vec(),
        );
        let decision = crate::reuse_decision::ReuseDecision::new(
            RecordId::generate(RecordKind::ReuseDecision),
            substituted.activation(),
            None,
            crate::reuse_decision::ReuseAnswer::Hit {
                source: source.id(),
                witnesses: 1,
            },
        );
        project.with(|open| {
            crate::reuse_decision::record_substitution(
                open.content(),
                open.registry(),
                &decision,
                &resolution,
            )
            .expect("the substitution group records");
        });

        let frontier = project.frontier();
        let state = frontier.of(substituted.activation());
        assert_eq!(
            state,
            &FrontierState::SubstitutionResolved {
                source: source.id()
            }
        );
        assert_eq!(state.keyword(), "substitution_resolved");
        assert!(
            state.is_terminal(),
            "a substituted Activation has reached a semantic fate nothing may reopen"
        );
        assert!(
            !state.authorizes_attempt(),
            "and nothing may attempt it again"
        );
        assert!(state.to_string().contains("exact substitution from"));
        assert_eq!(
            frontier.unresolved().count(),
            0,
            "the scheduler must not see a substituted Activation as work"
        );
        assert!(format!("{state:?}").contains("SubstitutionResolved"));
    }

    /// Row six. A terminal disposition with no resolution beside it is terminal
    /// without a semantic result value.
    #[test]
    fn a_terminal_disposition_without_a_resolution_has_no_semantic_value() {
        let project = Project::new();
        let plan = shell("exit 3", "");
        let attempt = project.run(&plan).expect("the attempt completed");
        assert!(
            !attempt.left_activation_unresolved(),
            "the precondition: this attempt settled the Activation"
        );

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        assert_eq!(
            state,
            &FrontierState::TerminalWithoutValue {
                disposition: Disposition::ExecutionFailed
            }
        );
        assert_eq!(state.keyword(), "terminal_without_value");
        assert!(state.is_terminal());
        assert!(!state.authorizes_attempt());
        assert!(
            state
                .to_string()
                .contains("without a semantic result value")
        );

        assert!(!frontier.to_string().is_empty());
        assert_eq!(frontier.activations()[0].activation(), plan.activation());
        assert!(!frontier.activations()[0].to_string().is_empty());
        assert!(format!("{frontier:?}").contains("ExecutionFrontier"));
        assert_eq!(frontier.clone(), frontier);
    }

    // ------------------------------------------------------------------
    // Effect-ambiguity conformance, end to end against real Waking records.
    // ------------------------------------------------------------------

    /// The decision the recorded frontier reaches for an interrupted attempt of
    /// `extra`'s Summon.
    fn ambiguity_of(extra: &str) -> (AmbiguousRetry, bool) {
        let project = Project::new();
        let plan = shell("exit 0", extra);
        let waking = ambiguously(&project, &plan);

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        let decision = state
            .ambiguity()
            .expect("a Waking with no result is the ambiguous state");
        assert_eq!(
            decision.ambiguous().waking(),
            waking,
            "the decision names the attempt that actually became ambiguous"
        );
        assert_eq!(decision.ambiguous().activation(), plan.activation());
        assert_eq!(
            state.authorizes_attempt(),
            decision.replays(),
            "whether another attempt is authorized is the policy's answer, not the state's"
        );
        (decision.policy(), decision.replays())
    }

    /// AR-01. No declared external-effect authority defaults the effective
    /// policy to `safe`, and the fenced attempt may be followed by another.
    #[test]
    fn ar_01_a_private_ambiguous_attempt_defaults_to_safe_and_may_be_replayed() {
        assert_eq!(ambiguity_of(""), (AmbiguousRetry::Safe, true));
    }

    /// AR-02. Declared external-effect authority and no explicit declaration
    /// defaults to `unsafe`: automatic replay is blocked and the Activation
    /// stays unresolved.
    #[test]
    fn ar_02_an_effectful_ambiguous_attempt_defaults_to_unsafe_and_blocks_replay() {
        assert_eq!(
            ambiguity_of("runtime = \"net\"\n"),
            (AmbiguousRetry::Unsafe, false)
        );
    }

    /// AR-03. An explicit `safe` on an effectful Summon authorizes replay, and
    /// the recorded chain retains which policy permitted it.
    #[test]
    fn ar_03_an_explicit_safe_override_authorizes_replay_and_is_recorded() {
        let project = Project::new();
        let plan = shell("exit 0", "runtime = \"net\"\nambiguous_retry = \"safe\"\n");
        let waking = ambiguously(&project, &plan);

        let state = project.frontier().of(plan.activation()).clone();
        let decision = state.ambiguity().expect("ambiguous").clone();
        assert_eq!(decision.policy(), AmbiguousRetry::Safe);
        assert!(decision.replays());
        assert_eq!(
            decision.fencing(),
            Some(AttemptCoordinates::after(1, waking)),
            "the successor names the fenced attempt, which is what records the fencing"
        );

        // And the successor really does carry it: recording one leaves a
        // durable chain naming the attempt that became ambiguous.
        let replay = shell("exit 0", "runtime = \"net\"\nambiguous_retry = \"safe\"\n")
            .at(decision.fencing().expect("replay is authorized"));
        project.run(&replay).expect("the successor completed");
        let followed = project.with(|open| {
            open.registry()
                .enumerate(Some(RecordKind::Waking))
                .expect("the authority answers")
                .into_iter()
                .filter_map(|record| {
                    let bytes = open
                        .content()
                        .load(&record.digest())
                        .expect("the body loads");
                    Waking::decode(&bytes)
                        .expect("a Waking reads back")
                        .coordinates()
                        .previous()
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(
            followed,
            vec![waking],
            "exactly one recorded Waking names the fenced attempt as the one it follows"
        );
    }

    /// AR-04. An explicit `unsafe` wins over the mechanical default even where
    /// the sandbox would make replay safe: GIWRI does not reinterpret the
    /// author's stronger policy.
    #[test]
    fn ar_04_an_explicit_unsafe_override_blocks_replay_without_any_effects() {
        assert_eq!(
            ambiguity_of("ambiguous_retry = \"unsafe\"\n"),
            (AmbiguousRetry::Unsafe, false)
        );
    }

    /// AR-05. A known terminal outcome is ordinary retry policy's to decide.
    /// `ambiguous_retry` is not consulted, even at its most conservative.
    #[test]
    fn ar_05_a_known_result_bypasses_the_ambiguous_policy_entirely() {
        let project = Project::new();
        let plan = shell(
            "exit 7",
            "runtime = \"net\"\nambiguous_retry = \"unsafe\"\n",
        )
        .authorizing(AttemptAuthority::AnotherPermitted);
        let attempt = project.run(&plan).expect("the attempt completed");
        assert_eq!(
            attempt.waking().ambiguous_retry(),
            AmbiguousRetry::Unsafe,
            "the precondition: the strictest policy is recorded on this attempt"
        );

        let frontier = project.frontier();
        let state = frontier.of(plan.activation());
        assert_eq!(
            state.ambiguity(),
            None,
            "a recorded outcome is known, so nothing here is ambiguous"
        );
        assert!(
            state.authorizes_attempt(),
            "and the unsafe policy does not block what ordinary retry policy governs"
        );
        assert_eq!(frontier.blocked().count(), 0);
    }

    /// AR-06. A missing result is never converted into a known failure. Nothing
    /// is synthesized, nothing is written, and the ambiguity is still there
    /// after recovery has looked at it.
    #[test]
    fn ar_06_a_missing_result_is_never_converted_into_a_known_failure() {
        let project = Project::new();
        let plan = shell("exit 0", "runtime = \"net\"\n");
        ambiguously(&project, &plan);

        let before = project.frontier();
        assert!(before.of(plan.activation()).ambiguity().is_some());

        let admitted = |kind| {
            project.with(|open| {
                open.registry()
                    .enumerate(Some(kind))
                    .expect("the authority answers")
                    .len()
            })
        };
        assert_eq!(admitted(RecordKind::Waking), 1);
        for invented in [
            RecordKind::WakingResult,
            RecordKind::TerminalDisposition,
            RecordKind::ActivationResolution,
        ] {
            assert_eq!(
                admitted(invented),
                0,
                "recovery synthesized a {invented} to make retry policy applicable"
            );
        }
        assert_eq!(
            project.frontier(),
            before,
            "and looking again finds the same ambiguity: reconstruction writes nothing"
        );
        assert_eq!(
            project.frontier().blocked().count(),
            1,
            "the Activation stays unresolved and blocked, awaiting explicit reconciliation"
        );
    }

    /// The policy is the one the Waking recorded. Editing the definition
    /// afterwards changes what a *new* attempt would be authorized under and
    /// changes nothing about an attempt already authorized — otherwise an edit
    /// alone could authorize replaying an `unsafe` attempt.
    #[test]
    fn the_effective_policy_is_the_recorded_one_and_not_a_recomputed_one() {
        let project = Project::new();
        let effectful = "runtime = \"net\"\n";
        let plan = shell("exit 0", effectful);
        ambiguously(&project, &plan);

        // The definition is edited: the same Summon now declares the opposite
        // policy, and the one place effective policy is derived agrees.
        let edited_body = format!(
            "command = [\"/bin/sh\", \"-c\", \"exit 0\"]\n{effectful}ambiguous_retry = \"safe\"\n"
        );
        let edited = summon(&edited_body);
        assert_eq!(
            edited.effective_ambiguous_retry(&runtime_of(&edited_body)),
            AmbiguousRetry::Safe,
            "the precondition: the edited definition would authorize replay"
        );

        let state = project.frontier().of(plan.activation()).clone();
        let decision = state.ambiguity().expect("still ambiguous");
        assert_eq!(
            decision.policy(),
            AmbiguousRetry::Unsafe,
            "history is read from the record, never recomputed from the definition"
        );
        assert!(!decision.replays());
        assert!(!state.authorizes_attempt());
    }

    // ------------------------------------------------------------------
    // Fail closed: one case per invalid recovered state.
    // ------------------------------------------------------------------

    /// A project with one recorded attempt, and the admission that names its
    /// `WakingResult` body.
    fn recorded_attempt() -> (Project, RegisteredRecord) {
        let project = Project::new();
        project.run(&shell("exit 0", "")).expect("the attempt ran");
        let admission = project.with(|open| {
            open.registry()
                .enumerate(Some(RecordKind::WakingResult))
                .expect("the authority answers")
                .into_iter()
                .next()
                .expect("the attempt recorded its terminal fact")
        });
        assert!(
            project.recovered(&Promised::nothing()).is_ok(),
            "the precondition: this project recovers cleanly before it is damaged"
        );
        (project, admission)
    }

    /// §9: the registry admits an identity and the CAS cannot provide the body
    /// it names.
    #[test]
    fn a_record_body_the_store_cannot_provide_fails_closed() {
        let (project, admission) = recorded_attempt();
        project.with(|open| {
            assert_eq!(
                open.content()
                    .physical_objects()
                    .remove(&physical_identity(&admission.digest())),
                Ok(true),
                "the body was there to lose"
            );
        });
        assert_eq!(
            project.recovered(&Promised::nothing()),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::AdmissionBodyMissing
            ))
        );
    }

    /// §9: an acknowledged CAS value verifies incorrectly.
    #[test]
    fn a_record_body_that_no_longer_verifies_fails_closed() {
        let (project, admission) = recorded_attempt();
        project.with(|open| {
            let identity = physical_identity(&admission.digest());
            let objects = open.content().physical_objects();
            assert_eq!(objects.remove(&identity), Ok(true));
            objects
                .put_if_absent(&identity, b"different bytes at an honest identity")
                .expect("plants bytes no digest names");
        });
        assert_eq!(
            project.recovered(&Promised::nothing()),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::AdmissionBodyMismatched
            ))
        );
    }

    /// §9: the same `RecordId` naming a different record body than the one its
    /// finalization acknowledged.
    #[test]
    fn one_record_identity_with_two_body_digests_fails_closed() {
        let (project, admission) = recorded_attempt();
        let elsewhere = project.with(|open| {
            open.content()
                .preserve(DigestDomain::FileContent, b"another body entirely")
                .expect("preserves")
                .digest()
        });
        assert_eq!(
            project.recovered(
                &Promised::nothing()
                    .acknowledged_record(RegisteredRecord::new(admission.id(), elsewhere))
            ),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::DivergentAdmission
            ))
        );
    }

    /// §9: only part of a semantically atomic record group is visible.
    #[test]
    fn a_partially_visible_atomic_group_fails_closed() {
        let (project, admission) = recorded_attempt();
        let never_admitted = RecordId::generate(RecordKind::ActivationResolution);
        assert_eq!(
            project.recovered(&Promised::nothing().atomic_group(&[admission.id(), never_admitted])),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::PartiallyVisibleGroup
            ))
        );
    }

    /// The same invalid state, found without anybody remembering a promise: the
    /// conflict evidence and its disposition are always one transaction, so one
    /// of them alone is a group that came apart.
    #[test]
    fn a_conflict_disposition_without_its_evidence_fails_closed() {
        let project = Project::new();
        let (conflict, disposition) = project.with(|open| {
            let conflict = fixture::simple_conflict(open.content());
            let disposition = conflict.disposition();
            (conflict, disposition)
        });

        // The disposition alone, which `record_input_conflict` could not have
        // produced and only a group that came apart can leave.
        project.with(|open| {
            let body = open
                .content()
                .preserve(
                    DigestDomain::TerminalDisposition,
                    &disposition.to_canonical_bytes(),
                )
                .expect("preserves");
            open.record(&[(disposition.id(), body)]).expect("finalizes");
        });
        assert_eq!(
            project.recovered(&Promised::nothing()),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::PartiallyVisibleGroup
            ))
        );

        // And the evidence alone, which is the same group missing its other
        // half from the other side.
        let other = Project::new();
        other.with(|open| {
            let body = open
                .content()
                .preserve(DigestDomain::InputConflict, &conflict.to_canonical_bytes())
                .expect("preserves");
            open.record(&[(conflict.id(), body)]).expect("finalizes");
        });
        assert_eq!(
            other.recovered(&Promised::nothing()),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::PartiallyVisibleGroup
            ))
        );
    }

    /// §9: an acknowledged Preserve whose value is gone after recovery.
    #[test]
    fn an_acknowledged_value_that_disappeared_fails_closed() {
        let project = Project::new();
        let digest = project.with(|open| {
            let digest = open
                .content()
                .preserve(DigestDomain::FileContent, b"an acknowledged value")
                .expect("preserves")
                .digest();
            assert_eq!(
                open.content()
                    .physical_objects()
                    .remove(&physical_identity(&digest)),
                Ok(true)
            );
            digest
        });
        assert_eq!(
            project.recovered(&Promised::nothing().acknowledged_content(digest)),
            Err(RecoveryFailure::Integrity(
                IntegrityFailureKind::AcknowledgedContentLost
            ))
        );
    }

    /// A valid `Waking` body admitted under a foreign record identity is an
    /// integrity fault, not authorization: `record_waking` admits a body under
    /// the identity the body itself states, so recovery refuses the admission
    /// rather than letting it authorize the attempt its body names.
    #[test]
    fn a_waking_admitted_under_a_foreign_identity_fails_closed() {
        let project = Project::new();
        project.run(&shell("exit 0", "")).expect("the attempt ran");

        let (admitted, stated) = project.with(|open| {
            let admission = open
                .registry()
                .enumerate(Some(RecordKind::Waking))
                .expect("the authority answers")
                .into_iter()
                .next()
                .expect("the attempt recorded its Waking");
            let body = open
                .content()
                .load(&admission.digest())
                .expect("the body loads");
            let preserved = open
                .content()
                .preserve(Waking::DOMAIN, &body)
                .expect("preserves");
            let foreign = RecordId::generate(RecordKind::Waking);
            open.record(&[(foreign, preserved)]).expect("finalizes");
            (foreign, admission.id())
        });

        let failure = project
            .recovered(&Promised::nothing())
            .expect_err("a misadmitted Waking is refused");
        assert!(matches!(
            &failure,
            RecoveryFailure::Storage(error)
                if matches!(error.kind(), giwri_store::StoreErrorKind::RecordIdentityConflict)
        ));
        assert!(failure.to_string().contains(&admitted.to_string()));
        assert!(failure.to_string().contains(&stated.to_string()));
    }

    /// §9: evidence that user code executed before its required Waking became
    /// durably authoritative. A `WakingResult` is the terminal fact of a
    /// physical attempt, so one whose Waking is not admitted is exactly that.
    #[test]
    fn a_terminal_fact_without_its_waking_fails_closed() {
        let project = Project::new();
        let activation = ActivationId::generate();
        let unauthorized = WakingId::generate();
        let result = WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            unauthorized,
            activation,
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
            Vec::new(),
            crate::StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            crate::secret_resolution::SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(1),
        );
        // Two guards, one invariant. First, `record_terminal` refuses to make
        // the terminal authoritative at all when no admitted Waking authorizes
        // the attempt: the hole where a forged terminal became durable and was
        // only caught on the next recovery is closed at the write.
        project.with(|open| {
            let refused = record_terminal(
                open.content(),
                open.registry(),
                &WakingAdmissions::new(),
                &result,
                None,
            )
            .expect_err("an unauthorized terminal is refused before it is recorded");
            assert!(
                refused
                    .to_string()
                    .contains("no admitted Waking authorizes"),
                "{refused}"
            );
            assert!(
                open.registry().lookup(result.id()).unwrap().is_none(),
                "the refused terminal recorded nothing"
            );
        });

        // Second, recovery still fails closed for the decentralized case the
        // write guard cannot cover: an unauthorized result that reaches this
        // registry another way — evidence merge from a sibling executor,
        // modelled here by a direct admission — is refused rather than trusted.
        project.with(|open| {
            let body = open
                .content()
                .preserve(WakingResult::DOMAIN, &result.to_canonical_bytes())
                .expect("preserves");
            open.record(&[(result.id(), body)]).expect("finalizes");
        });

        assert_eq!(
            project.recovered(&Promised::nothing()),
            Err(RecoveryFailure::UnauthorizedExecution {
                waking: unauthorized,
                result: result.id(),
            })
        );
        let failure = project
            .recovered(&Promised::nothing())
            .expect_err("refused");
        assert!(failure.to_string().contains("is not authoritative"));
        assert!(std::error::Error::source(&failure).is_none());
    }

    /// A record body that will not decode is refused rather than skipped: a
    /// frontier built from whichever records happened to parse would be a
    /// different history.
    ///
    /// Every family the frontier reads is exercised, because a decoder that is
    /// never reached is a family recovery has silently stopped checking.
    #[test]
    fn a_record_body_that_will_not_decode_fails_closed() {
        for kind in [
            RecordKind::Waking,
            RecordKind::WakingResult,
            RecordKind::ActivationResolution,
            RecordKind::TerminalDisposition,
            RecordKind::InputConflict,
            // A Capture observation is read back like every other family, and
            // one whose body will not decode is refused the same way: a
            // boundary Activation's resolution fact lives in that body, so a
            // recovery that read past it would be resuming from a history it
            // could not read.
            RecordKind::Capture,
        ] {
            let project = Project::new();
            let id = RecordId::generate(kind);
            project.with(|open| {
                let body = open
                    .preserve(b"not a canonical record body")
                    .expect("preserves");
                open.record(&[(id, body)]).expect("finalizes");
            });

            let failure = project
                .recovered(&Promised::nothing())
                .expect_err("the body does not decode");
            assert!(
                matches!(&failure, RecoveryFailure::Undecodable { record, .. } if *record == id),
                "a {kind} body that will not decode was not refused: {failure}"
            );
            assert!(failure.to_string().contains("could not be read"));
            assert!(std::error::Error::source(&failure).is_some());
            assert_eq!(failure.clone(), failure);
            assert!(format!("{failure:?}").contains("Undecodable"));
        }
    }

    /// A `WakingResult` body that *projects* is not thereby a body this build
    /// can read.
    ///
    /// The frontier reads results through a projection — four members out of a
    /// family that writes many more — and a projection is by construction
    /// indifferent to what it does not look at. Storage verification says the
    /// bytes are the bytes the admission named and nothing whatever about
    /// whether they are a record this build understands. So a body carrying a
    /// member this family never wrote decodes perfectly through the projection
    /// and would go on to decide whether resumed work may execute.
    ///
    /// The fixture is exactly that body: a real, complete `WakingResult` with
    /// one foreign member inserted ahead of every member it does write, so the
    /// canonical ordering is untouched and the only thing wrong with it is the
    /// thing recovery has to notice.
    #[test]
    fn a_waking_result_that_only_projects_is_refused_rather_than_recovered() {
        let project = Project::new();
        let waking = WakingId::generate();
        let activation = ActivationId::generate();
        let result = WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            waking,
            activation,
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
            Vec::new(),
            crate::StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            crate::secret_resolution::SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            ObservationDuration::from_millis(1),
        );
        let canonical = result.to_canonical_bytes();
        let text = String::from_utf8(canonical).expect("a canonical body is text");
        let foreign = text.replacen('{', "{\"aaa_foreign\":1,", 1);

        // Not vacuous: the projection this recovery used to run on reads the
        // body without complaint, so what the refusal below proves is the
        // validation and not an accidentally malformed fixture.
        assert!(
            WakingResultFacts::decode(foreign.as_bytes()).is_ok(),
            "the fixture must be a body the projection accepts, or it proves nothing"
        );

        project.with(|open| {
            let body = open
                .content()
                .preserve(WakingResult::DOMAIN, foreign.as_bytes())
                .expect("preserves");
            open.record(&[(result.id(), body)]).expect("finalizes");
        });

        let failure = project
            .recovered(&Promised::nothing())
            .expect_err("a body this build cannot read whole is refused");
        assert!(
            matches!(&failure, RecoveryFailure::Undecodable { record, .. } if *record == result.id()),
            "a partly-read terminal fact was recovered rather than refused: {failure}"
        );
    }

    /// The storage failure arm is a failure to read, not a history: the error
    /// carries the store's own diagnosis rather than a recovered state.
    #[test]
    fn a_storage_failure_is_reported_rather_than_classified() {
        let failure = RecoveryFailure::from(StoreError::new(
            "objects/aa",
            giwri_store::StoreErrorKind::MissingContent,
        ));
        assert!(matches!(failure, RecoveryFailure::Storage(_)));
        assert!(!failure.to_string().is_empty());
        assert!(std::error::Error::source(&failure).is_some());
        assert!(
            !RecoveryFailure::Integrity(IntegrityFailureKind::IncompleteEnumeration)
                .to_string()
                .is_empty()
        );
    }

    // ------------------------------------------------------------------
    // The crash matrix, against real execution records.
    // ------------------------------------------------------------------

    /// Every durability boundary one attempt crosses, stopped at, reopened, and
    /// classified — and what the executor said must agree with what the
    /// recovered frontier says, for every one of them.
    ///
    /// This is the assertion the whole slice exists for: no interruption
    /// produces an authoritative success that did not happen, and none produces
    /// a definite failure that was never observed.
    ///
    /// The interesting asymmetry is §1's. An interruption *after* the Waking's
    /// finalization barrier and before its acknowledgement returns
    /// [`ExecutionFailure::Authorization`] to the caller, and the Waking is
    /// nonetheless durable. Recovery re-asks the durable identity rather than
    /// inferring non-completion from the interrupted call, so that case
    /// recovers as ambiguous — the conservative answer — rather than as an
    /// attempt that was never authorized.
    #[test]
    fn every_execution_failpoint_leaves_a_frontier_that_agrees_with_the_executor() {
        let points = FailPoint::ALL
            .into_iter()
            .map(DurabilityPoint::Content)
            .chain(
                RegistryFailPoint::ALL
                    .into_iter()
                    .map(DurabilityPoint::Registry),
            );
        let mut ambiguous = 0;
        let mut unauthorized = 0;
        let mut unacknowledged = 0;
        let mut completed = 0;

        for point in points {
            // R3 inserts two authoritative admissions (the bootstrap
            // `RuntimeResolution` and its `RuntimeResolutionResult`) before
            // every unsandboxed attempt's Waking, so completion is no longer
            // reached within the first three crossings of a boundary the
            // Waking or terminal group also cross; the range is widened so
            // every one of the four recoverable shapes below is still
            // actually exercised.
            for occurrence in 1..=8 {
                let project = Project::new();
                let plan = shell("exit 0", "");
                let case = format!("{point} occurrence {occurrence}");
                let outcome = project.interrupted(&plan, point, occurrence);
                let frontier = project.frontier();
                let state = frontier.of(plan.activation());

                match outcome {
                    Ok(attempt) => {
                        completed += 1;
                        assert!(
                            state.is_terminal(),
                            "{case}: the attempt finished and the frontier disagrees: {state}"
                        );
                        assert_eq!(
                            state,
                            &FrontierState::Resolved {
                                basis: attempt.waking().waking()
                            },
                            "{case}"
                        );
                    }
                    // The attempt was authorized and its outcome was never
                    // observed by the caller. Either the terminal group never
                    // finalized — the ambiguous state — or it crossed its
                    // barrier and only the acknowledgement was lost, in which
                    // case the recorded fate is authoritative and names the
                    // same attempt. What may never happen is a fate naming an
                    // attempt nothing authorized.
                    Err(failure) if failure.may_have_executed() => {
                        let waking = failure
                            .ambiguous_waking()
                            .expect("an attempt that may have executed was authorized");
                        if let Some(decision) = state.ambiguity() {
                            ambiguous += 1;
                            assert_eq!(decision.ambiguous().waking(), waking, "{case}");
                        } else {
                            unacknowledged += 1;
                            assert_eq!(
                                state,
                                &FrontierState::Resolved { basis: waking },
                                "{case}: an unobserved attempt may recover only as ambiguous or \
                                 as the fate its own terminal group durably recorded"
                            );
                        }
                    }
                    // Nothing was authorized, so nothing can have run — unless
                    // the Waking's own barrier was crossed before its
                    // acknowledgement was lost, which §1 says is not evidence
                    // of non-completion. Recovery re-asks the durable identity
                    // and reaches the conservative answer.
                    Err(_) => {
                        assert!(
                            !state.is_terminal(),
                            "{case}: no attempt reported, so nothing may be terminal: {state}"
                        );
                        if state.ambiguity().is_some() {
                            unacknowledged += 1;
                        } else {
                            unauthorized += 1;
                            assert_eq!(
                                state,
                                &FrontierState::NoAttemptAuthorized,
                                "{case}: nothing became authoritative, so nothing can have run"
                            );
                        }
                    }
                }
            }
        }

        assert!(
            ambiguous > 0 && unauthorized > 0 && unacknowledged > 0 && completed > 0,
            "the matrix must reach all four shapes: {ambiguous} ambiguous, \
             {unauthorized} unauthorized, {unacknowledged} unacknowledged, {completed} completed"
        );
    }

    // ------------------------------------------------------------------
    // Decentralized resume.
    // ------------------------------------------------------------------

    /// Two resumes of one recorded frontier are siblings. Nothing claims the
    /// frontier, nothing locks it, and the second caller is not refused.
    #[test]
    fn concurrent_resumes_of_one_frontier_create_sibling_continuations() {
        let project = Project::new();
        let unresolved = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
        let settled = shell("exit 0", "");
        project.run(&unresolved).expect("the attempt completed");
        project.run(&settled).expect("the attempt completed");

        let frontier = project.frontier();
        let first = frontier.resume();
        let second = frontier.resume();

        assert_ne!(
            first.continuation(),
            second.continuation(),
            "independent resumes are independent continuations"
        );
        assert_eq!(first.activations(), [unresolved.activation()]);
        assert_eq!(
            first.activations(),
            second.activations(),
            "and both resume the same recorded frontier, which neither took from the other"
        );
        assert_eq!(
            project.frontier(),
            frontier,
            "resuming records nothing, so the frontier is unchanged for a third caller"
        );
        assert_eq!(first.clone(), first);
        assert!(format!("{first:?}").contains("ResumedContinuation"));
    }

    /// Truthful partial completion is preserved rather than rolled back: an
    /// attempt that recorded its result and no fate stays exactly that, and the
    /// store's own classifier agrees it is a valid recovered state.
    #[test]
    fn truthful_partial_completion_is_preserved_rather_than_rolled_back() {
        let project = Project::new();
        let plan = shell("exit 7", "").authorizing(AttemptAuthority::AnotherPermitted);
        let attempt = project.run(&plan).expect("the attempt completed");

        let promised = Promised::nothing()
            .attempted(attempt.waking().id())
            .attempted(attempt.result().id());
        let frontier = project
            .recovered(&promised)
            .expect("a truthful partial is a valid recovered state");
        assert_eq!(
            frontier.of(plan.activation()),
            &FrontierState::AttemptObserved {
                waking: attempt.waking().waking(),
                disposition: Disposition::ExecutionFailed,
            }
        );
        assert_eq!(frontier.resume().activations(), [plan.activation()]);
    }

    /// §9.1's linkage survives a restart: a recovered Waking still names the
    /// `RuntimeResolutionResult` whose realization it ran under, and that
    /// result is itself still durable and still successful — so a later
    /// exact-reuse decision can be made from history rather than from a live
    /// executor's memory.
    #[test]
    fn a_recovered_waking_still_names_the_realization_it_ran_under() {
        let project = Project::new();
        let plan = shell("exit 0", "");
        project.run(&plan).expect("the attempt completed");

        let (wakings, results) = project.with(|open| {
            let wakings: Vec<Waking> = open
                .registry()
                .enumerate(Some(RecordKind::Waking))
                .expect("the authority answers")
                .into_iter()
                .map(|record| {
                    Waking::decode(&open.content().load(&record.digest()).expect("a body"))
                        .expect("a Waking reads back")
                })
                .collect();
            let results: Vec<RecordId> = open
                .registry()
                .enumerate(Some(RecordKind::RuntimeResolutionResult))
                .expect("the authority answers")
                .into_iter()
                .map(|record| record.id())
                .collect();
            (wakings, results)
        });

        assert_eq!(wakings.len(), 1);
        assert_eq!(results.len(), 1);
        assert_eq!(
            wakings[0].runtime_resolution_result(),
            results[0],
            "the linkage is in the body, so it survives whatever the executor forgot"
        );

        // And the provider's own operations are recovered as their own family,
        // distinct from Waking recovery: a resolved provider operation is not a
        // Waking, and its state is not a Waking's ambiguity.
        let operations = project.with(|open| {
            crate::runtime_resolution::provider_operations(open.content(), open.registry())
                .expect("the provider history is readable")
        });
        assert_eq!(operations.len(), 1);
        assert!(operations[0].state().authorizes_waking());
        assert!(
            !operations[0].state().proves_payload_ran(),
            "a realized Runtime says nothing about whether a payload ran, which is \
             what keeps provider ambiguity distinct from Waking ambiguity"
        );
        assert!(project.frontier().unresolved().next().is_none());
    }

    /// The two ambiguities stay distinct after a restart. An interrupted
    /// provider operation leaves a `RuntimeResolution` with no result — the
    /// provider may have acted — and no Waking at all, so nothing about it
    /// enters the Waking frontier or its `ambiguous_retry` recovery.
    #[test]
    fn provider_ambiguity_is_recovered_separately_from_waking_ambiguity() {
        let project = Project::new();
        let plan = shell(
            "exit 0",
            "runtime = \"net\"\nambiguous_retry = \"unsafe\"\n",
        );
        let failure = project
            .interrupted(
                &plan,
                DurabilityPoint::Registry(RegistryFailPoint::BeforeFinalizationBarrier),
                2,
            )
            .expect_err("the provider's result could not be made durable");

        assert!(
            !failure.may_have_executed(),
            "no Waking exists, so no payload can have run"
        );
        let frontier = project.frontier();
        assert!(
            frontier.of(plan.activation()).ambiguity().is_none(),
            "an incomplete provider operation is not an ambiguous Waking"
        );

        let operations = project.with(|open| {
            crate::runtime_resolution::provider_operations(open.content(), open.registry())
                .expect("the provider history is readable")
        });
        assert_eq!(operations.len(), 1);
        assert!(
            !operations[0].state().authorizes_waking(),
            "an operation with no successful result authorizes nothing"
        );
    }

    struct BranchFixture {
        content: ContentStore<AssumedDurable<MemoryObjectStore>>,
        registry: MemoryRecordRegistry,
    }

    impl BranchFixture {
        fn new() -> Self {
            Self {
                content: ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
                registry: MemoryRecordRegistry::new(),
            }
        }

        fn graph_and_root(&self) -> (RecordId, RecordId) {
            let digest = |domain| ContentDigest::compute(domain, b"branch recovery fixture");
            let project_config = giwri_grammar::ProjectConfig::parse(
                "giwri_schema = \"0.5.0\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"fixture\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
            )
            .expect("the admission Capture grant is valid");
            let admission_capture = CaptureRecord::new(
                CaptureObservationId::generate(),
                digest(DigestDomain::Tree),
                crate::capture::SourceRootEvidence::new(
                    "/fixture",
                    &project_config,
                    &giwri_grammar::ReservedPaths::from(&project_config),
                ),
                None,
                giwri_domain::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    PrincipalCandidates::none().select(),
                    InvocationCause::InstanceAdmission {
                        interface: Interface::Cli,
                    },
                    project_config.project.id,
                ),
            );
            let admission_capture_id = admission_capture.id();
            self.admit(
                admission_capture_id,
                CaptureRecord::DOMAIN,
                &admission_capture
                    .to_canonical_bytes()
                    .expect("the admission Capture is canonical"),
            );
            let graph = GraphInstanceRecord::new(
                RecordId::generate(RecordKind::GraphInstance),
                digest(DigestDomain::DefinitionText),
                digest(DigestDomain::NormalizedDefinition),
                None,
                None,
                digest(DigestDomain::ElaboratedGraph),
                digest(DigestDomain::EffectiveConfiguration),
                admission_capture_id,
                digest(DigestDomain::Tree),
                crate::provenance::GraphInstanceSource::ExternalLocalPath(
                    std::path::PathBuf::from("/fixture/ritual.toml"),
                ),
                ObservationTimestamp::new(1, ClockQuality::Unknown),
                "fixture-executor",
                "0.1.0",
                None,
            )
            .expect("the GraphInstance pins are well typed");
            let graph_id = graph.id();
            self.admit(
                graph_id,
                GraphInstanceRecord::DOMAIN,
                &graph.to_canonical_bytes(),
            );

            let root = ExecutionContinuationRecord::root(
                RecordId::generate(RecordKind::ExecutionContinuation),
                graph_id,
            )
            .expect("the root belongs to this GraphInstance");
            let root_id = root.id();
            self.admit(
                root_id,
                ExecutionContinuationRecord::DOMAIN,
                &root.to_canonical_bytes(),
            );
            (graph_id, root_id)
        }

        fn child(
            &self,
            graph: RecordId,
            parent: RecordId,
            mut frontier: Vec<RecordId>,
        ) -> RecordId {
            frontier.sort_by_key(ToString::to_string);
            frontier.dedup();
            let child = ExecutionContinuationRecord::child(
                RecordId::generate(RecordKind::ExecutionContinuation),
                graph,
                parent,
                frontier,
            )
            .expect("the child cut is canonical");
            let id = child.id();
            self.admit(
                id,
                ExecutionContinuationRecord::DOMAIN,
                &child.to_canonical_bytes(),
            );
            id
        }

        fn activation(&self, owner: RecordId) -> RecordId {
            self.activation_named(owner, "build")
        }

        fn activation_named(&self, owner: RecordId, summon: &str) -> RecordId {
            let origin = CanonicalJson::object_of_distinct_members(vec![
                ("kind".to_owned(), CanonicalJson::string("entry")),
                ("selected".to_owned(), CanonicalJson::boolean(true)),
                ("selection".to_owned(), CanonicalJson::string("explicit")),
            ]);
            self.activation_with_origin(owner, summon, origin)
        }

        fn incoming_activation(
            &self,
            owner: RecordId,
            summon: &str,
            producer: &str,
            producer_kind: &str,
            source_activation: Option<RecordId>,
            activated: bool,
        ) -> RecordId {
            let mut edge = vec![
                ("producer".to_owned(), CanonicalJson::string(producer)),
                (
                    "producer_kind".to_owned(),
                    CanonicalJson::string(producer_kind),
                ),
                ("activated".to_owned(), CanonicalJson::boolean(activated)),
            ];
            if let Some(source) = source_activation {
                edge.push((
                    "source_activation".to_owned(),
                    CanonicalJson::string(source.to_string()),
                ));
            }
            let origin = CanonicalJson::object_of_distinct_members(vec![
                ("kind".to_owned(), CanonicalJson::string("incoming_edges")),
                (
                    "edges".to_owned(),
                    CanonicalJson::array(vec![CanonicalJson::object_of_distinct_members(edge)]),
                ),
            ]);
            self.activation_with_origin(owner, summon, origin)
        }

        fn activation_with_origin(
            &self,
            owner: RecordId,
            summon: &str,
            origin: CanonicalJson,
        ) -> RecordId {
            let id = RecordId::generate(RecordKind::Activation);
            let body = CanonicalJson::object_of_distinct_members(vec![
                (
                    "continuation".to_owned(),
                    CanonicalJson::string(owner.to_string()),
                ),
                ("id".to_owned(), CanonicalJson::string(id.to_string())),
                ("origin".to_owned(), origin),
                ("summon".to_owned(), CanonicalJson::string(summon)),
                ("schema".to_owned(), CanonicalJson::integer(1)),
            ])
            .to_canonical_bytes();
            self.admit(id, ActivationRecord::DOMAIN, &body);
            id
        }

        fn admit(&self, id: RecordId, domain: DigestDomain, bytes: &[u8]) {
            let preserved = self
                .content
                .preserve(domain, bytes)
                .expect("the fixture body is preserved");
            let mut transaction = self.registry.begin().expect("the registry begins");
            transaction
                .admit(id, preserved)
                .expect("the fixture body is admitted");
            transaction
                .finalize()
                .expect("the fixture admission is recorded");
        }

        fn recover(&self, continuation: RecordId) -> Result<BranchRecovery, RecoveryFailure> {
            reconstruct_branch(
                &self.content,
                &self.registry,
                execution_continuation_id(continuation),
                &Promised::nothing(),
            )
        }
    }

    fn input_set_body(
        id: RecordId,
        activation: ActivationId,
        continuation: Option<RecordId>,
    ) -> Vec<u8> {
        let mut members = vec![
            (
                "activation".to_owned(),
                CanonicalJson::string(activation.to_string()),
            ),
            ("id".to_owned(), CanonicalJson::string(id.to_string())),
            ("inputs".to_owned(), CanonicalJson::array(Vec::new())),
            ("schema".to_owned(), CanonicalJson::integer(1)),
        ];
        if let Some(continuation) = continuation {
            let continuation =
                giwri_domain::ExecutionContinuationId::from_uuid(continuation.as_uuid())
                    .expect("an ExecutionContinuation record has a typed identity");
            members.push((
                "continuation".to_owned(),
                CanonicalJson::string(continuation.to_string()),
            ));
        }
        CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
    }

    #[test]
    fn registry_snapshot_reads_only_its_admissions_and_refuses_all_writes() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let admissions = fixture
            .registry
            .enumerate(None)
            .expect("the fixture registry enumerates");
        let snapshot = RegistrySnapshot {
            admissions: admissions.clone(),
        };

        let root_admission = admissions
            .iter()
            .copied()
            .find(|registered| registered.id() == root)
            .expect("the root continuation is admitted");
        assert_eq!(snapshot.lookup(root), Ok(Some(root_admission)));
        assert_eq!(
            snapshot.lookup(RecordId::generate(RecordKind::Waking)),
            Ok(None),
            "an absent identity remains absent"
        );
        assert_eq!(snapshot.enumerate(None), Ok(admissions.clone()));

        let graph_instances: Vec<_> = admissions
            .iter()
            .copied()
            .filter(|registered| registered.kind() == RecordKind::GraphInstance)
            .collect();
        assert_eq!(
            snapshot.enumerate(Some(RecordKind::GraphInstance)),
            Ok(graph_instances),
            "kind-scoped enumeration is filtered from the immutable view"
        );
        assert_eq!(
            snapshot.enumerate(Some(RecordKind::Waking)),
            Ok(Vec::new()),
            "an empty kind projection stays empty"
        );
        assert_eq!(snapshot.capabilities(), RegistryCapabilities::none());

        assert!(matches!(
            snapshot.begin(),
            Err(error) if error == snapshot_is_read_only()
        ));

        let preserved = fixture
            .content
            .preserve(DigestDomain::FileContent, b"snapshot write probe")
            .expect("the direct admit probe has durable content");
        let mut transaction = SnapshotTransaction;
        assert_eq!(
            transaction.admit(RecordId::generate(RecordKind::Capture), preserved),
            Err(snapshot_is_read_only()),
            "even a directly constructed snapshot transaction cannot admit"
        );
        assert_eq!(
            SnapshotTransaction
                .finalize()
                .expect_err("finalize is impossible"),
            snapshot_is_read_only(),
            "direct finalization is also refused"
        );
    }

    #[test]
    fn branch_snapshot_rejects_wrong_kind_duplicate_and_unsorted_views() {
        let fixture = BranchFixture::new();
        let (graph, _root) = fixture.graph_and_root();
        let snapshot = fixture
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");

        let wrong_kind = reconstruct_branches_from_snapshot(
            &fixture.content,
            &snapshot,
            snapshot
                .iter()
                .find(|record| record.kind() == RecordKind::ExecutionContinuation)
                .expect("the root continuation is admitted")
                .id(),
            &Promised::nothing(),
        )
        .expect_err("all-leaf reconstruction requires a GraphInstance id");
        assert!(matches!(wrong_kind, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            wrong_kind
                .to_string()
                .contains("selected execution branch is invalid")
        );

        let mut duplicate = snapshot.clone();
        duplicate.push(snapshot[0]);
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &fixture.content,
                &duplicate,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let mut unsorted = snapshot.clone();
        unsorted.reverse();
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &fixture.content,
                &unsorted,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
    }

    #[test]
    fn branch_snapshot_rejects_missing_roots_parents_and_disconnected_components() {
        let no_tree = BranchFixture::new();
        let (graph, _root) = no_tree.graph_and_root();
        let without_continuations: Vec<_> = no_tree
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable")
            .into_iter()
            .filter(|record| record.kind() != RecordKind::ExecutionContinuation)
            .collect();
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &no_tree.content,
                &without_continuations,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let multiple_roots = BranchFixture::new();
        let (graph, _root) = multiple_roots.graph_and_root();
        let second_root = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph,
        )
        .expect("the second root has typed pins");
        multiple_roots.admit(
            second_root.id(),
            ExecutionContinuationRecord::DOMAIN,
            &second_root.to_canonical_bytes(),
        );
        let snapshot = multiple_roots
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &multiple_roots.content,
                &snapshot,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let missing_parent = BranchFixture::new();
        let (graph, _root) = missing_parent.graph_and_root();
        let parent = RecordId::generate(RecordKind::ExecutionContinuation);
        missing_parent.child(graph, parent, Vec::new());
        let snapshot = missing_parent
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &missing_parent.content,
                &snapshot,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let disconnected_cycle = BranchFixture::new();
        let (graph, _root) = disconnected_cycle.graph_and_root();
        let first_id = RecordId::generate(RecordKind::ExecutionContinuation);
        let second_id = RecordId::generate(RecordKind::ExecutionContinuation);
        let first = ExecutionContinuationRecord::child(first_id, graph, second_id, Vec::new())
            .expect("the first detached child has a canonical parent reference");
        let second = ExecutionContinuationRecord::child(second_id, graph, first_id, Vec::new())
            .expect("the second detached child closes a separate component");
        disconnected_cycle.admit(
            first.id(),
            ExecutionContinuationRecord::DOMAIN,
            &first.to_canonical_bytes(),
        );
        disconnected_cycle.admit(
            second.id(),
            ExecutionContinuationRecord::DOMAIN,
            &second.to_canonical_bytes(),
        );
        let snapshot = disconnected_cycle
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &disconnected_cycle.content,
                &snapshot,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
    }

    #[test]
    fn branch_recovery_rejects_foreign_children_missing_parents_and_cyclic_ancestry() {
        let foreign_child_fixture = BranchFixture::new();
        let (graph, root) = foreign_child_fixture.graph_and_root();
        let (foreign_graph, _) = foreign_child_fixture.graph_and_root();
        foreign_child_fixture.child(foreign_graph, root, Vec::new());
        let snapshot = foreign_child_fixture
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");
        assert!(matches!(
            reconstruct_branches_from_snapshot(
                &foreign_child_fixture.content,
                &snapshot,
                graph,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
        assert!(matches!(
            foreign_child_fixture.recover(root),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let missing_parent_fixture = BranchFixture::new();
        let (graph, _) = missing_parent_fixture.graph_and_root();
        let missing_parent = RecordId::generate(RecordKind::ExecutionContinuation);
        let selected = missing_parent_fixture.child(graph, missing_parent, Vec::new());
        assert!(matches!(
            missing_parent_fixture.recover(selected),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let cycle_fixture = BranchFixture::new();
        let (graph, _root) = cycle_fixture.graph_and_root();
        let first_id = RecordId::generate(RecordKind::ExecutionContinuation);
        let second_id = RecordId::generate(RecordKind::ExecutionContinuation);
        for record in [
            ExecutionContinuationRecord::child(first_id, graph, second_id, Vec::new()).unwrap(),
            ExecutionContinuationRecord::child(second_id, graph, first_id, Vec::new()).unwrap(),
        ] {
            cycle_fixture.admit(
                record.id(),
                ExecutionContinuationRecord::DOMAIN,
                &record.to_canonical_bytes(),
            );
        }
        let selected = cycle_fixture.child(graph, first_id, Vec::new());
        assert!(matches!(
            cycle_fixture.recover(selected),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
    }

    #[test]
    fn selected_branch_requires_exactly_one_root_in_its_snapshot() {
        let missing_root = BranchFixture::new();
        let (graph, root) = missing_root.graph_and_root();
        let selected = missing_root.child(graph, root, Vec::new());
        let without_root: Vec<_> = missing_root
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable")
            .into_iter()
            .filter(|record| record.id() != root)
            .collect();

        let error = reconstruct_branch_from_snapshot(
            &missing_root.content,
            &without_root,
            execution_continuation_id(selected),
            &Promised::nothing(),
        )
        .expect_err("the selected branch has no root continuation in its snapshot");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("exactly one root continuation, found 0")
        );

        let multiple_roots = BranchFixture::new();
        let (graph, root) = multiple_roots.graph_and_root();
        let second_root = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            graph,
        )
        .expect("the second root has typed pins");
        multiple_roots.admit(
            second_root.id(),
            ExecutionContinuationRecord::DOMAIN,
            &second_root.to_canonical_bytes(),
        );
        let snapshot = multiple_roots
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");

        let error = reconstruct_branch_from_snapshot(
            &multiple_roots.content,
            &snapshot,
            execution_continuation_id(root),
            &Promised::nothing(),
        )
        .expect_err("the selected branch has two roots in its snapshot");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("exactly one root continuation, found 2")
        );
    }

    #[test]
    fn branch_recovery_rejects_a_malformed_continuation_body() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let malformed = RecordId::generate(RecordKind::ExecutionContinuation);
        let preserved = fixture
            .content
            .preserve(ExecutionContinuationRecord::DOMAIN, b"not canonical json")
            .expect("the malformed body is still immutable CAS content");
        let mut snapshot = fixture
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");
        snapshot.push(RegisteredRecord::new(malformed, preserved.digest()));
        snapshot.sort_by_key(RegisteredRecord::key);

        let error = reconstruct_branch_from_snapshot(
            &fixture.content,
            &snapshot,
            execution_continuation_id(root),
            &Promised::nothing(),
        )
        .expect_err("an admitted malformed continuation cannot be reconstructed");
        assert!(matches!(
            error,
            RecoveryFailure::Undecodable { record, .. } if record == malformed
        ));
    }

    #[test]
    fn branch_recovery_rejects_a_resolution_with_a_missing_basis_waking() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let activation_record = fixture.activation(root);
        let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
        let resolution = ActivationResolution::new(
            RecordId::generate(RecordKind::ActivationResolution),
            activation,
            crate::Basis::Waking(WakingId::generate()),
            Vec::new(),
        )
        .in_continuation(execution_continuation_id(root));
        fixture.admit(
            resolution.id(),
            ActivationResolution::DOMAIN,
            &resolution.to_canonical_bytes(),
        );

        let error = fixture
            .recover(root)
            .expect_err("a resolution cannot cite an unadmitted Waking");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("names missing basis Waking"));
    }

    #[test]
    fn branch_recovery_rejects_a_waking_result_for_a_different_activation() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let activation_record = fixture.activation_named(root, "only");
        let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
        let ritual = crate::runtime_fixture::shared_graph();
        let name = crate::runtime_fixture::name("only");
        let plan = ActivationPlan::of_summon(
            activation,
            execution_continuation_id(root),
            name.clone(),
            &ritual.ritual().summons[&name],
            ritual.runtime(&name).expect("the fixture Runtime resolves"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([]),
        );
        let waking_id = WakingId::generate();
        let waking = Waking::new(
            RecordId::generate(RecordKind::Waking),
            waking_id,
            &plan,
            crate::activation::ReuseOutcome::Miss,
            None,
            &crate::runtime_fixture::any_obtained_runtime(),
            crate::exec_records::EnvelopeSummary::new(
                Vec::new(),
                giwri_sandbox::NetworkAuthority::Denied,
                crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                    std::time::Duration::from_secs(1),
                ),
            ),
            giwri_sandbox::SandboxKind::Unsandboxed,
            ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
        );
        fixture.admit(
            Waking::id(&waking),
            Waking::DOMAIN,
            &waking.to_canonical_bytes(),
        );
        let other_activation = ActivationId::generate();
        let result = WakingResult::new(
            RecordId::generate(RecordKind::WakingResult),
            waking_id,
            other_activation,
            TerminalClassification::resolved(),
            AttemptOutcome::Ended(TerminalOutcome::Exited { code: 0 }),
            Vec::new(),
            crate::StdioFacts::undrained(),
            EvidenceRetention::Always,
            Vec::new(),
            CleanupOutcome::Removed,
            crate::secret_resolution::SecretDeliveryProvenance::default(),
            ObservationTimestamp::new(2, ClockQuality::Unknown),
            ObservationDuration::from_millis(1),
        );
        fixture.admit(
            result.id(),
            WakingResult::DOMAIN,
            &result.to_canonical_bytes(),
        );

        let error = fixture
            .recover(root)
            .expect_err("a terminal fact cannot be paired with another Activation");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("names Activation"));
        assert!(error.to_string().contains("but Waking"));
    }

    #[test]
    fn branch_recovery_rejects_an_admission_body_identity_mismatch() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let stated_id = RecordId::generate(RecordKind::ResolvedInputSet);
        let admitted_id = RecordId::generate(RecordKind::ResolvedInputSet);
        let body = input_set_body(stated_id, ActivationId::generate(), Some(root));
        assert!(ResolvedInputSet::decode(&body).is_ok());
        fixture.admit(admitted_id, ResolvedInputSet::DOMAIN, &body);

        let error = fixture
            .recover(root)
            .expect_err("the decoded body must state its admission identity");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("contains a body stating identity")
        );
        assert!(error.to_string().contains(&admitted_id.to_string()));
        assert!(error.to_string().contains(&stated_id.to_string()));
    }

    #[test]
    fn branch_recovery_rejects_ownerless_legacy_input_in_a_child_cut() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
        let body = input_set_body(input_set, ActivationId::generate(), None);
        fixture.admit(input_set, ResolvedInputSet::DOMAIN, &body);
        let child = fixture.child(graph, root, vec![input_set]);

        let error = fixture
            .recover(child)
            .expect_err("an ownerless legacy record cannot be guessed into a child cut");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("no direct continuation owner"));
        assert!(
            error
                .to_string()
                .contains("safe root-only inference does not apply")
        );
    }

    #[test]
    fn branch_recovery_rejects_input_sets_with_absent_or_foreign_activation_origins() {
        let missing = BranchFixture::new();
        let (graph, root) = missing.graph_and_root();
        let child = missing.child(graph, root, Vec::new());
        let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
        let body = input_set_body(input_set, ActivationId::generate(), Some(child));
        missing.admit(input_set, ResolvedInputSet::DOMAIN, &body);
        let error = missing
            .recover(child)
            .expect_err("a selected input set must name an admitted Activation origin");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("no Activation origin is admitted")
        );

        let foreign = BranchFixture::new();
        let (graph, root) = foreign.graph_and_root();
        let selected = foreign.child(graph, root, Vec::new());
        let sibling = foreign.child(graph, root, Vec::new());
        let activation_record = foreign.activation(sibling);
        let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
        let input_set = RecordId::generate(RecordKind::ResolvedInputSet);
        let body = input_set_body(input_set, activation, Some(selected));
        foreign.admit(input_set, ResolvedInputSet::DOMAIN, &body);
        let error = foreign
            .recover(selected)
            .expect_err("a selected input set cannot refer to a sibling Activation");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("created by foreign continuation")
        );
        assert!(error.to_string().contains(&sibling.to_string()));
    }

    #[test]
    fn branch_recovery_rejects_duplicate_waking_identities() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let activation_record = fixture.activation_named(root, "only");
        let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
        let ritual = crate::runtime_fixture::shared_graph();
        let plan = ActivationPlan::of_summon(
            activation,
            execution_continuation_id(root),
            crate::runtime_fixture::name("only"),
            &ritual.ritual().summons[&crate::runtime_fixture::name("only")],
            ritual
                .runtime(&crate::runtime_fixture::name("only"))
                .expect("the shared graph resolves its Runtime"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            crate::view_assembly::ViewSpec::new([]),
        );
        let waking_id = WakingId::generate();
        for _ in 0..2 {
            let waking = Waking::new(
                RecordId::generate(RecordKind::Waking),
                waking_id,
                &plan,
                crate::activation::ReuseOutcome::Miss,
                None,
                &crate::runtime_fixture::any_obtained_runtime(),
                crate::exec_records::EnvelopeSummary::new(
                    Vec::new(),
                    giwri_sandbox::NetworkAuthority::Denied,
                    crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                        std::time::Duration::from_secs(1),
                    ),
                ),
                giwri_sandbox::SandboxKind::Unsandboxed,
                giwri_domain::ExecutorInstanceId::generate(),
                ObservationTimestamp::new(1, ClockQuality::Unknown),
            );
            fixture.admit(
                Waking::id(&waking),
                Waking::DOMAIN,
                &waking.to_canonical_bytes(),
            );
        }

        let error = fixture
            .recover(root)
            .expect_err("one attempt identity cannot name two admitted Wakings");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("Waking identity"));
        assert!(error.to_string().contains("more than one admission"));
    }

    #[test]
    fn branch_recovery_rejects_a_cut_that_names_a_missing_admission() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let missing = RecordId::generate(RecordKind::Activation);
        let selected = fixture.child(graph, root, vec![missing]);

        let error = fixture
            .recover(selected)
            .expect_err("a cut member must be admitted in the same snapshot");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains(&format!("names missing admission {missing}"))
        );
    }

    #[test]
    fn branch_recovery_rejects_a_cut_naming_a_foreign_owned_fact() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let foreign_owner = fixture.child(graph, root, Vec::new());
        let foreign_activation = fixture.activation(foreign_owner);
        let selected = fixture.child(graph, root, vec![foreign_activation]);

        let error = fixture
            .recover(selected)
            .expect_err("a parent's cut cannot name another child's fact");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains(&format!(
            "frontier member {foreign_activation} is owned by {foreign_owner}, not expected continuation {root}"
        )));
    }

    #[test]
    fn branch_recovery_rejects_a_selected_member_whose_join_is_omitted_from_the_cut() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let request = crate::runtime_resolution::ResolutionRequest::new(
            crate::runtime_fixture::any_effective_runtime(),
            execution_continuation_id(root),
            giwri_domain::ExecutorInstanceId::generate(),
        );
        let resolution = RuntimeResolution::new(
            RecordId::generate(RecordKind::RuntimeResolution),
            &request,
            crate::runtime_fixture::name("fixture-provider"),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
        );
        fixture.admit(
            resolution.id(),
            RuntimeResolution::DOMAIN,
            &resolution.to_canonical_bytes(),
        );
        let result = RuntimeResolutionResult::failed(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            resolution.id(),
            crate::runtime_fixture::refusal("unavailable"),
            ObservationTimestamp::new(2, ClockQuality::Unknown),
        );
        fixture.admit(
            result.id(),
            RuntimeResolutionResult::DOMAIN,
            &result.to_canonical_bytes(),
        );
        let selected = fixture.child(graph, root, vec![result.id()]);

        let error = fixture
            .recover(selected)
            .expect_err("a selected result cannot borrow its omitted operation from the union");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains(&format!(
            "selected segment member {} requires joined record {}, which is outside the selected lineage cuts",
            result.id(),
            resolution.id()
        )));
    }

    #[test]
    fn branch_recovery_rejects_wakings_with_unadmitted_typed_joins() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let activation_record = fixture.activation_named(root, "only");
        let activation = ActivationId::from_uuid(activation_record.as_uuid()).unwrap();
        let ritual = crate::runtime_fixture::shared_graph();
        let plan = ActivationPlan::of_summon(
            activation,
            execution_continuation_id(root),
            crate::runtime_fixture::name("only"),
            &ritual.ritual().summons[&crate::runtime_fixture::name("only")],
            ritual
                .runtime(&crate::runtime_fixture::name("only"))
                .expect("the shared graph resolves its Runtime"),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            crate::view_assembly::ViewSpec::new([]),
        );
        let waking = Waking::new(
            RecordId::generate(RecordKind::Waking),
            WakingId::generate(),
            &plan,
            crate::activation::ReuseOutcome::Miss,
            None,
            &crate::runtime_fixture::any_obtained_runtime(),
            crate::exec_records::EnvelopeSummary::new(
                Vec::new(),
                giwri_sandbox::NetworkAuthority::Denied,
                crate::resource_ceilings::EffectiveResourceCeilings::sandboxed(
                    std::time::Duration::from_secs(1),
                ),
            ),
            giwri_sandbox::SandboxKind::Unsandboxed,
            giwri_domain::ExecutorInstanceId::generate(),
            ObservationTimestamp::new(1, ClockQuality::Unknown),
        );
        fixture.admit(
            Waking::id(&waking),
            Waking::DOMAIN,
            &waking.to_canonical_bytes(),
        );

        let error = fixture
            .recover(root)
            .expect_err("a Waking cannot outlive its exact input and runtime joins");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("joins missing record"));
    }

    #[test]
    fn branch_recovery_requires_predecessors_and_refuses_gather_origins() {
        let omitted_predecessor = BranchFixture::new();
        let (graph, root) = omitted_predecessor.graph_and_root();
        let predecessor = omitted_predecessor.activation_named(root, "build");
        let child = omitted_predecessor.child(graph, root, Vec::new());
        omitted_predecessor.incoming_activation(
            child,
            "report",
            "build",
            "summon",
            Some(predecessor),
            true,
        );
        let error = omitted_predecessor
            .recover(child)
            .expect_err("the selected cut omits the consumer's predecessor");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error.to_string().contains(
                &ActivationId::from_uuid(predecessor.as_uuid())
                    .unwrap()
                    .to_string()
            ),
            "{error}"
        );

        let gather = BranchFixture::new();
        let (graph, root) = gather.graph_and_root();
        let child = gather.child(graph, root, Vec::new());
        gather.incoming_activation(child, "report", "gathered", "gather", None, false);
        let error = gather
            .recover(child)
            .expect_err("Gather expansion is not supported by this resume slice");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(error.to_string().contains("unsupported Gather state"));
    }

    #[test]
    fn branch_recovery_requires_admitted_continuation_and_matching_instance_pins() {
        let fixture = BranchFixture::new();
        let (_graph, root) = fixture.graph_and_root();
        let snapshot = fixture
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");

        let absent_continuation =
            execution_continuation_id(RecordId::generate(RecordKind::ExecutionContinuation));
        assert!(matches!(
            reconstruct_branch_from_snapshot(
                &fixture.content,
                &snapshot,
                absent_continuation,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let root_id = execution_continuation_id(root);
        let without_graph: Vec<_> = snapshot
            .iter()
            .copied()
            .filter(|record| record.kind() != RecordKind::GraphInstance)
            .collect();
        assert!(
            reconstruct_branch_from_snapshot(
                &fixture.content,
                &without_graph,
                root_id,
                &Promised::nothing(),
            )
            .is_err()
        );

        let without_capture: Vec<_> = snapshot
            .iter()
            .copied()
            .filter(|record| record.kind() != RecordKind::Capture)
            .collect();
        assert!(
            reconstruct_branch_from_snapshot(
                &fixture.content,
                &without_capture,
                root_id,
                &Promised::nothing(),
            )
            .is_err()
        );

        let graph_admission = snapshot
            .iter()
            .find(|record| record.kind() == RecordKind::GraphInstance)
            .expect("the GraphInstance is admitted");
        let graph_bytes = fixture
            .content
            .load(&graph_admission.digest())
            .expect("the GraphInstance body is available");
        let graph =
            GraphInstanceRecord::decode(&graph_bytes).expect("the GraphInstance body decodes");
        let wrong_tree = ContentDigest::compute(DigestDomain::Tree, b"different admission tree");
        let mismatched = GraphInstanceRecord::new(
            graph.id(),
            graph.definition_text(),
            graph.normalized_ritual(),
            graph.normalized_fault_overlay(),
            graph.normalized_run_metadata(),
            graph.elaborated_graph(),
            graph.effective_configuration(),
            graph.admission_capture(),
            wrong_tree,
            graph.source().clone(),
            graph.started_at(),
            graph.executor_profile(),
            graph.giwri_version(),
            graph.ritual_revision(),
        )
        .expect("the mismatched pin remains a well-formed GraphInstance");
        let preserved = fixture
            .content
            .preserve(
                GraphInstanceRecord::DOMAIN,
                &mismatched.to_canonical_bytes(),
            )
            .expect("the mismatched body is immutable content");
        let mut mismatched_snapshot: Vec<_> = snapshot
            .iter()
            .copied()
            .filter(|record| record.id() != graph.id())
            .collect();
        mismatched_snapshot.push(RegisteredRecord::new(graph.id(), preserved.digest()));
        mismatched_snapshot.sort_by_key(RegisteredRecord::key);
        assert!(matches!(
            reconstruct_branch_from_snapshot(
                &fixture.content,
                &mismatched_snapshot,
                root_id,
                &Promised::nothing(),
            ),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
    }

    #[test]
    fn legacy_root_input_ownership_is_inferred_only_when_frozen_into_the_child_cut() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let activation_record = fixture.activation(root);
        let activation = ActivationId::from_uuid(activation_record.as_uuid())
            .expect("the Activation record identity is typed");
        let input_set_id = RecordId::generate(RecordKind::ResolvedInputSet);
        let input_set_body = CanonicalJson::object_of_distinct_members(vec![
            (
                "activation".to_owned(),
                CanonicalJson::string(activation.to_string()),
            ),
            (
                "id".to_owned(),
                CanonicalJson::string(input_set_id.to_string()),
            ),
            ("inputs".to_owned(), CanonicalJson::array(Vec::new())),
            ("schema".to_owned(), CanonicalJson::integer(1)),
        ])
        .to_canonical_bytes();
        let input_set = ResolvedInputSet::decode(&input_set_body)
            .expect("the legacy empty input set has the frozen record shape");
        fixture.admit(
            input_set.id(),
            ResolvedInputSet::DOMAIN,
            &input_set.to_canonical_bytes(),
        );

        let root_branch = fixture
            .recover(root)
            .expect("root-only history safely infers the legacy owner");
        assert!(root_branch.contains(input_set.id()));

        let omitted = fixture.child(graph, root, vec![activation_record]);
        let error = fixture
            .recover(omitted)
            .expect_err("a child may not rediscover an omitted legacy fact globally");
        assert!(matches!(error, RecoveryFailure::InvalidBranch { .. }));
        assert!(
            error
                .to_string()
                .contains("absent from the frozen ancestor cuts")
        );

        let frozen = fixture.child(graph, root, vec![activation_record, input_set.id()]);
        let child_branch = fixture
            .recover(frozen)
            .expect("a child may use legacy evidence already frozen in its parent's cut");
        assert!(child_branch.contains(input_set.id()));
    }

    #[test]
    fn an_empty_child_segment_composes_the_frozen_ancestor_frontier() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let ancestor_activation = fixture.activation(root);
        let child = fixture.child(graph, root, vec![ancestor_activation]);
        let leaf = fixture.child(graph, child, Vec::new());

        let first = fixture.recover(leaf).expect("the selected leaf recovers");
        let second = fixture
            .recover(leaf)
            .expect("the same snapshot recovers again");

        assert_eq!(
            first, second,
            "the immutable snapshot yields stable recovery"
        );
        assert_eq!(first.graph_instance(), graph);
        assert_eq!(first.root_continuation_record().id(), root);
        assert_eq!(first.continuation(), execution_continuation_id(leaf));
        assert_eq!(first.segments().len(), 3);
        assert_eq!(first.segments()[0].record_ids(), &[ancestor_activation]);
        assert!(first.segments()[1].record_ids().is_empty());
        assert!(first.segments()[2].record_ids().is_empty());
        assert!(first.contains(ancestor_activation));
        assert_eq!(
            first
                .frontier()
                .of(ActivationId::from_uuid(ancestor_activation.as_uuid()).unwrap()),
            &FrontierState::NoAttemptAuthorized,
            "no direct leaf records does not erase unresolved ancestor work"
        );
    }

    #[test]
    fn a_sibling_owned_activation_is_not_part_of_the_selected_branch() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let left = fixture.child(graph, root, Vec::new());
        let right = fixture.child(graph, root, Vec::new());
        let left_activation = fixture.activation(left);
        let right_activation = fixture.activation(right);

        let left_branch = fixture.recover(left).expect("the left leaf recovers");
        let right_branch = fixture.recover(right).expect("the right leaf recovers");

        assert!(left_branch.contains(left_activation));
        assert!(!left_branch.contains(right_activation));
        assert!(right_branch.contains(right_activation));
        assert!(!right_branch.contains(left_activation));
    }

    #[test]
    fn all_leaf_projections_share_one_snapshot_without_merging_siblings() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let left = fixture.child(graph, root, Vec::new());
        let right = fixture.child(graph, root, Vec::new());
        let left_activation = fixture.activation(left);
        let right_activation = fixture.activation(right);
        let snapshot = fixture
            .registry
            .enumerate(None)
            .expect("the complete snapshot is readable");

        let branches = reconstruct_branches_from_snapshot(
            &fixture.content,
            &snapshot,
            graph,
            &Promised::nothing(),
        )
        .expect("the complete continuation tree has two valid leaves");

        assert_eq!(branches.len(), 2);
        let left_branch = branches
            .iter()
            .find(|branch| continuation_record_id(branch.continuation()) == left)
            .expect("the left leaf projection is returned");
        let right_branch = branches
            .iter()
            .find(|branch| continuation_record_id(branch.continuation()) == right)
            .expect("the right leaf projection is returned");
        assert!(left_branch.contains(left_activation));
        assert!(!left_branch.contains(right_activation));
        assert!(right_branch.contains(right_activation));
        assert!(!right_branch.contains(left_activation));
    }

    #[test]
    fn child_reuse_and_substitution_resolution_enter_the_next_cut_under_child_ownership() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let target_activation = fixture.activation(root);
        let child = fixture.child(graph, root, vec![target_activation]);
        let sibling = fixture.child(graph, root, Vec::new());

        // A project-global exact-reuse source can be outside the selected
        // ancestry. The selected child owns its frozen decision and new
        // substitution resolution, while the source remains external evidence.
        let source_activation = ActivationId::generate();
        let source_resolution_id = RecordId::generate(RecordKind::ActivationResolution);
        let source_resolution = ActivationResolution::of_substitution(
            source_resolution_id,
            source_activation,
            RecordId::generate(RecordKind::ActivationResolution),
            Vec::new(),
        )
        .in_continuation(execution_continuation_id(sibling));
        fixture.admit(
            source_resolution_id,
            ActivationResolution::DOMAIN,
            &source_resolution.to_canonical_bytes(),
        );

        let activation = ActivationId::from_uuid(target_activation.as_uuid()).unwrap();
        let child_typed = execution_continuation_id(child);
        let reuse_id = RecordId::generate(RecordKind::ReuseDecision);
        let key_digest = ContentDigest::compute(DigestDomain::ReuseKey, b"branch reuse key");
        let key = ReuseKey::of_recorded(&key_digest.to_string()).unwrap();
        let reuse = ReuseDecision::new(
            reuse_id,
            activation,
            Some(key),
            ReuseAnswer::Hit {
                source: source_resolution_id,
                witnesses: 1,
            },
        )
        .in_continuation(child_typed);
        fixture.admit(reuse_id, ReuseDecision::DOMAIN, &reuse.to_canonical_bytes());

        let resolution_id = RecordId::generate(RecordKind::ActivationResolution);
        let resolution = ActivationResolution::of_substitution(
            resolution_id,
            activation,
            source_resolution_id,
            Vec::new(),
        )
        .in_continuation(child_typed);
        fixture.admit(
            resolution_id,
            ActivationResolution::DOMAIN,
            &resolution.to_canonical_bytes(),
        );
        let grandchild = fixture.child(graph, child, vec![reuse_id, resolution_id]);

        let branch = fixture
            .recover(grandchild)
            .expect("the child-owned substitution facts enter the next cut");

        assert!(branch.contains(target_activation));
        assert!(branch.contains(reuse_id));
        assert!(branch.contains(resolution_id));
        assert!(!branch.contains(source_resolution_id));
        let mut child_direct = vec![reuse_id, resolution_id];
        child_direct.sort_by_key(ToString::to_string);
        assert_eq!(branch.segments()[1].record_ids(), child_direct.as_slice());
        assert_eq!(branch.segments()[2].record_ids(), &[]);
        assert_eq!(
            branch.frontier().of(activation),
            &FrontierState::SubstitutionResolved {
                source: source_resolution_id,
            }
        );
    }

    #[test]
    fn post_cut_ancestor_facts_are_not_added_to_the_child_segment() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let at_cut = fixture.activation(root);
        let child = fixture.child(graph, root, vec![at_cut]);
        let after_cut = fixture.activation(root);

        let branch = fixture.recover(child).expect("the selected child recovers");

        assert!(branch.contains(at_cut));
        assert!(!branch.contains(after_cut));
        assert_eq!(branch.segments()[0].record_ids(), &[at_cut]);
        assert_eq!(branch.segments()[1].record_ids(), &[]);
        assert_eq!(branch.frontier().activations().len(), 1);
    }

    #[test]
    fn branch_recovery_rejects_nonleaf_and_cross_graph_parentage() {
        let fixture = BranchFixture::new();
        let (graph, root) = fixture.graph_and_root();
        let _child = fixture.child(graph, root, Vec::new());
        assert!(matches!(
            fixture.recover(root),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));

        let (other_graph, other_root) = fixture.graph_and_root();
        let foreign_child = fixture.child(other_graph, root, Vec::new());
        assert_ne!(other_root, root);
        assert!(matches!(
            fixture.recover(foreign_child),
            Err(RecoveryFailure::InvalidBranch { .. })
        ));
    }
}
