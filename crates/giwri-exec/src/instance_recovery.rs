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
use crate::capture::CaptureRecord;
use crate::exec_records::{ActivationResolutionFacts, Waking, WakingResultFacts, misadmitted};
use crate::input_conflict::{InputConflictFacts, TerminalDisposition};
use crate::record_encoding::RecordDecodeError;
use giwri_core::{
    ActivationId, ContentDigest, ExecutionContinuationId, RecordId, RecordKind, WakingId,
};
use giwri_definition::Disposition;
use giwri_store::{
    ContentStore, EnumeratesContent, IntegrityFailureKind, PhysicalObjectStore, Promised,
    RecordRegistry, RecoveryState, RegisteredRecord, StoreError, StoreResult, verify,
};
use std::collections::{BTreeSet, HashSet};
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
        waking: giwri_core::WakingId,
        /// The terminal fact that names it.
        result: RecordId,
    },
    /// Storage could not answer, so the recovered state is unknown rather than
    /// valid.
    Storage(StoreError),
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
        }
    }
}

impl std::error::Error for RecoveryFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Undecodable { cause, .. } => Some(cause),
            Self::Storage(error) => Some(error),
            Self::Integrity(_) | Self::UnauthorizedExecution { .. } => None,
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
        waking: giwri_core::WakingId,
        /// What it was classified as.
        disposition: Disposition,
    },
    /// The Activation is resolved for downstream semantic dataflow.
    Resolved {
        /// The attempt whose values resolved it.
        basis: giwri_core::WakingId,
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
        giwri_core::InvocationCause::Boundary { activation, .. } => Some(*activation),
        giwri_core::InvocationCause::Direct { .. }
        | giwri_core::InvocationCause::Workflow { .. } => None,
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
    use crate::dataflow_fixture as fixture;
    use crate::exec_records::{
        CleanupOutcome, EvidenceRetention, WakingAdmissions, WakingResult, record_terminal,
    };
    use crate::input_conflict::record_input_conflict;
    use crate::materialization_cache::{CopyMechanism, MaterializationCache};
    use crate::terminal::{AttemptAuthority, AttemptOutcome, TerminalClassification};
    use crate::view_assembly::{BoundScope, ViewSpec};
    use crate::waking::{Attempt, ExecutionFailure, Executor};
    use giwri_core::{
        ClockQuality, DigestDomain, ExecutorInstanceId, ObservationDuration, ObservationTimestamp,
        WakingId,
    };
    use giwri_definition::{
        AmbiguousRetry, BindingKind, Name, RitualDocument, RuntimeDefinition, Summon,
        ValidatedRitual, ViewPath,
    };
    use giwri_sandbox::{TerminalOutcome, Unsandboxed};
    use giwri_store::{
        CrashProject, DurabilityObservation, DurabilityPoint, FailPoint, InterruptedAt,
        OpenProject, RegistryFailPoint, physical_identity,
    };
    use std::path::PathBuf;
    use std::sync::Arc;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical name")
    }

    /// One project on disk: a real object layout, a real registry file, and the
    /// materialization cache an executor needs.
    struct Project {
        scratch: crate::execution_view::Scratch,
        crash: CrashProject,
        cache: MaterializationCache,
    }

    impl Project {
        fn new() -> Self {
            let scratch = crate::execution_view::Scratch::new();
            let root = scratch.path().join("project");
            std::fs::create_dir_all(&root).expect("the project root is created");
            let cache =
                MaterializationCache::with_mechanism(scratch.path(), CopyMechanism::Copying);
            Self {
                crash: CrashProject::at(&root),
                cache,
                scratch,
            }
        }

        fn workspace(&self) -> PathBuf {
            self.scratch.path().join("work")
        }

        /// Runs one attempt with `observation` watching every durability
        /// boundary, and closes the project again afterwards.
        fn attempt(
            &self,
            plan: &ActivationPlan,
            observation: &DurabilityObservation,
        ) -> Result<Attempt, ExecutionFailure> {
            let open = self.crash.open(observation).expect("the project opens");
            let sandbox = Unsandboxed::new();
            Executor::new(
                open.content(),
                open.registry(),
                &sandbox,
                &self.cache,
                self.workspace(),
                ExecutorInstanceId::generate(),
            )
            .clocked(ClockQuality::Synchronized)
            .execute(plan, crate::runtime_fixture::any_effective_runtime())
            .map(crate::waking::ActivationOutcome::expect_attempted)
        }

        /// Runs one attempt with nobody watching.
        fn run(&self, plan: &ActivationPlan) -> Result<Attempt, ExecutionFailure> {
            self.attempt(plan, &DurabilityObservation::unobserved())
        }

        /// Runs one attempt stopped the `occurrence`-th time it reaches `point`.
        fn interrupted(
            &self,
            plan: &ActivationPlan,
            point: DurabilityPoint,
            occurrence: usize,
        ) -> Result<Attempt, ExecutionFailure> {
            self.attempt(
                plan,
                &DurabilityObservation::by(Arc::new(InterruptedAt::arrival(point, occurrence))),
            )
        }

        /// Does something to the reopened project that only an engine operation
        /// may do.
        fn with<T>(&self, act: impl FnOnce(&OpenProject) -> T) -> T {
            let open = self.crash.opened().expect("the project reopens");
            act(&open)
        }

        /// Reopens the project and reconstructs its frontier, promising
        /// nothing — an ordinary restart remembers nothing.
        fn frontier(&self) -> ExecutionFrontier {
            self.recovered(&Promised::nothing())
                .expect("the recovered state is valid")
        }

        fn recovered(&self, promised: &Promised) -> Result<ExecutionFrontier, RecoveryFailure> {
            let open = self.crash.opened().expect("the project reopens");
            reconstruct(open.content(), open.registry(), promised)
        }
    }

    fn fixture(body: &str) -> ValidatedRitual {
        let document = format!(
            "giwri_schema = \"0.3.1\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\n{body}"
        );
        let ritual = RitualDocument::parse(&document)
            .expect("the document parses")
            .ritual;
        ValidatedRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> Summon {
        fixture(body).ritual().summons[&name("build")].clone()
    }

    /// The Runtime that Summon selects, resolved by the same graph rule
    /// execution uses rather than by a second copy of it.
    fn runtime_of(body: &str) -> RuntimeDefinition {
        fixture(body)
            .runtime(&name("build"))
            .expect("every declared Summon resolves to one Runtime")
            .clone()
    }

    /// A plan running `script` under `/bin/sh` into a `create` scope.
    fn shell(script: &str, extra: &str) -> ActivationPlan {
        let body = format!("command = [\"/bin/sh\", \"-c\", \"{script}\"]\n{extra}");
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            name("build"),
            &summon(&body),
            &runtime_of(&body),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                BindingKind::Create,
                ViewPath::new("/dist").expect("an absolute view path"),
            )]),
        )
    }

    /// The boundary the terminal group's transaction crosses. Every attempt
    /// against `Unsandboxed` now performs two authoritative admissions before
    /// the Waking's own (R3): the bootstrap `RuntimeResolution`, then its
    /// `RuntimeResolutionResult`. So the fourth crossing is the terminal
    /// group's: the first is the resolution, the second its result, the third
    /// the Waking itself, and the fourth the terminal group — stopping there
    /// leaves a durable Waking and no result.
    const FINALIZATION: DurabilityPoint =
        DurabilityPoint::Registry(RegistryFailPoint::BeforeFinalizationBarrier);

    /// Runs `plan` and loses observation of it after its Waking is
    /// authoritative, which is the one state `ambiguous_retry` governs.
    fn ambiguously(project: &Project, plan: &ActivationPlan) -> WakingId {
        let failure = project
            .interrupted(plan, FINALIZATION, 4)
            .expect_err("the terminal group could not be recorded");
        failure
            .ambiguous_waking()
            .expect("a Waking was authorized before observation was lost")
    }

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
        let root = project.scratch.path().join("observed");
        let observation = project.with(|open| {
            std::fs::create_dir_all(root.join("inner")).expect("the fixture directory");
            std::fs::write(root.join("inner/note.txt"), b"note\n").expect("written");
            let config = giwri_definition::ProjectConfig::parse(
                "giwri_schema = \"0.3.1\"\n[project]\nname = \"p\"\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_core::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_core::PrincipalCandidates::none().select(),
                    giwri_core::InvocationCause::Boundary {
                        continuation: ExecutionContinuationId::generate(),
                        activation,
                    },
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
        let root = project.scratch.path().join("observed");
        project.with(|open| {
            std::fs::create_dir_all(&root).expect("the fixture directory");
            std::fs::write(root.join("note.txt"), b"note\n").expect("written");
            let config = giwri_definition::ProjectConfig::parse(
                "giwri_schema = \"0.3.1\"\n[project]\nname = \"p\"\n",
            )
            .expect("the fixture configuration parses");
            crate::capture::capture(
                &root,
                &config,
                giwri_core::AuthorityContext::new(
                    ObservationTimestamp::new(1, ClockQuality::Unknown),
                    giwri_core::PrincipalCandidates::none().select(),
                    giwri_core::InvocationCause::Direct {
                        interface: giwri_core::Interface::Cli,
                    },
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
        assert!(
            !frontier
                .unresolved()
                .any(|row| row.activation() == substituted.activation()),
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
}
